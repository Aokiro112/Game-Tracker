-- Universal Gaming Companion: Social, Cryptographic Identity, P2P & Gaming Circles (v2)
-- Preserves all v1 tables and local data. All timestamps are UTC RFC3339 strings.

CREATE TABLE IF NOT EXISTS peer_identity (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    peer_id TEXT NOT NULL,
    public_key_b64 TEXT NOT NULL,
    identity_fingerprint TEXT NOT NULL,
    gamer_id TEXT NOT NULL,
    username TEXT,
    username_discoverable INTEGER NOT NULL DEFAULT 0 CHECK(username_discoverable IN (0, 1)),
    key_storage_mode TEXT NOT NULL DEFAULT 'keyring'
        CHECK(key_storage_mode IN ('keyring', 'sealed_local')),
    sealed_secret_b64 TEXT,
    created_at_utc TEXT NOT NULL,
    updated_at_utc TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS friend_contacts (
    peer_id TEXT PRIMARY KEY,
    public_key_b64 TEXT NOT NULL,
    identity_fingerprint TEXT NOT NULL,
    gamer_id TEXT NOT NULL,
    username TEXT,
    display_name TEXT NOT NULL,
    avatar_b64 TEXT,
    bio TEXT,
    connection_status TEXT NOT NULL DEFAULT 'offline'
        CHECK(connection_status IN ('direct', 'relayed', 'hole_punching', 'connecting', 'offline', 'unreachable')),
    last_seen_addrs_json TEXT NOT NULL DEFAULT '[]',
    last_sync_utc TEXT,
    added_at_utc TEXT NOT NULL,
    updated_at_utc TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_friend_contacts_username ON friend_contacts(username);
CREATE INDEX IF NOT EXISTS idx_friend_contacts_gamer_id ON friend_contacts(gamer_id);

CREATE TABLE IF NOT EXISTS friend_requests (
    id TEXT PRIMARY KEY,
    direction TEXT NOT NULL CHECK(direction IN ('incoming', 'outgoing')),
    peer_id TEXT NOT NULL,
    public_key_b64 TEXT NOT NULL,
    identity_fingerprint TEXT NOT NULL,
    gamer_id TEXT NOT NULL,
    username TEXT,
    display_name TEXT NOT NULL,
    message TEXT,
    invite_code TEXT,
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK(status IN ('pending', 'accepted', 'rejected', 'cancelled', 'expired')),
    signature_b64 TEXT NOT NULL,
    created_at_utc TEXT NOT NULL,
    updated_at_utc TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_friend_requests_peer ON friend_requests(peer_id, direction, status);

CREATE TABLE IF NOT EXISTS friend_devices (
    id TEXT PRIMARY KEY,
    owner_peer_id TEXT NOT NULL,
    device_label TEXT NOT NULL,
    device_peer_id TEXT NOT NULL,
    device_public_key_b64 TEXT NOT NULL,
    last_seen_utc TEXT,
    is_revoked INTEGER NOT NULL DEFAULT 0 CHECK(is_revoked IN (0, 1)),
    created_at_utc TEXT NOT NULL,
    UNIQUE(owner_peer_id, device_peer_id)
);

CREATE INDEX IF NOT EXISTS idx_friend_devices_owner ON friend_devices(owner_peer_id);

CREATE TABLE IF NOT EXISTS blocked_peers (
    peer_id TEXT PRIMARY KEY,
    username TEXT,
    display_name TEXT,
    reason TEXT,
    blocked_at_utc TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS gaming_groups (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT,
    artwork_b64 TEXT,
    accent_color TEXT NOT NULL DEFAULT '#e11d74',
    creator_peer_id TEXT NOT NULL,
    state_version INTEGER NOT NULL DEFAULT 1,
    state_updated_at_utc TEXT NOT NULL,
    invite_code TEXT,
    joined_at_utc TEXT NOT NULL,
    is_left INTEGER NOT NULL DEFAULT 0 CHECK(is_left IN (0, 1))
);

CREATE INDEX IF NOT EXISTS idx_gaming_groups_active ON gaming_groups(is_left);

CREATE TABLE IF NOT EXISTS group_members (
    group_id TEXT NOT NULL REFERENCES gaming_groups(id) ON DELETE CASCADE,
    peer_id TEXT NOT NULL,
    public_key_b64 TEXT NOT NULL,
    display_name TEXT NOT NULL,
    username TEXT,
    gamer_id TEXT NOT NULL,
    role TEXT NOT NULL DEFAULT 'member' CHECK(role IN ('owner', 'admin', 'member')),
    membership_status TEXT NOT NULL DEFAULT 'active'
        CHECK(membership_status IN ('invited', 'active', 'left', 'removed')),
    version INTEGER NOT NULL DEFAULT 1,
    updated_at_utc TEXT NOT NULL,
    signature_b64 TEXT NOT NULL,
    PRIMARY KEY (group_id, peer_id)
);

CREATE INDEX IF NOT EXISTS idx_group_members_peer ON group_members(peer_id, membership_status);

CREATE TABLE IF NOT EXISTS sharing_permissions (
    id TEXT PRIMARY KEY,
    scope_type TEXT NOT NULL CHECK(scope_type IN ('global', 'friend', 'circle')),
    target_id TEXT NOT NULL,
    visibility TEXT NOT NULL DEFAULT 'friends'
        CHECK(visibility IN ('private', 'friends', 'selected_friends', 'specific_circles')),
    share_display_name INTEGER NOT NULL DEFAULT 1 CHECK(share_display_name IN (0, 1)),
    share_avatar INTEGER NOT NULL DEFAULT 1 CHECK(share_avatar IN (0, 1)),
    share_bio INTEGER NOT NULL DEFAULT 1 CHECK(share_bio IN (0, 1)),
    share_total_playtime INTEGER NOT NULL DEFAULT 1 CHECK(share_total_playtime IN (0, 1)),
    share_games_played INTEGER NOT NULL DEFAULT 1 CHECK(share_games_played IN (0, 1)),
    share_favorite_games INTEGER NOT NULL DEFAULT 1 CHECK(share_favorite_games IN (0, 1)),
    share_most_played INTEGER NOT NULL DEFAULT 1 CHECK(share_most_played IN (0, 1)),
    share_completed_games INTEGER NOT NULL DEFAULT 1 CHECK(share_completed_games IN (0, 1)),
    share_individual_game_playtime INTEGER NOT NULL DEFAULT 1 CHECK(share_individual_game_playtime IN (0, 1)),
    share_currently_playing INTEGER NOT NULL DEFAULT 1 CHECK(share_currently_playing IN (0, 1)),
    share_gaming_activity INTEGER NOT NULL DEFAULT 1 CHECK(share_gaming_activity IN (0, 1)),
    share_milestones INTEGER NOT NULL DEFAULT 1 CHECK(share_milestones IN (0, 1)),
    revoked INTEGER NOT NULL DEFAULT 0 CHECK(revoked IN (0, 1)),
    updated_at_utc TEXT NOT NULL,
    UNIQUE(scope_type, target_id)
);

CREATE TABLE IF NOT EXISTS peer_snapshots (
    id TEXT PRIMARY KEY,
    peer_id TEXT NOT NULL UNIQUE,
    snapshot_version INTEGER NOT NULL,
    generated_at_utc TEXT NOT NULL,
    received_at_utc TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    signature_b64 TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS peer_sync_state (
    peer_id TEXT PRIMARY KEY,
    last_attempt_utc TEXT,
    last_success_utc TEXT,
    last_snapshot_version INTEGER NOT NULL DEFAULT 0,
    consecutive_failures INTEGER NOT NULL DEFAULT 0,
    next_retry_utc TEXT,
    last_error TEXT,
    transport_mode TEXT NOT NULL DEFAULT 'offline'
);

CREATE TABLE IF NOT EXISTS activity_events (
    id TEXT PRIMARY KEY,
    actor_peer_id TEXT NOT NULL,
    actor_display_name TEXT NOT NULL,
    event_type TEXT NOT NULL
        CHECK(event_type IN ('started_game', 'finished_session', 'completed_game', 'milestone_reached', 'added_favorite', 'updated_profile')),
    game_title TEXT,
    detail_text TEXT,
    duration_seconds INTEGER,
    group_id TEXT,
    visibility TEXT NOT NULL DEFAULT 'friends',
    occurred_at_utc TEXT NOT NULL,
    signature_b64 TEXT,
    is_local INTEGER NOT NULL DEFAULT 1 CHECK(is_local IN (0, 1))
);

CREATE INDEX IF NOT EXISTS idx_activity_events_occurred ON activity_events(occurred_at_utc DESC);
CREATE INDEX IF NOT EXISTS idx_activity_events_actor ON activity_events(actor_peer_id, occurred_at_utc DESC);

CREATE TABLE IF NOT EXISTS signed_discovery_records (
    record_key TEXT PRIMARY KEY,
    peer_id TEXT NOT NULL,
    username TEXT,
    gamer_id TEXT NOT NULL,
    identity_fingerprint TEXT NOT NULL,
    public_key_b64 TEXT NOT NULL,
    addrs_json TEXT NOT NULL DEFAULT '[]',
    issued_at_utc TEXT NOT NULL,
    expires_at_utc TEXT NOT NULL,
    signature_b64 TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_discovery_expires ON signed_discovery_records(expires_at_utc);

CREATE TABLE IF NOT EXISTS pending_network_messages (
    id TEXT PRIMARY KEY,
    recipient_peer_id TEXT NOT NULL,
    message_type TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    nonce TEXT NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0,
    next_attempt_utc TEXT NOT NULL,
    expires_at_utc TEXT NOT NULL,
    created_at_utc TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_pending_net_recipient ON pending_network_messages(recipient_peer_id, next_attempt_utc);

CREATE TABLE IF NOT EXISTS seen_message_nonces (
    nonce_key TEXT PRIMARY KEY,
    seen_at_utc TEXT NOT NULL,
    expires_at_utc TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_seen_nonces_expires ON seen_message_nonces(expires_at_utc);

-- Default global sharing permissions (safe, granular, revocable).
INSERT OR IGNORE INTO sharing_permissions (
    id, scope_type, target_id, visibility,
    share_display_name, share_avatar, share_bio,
    share_total_playtime, share_games_played, share_favorite_games,
    share_most_played, share_completed_games, share_individual_game_playtime,
    share_currently_playing, share_gaming_activity, share_milestones,
    revoked, updated_at_utc
) VALUES (
    'global-default', 'global', 'default', 'friends',
    1, 1, 1,
    1, 1, 1,
    1, 1, 1,
    1, 1, 1,
    0, '2026-01-01T00:00:00Z'
);

-- Default P2P settings (dormant when unused; username discovery opt-in).
INSERT OR IGNORE INTO app_settings (key, value, updated_at_utc)
VALUES
    ('p2p.enabled', 'false', '2026-01-01T00:00:00Z'),
    ('p2p.mdns_enabled', 'true', '2026-01-01T00:00:00Z'),
    ('p2p.dht_discovery_enabled', 'false', '2026-01-01T00:00:00Z'),
    ('p2p.activity_sharing_enabled', 'true', '2026-01-01T00:00:00Z'),
    ('p2p.bootstrap_peers', '[]', '2026-01-01T00:00:00Z'),
    ('p2p.relay_peers', '[]', '2026-01-01T00:00:00Z');
