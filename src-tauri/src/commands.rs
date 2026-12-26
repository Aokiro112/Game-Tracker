use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::Serialize;
use tauri::{Emitter, State};
use ugc_core::{
    AnalyticsReport, Collection, GameDetails, GameLaunchTarget, GameLibraryEntry,
    LibrarySummaryStats, LibrarySyncReport, LocalProfile, PlaySession, PlaytimeAdjustment,
    ProcessExclusion, TrackerStatusSnapshot,
};
use ugc_db::repo::{
    AddLaunchTargetInput, RegisterGameInput, UpdateGameInput, UpdateProfileInput,
};
use ugc_platform::PlatformCapabilities;
use uuid::Uuid;

use crate::autostart;
use crate::discovery::{
    cache_and_analyze_image, fetch_online_artwork_and_metadata, sync_steam_and_directories,
    try_attach_local_artwork,
};
use crate::state::AppState;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapPayload {
    pub platform: PlatformCapabilities,
    pub db_path: String,
    pub recovered_sessions_on_boot: usize,
    pub summary: LibrarySummaryStats,
    pub tracker: TrackerStatusSnapshot,
    pub games: Vec<GameLibraryEntry>,
    pub collections: Vec<Collection>,
    pub recent_sessions: Vec<PlaySession>,
    pub profile: LocalProfile,
    pub settings: HashMap<String, String>,
    pub exclusions: Vec<ProcessExclusion>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessProbeResult {
    pub process_count: usize,
    pub sample_names: Vec<String>,
    pub probed_at_utc: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppResourceUsage {
    pub main_rss_mb: f64,
    pub main_pss_mb: f64,
    pub webview_rss_mb: f64,
    pub webview_pss_mb: f64,
    pub total_pss_mb: f64,
    pub child_process_count: usize,
}

#[tauri::command]
pub fn get_bootstrap_state(state: State<'_, AppState>) -> Result<BootstrapPayload, String> {
    let summary = state.db.get_summary_stats().map_err(|e| e.to_string())?;
    let games = state.db.list_library_entries().map_err(|e| e.to_string())?;
    let collections = state.db.list_collections().map_err(|e| e.to_string())?;
    let recent_sessions = state.db.list_recent_sessions(50).map_err(|e| e.to_string())?;
    let profile = state.db.get_local_profile().map_err(|e| e.to_string())?;
    let settings = state.db.list_settings().map_err(|e| e.to_string())?;
    let exclusions = state.db.list_process_exclusions().map_err(|e| e.to_string())?;
    let tracker = state.tracker.snapshot(&state.db);

    Ok(BootstrapPayload {
        platform: state.inspector.capabilities(),
        db_path: state.db_path.to_string_lossy().into_owned(),
        recovered_sessions_on_boot: state.recovered_sessions_on_boot,
        summary,
        tracker,
        games,
        collections,
        recent_sessions,
        profile,
        settings,
        exclusions,
    })
}

#[tauri::command]
pub async fn register_game(
    state: State<'_, AppState>,
    input: RegisterGameInput,
    fetch_online: Option<bool>,
) -> Result<GameLibraryEntry, String> {
    let exe_dir = Path::new(&input.executable_path)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let created = state.db.register_game(input).map_err(|e| e.to_string())?;

    let has_local = try_attach_local_artwork(
        &state.db,
        &state.assets_dir,
        &created.id,
        &created.title,
        &exe_dir,
    );

    let online_pref = state
        .db
        .list_settings()
        .ok()
        .and_then(|s| s.get("privacy.online_metadata_enabled").cloned())
        .map(|v| v == "true")
        .unwrap_or(false);

    if !has_local && fetch_online.unwrap_or(online_pref) {
        if fetch_online == Some(true) && !online_pref {
            let _ = state.db.set_setting("privacy.online_metadata_enabled", "true");
        }
        let _ = fetch_online_artwork_and_metadata(
            &state.db,
            &state.assets_dir,
            &created.id,
            &created.title,
            false,
        )
        .await;
    }

    state
        .db
        .get_library_entry(&created.id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "registered game not found".to_string())
}

#[tauri::command]
pub async fn fetch_game_online_artwork(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<bool, String> {
    let game = state
        .db
        .get_game(&game_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("game not found: {}", game_id))?;
    let _ = state.db.set_setting("privacy.online_metadata_enabled", "true");
    fetch_online_artwork_and_metadata(&state.db, &state.assets_dir, &game.id, &game.title, true)
        .await
}

#[tauri::command]
pub async fn fetch_all_missing_artwork(
    state: State<'_, AppState>,
    enable_online: Option<bool>,
) -> Result<usize, String> {
    if enable_online == Some(true) {
        let _ = state.db.set_setting("privacy.online_metadata_enabled", "true");
    }
    let online_enabled = state
        .db
        .list_settings()
        .ok()
        .and_then(|s| s.get("privacy.online_metadata_enabled").cloned())
        .map(|v| v == "true")
        .unwrap_or(false);

    let games = state.db.list_library_entries().map_err(|e| e.to_string())?;
    let installs = state.db.list_installations().map_err(|e| e.to_string())?;
    let mut updated = 0usize;

    for g in games {
        if g.cover_path.is_some() {
            continue;
        }
        let dir = installs
            .iter()
            .find(|i| i.game_id == g.id)
            .map(|i| PathBuf::from(&i.install_dir))
            .unwrap_or_else(|| PathBuf::from("."));
        if try_attach_local_artwork(&state.db, &state.assets_dir, &g.id, &g.title, &dir) {
            updated += 1;
            continue;
        }
        if online_enabled
            && fetch_online_artwork_and_metadata(&state.db, &state.assets_dir, &g.id, &g.title, false)
                .await
                .unwrap_or(false)
        {
            updated += 1;
        }
    }
    Ok(updated)
}

#[tauri::command]
pub fn get_game_details(
    state: State<'_, AppState>,
    game_id: String,
) -> Result<GameDetails, String> {
    state.db.get_game_details(&game_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_game_metadata(
    state: State<'_, AppState>,
    input: UpdateGameInput,
) -> Result<GameDetails, String> {
    state.db.update_game_metadata(input).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_game_favorite(
    state: State<'_, AppState>,
    game_id: String,
    is_favorite: bool,
) -> Result<(), String> {
    state
        .db
        .set_game_favorite(&game_id, is_favorite)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_profile_avatar(
    state: State<'_, AppState>,
    source_path: String,
) -> Result<String, String> {
    let (cached_path, _) = cache_and_analyze_image(
        Path::new(&source_path),
        &state.assets_dir,
        "profile",
        "avatar",
    )?;
    let current = state.db.get_local_profile().map_err(|e| e.to_string())?;
    state
        .db
        .update_local_profile(UpdateProfileInput {
            display_name: current.display_name,
            avatar_path: Some(cached_path.clone()),
            bio: current.bio,
            featured_game_ids: current.featured_game_ids,
            card_theme: current.card_theme,
        })
        .map_err(|e| e.to_string())?;
    Ok(cached_path)
}

#[tauri::command]
pub fn get_app_resource_usage() -> Result<AppResourceUsage, String> {
    #[cfg(target_os = "linux")]
    {
        let my_pid = std::process::id();
        let (main_rss_kb, main_pss_kb) = read_smaps_kb(my_pid);
        let mut webview_rss_kb = 0u64;
        let mut webview_pss_kb = 0u64;
        let mut child_count = 0usize;

        if let Ok(entries) = std::fs::read_dir("/proc") {
            for entry in entries.flatten() {
                let Some(pid) = entry
                    .file_name()
                    .to_str()
                    .and_then(|s| s.parse::<u32>().ok())
                else {
                    continue;
                };
                if pid == my_pid {
                    continue;
                }
                if let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) {
                    if let Some((_, Some(ppid), _)) = ugc_platform::linux::parse_proc_stat(&stat) {
                        if ppid == my_pid {
                            let (rss, pss) = read_smaps_kb(pid);
                            webview_rss_kb += rss;
                            webview_pss_kb += pss;
                            child_count += 1;
                        }
                    }
                }
            }
        }

        let to_mb = |kb: u64| ((kb as f64 / 1024.0) * 10.0).round() / 10.0;
        let main_pss_mb = to_mb(main_pss_kb);
        let webview_rss_mb = to_mb(webview_rss_kb);
        let webview_pss_mb = to_mb(webview_pss_kb);
        Ok(AppResourceUsage {
            main_rss_mb: to_mb(main_rss_kb),
            main_pss_mb,
            webview_rss_mb,
            webview_pss_mb,
            total_pss_mb: ((main_pss_mb + webview_pss_mb) * 10.0).round() / 10.0,
            child_process_count: child_count,
        })
    }

    #[cfg(not(target_os = "linux"))]
    {
        Ok(AppResourceUsage {
            main_rss_mb: 0.0,
            main_pss_mb: 0.0,
            webview_rss_mb: 0.0,
            webview_pss_mb: 0.0,
            total_pss_mb: 0.0,
            child_process_count: 0,
        })
    }
}

#[cfg(target_os = "linux")]
fn read_smaps_kb(pid: u32) -> (u64, u64) {
    let Ok(content) = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")) else {
        return (0, 0);
    };
    let mut rss = 0u64;
    let mut pss = 0u64;
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("Rss:") {
            rss = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("Pss:") {
            pss = rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
        }
    }
    (rss, pss)
}

#[tauri::command]
pub fn delete_game(state: State<'_, AppState>, game_id: String) -> Result<(), String> {
    state.db.delete_game(&game_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_game_artwork(
    state: State<'_, AppState>,
    game_id: String,
    asset_type: String,
    source_path: String,
) -> Result<(), String> {
    let (cached_path, dominant) = cache_and_analyze_image(
        Path::new(&source_path),
        &state.assets_dir,
        &game_id,
        &asset_type,
    )?;
    state
        .db
        .set_game_asset(
            &game_id,
            &asset_type,
            &cached_path,
            "manual",
            dominant.as_deref(),
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn add_launch_target(
    state: State<'_, AppState>,
    input: AddLaunchTargetInput,
) -> Result<GameLaunchTarget, String> {
    state.db.add_launch_target(input).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn toggle_launch_target(
    state: State<'_, AppState>,
    target_id: String,
    enabled: bool,
) -> Result<(), String> {
    state
        .db
        .toggle_launch_target(&target_id, enabled)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_launch_target(state: State<'_, AppState>, target_id: String) -> Result<(), String> {
    state
        .db
        .delete_launch_target(&target_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sync_library(state: State<'_, AppState>) -> Result<LibrarySyncReport, String> {
    let settings = state.db.list_settings().map_err(|e| e.to_string())?;
    let extra_dirs: Vec<String> = settings
        .get("library.scan_directories")
        .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok())
        .unwrap_or_default();
    let mut report = sync_steam_and_directories(&state.db, &state.assets_dir, &extra_dirs)?;

    let online_enabled = settings
        .get("privacy.online_metadata_enabled")
        .map(|v| v == "true")
        .unwrap_or(false);

    if online_enabled {
        let games = state.db.list_library_entries().map_err(|e| e.to_string())?;
        for g in games {
            if g.cover_path.is_none()
                && fetch_online_artwork_and_metadata(
                    &state.db,
                    &state.assets_dir,
                    &g.id,
                    &g.title,
                    false,
                )
                .await
                .unwrap_or(false)
            {
                report.games_updated += 1;
            }
        }
    }
    Ok(report)
}

#[tauri::command]
pub fn create_collection(
    state: State<'_, AppState>,
    name: String,
    description: Option<String>,
) -> Result<Collection, String> {
    state
        .db
        .create_collection(&name, description.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_collection(state: State<'_, AppState>, collection_id: String) -> Result<(), String> {
    state
        .db
        .delete_collection(&collection_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_global_tracking_paused(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    paused: bool,
) -> Result<TrackerStatusSnapshot, String> {
    let snap = state.tracker.set_globally_paused(&state.db, paused);
    let _ = app.emit("tracker://update", &snap);
    Ok(snap)
}

#[tauri::command]
pub fn add_playtime_adjustment(
    state: State<'_, AppState>,
    game_id: String,
    delta_seconds: i64,
    reason: String,
) -> Result<(), String> {
    if reason.trim().is_empty() {
        return Err("Adjustment reason cannot be empty".to_string());
    }
    state
        .db
        .add_playtime_adjustment(&PlaytimeAdjustment {
            id: Uuid::new_v4().to_string(),
            game_id,
            session_id: None,
            delta_seconds,
            reason: reason.trim().to_string(),
            created_at_utc: Utc::now(),
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn discard_session(state: State<'_, AppState>, session_id: String) -> Result<(), String> {
    state
        .db
        .discard_session(&session_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_session_duration(
    state: State<'_, AppState>,
    session_id: String,
    active_seconds: i64,
) -> Result<(), String> {
    state
        .db
        .update_session_duration(&session_id, active_seconds)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn add_process_exclusion(
    state: State<'_, AppState>,
    pattern: String,
    match_type: String,
    reason: Option<String>,
) -> Result<(), String> {
    state
        .db
        .add_process_exclusion(&pattern, &match_type, reason.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn remove_process_exclusion(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state
        .db
        .remove_process_exclusion(id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_analytics_report(
    state: State<'_, AppState>,
    range_key: String,
    custom_start: Option<String>,
    custom_end: Option<String>,
) -> Result<AnalyticsReport, String> {
    state
        .db
        .get_analytics_report(&range_key, custom_start.as_deref(), custom_end.as_deref())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn update_local_profile(
    state: State<'_, AppState>,
    input: UpdateProfileInput,
) -> Result<LocalProfile, String> {
    state
        .db
        .update_local_profile(input)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_app_setting(
    state: State<'_, AppState>,
    key: String,
    value: String,
) -> Result<(), String> {
    if key == "system.autostart" {
        autostart::set_autostart_enabled(value == "true")?;
    }
    state.db.set_setting(&key, &value).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn probe_running_processes(state: State<'_, AppState>) -> Result<ProcessProbeResult, String> {
    let procs = state
        .inspector
        .enumerate_processes()
        .map_err(|e| e.to_string())?;
    let sample_names = procs
        .iter()
        .take(10)
        .map(|p| p.executable_name.clone())
        .collect();
    Ok(ProcessProbeResult {
        process_count: procs.len(),
        sample_names,
        probed_at_utc: Utc::now().to_rfc3339(),
    })
}

#[tauri::command]
pub fn create_database_backup(state: State<'_, AppState>) -> Result<String, String> {
    let backup_dir = state
        .db_path
        .parent()
        .map(|p| p.join("backups"))
        .unwrap_or_else(|| PathBuf::from("backups"));
    let stamp = Utc::now().format("%Y%m%d_%H%M%S");
    let dest = backup_dir.join(format!("companion_backup_{}.db", stamp));
    state.db.backup_to(&dest).map_err(|e| e.to_string())?;
    Ok(dest.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn restore_database_backup(
    state: State<'_, AppState>,
    backup_path: String,
) -> Result<(), String> {
    state
        .db
        .restore_from(Path::new(&backup_path))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn export_library_data(
    state: State<'_, AppState>,
    format: String,
) -> Result<String, String> {
    let export_dir = state
        .db_path
        .parent()
        .map(|p| p.join("exports"))
        .unwrap_or_else(|| PathBuf::from("exports"));
    std::fs::create_dir_all(&export_dir).map_err(|e| e.to_string())?;
    let stamp = Utc::now().format("%Y%m%d_%H%M%S");

    if format.eq_ignore_ascii_case("csv") {
        let csv = state.db.export_sessions_csv().map_err(|e| e.to_string())?;
        let dest = export_dir.join(format!("sessions_{}.csv", stamp));
        std::fs::write(&dest, csv).map_err(|e| e.to_string())?;
        Ok(dest.to_string_lossy().into_owned())
    } else {
        let json = state.db.export_full_json().map_err(|e| e.to_string())?;
        let dest = export_dir.join(format!("library_export_{}.json", stamp));
        std::fs::write(&dest, json).map_err(|e| e.to_string())?;
        Ok(dest.to_string_lossy().into_owned())
    }
}

#[tauri::command]
pub fn pick_native_path(mode: String) -> Result<Option<String>, String> {
    #[cfg(target_os = "linux")]
    {
        let mut args: Vec<&str> = Vec::new();
        let title = match mode.as_str() {
            "directory" => {
                args.extend(["--file-selection", "--directory"]);
                "Select Directory"
            }
            "image" => {
                args.extend([
                    "--file-selection",
                    "--file-filter=Images | *.png *.jpg *.jpeg *.webp",
                ]);
                "Select Artwork Image"
            }
            "database" => {
                args.extend(["--file-selection", "--file-filter=SQLite DB | *.db"]);
                "Select Backup Database"
            }
            _ => {
                args.push("--file-selection");
                "Select Game Executable"
            }
        };
        args.push("--title");
        args.push(title);

        if let Ok(output) = std::process::Command::new("zenity").args(&args).output() {
            if output.status.success() {
                let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return Ok(if s.is_empty() { None } else { Some(s) });
            }
            return Ok(None);
        }

        // Fallback to kdialog on KDE/Plasma systems
        let k_arg = if mode == "directory" {
            "--getexistingdirectory"
        } else {
            "--getopenfilename"
        };
        if let Ok(output) = std::process::Command::new("kdialog").arg(k_arg).output() {
            if output.status.success() {
                let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
                return Ok(if s.is_empty() { None } else { Some(s) });
            }
            return Ok(None);
        }
        Err("No native file picker (zenity or kdialog) found; please enter the path directly.".to_string())
    }

    #[cfg(target_os = "windows")]
    {
        let script = if mode == "directory" {
            "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; if ($d.ShowDialog() -eq 'OK') { $d.SelectedPath }"
        } else {
            "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.OpenFileDialog; if ($d.ShowDialog() -eq 'OK') { $d.FileName }"
        };
        let output = std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", script])
            .output()
            .map_err(|e| e.to_string())?;
        if output.status.success() {
            let s = String::from_utf8_lossy(&output.stdout).trim().to_string();
            return Ok(if s.is_empty() { None } else { Some(s) });
        }
        Ok(None)
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        let _ = mode;
        Ok(None)
    }
}
