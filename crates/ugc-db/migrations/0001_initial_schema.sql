-- Universal Gaming Companion: Initial SQLite Schema (v1)
-- All timestamps are UTC RFC3339 strings; durations are integer seconds.

CREATE TABLE IF NOT EXISTS games (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    sort_title TEXT NOT NULL,
    description TEXT,
    developer TEXT,
    publisher TEXT,
    release_date TEXT,
    completion_status TEXT NOT NULL DEFAULT 'unplayed'
        CHECK(completion_status IN ('unplayed', 'backlog', 'playing', 'completed', 'paused', 'dropped')),
    personal_rating INTEGER
        CHECK(personal_rating IS NULL OR (personal_rating >= 1 AND personal_rating <= 10)),
    personal_notes TEXT,
    playtime_goal_seconds INTEGER
        CHECK(playtime_goal_seconds IS NULL OR playtime_goal_seconds >= 0),
    completed_at_utc TEXT,
    is_favorite INTEGER NOT NULL DEFAULT 0 CHECK(is_favorite IN (0, 1)),
    is_hidden INTEGER NOT NULL DEFAULT 0 CHECK(is_hidden IN (0, 1)),
    created_at_utc TEXT NOT NULL,
    updated_at_utc TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_games_sort_title ON games(sort_title);
CREATE INDEX IF NOT EXISTS idx_games_status ON games(completion_status);
CREATE INDEX IF NOT EXISTS idx_games_favorite ON games(is_favorite) WHERE is_favorite = 1;

CREATE TABLE IF NOT EXISTS game_installations (
    id TEXT PRIMARY KEY,
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    source TEXT NOT NULL
        CHECK(source IN ('manual', 'steam', 'epic', 'gog', 'heroic', 'lutris', 'emulator', 'other')),
    external_id TEXT,
    install_dir TEXT NOT NULL,
    wine_prefix TEXT,
    compatibility_tool TEXT,
    is_present INTEGER NOT NULL DEFAULT 1 CHECK(is_present IN (0, 1)),
    discovered_at_utc TEXT NOT NULL,
    last_verified_utc TEXT
);

CREATE INDEX IF NOT EXISTS idx_installations_game_id ON game_installations(game_id);
CREATE INDEX IF NOT EXISTS idx_installations_source ON game_installations(source);
CREATE UNIQUE INDEX IF NOT EXISTS idx_installations_source_ext_dir
    ON game_installations(source, COALESCE(external_id, ''), install_dir);

CREATE TABLE IF NOT EXISTS game_launch_targets (
    id TEXT PRIMARY KEY,
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    installation_id TEXT REFERENCES game_installations(id) ON DELETE CASCADE,
    label TEXT NOT NULL DEFAULT 'Default',
    executable_path TEXT NOT NULL,
    executable_name TEXT NOT NULL,
    launch_args_pattern TEXT,
    parent_process_hint TEXT,
    priority INTEGER NOT NULL DEFAULT 0,
    is_primary INTEGER NOT NULL DEFAULT 0 CHECK(is_primary IN (0, 1)),
    is_enabled INTEGER NOT NULL DEFAULT 1 CHECK(is_enabled IN (0, 1)),
    created_at_utc TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_launch_targets_game_id ON game_launch_targets(game_id);
CREATE INDEX IF NOT EXISTS idx_launch_targets_exe_name ON game_launch_targets(executable_name);

CREATE TABLE IF NOT EXISTS play_sessions (
    id TEXT PRIMARY KEY,
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    installation_id TEXT REFERENCES game_installations(id) ON DELETE SET NULL,
    launch_target_id TEXT REFERENCES game_launch_targets(id) ON DELETE SET NULL,
    started_at_utc TEXT NOT NULL,
    ended_at_utc TEXT,
    last_heartbeat_utc TEXT NOT NULL,
    duration_seconds INTEGER NOT NULL DEFAULT 0 CHECK(duration_seconds >= 0),
    active_duration_seconds INTEGER NOT NULL DEFAULT 0 CHECK(active_duration_seconds >= 0),
    pause_duration_seconds INTEGER NOT NULL DEFAULT 0 CHECK(pause_duration_seconds >= 0),
    installation_source TEXT NOT NULL DEFAULT 'manual',
    detection_method TEXT NOT NULL
        CHECK(detection_method IN ('process_path', 'process_name_dir', 'cmdline_match', 'wine_proton', 'manual')),
    status TEXT NOT NULL
        CHECK(status IN ('active', 'paused', 'completed', 'recovered', 'discarded')),
    recovery_note TEXT,
    created_at_utc TEXT NOT NULL,
    updated_at_utc TEXT NOT NULL
);

-- Guarantees no duplicate concurrent active/paused sessions exist for the same game.
CREATE UNIQUE INDEX IF NOT EXISTS idx_one_open_session_per_game
    ON play_sessions(game_id)
    WHERE status IN ('active', 'paused');

CREATE INDEX IF NOT EXISTS idx_play_sessions_game_started
    ON play_sessions(game_id, started_at_utc DESC);
CREATE INDEX IF NOT EXISTS idx_play_sessions_started
    ON play_sessions(started_at_utc DESC);
CREATE INDEX IF NOT EXISTS idx_play_sessions_status
    ON play_sessions(status);

CREATE TABLE IF NOT EXISTS session_processes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL REFERENCES play_sessions(id) ON DELETE CASCADE,
    pid INTEGER NOT NULL,
    ppid INTEGER,
    executable_name TEXT NOT NULL,
    executable_path TEXT,
    role TEXT NOT NULL DEFAULT 'primary'
        CHECK(role IN ('primary', 'child', 'sibling', 'wrapper')),
    first_seen_utc TEXT NOT NULL,
    last_seen_utc TEXT NOT NULL,
    exited_at_utc TEXT
);

CREATE INDEX IF NOT EXISTS idx_session_processes_session_id ON session_processes(session_id);

CREATE TABLE IF NOT EXISTS session_pauses (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL REFERENCES play_sessions(id) ON DELETE CASCADE,
    paused_at_utc TEXT NOT NULL,
    resumed_at_utc TEXT,
    reason TEXT NOT NULL CHECK(reason IN ('user_manual', 'idle_timeout', 'process_suspended'))
);

CREATE INDEX IF NOT EXISTS idx_session_pauses_session_id ON session_pauses(session_id);

CREATE TABLE IF NOT EXISTS playtime_adjustments (
    id TEXT PRIMARY KEY,
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    session_id TEXT REFERENCES play_sessions(id) ON DELETE SET NULL,
    delta_seconds INTEGER NOT NULL,
    reason TEXT NOT NULL,
    created_at_utc TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_adjustments_game_id ON playtime_adjustments(game_id);

CREATE TABLE IF NOT EXISTS genres (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    slug TEXT NOT NULL UNIQUE
);

CREATE TABLE IF NOT EXISTS game_genres (
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    genre_id INTEGER NOT NULL REFERENCES genres(id) ON DELETE CASCADE,
    PRIMARY KEY (game_id, genre_id)
);

CREATE TABLE IF NOT EXISTS collections (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE,
    description TEXT,
    icon TEXT,
    color TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at_utc TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS game_collections (
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    collection_id TEXT NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    added_at_utc TEXT NOT NULL,
    PRIMARY KEY (game_id, collection_id)
);

CREATE TABLE IF NOT EXISTS tags (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);

CREATE TABLE IF NOT EXISTS game_tags (
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (game_id, tag_id)
);

CREATE TABLE IF NOT EXISTS game_assets (
    id TEXT PRIMARY KEY,
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    asset_type TEXT NOT NULL CHECK(asset_type IN ('cover', 'hero', 'icon', 'logo', 'screenshot')),
    local_path TEXT NOT NULL,
    source TEXT NOT NULL DEFAULT 'local',
    width INTEGER,
    height INTEGER,
    dominant_color TEXT,
    updated_at_utc TEXT NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_game_assets_primary
    ON game_assets(game_id, asset_type)
    WHERE asset_type != 'screenshot';

CREATE TABLE IF NOT EXISTS process_exclusions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    pattern TEXT NOT NULL UNIQUE COLLATE NOCASE,
    match_type TEXT NOT NULL DEFAULT 'executable_name'
        CHECK(match_type IN ('executable_name', 'path_prefix', 'cmdline_contains')),
    reason TEXT,
    is_system_default INTEGER NOT NULL DEFAULT 0 CHECK(is_system_default IN (0, 1)),
    created_at_utc TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS local_profile (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    display_name TEXT NOT NULL DEFAULT 'Player',
    avatar_path TEXT,
    bio TEXT,
    featured_game_ids_json TEXT NOT NULL DEFAULT '[]',
    card_theme TEXT NOT NULL DEFAULT 'obsidian',
    created_at_utc TEXT NOT NULL,
    updated_at_utc TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at_utc TEXT NOT NULL
);

-- Seed default launcher/helper exclusions so launchers are never miscounted as games.
INSERT OR IGNORE INTO process_exclusions (pattern, match_type, reason, is_system_default, created_at_utc)
VALUES
    ('steam', 'executable_name', 'Steam client', 1, '2026-01-01T00:00:00Z'),
    ('steam.exe', 'executable_name', 'Steam client (Windows)', 1, '2026-01-01T00:00:00Z'),
    ('steamwebhelper', 'executable_name', 'Steam web helper', 1, '2026-01-01T00:00:00Z'),
    ('steamwebhelper.exe', 'executable_name', 'Steam web helper (Windows)', 1, '2026-01-01T00:00:00Z'),
    ('epicgameslauncher.exe', 'executable_name', 'Epic Games Launcher', 1, '2026-01-01T00:00:00Z'),
    ('epicwebhelper.exe', 'executable_name', 'Epic Web Helper', 1, '2026-01-01T00:00:00Z'),
    ('galaxyclient.exe', 'executable_name', 'GOG Galaxy Client', 1, '2026-01-01T00:00:00Z'),
    ('heroic', 'executable_name', 'Heroic Games Launcher', 1, '2026-01-01T00:00:00Z'),
    ('lutris', 'executable_name', 'Lutris client', 1, '2026-01-01T00:00:00Z'),
    ('crashpad_handler', 'executable_name', 'Crash reporter', 1, '2026-01-01T00:00:00Z'),
    ('crashpad_handler.exe', 'executable_name', 'Crash reporter (Windows)', 1, '2026-01-01T00:00:00Z');

-- Seed default local gamer profile (row id = 1).
INSERT OR IGNORE INTO local_profile (id, display_name, bio, featured_game_ids_json, card_theme, created_at_utc, updated_at_utc)
VALUES (1, 'Player', NULL, '[]', 'obsidian', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');

-- Seed default privacy-first settings.
INSERT OR IGNORE INTO app_settings (key, value, updated_at_utc)
VALUES
    ('tracking.enabled', 'true', '2026-01-01T00:00:00Z'),
    ('tracking.poll_interval_idle_ms', '2500', '2026-01-01T00:00:00Z'),
    ('tracking.poll_interval_active_ms', '1500', '2026-01-01T00:00:00Z'),
    ('tracking.idle_detection_enabled', 'false', '2026-01-01T00:00:00Z'),
    ('tracking.idle_timeout_seconds', '300', '2026-01-01T00:00:00Z'),
    ('window.close_to_tray', 'true', '2026-01-01T00:00:00Z'),
    ('privacy.online_metadata_enabled', 'false', '2026-01-01T00:00:00Z');
