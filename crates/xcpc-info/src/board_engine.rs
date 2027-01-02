use std::cmp::Reverse;
use std::collections::HashMap;

use crate::board_model::{
    BoardContestData, BoardMedal, BoardMedalLine, BoardMedalLines, BoardProblemCell,
    BoardProblemCellStatus, BoardProblemStat, BoardRow, BoardRuleSet, BoardRunStatus,
    BoardStandings, TeamTimelineEntry, UpsolveRecommendation, VirtualMedalDelta, VpRun,
    default_problem_label,
};

/// Virtual team sentinel ID used in recomputed standings.
pub const VIRTUAL_TEAM_ID: &str = "__vp_virtual__";

/// Parameters controlling in-memory standings recomputation.
#[derive(Debug, Clone, Default)]
pub struct StandingsOptions<'a> {
    /// Cutoff timestamp in seconds from contest start (`None` = full `duration_seconds`).
    pub cutoff_seconds: Option<u64>,
    /// Whether to freeze non-virtual submissions in the final `frozen_seconds`.
    pub apply_freeze: bool,
    /// Scoring / tie-break ruleset (`Original`, `Icpc`, `Ccpc2026`).
    pub rule_set: BoardRuleSet,
    /// Optional team group filter (e.g. `"official"`, `"girl"`). Applied before ranking.
    pub group_filter: Option<&'a str>,
    /// Optional case-insensitive team name filter (display-only; preserves true ranks).
    pub team_query: Option<&'a str>,
    /// Optional case-insensitive organization filter (display-only; preserves true ranks).
    pub org_query: Option<&'a str>,
    /// Optional virtual team `(team_name, vp_runs)` injected into the standings.
    pub virtual_team: Option<(&'a str, &'a [VpRun])>,
}

#[derive(Debug, Clone, Copy, Default)]
struct CellAcc {
    attempts: u32,
    pending_attempts: u32,
    ac_time: Option<u64>,
    frozen: bool,
}

#[derive(Debug, Clone, Copy)]
struct TeamScore {
    team_slot: usize,
    solved: u32,
    penalty_minutes: u64,
    sort_penalty_key: u64,
    last_ac_seconds: u64,
}

/// Computes per-problem on-site solve counts across all real teams within `duration_seconds`,
/// matching `compute_standings(data, &StandingsOptions::default()).problem_stats[i].solved_count`
/// without sorting or computing ranks/medals.
pub fn compute_problem_solved_counts(data: &BoardContestData) -> Vec<usize> {
    let duration = data.meta.duration_seconds;
    let problem_count = data
        .meta
        .problem_count
        .max(data.meta.problem_labels.len())
        .max(
            data.runs
                .iter()
                .map(|r| r.problem_index + 1)
                .max()
                .unwrap_or(0),
        );
    if problem_count == 0 {
        return Vec::new();
    }
    let team_count = data.teams.len();
    let mut team_id_to_slot: HashMap<&str, usize> = HashMap::with_capacity(team_count);
    for (slot, team) in data.teams.iter().enumerate() {
        team_id_to_slot.insert(team.team_id.as_str(), slot);
    }
    let mut solved_cells = vec![false; team_count * problem_count];
    let mut counts = vec![0usize; problem_count];
    for run in &data.runs {
        if run.timestamp_seconds > duration
            || run.problem_index >= problem_count
            || !run.status.is_accepted()
        {
            continue;
        }
        let Some(&slot) = team_id_to_slot.get(run.team_id.as_str()) else {
            continue;
        };
        let cell_idx = slot * problem_count + run.problem_index;
        if !solved_cells[cell_idx] {
            solved_cells[cell_idx] = true;
            counts[run.problem_index] += 1;
        }
    }
    counts
}

fn resolve_freeze(data: &BoardContestData, apply_freeze: bool) -> (u64, bool) {
    let freeze_start = data
        .meta
        .duration_seconds
        .saturating_sub(data.meta.frozen_seconds);
    let freeze_active = apply_freeze && data.meta.frozen_seconds > 0;
    (freeze_start, freeze_active)
}

/// Recompute full contest standings in memory in milliseconds.
///
/// Designed for 500+ teams × 5,000+ runs with flat dense cell storage and zero per-run
/// heap allocations in the hot loop.
pub fn compute_standings(data: &BoardContestData, opts: &StandingsOptions<'_>) -> BoardStandings {
    let duration = data.meta.duration_seconds;
    let cutoff = opts.cutoff_seconds.unwrap_or(duration);
    let (freeze_start, freeze_active) = resolve_freeze(data, opts.apply_freeze);

    let problem_count = data
        .meta
        .problem_count
        .max(data.meta.problem_labels.len())
        .max(
            data.runs
                .iter()
                .map(|r| r.problem_index + 1)
                .max()
                .unwrap_or(0),
        );

    let problem_labels: Vec<String> = (0..problem_count)
        .map(|i| {
            data.meta
                .problem_labels
                .get(i)
                .cloned()
                .unwrap_or_else(|| default_problem_label(i))
        })
        .collect();

    let group_filter = opts
        .group_filter
        .map(str::trim)
        .filter(|g| !g.is_empty() && !g.eq_ignore_ascii_case("all"));

    // Select active real teams according to group_filter.
    let mut active_team_indices: Vec<usize> = Vec::with_capacity(data.teams.len());
    let mut team_id_to_slot: HashMap<&str, usize> = HashMap::with_capacity(data.teams.len() + 1);

    for (orig_idx, team) in data.teams.iter().enumerate() {
        if let Some(gf) = group_filter
            && !team.groups.iter().any(|g| g.eq_ignore_ascii_case(gf))
        {
            continue;
        }
        let slot = active_team_indices.len();
        active_team_indices.push(orig_idx);
        team_id_to_slot.insert(team.team_id.as_str(), slot);
    }

    let real_team_count = active_team_indices.len();
    let virtual_slot = opts.virtual_team.map(|_| real_team_count);
    let total_slots = real_team_count + usize::from(virtual_slot.is_some());

    let mut cells = vec![CellAcc::default(); total_slots * problem_count];

    // Per-problem stats across real teams.
    let mut prob_total_subs = vec![0usize; problem_count];
    let mut first_blood_time: Vec<Option<u64>> = vec![None; problem_count];
    let mut first_blood_slot: Vec<Option<usize>> = vec![None; problem_count];

    // Sort real run indices chronologically while preserving original order for equal timestamps.
    let mut run_order: Vec<usize> = (0..data.runs.len())
        .filter(|&i| data.runs[i].timestamp_seconds <= cutoff)
        .collect();
    if !run_order
        .windows(2)
        .all(|w| data.runs[w[0]].timestamp_seconds <= data.runs[w[1]].timestamp_seconds)
    {
        run_order.sort_by_key(|&i| (data.runs[i].timestamp_seconds, i));
    }

    for run_idx in run_order {
        let run = &data.runs[run_idx];
        if run.problem_index >= problem_count {
            continue;
        }
        let Some(&slot) = team_id_to_slot.get(run.team_id.as_str()) else {
            continue;
        };

        prob_total_subs[run.problem_index] += 1;
        let cell = &mut cells[slot * problem_count + run.problem_index];
        if cell.ac_time.is_some() {
            continue;
        }

        if freeze_active && run.timestamp_seconds >= freeze_start {
            cell.pending_attempts += 1;
            cell.frozen = true;
            continue;
        }

        if run.status.is_accepted() {
            cell.ac_time = Some(run.timestamp_seconds);
            cell.frozen = false;
            let is_fb = match first_blood_time[run.problem_index] {
                None => true,
                Some(best) => run.timestamp_seconds < best,
            };
            if is_fb {
                first_blood_time[run.problem_index] = Some(run.timestamp_seconds);
                first_blood_slot[run.problem_index] = Some(slot);
            }
        } else if run.status.is_pending() {
            cell.pending_attempts += 1;
        } else if run.status.counts_as_penalty() {
            cell.attempts += 1;
        }
    }

    // Apply virtual team runs (virtual team always sees its own verdicts immediately).
    if let (Some(vslot), Some((_, vruns))) = (virtual_slot, opts.virtual_team) {
        let mut vorder: Vec<usize> = (0..vruns.len())
            .filter(|&i| vruns[i].timestamp_seconds <= cutoff)
            .collect();
        vorder.sort_by_key(|&i| (vruns[i].timestamp_seconds, i));

        for idx in vorder {
            let run = &vruns[idx];
            if run.problem_index >= problem_count {
                continue;
            }
            let cell = &mut cells[vslot * problem_count + run.problem_index];
            if cell.ac_time.is_some() {
                continue;
            }
            if run.status.is_accepted() {
                cell.ac_time = Some(run.timestamp_seconds);
                cell.frozen = false;
            } else if run.status.is_pending() {
                cell.pending_attempts += 1;
            } else if run.status.counts_as_penalty() {
                cell.attempts += 1;
            }
        }
    }

    // Compute per-team score summaries according to ruleset.
    let penalty_per_wrong_mins = match opts.rule_set {
        BoardRuleSet::Original => data.meta.penalty_minutes,
        BoardRuleSet::Icpc | BoardRuleSet::Ccpc2026 => 20,
    };

    let compute_score = |slot: usize| -> TeamScore {
        let row_cells = &cells[slot * problem_count..(slot + 1) * problem_count];
        let mut solved = 0u32;
        let mut penalty_minutes = 0u64;
        let mut penalty_seconds = 0u64;
        let mut last_ac_seconds = 0u64;

        for c in row_cells {
            if let Some(ac_sec) = c.ac_time {
                solved += 1;
                if ac_sec > last_ac_seconds {
                    last_ac_seconds = ac_sec;
                }
                match opts.rule_set {
                    BoardRuleSet::Original | BoardRuleSet::Icpc => {
                        penalty_minutes +=
                            (ac_sec / 60) + penalty_per_wrong_mins * u64::from(c.attempts);
                    }
                    BoardRuleSet::Ccpc2026 => {
                        penalty_seconds +=
                            ac_sec + (penalty_per_wrong_mins * 60) * u64::from(c.attempts);
                    }
                }
            }
        }

        let (final_penalty_mins, sort_key) = match opts.rule_set {
            BoardRuleSet::Original | BoardRuleSet::Icpc => (penalty_minutes, penalty_minutes * 60),
            BoardRuleSet::Ccpc2026 => (penalty_seconds / 60, penalty_seconds),
        };

        TeamScore {
            team_slot: slot,
            solved,
            penalty_minutes: final_penalty_mins,
            sort_penalty_key: sort_key,
            last_ac_seconds,
        }
    };

    // Rank real teams first so virtual team never shifts real ranks or medal cutoffs.
    let mut real_scores: Vec<TeamScore> = (0..real_team_count).map(compute_score).collect();

    real_scores.sort_by(|a, b| {
        (
            Reverse(a.solved),
            a.sort_penalty_key,
            a.last_ac_seconds,
            &data.teams[active_team_indices[a.team_slot]].team_id,
        )
            .cmp(&(
                Reverse(b.solved),
                b.sort_penalty_key,
                b.last_ac_seconds,
                &data.teams[active_team_indices[b.team_slot]].team_id,
            ))
    });

    // Assign standard competition ranks:
    // - `real_ranks` (`R#`): overall rank among all active teams
    // - `official_ranks` (`#`): rank among official teams only (`None` for unofficial/star teams)
    // - `school_ranks` (`S#`): unique-organization rank among official teams
    let is_unofficial_team = |groups: &[String]| -> bool {
        let has_unofficial = groups.iter().any(|g| {
            let l = g.trim().to_ascii_lowercase();
            l == "unofficial" || l == "star" || l == "observer" || l == "打星" || l == "打星队伍"
        });
        let has_official = groups.iter().any(|g| {
            let l = g.trim().to_ascii_lowercase();
            l == "official" || l == "正式" || l == "正式队伍"
        });
        has_unofficial && !has_official
    };

    let mut real_ranks: Vec<usize> = vec![0; real_scores.len()];
    let mut official_ranks: Vec<Option<usize>> = vec![None; real_scores.len()];
    let mut school_ranks: Vec<Option<usize>> = vec![None; real_scores.len()];
    let mut team_unofficial: Vec<bool> = vec![false; real_scores.len()];

    let mut official_seen = 0usize;
    let mut last_official_idx: Option<usize> = None;
    let mut last_official_rank = 0usize;
    let mut seen_orgs: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut all_orgs: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut school_rank_counter = 0usize;
    let mut official_teams = 0usize;
    let mut unofficial_teams = 0usize;

    for i in 0..real_scores.len() {
        if i == 0 {
            real_ranks[i] = 1;
        } else {
            let prev = &real_scores[i - 1];
            let curr = &real_scores[i];
            if prev.solved == curr.solved
                && prev.sort_penalty_key == curr.sort_penalty_key
                && prev.last_ac_seconds == curr.last_ac_seconds
            {
                real_ranks[i] = real_ranks[i - 1];
            } else {
                real_ranks[i] = i + 1;
            }
        }

        let team = &data.teams[active_team_indices[real_scores[i].team_slot]];
        if let Some(org) = team
            .organization
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            all_orgs.insert(org.to_string());
        }

        let unoff = is_unofficial_team(&team.groups);
        team_unofficial[i] = unoff;
        if unoff {
            unofficial_teams += 1;
            continue;
        }
        official_teams += 1;
        official_seen += 1;
        let off_rank = if let Some(prev_i) = last_official_idx {
            let prev = &real_scores[prev_i];
            let curr = &real_scores[i];
            if prev.solved == curr.solved
                && prev.sort_penalty_key == curr.sort_penalty_key
                && prev.last_ac_seconds == curr.last_ac_seconds
            {
                last_official_rank
            } else {
                official_seen
            }
        } else {
            1
        };
        official_ranks[i] = Some(off_rank);
        last_official_idx = Some(i);
        last_official_rank = off_rank;

        if let Some(org) = team
            .organization
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && seen_orgs.insert(org.to_string())
        {
            school_rank_counter += 1;
            school_ranks[i] = Some(school_rank_counter);
        }
    }

    // Assign medals & compute medal lines for official teams (falling back to all teams if none marked official).
    let medal_pool_count = if official_teams > 0 {
        official_teams
    } else {
        real_team_count
    };
    let (gold_n, silver_n, bronze_n) = data
        .meta
        .medals
        .as_ref()
        .map(|m| m.resolve_counts(medal_pool_count))
        .unwrap_or((0, 0, 0));
    let has_medals = data.meta.medals.is_some();

    let mut real_medals: Vec<Option<BoardMedal>> = vec![None; real_scores.len()];
    let mut medal_lines = BoardMedalLines::default();

    if has_medals {
        for (i, score) in real_scores.iter().enumerate() {
            let rank = if official_teams > 0 {
                let Some(rank) = official_ranks[i] else {
                    continue;
                };
                rank
            } else {
                real_ranks[i]
            };
            let medal = if score.solved == 0 {
                BoardMedal::Honorable
            } else if rank <= gold_n {
                BoardMedal::Gold
            } else if rank <= gold_n + silver_n {
                BoardMedal::Silver
            } else if rank <= gold_n + silver_n + bronze_n {
                BoardMedal::Bronze
            } else {
                BoardMedal::Honorable
            };
            real_medals[i] = Some(medal);

            let line = BoardMedalLine {
                medal,
                cutoff_rank: rank,
                solved: score.solved,
                penalty_minutes: score.penalty_minutes,
            };
            match medal {
                BoardMedal::Gold => medal_lines.gold = Some(line),
                BoardMedal::Silver => medal_lines.silver = Some(line),
                BoardMedal::Bronze => medal_lines.bronze = Some(line),
                BoardMedal::Honorable => {}
            }
        }
    }

    // Build per-problem statistics across real teams.
    let mut prob_solved = vec![0usize; problem_count];
    let mut prob_attempted = vec![0usize; problem_count];
    for slot in 0..real_team_count {
        let row_cells = &cells[slot * problem_count..(slot + 1) * problem_count];
        for (p, c) in row_cells.iter().enumerate() {
            if c.ac_time.is_some() {
                prob_solved[p] += 1;
                prob_attempted[p] += 1;
            } else if c.attempts > 0 || c.pending_attempts > 0 {
                prob_attempted[p] += 1;
            }
        }
    }

    let problem_stats: Vec<BoardProblemStat> = (0..problem_count)
        .map(|p| {
            let solved_count = prob_solved[p];
            let solve_rate = if real_team_count > 0 {
                solved_count as f64 / real_team_count as f64
            } else {
                0.0
            };
            let fb_team_id = first_blood_slot[p]
                .map(|slot| data.teams[active_team_indices[slot]].team_id.clone());
            BoardProblemStat {
                problem_index: p,
                label: problem_labels[p].clone(),
                solved_count,
                attempted_teams: prob_attempted[p],
                total_submissions: prob_total_subs[p],
                solve_rate,
                first_blood_team_id: fb_team_id,
                first_blood_time_seconds: first_blood_time[p],
            }
        })
        .collect();

    // Helper to build BoardProblemCell vector for a slot.
    let build_cells = |slot: usize, is_virtual: bool| -> Vec<BoardProblemCell> {
        let row_cells = &cells[slot * problem_count..(slot + 1) * problem_count];
        row_cells
            .iter()
            .enumerate()
            .map(|(p, c)| {
                let is_fb = !is_virtual
                    && c.ac_time.is_some()
                    && first_blood_slot[p] == Some(slot)
                    && first_blood_time[p] == c.ac_time;
                let status = if c.ac_time.is_some() {
                    if is_fb {
                        BoardProblemCellStatus::FirstBlood
                    } else {
                        BoardProblemCellStatus::Accepted
                    }
                } else if c.frozen || c.pending_attempts > 0 {
                    BoardProblemCellStatus::Frozen
                } else if c.attempts > 0 {
                    BoardProblemCellStatus::Attempted
                } else {
                    BoardProblemCellStatus::Untried
                };
                BoardProblemCell {
                    problem_index: p,
                    status,
                    attempts: c.attempts,
                    pending_attempts: c.pending_attempts,
                    ac_time_seconds: c.ac_time,
                    ac_time_minutes: c.ac_time.map(|s| s / 60),
                    is_first_blood: is_fb,
                }
            })
            .collect()
    };

    // Compute virtual team row, rank, medal, next medal delta, and upsolve recommendations.
    let mut virtual_row: Option<BoardRow> = None;
    let mut virtual_next_medal: Option<VirtualMedalDelta> = None;
    let mut upsolve_recommendations: Vec<UpsolveRecommendation> = Vec::new();

    if let (Some(vslot), Some((vname, _))) = (virtual_slot, opts.virtual_team) {
        let vscore = compute_score(vslot);
        let vkey = (
            Reverse(vscore.solved),
            vscore.sort_penalty_key,
            vscore.last_ac_seconds,
        );
        // Virtual overall rank = 1 + count of all active real teams strictly ahead of virtual team.
        let ahead_all = real_scores
            .iter()
            .filter(|s| (Reverse(s.solved), s.sort_penalty_key, s.last_ac_seconds) < vkey)
            .count();
        let vrank = ahead_all + 1;

        // Virtual official rank = 1 + count of official teams strictly ahead (falling back to all
        // active teams when no official teams exist).
        let ahead_official = if official_teams > 0 {
            real_scores
                .iter()
                .enumerate()
                .filter(|(i, s)| {
                    !team_unofficial[*i]
                        && (Reverse(s.solved), s.sort_penalty_key, s.last_ac_seconds) < vkey
                })
                .count()
        } else {
            ahead_all
        };
        let vofficial_rank = ahead_official + 1;

        let vmedal = if has_medals {
            if vscore.solved == 0 {
                Some(BoardMedal::Honorable)
            } else if vofficial_rank <= gold_n {
                Some(BoardMedal::Gold)
            } else if vofficial_rank <= gold_n + silver_n {
                Some(BoardMedal::Silver)
            } else if vofficial_rank <= gold_n + silver_n + bronze_n {
                Some(BoardMedal::Bronze)
            } else {
                Some(BoardMedal::Honorable)
            }
        } else {
            None
        };

        // Compute distance to next higher medal line.
        let target_line = match vmedal {
            Some(BoardMedal::Gold) => None,
            Some(BoardMedal::Silver) => medal_lines.gold.as_ref(),
            Some(BoardMedal::Bronze) => medal_lines.silver.as_ref().or(medal_lines.gold.as_ref()),
            Some(BoardMedal::Honorable) | None => medal_lines
                .bronze
                .as_ref()
                .or(medal_lines.silver.as_ref())
                .or(medal_lines.gold.as_ref()),
        };

        if let Some(line) = target_line {
            virtual_next_medal = Some(VirtualMedalDelta {
                target_medal: line.medal,
                solved_gap: line.solved as i32 - vscore.solved as i32,
                penalty_gap_minutes: vscore.penalty_minutes as i64 - line.penalty_minutes as i64,
            });
        }

        let vcells = build_cells(vslot, true);

        // Build upsolve recommendations: unsolved problems sorted by real solve_rate DESC.
        for (p, cell) in vcells.iter().enumerate() {
            if cell.ac_time_seconds.is_none() {
                let stat = &problem_stats[p];
                upsolve_recommendations.push(UpsolveRecommendation {
                    problem_index: p,
                    problem_label: stat.label.clone(),
                    solved_count: stat.solved_count,
                    solve_rate: stat.solve_rate,
                    virtual_attempts: cell.attempts + cell.pending_attempts,
                });
            }
        }
        upsolve_recommendations.sort_by(|a, b| {
            b.solve_rate
                .total_cmp(&a.solve_rate)
                .then_with(|| a.problem_index.cmp(&b.problem_index))
        });

        virtual_row = Some(BoardRow {
            rank: Some(vrank),
            official_rank: Some(vofficial_rank),
            school_rank: None,
            is_unofficial: false,
            team_id: VIRTUAL_TEAM_ID.to_string(),
            team_name: vname.to_string(),
            organization: None,
            groups: vec!["virtual".to_string()],
            is_virtual: true,
            solved: vscore.solved,
            penalty_minutes: vscore.penalty_minutes,
            last_ac_seconds: vscore.last_ac_seconds,
            medal: vmedal,
            cells: vcells,
        });
    }

    // Apply display-only filters (team_query, org_query) to real rows while keeping true ranks.
    let team_needle = opts
        .team_query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);
    let org_needle = opts
        .org_query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let mut rows = Vec::with_capacity(real_scores.len());
    for (i, score) in real_scores.iter().enumerate() {
        let team = &data.teams[active_team_indices[score.team_slot]];
        if let Some(ref tn) = team_needle
            && !team.name.to_lowercase().contains(tn)
            && !team.team_id.to_lowercase().contains(tn)
        {
            continue;
        }
        if let Some(ref on) = org_needle {
            let org_matches = team
                .organization
                .as_deref()
                .is_some_and(|o| o.to_lowercase().contains(on));
            if !org_matches {
                continue;
            }
        }
        rows.push(BoardRow {
            rank: Some(real_ranks[i]),
            official_rank: official_ranks[i],
            school_rank: school_ranks[i],
            is_unofficial: team_unofficial[i],
            team_id: team.team_id.clone(),
            team_name: team.name.clone(),
            organization: team.organization.clone(),
            groups: team.groups.clone(),
            is_virtual: false,
            solved: score.solved,
            penalty_minutes: score.penalty_minutes,
            last_ac_seconds: score.last_ac_seconds,
            medal: real_medals[i],
            cells: build_cells(score.team_slot, false),
        });
    }

    BoardStandings {
        contest_id: data.meta.id.clone(),
        title: data.meta.title.clone(),
        cutoff_seconds: cutoff,
        duration_seconds: duration,
        frozen_seconds: data.meta.frozen_seconds,
        is_frozen: freeze_active,
        rule_set: opts.rule_set,
        total_teams: real_team_count,
        official_teams,
        unofficial_teams,
        organization_count: all_orgs.len(),
        rows,
        virtual_row,
        virtual_next_medal,
        problem_stats,
        medal_lines,
        upsolve_recommendations,
    }
}

/// Extract the chronological submission timeline for a single team (respecting cutoff and freeze).
pub fn team_timeline(
    data: &BoardContestData,
    team_id: &str,
    cutoff_seconds: Option<u64>,
    apply_freeze: bool,
) -> Vec<TeamTimelineEntry> {
    let duration = data.meta.duration_seconds;
    let cutoff = cutoff_seconds.unwrap_or(duration);
    let (freeze_start, freeze_active) = resolve_freeze(data, apply_freeze);

    // Determine first-blood timestamps per problem across all teams up to cutoff.
    let mut fb_by_problem: HashMap<usize, (u64, &str)> = HashMap::new();
    for run in &data.runs {
        if run.timestamp_seconds > cutoff {
            continue;
        }
        if freeze_active && run.timestamp_seconds >= freeze_start {
            continue;
        }
        if run.status.is_accepted() {
            fb_by_problem
                .entry(run.problem_index)
                .and_modify(|entry| {
                    if run.timestamp_seconds < entry.0 {
                        *entry = (run.timestamp_seconds, run.team_id.as_str());
                    }
                })
                .or_insert((run.timestamp_seconds, run.team_id.as_str()));
        }
    }

    let mut entries: Vec<TeamTimelineEntry> = data
        .runs
        .iter()
        .filter(|r| r.team_id == team_id && r.timestamp_seconds <= cutoff)
        .map(|r| {
            let status = if freeze_active && r.timestamp_seconds >= freeze_start {
                BoardRunStatus::Pending
            } else {
                r.status
            };
            let is_fb = status.is_accepted()
                && fb_by_problem
                    .get(&r.problem_index)
                    .is_some_and(|&(t, tid)| t == r.timestamp_seconds && tid == team_id);
            let label = data
                .meta
                .problem_labels
                .get(r.problem_index)
                .cloned()
                .unwrap_or_else(|| default_problem_label(r.problem_index));
            TeamTimelineEntry {
                run_id: r.run_id.clone(),
                problem_index: r.problem_index,
                problem_label: label,
                timestamp_seconds: r.timestamp_seconds,
                status,
                is_first_blood: is_fb,
            }
        })
        .collect();

    entries.sort_by_key(|e| e.timestamp_seconds);
    entries
}
