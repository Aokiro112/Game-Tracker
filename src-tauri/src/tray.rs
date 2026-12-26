use std::sync::Arc;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::state::AppState;

pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let open_item = MenuItem::with_id(app, "open", "Open Companion", true, None::<&str>)?;
    let toggle_pause =
        MenuItem::with_id(app, "toggle_pause", "Pause / Resume Tracking", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quit Companion", true, None::<&str>)?;

    let menu = Menu::with_items(app, &[&open_item, &toggle_pause, &quit_item])?;

    let mut builder = TrayIconBuilder::with_id("ugc-tray")
        .menu(&menu)
        .tooltip("Universal Gaming Companion")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            "toggle_pause" => {
                let state = app.state::<AppState>();
                let currently_paused = state.tracker.snapshot(&state.db).globally_paused;
                let snap = state
                    .tracker
                    .set_globally_paused(&state.db, !currently_paused);
                let _ = tauri::Emitter::emit(app, "tracker://update", &snap);
            }
            "quit" => {
                let state = app.state::<AppState>();
                state.tracker.shutdown(&state.db);
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    let _tray = builder.build(app)?;
    let _keep = Arc::new(());
    Ok(())
}
