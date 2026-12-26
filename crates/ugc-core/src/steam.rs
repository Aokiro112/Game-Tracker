use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteamAppManifest {
    pub app_id: String,
    pub name: String,
    pub install_dir_name: String,
    pub full_install_dir: PathBuf,
    pub wine_prefix: Option<PathBuf>,
    pub cover_image: Option<PathBuf>,
    pub hero_image: Option<PathBuf>,
    pub header_image: Option<PathBuf>,
}

/// Extract library root paths from Steam's `libraryfolders.vdf`.
pub fn parse_library_folders_vdf(content: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for line in content.lines() {
        let tokens = extract_quoted_tokens(line);
        if tokens.len() >= 2 && tokens[0].eq_ignore_ascii_case("path") {
            let p = PathBuf::from(tokens[1].replace("\\\\", "\\"));
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
    }
    paths
}

/// Parse Steam's `appmanifest_<appid>.acf` to extract AppID, game title, and `installdir`.
pub fn parse_app_manifest_acf(content: &str, steamapps_dir: &Path) -> Option<SteamAppManifest> {
    let mut kv: HashMap<String, String> = HashMap::new();
    for line in content.lines() {
        let tokens = extract_quoted_tokens(line);
        if tokens.len() >= 2 {
            let key = tokens[0].to_ascii_lowercase();
            // Keep first top-level occurrence for appid/name/installdir.
            kv.entry(key).or_insert_with(|| tokens[1].clone());
        }
    }

    let app_id = kv.get("appid")?.trim().to_string();
    let name = kv.get("name")?.trim().to_string();
    let install_dir_name = kv.get("installdir")?.trim().to_string();
    if app_id.is_empty() || name.is_empty() || install_dir_name.is_empty() {
        return None;
    }

    // Skip Steamworks Common Redistributables, Proton tools, and Steam Linux Runtime entries.
    let lower_name = name.to_ascii_lowercase();
    if lower_name.starts_with("proton ")
        || lower_name.contains("steamworks common redistributables")
        || lower_name.starts_with("steam linux runtime")
    {
        return None;
    }

    let full_install_dir = steamapps_dir.join("common").join(&install_dir_name);
    let compat_pfx = steamapps_dir.join("compatdata").join(&app_id).join("pfx");
    let wine_prefix = if compat_pfx.exists() {
        Some(compat_pfx)
    } else {
        None
    };

    Some(SteamAppManifest {
        app_id,
        name,
        install_dir_name,
        full_install_dir,
        wine_prefix,
        cover_image: None,
        hero_image: None,
        header_image: None,
    })
}

/// Locate standard Steam root directories on Linux and Windows.
pub fn default_steam_roots(home_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(target_os = "linux")]
    if let Some(home) = home_dir {
        roots.push(home.join(".local/share/Steam"));
        roots.push(home.join(".steam/steam"));
        roots.push(home.join(".steam/debian-installation"));
        roots.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"));
    }
    #[cfg(target_os = "windows")]
    {
        let _ = home_dir;
        roots.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
        roots.push(PathBuf::from(r"C:\Program Files\Steam"));
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = home_dir;
    }
    roots.into_iter().filter(|p| p.exists()).collect()
}

/// Resolve local cached artwork in `<steam_root>/appcache/librarycache/<appid>_*.jpg`.
pub fn find_steam_cached_artwork(
    steam_root: &Path,
    app_id: &str,
) -> (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) {
    let cache_dir = steam_root.join("appcache").join("librarycache");
    if !cache_dir.exists() {
        return (None, None, None);
    }

    let candidates_cover = [
        cache_dir.join(format!("{app_id}_library_600x900.jpg")),
        cache_dir.join(app_id).join("library_600x900.jpg"),
        cache_dir.join(format!("{app_id}_library_capsule.jpg")),
    ];
    let candidates_hero = [
        cache_dir.join(format!("{app_id}_library_hero.jpg")),
        cache_dir.join(app_id).join("library_hero.jpg"),
    ];
    let candidates_header = [
        cache_dir.join(format!("{app_id}_header.jpg")),
        cache_dir.join(app_id).join("header.jpg"),
    ];

    let cover = candidates_cover.into_iter().find(|p| p.exists());
    let hero = candidates_hero.into_iter().find(|p| p.exists());
    let header = candidates_header.into_iter().find(|p| p.exists());
    (cover, hero, header)
}

fn extract_quoted_tokens(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '"' {
            let mut buf = String::new();
            while let Some(inner) = chars.next() {
                if inner == '\\' {
                    if let Some(escaped) = chars.next() {
                        buf.push(escaped);
                    }
                } else if inner == '"' {
                    break;
                } else {
                    buf.push(inner);
                }
            }
            tokens.push(buf);
        }
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_library_folders_vdf() {
        let vdf = r#"
        "libraryfolders"
        {
            "0"
            {
                "path"      "/home/user/.local/share/Steam"
                "label"     ""
            }
            "1"
            {
                "path"      "/mnt/games/SteamLibrary"
            }
        }
        "#;
        let paths = parse_library_folders_vdf(vdf);
        assert_eq!(
            paths,
            vec![
                PathBuf::from("/home/user/.local/share/Steam"),
                PathBuf::from("/mnt/games/SteamLibrary"),
            ]
        );
    }

    #[test]
    fn parses_app_manifest_and_filters_tools() {
        let acf = r#"
        "AppState"
        {
            "appid"     "367520"
            "name"      "Hollow Knight"
            "installdir"    "Hollow Knight"
        }
        "#;
        let parsed = parse_app_manifest_acf(acf, Path::new("/steam/steamapps")).unwrap();
        assert_eq!(parsed.app_id, "367520");
        assert_eq!(parsed.name, "Hollow Knight");
        assert_eq!(
            parsed.full_install_dir,
            PathBuf::from("/steam/steamapps/common/Hollow Knight")
        );

        let proton_acf = r#"
        "AppState"
        {
            "appid"     "1493710"
            "name"      "Proton Experimental"
            "installdir"    "Proton - Experimental"
        }
        "#;
        assert!(parse_app_manifest_acf(proton_acf, Path::new("/steam/steamapps")).is_none());
    }
}
