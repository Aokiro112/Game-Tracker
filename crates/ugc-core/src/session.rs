use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::domain::{
    DetectionMethod, InstallSource, PlaySession, ProcessSnapshot, SessionStatus,
};
use crate::error::{CoreError, CoreResult};

/// Tracks an in-flight gaming session in memory using monotonic `Instant`
/// while persisting UTC timestamps and heartbeat checkpoints to SQLite.
#[derive(Debug, Clone)]
pub struct LiveSessionState {
    pub session_id: String,
    pub game_id: String,
    pub installation_id: Option<String>,
    pub launch_target_id: Option<String>,
    pub installation_source: InstallSource,
    pub detection_method: DetectionMethod,
    pub started_at_utc: DateTime<Utc>,
    pub last_heartbeat_utc: DateTime<Utc>,
    pub status: SessionStatus,
    pub tracked_pids: HashSet<(u32, u64)>,
    last_monotonic_tick: Instant,
    last_seen_process_at: Instant,
    active_accumulated: Duration,
    pause_accumulated: Duration,
}

impl LiveSessionState {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        game_id: String,
        installation_id: Option<String>,
        launch_target_id: Option<String>,
        installation_source: InstallSource,
        detection_method: DetectionMethod,
        root_pid: (u32, u64),
        now_utc: DateTime<Utc>,
        now_mono: Instant,
    ) -> Self {
        let mut tracked_pids = HashSet::new();
        tracked_pids.insert(root_pid);
        Self {
            session_id: Uuid::new_v4().to_string(),
            game_id,
            installation_id,
            launch_target_id,
            installation_source,
            detection_method,
            started_at_utc: now_utc,
            last_heartbeat_utc: now_utc,
            status: SessionStatus::Active,
            tracked_pids,
            last_monotonic_tick: now_mono,
            last_seen_process_at: now_mono,
            active_accumulated: Duration::ZERO,
            pause_accumulated: Duration::ZERO,
        }
    }

    /// Advance monotonic timers and update attached process tree (folding child/helper processes).
    /// Returns `true` if all processes have remained absent past `exit_grace_period`.
    pub fn advance_tick(
        &mut self,
        processes: &[ProcessSnapshot],
        now_utc: DateTime<Utc>,
        now_mono: Instant,
        exit_grace_period: Duration,
    ) -> bool {
        let delta = now_mono.saturating_duration_since(self.last_monotonic_tick);
        self.last_monotonic_tick = now_mono;

        match self.status {
            SessionStatus::Active => self.active_accumulated += delta,
            SessionStatus::Paused => self.pause_accumulated += delta,
            _ => {}
        }
        self.last_heartbeat_utc = now_utc;

        // Build pid -> snapshot index to fold descendant helper processes into this session.
        let active_set: HashMap<u32, &ProcessSnapshot> =
            processes.iter().map(|p| (p.pid, p)).collect();

        // Retain only still-alive tracked PIDs (checking both pid and start_token against PID reuse).
        self.tracked_pids
            .retain(|(pid, token)| active_set.get(pid).is_some_and(|p| p.start_token == *token));

        // Fold any child process whose parent is already part of this session.
        let mut added = true;
        while added {
            added = false;
            for proc in processes {
                if let Some(ppid) = proc.ppid {
                    let parent_is_tracked =
                        self.tracked_pids.iter().any(|(pid, _)| *pid == ppid);
                    let key = (proc.pid, proc.start_token);
                    if parent_is_tracked && !self.tracked_pids.contains(&key) {
                        self.tracked_pids.insert(key);
                        added = true;
                    }
                }
            }
        }

        if !self.tracked_pids.is_empty() {
            self.last_seen_process_at = now_mono;
            false
        } else {
            now_mono.saturating_duration_since(self.last_seen_process_at) >= exit_grace_period
        }
    }

    pub fn pause(&mut self, now_mono: Instant) -> CoreResult<()> {
        if self.status != SessionStatus::Active {
            return Err(CoreError::InvalidState(
                "can only pause an active session".to_string(),
            ));
        }
        let delta = now_mono.saturating_duration_since(self.last_monotonic_tick);
        self.active_accumulated += delta;
        self.last_monotonic_tick = now_mono;
        self.status = SessionStatus::Paused;
        Ok(())
    }

    pub fn resume(&mut self, now_mono: Instant) -> CoreResult<()> {
        if self.status != SessionStatus::Paused {
            return Err(CoreError::InvalidState(
                "can only resume a paused session".to_string(),
            ));
        }
        let delta = now_mono.saturating_duration_since(self.last_monotonic_tick);
        self.pause_accumulated += delta;
        self.last_monotonic_tick = now_mono;
        self.status = SessionStatus::Active;
        Ok(())
    }

    pub fn to_record(&self, ended_at_utc: Option<DateTime<Utc>>, final_status: SessionStatus) -> PlaySession {
        let active_secs = self.active_accumulated.as_secs() as i64;
        let pause_secs = self.pause_accumulated.as_secs() as i64;
        PlaySession {
            id: self.session_id.clone(),
            game_id: self.game_id.clone(),
            installation_id: self.installation_id.clone(),
            launch_target_id: self.launch_target_id.clone(),
            started_at_utc: self.started_at_utc,
            ended_at_utc,
            last_heartbeat_utc: self.last_heartbeat_utc,
            duration_seconds: active_secs + pause_secs,
            active_duration_seconds: active_secs,
            pause_duration_seconds: pause_secs,
            installation_source: self.installation_source,
            detection_method: self.detection_method,
            status: final_status,
            recovery_note: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc_snap(pid: u32, ppid: Option<u32>, token: u64) -> ProcessSnapshot {
        ProcessSnapshot {
            pid,
            ppid,
            start_token: token,
            executable_name: "game.exe".to_string(),
            executable_path: Some("/games/game.exe".to_string()),
            cmdline: vec![],
            wine_prefix: None,
            steam_app_id: None,
        }
    }

    #[test]
    fn folds_child_processes_and_respects_grace_period() {
        let t0_utc = Utc::now();
        let t0 = Instant::now();
        let mut session = LiveSessionState::start(
            "g-1".to_string(),
            None,
            None,
            InstallSource::Manual,
            DetectionMethod::ProcessPath,
            (100, 1),
            t0_utc,
            t0,
        );

        // Parent (100) spawns child (200)
        let t1 = t0 + Duration::from_secs(10);
        let should_end = session.advance_tick(
            &[proc_snap(100, Some(1), 1), proc_snap(200, Some(100), 2)],
            t0_utc + chrono::Duration::seconds(10),
            t1,
            Duration::from_secs(5),
        );
        assert!(!should_end);
        assert!(session.tracked_pids.contains(&(200, 2)));

        // Parent exits, child (200) remains alive -> session stays active!
        let t2 = t1 + Duration::from_secs(20);
        let should_end = session.advance_tick(
            &[proc_snap(200, Some(100), 2)],
            t0_utc + chrono::Duration::seconds(30),
            t2,
            Duration::from_secs(5),
        );
        assert!(!should_end);

        // Child exits, within grace period (2s < 5s) -> still not ended
        let t3 = t2 + Duration::from_secs(2);
        let should_end = session.advance_tick(
            &[],
            t0_utc + chrono::Duration::seconds(32),
            t3,
            Duration::from_secs(5),
        );
        assert!(!should_end);

        // Grace period elapsed (6s since last seen at t2) -> session closes
        let t4 = t2 + Duration::from_secs(6);
        let should_end = session.advance_tick(
            &[],
            t0_utc + chrono::Duration::seconds(36),
            t4,
            Duration::from_secs(5),
        );
        assert!(should_end);
        let record = session.to_record(Some(t0_utc + chrono::Duration::seconds(36)), SessionStatus::Completed);
        assert_eq!(record.active_duration_seconds, 36);
    }

    #[test]
    fn tracks_pause_separately_from_active_duration() {
        let t0_utc = Utc::now();
        let t0 = Instant::now();
        let mut session = LiveSessionState::start(
            "g-1".to_string(),
            None,
            None,
            InstallSource::Manual,
            DetectionMethod::ProcessPath,
            (100, 1),
            t0_utc,
            t0,
        );

        let t1 = t0 + Duration::from_secs(30);
        session.pause(t1).unwrap();

        let t2 = t1 + Duration::from_secs(15);
        session.resume(t2).unwrap();

        let t3 = t2 + Duration::from_secs(10);
        session.advance_tick(
            &[proc_snap(100, Some(1), 1)],
            t0_utc + chrono::Duration::seconds(55),
            t3,
            Duration::from_secs(5),
        );

        let record = session.to_record(Some(t0_utc + chrono::Duration::seconds(55)), SessionStatus::Completed);
        assert_eq!(record.active_duration_seconds, 40);
        assert_eq!(record.pause_duration_seconds, 15);
        assert_eq!(record.duration_seconds, 55);
    }
}
