pub mod autostart;
pub mod commands;
pub mod discovery;
pub mod identity_service;
pub mod p2p_service;
pub mod social_commands;
pub mod state;
pub mod tracker_service;
pub mod tray;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{Manager, WindowEvent};
use tracing_subscriber::EnvFilter;
use ugc_db::Database;
use ugc_platform::create_process_inspector;

use crate::discovery::get_or_create_thumbnail;
use crate::identity_service::ensure_or_load_identity;
use crate::p2p_service::P2pController;
use crate::state::AppState;
use crate::tracker_service::{spawn_tracker_loop, TrackerController};

fn resolve_data_dir() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("universal-gaming-companion")
}

#[cfg(unix)]
fn try_signal_existing_instance(sock_path: &PathBuf) -> bool {
    use std::io::Write;
    use std::os::unix::net::UnixStream;
    if let Ok(mut stream) = UnixStream::connect(sock_path) {
        let _ = stream.write_all(b"SHOW\n");
        return true;
    }
    let _ = std::fs::remove_file(sock_path);
    false
}

#[cfg(unix)]
fn spawn_single_instance_listener(app: tauri::AppHandle, sock_path: PathBuf) {
    use std::io::Read;
    use std::os::unix::net::UnixListener;
    std::thread::spawn(move || {
        let _ = std::fs::remove_file(&sock_path);
        let Ok(listener) = UnixListener::bind(&sock_path) else {
            return;
        };
        for stream in listener.incoming().flatten() {
            let mut buf = [0u8; 16];
            let mut s = stream;
            let _ = s.read(&mut buf);
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }
    });
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((hi << 4) | lo) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .try_init();

    let data_dir = resolve_data_dir();
    let db_path = data_dir.join("companion.db");
    let assets_dir = data_dir.join("assets");
    let _ = std::fs::create_dir_all(&assets_dir);

    // Single-instance guard: if already running, signal it to focus its window and exit cleanly.
    #[cfg(unix)]
    if try_signal_existing_instance(&data_dir.join("instance.sock")) {
        return;
    }

    let db = Database::open(&db_path).expect("failed to initialize SQLite database");
    let recovered = db.recover_interrupted_sessions().unwrap_or(0);
    let inspector: Arc<dyn ugc_platform::ProcessInspector> = Arc::from(create_process_inspector());
    let tracker = Arc::new(TrackerController::new());
    let (id_info, signing_key) =
        ensure_or_load_identity(&db, &data_dir).expect("failed to initialize gamer identity");
    let p2p = Arc::new(P2pController::new(id_info, signing_key));

    let app_state = AppState {
        db: db.clone(),
        db_path,
        data_dir: data_dir.clone(),
        assets_dir,
        inspector: inspector.clone(),
        tracker: tracker.clone(),
        p2p: p2p.clone(),
        recovered_sessions_on_boot: recovered,
    };

    tauri::Builder::default()
        .manage(app_state)
        .register_uri_scheme_protocol("ugcasset", |ctx, request| {
            let state = ctx.app_handle().state::<AppState>();
            let is_thumb = request
                .uri()
                .query()
                .map(|q| q.contains("thumb=1"))
                .unwrap_or(false);
            let raw_path = request.uri().path();
            #[cfg(windows)]
            let cleaned = raw_path.trim_start_matches('/');
            #[cfg(not(windows))]
            let cleaned = raw_path;
            let decoded = percent_decode(cleaned);
            let requested = PathBuf::from(&decoded);

            // Security: only serve files inside our app's local assets directory.
            let canon_assets = std::fs::canonicalize(&state.assets_dir).ok();
            let canon_file = std::fs::canonicalize(&requested).ok();
            let allowed = match (canon_assets, canon_file) {
                (Some(root), Some(file)) if file.starts_with(&root) => Some(file),
                _ => None,
            };

            if let Some(file_path) = allowed {
                if is_thumb {
                    if let Some(thumb_bytes) = get_or_create_thumbnail(&state.assets_dir, &file_path) {
                        return tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", "image/jpeg")
                            .body(thumb_bytes)
                            .unwrap();
                    }
                }
                if let Ok(bytes) = std::fs::read(&file_path) {
                    let mime = match file_path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.to_ascii_lowercase())
                        .as_deref()
                    {
                        Some("jpg" | "jpeg") => "image/jpeg",
                        Some("webp") => "image/webp",
                        Some("svg") => "image/svg+xml",
                        _ => "image/png",
                    };
                    return tauri::http::Response::builder()
                        .status(200)
                        .header("Content-Type", mime)
                        .body(bytes)
                        .unwrap();
                }
            }

            tauri::http::Response::builder()
                .status(404)
                .body(Vec::new())
                .unwrap()
        })
        .setup(move |app| {
            let handle = app.handle().clone();
            #[cfg(unix)]
            spawn_single_instance_listener(handle.clone(), data_dir.join("instance.sock"));
            if std::env::args().any(|a| a == "--minimized") {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.hide();
                }
            }
            if let Err(e) = tray::setup_tray(&handle) {
                tracing::warn!("tray initialization skipped: {}", e);
            }
            spawn_tracker_loop(handle.clone(), db.clone(), inspector, tracker);
            // Keep P2P dormant unless user explicitly enabled it.
            if db
                .list_settings()
                .ok()
                .and_then(|s| s.get("p2p.enabled").cloned())
                .map(|v| v == "true")
                .unwrap_or(false)
            {
                let handle_p2p = handle.clone();
                let db_p2p = db.clone();
                let tracker_p2p = handle.state::<AppState>().tracker.clone();
                let p2p_ctrl = handle.state::<AppState>().p2p.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = p2p_ctrl.ensure_started(handle_p2p, db_p2p, tracker_p2p).await {
                        tracing::warn!("P2P startup deferred: {}", e);
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                let close_to_tray = state
                    .db
                    .list_settings()
                    .ok()
                    .and_then(|s| s.get("window.close_to_tray").cloned())
                    .map(|v| v == "true")
                    .unwrap_or(true);
                if close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    state.tracker.shutdown(&state.db);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap_state,
            commands::register_game,
            commands::fetch_game_online_artwork,
            commands::fetch_all_missing_artwork,
            commands::get_game_details,
            commands::update_game_metadata,
            commands::set_game_favorite,
            commands::delete_game,
            commands::set_game_artwork,
            commands::set_profile_avatar,
            commands::get_app_resource_usage,
            commands::add_launch_target,
            commands::toggle_launch_target,
            commands::delete_launch_target,
            commands::sync_library,
            commands::create_collection,
            commands::delete_collection,
            commands::set_global_tracking_paused,
            commands::add_playtime_adjustment,
            commands::discard_session,
            commands::update_session_duration,
            commands::add_process_exclusion,
            commands::remove_process_exclusion,
            commands::get_analytics_report,
            commands::update_local_profile,
            commands::set_app_setting,
            commands::probe_running_processes,
            commands::create_database_backup,
            commands::restore_database_backup,
            commands::export_library_data,
            commands::pick_native_path,
            social_commands::get_social_bootstrap,
            social_commands::set_peer_username,
            social_commands::generate_friend_invite,
            social_commands::export_encrypted_identity_backup,
            social_commands::import_encrypted_identity_backup,
            social_commands::revoke_identity_device,
            social_commands::set_p2p_enabled,
            social_commands::get_p2p_status,
            social_commands::search_dht_user,
            social_commands::send_friend_request,
            social_commands::respond_friend_request,
            social_commands::remove_friend,
            social_commands::block_peer,
            social_commands::unblock_peer,
            social_commands::upsert_sharing_permission,
            social_commands::sync_friend_now,
            social_commands::compare_with_friend,
            social_commands::get_friends_leaderboard,
            social_commands::create_gaming_circle,
            social_commands::invite_friend_to_circle,
            social_commands::join_gaming_circle_invite,
            social_commands::remove_circle_member,
            social_commands::leave_gaming_circle,
            social_commands::get_circle_dashboard,
            social_commands::sync_gaming_circle,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Universal Gaming Companion");
}
