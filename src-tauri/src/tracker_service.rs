use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use tauri::{AppHandle, Emitter};
use ugc_core::{
    ActiveSessionInfo, SessionStatus, TrackerAction, TrackerStatusSnapshot, TrackingConfig,
    TrackingCoordinator,
};
use ugc_db::Database;
use ugc_platform::ProcessInspector;

pub struct TrackerController {
    pub coordinator: Mutex<TrackingCoordinator>,
}

impl Default for TrackerController {
    fn default() -> Self {
        Self::new()
    }
}

impl TrackerController {
    pub fn new() -> Self {
        Self {
            coordinator: Mutex::new(TrackingCoordinator::new()),
        }
    }

    pub fn snapshot(&self, db: &Database) -> TrackerStatusSnapshot {
        let settings = db.list_settings().unwrap_or_default();
        let tracking_enabled = settings
            .get("tracking.enabled")
            .map(|v| v == "true")
            .unwrap_or(true);

        let games: HashMap<String, String> = db
            .list_library_entries()
            .unwrap_or_default()
            .into_iter()
            .map(|g| (g.id, g.title))
            .collect();

        let guard = self.coordinator.lock().expect("tracker mutex poisoned");
        let now = Utc::now();
        let active_sessions = guard
            .active_sessions()
            .into_iter()
            .map(|s| {
                let record = s.to_record(None, s.status);
                ActiveSessionInfo {
                    session_id: s.session_id.clone(),
                    game_id: s.game_id.clone(),
                    game_title: games
                        .get(&s.game_id)
                        .cloned()
                        .unwrap_or_else(|| "Registered Game".to_string()),
                    status: s.status,
                    started_at_utc: s.started_at_utc,
                    active_duration_seconds: record.active_duration_seconds,
                    pause_duration_seconds: record.pause_duration_seconds,
                    tracked_pid_count: s.tracked_pids.len(),
                    installation_source: s.installation_source,
                }
            })
            .collect();

        let _ = now;
        TrackerStatusSnapshot {
            tracking_enabled,
            globally_paused: guard.is_globally_paused(),
            active_sessions,
        }
    }

    pub fn set_globally_paused(&self, db: &Database, paused: bool) -> TrackerStatusSnapshot {
        let actions = {
            let mut guard = self.coordinator.lock().expect("tracker mutex poisoned");
            guard.set_globally_paused(paused, Utc::now(), Instant::now())
        };
        apply_actions(db, &actions);
        self.snapshot(db)
    }

    pub fn shutdown(&self, db: &Database) {
        let closed = {
            let mut guard = self.coordinator.lock().expect("tracker mutex poisoned");
            guard.shutdown_all(Utc::now(), Instant::now())
        };
        for session in closed {
            let _ = db.finalize_session(&session);
        }
    }
}

pub fn spawn_tracker_loop(
    app: AppHandle,
    db: Database,
    inspector: Arc<dyn ProcessInspector>,
    controller: Arc<TrackerController>,
) {
    tauri::async_runtime::spawn(async move {
        let mut last_emit = Instant::now();
        loop {
            let settings = db.list_settings().unwrap_or_default();
            let tracking_enabled = settings
                .get("tracking.enabled")
                .map(|v| v == "true")
                .unwrap_or(true);
            let idle_ms: u64 = settings
                .get("tracking.poll_interval_idle_ms")
                .and_then(|v| v.parse().ok())
                .unwrap_or(2500)
                .clamp(1000, 15000);
            let active_ms: u64 = settings
                .get("tracking.poll_interval_active_ms")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1500)
                .clamp(800, 10000);
            let idle_detection = settings
                .get("tracking.idle_detection_enabled")
                .map(|v| v == "true")
                .unwrap_or(false);
            let idle_timeout_secs: u64 = settings
                .get("tracking.idle_timeout_seconds")
                .and_then(|v| v.parse().ok())
                .unwrap_or(300)
                .clamp(30, 3600);

            let has_active = if tracking_enabled {
                if let Ok(processes) = inspector.enumerate_processes() {
                    let targets = db.list_launch_targets().unwrap_or_default();
                    let installations = db.list_installations().unwrap_or_default();
                    let exclusions = db.list_process_exclusions().unwrap_or_default();

                    let config = TrackingConfig {
                        exit_grace_period: Duration::from_secs(5),
                        heartbeat_interval: Duration::from_secs(15),
                        idle_timeout: if idle_detection {
                            Some(Duration::from_secs(idle_timeout_secs))
                        } else {
                            None
                        },
                    };
                    let user_idle = if idle_detection {
                        inspector.user_idle_duration()
                    } else {
                        None
                    };

                    let (actions, active_now) = {
                        let mut guard = controller.coordinator.lock().expect("tracker mutex poisoned");
                        let actions = guard.process_tick(
                            &processes,
                            &targets,
                            &installations,
                            &exclusions,
                            &config,
                            user_idle,
                            Utc::now(),
                            Instant::now(),
                        );
                        (actions, guard.has_active_sessions())
                    };

                    let meaningful_change = actions.iter().any(|a| {
                        matches!(
                            a,
                            TrackerAction::SessionStarted { .. }
                                | TrackerAction::SessionPaused { .. }
                                | TrackerAction::SessionResumed { .. }
                                | TrackerAction::SessionEnded { .. }
                        )
                    });
                    apply_actions(&db, &actions);

                    if meaningful_change
                        || (active_now && last_emit.elapsed() >= Duration::from_secs(1))
                    {
                        last_emit = Instant::now();
                        let snap = controller.snapshot(&db);
                        let _ = app.emit("tracker://update", &snap);
                    }
                    active_now
                } else {
                    false
                }
            } else {
                false
            };

            let sleep_ms = if has_active { active_ms } else { idle_ms };
            tokio::time::sleep(Duration::from_millis(sleep_ms)).await;
        }
    });
}

fn apply_actions(db: &Database, actions: &[TrackerAction]) {
    for action in actions {
        match action {
            TrackerAction::SessionStarted {
                session,
                root_pid,
                root_ppid,
                root_exe_name,
                root_exe_path,
            } => {
                if let Err(e) = db.insert_session(session) {
                    tracing::error!("failed to insert session: {}", e);
                } else {
                    let _ = db.record_session_process(
                        &session.id,
                        *root_pid,
                        *root_ppid,
                        root_exe_name,
                        root_exe_path.as_deref(),
                        "primary",
                    );
                }
            }
            TrackerAction::SessionHeartbeat {
                session,
                current_pids,
            } => {
                let _ = db.update_session_heartbeat(
                    &session.id,
                    session.last_heartbeat_utc,
                    session.duration_seconds,
                    session.active_duration_seconds,
                    session.pause_duration_seconds,
                    session.status,
                );
                for (pid, ppid, name, path) in current_pids {
                    let _ = db.record_session_process(
                        &session.id,
                        *pid,
                        *ppid,
                        name,
                        path.as_deref(),
                        "child",
                    );
                }
            }
            TrackerAction::SessionPaused {
                session_id,
                reason,
                paused_at_utc,
                duration_seconds,
                active_duration_seconds,
                pause_duration_seconds,
                ..
            } => {
                let _ = db.record_session_pause(session_id, *reason, *paused_at_utc);
                let _ = db.update_session_heartbeat(
                    session_id,
                    *paused_at_utc,
                    *duration_seconds,
                    *active_duration_seconds,
                    *pause_duration_seconds,
                    SessionStatus::Paused,
                );
            }
            TrackerAction::SessionResumed {
                session_id,
                resumed_at_utc,
                duration_seconds,
                active_duration_seconds,
                pause_duration_seconds,
                ..
            } => {
                let _ = db.close_session_pause(session_id, *resumed_at_utc);
                let _ = db.update_session_heartbeat(
                    session_id,
                    *resumed_at_utc,
                    *duration_seconds,
                    *active_duration_seconds,
                    *pause_duration_seconds,
                    SessionStatus::Active,
                );
            }
            TrackerAction::SessionEnded { session } => {
                if let Err(e) = db.finalize_session(session) {
                    tracing::error!("failed to finalize session: {}", e);
                }
            }
        }
    }
}
