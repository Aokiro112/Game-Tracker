use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use tauri::{AppHandle, Emitter};
use ugc_core::social::SharedActivityEvent;
use ugc_core::{
    ActiveSessionInfo, GameInstallation, GameLaunchTarget, ProcessExclusion, SessionStatus,
    TrackerAction, TrackerStatusSnapshot, TrackingConfig, TrackingCoordinator,
};
use ugc_db::Database;
use ugc_platform::ProcessInspector;
use uuid::Uuid;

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

        // Lightweight ID->title map query instead of full library join.
        let games: HashMap<String, String> = db.list_game_titles_map().unwrap_or_default();

        let guard = self.coordinator.lock().expect("tracker mutex poisoned");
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

struct CachedTrackerInputs {
    revision: u64,
    settings: HashMap<String, String>,
    targets: Vec<GameLaunchTarget>,
    installations: Vec<GameInstallation>,
    exclusions: Vec<ProcessExclusion>,
}

pub fn spawn_tracker_loop(
    app: AppHandle,
    db: Database,
    inspector: Arc<dyn ProcessInspector>,
    controller: Arc<TrackerController>,
) {
    tauri::async_runtime::spawn(async move {
        let mut last_emit = Instant::now();
        let mut last_tick_utc = Utc::now();
        let mut last_tick_mono = Instant::now();

        let mut cache = CachedTrackerInputs {
            revision: 0,
            settings: HashMap::new(),
            targets: Vec::new(),
            installations: Vec::new(),
            exclusions: Vec::new(),
        };

        loop {
            // Reload SQLite inputs ONLY when database revision bumped (zero DB reads on idle ticks).
            let cur_rev = db.revision();
            if cur_rev != cache.revision {
                cache.settings = db.list_settings().unwrap_or_default();
                cache.targets = db.list_launch_targets().unwrap_or_default();
                cache.installations = db.list_installations().unwrap_or_default();
                cache.exclusions = db.list_process_exclusions().unwrap_or_default();
                cache.revision = cur_rev;
            }

            let tracking_enabled = cache
                .settings
                .get("tracking.enabled")
                .map(|v| v == "true")
                .unwrap_or(true);
            let idle_ms: u64 = cache
                .settings
                .get("tracking.poll_interval_idle_ms")
                .and_then(|v| v.parse().ok())
                .unwrap_or(2500)
                .clamp(1000, 15000);
            let active_ms: u64 = cache
                .settings
                .get("tracking.poll_interval_active_ms")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1500)
                .clamp(800, 10000);
            let idle_detection = cache
                .settings
                .get("tracking.idle_detection_enabled")
                .map(|v| v == "true")
                .unwrap_or(false);
            let idle_timeout_secs: u64 = cache
                .settings
                .get("tracking.idle_timeout_seconds")
                .and_then(|v| v.parse().ok())
                .unwrap_or(300)
                .clamp(30, 3600);

            let now_utc = Utc::now();
            let now_mono = Instant::now();

            // OS Sleep / Resume guard: if wall-clock or monotonic clock jumped by >45s between polls,
            // do not credit system suspend downtime as active playtime.
            let wall_gap = (now_utc - last_tick_utc).num_seconds();
            let mono_gap = now_mono.saturating_duration_since(last_tick_mono).as_secs();
            let effective_mono = if wall_gap > 45 || mono_gap > 45 {
                tracing::info!(
                    "Detected OS sleep/suspend gap (wall={}s, mono={}s); clamping active delta to prevent downtime inflation.",
                    wall_gap,
                    mono_gap
                );
                last_tick_mono + Duration::from_millis(active_ms)
            } else {
                now_mono
            };
            last_tick_utc = now_utc;
            last_tick_mono = now_mono;

            let has_active = if tracking_enabled && !cache.targets.is_empty() {
                if let Ok(processes) = inspector.enumerate_processes() {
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
                            &cache.targets,
                            &cache.installations,
                            &cache.exclusions,
                            &config,
                            user_idle,
                            now_utc,
                            effective_mono,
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
                    record_local_session_activity(db, &session.game_id, "started_game", None);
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
                } else if session.active_duration_seconds >= 60 {
                    record_local_session_activity(
                        db,
                        &session.game_id,
                        "finished_session",
                        Some(session.active_duration_seconds),
                    );
                }
            }
        }
    }
}

fn record_local_session_activity(
    db: &Database,
    game_id: &str,
    event_type: &str,
    duration_seconds: Option<i64>,
) {
    let Ok(Some(game)) = db.get_game(game_id) else {
        return;
    };
    let peer_id = db
        .get_peer_identity()
        .ok()
        .flatten()
        .map(|(p, _)| p.peer_id)
        .unwrap_or_else(|| "local".to_string());
    let display_name = db
        .get_local_profile()
        .map(|p| p.display_name)
        .unwrap_or_else(|_| "Player".to_string());
    let evt = SharedActivityEvent {
        id: Uuid::new_v4().to_string(),
        actor_peer_id: peer_id,
        actor_display_name: display_name,
        event_type: event_type.to_string(),
        game_title: Some(game.title),
        detail_text: None,
        duration_seconds,
        group_id: None,
        visibility: "friends".to_string(),
        occurred_at_utc: Utc::now(),
        signature_b64: None,
        is_local: true,
    };
    let _ = db.record_activity_event(&evt);
}
