use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use ugc_core::identity::{normalize_username, PeerIdentityInfo};
use ugc_core::social::{
    compute_group_game_overlap, merge_group_member_records, normalize_game_title_key,
    BlockedPeer, FriendContact, FriendRequestRecord, GamingGroup, GroupDashboard,
    GroupMemberRecord, GroupMemberSummary, PeerConnectionStatus, SharedActivityEvent,
    SharedGameStat, SharedProfileSnapshot, SharingPermission, SharingVisibility,
    SignedDiscoveryRecord, SignedGroupState,
};
use ugc_core::{GameLibraryEntry, LibrarySummaryStats};

use crate::connection::Database;
use crate::error::{DbError, DbResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendDeviceRecord {
    pub id: String,
    pub owner_peer_id: String,
    pub device_label: String,
    pub device_peer_id: String,
    pub device_public_key_b64: String,
    pub last_seen_utc: Option<DateTime<Utc>>,
    pub is_revoked: bool,
    pub created_at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerSyncStateRecord {
    pub peer_id: String,
    pub last_attempt_utc: Option<DateTime<Utc>>,
    pub last_success_utc: Option<DateTime<Utc>>,
    pub last_snapshot_version: i64,
    pub consecutive_failures: i64,
    pub next_retry_utc: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub transport_mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingNetworkMessage {
    pub id: String,
    pub recipient_peer_id: String,
    pub message_type: String,
    pub payload_json: String,
    pub nonce: String,
    pub attempts: i64,
    pub next_attempt_utc: DateTime<Utc>,
    pub expires_at_utc: DateTime<Utc>,
    pub created_at_utc: DateTime<Utc>,
}

fn parse_dt(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

fn parse_opt_dt(raw: Option<String>) -> Option<DateTime<Utc>> {
    raw.as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
}

impl Database {
    // -------------------------------------------------------------------------
    // Cryptographic Peer Identity
    // -------------------------------------------------------------------------

    pub fn get_peer_identity(&self) -> DbResult<Option<(PeerIdentityInfo, Option<String>)>> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT peer_id, public_key_b64, identity_fingerprint, gamer_id, username,
                        username_discoverable, key_storage_mode, sealed_secret_b64,
                        created_at_utc, updated_at_utc
                 FROM peer_identity WHERE id = 1",
                [],
                |row| {
                    let created_raw: String = row.get(8)?;
                    let updated_raw: String = row.get(9)?;
                    let info = PeerIdentityInfo {
                        peer_id: row.get(0)?,
                        public_key_b64: row.get(1)?,
                        identity_fingerprint: row.get(2)?,
                        gamer_id: row.get(3)?,
                        username: row.get(4)?,
                        username_discoverable: row.get::<_, i64>(5)? != 0,
                        key_storage_mode: row.get(6)?,
                        created_at_utc: parse_dt(&created_raw),
                        updated_at_utc: parse_dt(&updated_raw),
                    };
                    let sealed: Option<String> = row.get(7)?;
                    Ok((info, sealed))
                },
            )
            .optional()
            .map_err(DbError::from)
        })
    }

    pub fn save_peer_identity(
        &self,
        info: &PeerIdentityInfo,
        sealed_secret_b64: Option<&str>,
    ) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO peer_identity (
                    id, peer_id, public_key_b64, identity_fingerprint, gamer_id, username,
                    username_discoverable, key_storage_mode, sealed_secret_b64,
                    created_at_utc, updated_at_utc
                ) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                ON CONFLICT(id) DO UPDATE SET
                    peer_id = excluded.peer_id,
                    public_key_b64 = excluded.public_key_b64,
                    identity_fingerprint = excluded.identity_fingerprint,
                    gamer_id = excluded.gamer_id,
                    username = excluded.username,
                    username_discoverable = excluded.username_discoverable,
                    key_storage_mode = excluded.key_storage_mode,
                    sealed_secret_b64 = excluded.sealed_secret_b64,
                    updated_at_utc = excluded.updated_at_utc",
                params![
                    info.peer_id,
                    info.public_key_b64,
                    info.identity_fingerprint,
                    info.gamer_id,
                    info.username,
                    i64::from(info.username_discoverable),
                    info.key_storage_mode,
                    sealed_secret_b64,
                    info.created_at_utc.to_rfc3339(),
                    info.updated_at_utc.to_rfc3339(),
                ],
            )?;
            Ok(())
        })
    }

    pub fn update_peer_username(
        &self,
        username: Option<&str>,
        discoverable: bool,
    ) -> DbResult<PeerIdentityInfo> {
        let normalized = match username {
            Some(u) if !u.trim().is_empty() => Some(
                normalize_username(u).map_err(|e| DbError::Migration(e.to_string()))?,
            ),
            _ => None,
        };
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE peer_identity
                 SET username = ?1, username_discoverable = ?2, updated_at_utc = ?3
                 WHERE id = 1",
                params![normalized, i64::from(discoverable), now],
            )?;
            Ok(())
        })?;
        self.get_peer_identity()?
            .map(|(info, _)| info)
            .ok_or_else(|| DbError::NotFound("peer_identity".to_string()))
    }

    // -------------------------------------------------------------------------
    // Blocked Peers
    // -------------------------------------------------------------------------

    pub fn is_peer_blocked(&self, peer_id: &str) -> DbResult<bool> {
        self.with_conn(|conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM blocked_peers WHERE peer_id = ?1",
                params![peer_id],
                |r| r.get(0),
            )?;
            Ok(count > 0)
        })
    }

    pub fn list_blocked_peers(&self) -> DbResult<Vec<BlockedPeer>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT peer_id, username, display_name, reason, blocked_at_utc
                 FROM blocked_peers ORDER BY blocked_at_utc DESC",
            )?;
            let rows = stmt.query_map([], |r| {
                let ts: String = r.get(4)?;
                Ok(BlockedPeer {
                    peer_id: r.get(0)?,
                    username: r.get(1)?,
                    display_name: r.get(2)?,
                    reason: r.get(3)?,
                    blocked_at_utc: parse_dt(&ts),
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn block_peer(
        &self,
        peer_id: &str,
        username: Option<&str>,
        display_name: Option<&str>,
        reason: Option<&str>,
    ) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO blocked_peers (peer_id, username, display_name, reason, blocked_at_utc)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(peer_id) DO UPDATE SET reason = excluded.reason, blocked_at_utc = excluded.blocked_at_utc",
                params![peer_id, username, display_name, reason, now],
            )?;
            tx.execute(
                "DELETE FROM friend_contacts WHERE peer_id = ?1",
                params![peer_id],
            )?;
            tx.execute(
                "UPDATE friend_requests SET status = 'rejected', updated_at_utc = ?2
                 WHERE peer_id = ?1 AND status = 'pending'",
                params![peer_id, now],
            )?;
            tx.execute(
                "DELETE FROM peer_snapshots WHERE peer_id = ?1",
                params![peer_id],
            )?;
            tx.execute(
                "DELETE FROM pending_network_messages WHERE recipient_peer_id = ?1",
                params![peer_id],
            )?;
            tx.execute(
                "INSERT INTO sharing_permissions (
                    id, scope_type, target_id, visibility, revoked, updated_at_utc
                ) VALUES (?1, 'friend', ?2, 'private', 1, ?3)
                ON CONFLICT(scope_type, target_id) DO UPDATE SET
                    visibility = 'private', revoked = 1, updated_at_utc = excluded.updated_at_utc",
                params![Uuid::new_v4().to_string(), peer_id, now],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn unblock_peer(&self, peer_id: &str) -> DbResult<()> {
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            tx.execute("DELETE FROM blocked_peers WHERE peer_id = ?1", params![peer_id])?;
            tx.execute(
                "DELETE FROM sharing_permissions WHERE scope_type = 'friend' AND target_id = ?1",
                params![peer_id],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    // -------------------------------------------------------------------------
    // Friends & Friend Requests
    // -------------------------------------------------------------------------

    pub fn list_friends(&self) -> DbResult<Vec<FriendContact>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT peer_id, public_key_b64, identity_fingerprint, gamer_id, username,
                        display_name, avatar_b64, bio, connection_status, last_seen_addrs_json,
                        last_sync_utc, added_at_utc, updated_at_utc
                 FROM friend_contacts
                 ORDER BY display_name ASC",
            )?;
            let rows = stmt.query_map([], |r| {
                let status_s: String = r.get(8)?;
                let addrs_raw: String = r.get(9)?;
                let last_sync_raw: Option<String> = r.get(10)?;
                let added_raw: String = r.get(11)?;
                let updated_raw: String = r.get(12)?;
                Ok(FriendContact {
                    peer_id: r.get(0)?,
                    public_key_b64: r.get(1)?,
                    identity_fingerprint: r.get(2)?,
                    gamer_id: r.get(3)?,
                    username: r.get(4)?,
                    display_name: r.get(5)?,
                    avatar_b64: r.get(6)?,
                    bio: r.get(7)?,
                    connection_status: PeerConnectionStatus::from_str_lossy(&status_s),
                    last_seen_addrs: serde_json::from_str(&addrs_raw).unwrap_or_default(),
                    last_sync_utc: parse_opt_dt(last_sync_raw),
                    added_at_utc: parse_dt(&added_raw),
                    updated_at_utc: parse_dt(&updated_raw),
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn get_friend(&self, peer_id: &str) -> DbResult<Option<FriendContact>> {
        Ok(self
            .list_friends()?
            .into_iter()
            .find(|f| f.peer_id == peer_id))
    }

    pub fn upsert_friend_contact(&self, c: &FriendContact) -> DbResult<()> {
        if self.is_peer_blocked(&c.peer_id)? {
            return Err(DbError::Migration("cannot add blocked peer as friend".to_string()));
        }
        let addrs_json = serde_json::to_string(&c.last_seen_addrs)?;
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO friend_contacts (
                    peer_id, public_key_b64, identity_fingerprint, gamer_id, username,
                    display_name, avatar_b64, bio, connection_status, last_seen_addrs_json,
                    last_sync_utc, added_at_utc, updated_at_utc
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                ON CONFLICT(peer_id) DO UPDATE SET
                    username = COALESCE(excluded.username, friend_contacts.username),
                    display_name = excluded.display_name,
                    avatar_b64 = COALESCE(excluded.avatar_b64, friend_contacts.avatar_b64),
                    bio = COALESCE(excluded.bio, friend_contacts.bio),
                    last_seen_addrs_json = CASE
                        WHEN excluded.last_seen_addrs_json != '[]' THEN excluded.last_seen_addrs_json
                        ELSE friend_contacts.last_seen_addrs_json
                    END,
                    updated_at_utc = excluded.updated_at_utc",
                params![
                    c.peer_id,
                    c.public_key_b64,
                    c.identity_fingerprint,
                    c.gamer_id,
                    c.username,
                    c.display_name,
                    c.avatar_b64,
                    c.bio,
                    c.connection_status.as_str(),
                    addrs_json,
                    c.last_sync_utc.map(|d| d.to_rfc3339()),
                    c.added_at_utc.to_rfc3339(),
                    c.updated_at_utc.to_rfc3339(),
                ],
            )?;
            Ok(())
        })
    }

    pub fn update_friend_connection_status(
        &self,
        peer_id: &str,
        status: PeerConnectionStatus,
        addrs: Option<&[String]>,
        synced_now: bool,
    ) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        let addrs_json = addrs.map(serde_json::to_string).transpose()?;
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE friend_contacts
                 SET connection_status = ?2,
                     last_seen_addrs_json = COALESCE(?3, last_seen_addrs_json),
                     last_sync_utc = CASE WHEN ?4 = 1 THEN ?5 ELSE last_sync_utc END,
                     updated_at_utc = ?5
                 WHERE peer_id = ?1",
                params![peer_id, status.as_str(), addrs_json, i64::from(synced_now), now],
            )?;
            Ok(())
        })
    }

    pub fn remove_friend(&self, peer_id: &str) -> DbResult<()> {
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            tx.execute("DELETE FROM friend_contacts WHERE peer_id = ?1", params![peer_id])?;
            tx.execute("DELETE FROM peer_snapshots WHERE peer_id = ?1", params![peer_id])?;
            tx.execute("DELETE FROM peer_sync_state WHERE peer_id = ?1", params![peer_id])?;
            tx.execute(
                "DELETE FROM sharing_permissions WHERE scope_type = 'friend' AND target_id = ?1",
                params![peer_id],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn list_friend_requests(&self) -> DbResult<Vec<FriendRequestRecord>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, direction, peer_id, public_key_b64, identity_fingerprint, gamer_id,
                        username, display_name, message, invite_code, status, signature_b64,
                        created_at_utc, updated_at_utc
                 FROM friend_requests
                 ORDER BY created_at_utc DESC",
            )?;
            let rows = stmt.query_map([], |r| {
                let created_raw: String = r.get(12)?;
                let updated_raw: String = r.get(13)?;
                Ok(FriendRequestRecord {
                    id: r.get(0)?,
                    direction: r.get(1)?,
                    peer_id: r.get(2)?,
                    public_key_b64: r.get(3)?,
                    identity_fingerprint: r.get(4)?,
                    gamer_id: r.get(5)?,
                    username: r.get(6)?,
                    display_name: r.get(7)?,
                    message: r.get(8)?,
                    invite_code: r.get(9)?,
                    status: r.get(10)?,
                    signature_b64: r.get(11)?,
                    created_at_utc: parse_dt(&created_raw),
                    updated_at_utc: parse_dt(&updated_raw),
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn upsert_friend_request(&self, req: &FriendRequestRecord) -> DbResult<()> {
        if self.is_peer_blocked(&req.peer_id)? {
            return Err(DbError::Migration("ignored request from blocked peer".to_string()));
        }
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO friend_requests (
                    id, direction, peer_id, public_key_b64, identity_fingerprint, gamer_id,
                    username, display_name, message, invite_code, status, signature_b64,
                    created_at_utc, updated_at_utc
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
                ON CONFLICT(id) DO UPDATE SET
                    status = excluded.status,
                    updated_at_utc = excluded.updated_at_utc",
                params![
                    req.id,
                    req.direction,
                    req.peer_id,
                    req.public_key_b64,
                    req.identity_fingerprint,
                    req.gamer_id,
                    req.username,
                    req.display_name,
                    req.message,
                    req.invite_code,
                    req.status,
                    req.signature_b64,
                    req.created_at_utc.to_rfc3339(),
                    req.updated_at_utc.to_rfc3339(),
                ],
            )?;
            Ok(())
        })
    }

    pub fn update_friend_request_status(&self, request_id: &str, status: &str) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE friend_requests SET status = ?2, updated_at_utc = ?3 WHERE id = ?1",
                params![request_id, status, now],
            )?;
            Ok(())
        })
    }

    // -------------------------------------------------------------------------
    // Multi-device Identity Registry
    // -------------------------------------------------------------------------

    pub fn list_devices_for_owner(&self, owner_peer_id: &str) -> DbResult<Vec<FriendDeviceRecord>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, owner_peer_id, device_label, device_peer_id, device_public_key_b64,
                        last_seen_utc, is_revoked, created_at_utc
                 FROM friend_devices
                 WHERE owner_peer_id = ?1
                 ORDER BY created_at_utc DESC",
            )?;
            let rows = stmt.query_map(params![owner_peer_id], |r| {
                let last_raw: Option<String> = r.get(5)?;
                let created_raw: String = r.get(7)?;
                Ok(FriendDeviceRecord {
                    id: r.get(0)?,
                    owner_peer_id: r.get(1)?,
                    device_label: r.get(2)?,
                    device_peer_id: r.get(3)?,
                    device_public_key_b64: r.get(4)?,
                    last_seen_utc: parse_opt_dt(last_raw),
                    is_revoked: r.get::<_, i64>(6)? != 0,
                    created_at_utc: parse_dt(&created_raw),
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn register_device(
        &self,
        owner_peer_id: &str,
        device_label: &str,
        device_peer_id: &str,
        device_public_key_b64: &str,
    ) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO friend_devices (
                    id, owner_peer_id, device_label, device_peer_id, device_public_key_b64,
                    last_seen_utc, is_revoked, created_at_utc
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?6)
                ON CONFLICT(owner_peer_id, device_peer_id) DO UPDATE SET
                    device_label = excluded.device_label,
                    last_seen_utc = excluded.last_seen_utc",
                params![
                    Uuid::new_v4().to_string(),
                    owner_peer_id,
                    device_label,
                    device_peer_id,
                    device_public_key_b64,
                    now
                ],
            )?;
            Ok(())
        })
    }

    pub fn revoke_device(&self, id: &str) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE friend_devices SET is_revoked = 1 WHERE id = ?1",
                params![id],
            )?;
            Ok(())
        })
    }

    // -------------------------------------------------------------------------
    // Granular Sharing Permissions
    // -------------------------------------------------------------------------

    pub fn list_sharing_permissions(&self) -> DbResult<Vec<SharingPermission>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, scope_type, target_id, visibility,
                        share_display_name, share_avatar, share_bio,
                        share_total_playtime, share_games_played, share_favorite_games,
                        share_most_played, share_completed_games, share_individual_game_playtime,
                        share_currently_playing, share_gaming_activity, share_milestones,
                        revoked, updated_at_utc
                 FROM sharing_permissions
                 ORDER BY scope_type ASC, target_id ASC",
            )?;
            let rows = stmt.query_map([], map_sharing_permission_row)?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn get_global_sharing_permission(&self) -> DbResult<SharingPermission> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT id, scope_type, target_id, visibility,
                        share_display_name, share_avatar, share_bio,
                        share_total_playtime, share_games_played, share_favorite_games,
                        share_most_played, share_completed_games, share_individual_game_playtime,
                        share_currently_playing, share_gaming_activity, share_milestones,
                        revoked, updated_at_utc
                 FROM sharing_permissions
                 WHERE scope_type = 'global' AND target_id = 'default'",
                [],
                map_sharing_permission_row,
            )
            .map_err(DbError::from)
        })
    }

    pub fn get_effective_sharing_permission(&self, peer_id: &str) -> DbResult<SharingPermission> {
        if self.is_peer_blocked(peer_id)? {
            let mut p = self.get_global_sharing_permission()?;
            p.visibility = SharingVisibility::Private;
            p.revoked = true;
            return Ok(p);
        }
        let friend_override = self.with_conn(|conn| {
            conn.query_row(
                "SELECT id, scope_type, target_id, visibility,
                        share_display_name, share_avatar, share_bio,
                        share_total_playtime, share_games_played, share_favorite_games,
                        share_most_played, share_completed_games, share_individual_game_playtime,
                        share_currently_playing, share_gaming_activity, share_milestones,
                        revoked, updated_at_utc
                 FROM sharing_permissions
                 WHERE scope_type = 'friend' AND target_id = ?1",
                params![peer_id],
                map_sharing_permission_row,
            )
            .optional()
            .map_err(DbError::from)
        })?;

        if let Some(p) = friend_override {
            return Ok(p);
        }
        self.get_global_sharing_permission()
    }

    pub fn upsert_sharing_permission(&self, p: &SharingPermission) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        let id = if p.id.is_empty() {
            Uuid::new_v4().to_string()
        } else {
            p.id.clone()
        };
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO sharing_permissions (
                    id, scope_type, target_id, visibility,
                    share_display_name, share_avatar, share_bio,
                    share_total_playtime, share_games_played, share_favorite_games,
                    share_most_played, share_completed_games, share_individual_game_playtime,
                    share_currently_playing, share_gaming_activity, share_milestones,
                    revoked, updated_at_utc
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
                ON CONFLICT(scope_type, target_id) DO UPDATE SET
                    visibility = excluded.visibility,
                    share_display_name = excluded.share_display_name,
                    share_avatar = excluded.share_avatar,
                    share_bio = excluded.share_bio,
                    share_total_playtime = excluded.share_total_playtime,
                    share_games_played = excluded.share_games_played,
                    share_favorite_games = excluded.share_favorite_games,
                    share_most_played = excluded.share_most_played,
                    share_completed_games = excluded.share_completed_games,
                    share_individual_game_playtime = excluded.share_individual_game_playtime,
                    share_currently_playing = excluded.share_currently_playing,
                    share_gaming_activity = excluded.share_gaming_activity,
                    share_milestones = excluded.share_milestones,
                    revoked = excluded.revoked,
                    updated_at_utc = excluded.updated_at_utc",
                params![
                    id,
                    p.scope_type,
                    p.target_id,
                    p.visibility.as_str(),
                    i64::from(p.share_display_name),
                    i64::from(p.share_avatar),
                    i64::from(p.share_bio),
                    i64::from(p.share_total_playtime),
                    i64::from(p.share_games_played),
                    i64::from(p.share_favorite_games),
                    i64::from(p.share_most_played),
                    i64::from(p.share_completed_games),
                    i64::from(p.share_individual_game_playtime),
                    i64::from(p.share_currently_playing),
                    i64::from(p.share_gaming_activity),
                    i64::from(p.share_milestones),
                    i64::from(p.revoked),
                    now,
                ],
            )?;
            Ok(())
        })
    }

    // -------------------------------------------------------------------------
    // Verified Peer Snapshots & Sync State
    // -------------------------------------------------------------------------

    pub fn upsert_peer_snapshot(&self, snap: &SharedProfileSnapshot) -> DbResult<()> {
        if self.is_peer_blocked(&snap.peer_id)? {
            return Err(DbError::Migration("rejected snapshot from blocked peer".to_string()));
        }
        let payload_json = serde_json::to_string(snap)?;
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO peer_snapshots (
                    id, peer_id, snapshot_version, generated_at_utc, received_at_utc,
                    payload_json, signature_b64
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                ON CONFLICT(peer_id) DO UPDATE SET
                    snapshot_version = excluded.snapshot_version,
                    generated_at_utc = excluded.generated_at_utc,
                    received_at_utc = excluded.received_at_utc,
                    payload_json = excluded.payload_json,
                    signature_b64 = excluded.signature_b64
                WHERE excluded.snapshot_version >= peer_snapshots.snapshot_version",
                params![
                    Uuid::new_v4().to_string(),
                    snap.peer_id,
                    snap.snapshot_version,
                    snap.generated_at_utc.to_rfc3339(),
                    now,
                    payload_json,
                    snap.signature_b64,
                ],
            )?;

            // Also update friend contact display info & sync timestamp when present.
            tx.execute(
                "UPDATE friend_contacts
                 SET display_name = COALESCE(?2, display_name),
                     avatar_b64 = COALESCE(?3, avatar_b64),
                     bio = COALESCE(?4, bio),
                     username = COALESCE(?5, username),
                     last_sync_utc = ?6,
                     updated_at_utc = ?6
                 WHERE peer_id = ?1",
                params![
                    snap.peer_id,
                    snap.display_name,
                    snap.avatar_b64,
                    snap.bio,
                    snap.username,
                    now,
                ],
            )?;

            // Store shared peer activity events (deduped by id)
            for evt in &snap.recent_activity {
                tx.execute(
                    "INSERT OR IGNORE INTO activity_events (
                        id, actor_peer_id, actor_display_name, event_type, game_title,
                        detail_text, duration_seconds, group_id, visibility,
                        occurred_at_utc, signature_b64, is_local
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0)",
                    params![
                        evt.id,
                        snap.peer_id,
                        snap.display_name.as_deref().unwrap_or(&snap.gamer_id),
                        evt.event_type,
                        evt.game_title,
                        evt.detail_text,
                        evt.duration_seconds,
                        evt.group_id,
                        evt.visibility,
                        evt.occurred_at_utc.to_rfc3339(),
                        evt.signature_b64,
                    ],
                )?;
            }

            tx.commit()?;
            Ok(())
        })
    }

    pub fn get_peer_snapshot(&self, peer_id: &str) -> DbResult<Option<SharedProfileSnapshot>> {
        self.with_conn(|conn| {
            let raw: Option<String> = conn
                .query_row(
                    "SELECT payload_json FROM peer_snapshots WHERE peer_id = ?1",
                    params![peer_id],
                    |r| r.get(0),
                )
                .optional()?;
            match raw {
                Some(json) => Ok(Some(serde_json::from_str(&json)?)),
                None => Ok(None),
            }
        })
    }

    pub fn list_all_peer_snapshots(&self) -> DbResult<HashMap<String, SharedProfileSnapshot>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare("SELECT peer_id, payload_json FROM peer_snapshots")?;
            let mut rows = stmt.query([])?;
            let mut map = HashMap::new();
            while let Some(row) = rows.next()? {
                let pid: String = row.get(0)?;
                let json: String = row.get(1)?;
                if let Ok(parsed) = serde_json::from_str::<SharedProfileSnapshot>(&json) {
                    map.insert(pid, parsed);
                }
            }
            Ok(map)
        })
    }

    pub fn record_peer_sync_attempt(
        &self,
        peer_id: &str,
        success: bool,
        snapshot_version: Option<i64>,
        transport_mode: &str,
        last_error: Option<&str>,
    ) -> DbResult<()> {
        let now = Utc::now();
        let now_s = now.to_rfc3339();
        self.with_conn(|conn| {
            let cur_failures: i64 = conn
                .query_row(
                    "SELECT consecutive_failures FROM peer_sync_state WHERE peer_id = ?1",
                    params![peer_id],
                    |r| r.get(0),
                )
                .unwrap_or(0);

            let (next_failures, next_retry) = if success {
                (0, now + Duration::seconds(60))
            } else {
                let next_f = (cur_failures + 1).min(10);
                // Exponential backoff: 10s, 20s, 40s, 80s, ... capped at 1800s (30m)
                let backoff_secs = (10_i64 * (1_i64 << next_f.min(7))).min(1800);
                (next_f, now + Duration::seconds(backoff_secs))
            };

            conn.execute(
                "INSERT INTO peer_sync_state (
                    peer_id, last_attempt_utc, last_success_utc, last_snapshot_version,
                    consecutive_failures, next_retry_utc, last_error, transport_mode
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                ON CONFLICT(peer_id) DO UPDATE SET
                    last_attempt_utc = excluded.last_attempt_utc,
                    last_success_utc = COALESCE(excluded.last_success_utc, peer_sync_state.last_success_utc),
                    last_snapshot_version = MAX(peer_sync_state.last_snapshot_version, excluded.last_snapshot_version),
                    consecutive_failures = excluded.consecutive_failures,
                    next_retry_utc = excluded.next_retry_utc,
                    last_error = excluded.last_error,
                    transport_mode = excluded.transport_mode",
                params![
                    peer_id,
                    now_s,
                    if success { Some(now_s.clone()) } else { None },
                    snapshot_version.unwrap_or(0),
                    next_failures,
                    next_retry.to_rfc3339(),
                    last_error,
                    transport_mode,
                ],
            )?;
            Ok(())
        })
    }

    pub fn get_peer_sync_state(&self, peer_id: &str) -> DbResult<Option<PeerSyncStateRecord>> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT peer_id, last_attempt_utc, last_success_utc, last_snapshot_version,
                        consecutive_failures, next_retry_utc, last_error, transport_mode
                 FROM peer_sync_state WHERE peer_id = ?1",
                params![peer_id],
                |r| {
                    Ok(PeerSyncStateRecord {
                        peer_id: r.get(0)?,
                        last_attempt_utc: parse_opt_dt(r.get(1)?),
                        last_success_utc: parse_opt_dt(r.get(2)?),
                        last_snapshot_version: r.get(3)?,
                        consecutive_failures: r.get(4)?,
                        next_retry_utc: parse_opt_dt(r.get(5)?),
                        last_error: r.get(6)?,
                        transport_mode: r.get(7)?,
                    })
                },
            )
            .optional()
            .map_err(DbError::from)
        })
    }

    // -------------------------------------------------------------------------
    // Gaming Circles (Decentralized Groups)
    // -------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub fn create_gaming_group(
        &self,
        group: &GamingGroup,
        creator_member: &GroupMemberRecord,
    ) -> DbResult<()> {
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO gaming_groups (
                    id, name, description, artwork_b64, accent_color, creator_peer_id,
                    state_version, state_updated_at_utc, invite_code, joined_at_utc, is_left
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    group.id,
                    group.name,
                    group.description,
                    group.artwork_b64,
                    group.accent_color,
                    group.creator_peer_id,
                    group.state_version,
                    group.state_updated_at_utc.to_rfc3339(),
                    group.invite_code,
                    group.joined_at_utc.to_rfc3339(),
                    i64::from(group.is_left),
                ],
            )?;
            upsert_group_member_tx(&tx, creator_member)?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn list_gaming_groups(&self) -> DbResult<Vec<GamingGroup>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, name, description, artwork_b64, accent_color, creator_peer_id,
                        state_version, state_updated_at_utc, invite_code, joined_at_utc, is_left
                 FROM gaming_groups
                 WHERE is_left = 0
                 ORDER BY joined_at_utc DESC",
            )?;
            let rows = stmt.query_map([], |r| {
                let updated_raw: String = r.get(7)?;
                let joined_raw: String = r.get(9)?;
                Ok(GamingGroup {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    description: r.get(2)?,
                    artwork_b64: r.get(3)?,
                    accent_color: r.get(4)?,
                    creator_peer_id: r.get(5)?,
                    state_version: r.get(6)?,
                    state_updated_at_utc: parse_dt(&updated_raw),
                    invite_code: r.get(8)?,
                    joined_at_utc: parse_dt(&joined_raw),
                    is_left: r.get::<_, i64>(10)? != 0,
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn list_group_members(&self, group_id: &str) -> DbResult<Vec<GroupMemberRecord>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT group_id, peer_id, public_key_b64, display_name, username, gamer_id,
                        role, membership_status, version, updated_at_utc, signature_b64
                 FROM group_members
                 WHERE group_id = ?1
                 ORDER BY role DESC, display_name ASC",
            )?;
            let rows = stmt.query_map(params![group_id], |r| {
                let updated_raw: String = r.get(9)?;
                Ok(GroupMemberRecord {
                    group_id: r.get(0)?,
                    peer_id: r.get(1)?,
                    public_key_b64: r.get(2)?,
                    display_name: r.get(3)?,
                    username: r.get(4)?,
                    gamer_id: r.get(5)?,
                    role: r.get(6)?,
                    membership_status: r.get(7)?,
                    version: r.get(8)?,
                    updated_at_utc: parse_dt(&updated_raw),
                    signature_b64: r.get(10)?,
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn upsert_group_member(&self, member: &GroupMemberRecord) -> DbResult<()> {
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            upsert_group_member_tx(&tx, member)?;
            tx.execute(
                "UPDATE gaming_groups SET state_version = state_version + 1, state_updated_at_utc = ?2 WHERE id = ?1",
                params![member.group_id, Utc::now().to_rfc3339()],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn merge_signed_group_state(&self, state: &SignedGroupState) -> DbResult<i64> {
        let existing_members: HashMap<String, GroupMemberRecord> = self
            .list_group_members(&state.group.id)?
            .into_iter()
            .map(|m| (m.peer_id.clone(), m))
            .collect();

        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "INSERT INTO gaming_groups (
                    id, name, description, artwork_b64, accent_color, creator_peer_id,
                    state_version, state_updated_at_utc, invite_code, joined_at_utc, is_left
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0)
                ON CONFLICT(id) DO UPDATE SET
                    name = CASE WHEN excluded.state_version > gaming_groups.state_version THEN excluded.name ELSE gaming_groups.name END,
                    description = CASE WHEN excluded.state_version > gaming_groups.state_version THEN excluded.description ELSE gaming_groups.description END,
                    state_version = MAX(gaming_groups.state_version, excluded.state_version),
                    state_updated_at_utc = CASE WHEN excluded.state_version > gaming_groups.state_version THEN excluded.state_updated_at_utc ELSE gaming_groups.state_updated_at_utc END",
                params![
                    state.group.id,
                    state.group.name,
                    state.group.description,
                    state.group.artwork_b64,
                    state.group.accent_color,
                    state.group.creator_peer_id,
                    state.group.state_version,
                    state.group.state_updated_at_utc.to_rfc3339(),
                    state.group.invite_code,
                    Utc::now().to_rfc3339(),
                ],
            )?;

            for incoming in &state.members {
                let merged =
                    merge_group_member_records(existing_members.get(&incoming.peer_id), incoming);
                upsert_group_member_tx(&tx, &merged)?;
            }

            let new_ver: i64 = tx.query_row(
                "SELECT state_version FROM gaming_groups WHERE id = ?1",
                params![state.group.id],
                |r| r.get(0),
            )?;
            tx.commit()?;
            Ok(new_ver)
        })
    }

    pub fn leave_gaming_group(
        &self,
        group_id: &str,
        updated_local_member: &GroupMemberRecord,
    ) -> DbResult<()> {
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            upsert_group_member_tx(&tx, updated_local_member)?;
            tx.execute(
                "UPDATE gaming_groups SET is_left = 1, state_version = state_version + 1, state_updated_at_utc = ?2 WHERE id = ?1",
                params![group_id, Utc::now().to_rfc3339()],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn is_peer_in_any_shared_circle(&self, peer_id: &str) -> DbResult<bool> {
        self.with_conn(|conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM group_members gm
                 JOIN gaming_groups gg ON gg.id = gm.group_id
                 WHERE gg.is_left = 0 AND gm.peer_id = ?1 AND gm.membership_status = 'active'",
                params![peer_id],
                |r| r.get(0),
            )?;
            Ok(count > 0)
        })
    }

    pub fn get_group_dashboard(
        &self,
        group_id: &str,
        local_peer_id: &str,
        local_display_name: &str,
        local_summary: &LibrarySummaryStats,
        local_games: &[GameLibraryEntry],
        local_currently_playing: Option<String>,
    ) -> DbResult<GroupDashboard> {
        let group = self
            .list_gaming_groups()?
            .into_iter()
            .find(|g| g.id == group_id)
            .ok_or_else(|| DbError::NotFound(format!("group {group_id}")))?;
        let members: Vec<GroupMemberRecord> = self
            .list_group_members(group_id)?
            .into_iter()
            .filter(|m| m.membership_status == "active")
            .collect();
        let snapshots = self.list_all_peer_snapshots()?;

        let mut member_summaries = Vec::new();
        let mut overlap_inputs: Vec<(String, String, Vec<SharedGameStat>)> = Vec::new();
        let mut combined_playtime_seconds = 0_i64;
        let mut combined_weekly_seconds = 0_i64;
        let mut combined_monthly_seconds = 0_i64;
        let mut peer_ids_in_group: Vec<String> = Vec::new();

        for m in members {
            peer_ids_in_group.push(m.peer_id.clone());
            if m.peer_id == local_peer_id {
                combined_playtime_seconds += local_summary.total_playtime_seconds;
                combined_weekly_seconds += local_summary.weekly_playtime_seconds;
                combined_monthly_seconds += local_summary.monthly_playtime_seconds;

                let local_stats: Vec<SharedGameStat> = local_games
                    .iter()
                    .map(|g| SharedGameStat {
                        title_key: normalize_game_title_key(&g.title),
                        title: g.title.clone(),
                        playtime_seconds: g.total_playtime_seconds,
                        completion_status: g.completion_status,
                        is_favorite: g.is_favorite,
                        last_played_utc: g.last_played_utc,
                    })
                    .collect();
                overlap_inputs.push((
                    local_peer_id.to_string(),
                    local_display_name.to_string(),
                    local_stats,
                ));

                member_summaries.push(GroupMemberSummary {
                    member: GroupMemberRecord {
                        display_name: local_display_name.to_string(),
                        ..m
                    },
                    total_playtime_seconds: local_summary.total_playtime_seconds,
                    weekly_playtime_seconds: local_summary.weekly_playtime_seconds,
                    monthly_playtime_seconds: local_summary.monthly_playtime_seconds,
                    games_played_count: local_summary.total_games_played,
                    completed_games_count: local_summary.total_completed_games,
                    currently_playing_title: local_currently_playing.clone(),
                    last_sync_utc: Some(Utc::now()),
                });
            } else if let Some(snap) = snapshots.get(&m.peer_id) {
                let total = snap.total_playtime_seconds.unwrap_or(0);
                let weekly = snap.weekly_playtime_seconds.unwrap_or(0);
                let monthly = snap.monthly_playtime_seconds.unwrap_or(0);
                combined_playtime_seconds += total;
                combined_weekly_seconds += weekly;
                combined_monthly_seconds += monthly;

                let name = snap
                    .display_name
                    .clone()
                    .unwrap_or_else(|| m.display_name.clone());
                overlap_inputs.push((m.peer_id.clone(), name, snap.shared_games.clone()));

                member_summaries.push(GroupMemberSummary {
                    member: m,
                    total_playtime_seconds: total,
                    weekly_playtime_seconds: weekly,
                    monthly_playtime_seconds: monthly,
                    games_played_count: snap.games_played_count.unwrap_or(0),
                    completed_games_count: snap.completed_games_count.unwrap_or(0),
                    currently_playing_title: snap.currently_playing_title.clone(),
                    last_sync_utc: Some(snap.generated_at_utc),
                });
            } else {
                overlap_inputs.push((m.peer_id.clone(), m.display_name.clone(), Vec::new()));
                member_summaries.push(GroupMemberSummary {
                    member: m,
                    total_playtime_seconds: 0,
                    weekly_playtime_seconds: 0,
                    monthly_playtime_seconds: 0,
                    games_played_count: 0,
                    completed_games_count: 0,
                    currently_playing_title: None,
                    last_sync_utc: None,
                });
            }
        }

        member_summaries.sort_by(|a, b| b.total_playtime_seconds.cmp(&a.total_playtime_seconds));
        let (most_played_games, games_played_by_everyone) =
            compute_group_game_overlap(&overlap_inputs);

        let all_events = self.list_activity_feed(100)?;
        let recent_activity = all_events
            .into_iter()
            .filter(|e| {
                e.group_id.as_deref() == Some(group_id)
                    || peer_ids_in_group.contains(&e.actor_peer_id)
            })
            .take(30)
            .collect();

        Ok(GroupDashboard {
            group,
            member_count: member_summaries.len(),
            combined_playtime_seconds,
            combined_weekly_seconds,
            combined_monthly_seconds,
            members: member_summaries,
            most_played_games,
            games_played_by_everyone,
            recent_activity,
        })
    }

    // -------------------------------------------------------------------------
    // Activity Feed, Discovery Cache, Outbox & Replay Nonces
    // -------------------------------------------------------------------------

    pub fn record_activity_event(&self, evt: &SharedActivityEvent) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT OR IGNORE INTO activity_events (
                    id, actor_peer_id, actor_display_name, event_type, game_title,
                    detail_text, duration_seconds, group_id, visibility,
                    occurred_at_utc, signature_b64, is_local
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    evt.id,
                    evt.actor_peer_id,
                    evt.actor_display_name,
                    evt.event_type,
                    evt.game_title,
                    evt.detail_text,
                    evt.duration_seconds,
                    evt.group_id,
                    evt.visibility,
                    evt.occurred_at_utc.to_rfc3339(),
                    evt.signature_b64,
                    i64::from(evt.is_local),
                ],
            )?;
            Ok(())
        })
    }

    pub fn list_activity_feed(&self, limit: i64) -> DbResult<Vec<SharedActivityEvent>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, actor_peer_id, actor_display_name, event_type, game_title,
                        detail_text, duration_seconds, group_id, visibility,
                        occurred_at_utc, signature_b64, is_local
                 FROM activity_events
                 ORDER BY occurred_at_utc DESC
                 LIMIT ?1",
            )?;
            let rows = stmt.query_map(params![limit.clamp(1, 500)], |r| {
                let occurred_raw: String = r.get(9)?;
                Ok(SharedActivityEvent {
                    id: r.get(0)?,
                    actor_peer_id: r.get(1)?,
                    actor_display_name: r.get(2)?,
                    event_type: r.get(3)?,
                    game_title: r.get(4)?,
                    detail_text: r.get(5)?,
                    duration_seconds: r.get(6)?,
                    group_id: r.get(7)?,
                    visibility: r.get(8)?,
                    occurred_at_utc: parse_dt(&occurred_raw),
                    signature_b64: r.get(10)?,
                    is_local: r.get::<_, i64>(11)? != 0,
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn cache_discovery_record(&self, rec: &SignedDiscoveryRecord) -> DbResult<()> {
        let addrs_json = serde_json::to_string(&rec.addrs)?;
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO signed_discovery_records (
                    record_key, peer_id, username, gamer_id, identity_fingerprint,
                    public_key_b64, addrs_json, issued_at_utc, expires_at_utc, signature_b64
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                ON CONFLICT(record_key) DO UPDATE SET
                    addrs_json = excluded.addrs_json,
                    issued_at_utc = excluded.issued_at_utc,
                    expires_at_utc = excluded.expires_at_utc,
                    signature_b64 = excluded.signature_b64",
                params![
                    rec.record_key,
                    rec.peer_id,
                    rec.username,
                    rec.gamer_id,
                    rec.identity_fingerprint,
                    rec.public_key_b64,
                    addrs_json,
                    rec.issued_at_utc.to_rfc3339(),
                    rec.expires_at_utc.to_rfc3339(),
                    rec.signature_b64,
                ],
            )?;
            Ok(())
        })
    }

    pub fn lookup_cached_discovery(&self, query: &str) -> DbResult<Option<SignedDiscoveryRecord>> {
        let now = Utc::now().to_rfc3339();
        let trimmed = query.trim();
        let uname = trimmed.trim_start_matches('@').to_ascii_lowercase();
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT record_key, peer_id, username, gamer_id, identity_fingerprint,
                        public_key_b64, addrs_json, issued_at_utc, expires_at_utc, signature_b64
                 FROM signed_discovery_records
                 WHERE expires_at_utc > ?1
                   AND (peer_id = ?2 OR gamer_id = ?2 COLLATE NOCASE OR username = ?3)
                 LIMIT 1",
                params![now, trimmed, uname],
                |r| {
                    let addrs_raw: String = r.get(6)?;
                    let issued_raw: String = r.get(7)?;
                    let expires_raw: String = r.get(8)?;
                    Ok(SignedDiscoveryRecord {
                        record_key: r.get(0)?,
                        peer_id: r.get(1)?,
                        username: r.get(2)?,
                        gamer_id: r.get(3)?,
                        identity_fingerprint: r.get(4)?,
                        public_key_b64: r.get(5)?,
                        addrs: serde_json::from_str(&addrs_raw).unwrap_or_default(),
                        issued_at_utc: parse_dt(&issued_raw),
                        expires_at_utc: parse_dt(&expires_raw),
                        signature_b64: r.get(9)?,
                    })
                },
            )
            .optional()
            .map_err(DbError::from)
        })
    }

    pub fn enqueue_network_message(
        &self,
        recipient_peer_id: &str,
        message_type: &str,
        payload_json: &str,
        nonce: &str,
        ttl_hours: i64,
    ) -> DbResult<String> {
        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let expires = now + Duration::hours(ttl_hours.clamp(1, 168));
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO pending_network_messages (
                    id, recipient_peer_id, message_type, payload_json, nonce,
                    attempts, next_attempt_utc, expires_at_utc, created_at_utc
                ) VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?6)",
                params![
                    id,
                    recipient_peer_id,
                    message_type,
                    payload_json,
                    nonce,
                    now.to_rfc3339(),
                    expires.to_rfc3339(),
                ],
            )?;
            Ok(id)
        })
    }

    pub fn list_due_network_messages(&self, limit: i64) -> DbResult<Vec<PendingNetworkMessage>> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "DELETE FROM pending_network_messages WHERE expires_at_utc <= ?1",
                params![now],
            )?;
            let mut stmt = conn.prepare(
                "SELECT id, recipient_peer_id, message_type, payload_json, nonce,
                        attempts, next_attempt_utc, expires_at_utc, created_at_utc
                 FROM pending_network_messages
                 WHERE next_attempt_utc <= ?1
                 ORDER BY created_at_utc ASC
                 LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![now, limit], |r| {
                let next_raw: String = r.get(6)?;
                let exp_raw: String = r.get(7)?;
                let created_raw: String = r.get(8)?;
                Ok(PendingNetworkMessage {
                    id: r.get(0)?,
                    recipient_peer_id: r.get(1)?,
                    message_type: r.get(2)?,
                    payload_json: r.get(3)?,
                    nonce: r.get(4)?,
                    attempts: r.get(5)?,
                    next_attempt_utc: parse_dt(&next_raw),
                    expires_at_utc: parse_dt(&exp_raw),
                    created_at_utc: parse_dt(&created_raw),
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn remove_pending_network_message(&self, id: &str) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "DELETE FROM pending_network_messages WHERE id = ?1",
                params![id],
            )?;
            Ok(())
        })
    }

    pub fn bump_pending_network_message(&self, id: &str, attempts: i64) -> DbResult<()> {
        let backoff = (15_i64 * (1_i64 << attempts.clamp(0, 7))).min(1800);
        let next = (Utc::now() + Duration::seconds(backoff)).to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE pending_network_messages
                 SET attempts = attempts + 1, next_attempt_utc = ?2
                 WHERE id = ?1",
                params![id, next],
            )?;
            Ok(())
        })
    }

    /// Returns `true` if this `(peer_id, nonce)` has not been seen before and records it;
    /// returns `false` if it is a replay.
    pub fn check_and_record_nonce(&self, peer_id: &str, nonce: &str) -> DbResult<bool> {
        let now = Utc::now();
        let now_s = now.to_rfc3339();
        let exp_s = (now + Duration::minutes(30)).to_rfc3339();
        let key = format!("{peer_id}:{nonce}");
        self.with_conn(|conn| {
            conn.execute(
                "DELETE FROM seen_message_nonces WHERE expires_at_utc <= ?1",
                params![now_s],
            )?;
            let inserted = conn.execute(
                "INSERT OR IGNORE INTO seen_message_nonces (nonce_key, seen_at_utc, expires_at_utc)
                 VALUES (?1, ?2, ?3)",
                params![key, now_s, exp_s],
            )?;
            Ok(inserted == 1)
        })
    }
}

fn map_sharing_permission_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SharingPermission> {
    let vis_s: String = row.get(3)?;
    let updated_raw: String = row.get(17)?;
    Ok(SharingPermission {
        id: row.get(0)?,
        scope_type: row.get(1)?,
        target_id: row.get(2)?,
        visibility: SharingVisibility::from_str_lossy(&vis_s),
        share_display_name: row.get::<_, i64>(4)? != 0,
        share_avatar: row.get::<_, i64>(5)? != 0,
        share_bio: row.get::<_, i64>(6)? != 0,
        share_total_playtime: row.get::<_, i64>(7)? != 0,
        share_games_played: row.get::<_, i64>(8)? != 0,
        share_favorite_games: row.get::<_, i64>(9)? != 0,
        share_most_played: row.get::<_, i64>(10)? != 0,
        share_completed_games: row.get::<_, i64>(11)? != 0,
        share_individual_game_playtime: row.get::<_, i64>(12)? != 0,
        share_currently_playing: row.get::<_, i64>(13)? != 0,
        share_gaming_activity: row.get::<_, i64>(14)? != 0,
        share_milestones: row.get::<_, i64>(15)? != 0,
        revoked: row.get::<_, i64>(16)? != 0,
        updated_at_utc: parse_dt(&updated_raw),
    })
}

fn upsert_group_member_tx(
    tx: &rusqlite::Transaction<'_>,
    m: &GroupMemberRecord,
) -> DbResult<()> {
    tx.execute(
        "INSERT INTO group_members (
            group_id, peer_id, public_key_b64, display_name, username, gamer_id,
            role, membership_status, version, updated_at_utc, signature_b64
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
        ON CONFLICT(group_id, peer_id) DO UPDATE SET
            display_name = excluded.display_name,
            username = COALESCE(excluded.username, group_members.username),
            role = excluded.role,
            membership_status = excluded.membership_status,
            version = excluded.version,
            updated_at_utc = excluded.updated_at_utc,
            signature_b64 = excluded.signature_b64",
        params![
            m.group_id,
            m.peer_id,
            m.public_key_b64,
            m.display_name,
            m.username,
            m.gamer_id,
            m.role,
            m.membership_status,
            m.version,
            m.updated_at_utc.to_rfc3339(),
            m.signature_b64,
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ugc_core::identity::{
        derive_gamer_id, derive_identity_fingerprint, derive_libp2p_peer_id,
        encode_public_key_b64, generate_signing_key,
    };
    use ugc_core::social::{build_filtered_snapshot, sign_group_member_record, verify_snapshot};
    use ugc_core::{CompletionStatus, InstallSource, LocalProfile};

    #[test]
    fn social_friends_snapshots_blocking_and_circles_work() {
        let db = Database::open_in_memory().unwrap();
        let sk_me = generate_signing_key();
        let sk_friend = generate_signing_key();

        let my_vk = sk_me.verifying_key();
        let friend_vk = sk_friend.verifying_key();
        let my_pid = derive_libp2p_peer_id(&my_vk);
        let friend_pid = derive_libp2p_peer_id(&friend_vk);

        let my_info = PeerIdentityInfo {
            peer_id: my_pid.clone(),
            public_key_b64: encode_public_key_b64(&my_vk),
            identity_fingerprint: derive_identity_fingerprint(&my_vk),
            gamer_id: derive_gamer_id(&my_vk),
            username: Some("mayank7".to_string()),
            username_discoverable: true,
            key_storage_mode: "sealed_local".to_string(),
            created_at_utc: Utc::now(),
            updated_at_utc: Utc::now(),
        };
        db.save_peer_identity(&my_info, Some("sealed")).unwrap();
        assert_eq!(db.get_peer_identity().unwrap().unwrap().0.peer_id, my_pid);

        // Add friend contact
        let contact = FriendContact {
            peer_id: friend_pid.clone(),
            public_key_b64: encode_public_key_b64(&friend_vk),
            identity_fingerprint: derive_identity_fingerprint(&friend_vk),
            gamer_id: derive_gamer_id(&friend_vk),
            username: Some("aditya".to_string()),
            display_name: "Aditya".to_string(),
            avatar_b64: None,
            bio: Some("Ajmer gamer".to_string()),
            connection_status: PeerConnectionStatus::Direct,
            last_seen_addrs: vec![],
            last_sync_utc: Some(Utc::now()),
            added_at_utc: Utc::now(),
            updated_at_utc: Utc::now(),
        };
        db.upsert_friend_contact(&contact).unwrap();
        assert_eq!(db.list_friends().unwrap().len(), 1);

        // Build & verify filtered snapshot from friend
        let perm = db.get_global_sharing_permission().unwrap();
        let friend_profile = LocalProfile {
            display_name: "Aditya".to_string(),
            avatar_path: None,
            bio: Some("RPG fan".to_string()),
            featured_game_ids: vec![],
            card_theme: "obsidian".to_string(),
            updated_at_utc: Utc::now(),
        };
        let friend_games = vec![GameLibraryEntry {
            id: "g1".to_string(),
            title: "Elden Ring".to_string(),
            completion_status: CompletionStatus::Playing,
            is_favorite: true,
            personal_rating: Some(10),
            primary_source: InstallSource::Steam,
            total_playtime_seconds: 30 * 3600,
            session_count: 10,
            last_played_utc: Some(Utc::now()),
            cover_path: None,
            hero_path: None,
            dominant_color: None,
            genres: vec![],
            tags: vec![],
            collection_ids: vec![],
            is_running: false,
        }];
        let friend_summary = LibrarySummaryStats {
            total_games: 1,
            total_games_played: 1,
            total_games_unplayed: 0,
            total_completed_games: 0,
            total_playtime_seconds: 30 * 3600,
            total_sessions: 10,
            average_session_seconds: 3 * 3600,
            longest_session_seconds: 5 * 3600,
            active_sessions_count: 0,
            weekly_playtime_seconds: 5 * 3600,
            monthly_playtime_seconds: 15 * 3600,
        };
        let snap = build_filtered_snapshot(
            &sk_friend,
            Some("aditya".to_string()),
            &friend_profile,
            None,
            &friend_summary,
            4,
            &friend_games,
            Some("Elden Ring".to_string()),
            &[],
            &perm,
            1,
            true,
        )
        .unwrap();
        verify_snapshot(&snap).unwrap();
        db.upsert_peer_snapshot(&snap).unwrap();

        // Create Gaming Circle & aggregate group dashboard
        let m_me = sign_group_member_record(
            &sk_me,
            "grp-1",
            &my_pid,
            &my_info.public_key_b64,
            "Mayank",
            Some("mayank7".to_string()),
            &my_info.gamer_id,
            "owner",
            "active",
            1,
        )
        .unwrap();
        let group = GamingGroup {
            id: "grp-1".to_string(),
            name: "Night Owls".to_string(),
            description: None,
            artwork_b64: None,
            accent_color: "#e11d74".to_string(),
            creator_peer_id: my_pid.clone(),
            state_version: 1,
            state_updated_at_utc: Utc::now(),
            invite_code: None,
            joined_at_utc: Utc::now(),
            is_left: false,
        };
        db.create_gaming_group(&group, &m_me).unwrap();
        let m_friend = sign_group_member_record(
            &sk_me,
            "grp-1",
            &friend_pid,
            &contact.public_key_b64,
            "Aditya",
            Some("aditya".to_string()),
            &contact.gamer_id,
            "member",
            "active",
            2,
        )
        .unwrap();
        db.upsert_group_member(&m_friend).unwrap();

        let my_summary = LibrarySummaryStats {
            total_playtime_seconds: 42 * 3600,
            ..Default::default()
        };
        let my_games = vec![GameLibraryEntry {
            title: "Elden Ring".to_string(),
            total_playtime_seconds: 42 * 3600,
            ..friend_games[0].clone()
        }];
        let dash = db
            .get_group_dashboard("grp-1", &my_pid, "Mayank", &my_summary, &my_games, None)
            .unwrap();
        assert_eq!(dash.member_count, 2);
        assert_eq!(dash.combined_playtime_seconds, 72 * 3600);
        assert_eq!(dash.games_played_by_everyone.len(), 1);
        assert_eq!(dash.games_played_by_everyone[0].total_group_seconds, 72 * 3600);

        // Replay nonce protection
        assert!(db.check_and_record_nonce(&friend_pid, "nonce-1").unwrap());
        assert!(!db.check_and_record_nonce(&friend_pid, "nonce-1").unwrap());

        // Blocking removes friend & snapshots & marks permission revoked
        db.block_peer(&friend_pid, Some("aditya"), Some("Aditya"), Some("spam"))
            .unwrap();
        assert!(db.list_friends().unwrap().is_empty());
        assert!(db.get_peer_snapshot(&friend_pid).unwrap().is_none());
        assert!(db.get_effective_sharing_permission(&friend_pid).unwrap().revoked);
    }
}
