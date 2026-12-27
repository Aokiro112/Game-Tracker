use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use ed25519_dalek::SigningKey;
use libp2p::{Multiaddr, PeerId};
use tauri::{AppHandle, Emitter};
use ugc_core::identity::PeerIdentityInfo;
use ugc_core::social::{
    build_filtered_snapshot, build_signed_discovery_record, verify_friend_request,
    verify_group_member_record, verify_snapshot, FriendContact, FriendRequestRecord,
    PeerConnectionStatus, SharedProfileSnapshot, SignedGroupState,
};
use ugc_db::Database;
use ugc_p2p::{
    start_p2p_node, OutboundRequestId, P2pConfig, P2pIncomingEvent, P2pNetworkStatus,
    P2pNodeHandle, WireEnvelope, WirePayload,
};

use crate::identity_service::build_shareable_avatar_b64;
use crate::tracker_service::TrackerController;

pub struct P2pController {
    handle: Arc<tokio::sync::Mutex<Option<P2pNodeHandle>>>,
    signing_key: Arc<Mutex<SigningKey>>,
    identity_info: Arc<Mutex<PeerIdentityInfo>>,
    inflight_outbox: Arc<Mutex<HashMap<OutboundRequestId, String>>>,
}

impl P2pController {
    pub fn new(identity_info: PeerIdentityInfo, signing_key: SigningKey) -> Self {
        Self {
            handle: Arc::new(tokio::sync::Mutex::new(None)),
            signing_key: Arc::new(Mutex::new(signing_key)),
            identity_info: Arc::new(Mutex::new(identity_info)),
            inflight_outbox: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn update_identity(&self, info: PeerIdentityInfo, signing_key: SigningKey) {
        *self.identity_info.lock().expect("identity lock") = info;
        *self.signing_key.lock().expect("sk lock") = signing_key;
    }

    pub fn identity_snapshot(&self) -> PeerIdentityInfo {
        self.identity_info.lock().expect("identity lock").clone()
    }

    pub fn signing_key_clone(&self) -> SigningKey {
        self.signing_key.lock().expect("sk lock").clone()
    }

    pub async fn status(&self) -> P2pNetworkStatus {
        let guard = self.handle.lock().await;
        if let Some(ref h) = *guard {
            if let Ok(st) = h.status().await {
                return st;
            }
        }
        P2pNetworkStatus {
            running: false,
            local_peer_id: Some(self.identity_snapshot().peer_id),
            nat_status: "Dormant".to_string(),
            listen_addrs: Vec::new(),
            external_addrs: Vec::new(),
            relay_reservations: Vec::new(),
            connected_peers: Vec::new(),
            dht_routing_peers: 0,
            last_error: None,
        }
    }

    pub async fn ensure_started(
        &self,
        app: AppHandle,
        db: Database,
        tracker: Arc<TrackerController>,
    ) -> Result<P2pNodeHandle, String> {
        let mut guard = self.handle.lock().await;
        if let Some(ref h) = *guard {
            return Ok(h.clone());
        }

        let settings = db.list_settings().unwrap_or_default();
        let mut cfg = P2pConfig::default();
        if let Some(raw) = settings.get("p2p.bootstrap_peers") {
            if let Ok(list) = serde_json::from_str::<Vec<String>>(raw) {
                if !list.is_empty() {
                    cfg.bootstrap_peers = list;
                }
            }
        }
        if let Some(raw) = settings.get("p2p.relay_peers") {
            if let Ok(list) = serde_json::from_str::<Vec<String>>(raw) {
                cfg.relay_peers = list;
            }
        }
        cfg.mdns_enabled = settings
            .get("p2p.mdns_enabled")
            .map(|v| v == "true")
            .unwrap_or(true);
        cfg.dht_discovery_enabled = settings
            .get("p2p.dht_discovery_enabled")
            .map(|v| v == "true")
            .unwrap_or(false);

        let blocked: HashSet<String> = db
            .list_blocked_peers()
            .unwrap_or_default()
            .into_iter()
            .map(|b| b.peer_id)
            .collect();

        let sk = self.signing_key_clone();
        let (node, mut rx) = start_p2p_node(&sk, cfg.clone(), blocked).await?;
        let friend_peers: HashSet<String> = db
            .list_friends()
            .unwrap_or_default()
            .into_iter()
            .map(|f| f.peer_id)
            .collect();
        let _ = node.set_priority_peers(friend_peers).await;
        *guard = Some(node.clone());
        drop(guard);

        let handle_ref = self.handle.clone();
        let sk_ref = self.signing_key.clone();
        let id_ref = self.identity_info.clone();
        let outbox_ref = self.inflight_outbox.clone();
        let node_for_events = node.clone();
        let db_for_events = db.clone();
        let app_for_events = app.clone();
        let tracker_for_events = tracker.clone();

        // Spawn inbound/outbound event handler
        tauri::async_runtime::spawn(async move {
            while let Some(evt) = rx.recv().await {
                match evt {
                    P2pIncomingEvent::InboundRequest {
                        peer_id,
                        envelope,
                        channel,
                    } => {
                        let sk_now = sk_ref.lock().expect("sk lock").clone();
                        let id_now = id_ref.lock().expect("id lock").clone();
                        let resp_payload = handle_inbound_envelope(
                            &db_for_events,
                            &tracker_for_events,
                            &sk_now,
                            &id_now,
                            &peer_id,
                            envelope,
                        );
                        if let Ok(resp_env) = WireEnvelope::sign_new(&sk_now, resp_payload) {
                            let _ = node_for_events.respond(channel, resp_env).await;
                        }
                        let _ = app_for_events.emit("p2p://update", ());
                    }
                    P2pIncomingEvent::OutboundResponse {
                        request_id,
                        peer_id,
                        envelope,
                    } => {
                        if let Some(msg_id) = outbox_ref
                            .lock()
                            .expect("outbox lock")
                            .remove(&request_id)
                        {
                            let _ = db_for_events.remove_pending_network_message(&msg_id);
                        }
                        if db_for_events
                            .check_and_record_nonce(&peer_id, &envelope.nonce)
                            .unwrap_or(false)
                        {
                            handle_outbound_response(&db_for_events, &peer_id, envelope.payload);
                            let _ = app_for_events.emit("p2p://update", ());
                        }
                    }
                    P2pIncomingEvent::OutboundFailure {
                        request_id,
                        peer_id,
                        error,
                    } => {
                        if let Some(msg_id) = outbox_ref
                            .lock()
                            .expect("outbox lock")
                            .remove(&request_id)
                        {
                            let _ = db_for_events.bump_pending_network_message(&msg_id, 1);
                        }
                        if let Ok(pid) = peer_id.parse::<PeerId>() {
                            let _ = node_for_events.find_peer_addresses(pid).await;
                        }
                        let _ = db_for_events.record_peer_sync_attempt(
                            &peer_id,
                            false,
                            None,
                            "unreachable",
                            Some(&error),
                        );
                        let _ = db_for_events.update_friend_connection_status(
                            &peer_id,
                            PeerConnectionStatus::Unreachable,
                            None,
                            false,
                        );
                        let _ = app_for_events.emit("p2p://update", ());
                    }
                    P2pIncomingEvent::RelayReserved { .. } => {
                        let sk_now = sk_ref.lock().expect("sk lock").clone();
                        let id_now = id_ref.lock().expect("id lock").clone();
                        let dht_on = db_for_events
                            .list_settings()
                            .ok()
                            .and_then(|s| s.get("p2p.dht_discovery_enabled").cloned())
                            .map(|v| v == "true")
                            .unwrap_or(false);
                        if let Ok(st) = node_for_events.status().await {
                            let mut addrs = st.relay_reservations;
                            addrs.extend(st.external_addrs);
                            let uname = if dht_on && id_now.username_discoverable {
                                id_now.username
                            } else {
                                None
                            };
                            if let Ok(rec) = build_signed_discovery_record(&sk_now, uname, addrs, 24)
                            {
                                let _ = node_for_events.publish_discovery_record(rec).await;
                            }
                        }
                        let _ = app_for_events.emit("p2p://update", ());
                    }
                    P2pIncomingEvent::PeerTransportUpdated {
                        peer_id,
                        transport_mode,
                        addrs,
                    } => {
                        let status = PeerConnectionStatus::from_str_lossy(&transport_mode);
                        let addr_opt = if addrs.is_empty() {
                            None
                        } else {
                            Some(addrs.as_slice())
                        };
                        let _ = db_for_events
                            .update_friend_connection_status(&peer_id, status, addr_opt, false);
                        let _ = app_for_events.emit("p2p://update", ());
                    }
                    P2pIncomingEvent::PeerDisconnected { peer_id } => {
                        let _ = db_for_events.update_friend_connection_status(
                            &peer_id,
                            PeerConnectionStatus::Offline,
                            None,
                            false,
                        );
                        let _ = app_for_events.emit("p2p://update", ());
                    }
                    P2pIncomingEvent::MdnsDiscovered { peer_id, addrs } => {
                        let _ = db_for_events.update_friend_connection_status(
                            &peer_id,
                            PeerConnectionStatus::Direct,
                            Some(&addrs),
                            false,
                        );
                    }
                }
            }
            // Swarm stopped; clear handle so it can restart cleanly on demand.
            let mut g = handle_ref.lock().await;
            *g = None;
        });

        // Spawn low-overhead periodic sync & outbox flush loop (stops automatically when node shuts down).
        let node_for_sync = node.clone();
        let sk_sync = self.signing_key.clone();
        let id_sync = self.identity_info.clone();
        let handle_sync = self.handle.clone();
        let outbox_ref_sync = self.inflight_outbox.clone();
        tauri::async_runtime::spawn(async move {
            let mut ticks = 0u64;
            loop {
                tokio::time::sleep(Duration::from_secs(20)).await;
                if handle_sync.lock().await.is_none() {
                    break;
                }
                ticks += 1;

                // 1. Publish opt-in DHT discovery record every ~15 minutes (or on first tick).
                if ticks == 1 || ticks % 45 == 0 {
                    let settings_now = db.list_settings().unwrap_or_default();
                    let dht_on = settings_now
                        .get("p2p.dht_discovery_enabled")
                        .map(|v| v == "true")
                        .unwrap_or(false);
                    let id_now = id_sync.lock().expect("id lock").clone();
                    if dht_on && id_now.username_discoverable {
                        if let Ok(st) = node_for_sync.status().await {
                            let mut addrs = st.external_addrs;
                            addrs.extend(st.relay_reservations);
                            if addrs.is_empty() {
                                addrs.extend(st.listen_addrs);
                            }
                            let sk_now = sk_sync.lock().expect("sk lock").clone();
                            if let Ok(rec) = build_signed_discovery_record(
                                &sk_now,
                                id_now.username.clone(),
                                addrs,
                                24,
                            ) {
                                let _ = db.cache_discovery_record(&rec);
                                let _ = node_for_sync.publish_discovery_record(rec).await;
                            }
                        }
                    }
                }

                // 2. Flush due outbox messages (offline friend requests / group updates).
                if let Ok(due_msgs) = db.list_due_network_messages(10) {
                    for msg in due_msgs {
                        let Ok(pid) = msg.recipient_peer_id.parse::<PeerId>() else {
                            let _ = db.remove_pending_network_message(&msg.id);
                            continue;
                        };
                        let Ok(payload) = serde_json::from_str::<WirePayload>(&msg.payload_json) else {
                            let _ = db.remove_pending_network_message(&msg.id);
                            continue;
                        };
                        let sk_now = sk_sync.lock().expect("sk lock").clone();
                        if let Ok(env) = WireEnvelope::sign_new(&sk_now, payload) {
                            let addrs = db
                                .get_friend(&msg.recipient_peer_id)
                                .ok()
                                .flatten()
                                .map(|f| parse_multiaddrs(&f.last_seen_addrs))
                                .unwrap_or_default();
                            if let Ok(req_id) = node_for_sync.send_request(pid, addrs, env).await {
                                let mut map = outbox_ref_sync.lock().expect("outbox lock");
                                map.insert(req_id, msg.id.clone());
                            } else {
                                let _ = db.bump_pending_network_message(&msg.id, msg.attempts);
                            }
                        }
                    }
                }
            }
        });

        let _ = app.emit("p2p://update", ());
        Ok(node)
    }

    pub async fn stop(&self, app: AppHandle) {
        let mut guard = self.handle.lock().await;
        if let Some(h) = guard.take() {
            h.shutdown().await;
        }
        let _ = app.emit("p2p://update", ());
    }

    pub async fn refresh_blocked(&self, db: &Database) {
        let guard = self.handle.lock().await;
        if let Some(ref h) = *guard {
            let blocked: HashSet<String> = db
                .list_blocked_peers()
                .unwrap_or_default()
                .into_iter()
                .map(|b| b.peer_id)
                .collect();
            let _ = h.set_blocked_peers(blocked).await;
        }
    }

    pub async fn send_or_queue(
        &self,
        db: &Database,
        recipient_peer_id: &str,
        addrs: Vec<Multiaddr>,
        message_type: &str,
        payload: WirePayload,
    ) -> Result<bool, String> {
        let sk = self.signing_key_clone();
        let env = WireEnvelope::sign_new(&sk, payload.clone())?;
        let nonce = env.nonce.clone();
        let pid: PeerId = recipient_peer_id
            .parse()
            .map_err(|e| format!("invalid peer_id: {e}"))?;

        // Always persist in outbox until an authenticated OutboundResponse confirms delivery.
        let payload_json = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
        let msg_id = db
            .enqueue_network_message(recipient_peer_id, message_type, &payload_json, &nonce, 72)
            .map_err(|e| e.to_string())?;

        let guard = self.handle.lock().await;
        if let Some(ref h) = *guard {
            if addrs.is_empty() {
                let _ = h.find_peer_addresses(pid).await;
            }
            if let Ok(req_id) = h.send_request(pid, addrs, env).await {
                self.inflight_outbox
                    .lock()
                    .expect("outbox lock")
                    .insert(req_id, msg_id);
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub async fn lookup_username_or_peer(
        &self,
        db: &Database,
        query: &str,
    ) -> Result<ugc_core::social::SignedDiscoveryRecord, String> {
        if let Ok(Some(cached)) = db.lookup_cached_discovery(query) {
            return Ok(cached);
        }
        let guard = self.handle.lock().await;
        let Some(ref h) = *guard else {
            return Err(
                "P2P networking is dormant. Enable P2P Networking to search the decentralized DHT, or paste a friend's invite code / QR."
                    .to_string(),
            );
        };
        let trimmed = query.trim();
        let rec = if trimmed.starts_with("12D3KooW") {
            h.lookup_peer_record(trimmed.to_string()).await?
        } else {
            h.lookup_username(trimmed.to_string()).await?
        };
        let _ = db.cache_discovery_record(&rec);
        Ok(rec)
    }

    pub fn build_local_snapshot_for_peer(
        &self,
        db: &Database,
        tracker: &TrackerController,
        target_peer_id: &str,
    ) -> Result<SharedProfileSnapshot, String> {
        let perm = db
            .get_effective_sharing_permission(target_peer_id)
            .map_err(|e| e.to_string())?;
        let profile = db.get_local_profile().map_err(|e| e.to_string())?;
        let summary = db.get_summary_stats().map_err(|e| e.to_string())?;
        let games = db.list_library_entries().map_err(|e| e.to_string())?;
        let analytics = db
            .get_analytics_report("this_month", None, None)
            .map_err(|e| e.to_string())?;
        let snap_tracker = tracker.snapshot(db);
        let currently_playing = snap_tracker
            .active_sessions
            .first()
            .map(|s| s.game_title.clone());
        let avatar_b64 = if perm.share_avatar {
            build_shareable_avatar_b64(profile.avatar_path.as_deref())
        } else {
            None
        };
        let in_circle = db
            .is_peer_in_any_shared_circle(target_peer_id)
            .unwrap_or(false);
        let recent_activity: Vec<_> = db
            .list_activity_feed(25)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.is_local)
            .collect();
        let snap_ver = Utc::now().timestamp();
        let sk = self.signing_key_clone();
        let id_info = self.identity_snapshot();
        build_filtered_snapshot(
            &sk,
            id_info.username,
            &profile,
            avatar_b64,
            &summary,
            analytics.streaks.current_streak_days,
            &games,
            currently_playing,
            &recent_activity,
            &perm,
            snap_ver,
            in_circle,
        )
        .map_err(|e| e.to_string())
    }
}

pub fn parse_multiaddrs(addrs: &[String]) -> Vec<Multiaddr> {
    addrs.iter().filter_map(|s| s.parse().ok()).collect()
}

fn handle_inbound_envelope(
    db: &Database,
    tracker: &TrackerController,
    sk: &SigningKey,
    id_info: &PeerIdentityInfo,
    remote_peer_id: &str,
    envelope: WireEnvelope,
) -> WirePayload {
    if db.is_peer_blocked(remote_peer_id).unwrap_or(false) {
        return WirePayload::Ack {
            ok: false,
            note: Some("blocked".to_string()),
        };
    }
    if !db
        .check_and_record_nonce(remote_peer_id, &envelope.nonce)
        .unwrap_or(false)
    {
        return WirePayload::Ack {
            ok: false,
            note: Some("replay rejected".to_string()),
        };
    }

    match envelope.payload {
        WirePayload::PingStatus => {
            let Ok(Some(_)) = db.get_friend(remote_peer_id) else {
                return WirePayload::Ack {
                    ok: false,
                    note: Some("not friends".to_string()),
                };
            };
            let perm = db.get_effective_sharing_permission(remote_peer_id).ok();
            let allowed = perm
                .as_ref()
                .map(|p| !p.revoked && p.visibility != ugc_core::social::SharingVisibility::Private)
                .unwrap_or(false);
            let display_name = if allowed {
                db.get_local_profile()
                    .map(|p| p.display_name)
                    .unwrap_or_else(|_| "Player".to_string())
            } else {
                "Private".to_string()
            };
            let currently_playing_title = if allowed
                && perm
                    .as_ref()
                    .map(|p| p.share_currently_playing)
                    .unwrap_or(false)
            {
                tracker
                    .snapshot(db)
                    .active_sessions
                    .first()
                    .map(|s| s.game_title.clone())
            } else {
                None
            };
            WirePayload::PongStatus {
                display_name,
                currently_playing_title,
                snapshot_version: Utc::now().timestamp(),
            }
        }
        WirePayload::FriendRequest(req) => {
            if let Err(e) = verify_friend_request(&req) {
                return WirePayload::FriendRequestAck {
                    accepted: false,
                    reason: Some(e.to_string()),
                };
            }
            if req.peer_id != remote_peer_id {
                return WirePayload::FriendRequestAck {
                    accepted: false,
                    reason: Some("peer_id mismatch".to_string()),
                };
            }
            let record = FriendRequestRecord {
                id: req.request_id,
                direction: "incoming".to_string(),
                peer_id: req.peer_id,
                public_key_b64: req.public_key_b64,
                identity_fingerprint: req.identity_fingerprint,
                gamer_id: req.gamer_id,
                username: req.username,
                display_name: req.display_name,
                message: req.message,
                invite_code: None,
                status: "pending".to_string(),
                signature_b64: req.signature_b64,
                created_at_utc: req.issued_at_utc,
                updated_at_utc: Utc::now(),
            };
            match db.upsert_friend_request(&record) {
                Ok(()) => WirePayload::FriendRequestAck {
                    accepted: true,
                    reason: None,
                },
                Err(e) => WirePayload::FriendRequestAck {
                    accepted: false,
                    reason: Some(e.to_string()),
                },
            }
        }
        WirePayload::FriendAccept {
            request_id,
            snapshot,
        } => {
            if verify_snapshot(&snapshot).is_err() || snapshot.peer_id != remote_peer_id {
                return WirePayload::FriendAcceptAck { ok: false };
            }
            let _ = db.update_friend_request_status(&request_id, "accepted");
            let contact = FriendContact {
                peer_id: snapshot.peer_id.clone(),
                public_key_b64: snapshot.public_key_b64.clone(),
                identity_fingerprint: snapshot.identity_fingerprint.clone(),
                gamer_id: snapshot.gamer_id.clone(),
                username: snapshot.username.clone(),
                display_name: snapshot
                    .display_name
                    .clone()
                    .unwrap_or_else(|| snapshot.gamer_id.clone()),
                avatar_b64: snapshot.avatar_b64.clone(),
                bio: snapshot.bio.clone(),
                connection_status: PeerConnectionStatus::Direct,
                last_seen_addrs: Vec::new(),
                last_sync_utc: Some(Utc::now()),
                added_at_utc: Utc::now(),
                updated_at_utc: Utc::now(),
            };
            let _ = db.upsert_friend_contact(&contact);
            let _ = db.upsert_peer_snapshot(&snapshot);
            WirePayload::FriendAcceptAck { ok: true }
        }
        WirePayload::SyncRequest {
            since_snapshot_version,
        } => {
            let Ok(Some(_)) = db.get_friend(remote_peer_id) else {
                return WirePayload::SyncResponse {
                    snapshot: None,
                    up_to_date: false,
                    revoked: true,
                };
            };
            let Ok(perm) = db.get_effective_sharing_permission(remote_peer_id) else {
                return WirePayload::SyncResponse {
                    snapshot: None,
                    up_to_date: false,
                    revoked: true,
                };
            };
            if perm.revoked
                || perm.visibility == ugc_core::social::SharingVisibility::Private
            {
                return WirePayload::SyncResponse {
                    snapshot: None,
                    up_to_date: false,
                    revoked: true,
                };
            }
            let now_ver = Utc::now().timestamp();
            if since_snapshot_version >= now_ver {
                return WirePayload::SyncResponse {
                    snapshot: None,
                    up_to_date: true,
                    revoked: false,
                };
            }
            let profile = match db.get_local_profile() {
                Ok(p) => p,
                Err(_) => {
                    return WirePayload::SyncResponse {
                        snapshot: None,
                        up_to_date: false,
                        revoked: false,
                    }
                }
            };
            let summary = db.get_summary_stats().unwrap_or_default();
            let games = db.list_library_entries().unwrap_or_default();
            let streak_days = db
                .get_analytics_report("this_month", None, None)
                .map(|r| r.streaks.current_streak_days)
                .unwrap_or(0);
            let currently_playing = tracker
                .snapshot(db)
                .active_sessions
                .first()
                .map(|s| s.game_title.clone());
            let avatar_b64 = if perm.share_avatar {
                build_shareable_avatar_b64(profile.avatar_path.as_deref())
            } else {
                None
            };
            let in_circle = db
                .is_peer_in_any_shared_circle(remote_peer_id)
                .unwrap_or(false);
            let recent_activity: Vec<_> = db
                .list_activity_feed(25)
                .unwrap_or_default()
                .into_iter()
                .filter(|e| e.is_local)
                .collect();

            match build_filtered_snapshot(
                sk,
                id_info.username.clone(),
                &profile,
                avatar_b64,
                &summary,
                streak_days,
                &games,
                currently_playing,
                &recent_activity,
                &perm,
                now_ver,
                in_circle,
            ) {
                Ok(snap) => WirePayload::SyncResponse {
                    snapshot: Some(snap),
                    up_to_date: false,
                    revoked: false,
                },
                Err(_) => WirePayload::SyncResponse {
                    snapshot: None,
                    up_to_date: false,
                    revoked: false,
                },
            }
        }
        WirePayload::PushSnapshot(snap) => {
            let is_friend = db.get_friend(remote_peer_id).ok().flatten().is_some();
            if !is_friend || snap.peer_id != remote_peer_id || verify_snapshot(&snap).is_err() {
                return WirePayload::Ack {
                    ok: false,
                    note: Some("unauthorized or invalid snapshot".to_string()),
                };
            }
            let ver = snap.snapshot_version;
            let ok = db.upsert_peer_snapshot(&snap).is_ok();
            if ok {
                let _ = db.record_peer_sync_attempt(remote_peer_id, true, Some(ver), "p2p", None);
            }
            WirePayload::Ack { ok, note: None }
        }
        WirePayload::GroupStateSync(state) => {
            if !verify_group_state_against_members(db, &state) {
                return WirePayload::Ack {
                    ok: false,
                    note: Some("invalid group member signature".to_string()),
                };
            }
            let ver = db.merge_signed_group_state(&state).unwrap_or(state.group.state_version);
            WirePayload::GroupStateAck {
                merged_version: ver,
            }
        }
        WirePayload::RevokeAccess => {
            let _ = db.record_peer_sync_attempt(
                remote_peer_id,
                false,
                None,
                "revoked",
                Some("Peer revoked sharing permissions"),
            );
            WirePayload::Ack {
                ok: true,
                note: None,
            }
        }
        _ => WirePayload::Ack {
            ok: true,
            note: None,
        },
    }
}

fn verify_group_state_against_members(db: &Database, state: &SignedGroupState) -> bool {
    let mut keys_by_peer: HashMap<String, String> = HashMap::new();
    for m in &state.members {
        keys_by_peer.insert(m.peer_id.clone(), m.public_key_b64.clone());
    }
    if let Ok(existing) = db.list_group_members(&state.group.id) {
        for m in existing {
            keys_by_peer
                .entry(m.peer_id)
                .or_insert(m.public_key_b64);
        }
    }
    let creator_key = keys_by_peer.get(&state.group.creator_peer_id).cloned();
    for m in &state.members {
        let self_ok = verify_group_member_record(m, &m.public_key_b64).is_ok();
        let creator_ok = creator_key
            .as_deref()
            .map(|ck| verify_group_member_record(m, ck).is_ok())
            .unwrap_or(false);
        if !self_ok && !creator_ok {
            return false;
        }
    }
    true
}

fn handle_outbound_response(db: &Database, remote_peer_id: &str, payload: WirePayload) {
    match payload {
        WirePayload::PongStatus {
            display_name, ..
        } => {
            let _ = db.update_friend_connection_status(
                remote_peer_id,
                PeerConnectionStatus::Direct,
                None,
                true,
            );
            let _ = display_name;
        }
        WirePayload::SyncResponse {
            snapshot,
            revoked,
            ..
        } => {
            if revoked {
                let _ = db.record_peer_sync_attempt(
                    remote_peer_id,
                    false,
                    None,
                    "revoked",
                    Some("Friend set sharing to Private or revoked access"),
                );
                return;
            }
            if let Some(snap) = snapshot {
                if snap.peer_id == remote_peer_id && verify_snapshot(&snap).is_ok() {
                    let ver = snap.snapshot_version;
                    let _ = db.upsert_peer_snapshot(&snap);
                    let _ = db.record_peer_sync_attempt(
                        remote_peer_id,
                        true,
                        Some(ver),
                        "p2p",
                        None,
                    );
                }
            } else {
                let _ = db.record_peer_sync_attempt(remote_peer_id, true, None, "p2p", None);
            }
        }
        WirePayload::GroupStateAck { .. } => {
            let _ = db.record_peer_sync_attempt(remote_peer_id, true, None, "p2p", None);
        }
        _ => {}
    }
}
