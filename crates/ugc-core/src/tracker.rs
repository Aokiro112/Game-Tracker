use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};

use crate::domain::{
    GameInstallation, GameLaunchTarget, InstallSource, PauseReason, PlaySession, ProcessExclusion,
    ProcessSnapshot, SessionStatus,
};
use crate::matcher::match_process;
use crate::session::LiveSessionState;

#[derive(Debug, Clone)]
pub enum TrackerAction {
    SessionStarted {
        session: PlaySession,
        root_pid: u32,
        root_ppid: Option<u32>,
        root_exe_name: String,
        root_exe_path: Option<String>,
    },
    SessionHeartbeat {
        session: PlaySession,
        current_pids: Vec<(u32, Option<u32>, String, Option<String>)>,
    },
    SessionPaused {
        session_id: String,
        game_id: String,
        reason: PauseReason,
        paused_at_utc: DateTime<Utc>,
        duration_seconds: i64,
        active_duration_seconds: i64,
        pause_duration_seconds: i64,
    },
    SessionResumed {
        session_id: String,
        game_id: String,
        resumed_at_utc: DateTime<Utc>,
        duration_seconds: i64,
        active_duration_seconds: i64,
        pause_duration_seconds: i64,
    },
    SessionEnded {
        session: PlaySession,
    },
}

#[derive(Debug, Clone)]
pub struct TrackingConfig {
    pub exit_grace_period: Duration,
    pub heartbeat_interval: Duration,
    pub idle_timeout: Option<Duration>,
}

impl Default for TrackingConfig {
    fn default() -> Self {
        Self {
            exit_grace_period: Duration::from_secs(5),
            heartbeat_interval: Duration::from_secs(15),
            idle_timeout: None,
        }
    }
}

/// Pure, deterministic coordinator that transforms raw OS process snapshots into
/// verified session start/heartbeat/pause/resume/end actions.
pub struct TrackingCoordinator {
    /// Active sessions keyed by `game_id` so one game never produces duplicate concurrent sessions.
    sessions: HashMap<String, LiveSessionState>,
    last_db_heartbeat: HashMap<String, Instant>,
    idle_paused_games: HashSet<String>,
    globally_paused: bool,
}

impl Default for TrackingCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl TrackingCoordinator {
    pub fn new() -> Self {
        Self {
            sessions: HashMap::new(),
            last_db_heartbeat: HashMap::new(),
            idle_paused_games: HashSet::new(),
            globally_paused: false,
        }
    }

    pub fn is_globally_paused(&self) -> bool {
        self.globally_paused
    }

    pub fn active_sessions(&self) -> Vec<&LiveSessionState> {
        self.sessions.values().collect()
    }

    pub fn has_active_sessions(&self) -> bool {
        !self.sessions.is_empty()
    }

    pub fn set_globally_paused(
        &mut self,
        paused: bool,
        now_utc: DateTime<Utc>,
        now_mono: Instant,
    ) -> Vec<TrackerAction> {
        if self.globally_paused == paused {
            return Vec::new();
        }
        self.globally_paused = paused;
        let mut actions = Vec::new();
        for session in self.sessions.values_mut() {
            if paused {
                if session.status == SessionStatus::Active && session.pause(now_mono).is_ok() {
                    let rec = session.to_record(None, SessionStatus::Paused);
                    actions.push(TrackerAction::SessionPaused {
                        session_id: session.session_id.clone(),
                        game_id: session.game_id.clone(),
                        reason: PauseReason::UserManual,
                        paused_at_utc: now_utc,
                        duration_seconds: rec.duration_seconds,
                        active_duration_seconds: rec.active_duration_seconds,
                        pause_duration_seconds: rec.pause_duration_seconds,
                    });
                }
            } else if session.status == SessionStatus::Paused && session.resume(now_mono).is_ok() {
                self.idle_paused_games.remove(&session.game_id);
                let rec = session.to_record(None, SessionStatus::Active);
                actions.push(TrackerAction::SessionResumed {
                    session_id: session.session_id.clone(),
                    game_id: session.game_id.clone(),
                    resumed_at_utc: now_utc,
                    duration_seconds: rec.duration_seconds,
                    active_duration_seconds: rec.active_duration_seconds,
                    pause_duration_seconds: rec.pause_duration_seconds,
                });
            }
        }
        actions
    }

    /// Run one process-scan cycle.
    #[allow(clippy::too_many_arguments)]
    pub fn process_tick(
        &mut self,
        processes: &[ProcessSnapshot],
        targets: &[GameLaunchTarget],
        installations: &[GameInstallation],
        exclusions: &[ProcessExclusion],
        config: &TrackingConfig,
        user_idle: Option<Duration>,
        now_utc: DateTime<Utc>,
        now_mono: Instant,
    ) -> Vec<TrackerAction> {
        let mut actions = Vec::new();
        let proc_by_pid: HashMap<u32, &ProcessSnapshot> =
            processes.iter().map(|p| (p.pid, p)).collect();

        // 1. Advance existing sessions and detect exits.
        let mut ended_games = Vec::new();
        for (game_id, session) in self.sessions.iter_mut() {
            let should_end = session.advance_tick(
                processes,
                now_utc,
                now_mono,
                config.exit_grace_period,
            );

            if should_end {
                ended_games.push(game_id.clone());
                continue;
            }

            // Optional idle auto-pause / auto-resume (when globally active).
            if !self.globally_paused {
                if let (Some(timeout), Some(idle)) = (config.idle_timeout, user_idle) {
                    if idle >= timeout && session.status == SessionStatus::Active {
                        if session.pause(now_mono).is_ok() {
                            self.idle_paused_games.insert(game_id.clone());
                            let rec = session.to_record(None, SessionStatus::Paused);
                            actions.push(TrackerAction::SessionPaused {
                                session_id: session.session_id.clone(),
                                game_id: game_id.clone(),
                                reason: PauseReason::IdleTimeout,
                                paused_at_utc: now_utc,
                                duration_seconds: rec.duration_seconds,
                                active_duration_seconds: rec.active_duration_seconds,
                                pause_duration_seconds: rec.pause_duration_seconds,
                            });
                        }
                    } else if idle < timeout
                        && session.status == SessionStatus::Paused
                        && self.idle_paused_games.contains(game_id)
                        && session.resume(now_mono).is_ok()
                    {
                        self.idle_paused_games.remove(game_id);
                        let rec = session.to_record(None, SessionStatus::Active);
                        actions.push(TrackerAction::SessionResumed {
                            session_id: session.session_id.clone(),
                            game_id: game_id.clone(),
                            resumed_at_utc: now_utc,
                            duration_seconds: rec.duration_seconds,
                            active_duration_seconds: rec.active_duration_seconds,
                            pause_duration_seconds: rec.pause_duration_seconds,
                        });
                    }
                }
            }

            let due = self
                .last_db_heartbeat
                .get(game_id)
                .map(|last| now_mono.saturating_duration_since(*last) >= config.heartbeat_interval)
                .unwrap_or(true);
            if due {
                self.last_db_heartbeat.insert(game_id.clone(), now_mono);
                let current_pids = session
                    .tracked_pids
                    .iter()
                    .filter_map(|(pid, _)| {
                        proc_by_pid.get(pid).map(|p| {
                            (
                                p.pid,
                                p.ppid,
                                p.executable_name.clone(),
                                p.executable_path.clone(),
                            )
                        })
                    })
                    .collect();
                actions.push(TrackerAction::SessionHeartbeat {
                    session: session.to_record(None, session.status),
                    current_pids,
                });
            }
        }

        for game_id in ended_games {
            if let Some(session) = self.sessions.remove(&game_id) {
                self.last_db_heartbeat.remove(&game_id);
                self.idle_paused_games.remove(&game_id);
                actions.push(TrackerAction::SessionEnded {
                    session: session.to_record(Some(now_utc), SessionStatus::Completed),
                });
            }
        }

        // 2. If not globally paused, match running processes that are not already part of an active session.
        if !self.globally_paused {
            let mut already_tracked_pids: HashSet<(u32, u64)> = HashSet::new();
            for s in self.sessions.values() {
                already_tracked_pids.extend(&s.tracked_pids);
            }

            for proc in processes {
                if already_tracked_pids.contains(&(proc.pid, proc.start_token)) {
                    continue;
                }

                if let Some(candidate) = match_process(proc, targets, installations, exclusions) {
                    if let Some(existing) = self.sessions.get_mut(&candidate.game_id) {
                        // Same game running an additional helper/sibling process: attach it instead of creating a duplicate session.
                        existing.tracked_pids.insert((proc.pid, proc.start_token));
                        already_tracked_pids.insert((proc.pid, proc.start_token));
                        continue;
                    }

                    let source = candidate
                        .installation_id
                        .as_deref()
                        .and_then(|iid| installations.iter().find(|i| i.id == iid))
                        .map(|i| i.source)
                        .unwrap_or(InstallSource::Manual);

                    let mut session = LiveSessionState::start(
                        candidate.game_id.clone(),
                        candidate.installation_id,
                        Some(candidate.launch_target_id),
                        source,
                        candidate.detection_method,
                        (proc.pid, proc.start_token),
                        now_utc,
                        now_mono,
                    );
                    // Immediately fold any already-running child processes in this initial snapshot.
                    let _ = session.advance_tick(
                        processes,
                        now_utc,
                        now_mono,
                        config.exit_grace_period,
                    );
                    already_tracked_pids.extend(&session.tracked_pids);

                    let record = session.to_record(None, SessionStatus::Active);
                    self.last_db_heartbeat
                        .insert(candidate.game_id.clone(), now_mono);
                    self.sessions.insert(candidate.game_id, session);

                    actions.push(TrackerAction::SessionStarted {
                        session: record,
                        root_pid: proc.pid,
                        root_ppid: proc.ppid,
                        root_exe_name: proc.executable_name.clone(),
                        root_exe_path: proc.executable_path.clone(),
                    });
                }
            }
        }

        actions
    }

    /// Close all live sessions gracefully on application shutdown.
    pub fn shutdown_all(&mut self, now_utc: DateTime<Utc>, now_mono: Instant) -> Vec<PlaySession> {
        let mut closed = Vec::new();
        for (_, mut session) in self.sessions.drain() {
            let _ = session.advance_tick(&[], now_utc, now_mono, Duration::ZERO);
            closed.push(session.to_record(Some(now_utc), SessionStatus::Completed));
        }
        self.last_db_heartbeat.clear();
        self.idle_paused_games.clear();
        closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(id: &str, game_id: &str, path: &str, name: &str) -> GameLaunchTarget {
        GameLaunchTarget {
            id: id.to_string(),
            game_id: game_id.to_string(),
            installation_id: Some("inst-1".to_string()),
            label: "Default".to_string(),
            executable_path: path.to_string(),
            executable_name: name.to_string(),
            launch_args_pattern: None,
            parent_process_hint: None,
            priority: 10,
            is_primary: true,
            is_enabled: true,
            created_at_utc: Utc::now(),
        }
    }

    fn install() -> GameInstallation {
        GameInstallation {
            id: "inst-1".to_string(),
            game_id: "game-1".to_string(),
            source: InstallSource::Steam,
            external_id: Some("100".to_string()),
            install_dir: "/games/elden".to_string(),
            wine_prefix: None,
            compatibility_tool: None,
            is_present: true,
            discovered_at_utc: Utc::now(),
            last_verified_utc: None,
        }
    }

    #[test]
    fn coordinator_prevents_duplicate_sessions_and_handles_idle_pause() {
        let mut coord = TrackingCoordinator::new();
        let targets = vec![target("t-1", "game-1", "/games/elden/game.exe", "game.exe")];
        let installs = vec![install()];
        let config = TrackingConfig {
            exit_grace_period: Duration::from_secs(5),
            heartbeat_interval: Duration::from_secs(10),
            idle_timeout: Some(Duration::from_secs(60)),
        };

        let t0_utc = Utc::now();
        let t0 = Instant::now();

        // Two sibling/child processes matching the same game must yield ONE session.
        let procs = vec![
            ProcessSnapshot {
                pid: 10,
                ppid: Some(1),
                start_token: 1,
                executable_name: "game.exe".to_string(),
                executable_path: Some("/games/elden/game.exe".to_string()),
                cmdline: vec![],
                wine_prefix: None,
                steam_app_id: None,
            },
            ProcessSnapshot {
                pid: 11,
                ppid: Some(10),
                start_token: 2,
                executable_name: "game.exe".to_string(),
                executable_path: Some("/games/elden/game.exe".to_string()),
                cmdline: vec![],
                wine_prefix: None,
                steam_app_id: None,
            },
        ];

        let actions = coord.process_tick(
            &procs,
            &targets,
            &installs,
            &[],
            &config,
            Some(Duration::from_secs(0)),
            t0_utc,
            t0,
        );
        assert_eq!(
            actions
                .iter()
                .filter(|a| matches!(a, TrackerAction::SessionStarted { .. }))
                .count(),
            1
        );
        assert_eq!(coord.active_sessions().len(), 1);

        // User becomes idle past 60s -> session auto-pauses.
        let t1 = t0 + Duration::from_secs(70);
        let actions = coord.process_tick(
            &procs,
            &targets,
            &installs,
            &[],
            &config,
            Some(Duration::from_secs(65)),
            t0_utc + chrono::Duration::seconds(70),
            t1,
        );
        assert!(actions
            .iter()
            .any(|a| matches!(a, TrackerAction::SessionPaused { reason: PauseReason::IdleTimeout, .. })));

        // User returns -> session auto-resumes.
        let t2 = t1 + Duration::from_secs(30);
        let actions = coord.process_tick(
            &procs,
            &targets,
            &installs,
            &[],
            &config,
            Some(Duration::from_secs(1)),
            t0_utc + chrono::Duration::seconds(100),
            t2,
        );
        assert!(actions
            .iter()
            .any(|a| matches!(a, TrackerAction::SessionResumed { .. })));

        // Process exits -> waits grace period, then closes cleanly.
        let t3 = t2 + Duration::from_secs(2);
        let actions = coord.process_tick(
            &[],
            &targets,
            &installs,
            &[],
            &config,
            None,
            t0_utc + chrono::Duration::seconds(102),
            t3,
        );
        assert!(actions.is_empty());

        let t4 = t2 + Duration::from_secs(6);
        let actions = coord.process_tick(
            &[],
            &targets,
            &installs,
            &[],
            &config,
            None,
            t0_utc + chrono::Duration::seconds(106),
            t4,
        );
        let ended = actions.iter().find_map(|a| match a {
            TrackerAction::SessionEnded { session } => Some(session),
            _ => None,
        });
        let session = ended.expect("session should have ended after grace period");
        assert_eq!(session.active_duration_seconds, 76);
        assert_eq!(session.pause_duration_seconds, 30);
    }
}
