use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompletionStatus {
    Unplayed,
    Backlog,
    Playing,
    Completed,
    Paused,
    Dropped,
}

impl CompletionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Unplayed => "unplayed",
            Self::Backlog => "backlog",
            Self::Playing => "playing",
            Self::Completed => "completed",
            Self::Paused => "paused",
            Self::Dropped => "dropped",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "backlog" => Self::Backlog,
            "playing" => Self::Playing,
            "completed" => Self::Completed,
            "paused" => Self::Paused,
            "dropped" => Self::Dropped,
            _ => Self::Unplayed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallSource {
    Manual,
    Steam,
    Epic,
    Gog,
    Heroic,
    Lutris,
    Emulator,
    Other,
}

impl InstallSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Steam => "steam",
            Self::Epic => "epic",
            Self::Gog => "gog",
            Self::Heroic => "heroic",
            Self::Lutris => "lutris",
            Self::Emulator => "emulator",
            Self::Other => "other",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "steam" => Self::Steam,
            "epic" => Self::Epic,
            "gog" => Self::Gog,
            "heroic" => Self::Heroic,
            "lutris" => Self::Lutris,
            "emulator" => Self::Emulator,
            "other" => Self::Other,
            _ => Self::Manual,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectionMethod {
    ProcessPath,
    ProcessNameDir,
    CmdlineMatch,
    WineProton,
    Manual,
}

impl DetectionMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ProcessPath => "process_path",
            Self::ProcessNameDir => "process_name_dir",
            Self::CmdlineMatch => "cmdline_match",
            Self::WineProton => "wine_proton",
            Self::Manual => "manual",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Active,
    Paused,
    Completed,
    Recovered,
    Discarded,
}

impl SessionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Recovered => "recovered",
            Self::Discarded => "discarded",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "active" => Self::Active,
            "paused" => Self::Paused,
            "recovered" => Self::Recovered,
            "discarded" => Self::Discarded,
            _ => Self::Completed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessRole {
    Primary,
    Child,
    Sibling,
    Wrapper,
}

impl ProcessRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Primary => "primary",
            Self::Child => "child",
            Self::Sibling => "sibling",
            Self::Wrapper => "wrapper",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PauseReason {
    UserManual,
    IdleTimeout,
    ProcessSuspended,
}

impl PauseReason {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::UserManual => "user_manual",
            Self::IdleTimeout => "idle_timeout",
            Self::ProcessSuspended => "process_suspended",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Game {
    pub id: String,
    pub title: String,
    pub sort_title: String,
    pub description: Option<String>,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    pub release_date: Option<String>,
    pub completion_status: CompletionStatus,
    pub personal_rating: Option<i64>,
    pub personal_notes: Option<String>,
    pub playtime_goal_seconds: Option<i64>,
    pub completed_at_utc: Option<DateTime<Utc>>,
    pub is_favorite: bool,
    pub is_hidden: bool,
    pub created_at_utc: DateTime<Utc>,
    pub updated_at_utc: DateTime<Utc>,
}

impl Game {
    pub fn new(title: impl Into<String>) -> Self {
        let title = title.into();
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            sort_title: title.to_ascii_lowercase(),
            title,
            description: None,
            developer: None,
            publisher: None,
            release_date: None,
            completion_status: CompletionStatus::Unplayed,
            personal_rating: None,
            personal_notes: None,
            playtime_goal_seconds: None,
            completed_at_utc: None,
            is_favorite: false,
            is_hidden: false,
            created_at_utc: now,
            updated_at_utc: now,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameInstallation {
    pub id: String,
    pub game_id: String,
    pub source: InstallSource,
    pub external_id: Option<String>,
    pub install_dir: String,
    pub wine_prefix: Option<String>,
    pub compatibility_tool: Option<String>,
    pub is_present: bool,
    pub discovered_at_utc: DateTime<Utc>,
    pub last_verified_utc: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLaunchTarget {
    pub id: String,
    pub game_id: String,
    pub installation_id: Option<String>,
    pub label: String,
    pub executable_path: String,
    pub executable_name: String,
    pub launch_args_pattern: Option<String>,
    pub parent_process_hint: Option<String>,
    pub priority: i32,
    pub is_primary: bool,
    pub is_enabled: bool,
    pub created_at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaySession {
    pub id: String,
    pub game_id: String,
    pub installation_id: Option<String>,
    pub launch_target_id: Option<String>,
    pub started_at_utc: DateTime<Utc>,
    pub ended_at_utc: Option<DateTime<Utc>>,
    pub last_heartbeat_utc: DateTime<Utc>,
    pub duration_seconds: i64,
    pub active_duration_seconds: i64,
    pub pause_duration_seconds: i64,
    pub installation_source: InstallSource,
    pub detection_method: DetectionMethod,
    pub status: SessionStatus,
    pub recovery_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaytimeAdjustment {
    pub id: String,
    pub game_id: String,
    pub session_id: Option<String>,
    pub delta_seconds: i64,
    pub reason: String,
    pub created_at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub color: Option<String>,
    pub sort_order: i32,
    pub game_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameAsset {
    pub id: String,
    pub game_id: String,
    pub asset_type: String,
    pub local_path: String,
    pub source: String,
    pub dominant_color: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalProfile {
    pub display_name: String,
    pub avatar_path: Option<String>,
    pub bio: Option<String>,
    pub featured_game_ids: Vec<String>,
    pub card_theme: String,
    pub updated_at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExclusionMatchType {
    ExecutableName,
    PathPrefix,
    CmdlineContains,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessExclusion {
    pub id: i64,
    pub pattern: String,
    pub match_type: ExclusionMatchType,
    pub reason: Option<String>,
    pub is_system_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessSnapshot {
    pub pid: u32,
    pub ppid: Option<u32>,
    pub start_token: u64,
    pub executable_name: String,
    pub executable_path: Option<String>,
    pub cmdline: Vec<String>,
    pub wine_prefix: Option<String>,
    pub steam_app_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameLibraryEntry {
    pub id: String,
    pub title: String,
    pub completion_status: CompletionStatus,
    pub is_favorite: bool,
    pub personal_rating: Option<i64>,
    pub primary_source: InstallSource,
    pub total_playtime_seconds: i64,
    pub session_count: i64,
    pub last_played_utc: Option<DateTime<Utc>>,
    pub cover_path: Option<String>,
    pub hero_path: Option<String>,
    pub dominant_color: Option<String>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub collection_ids: Vec<String>,
    pub is_running: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDetails {
    pub game: Game,
    pub installations: Vec<GameInstallation>,
    pub launch_targets: Vec<GameLaunchTarget>,
    pub sessions: Vec<PlaySession>,
    pub adjustments: Vec<PlaytimeAdjustment>,
    pub assets: Vec<GameAsset>,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub collection_ids: Vec<String>,
    pub total_playtime_seconds: i64,
    pub first_played_utc: Option<DateTime<Utc>>,
    pub last_played_utc: Option<DateTime<Utc>>,
    pub session_count: i64,
    pub average_session_seconds: i64,
    pub longest_session_seconds: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySummaryStats {
    pub total_games: i64,
    pub total_games_played: i64,
    pub total_games_unplayed: i64,
    pub total_completed_games: i64,
    pub total_playtime_seconds: i64,
    pub total_sessions: i64,
    pub average_session_seconds: i64,
    pub longest_session_seconds: i64,
    pub active_sessions_count: i64,
    pub weekly_playtime_seconds: i64,
    pub monthly_playtime_seconds: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveSessionInfo {
    pub session_id: String,
    pub game_id: String,
    pub game_title: String,
    pub status: SessionStatus,
    pub started_at_utc: DateTime<Utc>,
    pub active_duration_seconds: i64,
    pub pause_duration_seconds: i64,
    pub tracked_pid_count: usize,
    pub installation_source: InstallSource,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerStatusSnapshot {
    pub tracking_enabled: bool,
    pub globally_paused: bool,
    pub active_sessions: Vec<ActiveSessionInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyPlayPoint {
    pub date: String,
    pub seconds: i64,
    pub sessions: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameRankingEntry {
    pub game_id: String,
    pub title: String,
    pub cover_path: Option<String>,
    pub primary_source: InstallSource,
    pub total_seconds: i64,
    pub session_count: i64,
    pub average_session_seconds: i64,
    pub last_played_utc: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MasteryTierSummary {
    pub diamond: i64,
    pub platinum: i64,
    pub gold: i64,
    pub silver: i64,
    pub bronze: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreakStats {
    pub current_streak_days: i64,
    pub longest_streak_days: i64,
    pub streak_start_date: Option<String>,
    pub streak_end_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyticsReport {
    pub range_key: String,
    pub range_total_seconds: i64,
    pub range_sessions: i64,
    pub range_games_played: i64,
    pub most_played_title: Option<String>,
    pub daily_series: Vec<DailyPlayPoint>,
    pub heatmap_90_days: Vec<DailyPlayPoint>,
    pub streaks: StreakStats,
    pub mastery_tiers: MasteryTierSummary,
    pub top_games_by_time: Vec<GameRankingEntry>,
    pub top_games_by_avg_session: Vec<GameRankingEntry>,
    pub top_games_by_frequency: Vec<GameRankingEntry>,
    pub xp_total: i64,
    pub level: i64,
    pub xp_into_level: i64,
    pub xp_for_next_level: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySyncReport {
    pub steam_libraries_checked: usize,
    pub games_discovered: usize,
    pub games_updated: usize,
    pub scan_dirs_checked: usize,
    pub standalone_discovered: usize,
    pub notes: Vec<String>,
}
