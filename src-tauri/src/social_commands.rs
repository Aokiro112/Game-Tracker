use std::collections::HashMap;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use ugc_core::identity::{
    create_signed_invite, decode_and_verify_invite, export_encrypted_identity, generate_qr_svg,
    normalize_username, IdentityBackupMeta, PeerIdentityInfo,
};
use ugc_core::social::{
    build_signed_discovery_record, merge_group_member_records, normalize_game_title_key,
    sign_friend_request, sign_group_member_record, BlockedPeer, FriendComparisonResult,
    FriendContact, FriendRequestRecord, GameComparisonRow, GamingGroup, GroupDashboard,
    PeerConnectionStatus, SharedActivityEvent, SharedProfileSnapshot, SharingPermission,
    SignedDiscoveryRecord, SignedGroupState,
};
use ugc_db::social_repo::FriendDeviceRecord;
use ugc_p2p::{P2pNetworkStatus, WirePayload};
use uuid::Uuid;

use crate::identity_service::import_and_activate_identity_backup;
use crate::p2p_service::parse_multiaddrs;
use crate::state::AppState;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SocialBootstrapPayload {
    pub identity: PeerIdentityInfo,
    pub p2p_status: P2pNetworkStatus,
    pub friends: Vec<FriendContact>,
    pub requests: Vec<FriendRequestRecord>,
    pub blocked: Vec<BlockedPeer>,
    pub permissions: Vec<SharingPermission>,
    pub snapshots: HashMap<String, SharedProfileSnapshot>,
    pub circles: Vec<GamingGroup>,
    pub activity_feed: Vec<SharedActivityEvent>,
    pub devices: Vec<FriendDeviceRecord>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedInviteResult {
    pub invite_code: String,
    pub qr_svg: String,
    pub expires_at_utc: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaderboardRow {
    pub peer_id: String,
    pub display_name: String,
    pub username: Option<String>,
    pub is_local: bool,
    pub total_playtime_seconds: i64,
    pub weekly_playtime_seconds: i64,
    pub monthly_playtime_seconds: i64,
    pub completed_games_count: i64,
    pub last_sync_utc: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CircleInvitePayload {
    pub state: SignedGroupState,
    pub host_addrs: Vec<String>,
}

#[tauri::command]
pub async fn get_social_bootstrap(
    state: State<'_, AppState>,
) -> Result<SocialBootstrapPayload, String> {
    let identity = state.p2p.identity_snapshot();
    let p2p_status = state.p2p.status().await;
    let friends = state.db.list_friends().map_err(|e| e.to_string())?;
    let requests = state.db.list_friend_requests().map_err(|e| e.to_string())?;
    let blocked = state.db.list_blocked_peers().map_err(|e| e.to_string())?;
    let permissions = state
        .db
        .list_sharing_permissions()
        .map_err(|e| e.to_string())?;
    let snapshots = state
        .db
        .list_all_peer_snapshots()
        .map_err(|e| e.to_string())?;
    let circles = state.db.list_gaming_groups().map_err(|e| e.to_string())?;
    let activity_feed = state
        .db
        .list_activity_feed(80)
        .map_err(|e| e.to_string())?;
    let devices = state
        .db
        .list_devices_for_owner(&identity.peer_id)
        .map_err(|e| e.to_string())?;

    Ok(SocialBootstrapPayload {
        identity,
        p2p_status,
        friends,
        requests,
        blocked,
        permissions,
        snapshots,
        circles,
        activity_feed,
        devices,
    })
}

#[tauri::command]
pub async fn set_peer_username(
    app: AppHandle,
    state: State<'_, AppState>,
    username: Option<String>,
    discoverable: bool,
) -> Result<PeerIdentityInfo, String> {
    let clean = match username {
        Some(ref u) if !u.trim().is_empty() => {
            Some(normalize_username(u).map_err(|e| e.to_string())?)
        }
        _ => None,
    };
    let updated = state
        .db
        .update_peer_username(clean.as_deref(), discoverable)
        .map_err(|e| e.to_string())?;
    let _ = state
        .db
        .set_setting("p2p.dht_discovery_enabled", if discoverable { "true" } else { "false" });
    let sk = state.p2p.signing_key_clone();
    state.p2p.update_identity(updated.clone(), sk.clone());

    if discoverable {
        let st = state.p2p.status().await;
        if st.running {
            let mut addrs = st.external_addrs;
            addrs.extend(st.relay_reservations);
            if addrs.is_empty() {
                addrs.extend(st.listen_addrs);
            }
            if let Ok(rec) = build_signed_discovery_record(&sk, updated.username.clone(), addrs, 24) {
                let _ = state.db.cache_discovery_record(&rec);
                if let Ok(h) = state
                    .p2p
                    .ensure_started(app.clone(), state.db.clone(), state.tracker.clone())
                    .await
                {
                    let _ = h.publish_discovery_record(rec).await;
                }
            }
        }
    }
    let _ = app.emit("p2p://update", ());
    Ok(updated)
}

#[tauri::command]
pub async fn generate_friend_invite(
    app: AppHandle,
    state: State<'_, AppState>,
    ttl_hours: Option<i64>,
) -> Result<GeneratedInviteResult, String> {
    if !state.p2p.status().await.running {
        let _ = state.db.set_setting("p2p.enabled", "true");
        let _ = state
            .p2p
            .ensure_started(app.clone(), state.db.clone(), state.tracker.clone())
            .await;
        // Give AutoRelay up to 2.5s to reserve a public /p2p-circuit relay address for cross-city invites.
        for _ in 0..10 {
            let st = state.p2p.status().await;
            if !st.relay_reservations.is_empty() || !st.external_addrs.is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
        let _ = app.emit("p2p://update", ());
    }
    let sk = state.p2p.signing_key_clone();
    let id_info = state.p2p.identity_snapshot();
    let profile = state.db.get_local_profile().map_err(|e| e.to_string())?;
    let st = state.p2p.status().await;
    let mut addrs = st.relay_reservations;
    addrs.extend(st.external_addrs);
    if addrs.is_empty() {
        addrs.extend(st.listen_addrs);
    }
    let (payload, invite_code) = create_signed_invite(
        &sk,
        &profile.display_name,
        id_info.username,
        addrs,
        ttl_hours.unwrap_or(72),
    )
    .map_err(|e| e.to_string())?;
    let qr_svg = generate_qr_svg(&invite_code).map_err(|e| e.to_string())?;
    Ok(GeneratedInviteResult {
        invite_code,
        qr_svg,
        expires_at_utc: payload.expires_at_utc.to_rfc3339(),
    })
}

#[tauri::command]
pub fn export_encrypted_identity_backup(
    state: State<'_, AppState>,
    passphrase: String,
) -> Result<String, String> {
    let sk = state.p2p.signing_key_clone();
    let id_info = state.p2p.identity_snapshot();
    let profile = state.db.get_local_profile().map_err(|e| e.to_string())?;
    export_encrypted_identity(
        &sk,
        &passphrase,
        &IdentityBackupMeta {
            username: id_info.username,
            display_name: profile.display_name,
            created_at_utc: id_info.created_at_utc,
        },
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_encrypted_identity_backup(
    app: AppHandle,
    state: State<'_, AppState>,
    backup_json: String,
    passphrase: String,
) -> Result<PeerIdentityInfo, String> {
    let was_running = state.p2p.status().await.running;
    if was_running {
        state.p2p.stop(app.clone()).await;
    }
    let (info, sk) = import_and_activate_identity_backup(
        &state.db,
        &state.data_dir,
        &backup_json,
        &passphrase,
    )?;
    state.p2p.update_identity(info.clone(), sk);
    if was_running {
        let _ = state
            .p2p
            .ensure_started(app.clone(), state.db.clone(), state.tracker.clone())
            .await;
    }
    let _ = app.emit("p2p://update", ());
    Ok(info)
}

#[tauri::command]
pub fn revoke_identity_device(state: State<'_, AppState>, device_id: String) -> Result<(), String> {
    state.db.revoke_device(&device_id).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn set_p2p_enabled(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<P2pNetworkStatus, String> {
    state
        .db
        .set_setting("p2p.enabled", if enabled { "true" } else { "false" })
        .map_err(|e| e.to_string())?;
    if enabled {
        state
            .p2p
            .ensure_started(app, state.db.clone(), state.tracker.clone())
            .await?;
    } else {
        state.p2p.stop(app).await;
    }
    Ok(state.p2p.status().await)
}

#[tauri::command]
pub async fn get_p2p_status(state: State<'_, AppState>) -> Result<P2pNetworkStatus, String> {
    Ok(state.p2p.status().await)
}

#[tauri::command]
pub async fn search_dht_user(
    app: AppHandle,
    state: State<'_, AppState>,
    query: String,
) -> Result<SignedDiscoveryRecord, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("Enter a @username, Peer ID, or Gamer ID".to_string());
    }
    if !state.p2p.status().await.running {
        state
            .p2p
            .ensure_started(app, state.db.clone(), state.tracker.clone())
            .await?;
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    state.p2p.lookup_username_or_peer(&state.db, trimmed).await
}

#[tauri::command]
pub async fn send_friend_request(
    app: AppHandle,
    state: State<'_, AppState>,
    target_input: String,
    message: Option<String>,
) -> Result<FriendRequestRecord, String> {
    let trimmed = target_input.trim();
    if trimmed.is_empty() {
        return Err("Enter an invite code, @username, or Peer ID".to_string());
    }

    let my_info = state.p2p.identity_snapshot();
    let (target_peer_id, target_pubkey, target_fp, target_gamer_id, target_username, target_display, target_addrs, invite_used) =
        if trimmed.starts_with("ugc://invite/") {
            let inv = decode_and_verify_invite(trimmed).map_err(|e| e.to_string())?;
            (
                inv.peer_id,
                inv.public_key_b64,
                inv.identity_fingerprint,
                inv.gamer_id,
                inv.username,
                inv.display_name,
                inv.addrs,
                Some(trimmed.to_string()),
            )
        } else {
            let rec = state.p2p.lookup_username_or_peer(&state.db, trimmed).await?;
            let display = rec
                .username
                .clone()
                .unwrap_or_else(|| rec.gamer_id.clone());
            (
                rec.peer_id,
                rec.public_key_b64,
                rec.identity_fingerprint,
                rec.gamer_id,
                rec.username,
                display,
                rec.addrs,
                None,
            )
        };

    if target_peer_id == my_info.peer_id {
        return Err("You cannot add yourself as a friend.".to_string());
    }
    if state
        .db
        .is_peer_blocked(&target_peer_id)
        .map_err(|e| e.to_string())?
    {
        return Err("This peer is currently blocked.".to_string());
    }

    let request_id = Uuid::new_v4().to_string();
    let my_profile = state.db.get_local_profile().map_err(|e| e.to_string())?;
    let sk = state.p2p.signing_key_clone();
    let st = state.p2p.status().await;
    let mut my_addrs = st.relay_reservations;
    my_addrs.extend(st.external_addrs);
    if my_addrs.is_empty() {
        my_addrs.extend(st.listen_addrs);
    }

    let signed_msg = sign_friend_request(
        &sk,
        &request_id,
        my_info.username,
        &my_profile.display_name,
        message.clone(),
        my_addrs,
    )
    .map_err(|e| e.to_string())?;

    let req_record = FriendRequestRecord {
        id: request_id.clone(),
        direction: "outgoing".to_string(),
        peer_id: target_peer_id.clone(),
        public_key_b64: target_pubkey,
        identity_fingerprint: target_fp,
        gamer_id: target_gamer_id,
        username: target_username,
        display_name: target_display,
        message,
        invite_code: invite_used,
        status: "pending".to_string(),
        signature_b64: signed_msg.signature_b64.clone(),
        created_at_utc: Utc::now(),
        updated_at_utc: Utc::now(),
    };
    state
        .db
        .upsert_friend_request(&req_record)
        .map_err(|e| e.to_string())?;

    if !st.running {
        let _ = state.db.set_setting("p2p.enabled", "true");
        let _ = state
            .p2p
            .ensure_started(app.clone(), state.db.clone(), state.tracker.clone())
            .await;
    }

    let _ = state
        .p2p
        .send_or_queue(
            &state.db,
            &target_peer_id,
            parse_multiaddrs(&target_addrs),
            "friend_request",
            WirePayload::FriendRequest(signed_msg),
        )
        .await?;

    let _ = app.emit("p2p://update", ());
    Ok(req_record)
}

#[tauri::command]
pub async fn respond_friend_request(
    app: AppHandle,
    state: State<'_, AppState>,
    request_id: String,
    accept: bool,
) -> Result<(), String> {
    let req = state
        .db
        .list_friend_requests()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|r| r.id == request_id)
        .ok_or_else(|| "friend request not found".to_string())?;

    if accept {
        state
            .db
            .update_friend_request_status(&request_id, "accepted")
            .map_err(|e| e.to_string())?;
        let contact = FriendContact {
            peer_id: req.peer_id.clone(),
            public_key_b64: req.public_key_b64.clone(),
            identity_fingerprint: req.identity_fingerprint.clone(),
            gamer_id: req.gamer_id.clone(),
            username: req.username.clone(),
            display_name: req.display_name.clone(),
            avatar_b64: None,
            bio: None,
            connection_status: PeerConnectionStatus::Connecting,
            last_seen_addrs: Vec::new(),
            last_sync_utc: None,
            added_at_utc: Utc::now(),
            updated_at_utc: Utc::now(),
        };
        state
            .db
            .upsert_friend_contact(&contact)
            .map_err(|e| e.to_string())?;

        if let Ok(snap) =
            state
                .p2p
                .build_local_snapshot_for_peer(&state.db, &state.tracker, &req.peer_id)
        {
            let _ = state
                .p2p
                .send_or_queue(
                    &state.db,
                    &req.peer_id,
                    Vec::new(),
                    "friend_accept",
                    WirePayload::FriendAccept {
                        request_id,
                        snapshot: snap,
                    },
                )
                .await;
        }
    } else {
        state
            .db
            .update_friend_request_status(&request_id, "rejected")
            .map_err(|e| e.to_string())?;
    }
    let _ = app.emit("p2p://update", ());
    Ok(())
}

#[tauri::command]
pub async fn remove_friend(
    app: AppHandle,
    state: State<'_, AppState>,
    peer_id: String,
) -> Result<(), String> {
    let _ = state
        .p2p
        .send_or_queue(
            &state.db,
            &peer_id,
            Vec::new(),
            "revoke_access",
            WirePayload::RevokeAccess,
        )
        .await;
    state.db.remove_friend(&peer_id).map_err(|e| e.to_string())?;
    let _ = app.emit("p2p://update", ());
    Ok(())
}

#[tauri::command]
pub async fn block_peer(
    app: AppHandle,
    state: State<'_, AppState>,
    peer_id: String,
    reason: Option<String>,
) -> Result<(), String> {
    let friend = state.db.get_friend(&peer_id).ok().flatten();
    state
        .db
        .block_peer(
            &peer_id,
            friend.as_ref().and_then(|f| f.username.as_deref()),
            friend.as_ref().map(|f| f.display_name.as_str()),
            reason.as_deref(),
        )
        .map_err(|e| e.to_string())?;
    state.p2p.refresh_blocked(&state.db).await;
    let _ = app.emit("p2p://update", ());
    Ok(())
}

#[tauri::command]
pub async fn unblock_peer(
    app: AppHandle,
    state: State<'_, AppState>,
    peer_id: String,
) -> Result<(), String> {
    state.db.unblock_peer(&peer_id).map_err(|e| e.to_string())?;
    state.p2p.refresh_blocked(&state.db).await;
    let _ = app.emit("p2p://update", ());
    Ok(())
}

#[tauri::command]
pub async fn upsert_sharing_permission(
    app: AppHandle,
    state: State<'_, AppState>,
    permission: SharingPermission,
) -> Result<(), String> {
    state
        .db
        .upsert_sharing_permission(&permission)
        .map_err(|e| e.to_string())?;
    if permission.scope_type == "friend" && permission.revoked {
        let _ = state
            .p2p
            .send_or_queue(
                &state.db,
                &permission.target_id,
                Vec::new(),
                "revoke_access",
                WirePayload::RevokeAccess,
            )
            .await;
    }
    let _ = app.emit("p2p://update", ());
    Ok(())
}

#[tauri::command]
pub async fn sync_friend_now(
    app: AppHandle,
    state: State<'_, AppState>,
    peer_id: String,
) -> Result<bool, String> {
    let friend = state
        .db
        .get_friend(&peer_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "friend not found".to_string())?;

    if !state.p2p.status().await.running {
        state
            .p2p
            .ensure_started(app.clone(), state.db.clone(), state.tracker.clone())
            .await?;
    }

    let since = state
        .db
        .get_peer_snapshot(&peer_id)
        .ok()
        .flatten()
        .map(|s| s.snapshot_version)
        .unwrap_or(0);
    let addrs = parse_multiaddrs(&friend.last_seen_addrs);

    let sent_pull = state
        .p2p
        .send_or_queue(
            &state.db,
            &peer_id,
            addrs.clone(),
            "sync_request",
            WirePayload::SyncRequest {
                since_snapshot_version: since,
            },
        )
        .await?;

    if let Ok(snap) =
        state
            .p2p
            .build_local_snapshot_for_peer(&state.db, &state.tracker, &peer_id)
    {
        let _ = state
            .p2p
            .send_or_queue(
                &state.db,
                &peer_id,
                addrs,
                "push_snapshot",
                WirePayload::PushSnapshot(snap),
            )
            .await;
    }

    let _ = app.emit("p2p://update", ());
    Ok(sent_pull)
}

#[tauri::command]
pub fn compare_with_friend(
    state: State<'_, AppState>,
    peer_id: String,
) -> Result<FriendComparisonResult, String> {
    let friend = state
        .db
        .get_friend(&peer_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "friend not found".to_string())?;
    let snapshot = state
        .db
        .get_peer_snapshot(&peer_id)
        .map_err(|e| e.to_string())?;
    let summary = state.db.get_summary_stats().map_err(|e| e.to_string())?;
    let analytics = state
        .db
        .get_analytics_report("this_month", None, None)
        .map_err(|e| e.to_string())?;
    let local_games = state.db.list_library_entries().map_err(|e| e.to_string())?;

    let mut local_by_key = HashMap::new();
    for g in local_games {
        local_by_key.insert(normalize_game_title_key(&g.title), g);
    }

    let mut shared_game_comparisons = Vec::new();
    if let Some(ref snap) = snapshot {
        for fg in &snap.shared_games {
            let key = if fg.title_key.is_empty() {
                normalize_game_title_key(&fg.title)
            } else {
                fg.title_key.clone()
            };
            let local_match = local_by_key.get(&key);
            if local_match.is_some() || fg.playtime_seconds > 0 {
                let local_secs = local_match.map(|l| l.total_playtime_seconds).unwrap_or(0);
                shared_game_comparisons.push(GameComparisonRow {
                    title_key: key,
                    title: fg.title.clone(),
                    local_seconds: local_secs,
                    friend_seconds: fg.playtime_seconds,
                    combined_seconds: local_secs + fg.playtime_seconds,
                    local_status: local_match.map(|l| l.completion_status),
                    friend_status: fg.completion_status,
                });
            }
        }
        shared_game_comparisons.sort_by(|a, b| b.combined_seconds.cmp(&a.combined_seconds));
    }

    Ok(FriendComparisonResult {
        friend,
        snapshot,
        local_total_seconds: summary.total_playtime_seconds,
        local_weekly_seconds: summary.weekly_playtime_seconds,
        local_monthly_seconds: summary.monthly_playtime_seconds,
        local_completed_games: summary.total_completed_games,
        local_avg_session_seconds: summary.average_session_seconds,
        local_streak_days: analytics.streaks.current_streak_days,
        shared_game_comparisons,
    })
}

#[tauri::command]
pub fn get_friends_leaderboard(state: State<'_, AppState>) -> Result<Vec<LeaderboardRow>, String> {
    let id_info = state.p2p.identity_snapshot();
    let profile = state.db.get_local_profile().map_err(|e| e.to_string())?;
    let summary = state.db.get_summary_stats().map_err(|e| e.to_string())?;
    let friends = state.db.list_friends().map_err(|e| e.to_string())?;
    let snapshots = state
        .db
        .list_all_peer_snapshots()
        .map_err(|e| e.to_string())?;

    let mut rows = vec![LeaderboardRow {
        peer_id: id_info.peer_id,
        display_name: profile.display_name,
        username: id_info.username,
        is_local: true,
        total_playtime_seconds: summary.total_playtime_seconds,
        weekly_playtime_seconds: summary.weekly_playtime_seconds,
        monthly_playtime_seconds: summary.monthly_playtime_seconds,
        completed_games_count: summary.total_completed_games,
        last_sync_utc: Some(Utc::now().to_rfc3339()),
    }];

    for f in friends {
        let snap = snapshots.get(&f.peer_id);
        rows.push(LeaderboardRow {
            peer_id: f.peer_id,
            display_name: f.display_name,
            username: f.username,
            is_local: false,
            total_playtime_seconds: snap.and_then(|s| s.total_playtime_seconds).unwrap_or(0),
            weekly_playtime_seconds: snap.and_then(|s| s.weekly_playtime_seconds).unwrap_or(0),
            monthly_playtime_seconds: snap.and_then(|s| s.monthly_playtime_seconds).unwrap_or(0),
            completed_games_count: snap.and_then(|s| s.completed_games_count).unwrap_or(0),
            last_sync_utc: f.last_sync_utc.map(|d| d.to_rfc3339()),
        });
    }

    rows.sort_by(|a, b| b.total_playtime_seconds.cmp(&a.total_playtime_seconds));
    Ok(rows)
}

// -----------------------------------------------------------------------------
// Gaming Circles (Decentralized Groups)
// -----------------------------------------------------------------------------

#[tauri::command]
pub fn create_gaming_circle(
    state: State<'_, AppState>,
    name: String,
    description: Option<String>,
    accent_color: Option<String>,
) -> Result<GamingGroup, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Circle name cannot be empty".to_string());
    }
    let id_info = state.p2p.identity_snapshot();
    let profile = state.db.get_local_profile().map_err(|e| e.to_string())?;
    let sk = state.p2p.signing_key_clone();
    let group_id = Uuid::new_v4().to_string();
    let now = Utc::now();

    let creator_member = sign_group_member_record(
        &sk,
        &group_id,
        &id_info.peer_id,
        &id_info.public_key_b64,
        &profile.display_name,
        id_info.username,
        &id_info.gamer_id,
        "owner",
        "active",
        1,
    )
    .map_err(|e| e.to_string())?;

    let mut group = GamingGroup {
        id: group_id.clone(),
        name: trimmed.to_string(),
        description: description.and_then(|d| if d.trim().is_empty() { None } else { Some(d.trim().to_string()) }),
        artwork_b64: None,
        accent_color: accent_color.unwrap_or_else(|| "#e11d74".to_string()),
        creator_peer_id: id_info.peer_id,
        state_version: 1,
        state_updated_at_utc: now,
        invite_code: None,
        joined_at_utc: now,
        is_left: false,
    };
    let invite_payload = CircleInvitePayload {
        state: SignedGroupState {
            group: group.clone(),
            members: vec![creator_member.clone()],
        },
        host_addrs: Vec::new(),
    };
    let code_bytes = serde_json::to_vec(&invite_payload).map_err(|e| e.to_string())?;
    group.invite_code = Some(format!("ugc://circle/{}", B64.encode(code_bytes)));

    state
        .db
        .create_gaming_group(&group, &creator_member)
        .map_err(|e| e.to_string())?;
    Ok(group)
}

#[tauri::command]
pub async fn invite_friend_to_circle(
    app: AppHandle,
    state: State<'_, AppState>,
    group_id: String,
    friend_peer_id: String,
) -> Result<(), String> {
    let friend = state
        .db
        .get_friend(&friend_peer_id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "friend not found".to_string())?;
    let existing = state
        .db
        .list_group_members(&group_id)
        .map_err(|e| e.to_string())?;
    let next_ver = existing
        .iter()
        .find(|m| m.peer_id == friend_peer_id)
        .map(|m| m.version + 1)
        .unwrap_or(1);

    let sk = state.p2p.signing_key_clone();
    let new_member = sign_group_member_record(
        &sk,
        &group_id,
        &friend.peer_id,
        &friend.public_key_b64,
        &friend.display_name,
        friend.username,
        &friend.gamer_id,
        "member",
        "active",
        next_ver,
    )
    .map_err(|e| e.to_string())?;

    state
        .db
        .upsert_group_member(&new_member)
        .map_err(|e| e.to_string())?;
    broadcast_circle_state(&state, &group_id).await;
    let _ = app.emit("p2p://update", ());
    Ok(())
}

#[tauri::command]
pub async fn join_gaming_circle_invite(
    app: AppHandle,
    state: State<'_, AppState>,
    invite_code: String,
) -> Result<GamingGroup, String> {
    let raw = invite_code
        .trim()
        .strip_prefix("ugc://circle/")
        .unwrap_or_else(|| invite_code.trim());
    let bytes = B64
        .decode(raw)
        .map_err(|e| format!("invalid circle invite encoding: {e}"))?;
    let payload: CircleInvitePayload =
        serde_json::from_slice(&bytes).map_err(|e| format!("invalid circle invite JSON: {e}"))?;

    let mut group_state = payload.state;
    let id_info = state.p2p.identity_snapshot();
    let profile = state.db.get_local_profile().map_err(|e| e.to_string())?;
    let sk = state.p2p.signing_key_clone();

    let existing_ver = group_state
        .members
        .iter()
        .find(|m| m.peer_id == id_info.peer_id)
        .map(|m| m.version + 1)
        .unwrap_or(1);
    let self_member = sign_group_member_record(
        &sk,
        &group_state.group.id,
        &id_info.peer_id,
        &id_info.public_key_b64,
        &profile.display_name,
        id_info.username,
        &id_info.gamer_id,
        "member",
        "active",
        existing_ver,
    )
    .map_err(|e| e.to_string())?;

    let existing_idx = group_state
        .members
        .iter()
        .position(|m| m.peer_id == id_info.peer_id);
    if let Some(i) = existing_idx {
        group_state.members[i] = merge_group_member_records(Some(&group_state.members[i]), &self_member);
    } else {
        group_state.members.push(self_member);
    }
    group_state.group.state_version += 1;

    state
        .db
        .merge_signed_group_state(&group_state)
        .map_err(|e| e.to_string())?;
    broadcast_circle_state(&state, &group_state.group.id).await;
    let _ = app.emit("p2p://update", ());

    state
        .db
        .list_gaming_groups()
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|g| g.id == group_state.group.id)
        .ok_or_else(|| "joined group not found".to_string())
}

#[tauri::command]
pub async fn remove_circle_member(
    app: AppHandle,
    state: State<'_, AppState>,
    group_id: String,
    member_peer_id: String,
) -> Result<(), String> {
    let members = state
        .db
        .list_group_members(&group_id)
        .map_err(|e| e.to_string())?;
    let target = members
        .into_iter()
        .find(|m| m.peer_id == member_peer_id)
        .ok_or_else(|| "member not found".to_string())?;
    let sk = state.p2p.signing_key_clone();
    let updated = sign_group_member_record(
        &sk,
        &group_id,
        &target.peer_id,
        &target.public_key_b64,
        &target.display_name,
        target.username,
        &target.gamer_id,
        &target.role,
        "removed",
        target.version + 1,
    )
    .map_err(|e| e.to_string())?;
    state
        .db
        .upsert_group_member(&updated)
        .map_err(|e| e.to_string())?;
    broadcast_circle_state(&state, &group_id).await;
    let _ = app.emit("p2p://update", ());
    Ok(())
}

#[tauri::command]
pub async fn leave_gaming_circle(
    app: AppHandle,
    state: State<'_, AppState>,
    group_id: String,
) -> Result<(), String> {
    let id_info = state.p2p.identity_snapshot();
    let profile = state.db.get_local_profile().map_err(|e| e.to_string())?;
    let sk = state.p2p.signing_key_clone();
    let members = state
        .db
        .list_group_members(&group_id)
        .map_err(|e| e.to_string())?;
    let cur_ver = members
        .iter()
        .find(|m| m.peer_id == id_info.peer_id)
        .map(|m| m.version + 1)
        .unwrap_or(2);
    let left_rec = sign_group_member_record(
        &sk,
        &group_id,
        &id_info.peer_id,
        &id_info.public_key_b64,
        &profile.display_name,
        id_info.username,
        &id_info.gamer_id,
        "member",
        "left",
        cur_ver,
    )
    .map_err(|e| e.to_string())?;
    broadcast_circle_state(&state, &group_id).await;
    state
        .db
        .leave_gaming_group(&group_id, &left_rec)
        .map_err(|e| e.to_string())?;
    let _ = app.emit("p2p://update", ());
    Ok(())
}

#[tauri::command]
pub fn get_circle_dashboard(
    state: State<'_, AppState>,
    group_id: String,
) -> Result<GroupDashboard, String> {
    let id_info = state.p2p.identity_snapshot();
    let profile = state.db.get_local_profile().map_err(|e| e.to_string())?;
    let summary = state.db.get_summary_stats().map_err(|e| e.to_string())?;
    let games = state.db.list_library_entries().map_err(|e| e.to_string())?;
    let currently_playing = state
        .tracker
        .snapshot(&state.db)
        .active_sessions
        .first()
        .map(|s| s.game_title.clone());
    state
        .db
        .get_group_dashboard(
            &group_id,
            &id_info.peer_id,
            &profile.display_name,
            &summary,
            &games,
            currently_playing,
        )
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn sync_gaming_circle(
    app: AppHandle,
    state: State<'_, AppState>,
    group_id: String,
) -> Result<(), String> {
    broadcast_circle_state(&state, &group_id).await;
    let _ = app.emit("p2p://update", ());
    Ok(())
}

async fn broadcast_circle_state(state: &AppState, group_id: &str) {
    let Ok(Some(group)) = state
        .db
        .list_gaming_groups()
        .map(|list| list.into_iter().find(|g| g.id == group_id))
    else {
        return;
    };
    let Ok(members) = state.db.list_group_members(group_id) else {
        return;
    };
    let my_peer_id = state.p2p.identity_snapshot().peer_id;
    let signed_state = SignedGroupState {
        group,
        members: members.clone(),
    };
    for m in members {
        if m.peer_id == my_peer_id || m.membership_status != "active" {
            continue;
        }
        let addrs = state
            .db
            .get_friend(&m.peer_id)
            .ok()
            .flatten()
            .map(|f| parse_multiaddrs(&f.last_seen_addrs))
            .unwrap_or_default();
        let _ = state
            .p2p
            .send_or_queue(
                &state.db,
                &m.peer_id,
                addrs,
                "group_state_sync",
                WirePayload::GroupStateSync(signed_state.clone()),
            )
            .await;
    }
}
