//! Phase 9A read-only MCP tools for the Info Hub (`<dataDir>/info.db`).
//!
//! Security boundary (§7, §9.2):
//! - Strictly read-only: reads local `<dataDir>/info.db` cache only, never performs network
//!   requests or mutates sources/items/nav.
//! - All 4 tools are permitted under `--read-only`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::str::FromStr;

use serde_json::{Map, Value, json};
use xcpc_info::{
    BoardContestQuery, BoardMedalLine, BoardProblemStat, BoardRuleSet, DB_FILENAME,
    DEFAULT_BOARD_PENALTY_MINUTES, FeedQuery, InfoError, InfoService, NavListResult, NavQuery,
    SourceKind, StandingsOptions, WikiSearchQuery, compute_standings, default_problem_label,
};

use super::core::{ToolErr, fail, opt_bool, opt_str, reject_unknown_keys, req_str, structured};
use super::{ToolCallOutcome, ToolDispatcher};

pub(crate) fn resolve_info_db_path() -> Result<std::path::PathBuf, ToolErr> {
    let dir = xcpc_sync::default_data_dir().ok_or_else(|| {
        fail(
            "data_dir",
            "could not determine XCPC data directory; set XCPC_DATA_DIR",
        )
    })?;
    Ok(dir.join(DB_FILENAME))
}

pub(crate) fn opt_usize(args: &Map<String, Value>, key: &str) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .map(Some)
            .ok_or_else(|| format!("'{key}' must be a non-negative integer")),
        Some(_) => Err(format!("'{key}' must be a non-negative integer")),
    }
}

fn opt_i32(args: &Map<String, Value>, key: &str) -> Result<Option<i32>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .map(Some)
            .ok_or_else(|| format!("'{key}' must be an integer")),
        Some(_) => Err(format!("'{key}' must be an integer")),
    }
}

fn opt_u64(args: &Map<String, Value>, key: &str) -> Result<Option<u64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("'{key}' must be a non-negative integer")),
        Some(_) => Err(format!("'{key}' must be a non-negative integer")),
    }
}

impl ToolDispatcher {
    pub(crate) fn tool_info_list_sources(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["kind", "enabled_only"], "info_list_sources")
            .map_err(|m| fail("invalid_arguments", m))?;
        let kind_str = opt_str(args, "kind").map_err(|m| fail("invalid_arguments", m))?;
        let enabled_only = opt_bool(args, "enabled_only")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);

        let kind = match kind_str.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(raw) => Some(SourceKind::from_str(raw).map_err(|e| {
                fail(
                    "invalid_arguments",
                    format!(
                        "{e} (expected feed_url|nav_url|declarative_feed|plugin_feed|plugin_nav|xcpcio_board|clics_board|srk_board|local_board|plugin_board)"
                    ),
                )
            })?),
            None => None,
        };

        let db_path = resolve_info_db_path()?;
        if !db_path.exists() {
            return Ok(structured(json!({ "sources": [] })));
        }
        let svc = InfoService::open(&db_path).map_err(|e| fail("db", e.to_string()))?;
        let sources = svc
            .list_sources(kind, enabled_only)
            .map_err(|e| fail("db", e.to_string()))?;
        Ok(structured(json!({ "sources": sources })))
    }

    pub(crate) fn tool_info_list_items(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &["source_id", "unread_only", "starred_only", "query", "limit"],
            "info_list_items",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let source_id = opt_str(args, "source_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let unread_only = opt_bool(args, "unread_only")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let starred_only = opt_bool(args, "starred_only")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let query = opt_str(args, "query")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let limit = opt_usize(args, "limit")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(20)
            .clamp(1, 100);

        let db_path = resolve_info_db_path()?;
        if !db_path.exists() {
            return Ok(structured(json!({ "items": [] })));
        }
        let svc = InfoService::open(&db_path).map_err(|e| fail("db", e.to_string()))?;
        let items = svc
            .list_items(&FeedQuery {
                source_id,
                unread_only,
                starred_only,
                query,
                limit: Some(limit),
                offset: None,
            })
            .map_err(|e| fail("db", e.to_string()))?;
        Ok(structured(json!({ "items": items })))
    }

    pub(crate) fn tool_info_get_item(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["id"], "info_get_item")
            .map_err(|m| fail("invalid_arguments", m))?;
        let id = req_str(args, "id").map_err(|m| fail("invalid_arguments", m))?;

        let db_path = resolve_info_db_path()?;
        if !db_path.exists() {
            return Err(fail("not_found", format!("item not found: {id}")));
        }
        let svc = InfoService::open(&db_path).map_err(|e| fail("db", e.to_string()))?;
        let item = svc
            .get_item(&id)
            .map_err(|e| fail("db", e.to_string()))?
            .ok_or_else(|| fail("not_found", format!("item not found: {id}")))?;
        Ok(structured(json!({ "item": item })))
    }

    pub(crate) fn tool_info_list_nav(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["category", "query", "pinned_only"], "info_list_nav")
            .map_err(|m| fail("invalid_arguments", m))?;
        let category = opt_str(args, "category")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let query = opt_str(args, "query")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let pinned_only = opt_bool(args, "pinned_only")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);

        let db_path = resolve_info_db_path()?;
        if !db_path.exists() {
            let empty = NavListResult {
                pinned: Vec::new(),
                categories: Vec::new(),
            };
            return Ok(structured(json!({
                "pinned": empty.pinned,
                "categories": empty.categories,
            })));
        }
        let svc = InfoService::open(&db_path).map_err(|e| fail("db", e.to_string()))?;
        let nav = svc
            .list_nav(&NavQuery {
                category,
                query,
                pinned_only,
            })
            .map_err(|e| fail("db", e.to_string()))?;
        Ok(structured(json!({
            "pinned": nav.pinned,
            "categories": nav.categories,
        })))
    }

    pub(crate) fn tool_info_list_boards(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &[
                "source_id",
                "query",
                "year",
                "group",
                "cached_only",
                "limit",
            ],
            "info_list_boards",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let source_id = opt_str(args, "source_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let query = opt_str(args, "query")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let year = opt_i32(args, "year").map_err(|m| fail("invalid_arguments", m))?;
        let group = opt_str(args, "group")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let cached_only = opt_bool(args, "cached_only")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let limit = opt_usize(args, "limit")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(20)
            .clamp(1, 100);

        let db_path = resolve_info_db_path()?;
        if !db_path.exists() {
            return Ok(structured(json!({ "contests": [] })));
        }
        let svc = InfoService::open(&db_path).map_err(|e| fail("db", e.to_string()))?;
        let contests = svc
            .list_board_contests(&BoardContestQuery {
                source_id,
                query,
                year,
                group,
                cached_only,
                limit: Some(limit),
                offset: None,
            })
            .map_err(|e| fail("db", e.to_string()))?;
        Ok(structured(json!({ "contests": contests })))
    }

    pub(crate) fn tool_info_get_board_summary(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &[
                "contest_id",
                "team_query",
                "org_query",
                "group_filter",
                "rule_set",
                "cutoff_minutes",
                "apply_freeze",
                "top_n",
            ],
            "info_get_board_summary",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let contest_id = req_str(args, "contest_id").map_err(|m| fail("invalid_arguments", m))?;
        let team_query = opt_str(args, "team_query")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let org_query = opt_str(args, "org_query")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let group_filter = opt_str(args, "group_filter")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let rule_set_str = opt_str(args, "rule_set").map_err(|m| fail("invalid_arguments", m))?;
        let rule_set = match rule_set_str
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => {
                BoardRuleSet::from_str(raw).map_err(|e| fail("invalid_arguments", e.to_string()))?
            }
            None => BoardRuleSet::Original,
        };
        let cutoff_minutes =
            opt_u64(args, "cutoff_minutes").map_err(|m| fail("invalid_arguments", m))?;
        let apply_freeze = opt_bool(args, "apply_freeze")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(false);
        let top_n = opt_usize(args, "top_n")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(10)
            .clamp(1, 50);

        let db_path = resolve_info_db_path()?;
        if !db_path.exists() {
            return Err(fail(
                "not_found",
                format!("board contest not found: {contest_id}"),
            ));
        }
        let svc = InfoService::open(&db_path).map_err(|e| fail("db", e.to_string()))?;
        let summary = svc
            .get_board_contest_meta(&contest_id)
            .map_err(|e| fail("db", e.to_string()))?
            .ok_or_else(|| {
                fail(
                    "not_found",
                    format!("board contest not found: {contest_id}"),
                )
            })?;
        if !summary.is_cached {
            return Err(fail(
                "not_cached",
                format!(
                    "contest '{contest_id}' is indexed but its full standings data is not cached locally (MCP tools are strictly offline/read-only)"
                ),
            ));
        }
        let data = svc
            .load_board_contest_data(&contest_id, false)
            .map_err(|e| fail("db", e.to_string()))?;
        let standings = compute_standings(
            &data,
            &StandingsOptions {
                cutoff_seconds: cutoff_minutes.map(|m| m.saturating_mul(60)),
                apply_freeze,
                rule_set,
                group_filter: group_filter.as_deref(),
                team_query: team_query.as_deref(),
                org_query: org_query.as_deref(),
                virtual_team: None,
            },
        );
        let matched_count = standings.rows.len();
        let matched_rows: Vec<_> = standings.rows.into_iter().take(top_n).collect();
        Ok(structured(json!({
            "contest_id": standings.contest_id,
            "title": standings.title,
            "year": summary.year,
            "group": summary.meta.group,
            "short_title": summary.meta.short_title,
            "rule_set": standings.rule_set,
            "cutoff_seconds": standings.cutoff_seconds,
            "duration_seconds": standings.duration_seconds,
            "is_frozen": standings.is_frozen,
            "total_teams": standings.total_teams,
            "medal_lines": standings.medal_lines,
            "problem_stats": standings.problem_stats,
            "matched_count": matched_count,
            "matched_rows": matched_rows,
        })))
    }

    pub(crate) fn tool_info_list_vp_sessions(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["contest_id", "limit"], "info_list_vp_sessions")
            .map_err(|m| fail("invalid_arguments", m))?;
        let contest_id = opt_str(args, "contest_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let limit = opt_usize(args, "limit")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(20)
            .clamp(1, 100);

        let db_path = resolve_info_db_path()?;
        if db_path.exists() && !self.ws.is_read_only() {
            let _ = xcpc_app::vp_store::migrate_legacy_vp_sessions(&self.ws, &db_path, &[]);
        }
        let mut sessions = self
            .ws
            .list_vp_sessions()
            .map_err(|e| fail(e.code(), e.to_string()))?
            .into_iter()
            .map(|f| xcpc_app::vp_store::workspace_file_to_vp(&f).0)
            .filter(|s| contest_id.as_deref().is_none_or(|cid| s.contest_id == cid))
            .collect::<Vec<_>>();
        sessions.truncate(limit);
        Ok(structured(json!({ "sessions": sessions })))
    }

    pub(crate) fn tool_info_get_vp_detail(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["session_id", "group_filter"], "info_get_vp_detail")
            .map_err(|m| fail("invalid_arguments", m))?;
        let session_id = req_str(args, "session_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .trim()
            .to_owned();
        if session_id.is_empty() {
            return Err(fail("invalid_arguments", "session_id cannot be empty"));
        }
        let group_filter = opt_str(args, "group_filter")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());

        let db_path = resolve_info_db_path()?;
        if db_path.exists() && !self.ws.is_read_only() {
            let _ = xcpc_app::vp_store::migrate_legacy_vp_sessions(&self.ws, &db_path, &[]);
        }
        let file = if xcpc_storage::check_vp_session_id(&session_id).is_ok() {
            self.ws
                .read_vp_session(&session_id)
                .map_err(|e| fail(e.code(), e.to_string()))?
        } else {
            None
        }
        .ok_or_else(|| fail("not_found", format!("VP session not found: {session_id}")))?;
        let (session, mut runs) = xcpc_app::vp_store::workspace_file_to_vp(&file);
        runs.sort_by(|a, b| {
            a.timestamp_seconds
                .cmp(&b.timestamp_seconds)
                .then_with(|| a.id.cmp(&b.id))
        });

        let standings = if db_path.exists() {
            let svc = InfoService::open(&db_path).map_err(|e| fail("db", e.to_string()))?;
            match svc.compute_vp_standings_from_session(
                &session,
                &runs,
                group_filter.as_deref(),
                None,
                None,
            ) {
                Ok(s) => Some(s),
                Err(InfoError::NotFound(_)) => None,
                Err(e) => return Err(fail("db", e.to_string())),
            }
        } else {
            None
        };

        let stats_by_idx: HashMap<usize, &BoardProblemStat> = standings
            .as_ref()
            .map(|s| {
                s.problem_stats
                    .iter()
                    .map(|p| (p.problem_index, p))
                    .collect()
            })
            .unwrap_or_default();
        let label_for = |idx: usize| -> String {
            stats_by_idx
                .get(&idx)
                .map(|p| p.label.clone())
                .unwrap_or_else(|| default_problem_label(idx))
        };

        let mut prev_ts: Option<u64> = None;
        let runs_json: Vec<Value> = runs
            .iter()
            .map(|r| {
                let delta = prev_ts.map(|p| r.timestamp_seconds.saturating_sub(p));
                prev_ts = Some(r.timestamp_seconds);
                json!({
                    "id": r.id,
                    "problem_index": r.problem_index,
                    "problem_label": label_for(r.problem_index),
                    "timestamp_seconds": r.timestamp_seconds,
                    "timestamp_minutes": r.timestamp_seconds / 60,
                    "status": r.status.as_str(),
                    "source": r.source,
                    "delta_from_prev_run_seconds": delta,
                })
            })
            .collect();

        #[derive(Default)]
        struct ProblemAgg {
            solved: bool,
            first_ac_seconds: Option<u64>,
            wrong_attempts_before_ac: u32,
            total_wrong_attempts: u32,
            total_attempts: u32,
        }

        let mut agg_by_idx: BTreeMap<usize, ProblemAgg> = BTreeMap::new();
        if let Some(ref s) = standings {
            for stat in &s.problem_stats {
                agg_by_idx.entry(stat.problem_index).or_default();
            }
        }
        for run in &runs {
            let entry = agg_by_idx.entry(run.problem_index).or_default();
            entry.total_attempts += 1;
            if !entry.solved {
                if run.status.is_accepted() {
                    entry.solved = true;
                    entry.first_ac_seconds = Some(run.timestamp_seconds);
                } else if run.status.counts_as_penalty() {
                    entry.wrong_attempts_before_ac += 1;
                    entry.total_wrong_attempts += 1;
                }
            } else if run.status.counts_as_penalty() {
                entry.total_wrong_attempts += 1;
            }
        }

        let mut total_wrong_attempts = 0u32;
        let mut total_wa_penalty_minutes = 0u64;
        let mut ac_events: Vec<(u64, String)> = Vec::new();
        let mut per_problem = Vec::with_capacity(agg_by_idx.len());
        for (idx, agg) in &agg_by_idx {
            let label = label_for(*idx);
            total_wrong_attempts += agg.total_wrong_attempts;
            let wa_penalty = if agg.solved {
                u64::from(agg.wrong_attempts_before_ac) * DEFAULT_BOARD_PENALTY_MINUTES
            } else {
                0
            };
            total_wa_penalty_minutes += wa_penalty;
            let penalty_minutes = agg
                .first_ac_seconds
                .map(|ts| ts / 60 + wa_penalty)
                .unwrap_or(0);
            if let Some(ts) = agg.first_ac_seconds {
                ac_events.push((ts, label.clone()));
            }
            let stat = stats_by_idx.get(idx).copied();
            per_problem.push(json!({
                "problem_index": idx,
                "label": label,
                "solved": agg.solved,
                "first_ac_seconds": agg.first_ac_seconds,
                "wrong_attempts_before_ac": agg.wrong_attempts_before_ac,
                "total_wrong_attempts": agg.total_wrong_attempts,
                "total_attempts": agg.total_attempts,
                "penalty_minutes": penalty_minutes,
                "field_solved_count": stat.map(|s| s.solved_count),
                "field_attempted_teams": stat.map(|s| s.attempted_teams),
                "field_solve_rate": stat.map(|s| s.solve_rate),
                "first_blood_time_seconds": stat.and_then(|s| s.first_blood_time_seconds),
            }));
        }
        ac_events.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let last_run_ts = runs.last().map(|r| r.timestamp_seconds).unwrap_or(0);
        let horizon_seconds = standings
            .as_ref()
            .map(|s| s.cutoff_seconds)
            .unwrap_or(session.elapsed_seconds)
            .max(last_run_ts);
        let count_wrong_in = |start: u64, end: u64, inclusive_start: bool| -> usize {
            runs.iter()
                .filter(|r| {
                    r.status.counts_as_penalty()
                        && (if inclusive_start {
                            r.timestamp_seconds >= start
                        } else {
                            r.timestamp_seconds > start
                        })
                        && r.timestamp_seconds <= end
                })
                .count()
        };

        let mut stuck_intervals: Vec<Value> = Vec::new();
        let mut longest_stuck_seconds = 0u64;
        if ac_events.is_empty() {
            let dur = horizon_seconds;
            longest_stuck_seconds = dur;
            stuck_intervals.push(json!({
                "kind": "no_ac",
                "from_seconds": 0,
                "to_seconds": horizon_seconds,
                "duration_seconds": dur,
                "duration_minutes": dur / 60,
                "from_problem_label": Value::Null,
                "to_problem_label": Value::Null,
                "wrong_attempts_during": count_wrong_in(0, horizon_seconds, true),
            }));
        } else {
            let (first_ts, first_label) = &ac_events[0];
            longest_stuck_seconds = longest_stuck_seconds.max(*first_ts);
            stuck_intervals.push(json!({
                "kind": "start_to_first_ac",
                "from_seconds": 0,
                "to_seconds": first_ts,
                "duration_seconds": first_ts,
                "duration_minutes": first_ts / 60,
                "from_problem_label": Value::Null,
                "to_problem_label": first_label,
                "wrong_attempts_during": count_wrong_in(0, *first_ts, true),
            }));
            for win in ac_events.windows(2) {
                let (from_ts, from_label) = &win[0];
                let (to_ts, to_label) = &win[1];
                let dur = to_ts.saturating_sub(*from_ts);
                longest_stuck_seconds = longest_stuck_seconds.max(dur);
                stuck_intervals.push(json!({
                    "kind": "between_acs",
                    "from_seconds": from_ts,
                    "to_seconds": to_ts,
                    "duration_seconds": dur,
                    "duration_minutes": dur / 60,
                    "from_problem_label": from_label,
                    "to_problem_label": to_label,
                    "wrong_attempts_during": count_wrong_in(*from_ts, *to_ts, false),
                }));
            }
            let (last_ts, last_label) = ac_events.last().unwrap();
            if horizon_seconds > *last_ts {
                let dur = horizon_seconds.saturating_sub(*last_ts);
                longest_stuck_seconds = longest_stuck_seconds.max(dur);
                stuck_intervals.push(json!({
                    "kind": "after_last_ac",
                    "from_seconds": last_ts,
                    "to_seconds": horizon_seconds,
                    "duration_seconds": dur,
                    "duration_minutes": dur / 60,
                    "from_problem_label": last_label,
                    "to_problem_label": Value::Null,
                    "wrong_attempts_during": count_wrong_in(*last_ts, horizon_seconds, false),
                }));
            }
        }

        let (v_solved, v_penalty) = standings
            .as_ref()
            .and_then(|s| s.virtual_row.as_ref())
            .map(|vr| (vr.solved, vr.penalty_minutes))
            .unwrap_or((session.solved_count, session.penalty_minutes));
        let medal_gap_json = |line: &BoardMedalLine| -> Value {
            let achieved = v_solved > line.solved
                || (v_solved == line.solved && v_penalty <= line.penalty_minutes);
            json!({
                "target_medal": line.medal,
                "cutoff_rank": line.cutoff_rank,
                "cutoff_solved": line.solved,
                "cutoff_penalty_minutes": line.penalty_minutes,
                "solved_gap": (line.solved as i32) - (v_solved as i32),
                "penalty_gap_minutes": (v_penalty as i64) - (line.penalty_minutes as i64),
                "achieved": achieved,
            })
        };
        let mut medal_gaps: Vec<Value> = Vec::new();
        if let Some(ref s) = standings {
            for line in [
                &s.medal_lines.gold,
                &s.medal_lines.silver,
                &s.medal_lines.bronze,
            ]
            .into_iter()
            .flatten()
            {
                medal_gaps.push(medal_gap_json(line));
            }
        }

        Ok(structured(json!({
            "ok": true,
            "session": session,
            "runs": runs_json,
            "per_problem": per_problem,
            "stuck_intervals": stuck_intervals,
            "longest_stuck_seconds": longest_stuck_seconds,
            "total_wrong_attempts": total_wrong_attempts,
            "total_wa_penalty_minutes": total_wa_penalty_minutes,
            "standings_cached": standings.is_some(),
            "virtual_row": standings.as_ref().and_then(|s| s.virtual_row.as_ref()),
            "virtual_next_medal": standings.as_ref().and_then(|s| s.virtual_next_medal.as_ref()),
            "medal_lines": standings.as_ref().map(|s| &s.medal_lines),
            "medal_gaps": medal_gaps,
            "problem_stats": standings.as_ref().map(|s| &s.problem_stats).cloned().unwrap_or_default(),
            "upsolve_recommendations": standings.as_ref().map(|s| &s.upsolve_recommendations).cloned().unwrap_or_default(),
            "total_teams": standings.as_ref().map(|s| s.total_teams),
            "official_teams": standings.as_ref().map(|s| s.official_teams),
            "duration_seconds": standings.as_ref().map(|s| s.duration_seconds),
            "cutoff_seconds": standings.as_ref().map(|s| s.cutoff_seconds),
            "is_frozen": standings.as_ref().map(|s| s.is_frozen),
            "rule_set": standings.as_ref().map(|s| s.rule_set).unwrap_or(session.rule_set),
        })))
    }

    // ── Phase 9C: Progressive Read-Only Offline Wiki MCP Tools (5 tools) ─────

    pub(crate) fn tool_wiki_search(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &["query", "pack_id", "skill_node_id", "limit"],
            "wiki_search",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let query = req_str(args, "query").map_err(|m| fail("invalid_arguments", m))?;
        let pack_id = opt_str(args, "pack_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let skill_node_id = opt_str(args, "skill_node_id")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let limit = opt_usize(args, "limit")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(8)
            .clamp(1, 50);

        let db_path = resolve_info_db_path()?;
        if !db_path.exists() {
            return Ok(structured(json!({ "hits": [] })));
        }
        let svc = InfoService::open(&db_path).map_err(|e| fail("db", e.to_string()))?;
        let hits = svc
            .wiki_search(&WikiSearchQuery {
                query,
                pack_id,
                skill_node_id,
                limit: Some(limit),
            })
            .map_err(|e| fail("db", e.to_string()))?;
        Ok(structured(json!({ "hits": hits })))
    }

    pub(crate) fn tool_wiki_get_toc(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["doc_uid"], "wiki_get_toc")
            .map_err(|m| fail("invalid_arguments", m))?;
        let doc_uid = req_str(args, "doc_uid").map_err(|m| fail("invalid_arguments", m))?;

        let db_path = resolve_info_db_path()?;
        if !db_path.exists() {
            return Err(fail(
                "not_found",
                format!("wiki document not found: {doc_uid}"),
            ));
        }
        let svc = InfoService::open(&db_path).map_err(|e| fail("db", e.to_string()))?;
        let toc = svc.wiki_get_toc(&doc_uid).map_err(wiki_tool_err)?;
        Ok(structured(
            serde_json::to_value(&toc).expect("serializable"),
        ))
    }

    pub(crate) fn tool_wiki_get_section(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(
            args,
            &[
                "doc_uid",
                "section_id",
                "include_intro",
                "code_lang",
                "max_chars",
            ],
            "wiki_get_section",
        )
        .map_err(|m| fail("invalid_arguments", m))?;
        let doc_uid = req_str(args, "doc_uid").map_err(|m| fail("invalid_arguments", m))?;
        let section_id = req_str(args, "section_id").map_err(|m| fail("invalid_arguments", m))?;
        let include_intro = opt_bool(args, "include_intro")
            .map_err(|m| fail("invalid_arguments", m))?
            .unwrap_or(true);
        let code_lang = opt_str(args, "code_lang")
            .map_err(|m| fail("invalid_arguments", m))?
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());
        let max_chars = opt_usize(args, "max_chars").map_err(|m| fail("invalid_arguments", m))?;

        let db_path = resolve_info_db_path()?;
        if !db_path.exists() {
            return Err(fail(
                "not_found",
                format!("wiki document not found: {doc_uid}"),
            ));
        }
        let svc = InfoService::open(&db_path).map_err(|e| fail("db", e.to_string()))?;
        let section = svc
            .wiki_get_section(
                &doc_uid,
                &section_id,
                include_intro,
                code_lang.as_deref(),
                max_chars,
            )
            .map_err(wiki_tool_err)?;
        Ok(structured(
            serde_json::to_value(&section).expect("serializable"),
        ))
    }

    pub(crate) fn tool_wiki_resolve_skill(
        &mut self,
        args: &Map<String, Value>,
    ) -> Result<ToolCallOutcome, ToolErr> {
        reject_unknown_keys(args, &["skill_node_id"], "wiki_resolve_skill")
            .map_err(|m| fail("invalid_arguments", m))?;
        let skill_node_id =
            req_str(args, "skill_node_id").map_err(|m| fail("invalid_arguments", m))?;

        let db_path = resolve_info_db_path()?;
        let docs = if db_path.exists() {
            let svc = InfoService::open(&db_path).map_err(|e| fail("db", e.to_string()))?;
            let res = svc
                .wiki_resolve_skill(&skill_node_id)
                .map_err(wiki_tool_err)?;
            res.docs
        } else {
            Vec::new()
        };

        let snippets = xcpc_app::info::find_workspace_snippets_for_skill(
            &self.ws,
            &skill_node_id,
            &[],
            &HashSet::new(),
        );

        Ok(structured(json!({
            "skill_node_id": skill_node_id,
            "docs": docs,
            "snippets": snippets,
        })))
    }
}

fn wiki_tool_err(err: InfoError) -> ToolErr {
    match err {
        InfoError::NotFound(m) => fail("not_found", m),
        InfoError::Validation(m) => fail("invalid_arguments", m),
        InfoError::WikiRootMissing(m) => fail("wiki_root_missing", m),
        other => fail("db", other.to_string()),
    }
}

pub(crate) fn info_tools() -> Value {
    json!([
        {
            "name": "info_list_sources",
            "title": "List Info Hub sources",
            "description": "Read-only list of configured native and plugin information sources cached in `<dataDir>/info.db` (name, kind, enabled status, last sync time).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": {
                        "type": "string",
                        "enum": [
                            "feed_url",
                            "nav_url",
                            "declarative_feed",
                            "plugin_feed",
                            "plugin_nav",
                            "xcpcio_board",
                            "clics_board",
                            "srk_board",
                            "local_board",
                            "plugin_board"
                        ],
                        "description": "Optional source kind filter."
                    },
                    "enabled_only": {
                        "type": "boolean",
                        "description": "When true, return only enabled sources."
                    }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "info_list_items",
            "title": "List Info Hub feed items",
            "description": "Read-only list of cached dynamic feed item summaries from `<dataDir>/info.db` (omits full Markdown body to keep context compact). Supports source, unread, starred, and FTS5 query filters.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source_id": {
                        "type": "string",
                        "description": "Optional source ID filter."
                    },
                    "unread_only": {
                        "type": "boolean",
                        "description": "When true, return only unread items."
                    },
                    "starred_only": {
                        "type": "boolean",
                        "description": "When true, return only starred items."
                    },
                    "query": {
                        "type": "string",
                        "description": "Optional full-text search query (FTS5)."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "Maximum number of items to return (default 20, max 100)."
                    }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "info_get_item",
            "title": "Get Info Hub feed item",
            "description": "Read-only lookup of a single dynamic feed item from `<dataDir>/info.db`, including full metadata and sanitized Markdown `content_md`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {
                        "type": "string",
                        "description": "Feed item ID (`<source_id>::<stable_item_key>`)."
                    }
                },
                "required": ["id"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "info_list_nav",
            "title": "List Info Hub navigation entries",
            "description": "Read-only aggregated view of cached directory categories (including `layout` and `column_labels`), entries (`url`, `copy_value`, `copy_label`, `meta`, `note`, `detail`), custom links, and pinned markers from `<dataDir>/info.db`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": {
                        "type": "string",
                        "description": "Optional category ID filter."
                    },
                    "query": {
                        "type": "string",
                        "description": "Optional keyword filter across title, description, URL, copy_value, meta, note, detail, and tags."
                    },
                    "pinned_only": {
                        "type": "boolean",
                        "description": "When true, return only pinned entries."
                    }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "info_list_boards",
            "title": "List indexed contest boards",
            "description": "Read-only search over indexed contest scoreboards in `<dataDir>/info.db` (title, year, browse group and short name, problem count, local cache status). Never performs network requests.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source_id": {
                        "type": "string",
                        "description": "Optional board source ID filter."
                    },
                    "query": {
                        "type": "string",
                        "description": "Optional keyword filter across contest title and ID."
                    },
                    "year": {
                        "type": "integer",
                        "description": "Optional contest year filter (e.g. 2025)."
                    },
                    "group": {
                        "type": "string",
                        "description": "Optional top-level group filter, case-insensitive (e.g. `ICPC`, `CCPC`, `省赛`), as provided by the board source."
                    },
                    "cached_only": {
                        "type": "boolean",
                        "description": "When true, return only contests whose full standings payload is cached locally."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "Maximum number of contests to return (default 20, max 100)."
                    }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "info_get_board_summary",
            "title": "Get contest board summary",
            "description": "Read-only offline summary of a locally cached contest scoreboard: medal cutoff lines (gold/silver/bronze), per-problem solve statistics and first bloods, and top or filtered team/organization rankings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "contest_id": {
                        "type": "string",
                        "description": "Indexed contest ID (`<source_id>::<contest_key>`)."
                    },
                    "team_query": {
                        "type": "string",
                        "description": "Optional substring filter on team name."
                    },
                    "org_query": {
                        "type": "string",
                        "description": "Optional substring filter on organization/school."
                    },
                    "group_filter": {
                        "type": "string",
                        "description": "Optional group ID filter (e.g. `official`, `unofficial`, `girl`)."
                    },
                    "rule_set": {
                        "type": "string",
                        "enum": ["original", "icpc", "ccpc2026"],
                        "description": "Optional scoring ruleset override (default `original`)."
                    },
                    "cutoff_minutes": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Optional cutoff time in minutes from contest start."
                    },
                    "apply_freeze": {
                        "type": "boolean",
                        "description": "When true, apply contest freeze window."
                    },
                    "top_n": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 50,
                        "description": "Maximum number of matched team rows to include (default 10, max 50)."
                    }
                },
                "required": ["contest_id"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "info_list_vp_sessions",
            "title": "List local VP sessions",
            "description": "Read-only list of local Virtual Participation (VP) history from `<dataDir>/info.db`, including contest title, team name, final rank/medal, solved count, penalty, and post-contest Markdown review notes.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "contest_id": {
                        "type": "string",
                        "description": "Optional contest ID filter."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "Maximum number of VP sessions to return (default 20, max 100)."
                    }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "info_get_vp_detail",
            "title": "Get VP session review detail",
            "description": "Read-only post-contest review aggregate for one local Virtual Participation (VP) session: session metadata, chronological submission runs, per-problem WA counts and penalty breakdown, stuck intervals between ACs, field solve rates, medal-line gaps (gold/silver/bronze), and upsolve recommendations.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "session_id": {
                        "type": "string",
                        "description": "Local VP session ID (from `info_list_vp_sessions` or `get_practice_view`)."
                    },
                    "group_filter": {
                        "type": "string",
                        "description": "Optional board group filter for standings (e.g. `official`, `unofficial`, `girl`)."
                    }
                },
                "required": ["session_id"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "wiki_search",
            "title": "Search offline algorithm wiki",
            "description": "Read-only 3-layer hybrid Chinese FTS5 search over mounted offline algorithm wiki packs (OI-wiki, CP-Algorithms, personal notes). Returns lightweight metadata and <=180-char excerpts only (never full document text); follow up with `wiki_get_toc` and `wiki_get_section`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Search query (supports 1–2 char CJK, >=3 char trigram, and contest aliases like DP/SAM/BIT)."
                    },
                    "pack_id": {
                        "type": "string",
                        "description": "Optional wiki pack ID filter."
                    },
                    "skill_node_id": {
                        "type": "string",
                        "description": "Optional skill tree node ID filter (e.g. `segtree`)."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 50,
                        "description": "Maximum number of search hits to return (default 8, max 50)."
                    }
                },
                "required": ["query"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "wiki_get_toc",
            "title": "Get offline wiki document outline",
            "description": "Read-only lookup of a single offline wiki document's title, CC BY-SA TASL attribution, linked skill nodes, personal note summaries, and H2/H3 section outline (with per-section token estimates and code languages).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "doc_uid": {
                        "type": "string",
                        "description": "Logical wiki document UID (from `wiki_search` or `wiki_resolve_skill`)."
                    }
                },
                "required": ["doc_uid"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "wiki_get_section",
            "title": "Get offline wiki section body",
            "description": "Read-only fetch of one H2/H3 (or `intro`) section from an offline wiki document, optionally prepending the H1 intro, filtering code blocks by language (`cpp`, `python`, or `none`), and enforcing a strict character cap.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "doc_uid": {
                        "type": "string",
                        "description": "Logical wiki document UID."
                    },
                    "section_id": {
                        "type": "string",
                        "description": "Section ID from `wiki_get_toc` or `wiki_search` (e.g. `intro` or a heading anchor)."
                    },
                    "include_intro": {
                        "type": "boolean",
                        "description": "When true (default), include the parent H1 intro chunk for symbol definitions."
                    },
                    "code_lang": {
                        "type": "string",
                        "description": "Optional code language filter (e.g. `cpp`, `python`, or `none` to strip code blocks)."
                    },
                    "max_chars": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "Optional character cap to keep section output within token budget."
                    }
                },
                "required": ["doc_uid", "section_id"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "wiki_resolve_skill",
            "title": "Resolve skill node to wiki docs, notes, and snippets",
            "description": "Read-only one-stop lookup from a skill tree node ID (`skill_node_id`) returning linked offline wiki document outlines, personal notes, and matching local workspace `snippets/` paths.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "skill_node_id": {
                        "type": "string",
                        "description": "Skill tree node ID (e.g. `segtree`, `max-flow`)."
                    }
                },
                "required": ["skill_node_id"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        }
    ])
}
