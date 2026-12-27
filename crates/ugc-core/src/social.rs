use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Duration, Utc};
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

use crate::domain::{CompletionStatus, GameLibraryEntry, LibrarySummaryStats, LocalProfile};
use crate::error::{CoreError, CoreResult};
use crate::identity::{
    derive_gamer_id, derive_identity_fingerprint, derive_libp2p_peer_id, sign_payload,
    verify_payload_signature, ACTIVITY_DOMAIN_SEP, DISCOVERY_DOMAIN_SEP, FRIEND_REQ_DOMAIN_SEP,
    GROUP_STATE_DOMAIN_SEP, SNAPSHOT_DOMAIN_SEP,
};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;

pub const MAX_AVATAR_B64_LEN: usize = 96 * 1024;
pub const MAX_SHARED_GAMES: usize = 500;
pub const MAX_SHARED_ACTIVITY: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SharingVisibility {
    Private,
    Friends,
    SelectedFriends,
    SpecificCircles,
}

impl SharingVisibility {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Private => "private",
            Self::Friends => "friends",
            Self::SelectedFriends => "selected_friends",
            Self::SpecificCircles => "specific_circles",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "private" => Self::Private,
            "selected_friends" => Self::SelectedFriends,
            "specific_circles" => Self::SpecificCircles,
            _ => Self::Friends,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharingPermission {
    pub id: String,
    pub scope_type: String,
    pub target_id: String,
    pub visibility: SharingVisibility,
    pub share_display_name: bool,
    pub share_avatar: bool,
    pub share_bio: bool,
    pub share_total_playtime: bool,
    pub share_games_played: bool,
    pub share_favorite_games: bool,
    pub share_most_played: bool,
    pub share_completed_games: bool,
    pub share_individual_game_playtime: bool,
    pub share_currently_playing: bool,
    pub share_gaming_activity: bool,
    pub share_milestones: bool,
    pub revoked: bool,
    pub updated_at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeerConnectionStatus {
    Direct,
    Relayed,
    HolePunching,
    Connecting,
    Offline,
    Unreachable,
}

impl PeerConnectionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Relayed => "relayed",
            Self::HolePunching => "hole_punching",
            Self::Connecting => "connecting",
            Self::Offline => "offline",
            Self::Unreachable => "unreachable",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "direct" => Self::Direct,
            "relayed" => Self::Relayed,
            "hole_punching" => Self::HolePunching,
            "connecting" => Self::Connecting,
            "unreachable" => Self::Unreachable,
            _ => Self::Offline,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendContact {
    pub peer_id: String,
    pub public_key_b64: String,
    pub identity_fingerprint: String,
    pub gamer_id: String,
    pub username: Option<String>,
    pub display_name: String,
    pub avatar_b64: Option<String>,
    pub bio: Option<String>,
    pub connection_status: PeerConnectionStatus,
    pub last_seen_addrs: Vec<String>,
    pub last_sync_utc: Option<DateTime<Utc>>,
    pub added_at_utc: DateTime<Utc>,
    pub updated_at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendRequestRecord {
    pub id: String,
    pub direction: String,
    pub peer_id: String,
    pub public_key_b64: String,
    pub identity_fingerprint: String,
    pub gamer_id: String,
    pub username: Option<String>,
    pub display_name: String,
    pub message: Option<String>,
    pub invite_code: Option<String>,
    pub status: String,
    pub signature_b64: String,
    pub created_at_utc: DateTime<Utc>,
    pub updated_at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedPeer {
    pub peer_id: String,
    pub username: Option<String>,
    pub display_name: Option<String>,
    pub reason: Option<String>,
    pub blocked_at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedGameStat {
    pub title_key: String,
    pub title: String,
    pub playtime_seconds: i64,
    pub completion_status: CompletionStatus,
    pub is_favorite: bool,
    pub last_played_utc: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedActivityEvent {
    pub id: String,
    pub actor_peer_id: String,
    pub actor_display_name: String,
    pub event_type: String,
    pub game_title: Option<String>,
    pub detail_text: Option<String>,
    pub duration_seconds: Option<i64>,
    pub group_id: Option<String>,
    pub visibility: String,
    pub occurred_at_utc: DateTime<Utc>,
    pub signature_b64: Option<String>,
    pub is_local: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedProfileSnapshot {
    pub version: u32,
    pub peer_id: String,
    pub public_key_b64: String,
    pub gamer_id: String,
    pub identity_fingerprint: String,
    pub username: Option<String>,
    pub snapshot_version: i64,
    pub generated_at_utc: DateTime<Utc>,
    pub display_name: Option<String>,
    pub avatar_b64: Option<String>,
    pub bio: Option<String>,
    pub total_playtime_seconds: Option<i64>,
    pub weekly_playtime_seconds: Option<i64>,
    pub monthly_playtime_seconds: Option<i64>,
    pub average_session_seconds: Option<i64>,
    pub current_streak_days: Option<i64>,
    pub games_played_count: Option<i64>,
    pub completed_games_count: Option<i64>,
    pub currently_playing_title: Option<String>,
    pub favorite_games: Vec<String>,
    pub most_played_games: Vec<SharedGameStat>,
    pub shared_games: Vec<SharedGameStat>,
    pub milestones: Vec<String>,
    pub recent_activity: Vec<SharedActivityEvent>,
    pub signature_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedDiscoveryRecord {
    pub record_key: String,
    pub peer_id: String,
    pub username: Option<String>,
    pub gamer_id: String,
    pub identity_fingerprint: String,
    pub public_key_b64: String,
    pub addrs: Vec<String>,
    pub issued_at_utc: DateTime<Utc>,
    pub expires_at_utc: DateTime<Utc>,
    pub signature_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedFriendRequestMsg {
    pub request_id: String,
    pub peer_id: String,
    pub public_key_b64: String,
    pub identity_fingerprint: String,
    pub gamer_id: String,
    pub username: Option<String>,
    pub display_name: String,
    pub message: Option<String>,
    pub addrs: Vec<String>,
    pub issued_at_utc: DateTime<Utc>,
    pub signature_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GamingGroup {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub artwork_b64: Option<String>,
    pub accent_color: String,
    pub creator_peer_id: String,
    pub state_version: i64,
    pub state_updated_at_utc: DateTime<Utc>,
    pub invite_code: Option<String>,
    pub joined_at_utc: DateTime<Utc>,
    pub is_left: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMemberRecord {
    pub group_id: String,
    pub peer_id: String,
    pub public_key_b64: String,
    pub display_name: String,
    pub username: Option<String>,
    pub gamer_id: String,
    pub role: String,
    pub membership_status: String,
    pub version: i64,
    pub updated_at_utc: DateTime<Utc>,
    pub signature_b64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignedGroupState {
    pub group: GamingGroup,
    pub members: Vec<GroupMemberRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupMemberSummary {
    pub member: GroupMemberRecord,
    pub total_playtime_seconds: i64,
    pub weekly_playtime_seconds: i64,
    pub monthly_playtime_seconds: i64,
    pub games_played_count: i64,
    pub completed_games_count: i64,
    pub currently_playing_title: Option<String>,
    pub last_sync_utc: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameOverlapEntry {
    pub title_key: String,
    pub title: String,
    pub total_group_seconds: i64,
    pub player_count: usize,
    pub played_by_all: bool,
    pub players: Vec<GameOverlapPlayer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameOverlapPlayer {
    pub peer_id: String,
    pub display_name: String,
    pub playtime_seconds: i64,
    pub completion_status: CompletionStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupDashboard {
    pub group: GamingGroup,
    pub member_count: usize,
    pub combined_playtime_seconds: i64,
    pub combined_weekly_seconds: i64,
    pub combined_monthly_seconds: i64,
    pub members: Vec<GroupMemberSummary>,
    pub most_played_games: Vec<GameOverlapEntry>,
    pub games_played_by_everyone: Vec<GameOverlapEntry>,
    pub recent_activity: Vec<SharedActivityEvent>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendComparisonResult {
    pub friend: FriendContact,
    pub snapshot: Option<SharedProfileSnapshot>,
    pub local_total_seconds: i64,
    pub local_weekly_seconds: i64,
    pub local_monthly_seconds: i64,
    pub local_completed_games: i64,
    pub local_avg_session_seconds: i64,
    pub local_streak_days: i64,
    pub shared_game_comparisons: Vec<GameComparisonRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameComparisonRow {
    pub title_key: String,
    pub title: String,
    pub local_seconds: i64,
    pub friend_seconds: i64,
    pub combined_seconds: i64,
    pub local_status: Option<CompletionStatus>,
    pub friend_status: CompletionStatus,
}

pub fn normalize_game_title_key(title: &str) -> String {
    title
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || c.is_ascii_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

pub fn build_signed_discovery_record(
    signing_key: &SigningKey,
    username: Option<String>,
    addrs: Vec<String>,
    ttl_hours: i64,
) -> CoreResult<SignedDiscoveryRecord> {
    let vk = signing_key.verifying_key();
    let peer_id = derive_libp2p_peer_id(&vk);
    let public_key_b64 = B64.encode(vk.as_bytes());
    let gamer_id = derive_gamer_id(&vk);
    let identity_fingerprint = derive_identity_fingerprint(&vk);
    let issued_at_utc = Utc::now();
    let expires_at_utc = issued_at_utc + Duration::hours(ttl_hours.clamp(1, 168));
    let record_key = match &username {
        Some(u) => format!("username:@{u}"),
        None => format!("peer:{peer_id}"),
    };

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Body<'a> {
        record_key: &'a str,
        peer_id: &'a str,
        username: &'a Option<String>,
        gamer_id: &'a str,
        addrs: &'a [String],
        issued_at_utc: &'a DateTime<Utc>,
        expires_at_utc: &'a DateTime<Utc>,
    }
    let body = Body {
        record_key: &record_key,
        peer_id: &peer_id,
        username: &username,
        gamer_id: &gamer_id,
        addrs: &addrs,
        issued_at_utc: &issued_at_utc,
        expires_at_utc: &expires_at_utc,
    };
    let canonical = serde_json::to_vec(&body)?;
    let signature_b64 = sign_payload(signing_key, DISCOVERY_DOMAIN_SEP, &canonical);

    Ok(SignedDiscoveryRecord {
        record_key,
        peer_id,
        username,
        gamer_id,
        identity_fingerprint,
        public_key_b64,
        addrs,
        issued_at_utc,
        expires_at_utc,
        signature_b64,
    })
}

pub fn verify_discovery_record(rec: &SignedDiscoveryRecord) -> CoreResult<()> {
    if rec.expires_at_utc < Utc::now() {
        return Err(CoreError::Validation("discovery record has expired".to_string()));
    }
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Body<'a> {
        record_key: &'a str,
        peer_id: &'a str,
        username: &'a Option<String>,
        gamer_id: &'a str,
        addrs: &'a [String],
        issued_at_utc: &'a DateTime<Utc>,
        expires_at_utc: &'a DateTime<Utc>,
    }
    let body = Body {
        record_key: &rec.record_key,
        peer_id: &rec.peer_id,
        username: &rec.username,
        gamer_id: &rec.gamer_id,
        addrs: &rec.addrs,
        issued_at_utc: &rec.issued_at_utc,
        expires_at_utc: &rec.expires_at_utc,
    };
    let canonical = serde_json::to_vec(&body)?;
    verify_payload_signature(
        &rec.public_key_b64,
        Some(&rec.peer_id),
        DISCOVERY_DOMAIN_SEP,
        &canonical,
        &rec.signature_b64,
    )
}

pub fn sign_friend_request(
    signing_key: &SigningKey,
    request_id: &str,
    username: Option<String>,
    display_name: &str,
    message: Option<String>,
    addrs: Vec<String>,
) -> CoreResult<SignedFriendRequestMsg> {
    let vk = signing_key.verifying_key();
    let peer_id = derive_libp2p_peer_id(&vk);
    let public_key_b64 = B64.encode(vk.as_bytes());
    let identity_fingerprint = derive_identity_fingerprint(&vk);
    let gamer_id = derive_gamer_id(&vk);
    let issued_at_utc = Utc::now();

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Body<'a> {
        request_id: &'a str,
        peer_id: &'a str,
        gamer_id: &'a str,
        username: &'a Option<String>,
        display_name: &'a str,
        message: &'a Option<String>,
        issued_at_utc: &'a DateTime<Utc>,
    }
    let body = Body {
        request_id,
        peer_id: &peer_id,
        gamer_id: &gamer_id,
        username: &username,
        display_name,
        message: &message,
        issued_at_utc: &issued_at_utc,
    };
    let canonical = serde_json::to_vec(&body)?;
    let signature_b64 = sign_payload(signing_key, FRIEND_REQ_DOMAIN_SEP, &canonical);

    Ok(SignedFriendRequestMsg {
        request_id: request_id.to_string(),
        peer_id,
        public_key_b64,
        identity_fingerprint,
        gamer_id,
        username,
        display_name: display_name.to_string(),
        message,
        addrs,
        issued_at_utc,
        signature_b64,
    })
}

pub fn verify_friend_request(msg: &SignedFriendRequestMsg) -> CoreResult<()> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Body<'a> {
        request_id: &'a str,
        peer_id: &'a str,
        gamer_id: &'a str,
        username: &'a Option<String>,
        display_name: &'a str,
        message: &'a Option<String>,
        issued_at_utc: &'a DateTime<Utc>,
    }
    let body = Body {
        request_id: &msg.request_id,
        peer_id: &msg.peer_id,
        gamer_id: &msg.gamer_id,
        username: &msg.username,
        display_name: &msg.display_name,
        message: &msg.message,
        issued_at_utc: &msg.issued_at_utc,
    };
    let canonical = serde_json::to_vec(&body)?;
    verify_payload_signature(
        &msg.public_key_b64,
        Some(&msg.peer_id),
        FRIEND_REQ_DOMAIN_SEP,
        &canonical,
        &msg.signature_b64,
    )
}

/// Build a signed, permission-filtered profile snapshot.
/// NEVER includes local executable paths, installation directories, OS usernames, or raw SQLite rows.
#[allow(clippy::too_many_arguments)]
pub fn build_filtered_snapshot(
    signing_key: &SigningKey,
    username: Option<String>,
    profile: &LocalProfile,
    avatar_b64: Option<String>,
    summary: &LibrarySummaryStats,
    streak_days: i64,
    games: &[GameLibraryEntry],
    currently_playing_title: Option<String>,
    recent_activity: &[SharedActivityEvent],
    permission: &SharingPermission,
    snapshot_version: i64,
    is_member_of_allowed_circle: bool,
) -> CoreResult<SharedProfileSnapshot> {
    let vk = signing_key.verifying_key();
    let peer_id = derive_libp2p_peer_id(&vk);
    let public_key_b64 = B64.encode(vk.as_bytes());
    let gamer_id = derive_gamer_id(&vk);
    let identity_fingerprint = derive_identity_fingerprint(&vk);
    let generated_at_utc = Utc::now();

    let allowed = !permission.revoked
        && match permission.visibility {
            SharingVisibility::Private => false,
            SharingVisibility::Friends | SharingVisibility::SelectedFriends => true,
            SharingVisibility::SpecificCircles => is_member_of_allowed_circle,
        };

    let mut most_played_games: Vec<SharedGameStat> = Vec::new();
    let mut shared_games: Vec<SharedGameStat> = Vec::new();
    let mut favorite_games: Vec<String> = Vec::new();
    let mut milestones: Vec<String> = Vec::new();

    if allowed {
        if permission.share_favorite_games {
            favorite_games = games
                .iter()
                .filter(|g| g.is_favorite)
                .take(25)
                .map(|g| g.title.clone())
                .collect();
        }

        let mut sorted_by_time: Vec<&GameLibraryEntry> = games.iter().collect();
        sorted_by_time.sort_by(|a, b| b.total_playtime_seconds.cmp(&a.total_playtime_seconds));

        if permission.share_most_played {
            most_played_games = sorted_by_time
                .iter()
                .filter(|g| g.total_playtime_seconds > 0)
                .take(10)
                .map(|g| SharedGameStat {
                    title_key: normalize_game_title_key(&g.title),
                    title: g.title.clone(),
                    playtime_seconds: if permission.share_individual_game_playtime {
                        g.total_playtime_seconds
                    } else {
                        0
                    },
                    completion_status: g.completion_status,
                    is_favorite: g.is_favorite,
                    last_played_utc: g.last_played_utc,
                })
                .collect();
        }

        if permission.share_individual_game_playtime || permission.share_games_played {
            shared_games = sorted_by_time
                .into_iter()
                .take(MAX_SHARED_GAMES)
                .map(|g| SharedGameStat {
                    title_key: normalize_game_title_key(&g.title),
                    title: g.title.clone(),
                    playtime_seconds: if permission.share_individual_game_playtime {
                        g.total_playtime_seconds
                    } else {
                        0
                    },
                    completion_status: g.completion_status,
                    is_favorite: g.is_favorite,
                    last_played_utc: g.last_played_utc,
                })
                .collect();
        }

        if permission.share_milestones {
            if summary.total_playtime_seconds >= 100 * 3600 {
                milestones.push("100+ Hours Club".to_string());
            }
            if summary.total_completed_games >= 5 {
                milestones.push(format!("{} Games Completed", summary.total_completed_games));
            }
            if streak_days >= 7 {
                milestones.push(format!("{streak_days}-Day Gaming Streak"));
            }
        }
    }

    let safe_avatar = if allowed && permission.share_avatar {
        avatar_b64.filter(|a| a.len() <= MAX_AVATAR_B64_LEN)
    } else {
        None
    };

    let mut snap = SharedProfileSnapshot {
        version: 1,
        peer_id,
        public_key_b64,
        gamer_id,
        identity_fingerprint,
        username,
        snapshot_version,
        generated_at_utc,
        display_name: if allowed && permission.share_display_name {
            Some(profile.display_name.clone())
        } else {
            None
        },
        avatar_b64: safe_avatar,
        bio: if allowed && permission.share_bio {
            profile.bio.clone()
        } else {
            None
        },
        total_playtime_seconds: if allowed && permission.share_total_playtime {
            Some(summary.total_playtime_seconds)
        } else {
            None
        },
        weekly_playtime_seconds: if allowed && permission.share_total_playtime {
            Some(summary.weekly_playtime_seconds)
        } else {
            None
        },
        monthly_playtime_seconds: if allowed && permission.share_total_playtime {
            Some(summary.monthly_playtime_seconds)
        } else {
            None
        },
        average_session_seconds: if allowed && permission.share_total_playtime {
            Some(summary.average_session_seconds)
        } else {
            None
        },
        current_streak_days: if allowed && permission.share_milestones {
            Some(streak_days)
        } else {
            None
        },
        games_played_count: if allowed && permission.share_games_played {
            Some(summary.total_games_played)
        } else {
            None
        },
        completed_games_count: if allowed && permission.share_completed_games {
            Some(summary.total_completed_games)
        } else {
            None
        },
        currently_playing_title: if allowed && permission.share_currently_playing {
            currently_playing_title
        } else {
            None
        },
        favorite_games,
        most_played_games,
        shared_games,
        milestones,
        recent_activity: if allowed && permission.share_gaming_activity {
            recent_activity.iter().take(MAX_SHARED_ACTIVITY).cloned().collect()
        } else {
            Vec::new()
        },
        signature_b64: String::new(),
    };

    let canonical = canonical_snapshot_bytes(&snap)?;
    snap.signature_b64 = sign_payload(signing_key, SNAPSHOT_DOMAIN_SEP, &canonical);
    Ok(snap)
}

fn canonical_snapshot_bytes(snap: &SharedProfileSnapshot) -> CoreResult<Vec<u8>> {
    let mut clone = snap.clone();
    clone.signature_b64.clear();
    Ok(serde_json::to_vec(&clone)?)
}

pub fn verify_snapshot(snap: &SharedProfileSnapshot) -> CoreResult<()> {
    if snap.version != 1 {
        return Err(CoreError::Validation(format!(
            "unsupported snapshot version {}",
            snap.version
        )));
    }
    if snap.shared_games.len() > MAX_SHARED_GAMES {
        return Err(CoreError::Validation(
            "snapshot exceeds maximum shared games bound".to_string(),
        ));
    }
    let canonical = canonical_snapshot_bytes(snap)?;
    verify_payload_signature(
        &snap.public_key_b64,
        Some(&snap.peer_id),
        SNAPSHOT_DOMAIN_SEP,
        &canonical,
        &snap.signature_b64,
    )
}

pub fn sign_group_member_record(
    signing_key: &SigningKey,
    group_id: &str,
    member_peer_id: &str,
    member_public_key_b64: &str,
    display_name: &str,
    username: Option<String>,
    gamer_id: &str,
    role: &str,
    membership_status: &str,
    version: i64,
) -> CoreResult<GroupMemberRecord> {
    let updated_at_utc = Utc::now();
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Body<'a> {
        group_id: &'a str,
        peer_id: &'a str,
        public_key_b64: &'a str,
        role: &'a str,
        membership_status: &'a str,
        version: i64,
        updated_at_utc: &'a DateTime<Utc>,
    }
    let body = Body {
        group_id,
        peer_id: member_peer_id,
        public_key_b64: member_public_key_b64,
        role,
        membership_status,
        version,
        updated_at_utc: &updated_at_utc,
    };
    let canonical = serde_json::to_vec(&body)?;
    let signature_b64 = sign_payload(signing_key, GROUP_STATE_DOMAIN_SEP, &canonical);

    Ok(GroupMemberRecord {
        group_id: group_id.to_string(),
        peer_id: member_peer_id.to_string(),
        public_key_b64: member_public_key_b64.to_string(),
        display_name: display_name.to_string(),
        username,
        gamer_id: gamer_id.to_string(),
        role: role.to_string(),
        membership_status: membership_status.to_string(),
        version,
        updated_at_utc,
        signature_b64,
    })
}

pub fn verify_group_member_record(
    rec: &GroupMemberRecord,
    signer_public_key_b64: &str,
) -> CoreResult<()> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Body<'a> {
        group_id: &'a str,
        peer_id: &'a str,
        public_key_b64: &'a str,
        role: &'a str,
        membership_status: &'a str,
        version: i64,
        updated_at_utc: &'a DateTime<Utc>,
    }
    let body = Body {
        group_id: &rec.group_id,
        peer_id: &rec.peer_id,
        public_key_b64: &rec.public_key_b64,
        role: &rec.role,
        membership_status: &rec.membership_status,
        version: rec.version,
        updated_at_utc: &rec.updated_at_utc,
    };
    let canonical = serde_json::to_vec(&body)?;
    verify_payload_signature(
        signer_public_key_b64,
        None,
        GROUP_STATE_DOMAIN_SEP,
        &canonical,
        &rec.signature_b64,
    )
}

/// Decentralized LWW-Element-Set / version-vector merge for group membership records:
/// Higher `version` wins; ties break deterministically by `updated_at_utc`, with `'removed'`/`'left'`
/// dominating `'active'` at equal version+timestamp so revocations cannot be resurrected.
pub fn merge_group_member_records(
    existing: Option<&GroupMemberRecord>,
    incoming: &GroupMemberRecord,
) -> GroupMemberRecord {
    let Some(cur) = existing else {
        return incoming.clone();
    };
    if incoming.version > cur.version {
        return incoming.clone();
    }
    if incoming.version < cur.version {
        return cur.clone();
    }
    if incoming.updated_at_utc > cur.updated_at_utc {
        return incoming.clone();
    }
    if incoming.updated_at_utc < cur.updated_at_utc {
        return cur.clone();
    }
    let status_rank = |s: &str| match s {
        "removed" => 4,
        "left" => 3,
        "active" => 2,
        _ => 1,
    };
    if status_rank(&incoming.membership_status) > status_rank(&cur.membership_status) {
        incoming.clone()
    } else {
        cur.clone()
    }
}

pub fn sign_activity_event(
    signing_key: &SigningKey,
    event: &mut SharedActivityEvent,
) -> CoreResult<()> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Body<'a> {
        id: &'a str,
        actor_peer_id: &'a str,
        event_type: &'a str,
        game_title: &'a Option<String>,
        duration_seconds: Option<i64>,
        occurred_at_utc: &'a DateTime<Utc>,
    }
    let body = Body {
        id: &event.id,
        actor_peer_id: &event.actor_peer_id,
        event_type: &event.event_type,
        game_title: &event.game_title,
        duration_seconds: event.duration_seconds,
        occurred_at_utc: &event.occurred_at_utc,
    };
    let canonical = serde_json::to_vec(&body)?;
    event.signature_b64 = Some(sign_payload(signing_key, ACTIVITY_DOMAIN_SEP, &canonical));
    Ok(())
}

/// Aggregate Game Overlap across a group's local + peer verified snapshots.
pub fn compute_group_game_overlap(
    entries: &[(String, String, Vec<SharedGameStat>)],
) -> (Vec<GameOverlapEntry>, Vec<GameOverlapEntry>) {
    let member_total = entries.len();
    let mut map: HashMap<String, (String, i64, Vec<GameOverlapPlayer>, HashSet<String>)> =
        HashMap::new();

    for (peer_id, display_name, games) in entries {
        for g in games {
            let key = if g.title_key.is_empty() {
                normalize_game_title_key(&g.title)
            } else {
                g.title_key.clone()
            };
            if key.is_empty() {
                continue;
            }
            let entry = map.entry(key).or_insert_with(|| {
                (g.title.clone(), 0, Vec::new(), HashSet::new())
            });
            if entry.3.insert(peer_id.clone()) {
                entry.1 += g.playtime_seconds.max(0);
                entry.2.push(GameOverlapPlayer {
                    peer_id: peer_id.clone(),
                    display_name: display_name.clone(),
                    playtime_seconds: g.playtime_seconds.max(0),
                    completion_status: g.completion_status,
                });
            }
        }
    }

    let mut all_overlap: Vec<GameOverlapEntry> = map
        .into_iter()
        .map(|(title_key, (title, total_group_seconds, mut players, _))| {
            players.sort_by(|a, b| b.playtime_seconds.cmp(&a.playtime_seconds));
            let player_count = players.len();
            let played_by_all = member_total > 0 && player_count == member_total;
            GameOverlapEntry {
                title_key,
                title,
                total_group_seconds,
                player_count,
                played_by_all,
                players,
            }
        })
        .collect();

    all_overlap.sort_by(|a, b| {
        b.player_count
            .cmp(&a.player_count)
            .then_with(|| b.total_group_seconds.cmp(&a.total_group_seconds))
    });

    let played_by_all: Vec<GameOverlapEntry> = all_overlap
        .iter()
        .filter(|e| e.played_by_all)
        .cloned()
        .collect();
    all_overlap.truncate(30);
    (all_overlap, played_by_all)
}
