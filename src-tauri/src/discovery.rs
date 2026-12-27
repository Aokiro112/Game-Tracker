use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use image::GenericImageView;
use serde::Deserialize;
use ugc_core::launchers::{
    parse_epic_item_manifest, parse_gog_info, parse_heroic_gog_installed,
    parse_heroic_legendary_installed, parse_lutris_game_yml, DiscoveredLauncherGame,
};
use ugc_core::steam::{
    default_steam_roots, find_steam_cached_artwork, parse_app_manifest_acf,
    parse_library_folders_vdf,
};
use ugc_core::{InstallSource, LibrarySyncReport};
use ugc_db::Database;
use walkdir::WalkDir;

const IGNORED_EXE_SUBSTRINGS: &[&str] = &[
    "unins",
    "setup",
    "install",
    "vcredist",
    "dxsetup",
    "dotnet",
    "crashpad",
    "crashreport",
    "unitycrashhandler",
    "ueprereq",
    "easyanticheat_setup",
    "battleye",
    "redist",
    "updater",
    "launcher_helper",
];

pub fn sync_steam_and_directories(
    db: &Database,
    assets_root: &Path,
    extra_scan_dirs: &[String],
) -> Result<LibrarySyncReport, String> {
    let mut report = LibrarySyncReport {
        steam_libraries_checked: 0,
        games_discovered: 0,
        games_updated: 0,
        scan_dirs_checked: 0,
        standalone_discovered: 0,
        notes: Vec::new(),
    };

    // 1. Discover Steam libraries
    let home = dirs::home_dir();
    let steam_roots = default_steam_roots(home.as_deref());
    let mut library_roots: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut seen_lib_paths: HashSet<PathBuf> = HashSet::new();

    for root in &steam_roots {
        let vdf_path = root.join("steamapps").join("libraryfolders.vdf");
        if vdf_path.exists() {
            if let Ok(content) = fs::read_to_string(&vdf_path) {
                for lib in parse_library_folders_vdf(&content) {
                    if seen_lib_paths.insert(lib.clone()) {
                        library_roots.push((root.clone(), lib));
                    }
                }
            }
        }
        if seen_lib_paths.insert(root.clone()) {
            library_roots.push((root.clone(), root.clone()));
        }
    }

    for (steam_root, lib_root) in library_roots {
        let steamapps = lib_root.join("steamapps");
        if !steamapps.exists() {
            continue;
        }
        report.steam_libraries_checked += 1;

        let Ok(entries) = fs::read_dir(&steamapps) else {
            continue;
        };

        for entry in entries.flatten() {
            let fname = entry.file_name();
            let Some(name_str) = fname.to_str() else {
                continue;
            };
            if !name_str.starts_with("appmanifest_") || !name_str.ends_with(".acf") {
                continue;
            }
            let Ok(acf) = fs::read_to_string(entry.path()) else {
                continue;
            };
            let Some(manifest) = parse_app_manifest_acf(&acf, &steamapps) else {
                continue;
            };
            if !manifest.full_install_dir.exists() {
                continue;
            }

            let primary_exe = find_primary_executable(&manifest.full_install_dir);
            let (cover_src, hero_src, header_src) =
                find_steam_cached_artwork(&steam_root, &manifest.app_id);

            let chosen_cover = cover_src.or(header_src);
            let (cached_cover, dominant_color) = chosen_cover
                .as_deref()
                .and_then(|p| {
                    cache_and_analyze_image(p, assets_root, &manifest.app_id, "cover").ok()
                })
                .map(|(path, color)| (Some(path), color))
                .unwrap_or((None, None));

            let cached_hero = hero_src
                .as_deref()
                .and_then(|p| {
                    cache_and_analyze_image(p, assets_root, &manifest.app_id, "hero").ok()
                })
                .map(|(path, _)| path);

            match db.upsert_discovered_game(
                &manifest.name,
                InstallSource::Steam,
                Some(&manifest.app_id),
                &manifest.full_install_dir.to_string_lossy(),
                manifest.wine_prefix.as_deref().and_then(|p| p.to_str()),
                primary_exe.as_deref().and_then(|p| p.to_str()),
                cached_cover.as_deref(),
                cached_hero.as_deref(),
                dominant_color.as_deref(),
            ) {
                Ok((_, created_new)) => {
                    if created_new {
                        report.games_discovered += 1;
                    } else {
                        report.games_updated += 1;
                    }
                }
                Err(e) => report
                    .notes
                    .push(format!("Failed to upsert {}: {}", manifest.name, e)),
            }
        }
    }

    // 2. Scan user-configured standalone directories
    for dir_str in extra_scan_dirs {
        let dir = Path::new(dir_str);
        if !dir.exists() || !dir.is_dir() {
            report
                .notes
                .push(format!("Scan directory not found: {}", dir_str));
            continue;
        }
        report.scan_dirs_checked += 1;

        let Ok(subdirs) = fs::read_dir(dir) else {
            continue;
        };
        for entry in subdirs.flatten() {
            let sub_path = entry.path();
            if !sub_path.is_dir() {
                continue;
            }
            if let Some(exe) = find_primary_executable(&sub_path) {
                let title = sub_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Unknown Game");
                if let Ok((game_id, created)) = db.upsert_discovered_game(
                    title,
                    InstallSource::Manual,
                    None,
                    &sub_path.to_string_lossy(),
                    None,
                    exe.to_str(),
                    None,
                    None,
                    None,
                ) {
                    let _ = try_attach_local_artwork(
                        db,
                        assets_root,
                        &game_id,
                        title,
                        &sub_path,
                    );
                    if created {
                        report.standalone_discovered += 1;
                    } else {
                        report.games_updated += 1;
                    }
                }
            }
        }
    }

    // 3. Progressive discovery for Heroic, Epic, GOG, and Lutris
    let mut launcher_games: Vec<DiscoveredLauncherGame> = Vec::new();
    collect_heroic_games(&mut launcher_games);
    collect_epic_games(&mut launcher_games);
    collect_gog_games(&mut launcher_games);
    collect_lutris_games(&mut launcher_games);

    for item in launcher_games {
        if !item.install_dir.exists() {
            continue;
        }
        let exe = item
            .executable_path
            .filter(|p| p.exists())
            .or_else(|| find_primary_executable(&item.install_dir));
        if let Ok((game_id, created)) = db.upsert_discovered_game(
            &item.title,
            item.source,
            item.external_id.as_deref(),
            &item.install_dir.to_string_lossy(),
            item.wine_prefix.as_deref().and_then(|p| p.to_str()),
            exe.as_deref().and_then(|p| p.to_str()),
            None,
            None,
            None,
        ) {
            let _ = try_attach_local_artwork(
                db,
                assets_root,
                &game_id,
                &item.title,
                &item.install_dir,
            );
            if created {
                report.games_discovered += 1;
            } else {
                report.games_updated += 1;
            }
        }
    }

    Ok(report)
}

fn collect_heroic_games(out: &mut Vec<DiscoveredLauncherGame>) {
    let mut cfg_roots = Vec::new();
    if let Some(cfg) = dirs::config_dir() {
        cfg_roots.push(cfg.join("heroic"));
    }
    if let Some(home) = dirs::home_dir() {
        cfg_roots.push(home.join(".var/app/com.heroicgameslauncher.hgl/config/heroic"));
    }
    for root in cfg_roots {
        let legendary = root.join("legendaryConfig/legendary/installed.json");
        if let Ok(raw) = fs::read_to_string(legendary) {
            out.extend(parse_heroic_legendary_installed(&raw));
        }
        let gog = root.join("gog_store/installed.json");
        if let Ok(raw) = fs::read_to_string(gog) {
            out.extend(parse_heroic_gog_installed(&raw));
        }
    }
}

fn collect_epic_games(out: &mut Vec<DiscoveredLauncherGame>) {
    #[cfg(target_os = "windows")]
    let manifest_dirs = vec![PathBuf::from(
        r"C:\ProgramData\Epic\EpicGamesLauncher\Data\Manifests",
    )];
    #[cfg(not(target_os = "windows"))]
    let manifest_dirs: Vec<PathBuf> = Vec::new();

    for dir in manifest_dirs {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.extension().and_then(|e| e.to_str()) == Some("item") {
                    if let Ok(raw) = fs::read_to_string(&p) {
                        if let Some(g) = parse_epic_item_manifest(&raw) {
                            out.push(g);
                        }
                    }
                }
            }
        }
    }
}

fn collect_gog_games(out: &mut Vec<DiscoveredLauncherGame>) {
    let mut gog_roots = Vec::new();
    if let Some(home) = dirs::home_dir() {
        gog_roots.push(home.join("GOG Games"));
    }
    #[cfg(target_os = "windows")]
    {
        gog_roots.push(PathBuf::from(r"C:\GOG Games"));
        gog_roots.push(PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games"));
    }
    for root in gog_roots {
        let Ok(subdirs) = fs::read_dir(root) else {
            continue;
        };
        for sub in subdirs.flatten() {
            let dir = sub.path();
            if !dir.is_dir() {
                continue;
            }
            if let Ok(files) = fs::read_dir(&dir) {
                for f in files.flatten() {
                    let name = f.file_name();
                    let s = name.to_string_lossy();
                    if s.starts_with("goggame-") && s.ends_with(".info") {
                        if let Ok(raw) = fs::read_to_string(f.path()) {
                            if let Some(g) = parse_gog_info(&raw, &dir) {
                                out.push(g);
                                break;
                            }
                        }
                    }
                }
            }
        }
    }
}

fn collect_lutris_games(out: &mut Vec<DiscoveredLauncherGame>) {
    let Some(home) = dirs::home_dir() else {
        return;
    };
    let yml_dir = home.join(".local/share/lutris/games");
    let Ok(entries) = fs::read_dir(yml_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) != Some("yml") {
            continue;
        }
        let slug = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("lutris-game");
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Some(g) = parse_lutris_game_yml(&raw, slug) {
                out.push(g);
            }
        }
    }
}

/// Return cached 280x420 JPEG thumbnail bytes for `original_path` under `assets_root/thumbs/`,
/// generating it lazily on disk so library grids avoid retaining full-resolution bitmaps in WebView RAM.
pub fn get_or_create_thumbnail(assets_root: &Path, original_path: &Path) -> Option<Vec<u8>> {
    let thumb_dir = assets_root.join("thumbs");
    let key_str = original_path.to_string_lossy();
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in key_str.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    let thumb_path = thumb_dir.join(format!("{hash:016x}_280.jpg"));
    if thumb_path.exists() {
        if let Ok(bytes) = fs::read(&thumb_path) {
            return Some(bytes);
        }
    }

    let img = image::open(original_path).ok()?;
    let resized = img.thumbnail(280, 420);
    let mut out_bytes = Vec::new();
    if resized
        .write_to(&mut std::io::Cursor::new(&mut out_bytes), image::ImageFormat::Jpeg)
        .is_err()
    {
        return None;
    }
    let _ = fs::create_dir_all(&thumb_dir);
    let _ = fs::write(&thumb_path, &out_bytes);
    Some(out_bytes)
}

/// 100% offline artwork check for standalone/local games:
/// checks local install_dir images (cover/poster/boxart/folder/banner/icon) and Lutris local coverart caches.
pub fn try_attach_local_artwork(
    db: &Database,
    assets_root: &Path,
    game_id: &str,
    title: &str,
    install_dir: &Path,
) -> bool {
    let mut found_cover: Option<PathBuf> = None;
    let mut found_hero: Option<PathBuf> = None;

    if install_dir.exists() {
        let cover_names = [
            "cover",
            "poster",
            "boxart",
            "folder",
            "capsule",
            "library_600x900",
            "header",
        ];
        let hero_names = ["hero", "banner", "library_hero", "background", "backdrop"];

        for entry in WalkDir::new(install_dir)
            .max_depth(2)
            .into_iter()
            .filter_map(Result::ok)
        {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if !matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
                continue;
            }
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if found_cover.is_none() && cover_names.iter().any(|k| stem == *k) {
                found_cover = Some(p.to_path_buf());
            } else if found_hero.is_none() && hero_names.iter().any(|k| stem == *k) {
                found_hero = Some(p.to_path_buf());
            }
        }
    }

    // Check Lutris local coverart / banner caches by slug
    if found_cover.is_none() || found_hero.is_none() {
        if let Some(home) = dirs::home_dir() {
            let slug = slugify_title(title);
            for ext in ["jpg", "jpeg", "png"] {
                if found_cover.is_none() {
                    let lutris_cover = home
                        .join(".local/share/lutris/coverart")
                        .join(format!("{slug}.{ext}"));
                    let lutris_cache = home
                        .join(".cache/lutris/coverart")
                        .join(format!("{slug}.{ext}"));
                    if lutris_cover.exists() {
                        found_cover = Some(lutris_cover);
                    } else if lutris_cache.exists() {
                        found_cover = Some(lutris_cache);
                    }
                }
                if found_hero.is_none() {
                    let lutris_banner = home
                        .join(".local/share/lutris/banners")
                        .join(format!("{slug}.{ext}"));
                    if lutris_banner.exists() {
                        found_hero = Some(lutris_banner);
                    }
                }
            }
        }
    }

    let mut attached = false;
    if let Some(cover) = found_cover {
        if let Ok((cached, dominant)) =
            cache_and_analyze_image(&cover, assets_root, game_id, "cover")
        {
            if db
                .set_game_asset(game_id, "cover", &cached, "local_scan", dominant.as_deref())
                .is_ok()
            {
                attached = true;
            }
        }
    }
    if let Some(hero) = found_hero {
        if let Ok((cached, _)) = cache_and_analyze_image(&hero, assets_root, game_id, "hero") {
            let _ = db.set_game_asset(game_id, "hero", &cached, "local_scan", None);
        }
    }
    attached
}

#[derive(Debug, Deserialize)]
struct SteamSearchAppItem {
    appid: String,
    name: String,
}

#[derive(Debug, Deserialize)]
struct SteamStoreSearchResponse {
    items: Vec<SteamStoreSearchItem>,
}

#[derive(Debug, Deserialize)]
struct SteamStoreSearchItem {
    id: u64,
    name: String,
}

#[derive(Debug, Deserialize)]
struct SteamAppDetailsWrapper {
    success: bool,
    data: Option<SteamAppDetailsData>,
}

#[derive(Debug, Deserialize)]
struct SteamAppDetailsData {
    short_description: Option<String>,
    header_image: Option<String>,
    background: Option<String>,
    developers: Option<Vec<String>>,
    publishers: Option<Vec<String>>,
    release_date: Option<SteamReleaseDate>,
    genres: Option<Vec<SteamGenre>>,
}

#[derive(Debug, Deserialize)]
struct SteamReleaseDate {
    date: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SteamGenre {
    description: String,
}

/// Optional online lookup (called only when user opted in via `privacy.online_metadata_enabled`).
/// Uses Steam's full SearchApps catalog with fuzzy + Roman-numeral fallback and caches assets locally.
pub async fn fetch_online_artwork_and_metadata(
    db: &Database,
    assets_root: &Path,
    game_id: &str,
    title: &str,
    overwrite_metadata: bool,
) -> Result<bool, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent("UniversalGamingCompanion/0.1")
        .build()
        .map_err(|e| e.to_string())?;

    let clean_query = clean_game_title_for_search(title);
    let candidate_queries = build_search_queries(&clean_query);
    let mut candidates: Vec<SteamStoreSearchItem> = Vec::new();

    for q in &candidate_queries {
        // 1. Prefer Steam Community SearchApps (returns canonical game titles like "Life is Strange™")
        let search_apps_url = format!(
            "https://steamcommunity.com/actions/SearchApps/{}",
            url_encode(q)
        );
        if let Ok(resp) = client.get(&search_apps_url).send().await {
            if resp.status().is_success() {
                if let Ok(list) = resp.json::<Vec<SteamSearchAppItem>>().await {
                    for entry in list {
                        if let Ok(id) = entry.appid.parse::<u64>() {
                            if !candidates.iter().any(|c| c.id == id) {
                                candidates.push(SteamStoreSearchItem {
                                    id,
                                    name: entry.name,
                                });
                            }
                        }
                    }
                }
            }
        }

        // 2. Also check storesearch when needed
        if candidates.is_empty() {
            let store_url = format!(
                "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US",
                url_encode(q)
            );
            if let Ok(resp) = client.get(&store_url).send().await {
                if resp.status().is_success() {
                    if let Ok(search_data) = resp.json::<SteamStoreSearchResponse>().await {
                        for item in search_data.items {
                            if !candidates.iter().any(|c| c.id == item.id) {
                                candidates.push(item);
                            }
                        }
                    }
                }
            }
        }

        if !candidates.is_empty() {
            break;
        }
    }

    let best = pick_best_search_match(&clean_query, &candidates)
        .ok_or_else(|| format!("no matching title found for '{}'", title))?;

    let app_id = best.id;
    let target_dir = assets_root.join(game_id);
    fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;
    let stamp = unique_millis();

    // Fetch appdetails first so we have official header_image/background fallbacks too
    let details_url = format!(
        "https://store.steampowered.com/api/appdetails?appids={app_id}&l=english"
    );
    let mut details_data: Option<SteamAppDetailsData> = None;
    if let Ok(r) = client.get(&details_url).send().await {
        if r.status().is_success() {
            if let Ok(mut map) = r
                .json::<std::collections::HashMap<String, SteamAppDetailsWrapper>>()
                .await
            {
                if let Some(wrapper) = map.remove(&app_id.to_string()) {
                    if wrapper.success {
                        details_data = wrapper.data;
                    }
                }
            }
        }
    }

    // Download portrait poster (fallback to header_image if 600x900 doesn't exist)
    let mut cover_urls = vec![
        format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_600x900_2x.jpg"
        ),
        format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_600x900.jpg"
        ),
        format!(
            "https://cdn.akamai.steamstatic.com/steam/apps/{app_id}/library_600x900.jpg"
        ),
        format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app_id}/header.jpg"
        ),
    ];
    if let Some(ref d) = details_data {
        if let Some(ref h) = d.header_image {
            cover_urls.push(h.clone());
        }
    }

    let mut cover_saved = false;
    for url in &cover_urls {
        if let Ok(r) = client.get(url).send().await {
            if r.status().is_success() {
                if let Ok(bytes) = r.bytes().await {
                    if bytes.len() > 1024 {
                        remove_prior_assets(&target_dir, "cover");
                        let dest = target_dir.join(format!("cover_{stamp}.jpg"));
                        if fs::write(&dest, &bytes).is_ok() {
                            let dominant = extract_dominant_hex(&dest);
                            let _ = db.set_game_asset(
                                game_id,
                                "cover",
                                &dest.to_string_lossy(),
                                "steam_store",
                                dominant.as_deref(),
                            );
                            cover_saved = true;
                            break;
                        }
                    }
                }
            }
        }
    }

    // Download hero banner
    let mut hero_urls = vec![
        format!(
            "https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/{app_id}/library_hero.jpg"
        ),
        format!(
            "https://cdn.akamai.steamstatic.com/steam/apps/{app_id}/library_hero.jpg"
        ),
    ];
    if let Some(ref d) = details_data {
        if let Some(ref bg) = d.background {
            hero_urls.push(bg.clone());
        }
    }
    for url in &hero_urls {
        if let Ok(r) = client.get(url).send().await {
            if r.status().is_success() {
                if let Ok(bytes) = r.bytes().await {
                    if bytes.len() > 1024 {
                        remove_prior_assets(&target_dir, "hero");
                        let dest = target_dir.join(format!("hero_{stamp}.jpg"));
                        if fs::write(&dest, &bytes).is_ok() {
                            let _ = db.set_game_asset(
                                game_id,
                                "hero",
                                &dest.to_string_lossy(),
                                "steam_store",
                                None,
                            );
                            break;
                        }
                    }
                }
            }
        }
    }

    if let Some(data) = &details_data {
        let dev = data
            .developers
            .as_ref()
            .and_then(|v| v.first())
            .map(String::as_str);
        let pub_name = data
            .publishers
            .as_ref()
            .and_then(|v| v.first())
            .map(String::as_str);
        let rel = data
            .release_date
            .as_ref()
            .and_then(|r| r.date.as_deref());
        let genres: Vec<String> = data
            .genres
            .as_ref()
            .map(|list| list.iter().map(|g| g.description.clone()).collect())
            .unwrap_or_default();
        let _ = db.fill_missing_metadata(
            game_id,
            data.short_description.as_deref(),
            dev,
            pub_name,
            rel,
            &genres,
            overwrite_metadata,
        );
    }

    Ok(cover_saved)
}

pub fn cache_and_analyze_image(
    src_path: &Path,
    assets_root: &Path,
    folder_key: &str,
    asset_kind: &str,
) -> Result<(String, Option<String>), String> {
    if !src_path.exists() {
        return Err(format!("image not found: {}", src_path.display()));
    }
    let target_dir = assets_root.join(folder_key);
    fs::create_dir_all(&target_dir).map_err(|e| e.to_string())?;
    let ext = src_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png");
    remove_prior_assets(&target_dir, asset_kind);
    let stamp = unique_millis();
    let dest = target_dir.join(format!("{asset_kind}_{stamp}.{ext}"));
    fs::copy(src_path, &dest).map_err(|e| e.to_string())?;

    let dominant = extract_dominant_hex(&dest);
    Ok((dest.to_string_lossy().into_owned(), dominant))
}

fn unique_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn remove_prior_assets(dir: &Path, asset_kind: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let prefix_exact = format!("{asset_kind}.");
    let prefix_stamped = format!("{asset_kind}_");
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if name_str.starts_with(&prefix_exact) || name_str.starts_with(&prefix_stamped) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub fn extract_dominant_hex(path: &Path) -> Option<String> {
    let img = image::open(path).ok()?;
    let thumb = img.thumbnail(32, 32);
    let mut r_sum: u64 = 0;
    let mut g_sum: u64 = 0;
    let mut b_sum: u64 = 0;
    let mut count: u64 = 0;

    for (_, _, px) in thumb.pixels() {
        let [r, g, b, a] = px.0;
        if a < 128 {
            continue;
        }
        r_sum += u64::from(r);
        g_sum += u64::from(g);
        b_sum += u64::from(b);
        count += 1;
    }
    if count == 0 {
        return None;
    }
    Some(format!(
        "#{:02x}{:02x}{:02x}",
        (r_sum / count) as u8,
        (g_sum / count) as u8,
        (b_sum / count) as u8
    ))
}

fn find_primary_executable(install_dir: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<(i32, PathBuf)> = Vec::new();
    for entry in WalkDir::new(install_dir)
        .max_depth(3)
        .into_iter()
        .filter_map(Result::ok)
    {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if IGNORED_EXE_SUBSTRINGS.iter().any(|bad| lower.contains(bad)) {
            continue;
        }

        let is_exe = lower.ends_with(".exe")
            || lower.ends_with(".x86_64")
            || lower.ends_with(".appimage")
            || is_unix_executable(path);

        if is_exe && !lower.ends_with(".dll") && !lower.ends_with(".so") && !lower.ends_with(".sh") {
            let depth_score = -(entry.depth() as i32) * 10;
            let shipping_bonus = if lower.contains("shipping") { -5 } else { 0 };
            let ext_bonus = if lower.ends_with(".exe") || lower.ends_with(".x86_64") {
                5
            } else {
                0
            };
            candidates.push((depth_score + shipping_bonus + ext_bonus, path.to_path_buf()));
        }
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0));
    candidates.into_iter().next().map(|(_, p)| p)
}

#[cfg(unix)]
fn is_unix_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_unix_executable(_path: &Path) -> bool {
    false
}

fn slugify_title(title: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in title.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

fn clean_game_title_for_search(title: &str) -> String {
    let stripped: String = title
        .chars()
        .filter(|c| !matches!(c, '™' | '®' | '©'))
        .collect();
    let replaced = stripped.replace(['_', '.'], " ");
    let lower = replaced.to_ascii_lowercase();
    let trimmed = lower
        .split(" - ")
        .next()
        .unwrap_or(&lower)
        .trim();
    if trimmed.is_empty() {
        title.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn build_search_queries(clean_query: &str) -> Vec<String> {
    let mut queries = vec![clean_query.to_string()];
    let tokens: Vec<&str> = clean_query.split_whitespace().collect();
    if tokens.len() >= 2 {
        // Without standalone numbers (e.g. "assasin creed black flag 4" -> "assasin creed black flag")
        let no_nums: Vec<&str> = tokens
            .iter()
            .copied()
            .filter(|t| !t.chars().all(|c| c.is_ascii_digit()))
            .collect();
        if no_nums.len() >= 2 {
            let joined = no_nums.join(" ");
            if !queries.contains(&joined) {
                queries.push(joined);
            }
        }
        // Last two distinctive tokens (handles typos in first word like "Assasin Creed Black Flag 4" -> "black flag")
        if no_nums.len() >= 3 {
            let tail = no_nums[no_nums.len() - 2..].join(" ");
            if !queries.contains(&tail) {
                queries.push(tail);
            }
        }
        // First two tokens (handles extra suffix words)
        if no_nums.len() >= 3 {
            let head = no_nums[..2].join(" ");
            if !queries.contains(&head) {
                queries.push(head);
            }
        }
    }
    queries
}

fn canonical_num_token(tok: &str) -> &str {
    match tok {
        "ii" => "2",
        "iii" => "3",
        "iv" => "4",
        "v" => "5",
        "vi" => "6",
        other => other,
    }
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    let mut prev: Vec<usize> = (0..=b_bytes.len()).collect();
    let mut curr = vec![0; b_bytes.len() + 1];
    for (i, &ac) in a_bytes.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_bytes.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1)
                .min(curr[j] + 1)
                .min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_bytes.len()]
}

fn token_matches(q_tok: &str, c_tok: &str) -> bool {
    let qn = canonical_num_token(q_tok);
    let cn = canonical_num_token(c_tok);
    if qn == cn {
        return true;
    }
    q_tok.len() >= 5 && c_tok.len() >= 5 && levenshtein(q_tok, c_tok) <= 2
}

fn pick_best_search_match<'a>(
    query: &str,
    items: &'a [SteamStoreSearchItem],
) -> Option<&'a SteamStoreSearchItem> {
    items
        .iter()
        .max_by_key(|item| score_store_candidate(query, &item.name))
}

fn score_store_candidate(query: &str, candidate: &str) -> i32 {
    let q_norm = normalize_alnum_spaces(query);
    let c_norm = normalize_alnum_spaces(candidate);
    if q_norm.is_empty() || c_norm.is_empty() {
        return i32::MIN;
    }

    if c_norm == q_norm {
        return 2000;
    }

    let mut score = 0i32;

    let c_base = candidate
        .split(['-', ':'])
        .next()
        .map(normalize_alnum_spaces)
        .unwrap_or_default();
    if c_base == q_norm {
        score += 1200;
    }
    if c_norm.starts_with(&q_norm) {
        score += 300;
    } else if c_norm.contains(&q_norm) {
        score += 150;
    }

    let q_tokens: Vec<&str> = q_norm.split_whitespace().collect();
    let c_tokens: Vec<&str> = c_norm.split_whitespace().collect();

    let matched = q_tokens
        .iter()
        .filter(|qt| c_tokens.iter().any(|ct| token_matches(qt, ct)))
        .count() as i32;
    score += matched * 140;
    if matched < q_tokens.len() as i32 {
        score -= (q_tokens.len() as i32 - matched) * 320;
    }

    let is_first_episode = c_norm.contains("episode 1")
        || c_norm.contains("chapter 1")
        || c_norm.contains("season 1");
    if is_first_episode && !q_norm.contains("episode") && !q_norm.contains("chapter") {
        score += 450;
    }

    let sequel_nums = [
        "2", "3", "4", "5", "6", "7", "8", "9", "10", "ii", "iii", "iv", "v", "vi",
    ];
    let junk_words = [
        "soundtrack",
        "ost",
        "artbook",
        "demo",
        "prologue",
        "bundle",
        "dlc",
        "pack",
        "pass",
        "upgrade",
    ];
    let edition_words = ["remastered", "remake", "resynced", "vr"];

    for tok in &c_tokens {
        if q_tokens.iter().any(|qt| token_matches(qt, tok)) {
            continue;
        }
        if sequel_nums.contains(tok) {
            score -= 900;
        } else if junk_words.contains(tok) {
            score -= 1000;
        } else if edition_words.contains(tok) {
            score -= 350;
        } else {
            score -= 25;
        }
    }

    score
}

fn normalize_alnum_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u64, name: &str) -> SteamStoreSearchItem {
        SteamStoreSearchItem {
            id,
            name: name.to_string(),
        }
    }

    #[test]
    fn prefers_original_life_is_strange_over_sequel_and_spinoffs() {
        let items = vec![
            item(532210, "Life is Strange 2"),
            item(2624870, "Life is Strange: Reunion"),
            item(936790, "Life is Strange: True Colors"),
            item(1265920, "Life is Strange Remastered"),
            item(319630, "Life is Strange™"),
        ];
        let best = pick_best_search_match("Life is Strange", &items).unwrap();
        assert_eq!(best.id, 319630);

        let best2 = pick_best_search_match("Life is Strange 2", &items).unwrap();
        assert_eq!(best2.id, 532210);
    }

    #[test]
    fn matches_misspelled_assassins_creed_black_flag_4_with_roman_numeral() {
        let items = vec![
            item(3751950, "Assassin's Creed Black Flag Resynced"),
            item(242050, "Assassin's Creed IV Black Flag"),
            item(3425200, "Black Flag Rising"),
        ];
        let best = pick_best_search_match("Assasin Creed Black Flag 4", &items).unwrap();
        assert_eq!(best.id, 242050);
    }

    #[test]
    fn avoids_soundtracks_and_sequels_for_exact_titles() {
        let items = vec![
            item(1030300, "Hollow Knight: Silksong"),
            item(111111, "Hollow Knight - Original Soundtrack"),
            item(367520, "Hollow Knight"),
        ];
        let best = pick_best_search_match("Hollow Knight", &items).unwrap();
        assert_eq!(best.id, 367520);
    }
}

fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}
