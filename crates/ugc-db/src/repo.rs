use std::collections::HashMap;
use std::path::Path;

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use rusqlite::{params, OptionalExtension};
use uuid::Uuid;

use ugc_core::{
    Collection, CompletionStatus, DetectionMethod, ExclusionMatchType, Game, GameAsset,
    GameDetails, GameInstallation, GameLaunchTarget, GameLibraryEntry, InstallSource,
    LibrarySummaryStats, LocalProfile, PauseReason, PlaySession, PlaytimeAdjustment,
    ProcessExclusion, SessionStatus,
};

use crate::connection::Database;
use crate::error::{DbError, DbResult};

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterGameInput {
    pub title: String,
    pub executable_path: String,
    pub source: Option<InstallSource>,
    pub install_dir: Option<String>,
    pub launch_args_pattern: Option<String>,
    pub completion_status: Option<CompletionStatus>,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateGameInput {
    pub game_id: String,
    pub title: String,
    pub description: Option<String>,
    pub developer: Option<String>,
    pub publisher: Option<String>,
    pub release_date: Option<String>,
    pub completion_status: CompletionStatus,
    pub personal_rating: Option<i64>,
    pub personal_notes: Option<String>,
    pub playtime_goal_seconds: Option<i64>,
    pub is_favorite: bool,
    pub genres: Vec<String>,
    pub tags: Vec<String>,
    pub collection_ids: Vec<String>,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProfileInput {
    pub display_name: String,
    pub avatar_path: Option<String>,
    pub bio: Option<String>,
    pub featured_game_ids: Vec<String>,
    pub card_theme: String,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddLaunchTargetInput {
    pub game_id: String,
    pub installation_id: Option<String>,
    pub label: String,
    pub executable_path: String,
    pub launch_args_pattern: Option<String>,
}

impl Database {
    pub fn register_game(&self, input: RegisterGameInput) -> DbResult<GameLibraryEntry> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err(DbError::Migration("game title cannot be empty".to_string()));
        }
        let exe_path = input.executable_path.trim();
        if exe_path.is_empty() {
            return Err(DbError::Migration(
                "executable path cannot be empty".to_string(),
            ));
        }

        let source = input.source.unwrap_or(InstallSource::Manual);
        let status = input.completion_status.unwrap_or(CompletionStatus::Unplayed);
        let now = Utc::now().to_rfc3339();
        let game_id = Uuid::new_v4().to_string();
        let install_id = Uuid::new_v4().to_string();
        let target_id = Uuid::new_v4().to_string();

        let normalized_path = Path::new(exe_path);
        let exe_name = normalized_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(exe_path)
            .to_ascii_lowercase();
        let install_dir = input.install_dir.unwrap_or_else(|| {
            normalized_path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| ".".to_string())
        });

        self.with_conn(|conn| {
            let tx = conn.transaction()?;

            tx.execute(
                "INSERT INTO games (
                    id, title, sort_title, description, developer, publisher,
                    completion_status, is_favorite, is_hidden, created_at_utc, updated_at_utc
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, 0, ?8, ?8)",
                params![
                    game_id,
                    title,
                    title.to_ascii_lowercase(),
                    input.description,
                    input.developer,
                    input.publisher,
                    status.as_str(),
                    now
                ],
            )?;

            tx.execute(
                "INSERT INTO game_installations (
                    id, game_id, source, external_id, install_dir, is_present, discovered_at_utc, last_verified_utc
                ) VALUES (?1, ?2, ?3, NULL, ?4, 1, ?5, ?5)",
                params![install_id, game_id, source.as_str(), install_dir, now],
            )?;

            tx.execute(
                "INSERT INTO game_launch_targets (
                    id, game_id, installation_id, label, executable_path, executable_name,
                    launch_args_pattern, priority, is_primary, is_enabled, created_at_utc
                ) VALUES (?1, ?2, ?3, 'Default', ?4, ?5, ?6, 10, 1, 1, ?7)",
                params![
                    target_id,
                    game_id,
                    install_id,
                    exe_path,
                    exe_name,
                    input.launch_args_pattern,
                    now
                ],
            )?;

            tx.commit()?;
            Ok(())
        })?;
        self.bump_revision();

        self.get_library_entry(&game_id)?
            .ok_or_else(|| DbError::NotFound(game_id))
    }

    /// Upsert an auto-discovered installation (Steam or directory scan), deduplicating by
    /// `(source, external_id, install_dir)` or existing `sort_title` so multiple installs
    /// associate cleanly under one game without duplicate entries.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_discovered_game(
        &self,
        title: &str,
        source: InstallSource,
        external_id: Option<&str>,
        install_dir: &str,
        wine_prefix: Option<&str>,
        executable_path: Option<&str>,
        cover_path: Option<&str>,
        hero_path: Option<&str>,
        dominant_color: Option<&str>,
    ) -> DbResult<(String, bool)> {
        let now = Utc::now().to_rfc3339();
        let sort_title = title.trim().to_ascii_lowercase();

        let res = self.with_conn(|conn| {
            let tx = conn.transaction()?;

            // 1. Check if installation already exists
            let existing_install: Option<(String, String)> = tx
                .query_row(
                    "SELECT id, game_id FROM game_installations
                     WHERE source = ?1 AND COALESCE(external_id, '') = ?2 AND install_dir = ?3",
                    params![source.as_str(), external_id.unwrap_or(""), install_dir],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;

            if let Some((install_id, game_id)) = existing_install {
                tx.execute(
                    "UPDATE game_installations SET is_present = 1, last_verified_utc = ?2, wine_prefix = COALESCE(?3, wine_prefix) WHERE id = ?1",
                    params![install_id, now, wine_prefix],
                )?;
                if let Some(exe) = executable_path {
                    ensure_launch_target(&tx, &game_id, &install_id, exe, &now)?;
                }
                if let Some(c) = cover_path {
                    upsert_asset_tx(&tx, &game_id, "cover", c, source.as_str(), dominant_color, &now)?;
                }
                if let Some(h) = hero_path {
                    upsert_asset_tx(&tx, &game_id, "hero", h, source.as_str(), None, &now)?;
                }
                tx.commit()?;
                return Ok((game_id, false));
            }

            // 2. Check if a game with the same title already exists (multi-install association)
            let existing_game_id: Option<String> = tx
                .query_row(
                    "SELECT id FROM games WHERE sort_title = ?1 LIMIT 1",
                    params![sort_title],
                    |r| r.get(0),
                )
                .optional()?;

            let (game_id, created_new) = if let Some(gid) = existing_game_id {
                (gid, false)
            } else {
                let gid = Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO games (
                        id, title, sort_title, completion_status, is_favorite, is_hidden, created_at_utc, updated_at_utc
                    ) VALUES (?1, ?2, ?3, 'unplayed', 0, 0, ?4, ?4)",
                    params![gid, title.trim(), sort_title, now],
                )?;
                (gid, true)
            };

            let install_id = Uuid::new_v4().to_string();
            tx.execute(
                "INSERT INTO game_installations (
                    id, game_id, source, external_id, install_dir, wine_prefix, is_present, discovered_at_utc, last_verified_utc
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?7)",
                params![
                    install_id,
                    game_id,
                    source.as_str(),
                    external_id,
                    install_dir,
                    wine_prefix,
                    now
                ],
            )?;

            if let Some(exe) = executable_path {
                ensure_launch_target(&tx, &game_id, &install_id, exe, &now)?;
            }
            if let Some(c) = cover_path {
                upsert_asset_tx(&tx, &game_id, "cover", c, source.as_str(), dominant_color, &now)?;
            }
            if let Some(h) = hero_path {
                upsert_asset_tx(&tx, &game_id, "hero", h, source.as_str(), None, &now)?;
            }

            tx.commit()?;
            Ok((game_id, created_new))
        })?;
        self.bump_revision();
        Ok(res)
    }

    pub fn get_library_entry(&self, game_id: &str) -> DbResult<Option<GameLibraryEntry>> {
        let entries = self.list_library_entries()?;
        Ok(entries.into_iter().find(|e| e.id == game_id))
    }

    pub fn list_library_entries(&self) -> DbResult<Vec<GameLibraryEntry>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "
                SELECT
                    g.id,
                    g.title,
                    g.completion_status,
                    g.is_favorite,
                    g.personal_rating,
                    COALESCE((
                        SELECT gi.source FROM game_installations gi
                        WHERE gi.game_id = g.id
                        ORDER BY gi.discovered_at_utc ASC
                        LIMIT 1
                    ), 'manual') AS primary_source,
                    COALESCE((
                        SELECT SUM(ps.active_duration_seconds)
                        FROM play_sessions ps
                        WHERE ps.game_id = g.id AND ps.status != 'discarded'
                    ), 0) + COALESCE((
                        SELECT SUM(pa.delta_seconds)
                        FROM playtime_adjustments pa
                        WHERE pa.game_id = g.id
                    ), 0) AS total_playtime_seconds,
                    COALESCE((
                        SELECT COUNT(*)
                        FROM play_sessions ps
                        WHERE ps.game_id = g.id AND ps.status != 'discarded'
                    ), 0) AS session_count,
                    (
                        SELECT MAX(ps.started_at_utc)
                        FROM play_sessions ps
                        WHERE ps.game_id = g.id AND ps.status != 'discarded'
                    ) AS last_played_utc,
                    (
                        SELECT ga.local_path FROM game_assets ga
                        WHERE ga.game_id = g.id AND ga.asset_type = 'cover'
                        LIMIT 1
                    ) AS cover_path,
                    (
                        SELECT ga.local_path FROM game_assets ga
                        WHERE ga.game_id = g.id AND ga.asset_type = 'hero'
                        LIMIT 1
                    ) AS hero_path,
                    (
                        SELECT ga.dominant_color FROM game_assets ga
                        WHERE ga.game_id = g.id AND ga.asset_type = 'cover'
                        LIMIT 1
                    ) AS dominant_color,
                    EXISTS(
                        SELECT 1 FROM play_sessions ps
                        WHERE ps.game_id = g.id AND ps.status IN ('active', 'paused')
                    ) AS is_running
                FROM games g
                WHERE g.is_hidden = 0
                ORDER BY g.sort_title ASC
                ",
            )?;

            let genre_map = load_string_relations(
                conn,
                "SELECT gg.game_id, ge.name FROM game_genres gg JOIN genres ge ON ge.id = gg.genre_id ORDER BY ge.name ASC",
            )?;
            let tag_map = load_string_relations(
                conn,
                "SELECT gt.game_id, t.name FROM game_tags gt JOIN tags t ON t.id = gt.tag_id ORDER BY t.name ASC",
            )?;
            let col_map = load_string_relations(
                conn,
                "SELECT gc.game_id, gc.collection_id FROM game_collections gc",
            )?;

            let rows = stmt.query_map([], |row| {
                let id: String = row.get(0)?;
                let status_str: String = row.get(2)?;
                let src_str: String = row.get(5)?;
                let last_played_raw: Option<String> = row.get(8)?;
                let last_played_utc = last_played_raw
                    .as_deref()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|dt| dt.with_timezone(&Utc));

                Ok(GameLibraryEntry {
                    genres: genre_map.get(&id).cloned().unwrap_or_default(),
                    tags: tag_map.get(&id).cloned().unwrap_or_default(),
                    collection_ids: col_map.get(&id).cloned().unwrap_or_default(),
                    id,
                    title: row.get(1)?,
                    completion_status: CompletionStatus::from_str_lossy(&status_str),
                    is_favorite: row.get::<_, i64>(3)? != 0,
                    personal_rating: row.get(4)?,
                    primary_source: InstallSource::from_str_lossy(&src_str),
                    total_playtime_seconds: row.get::<_, i64>(6)?.max(0),
                    session_count: row.get(7)?,
                    last_played_utc,
                    cover_path: row.get(9)?,
                    hero_path: row.get(10)?,
                    dominant_color: row.get(11)?,
                    is_running: row.get::<_, i64>(12)? != 0,
                })
            })?;

            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn get_game(&self, game_id: &str) -> DbResult<Option<Game>> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT id, title, sort_title, description, developer, publisher, release_date,
                        completion_status, personal_rating, personal_notes, playtime_goal_seconds,
                        completed_at_utc, is_favorite, is_hidden, created_at_utc, updated_at_utc
                 FROM games WHERE id = ?1",
                params![game_id],
                |row| {
                    let status_s: String = row.get(7)?;
                    let completed_raw: Option<String> = row.get(11)?;
                    let created_raw: String = row.get(14)?;
                    let updated_raw: String = row.get(15)?;
                    Ok(Game {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        sort_title: row.get(2)?,
                        description: row.get(3)?,
                        developer: row.get(4)?,
                        publisher: row.get(5)?,
                        release_date: row.get(6)?,
                        completion_status: CompletionStatus::from_str_lossy(&status_s),
                        personal_rating: row.get(8)?,
                        personal_notes: row.get(9)?,
                        playtime_goal_seconds: row.get(10)?,
                        completed_at_utc: completed_raw
                            .as_deref()
                            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                            .map(|d| d.with_timezone(&Utc)),
                        is_favorite: row.get::<_, i64>(12)? != 0,
                        is_hidden: row.get::<_, i64>(13)? != 0,
                        created_at_utc: DateTime::parse_from_rfc3339(&created_raw)
                            .map(|d| d.with_timezone(&Utc))
                            .unwrap_or_else(|_| Utc::now()),
                        updated_at_utc: DateTime::parse_from_rfc3339(&updated_raw)
                            .map(|d| d.with_timezone(&Utc))
                            .unwrap_or_else(|_| Utc::now()),
                    })
                },
            )
            .optional()
            .map_err(DbError::from)
        })
    }

    pub fn get_game_details(&self, game_id: &str) -> DbResult<GameDetails> {
        let game = self
            .get_game(game_id)?
            .ok_or_else(|| DbError::NotFound(game_id.to_string()))?;

        let installations = self
            .list_installations()?
            .into_iter()
            .filter(|i| i.game_id == game_id)
            .collect();

        let launch_targets = self
            .list_launch_targets()?
            .into_iter()
            .filter(|t| t.game_id == game_id)
            .collect();

        let sessions = self.list_sessions_for_game(game_id)?;
        let adjustments = self.list_adjustments_for_game(game_id)?;

        let (assets, genres, tags, collection_ids) = self.with_conn(|conn| {
            let mut a_stmt = conn.prepare(
                "SELECT id, game_id, asset_type, local_path, source, dominant_color FROM game_assets WHERE game_id = ?1",
            )?;
            let assets = a_stmt
                .query_map(params![game_id], |r| {
                    Ok(GameAsset {
                        id: r.get(0)?,
                        game_id: r.get(1)?,
                        asset_type: r.get(2)?,
                        local_path: r.get(3)?,
                        source: r.get(4)?,
                        dominant_color: r.get(5)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;

            let genres = query_single_col(
                conn,
                "SELECT ge.name FROM game_genres gg JOIN genres ge ON ge.id = gg.genre_id WHERE gg.game_id = ?1 ORDER BY ge.name ASC",
                game_id,
            )?;
            let tags = query_single_col(
                conn,
                "SELECT t.name FROM game_tags gt JOIN tags t ON t.id = gt.tag_id WHERE gt.game_id = ?1 ORDER BY t.name ASC",
                game_id,
            )?;
            let col_ids = query_single_col(
                conn,
                "SELECT collection_id FROM game_collections WHERE game_id = ?1",
                game_id,
            )?;
            Ok((assets, genres, tags, col_ids))
        })?;

        let session_sum: i64 = sessions.iter().map(|s| s.active_duration_seconds).sum();
        let adj_sum: i64 = adjustments.iter().map(|a| a.delta_seconds).sum();
        let total_playtime_seconds = (session_sum + adj_sum).max(0);
        let session_count = sessions.len() as i64;
        let average_session_seconds = if session_count > 0 {
            session_sum / session_count
        } else {
            0
        };
        let longest_session_seconds = sessions
            .iter()
            .map(|s| s.active_duration_seconds)
            .max()
            .unwrap_or(0);
        let first_played_utc = sessions.iter().map(|s| s.started_at_utc).min();
        let last_played_utc = sessions.iter().map(|s| s.started_at_utc).max();

        Ok(GameDetails {
            game,
            installations,
            launch_targets,
            sessions,
            adjustments,
            assets,
            genres,
            tags,
            collection_ids,
            total_playtime_seconds,
            first_played_utc,
            last_played_utc,
            session_count,
            average_session_seconds,
            longest_session_seconds,
        })
    }

    pub fn update_game_metadata(&self, input: UpdateGameInput) -> DbResult<GameDetails> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err(DbError::Migration("game title cannot be empty".to_string()));
        }
        let now = Utc::now().to_rfc3339();
        let completed_at = if input.completion_status == CompletionStatus::Completed {
            Some(now.clone())
        } else {
            None
        };

        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            let updated = tx.execute(
                "UPDATE games SET
                    title = ?2,
                    sort_title = ?3,
                    description = ?4,
                    developer = ?5,
                    publisher = ?6,
                    release_date = ?7,
                    completion_status = ?8,
                    personal_rating = ?9,
                    personal_notes = ?10,
                    playtime_goal_seconds = ?11,
                    completed_at_utc = COALESCE(completed_at_utc, ?12),
                    is_favorite = ?13,
                    updated_at_utc = ?14
                 WHERE id = ?1",
                params![
                    input.game_id,
                    title,
                    title.to_ascii_lowercase(),
                    input.description,
                    input.developer,
                    input.publisher,
                    input.release_date,
                    input.completion_status.as_str(),
                    input.personal_rating,
                    input.personal_notes,
                    input.playtime_goal_seconds,
                    completed_at,
                    i64::from(input.is_favorite),
                    now
                ],
            )?;
            if updated == 0 {
                return Err(DbError::NotFound(input.game_id.clone()));
            }

            // Sync genres
            tx.execute("DELETE FROM game_genres WHERE game_id = ?1", params![input.game_id])?;
            for g in &input.genres {
                let name = g.trim();
                if name.is_empty() {
                    continue;
                }
                let slug = name.to_ascii_lowercase().replace(' ', "-");
                tx.execute(
                    "INSERT OR IGNORE INTO genres (name, slug) VALUES (?1, ?2)",
                    params![name, slug],
                )?;
                let gid: i64 = tx.query_row(
                    "SELECT id FROM genres WHERE name = ?1 COLLATE NOCASE",
                    params![name],
                    |r| r.get(0),
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO game_genres (game_id, genre_id) VALUES (?1, ?2)",
                    params![input.game_id, gid],
                )?;
            }

            // Sync tags
            tx.execute("DELETE FROM game_tags WHERE game_id = ?1", params![input.game_id])?;
            for t in &input.tags {
                let name = t.trim();
                if name.is_empty() {
                    continue;
                }
                tx.execute("INSERT OR IGNORE INTO tags (name) VALUES (?1)", params![name])?;
                let tid: i64 = tx.query_row(
                    "SELECT id FROM tags WHERE name = ?1 COLLATE NOCASE",
                    params![name],
                    |r| r.get(0),
                )?;
                tx.execute(
                    "INSERT OR IGNORE INTO game_tags (game_id, tag_id) VALUES (?1, ?2)",
                    params![input.game_id, tid],
                )?;
            }

            // Sync collections
            tx.execute(
                "DELETE FROM game_collections WHERE game_id = ?1",
                params![input.game_id],
            )?;
            for cid in &input.collection_ids {
                tx.execute(
                    "INSERT OR IGNORE INTO game_collections (game_id, collection_id, added_at_utc) VALUES (?1, ?2, ?3)",
                    params![input.game_id, cid, now],
                )?;
            }

            tx.commit()?;
            Ok(())
        })?;

        self.get_game_details(&input.game_id)
    }

    pub fn set_game_asset(
        &self,
        game_id: &str,
        asset_type: &str,
        local_path: &str,
        source: &str,
        dominant_color: Option<&str>,
    ) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            upsert_asset_tx(&tx, game_id, asset_type, local_path, source, dominant_color, &now)?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn fill_missing_metadata(
        &self,
        game_id: &str,
        description: Option<&str>,
        developer: Option<&str>,
        publisher: Option<&str>,
        release_date: Option<&str>,
        genres: &[String],
        overwrite: bool,
    ) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            if overwrite {
                tx.execute(
                    "UPDATE games SET
                        description = COALESCE(?2, description),
                        developer = COALESCE(?3, developer),
                        publisher = COALESCE(?4, publisher),
                        release_date = COALESCE(?5, release_date),
                        updated_at_utc = ?6
                     WHERE id = ?1",
                    params![game_id, description, developer, publisher, release_date, now],
                )?;
                if !genres.is_empty() {
                    tx.execute("DELETE FROM game_genres WHERE game_id = ?1", params![game_id])?;
                }
            } else {
                tx.execute(
                    "UPDATE games SET
                        description = COALESCE(NULLIF(description, ''), ?2),
                        developer = COALESCE(NULLIF(developer, ''), ?3),
                        publisher = COALESCE(NULLIF(publisher, ''), ?4),
                        release_date = COALESCE(NULLIF(release_date, ''), ?5),
                        updated_at_utc = ?6
                     WHERE id = ?1",
                    params![game_id, description, developer, publisher, release_date, now],
                )?;
            }

            let existing_genres: i64 = tx.query_row(
                "SELECT COUNT(*) FROM game_genres WHERE game_id = ?1",
                params![game_id],
                |r| r.get(0),
            )?;
            if existing_genres == 0 {
                for g in genres {
                    let name = g.trim();
                    if name.is_empty() {
                        continue;
                    }
                    let slug = name.to_ascii_lowercase().replace(' ', "-");
                    tx.execute(
                        "INSERT OR IGNORE INTO genres (name, slug) VALUES (?1, ?2)",
                        params![name, slug],
                    )?;
                    let gid: i64 = tx.query_row(
                        "SELECT id FROM genres WHERE name = ?1 COLLATE NOCASE",
                        params![name],
                        |r| r.get(0),
                    )?;
                    tx.execute(
                        "INSERT OR IGNORE INTO game_genres (game_id, genre_id) VALUES (?1, ?2)",
                        params![game_id, gid],
                    )?;
                }
            }
            tx.commit()?;
            Ok(())
        })
    }

    pub fn set_game_favorite(&self, game_id: &str, is_favorite: bool) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE games SET is_favorite = ?2, updated_at_utc = ?3 WHERE id = ?1",
                params![game_id, i64::from(is_favorite), now],
            )?;
            Ok(())
        })
    }

    pub fn delete_game(&self, game_id: &str) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute("DELETE FROM games WHERE id = ?1", params![game_id])?;
            Ok(())
        })?;
        self.bump_revision();
        Ok(())
    }

    pub fn add_launch_target(&self, input: AddLaunchTargetInput) -> DbResult<GameLaunchTarget> {
        let exe = input.executable_path.trim();
        if exe.is_empty() {
            return Err(DbError::Migration("executable path cannot be empty".to_string()));
        }
        let exe_name = Path::new(exe)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(exe)
            .to_ascii_lowercase();
        let id = Uuid::new_v4().to_string();
        let now = Utc::now();
        let now_s = now.to_rfc3339();

        let res = self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO game_launch_targets (
                    id, game_id, installation_id, label, executable_path, executable_name,
                    launch_args_pattern, priority, is_primary, is_enabled, created_at_utc
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 5, 0, 1, ?8)",
                params![
                    id,
                    input.game_id,
                    input.installation_id,
                    input.label.trim(),
                    exe,
                    exe_name,
                    input.launch_args_pattern,
                    now_s
                ],
            )?;
            Ok(GameLaunchTarget {
                id,
                game_id: input.game_id,
                installation_id: input.installation_id,
                label: input.label,
                executable_path: exe.to_string(),
                executable_name: exe_name,
                launch_args_pattern: input.launch_args_pattern,
                parent_process_hint: None,
                priority: 5,
                is_primary: false,
                is_enabled: true,
                created_at_utc: now,
            })
        })?;
        self.bump_revision();
        Ok(res)
    }

    pub fn toggle_launch_target(&self, target_id: &str, enabled: bool) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE game_launch_targets SET is_enabled = ?2 WHERE id = ?1",
                params![target_id, i64::from(enabled)],
            )?;
            Ok(())
        })?;
        self.bump_revision();
        Ok(())
    }

    pub fn delete_launch_target(&self, target_id: &str) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute("DELETE FROM game_launch_targets WHERE id = ?1", params![target_id])?;
            Ok(())
        })?;
        self.bump_revision();
        Ok(())
    }

    pub fn list_collections(&self) -> DbResult<Vec<Collection>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT c.id, c.name, c.description, c.icon, c.color, c.sort_order,
                        (SELECT COUNT(*) FROM game_collections gc WHERE gc.collection_id = c.id) AS game_count
                 FROM collections c
                 ORDER BY c.sort_order ASC, c.name ASC",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(Collection {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    description: row.get(2)?,
                    icon: row.get(3)?,
                    color: row.get(4)?,
                    sort_order: row.get(5)?,
                    game_count: row.get(6)?,
                })
            })?;
            let mut result = Vec::new();
            for item in rows {
                result.push(item?);
            }
            Ok(result)
        })
    }

    pub fn create_collection(&self, name: &str, description: Option<&str>) -> DbResult<Collection> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DbError::Migration(
                "collection name cannot be empty".to_string(),
            ));
        }
        let id = Uuid::new_v4().to_string();
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO collections (id, name, description, sort_order, created_at_utc)
                 VALUES (?1, ?2, ?3, 0, ?4)",
                params![id, trimmed, description, now],
            )?;
            Ok(Collection {
                id,
                name: trimmed.to_string(),
                description: description.map(ToOwned::to_owned),
                icon: None,
                color: None,
                sort_order: 0,
                game_count: 0,
            })
        })
    }

    pub fn delete_collection(&self, collection_id: &str) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute("DELETE FROM collections WHERE id = ?1", params![collection_id])?;
            Ok(())
        })
    }

    pub fn list_launch_targets(&self) -> DbResult<Vec<GameLaunchTarget>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, game_id, installation_id, label, executable_path, executable_name,
                        launch_args_pattern, parent_process_hint, priority, is_primary, is_enabled, created_at_utc
                 FROM game_launch_targets",
            )?;
            let rows = stmt.query_map([], |row| {
                let created_raw: String = row.get(11)?;
                Ok(GameLaunchTarget {
                    id: row.get(0)?,
                    game_id: row.get(1)?,
                    installation_id: row.get(2)?,
                    label: row.get(3)?,
                    executable_path: row.get(4)?,
                    executable_name: row.get(5)?,
                    launch_args_pattern: row.get(6)?,
                    parent_process_hint: row.get(7)?,
                    priority: row.get(8)?,
                    is_primary: row.get::<_, i64>(9)? != 0,
                    is_enabled: row.get::<_, i64>(10)? != 0,
                    created_at_utc: DateTime::parse_from_rfc3339(&created_raw)
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now()),
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn list_installations(&self) -> DbResult<Vec<GameInstallation>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, game_id, source, external_id, install_dir, wine_prefix,
                        compatibility_tool, is_present, discovered_at_utc, last_verified_utc
                 FROM game_installations",
            )?;
            let rows = stmt.query_map([], |row| {
                let src_s: String = row.get(2)?;
                let disc_raw: String = row.get(8)?;
                let ver_raw: Option<String> = row.get(9)?;
                Ok(GameInstallation {
                    id: row.get(0)?,
                    game_id: row.get(1)?,
                    source: InstallSource::from_str_lossy(&src_s),
                    external_id: row.get(3)?,
                    install_dir: row.get(4)?,
                    wine_prefix: row.get(5)?,
                    compatibility_tool: row.get(6)?,
                    is_present: row.get::<_, i64>(7)? != 0,
                    discovered_at_utc: DateTime::parse_from_rfc3339(&disc_raw)
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now()),
                    last_verified_utc: ver_raw
                        .as_deref()
                        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                        .map(|d| d.with_timezone(&Utc)),
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn list_process_exclusions(&self) -> DbResult<Vec<ProcessExclusion>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, pattern, match_type, reason, is_system_default FROM process_exclusions ORDER BY id ASC",
            )?;
            let rows = stmt.query_map([], |row| {
                let mt_s: String = row.get(2)?;
                let match_type = match mt_s.as_str() {
                    "path_prefix" => ExclusionMatchType::PathPrefix,
                    "cmdline_contains" => ExclusionMatchType::CmdlineContains,
                    _ => ExclusionMatchType::ExecutableName,
                };
                Ok(ProcessExclusion {
                    id: row.get(0)?,
                    pattern: row.get(1)?,
                    match_type,
                    reason: row.get(3)?,
                    is_system_default: row.get::<_, i64>(4)? != 0,
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn add_process_exclusion(
        &self,
        pattern: &str,
        match_type: &str,
        reason: Option<&str>,
    ) -> DbResult<()> {
        let trimmed = pattern.trim();
        if trimmed.is_empty() {
            return Err(DbError::Migration("exclusion pattern cannot be empty".to_string()));
        }
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT OR IGNORE INTO process_exclusions (pattern, match_type, reason, is_system_default, created_at_utc)
                 VALUES (?1, ?2, ?3, 0, ?4)",
                params![trimmed, match_type, reason, now],
            )?;
            Ok(())
        })?;
        self.bump_revision();
        Ok(())
    }

    pub fn remove_process_exclusion(&self, id: i64) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "DELETE FROM process_exclusions WHERE id = ?1 AND is_system_default = 0",
                params![id],
            )?;
            Ok(())
        })?;
        self.bump_revision();
        Ok(())
    }

    pub fn insert_session(&self, session: &PlaySession) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO play_sessions (
                    id, game_id, installation_id, launch_target_id,
                    started_at_utc, ended_at_utc, last_heartbeat_utc,
                    duration_seconds, active_duration_seconds, pause_duration_seconds,
                    installation_source, detection_method, status, recovery_note,
                    created_at_utc, updated_at_utc
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?15)",
                params![
                    session.id,
                    session.game_id,
                    session.installation_id,
                    session.launch_target_id,
                    session.started_at_utc.to_rfc3339(),
                    session.ended_at_utc.map(|d| d.to_rfc3339()),
                    session.last_heartbeat_utc.to_rfc3339(),
                    session.duration_seconds,
                    session.active_duration_seconds,
                    session.pause_duration_seconds,
                    session.installation_source.as_str(),
                    session.detection_method.as_str(),
                    session.status.as_str(),
                    session.recovery_note,
                    now
                ],
            )?;
            Ok(())
        })
    }

    pub fn record_session_process(
        &self,
        session_id: &str,
        pid: u32,
        ppid: Option<u32>,
        exe_name: &str,
        exe_path: Option<&str>,
        role: &str,
    ) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            let exists: i64 = conn.query_row(
                "SELECT COUNT(*) FROM session_processes WHERE session_id = ?1 AND pid = ?2",
                params![session_id, pid],
                |r| r.get(0),
            )?;
            if exists == 0 {
                conn.execute(
                    "INSERT INTO session_processes (session_id, pid, ppid, executable_name, executable_path, role, first_seen_utc, last_seen_utc)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                    params![session_id, pid, ppid, exe_name, exe_path, role, now],
                )?;
            } else {
                conn.execute(
                    "UPDATE session_processes SET last_seen_utc = ?3 WHERE session_id = ?1 AND pid = ?2",
                    params![session_id, pid, now],
                )?;
            }
            Ok(())
        })
    }

    pub fn record_session_pause(
        &self,
        session_id: &str,
        reason: PauseReason,
        paused_at_utc: DateTime<Utc>,
    ) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO session_pauses (session_id, paused_at_utc, reason) VALUES (?1, ?2, ?3)",
                params![session_id, paused_at_utc.to_rfc3339(), reason.as_str()],
            )?;
            Ok(())
        })
    }

    pub fn close_session_pause(
        &self,
        session_id: &str,
        resumed_at_utc: DateTime<Utc>,
    ) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE session_pauses SET resumed_at_utc = ?2 WHERE session_id = ?1 AND resumed_at_utc IS NULL",
                params![session_id, resumed_at_utc.to_rfc3339()],
            )?;
            Ok(())
        })
    }

    pub fn update_session_heartbeat(
        &self,
        session_id: &str,
        heartbeat_utc: DateTime<Utc>,
        duration_seconds: i64,
        active_duration_seconds: i64,
        pause_duration_seconds: i64,
        status: SessionStatus,
    ) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE play_sessions
                 SET last_heartbeat_utc = ?2,
                     duration_seconds = ?3,
                     active_duration_seconds = ?4,
                     pause_duration_seconds = ?5,
                     status = ?6,
                     updated_at_utc = ?7
                 WHERE id = ?1",
                params![
                    session_id,
                    heartbeat_utc.to_rfc3339(),
                    duration_seconds,
                    active_duration_seconds,
                    pause_duration_seconds,
                    status.as_str(),
                    now
                ],
            )?;
            Ok(())
        })
    }

    pub fn finalize_session(&self, session: &PlaySession) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        let ended = session
            .ended_at_utc
            .unwrap_or_else(Utc::now)
            .to_rfc3339();
        self.with_conn(|conn| {
            let tx = conn.transaction()?;
            tx.execute(
                "UPDATE play_sessions
                 SET ended_at_utc = ?2,
                     last_heartbeat_utc = ?3,
                     duration_seconds = ?4,
                     active_duration_seconds = ?5,
                     pause_duration_seconds = ?6,
                     status = ?7,
                     updated_at_utc = ?8
                 WHERE id = ?1",
                params![
                    session.id,
                    ended,
                    session.last_heartbeat_utc.to_rfc3339(),
                    session.duration_seconds,
                    session.active_duration_seconds,
                    session.pause_duration_seconds,
                    session.status.as_str(),
                    now
                ],
            )?;
            tx.execute(
                "UPDATE session_processes SET exited_at_utc = COALESCE(exited_at_utc, ?2) WHERE session_id = ?1",
                params![session.id, ended],
            )?;
            tx.execute(
                "UPDATE session_pauses SET resumed_at_utc = COALESCE(resumed_at_utc, ?2) WHERE session_id = ?1",
                params![session.id, ended],
            )?;
            tx.commit()?;
            Ok(())
        })
    }

    pub fn discard_session(&self, session_id: &str) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE play_sessions SET status = 'discarded', updated_at_utc = ?2 WHERE id = ?1",
                params![session_id, now],
            )?;
            Ok(())
        })
    }

    pub fn update_session_duration(&self, session_id: &str, active_seconds: i64) -> DbResult<()> {
        let safe = active_seconds.max(0);
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE play_sessions
                 SET active_duration_seconds = ?2,
                     duration_seconds = ?2 + pause_duration_seconds,
                     recovery_note = 'Edited manually by user',
                     updated_at_utc = ?3
                 WHERE id = ?1",
                params![session_id, safe, now],
            )?;
            Ok(())
        })
    }

    pub fn recover_interrupted_sessions(&self) -> DbResult<usize> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            let count = conn.execute(
                "UPDATE play_sessions
                 SET status = 'recovered',
                     ended_at_utc = last_heartbeat_utc,
                     recovery_note = 'Recovered at startup from last heartbeat timestamp',
                     updated_at_utc = ?1
                 WHERE status IN ('active', 'paused')",
                params![now],
            )?;
            Ok(count)
        })
    }

    pub fn add_playtime_adjustment(&self, adjustment: &PlaytimeAdjustment) -> DbResult<()> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO playtime_adjustments (id, game_id, session_id, delta_seconds, reason, created_at_utc)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    adjustment.id,
                    adjustment.game_id,
                    adjustment.session_id,
                    adjustment.delta_seconds,
                    adjustment.reason,
                    adjustment.created_at_utc.to_rfc3339()
                ],
            )?;
            Ok(())
        })
    }

    pub fn get_summary_stats(&self) -> DbResult<LibrarySummaryStats> {
        let today = Utc::now().date_naive();
        let days_from_mon = today.weekday().num_days_from_monday() as i64;
        let week_start = format!(
            "{}T00:00:00Z",
            (today - Duration::days(days_from_mon)).format("%Y-%m-%d")
        );
        let month_start = format!(
            "{}T00:00:00Z",
            NaiveDate::from_ymd_opt(today.year(), today.month(), 1)
                .unwrap_or(today)
                .format("%Y-%m-%d")
        );

        self.with_conn(|conn| {
            let total_games: i64 = conn.query_row(
                "SELECT COUNT(*) FROM games WHERE is_hidden = 0",
                [],
                |r| r.get(0),
            )?;
            let total_completed_games: i64 = conn.query_row(
                "SELECT COUNT(*) FROM games WHERE is_hidden = 0 AND completion_status = 'completed'",
                [],
                |r| r.get(0),
            )?;
            let (total_sessions, session_seconds, avg_session, longest_session, active_sessions): (
                i64,
                i64,
                i64,
                i64,
                i64,
            ) = conn.query_row(
                "SELECT
                    COUNT(*),
                    COALESCE(SUM(active_duration_seconds), 0),
                    COALESCE(CAST(AVG(active_duration_seconds) AS INTEGER), 0),
                    COALESCE(MAX(active_duration_seconds), 0),
                    COALESCE(SUM(CASE WHEN status IN ('active', 'paused') THEN 1 ELSE 0 END), 0)
                 FROM play_sessions
                 WHERE status != 'discarded'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )?;
            let adjustment_seconds: i64 = conn.query_row(
                "SELECT COALESCE(SUM(delta_seconds), 0) FROM playtime_adjustments",
                [],
                |r| r.get(0),
            )?;
            let total_games_played: i64 = conn.query_row(
                "SELECT COUNT(DISTINCT game_id) FROM play_sessions WHERE status != 'discarded'",
                [],
                |r| r.get(0),
            )?;
            let weekly_playtime_seconds: i64 = conn.query_row(
                "SELECT COALESCE(SUM(active_duration_seconds), 0) FROM play_sessions WHERE status != 'discarded' AND started_at_utc >= ?1",
                params![week_start],
                |r| r.get(0),
            )?;
            let monthly_playtime_seconds: i64 = conn.query_row(
                "SELECT COALESCE(SUM(active_duration_seconds), 0) FROM play_sessions WHERE status != 'discarded' AND started_at_utc >= ?1",
                params![month_start],
                |r| r.get(0),
            )?;

            Ok(LibrarySummaryStats {
                total_games,
                total_games_played,
                total_games_unplayed: (total_games - total_games_played).max(0),
                total_completed_games,
                total_playtime_seconds: (session_seconds + adjustment_seconds).max(0),
                total_sessions,
                average_session_seconds: avg_session,
                longest_session_seconds: longest_session,
                active_sessions_count: active_sessions,
                weekly_playtime_seconds,
                monthly_playtime_seconds,
            })
        })
    }

    pub fn get_local_profile(&self) -> DbResult<LocalProfile> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT display_name, avatar_path, bio, featured_game_ids_json, card_theme, updated_at_utc
                 FROM local_profile WHERE id = 1",
                [],
                |row| {
                    let featured_raw: String = row.get(3)?;
                    let updated_raw: String = row.get(5)?;
                    let featured_game_ids: Vec<String> =
                        serde_json::from_str(&featured_raw).unwrap_or_default();
                    Ok(LocalProfile {
                        display_name: row.get(0)?,
                        avatar_path: row.get(1)?,
                        bio: row.get(2)?,
                        featured_game_ids,
                        card_theme: row.get(4)?,
                        updated_at_utc: DateTime::parse_from_rfc3339(&updated_raw)
                            .map(|d| d.with_timezone(&Utc))
                            .unwrap_or_else(|_| Utc::now()),
                    })
                },
            )
            .map_err(DbError::from)
        })
    }

    pub fn update_local_profile(&self, input: UpdateProfileInput) -> DbResult<LocalProfile> {
        let name = input.display_name.trim();
        if name.is_empty() {
            return Err(DbError::Migration("display name cannot be empty".to_string()));
        }
        let featured_json = serde_json::to_string(&input.featured_game_ids)?;
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE local_profile
                 SET display_name = ?1,
                     avatar_path = ?2,
                     bio = ?3,
                     featured_game_ids_json = ?4,
                     card_theme = ?5,
                     updated_at_utc = ?6
                 WHERE id = 1",
                params![
                    name,
                    input.avatar_path,
                    input.bio,
                    featured_json,
                    input.card_theme,
                    now
                ],
            )?;
            Ok(())
        })?;
        self.get_local_profile()
    }

    pub fn list_settings(&self) -> DbResult<HashMap<String, String>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare("SELECT key, value FROM app_settings ORDER BY key ASC")?;
            let rows = stmt
                .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
            let mut map = HashMap::new();
            for item in rows {
                let (k, v) = item?;
                map.insert(k, v);
            }
            Ok(map)
        })
    }

    pub fn list_game_titles_map(&self) -> DbResult<HashMap<String, String>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare("SELECT id, title FROM games WHERE is_hidden = 0")?;
            let rows =
                stmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
            let mut map = HashMap::new();
            for item in rows {
                let (id, title) = item?;
                map.insert(id, title);
            }
            Ok(map)
        })
    }

    pub fn set_setting(&self, key: &str, value: &str) -> DbResult<()> {
        let now = Utc::now().to_rfc3339();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO app_settings (key, value, updated_at_utc)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at_utc = excluded.updated_at_utc",
                params![key, value, now],
            )?;
            Ok(())
        })?;
        self.bump_revision();
        Ok(())
    }

    pub fn list_recent_sessions(&self, limit: i64) -> DbResult<Vec<PlaySession>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, game_id, installation_id, launch_target_id, started_at_utc, ended_at_utc,
                        last_heartbeat_utc, duration_seconds, active_duration_seconds, pause_duration_seconds,
                        installation_source, detection_method, status, recovery_note
                 FROM play_sessions
                 WHERE status != 'discarded'
                 ORDER BY started_at_utc DESC
                 LIMIT ?1",
            )?;
            let res = collect_sessions(stmt.query(params![limit])?);
            res
        })
    }

    pub fn list_sessions_for_game(&self, game_id: &str) -> DbResult<Vec<PlaySession>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, game_id, installation_id, launch_target_id, started_at_utc, ended_at_utc,
                        last_heartbeat_utc, duration_seconds, active_duration_seconds, pause_duration_seconds,
                        installation_source, detection_method, status, recovery_note
                 FROM play_sessions
                 WHERE game_id = ?1 AND status != 'discarded'
                 ORDER BY started_at_utc DESC",
            )?;
            let res = collect_sessions(stmt.query(params![game_id])?);
            res
        })
    }

    pub fn list_adjustments_for_game(&self, game_id: &str) -> DbResult<Vec<PlaytimeAdjustment>> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, game_id, session_id, delta_seconds, reason, created_at_utc
                 FROM playtime_adjustments
                 WHERE game_id = ?1
                 ORDER BY created_at_utc DESC",
            )?;
            let rows = stmt.query_map(params![game_id], |row| {
                let raw: String = row.get(5)?;
                Ok(PlaytimeAdjustment {
                    id: row.get(0)?,
                    game_id: row.get(1)?,
                    session_id: row.get(2)?,
                    delta_seconds: row.get(3)?,
                    reason: row.get(4)?,
                    created_at_utc: DateTime::parse_from_rfc3339(&raw)
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now()),
                })
            })?;
            let mut out = Vec::new();
            for item in rows {
                out.push(item?);
            }
            Ok(out)
        })
    }

    pub fn export_full_json(&self) -> DbResult<String> {
        let profile = self.get_local_profile()?;
        let games = self.list_library_entries()?;
        let collections = self.list_collections()?;
        let sessions = self.list_recent_sessions(100_000)?;
        let summary = self.get_summary_stats()?;
        let payload = serde_json::json!({
            "exportedAtUtc": Utc::now().to_rfc3339(),
            "schemaVersion": 1,
            "profile": profile,
            "summary": summary,
            "collections": collections,
            "games": games,
            "sessions": sessions,
        });
        Ok(serde_json::to_string_pretty(&payload)?)
    }

    pub fn export_sessions_csv(&self) -> DbResult<String> {
        let games: HashMap<String, String> = self
            .list_library_entries()?
            .into_iter()
            .map(|g| (g.id, g.title))
            .collect();
        let sessions = self.list_recent_sessions(100_000)?;
        let mut out = String::from(
            "session_id,game_id,game_title,started_at_utc,ended_at_utc,active_duration_seconds,pause_duration_seconds,source,detection_method,status\n",
        );
        for s in sessions {
            let title = games
                .get(&s.game_id)
                .map(|t| t.replace('"', "\"\""))
                .unwrap_or_default();
            let ended = s.ended_at_utc.map(|d| d.to_rfc3339()).unwrap_or_default();
            out.push_str(&format!(
                "{},{},\"{}\",{},{},{},{},{},{},{}\n",
                s.id,
                s.game_id,
                title,
                s.started_at_utc.to_rfc3339(),
                ended,
                s.active_duration_seconds,
                s.pause_duration_seconds,
                s.installation_source.as_str(),
                s.detection_method.as_str(),
                s.status.as_str()
            ));
        }
        Ok(out)
    }
}

fn ensure_launch_target(
    tx: &rusqlite::Transaction<'_>,
    game_id: &str,
    install_id: &str,
    exe_path: &str,
    now: &str,
) -> DbResult<()> {
    let exists: i64 = tx.query_row(
        "SELECT COUNT(*) FROM game_launch_targets WHERE game_id = ?1 AND executable_path = ?2",
        params![game_id, exe_path],
        |r| r.get(0),
    )?;
    if exists == 0 {
        let exe_name = Path::new(exe_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(exe_path)
            .to_ascii_lowercase();
        tx.execute(
            "INSERT INTO game_launch_targets (
                id, game_id, installation_id, label, executable_path, executable_name,
                priority, is_primary, is_enabled, created_at_utc
            ) VALUES (?1, ?2, ?3, 'Auto-Discovered', ?4, ?5, 10, 1, 1, ?6)",
            params![Uuid::new_v4().to_string(), game_id, install_id, exe_path, exe_name, now],
        )?;
    }
    Ok(())
}

fn upsert_asset_tx(
    tx: &rusqlite::Transaction<'_>,
    game_id: &str,
    asset_type: &str,
    local_path: &str,
    source: &str,
    dominant_color: Option<&str>,
    now: &str,
) -> DbResult<()> {
    tx.execute(
        "INSERT INTO game_assets (id, game_id, asset_type, local_path, source, dominant_color, updated_at_utc)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(game_id, asset_type) WHERE asset_type != 'screenshot'
         DO UPDATE SET local_path = excluded.local_path, source = excluded.source,
                       dominant_color = COALESCE(excluded.dominant_color, game_assets.dominant_color),
                       updated_at_utc = excluded.updated_at_utc",
        params![
            Uuid::new_v4().to_string(),
            game_id,
            asset_type,
            local_path,
            source,
            dominant_color,
            now
        ],
    )?;
    Ok(())
}

fn load_string_relations(
    conn: &rusqlite::Connection,
    sql: &str,
) -> DbResult<HashMap<String, Vec<String>>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let gid: String = row.get(0)?;
        let val: String = row.get(1)?;
        map.entry(gid).or_default().push(val);
    }
    Ok(map)
}

fn query_single_col(
    conn: &rusqlite::Connection,
    sql: &str,
    game_id: &str,
) -> DbResult<Vec<String>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(params![game_id], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for item in rows {
        out.push(item?);
    }
    Ok(out)
}

fn collect_sessions(mut rows: rusqlite::Rows<'_>) -> DbResult<Vec<PlaySession>> {
    let mut out = Vec::new();
    while let Some(row) = rows.next()? {
        let started_raw: String = row.get(4)?;
        let ended_raw: Option<String> = row.get(5)?;
        let hb_raw: String = row.get(6)?;
        let src_s: String = row.get(10)?;
        let det_s: String = row.get(11)?;
        let status_s: String = row.get(12)?;
        let detection_method = match det_s.as_str() {
            "process_name_dir" => DetectionMethod::ProcessNameDir,
            "cmdline_match" => DetectionMethod::CmdlineMatch,
            "wine_proton" => DetectionMethod::WineProton,
            "manual" => DetectionMethod::Manual,
            _ => DetectionMethod::ProcessPath,
        };
        out.push(PlaySession {
            id: row.get(0)?,
            game_id: row.get(1)?,
            installation_id: row.get(2)?,
            launch_target_id: row.get(3)?,
            started_at_utc: DateTime::parse_from_rfc3339(&started_raw)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            ended_at_utc: ended_raw
                .as_deref()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.with_timezone(&Utc)),
            last_heartbeat_utc: DateTime::parse_from_rfc3339(&hb_raw)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now()),
            duration_seconds: row.get(7)?,
            active_duration_seconds: row.get(8)?,
            pause_duration_seconds: row.get(9)?,
            installation_source: InstallSource::from_str_lossy(&src_s),
            detection_method,
            status: SessionStatus::from_str_lossy(&status_s),
            recovery_note: row.get(13)?,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrations::current_schema_version;

    #[test]
    fn migrations_apply_and_seed_defaults() {
        let db = Database::open_in_memory().expect("in-memory db should open");
        db.with_conn(|conn| {
            assert_eq!(current_schema_version(conn)?, 2);
            Ok(())
        })
        .unwrap();

        let exclusions = db.list_process_exclusions().unwrap();
        assert!(exclusions.iter().any(|e| e.pattern == "steamwebhelper"));

        let profile = db.get_local_profile().unwrap();
        assert_eq!(profile.display_name, "Player");
    }

    #[test]
    fn prevents_duplicate_active_sessions_and_recovers_on_restart() {
        let db = Database::open_in_memory().unwrap();
        let entry = db
            .register_game(RegisterGameInput {
                title: "Hollow Knight".to_string(),
                executable_path: "/games/hk/hollow_knight.x86_64".to_string(),
                source: Some(InstallSource::Manual),
                install_dir: None,
                launch_args_pattern: None,
                completion_status: None,
                developer: Some("Team Cherry".to_string()),
                publisher: None,
                description: None,
            })
            .unwrap();

        let now = Utc::now();
        let s1 = PlaySession {
            id: Uuid::new_v4().to_string(),
            game_id: entry.id.clone(),
            installation_id: None,
            launch_target_id: None,
            started_at_utc: now,
            ended_at_utc: None,
            last_heartbeat_utc: now + chrono::Duration::seconds(120),
            duration_seconds: 120,
            active_duration_seconds: 120,
            pause_duration_seconds: 0,
            installation_source: InstallSource::Manual,
            detection_method: DetectionMethod::ProcessPath,
            status: SessionStatus::Active,
            recovery_note: None,
        };
        db.insert_session(&s1).unwrap();

        let mut s2 = s1.clone();
        s2.id = Uuid::new_v4().to_string();
        assert!(db.insert_session(&s2).is_err());

        let recovered = db.recover_interrupted_sessions().unwrap();
        assert_eq!(recovered, 1);

        let stats = db.get_summary_stats().unwrap();
        assert_eq!(stats.total_playtime_seconds, 120);
        assert_eq!(stats.active_sessions_count, 0);
    }

    #[test]
    fn analytics_and_restore_work_end_to_end() {
        let db = Database::open_in_memory().unwrap();
        let entry = db
            .register_game(RegisterGameInput {
                title: "Celeste".to_string(),
                executable_path: "/games/celeste/Celeste".to_string(),
                source: Some(InstallSource::Manual),
                install_dir: None,
                launch_args_pattern: None,
                completion_status: Some(CompletionStatus::Completed),
                developer: Some("Maddy Makes Games".to_string()),
                publisher: None,
                description: None,
            })
            .unwrap();

        let now = Utc::now();
        db.insert_session(&PlaySession {
            id: Uuid::new_v4().to_string(),
            game_id: entry.id.clone(),
            installation_id: None,
            launch_target_id: None,
            started_at_utc: now - chrono::Duration::seconds(7200),
            ended_at_utc: Some(now),
            last_heartbeat_utc: now,
            duration_seconds: 7200,
            active_duration_seconds: 7200,
            pause_duration_seconds: 0,
            installation_source: InstallSource::Manual,
            detection_method: DetectionMethod::ProcessPath,
            status: SessionStatus::Completed,
            recovery_note: None,
        })
        .unwrap();

        let report = db.get_analytics_report("this_month", None, None).unwrap();
        assert_eq!(report.range_total_seconds, 7200);
        assert_eq!(report.mastery_tiers.bronze, 1);
        assert_eq!(report.streaks.current_streak_days, 1);

        let tmp = std::env::temp_dir().join(format!("ugc_backup_test_{}.db", Uuid::new_v4()));
        db.backup_to(&tmp).unwrap();

        let target_db = Database::open_in_memory().unwrap();
        target_db.restore_from(&tmp).unwrap();
        assert_eq!(
            target_db.get_summary_stats().unwrap().total_playtime_seconds,
            7200
        );
        let _ = std::fs::remove_file(tmp);
    }
}
