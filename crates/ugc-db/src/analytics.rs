use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use rusqlite::params;

use ugc_core::{
    AnalyticsReport, DailyPlayPoint, GameRankingEntry, InstallSource, MasteryTierSummary,
    StreakStats,
};

use crate::connection::Database;
use crate::error::DbResult;

impl Database {
    pub fn get_analytics_report(
        &self,
        range_key: &str,
        custom_start: Option<&str>,
        custom_end: Option<&str>,
    ) -> DbResult<AnalyticsReport> {
        let today = Utc::now().date_naive();
        let (start_date, end_date) = resolve_date_range(range_key, today, custom_start, custom_end);
        let start_str = format!("{}T00:00:00Z", start_date.format("%Y-%m-%d"));
        let end_str = format!("{}T23:59:59Z", end_date.format("%Y-%m-%d"));

        self.with_conn(|conn| {
            // 1. Aggregate range KPIs
            let (range_total_seconds, range_sessions, range_games_played): (i64, i64, i64) = conn
                .query_row(
                    "SELECT
                        COALESCE(SUM(active_duration_seconds), 0),
                        COUNT(*),
                        COUNT(DISTINCT game_id)
                     FROM play_sessions
                     WHERE status != 'discarded'
                       AND started_at_utc >= ?1
                       AND started_at_utc <= ?2",
                    params![start_str, end_str],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?;

            let most_played_title: Option<String> = conn
                .query_row(
                    "SELECT g.title
                     FROM play_sessions ps
                     JOIN games g ON g.id = ps.game_id
                     WHERE ps.status != 'discarded'
                       AND ps.started_at_utc >= ?1
                       AND ps.started_at_utc <= ?2
                     GROUP BY g.id
                     ORDER BY SUM(ps.active_duration_seconds) DESC
                     LIMIT 1",
                    params![start_str, end_str],
                    |r| r.get(0),
                )
                .ok();

            // 2. Daily series inside range
            let mut daily_map: BTreeMap<String, (i64, i64)> = BTreeMap::new();
            let span_days = (end_date - start_date).num_days().clamp(0, 366);
            for offset in 0..=span_days {
                let d = start_date + Duration::days(offset);
                daily_map.insert(d.format("%Y-%m-%d").to_string(), (0, 0));
            }

            {
                let mut stmt = conn.prepare(
                    "SELECT substr(started_at_utc, 1, 10) AS day,
                            COALESCE(SUM(active_duration_seconds), 0),
                            COUNT(*)
                     FROM play_sessions
                     WHERE status != 'discarded'
                       AND started_at_utc >= ?1
                       AND started_at_utc <= ?2
                     GROUP BY day
                     ORDER BY day ASC",
                )?;
                let mut rows = stmt.query(params![start_str, end_str])?;
                while let Some(row) = rows.next()? {
                    let day: String = row.get(0)?;
                    let secs: i64 = row.get(1)?;
                    let count: i64 = row.get(2)?;
                    daily_map.insert(day, (secs, count));
                }
            }

            let daily_series: Vec<DailyPlayPoint> = daily_map
                .into_iter()
                .map(|(date, (seconds, sessions))| DailyPlayPoint {
                    date,
                    seconds,
                    sessions,
                })
                .collect();

            // 3. 90-day heatmap + all-time streak computation
            let heat_start = today - Duration::days(89);
            let mut heat_map: BTreeMap<String, (i64, i64)> = BTreeMap::new();
            for offset in 0..90 {
                let d = heat_start + Duration::days(offset);
                heat_map.insert(d.format("%Y-%m-%d").to_string(), (0, 0));
            }

            let mut all_play_days: Vec<NaiveDate> = Vec::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT substr(started_at_utc, 1, 10) AS day,
                            COALESCE(SUM(active_duration_seconds), 0),
                            COUNT(*)
                     FROM play_sessions
                     WHERE status != 'discarded' AND active_duration_seconds > 0
                     GROUP BY day
                     ORDER BY day ASC",
                )?;
                let mut rows = stmt.query([])?;
                while let Some(row) = rows.next()? {
                    let day_str: String = row.get(0)?;
                    let secs: i64 = row.get(1)?;
                    let count: i64 = row.get(2)?;
                    if heat_map.contains_key(&day_str) {
                        heat_map.insert(day_str.clone(), (secs, count));
                    }
                    if let Ok(nd) = NaiveDate::parse_from_str(&day_str, "%Y-%m-%d") {
                        all_play_days.push(nd);
                    }
                }
            }

            let heatmap_90_days: Vec<DailyPlayPoint> = heat_map
                .into_iter()
                .map(|(date, (seconds, sessions))| DailyPlayPoint {
                    date,
                    seconds,
                    sessions,
                })
                .collect();

            let streaks = compute_streaks(&all_play_days, today);

            // 4. Mastery tiers across all games (sessions + manual adjustments)
            let mut mastery_tiers = MasteryTierSummary {
                diamond: 0,
                platinum: 0,
                gold: 0,
                silver: 0,
                bronze: 0,
            };
            let mut game_totals: HashMap<String, i64> = HashMap::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT g.id,
                        COALESCE((SELECT SUM(ps.active_duration_seconds) FROM play_sessions ps WHERE ps.game_id = g.id AND ps.status != 'discarded'), 0) +
                        COALESCE((SELECT SUM(pa.delta_seconds) FROM playtime_adjustments pa WHERE pa.game_id = g.id), 0)
                     FROM games g WHERE g.is_hidden = 0",
                )?;
                let mut rows = stmt.query([])?;
                while let Some(row) = rows.next()? {
                    let gid: String = row.get(0)?;
                    let secs: i64 = row.get::<_, i64>(1)?.max(0);
                    game_totals.insert(gid, secs);
                    if secs >= 100 * 3600 {
                        mastery_tiers.diamond += 1;
                    } else if secs >= 50 * 3600 {
                        mastery_tiers.platinum += 1;
                    } else if secs >= 25 * 3600 {
                        mastery_tiers.gold += 1;
                    } else if secs >= 10 * 3600 {
                        mastery_tiers.silver += 1;
                    } else if secs >= 3600 {
                        mastery_tiers.bronze += 1;
                    }
                }
            }

            // 5. Game rankings (all-time verified stats)
            let mut rankings: Vec<GameRankingEntry> = Vec::new();
            {
                let mut stmt = conn.prepare(
                    "SELECT g.id, g.title,
                        (SELECT ga.local_path FROM game_assets ga WHERE ga.game_id = g.id AND ga.asset_type = 'cover' LIMIT 1),
                        COALESCE((SELECT gi.source FROM game_installations gi WHERE gi.game_id = g.id LIMIT 1), 'manual'),
                        COALESCE((SELECT COUNT(*) FROM play_sessions ps WHERE ps.game_id = g.id AND ps.status != 'discarded'), 0),
                        (SELECT MAX(ps.started_at_utc) FROM play_sessions ps WHERE ps.game_id = g.id AND ps.status != 'discarded')
                     FROM games g WHERE g.is_hidden = 0",
                )?;
                let mut rows = stmt.query([])?;
                while let Some(row) = rows.next()? {
                    let gid: String = row.get(0)?;
                    let total_seconds = *game_totals.get(&gid).unwrap_or(&0);
                    let session_count: i64 = row.get(4)?;
                    if total_seconds == 0 && session_count == 0 {
                        continue;
                    }
                    let avg = if session_count > 0 {
                        total_seconds / session_count
                    } else {
                        0
                    };
                    let src_s: String = row.get(3)?;
                    let last_raw: Option<String> = row.get(5)?;
                    rankings.push(GameRankingEntry {
                        game_id: gid,
                        title: row.get(1)?,
                        cover_path: row.get(2)?,
                        primary_source: InstallSource::from_str_lossy(&src_s),
                        total_seconds,
                        session_count,
                        average_session_seconds: avg,
                        last_played_utc: last_raw
                            .as_deref()
                            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                            .map(|d| d.with_timezone(&Utc)),
                    });
                }
            }

            let mut top_games_by_time = rankings.clone();
            top_games_by_time.sort_by(|a, b| b.total_seconds.cmp(&a.total_seconds));
            top_games_by_time.truncate(8);

            let mut top_games_by_avg_session = rankings.clone();
            top_games_by_avg_session
                .sort_by(|a, b| b.average_session_seconds.cmp(&a.average_session_seconds));
            top_games_by_avg_session.truncate(8);

            let mut top_games_by_frequency = rankings;
            top_games_by_frequency.sort_by(|a, b| b.session_count.cmp(&a.session_count));
            top_games_by_frequency.truncate(8);

            // 6. XP & Level calculation derived strictly from lifetime verified stats
            let total_lifetime_secs: i64 = game_totals.values().sum();
            let completed_count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM games WHERE completion_status = 'completed' AND is_hidden = 0",
                [],
                |r| r.get(0),
            )?;
            let total_all_sessions: i64 = conn.query_row(
                "SELECT COUNT(*) FROM play_sessions WHERE status != 'discarded'",
                [],
                |r| r.get(0),
            )?;

            let xp_total = (total_lifetime_secs / 3600) * 100
                + completed_count * 250
                + total_all_sessions * 15;
            let xp_per_level = 1500_i64;
            let level = (xp_total / xp_per_level) + 1;
            let xp_into_level = xp_total % xp_per_level;

            Ok(AnalyticsReport {
                range_key: range_key.to_string(),
                range_total_seconds,
                range_sessions,
                range_games_played,
                most_played_title,
                daily_series,
                heatmap_90_days,
                streaks,
                mastery_tiers,
                top_games_by_time,
                top_games_by_avg_session,
                top_games_by_frequency,
                xp_total,
                level,
                xp_into_level,
                xp_for_next_level: xp_per_level,
            })
        })
    }
}

fn resolve_date_range(
    range_key: &str,
    today: NaiveDate,
    custom_start: Option<&str>,
    custom_end: Option<&str>,
) -> (NaiveDate, NaiveDate) {
    match range_key {
        "this_week" => {
            let days_from_mon = today.weekday().num_days_from_monday() as i64;
            (today - Duration::days(days_from_mon), today)
        }
        "this_month" => {
            let start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
            (start, today)
        }
        "last_30_days" => (today - Duration::days(29), today),
        "this_year" => {
            let start = NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap_or(today);
            (start, today)
        }
        "all_time" => (today - Duration::days(364), today),
        "custom" => {
            let s = custom_start
                .and_then(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").ok())
                .unwrap_or(today - Duration::days(29));
            let e = custom_end
                .and_then(|v| NaiveDate::parse_from_str(v, "%Y-%m-%d").ok())
                .unwrap_or(today);
            if s <= e {
                (s, e)
            } else {
                (e, s)
            }
        }
        _ => (today - Duration::days(29), today),
    }
}

fn compute_streaks(sorted_days: &[NaiveDate], today: NaiveDate) -> StreakStats {
    if sorted_days.is_empty() {
        return StreakStats {
            current_streak_days: 0,
            longest_streak_days: 0,
            streak_start_date: None,
            streak_end_date: None,
        };
    }

    let mut longest = 1_i64;
    let mut run = 1_i64;
    for i in 1..sorted_days.len() {
        if sorted_days[i] - sorted_days[i - 1] == Duration::days(1) {
            run += 1;
            if run > longest {
                longest = run;
            }
        } else {
            run = 1;
        }
    }

    let last_day = *sorted_days.last().unwrap();
    let active_today_or_yesterday =
        last_day == today || last_day == today - Duration::days(1);

    let (current, start_date, end_date) = if active_today_or_yesterday {
        let mut cur = 1_i64;
        let mut start = last_day;
        for i in (0..sorted_days.len() - 1).rev() {
            if sorted_days[i + 1] - sorted_days[i] == Duration::days(1) {
                cur += 1;
                start = sorted_days[i];
            } else {
                break;
            }
        }
        (
            cur,
            Some(start.format("%Y-%m-%d").to_string()),
            Some(last_day.format("%Y-%m-%d").to_string()),
        )
    } else {
        (0, None, None)
    };

    StreakStats {
        current_streak_days: current,
        longest_streak_days: longest,
        streak_start_date: start_date,
        streak_end_date: end_date,
    }
}
