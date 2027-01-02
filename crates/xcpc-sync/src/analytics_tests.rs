use std::time::Instant;

use tempfile::TempDir;
use xcpc_domain::{Difficulty, ProblemSource, TrainingLogEntry, TrainingLogStatus, TrainingStatus};
use xcpc_plugin::{
    OjAccountSync, OjContest, OjRatingChange, OjSubmission, OjSummarySync, PluginManager,
};
use xcpc_storage::{CreateProblemOptions, Workspace, init_workspace};

use crate::analytics::ymd_to_unix_secs;
use crate::{
    ContestsQuery, IngestProblemRequest, ManualLogRequest, SubmissionsQuery, SyncConfig, SyncDb,
    SyncError, TimeWindow, TrainingDashboardQuery, compute_training_dashboard, ingest_problem,
    log_training_record, query_contests, query_submissions,
};

#[allow(clippy::too_many_arguments)]
fn make_sub(
    platform: &str,
    id: &str,
    key: &str,
    title: &str,
    rating: Option<i64>,
    tags: &[&str],
    verdict: &str,
    submitted_at: i64,
) -> OjSubmission {
    OjSubmission {
        submission_id: id.to_string(),
        handle: "alice".to_string(),
        contest_id: Some("1000".to_string()),
        problem_index: Some("A".to_string()),
        problem_key: key.to_string(),
        problem_title: title.to_string(),
        problem_url: Some(format!("https://{platform}.example/p/{key}")),
        raw_rating: rating.map(|r| r as f64),
        normalized_rating: rating,
        tags: tags.iter().map(|s| (*s).to_string()).collect(),
        verdict: verdict.to_string(),
        language: Some("C++20".to_string()),
        submitted_at,
    }
}

#[test]
fn time_window_serde_and_from_str() {
    for (raw, expected) in [
        ("30d", TimeWindow::Days30),
        ("90d", TimeWindow::Days90),
        ("year", TimeWindow::Year),
        ("all", TimeWindow::All),
    ] {
        let parsed: TimeWindow = raw.parse().unwrap();
        assert_eq!(parsed, expected);
        assert_eq!(parsed.to_string(), raw);
        let json = serde_json::to_string(&parsed).unwrap();
        assert_eq!(json, format!("\"{raw}\""));
        let back: TimeWindow = serde_json::from_str(&json).unwrap();
        assert_eq!(back, expected);
    }
    assert!("7d".parse::<TimeWindow>().is_err());
}

#[test]
fn dashboard_analytics_kpis_windows_heatmap_streaks_trend_buckets_tags_and_backlog() {
    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();

    // Create 3 workspace problems:
    // - p-ac: linked to CF 1999A (AC in DB -> derived Ac)
    // - p-attempted: linked to CF 1999C (WA only in DB -> derived Attempted)
    // - p-todo: no submissions, manually logged Todo
    ws.create_problem_with_options(
        "p-ac",
        "Solved Problem",
        &CreateProblemOptions {
            sources: vec![ProblemSource {
                platform: "codeforces".into(),
                id: "1999A".into(),
                url: None,
                difficulty: None,
            }],
            tags: vec!["math".into()],
            difficulty: Some(Difficulty::Easy),
        },
    )
    .unwrap();
    ws.create_problem_with_options(
        "p-attempted",
        "Unsolved Attempted Problem",
        &CreateProblemOptions {
            sources: vec![ProblemSource {
                platform: "codeforces".into(),
                id: "1999C".into(),
                url: None,
                difficulty: None,
            }],
            tags: vec!["dp".into()],
            difficulty: Some(Difficulty::Hard),
        },
    )
    .unwrap();
    ws.create_problem_with_options(
        "p-todo",
        "Todo Problem",
        &CreateProblemOptions {
            sources: vec![],
            tags: vec!["graphs".into()],
            difficulty: Some(Difficulty::Hard),
        },
    )
    .unwrap();
    // Self-ratings (Phase 11E); 1999A falls back to its library problem `p-ac` (Easy).
    ws.set_training_difficulty(&["codeforces:1999B".into()], Some(Difficulty::Hard))
        .unwrap();
    ws.set_training_difficulty(&["codeforces:1999D".into()], Some(Difficulty::Medium))
        .unwrap();
    ws.set_training_difficulty(
        &["codeforces:1999E".into(), "codeforces:1999F".into()],
        Some(Difficulty::VeryHard),
    )
    .unwrap();
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-11-24T00:00:00Z",
        Some("p-todo".into()),
        None,
        TrainingLogStatus::Todo,
    ))
    .unwrap();

    let mut db = SyncDb::open_in_memory().unwrap();
    let now = ymd_to_unix_secs(2026, 11, 24) + 12 * 3600; // 2026-11-24T12:00:00Z

    // Accounts + rating history + summary-only platform
    db.upsert_account(
        "codeforces",
        &OjAccountSync {
            handle: "alice".into(),
            rating: Some(2050),
            max_rating: Some(2120),
            rank: Some("candidate master".into()),
            rating_history: vec![
                OjRatingChange {
                    contest_id: "1900".into(),
                    contest_name: "CF Round 900".into(),
                    rating_before: 1950,
                    rating_after: 2000,
                    rank: Some(150),
                    at: ymd_to_unix_secs(2026, 10, 1),
                },
                OjRatingChange {
                    contest_id: "1999".into(),
                    contest_name: "CF Round 964".into(),
                    rating_before: 2000,
                    rating_after: 2050,
                    rank: Some(90),
                    at: ymd_to_unix_secs(2026, 11, 10),
                },
            ],
        },
        "2026-11-24T10:00:00Z",
    )
    .unwrap();

    db.upsert_summary(
        "luogu",
        &OjSummarySync {
            handle: "alice_lg".into(),
            solved_count: 10,
            submission_count: Some(25),
            solved_problem_keys: vec!["P1001".into()],
            rating: Some(1800),
            max_rating: None,
            rank: None,
        },
        "2026-11-24T10:00:00Z",
    )
    .unwrap();

    // Submissions:
    // Current streak: Nov 22, Nov 23, Nov 24 (3 days)
    // Earlier longest streak: Jan 1, Jan 2, Jan 3, Jan 4, Jan 5 in 2025 (5 days)
    let cf_subs = vec![
        // Today (Nov 24): 1999A AC twice (deduplicated -> 1 AC, 2 subs), 1999B AC (rating 2000)
        make_sub(
            "codeforces",
            "s1",
            "1999A",
            "A+B",
            Some(1100),
            &["math", "dp"],
            "AC",
            ymd_to_unix_secs(2026, 11, 24) + 3600,
        ),
        make_sub(
            "codeforces",
            "s2",
            "1999A",
            "A+B",
            Some(1100),
            &["math", "dp"],
            "OK",
            ymd_to_unix_secs(2026, 11, 24) + 7200,
        ),
        make_sub(
            "codeforces",
            "s3",
            "1999B",
            "Hard DP",
            Some(2000),
            &["dp", "trees"],
            "AC",
            ymd_to_unix_secs(2026, 11, 24) + 9000,
        ),
        // Yesterday (Nov 23): 1999C WA (unsolved), 1999D AC (rating 1600)
        make_sub(
            "codeforces",
            "s4",
            "1999C",
            "Unsolved",
            Some(1900),
            &["dp"],
            "WA",
            ymd_to_unix_secs(2026, 11, 23) + 3600,
        ),
        make_sub(
            "codeforces",
            "s5",
            "1999D",
            "Greedy",
            Some(1600),
            &["greedy"],
            "AC",
            ymd_to_unix_secs(2026, 11, 23) + 7200,
        ),
        // 2 days ago (Nov 22): 1999E AC (rating 2400)
        make_sub(
            "codeforces",
            "s6",
            "1999E",
            "Graphs",
            Some(2400),
            &["graphs", "dp"],
            "AC",
            ymd_to_unix_secs(2026, 11, 22) + 3600,
        ),
        // 20 days ago (Nov 4): 1999F AC (rating 2700)
        make_sub(
            "codeforces",
            "s7",
            "1999F",
            "Super Hard",
            Some(2700),
            &["dp"],
            "AC",
            ymd_to_unix_secs(2026, 11, 4) + 3600,
        ),
        // 60 days ago (Sep 25): 1999G AC (rating 1400) -> inside 90d & year, outside 30d
        make_sub(
            "codeforces",
            "s8",
            "1999G",
            "Mid",
            Some(1400),
            &["math"],
            "AC",
            ymd_to_unix_secs(2026, 9, 25) + 3600,
        ),
        // Previous year 2025 (5-day streak Jan 1..=5)
        make_sub(
            "codeforces",
            "s9",
            "1800A",
            "Old1",
            Some(1200),
            &["math"],
            "AC",
            ymd_to_unix_secs(2025, 1, 1) + 100,
        ),
        make_sub(
            "codeforces",
            "s10",
            "1800B",
            "Old2",
            Some(1300),
            &["math"],
            "AC",
            ymd_to_unix_secs(2025, 1, 2) + 100,
        ),
        make_sub(
            "codeforces",
            "s11",
            "1800C",
            "Old3",
            Some(1500),
            &["math"],
            "AC",
            ymd_to_unix_secs(2025, 1, 3) + 100,
        ),
        make_sub(
            "codeforces",
            "s12",
            "1800D",
            "Old4",
            Some(1800),
            &["math"],
            "AC",
            ymd_to_unix_secs(2025, 1, 4) + 100,
        ),
        make_sub(
            "codeforces",
            "s13",
            "1800E",
            "Old5",
            Some(2200),
            &["math"],
            "AC",
            ymd_to_unix_secs(2025, 1, 5) + 100,
        ),
    ];
    db.upsert_submissions("codeforces", &cf_subs, "2026-11-24T10:00:00Z")
        .unwrap();

    let mut cfg = SyncConfig::default();
    cfg.set_handle("codeforces", "alice");
    cfg.last_synced_at = Some("2026-11-24T10:00:00Z".into());

    // Query with 30d window and tag_min_difficulty = Hard
    let dash30 = compute_training_dashboard(
        &db,
        &cfg,
        Some(&ws),
        &TrainingDashboardQuery {
            window: TimeWindow::Days30,
            heatmap_year: None,
            tag_min_difficulty: Some(Difficulty::Hard),
            platform: None,
            now_unix: Some(now),
        },
    )
    .unwrap();

    assert_eq!(dash30.window, TimeWindow::Days30);
    assert_eq!(
        dash30.last_synced_at.as_deref(),
        Some("2026-11-24T10:00:00Z")
    );
    assert_eq!(dash30.accounts.len(), 2);
    let cf_acc = dash30
        .accounts
        .iter()
        .find(|a| a.platform == "codeforces")
        .unwrap();
    assert_eq!(cf_acc.rating, Some(2050));
    assert_eq!(cf_acc.solved_count, 11); // 11 distinct CF AC problems across all time
    assert_eq!(cf_acc.submission_count, 13);
    let lg_acc = dash30
        .accounts
        .iter()
        .find(|a| a.platform == "luogu")
        .unwrap();
    assert_eq!(lg_acc.solved_count, 10);
    assert_eq!(lg_acc.submission_count, 25);

    // KPI checks
    assert_eq!(dash30.kpi.today_ac, 2); // 1999A, 1999B
    assert_eq!(dash30.kpi.today_submissions, 3);
    assert_eq!(dash30.kpi.week_ac, 4); // 1999A, 1999B, 1999D, 1999E
    assert_eq!(dash30.kpi.week_submissions, 6);
    assert_eq!(dash30.kpi.month_ac, 5); // + 1999F
    assert_eq!(dash30.kpi.month_submissions, 7);
    assert_eq!(dash30.kpi.window_ac, 5);
    assert_eq!(dash30.kpi.window_submissions, 7);
    assert_eq!(dash30.kpi.total_ac, 21); // 11 CF + 10 Luogu
    assert_eq!(dash30.kpi.total_submissions, 38); // 13 CF + 25 Luogu
    assert_eq!(dash30.kpi.streak_days, 3);
    assert_eq!(dash30.kpi.longest_streak_days, 5);
    assert_eq!(dash30.kpi.unsolved_attempted_count, 1); // 1999C
    assert_eq!(dash30.kpi.library_todo_count, 1); // p-todo
    assert_eq!(dash30.kpi.library_attempted_count, 1); // p-attempted

    // Available years descending
    assert_eq!(dash30.available_years, vec![2026, 2025]);
    assert_eq!(dash30.heatmap_year, 2026);
    let nov24 = dash30
        .heatmap
        .iter()
        .find(|c| c.date == "2026-11-24")
        .expect("Nov 24 cell");
    assert_eq!(nov24.ac_count, 2);
    assert_eq!(nov24.submission_count, 3);
    assert_eq!(nov24.top_difficulty, Some(Difficulty::Hard));
    assert_eq!(nov24.top_problem_key.as_deref(), Some("1999B"));

    // Rating series (Phase 8F-Refine R-2): full history regardless of the time window.
    assert_eq!(dash30.rating_series.len(), 1);
    assert_eq!(dash30.rating_series[0].points.len(), 2);
    assert_eq!(dash30.rating_series[0].points[1].delta, Some(50));

    // Self-rated difficulty of the 30d window ACs: 1999A (Easy via library), 1999B (Hard),
    // 1999D (Medium), 1999E and 1999F (Very hard).
    assert_eq!(dash30.difficulty_distribution.levels, [0, 1, 1, 1, 2]);
    assert_eq!(dash30.difficulty_distribution.unrated, 0);

    // Tag distribution with tag_min_difficulty = Hard in the 30d window:
    // 1999B (dp, trees), 1999E (graphs, dp), 1999F (dp).
    assert_eq!(dash30.tag_distribution[0].tag, "dp");
    assert_eq!(dash30.tag_distribution[0].ac_count, 3);
    assert!(
        dash30
            .tag_distribution
            .iter()
            .all(|t| t.tag != "math" && t.tag != "greedy")
    );

    // Unsolved problems + library_problem_id
    assert_eq!(dash30.unsolved_problems.len(), 1);
    assert_eq!(dash30.unsolved_problems[0].problem_key, "1999C");
    assert_eq!(
        dash30.unsolved_problems[0].library_problem_id.as_deref(),
        Some("p-attempted")
    );

    // Workspace backlog
    assert_eq!(dash30.workspace_backlog.len(), 2);
    assert_eq!(dash30.workspace_backlog[0].problem_id, "p-attempted");
    assert_eq!(
        dash30.workspace_backlog[0].status,
        TrainingStatus::Attempted
    );
    assert_eq!(dash30.workspace_backlog[1].problem_id, "p-todo");
    assert_eq!(dash30.workspace_backlog[1].status, TrainingStatus::Todo);

    // Query with Year window + heatmap_year = 2025
    let dash_year = compute_training_dashboard(
        &db,
        &cfg,
        None,
        &TrainingDashboardQuery {
            window: TimeWindow::Year,
            heatmap_year: Some(2025),
            tag_min_difficulty: None,
            platform: None,
            now_unix: Some(now),
        },
    )
    .unwrap();
    assert_eq!(dash_year.heatmap_year, 2025);
    assert_eq!(dash_year.heatmap.len(), 5);
    assert_eq!(dash_year.kpi.window_ac, 6); // 5 from Nov + 1 from Sep 2026
    // No workspace: nothing is self-rated.
    assert_eq!(dash_year.difficulty_distribution.unrated, 6);
}

#[test]
fn contests_calendar_status_and_filtering() {
    let mut db = SyncDb::open_in_memory().unwrap();
    let now = 1_800_000_000i64;

    db.upsert_contests(
        "codeforces",
        &[
            OjContest {
                contest_id: "1".into(),
                name: "Finished CF".into(),
                start_time: now - 10_000,
                duration_sec: 7_200,
                format: None,
                url: Some("https://codeforces.com/contest/1".into()),
            },
            OjContest {
                contest_id: "2".into(),
                name: "Running CF".into(),
                start_time: now - 1_800,
                duration_sec: 7_200,
                format: None,
                url: Some("https://codeforces.com/contest/2".into()),
            },
            OjContest {
                contest_id: "3".into(),
                name: "Upcoming CF".into(),
                start_time: now + 3_600,
                duration_sec: 7_200,
                format: None,
                url: Some("https://codeforces.com/contest/3".into()),
            },
        ],
        "2026-11-24T00:00:00Z",
    )
    .unwrap();
    db.upsert_contests(
        "atcoder",
        &[OjContest {
            contest_id: "abc400".into(),
            name: "ABC 400".into(),
            start_time: now + 1_800,
            duration_sec: 6_000,
            format: None,
            url: Some("https://atcoder.jp/contests/abc400".into()),
        }],
        "2026-11-24T00:00:00Z",
    )
    .unwrap();

    // Default excludes finished
    let active = query_contests(
        &db,
        &ContestsQuery {
            platform: None,
            include_finished: false,
            now_unix: Some(now),
        },
    )
    .unwrap();
    assert_eq!(active.len(), 3);
    assert_eq!(active[0].contest_id, "2");
    assert_eq!(active[0].status, "running");
    assert_eq!(active[0].end_time, now - 1_800 + 7_200);
    assert_eq!(active[1].contest_id, "abc400");
    assert_eq!(active[1].status, "upcoming");
    assert_eq!(active[2].contest_id, "3");
    assert_eq!(active[2].status, "upcoming");

    // Include finished + platform filter
    let cf_all = query_contests(
        &db,
        &ContestsQuery {
            platform: Some("CodeForces".into()),
            include_finished: true,
            now_unix: Some(now),
        },
    )
    .unwrap();
    assert_eq!(cf_all.len(), 3);
    assert_eq!(cf_all[0].status, "finished");
    assert_eq!(cf_all[1].status, "running");
    assert_eq!(cf_all[2].status, "upcoming");
}

#[test]
fn submissions_query_by_problem_dedup_unsolved_filters_and_library_link() {
    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();
    ws.create_problem_with_options(
        "cf-1999a",
        "A+B Again?",
        &CreateProblemOptions {
            sources: vec![ProblemSource {
                platform: "codeforces".into(),
                id: "1999A".into(),
                url: None,
                difficulty: None,
            }],
            tags: vec![],
            difficulty: Some(Difficulty::VeryEasy),
        },
    )
    .unwrap();

    let mut db = SyncDb::open_in_memory().unwrap();
    db.upsert_submissions(
        "codeforces",
        &[
            make_sub(
                "codeforces",
                "1",
                "1999A",
                "A+B Again?",
                Some(800),
                &["math"],
                "WA",
                1_000,
            ),
            make_sub(
                "codeforces",
                "2",
                "1999A",
                "A+B Again?",
                Some(800),
                &["math"],
                "AC",
                2_000,
            ),
            make_sub(
                "codeforces",
                "3",
                "1999B",
                "Tree DP",
                Some(1900),
                &["dp", "trees"],
                "WA",
                3_000,
            ),
            make_sub(
                "codeforces",
                "4",
                "1999B",
                "Tree DP",
                Some(1900),
                &["dp", "trees"],
                "TLE",
                4_000,
            ),
        ],
        "2026-11-24T00:00:00Z",
    )
    .unwrap();
    db.upsert_submissions(
        "atcoder",
        &[make_sub(
            "atcoder",
            "5",
            "abc350_c",
            "Sort",
            Some(1200),
            &["greedy"],
            "AC",
            5_000,
        )],
        "2026-11-24T00:00:00Z",
    )
    .unwrap();

    // By problem deduplication
    let by_prob = query_submissions(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(by_prob.total, 3);
    assert_eq!(by_prob.items[0].problem_key, "abc350_c");
    assert!(by_prob.items[0].solved);
    assert_eq!(by_prob.items[0].attempt_count, 1);

    assert_eq!(by_prob.items[1].problem_key, "1999B");
    assert!(!by_prob.items[1].solved);
    assert_eq!(by_prob.items[1].attempt_count, 2);
    assert_eq!(by_prob.items[1].verdict, "TLE"); // latest non-AC

    assert_eq!(by_prob.items[2].problem_key, "1999A");
    assert!(by_prob.items[2].solved);
    assert_eq!(by_prob.items[2].attempt_count, 2);
    assert_eq!(by_prob.items[2].verdict, "AC");
    assert_eq!(
        by_prob.items[2].library_problem_id.as_deref(),
        Some("cf-1999a")
    );

    // Unsolved only + search + self-rated difficulty range + tag
    ws.set_training_difficulty(&["codeforces:1999b".into()], Some(Difficulty::Hard))
        .unwrap();
    let unsolved = query_submissions(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: true,
            unsolved_only: true,
            min_difficulty: Some(Difficulty::Hard),
            max_difficulty: Some(Difficulty::Hard),
            tag: Some("TREES".into()),
            search: Some("tree".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(unsolved.total, 1);
    assert_eq!(unsolved.items[0].problem_key, "1999B");

    // Raw mode pagination
    let paged = query_submissions(
        &db,
        None,
        &SubmissionsQuery {
            by_problem: false,
            offset: Some(1),
            limit: Some(2),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(paged.total, 5);
    assert_eq!(paged.offset, 1);
    assert_eq!(paged.limit, 2);
    assert_eq!(paged.items.len(), 2);
}

#[test]
fn ingest_problem_url_cache_dedup_slug_collision_initial_status_and_readonly() {
    let data_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();

    // Seed oj_sync.db with CF 1999A and 1999B
    {
        let mut db = SyncDb::open(data_dir.path()).unwrap();
        db.upsert_submissions(
            "codeforces",
            &[
                make_sub(
                    "codeforces",
                    "10",
                    "1999A",
                    "A+B Again?",
                    Some(800),
                    &["math", "implementation"],
                    "AC",
                    1_722_961_000,
                ),
                make_sub(
                    "codeforces",
                    "11",
                    "1999B",
                    "Card Game",
                    Some(1000),
                    &["greedy"],
                    "WA",
                    1_722_962_000,
                ),
            ],
            "2026-11-24T00:00:00Z",
        )
        .unwrap();
    }

    let pm = PluginManager::new(data_dir.path());

    // 1. Ingest CF 1999A by URL with initial_status = Todo
    let res1 = ingest_problem(
        &ws,
        data_dir.path(),
        Some(&pm),
        &IngestProblemRequest {
            url: Some("https://codeforces.com/problemset/problem/1999/A".into()),
            initial_status: Some(TrainingLogStatus::Todo),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(res1.created);
    assert_eq!(res1.problem_id, "cf-1999a");
    assert_eq!(res1.title, "A+B Again?");
    // The native rating is kept on the source only; the difficulty is left to the user.
    assert_eq!(res1.difficulty, None);
    assert_eq!(
        res1.source.as_ref().and_then(|s| s.difficulty.as_deref()),
        Some("800")
    );
    assert_eq!(res1.tags, vec!["math", "implementation"]);
    assert_eq!(
        res1.source
            .as_ref()
            .map(|s| (s.platform.as_str(), s.id.as_str())),
        Some(("codeforces", "1999A"))
    );

    // Verify training status is NOT in problem.toml, only in training/logs.jsonl
    let problem_toml = ws.read_text("problems/cf-1999a/problem.toml").unwrap();
    assert!(!problem_toml.contains("todo"));
    assert!(!problem_toml.contains("status"));
    let logs = ws.read_training_logs().unwrap();
    assert_eq!(logs.len(), 1);
    assert_eq!(logs[0].status, TrainingLogStatus::Todo);

    // 2. Deduplicate when ingesting same problem by (platform, problem_key)
    let res2 = ingest_problem(
        &ws,
        data_dir.path(),
        Some(&pm),
        &IngestProblemRequest {
            platform: Some("CodeForces".into()),
            problem_key: Some("1999a".into()),
            initial_status: Some(TrainingLogStatus::Ac),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!res2.created);
    assert_eq!(res2.problem_id, "cf-1999a");
    let logs2 = ws.read_training_logs().unwrap();
    assert_eq!(logs2.len(), 2);
    assert_eq!(logs2[1].status, TrainingLogStatus::Ac);

    // 3. Slug collision: pre-create an unrelated problem at `cf-1999b`, then ingest CF 1999B -> `cf-1999b-2`
    ws.create_problem_with_options("cf-1999b", "Unrelated", &CreateProblemOptions::default())
        .unwrap();
    let res3 = ingest_problem(
        &ws,
        data_dir.path(),
        Some(&pm),
        &IngestProblemRequest {
            platform: Some("codeforces".into()),
            problem_key: Some("1999B".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(res3.created);
    assert_eq!(res3.problem_id, "cf-1999b-2");
    assert_eq!(res3.title, "Card Game");
    assert_eq!(res3.difficulty, None);

    // 4. Read-only workspace must reject ingest_problem
    let ro_ws = Workspace::open(ws_dir.path(), true).unwrap();
    let err = ingest_problem(
        &ro_ws,
        data_dir.path(),
        Some(&pm),
        &IngestProblemRequest {
            platform: Some("codeforces".into()),
            problem_key: Some("1999C".into()),
            title: Some("Should Fail".into()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(
        err,
        SyncError::Storage(xcpc_storage::Error::ReadOnly)
    ));
}

#[test]
fn dashboard_and_submissions_performance_with_3000_submissions() {
    let mut db = SyncDb::open_in_memory().unwrap();
    let now = ymd_to_unix_secs(2026, 11, 24) + 12 * 3600;

    let mut subs = Vec::with_capacity(3000);
    let tag_pool = [
        "dp",
        "greedy",
        "math",
        "graphs",
        "data structures",
        "strings",
    ];
    for i in 0..3000i64 {
        let problem_num = i / 2; // 1500 distinct problems, 2 submissions each
        let is_ac = i % 2 == 1 || (problem_num % 5 != 0); // 10% unsolved (when problem_num % 5 == 0 and i % 2 == 0? let's make every 10th problem unsolved)
        let verdict = if problem_num % 10 == 0 {
            "WA"
        } else if is_ac {
            "AC"
        } else {
            "WA"
        };
        let rating = 800 + (problem_num % 22) * 100; // 800..=2900
        let submitted_at = now - (i * 10_000); // spans ~347 days
        subs.push(make_sub(
            "codeforces",
            &format!("sub-{i}"),
            &format!("P{problem_num}"),
            &format!("Problem {problem_num}"),
            Some(rating),
            &[
                tag_pool[(problem_num as usize) % tag_pool.len()],
                tag_pool[((problem_num as usize) + 1) % tag_pool.len()],
            ],
            verdict,
            submitted_at,
        ));
    }
    db.upsert_submissions("codeforces", &subs, "2026-11-24T00:00:00Z")
        .unwrap();

    let start = Instant::now();
    let dash = compute_training_dashboard(
        &db,
        &SyncConfig::default(),
        None,
        &TrainingDashboardQuery {
            window: TimeWindow::All,
            heatmap_year: Some(2026),
            tag_min_difficulty: Some(Difficulty::Medium),
            platform: None,
            now_unix: Some(now),
        },
    )
    .unwrap();
    let page = query_submissions(
        &db,
        None,
        &SubmissionsQuery {
            by_problem: true,
            unsolved_only: true,
            limit: Some(50),
            ..Default::default()
        },
    )
    .unwrap();
    let elapsed = start.elapsed();

    assert_eq!(dash.kpi.total_submissions, 3000);
    assert_eq!(dash.kpi.total_ac, 1350); // 1500 problems - 150 unsolved (every 10th)
    assert_eq!(dash.kpi.unsolved_attempted_count, 150);
    assert_eq!(dash.unsolved_problems.len(), 50); // capped at 50
    assert_eq!(page.total, 150);
    assert_eq!(page.items.len(), 50);
    assert!(
        elapsed.as_secs_f64() < 2.0,
        "3000-submission analytics took too long: {elapsed:?}"
    );
}

#[test]
fn manual_logs_merge_into_dashboard_with_zero_oj_accounts_and_handle_clear() {
    let data_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();
    let pm = PluginManager::new(data_dir.path());

    // 1. Standalone AC today (2026-11-24)
    log_training_record(
        &ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            title: Some("Local DP Challenge".into()),
            difficulty: Some(Difficulty::Hard),
            tags: vec!["dp".into(), "trees".into()],
            status: TrainingLogStatus::Ac,
            at: Some("2026-11-24T08:00:00Z".into()),
            note: Some("Clean rerooting DP".into()),
            ..Default::default()
        },
    )
    .unwrap();

    // 2. Standalone Ac yesterday (2026-11-23) -> forms 2-day streak with today
    log_training_record(
        &ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            title: Some("Gym Graph Flow".into()),
            platform: Some("gym".into()),
            difficulty: Some(Difficulty::Hard),
            tags: vec!["flows".into(), "graphs".into()],
            status: TrainingLogStatus::Ac,
            at: Some("2026-11-23T15:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();

    // 3. Standalone Attempted (should NOT count as AC, but marks has_local_records)
    log_training_record(
        &ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            title: Some("Hard Math Problem".into()),
            difficulty: Some(Difficulty::VeryHard),
            tags: vec!["math".into()],
            status: TrainingLogStatus::Attempted,
            at: Some("2026-11-22T10:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();

    // 4. Standalone AC then Cleared -> must NOT be counted as a solve!
    log_training_record(
        &ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            title: Some("Mistaken Solve".into()),
            difficulty: Some(Difficulty::VeryHard),
            tags: vec!["fft".into()],
            status: TrainingLogStatus::Ac,
            at: Some("2026-11-21T10:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();
    log_training_record(
        &ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            title: Some("Mistaken Solve".into()),
            status: TrainingLogStatus::Clear,
            at: Some("2026-11-21T11:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();

    // Zero OJ accounts, empty SyncDb
    let db = SyncDb::open_in_memory().unwrap();
    let cfg = SyncConfig::default();
    let now = ymd_to_unix_secs(2026, 11, 24) + 12 * 3600;

    let dash = compute_training_dashboard(
        &db,
        &cfg,
        Some(&ws),
        &TrainingDashboardQuery {
            window: TimeWindow::Days30,
            heatmap_year: Some(2026),
            tag_min_difficulty: None,
            platform: None,
            now_unix: Some(now),
        },
    )
    .unwrap();

    assert!(dash.accounts.is_empty());
    assert!(dash.has_local_records);
    assert_eq!(dash.local_solved_count, 2);

    // KPIs
    assert_eq!(dash.kpi.total_ac, 2);
    assert_eq!(dash.kpi.window_ac, 2);
    assert_eq!(dash.kpi.today_ac, 1);
    assert_eq!(dash.kpi.week_ac, 2);
    assert_eq!(dash.kpi.month_ac, 2);
    assert_eq!(dash.kpi.streak_days, 2);
    assert_eq!(dash.kpi.longest_streak_days, 2);

    // Heatmap
    let nov24 = dash
        .heatmap
        .iter()
        .find(|c| c.date == "2026-11-24")
        .expect("Nov 24 heatmap cell");
    assert_eq!(nov24.ac_count, 1);
    assert_eq!(nov24.top_difficulty, Some(Difficulty::Hard));
    let nov23 = dash
        .heatmap
        .iter()
        .find(|c| c.date == "2026-11-23")
        .expect("Nov 23 heatmap cell");
    assert_eq!(nov23.ac_count, 1);
    assert_eq!(nov23.top_difficulty, Some(Difficulty::Hard));
    assert!(
        !dash.heatmap.iter().any(|c| c.date == "2026-11-21"),
        "cleared entry must not appear in heatmap"
    );

    // Difficulty distribution: both solves rated Hard (the Very hard one was cleared).
    assert_eq!(dash.difficulty_distribution.levels, [0, 0, 0, 2, 0]);

    // Tag distribution: dp, trees, flows, graphs (NOT math or fft)
    let tag_names: Vec<&str> = dash
        .tag_distribution
        .iter()
        .map(|t| t.tag.as_str())
        .collect();
    assert!(tag_names.contains(&"dp"));
    assert!(tag_names.contains(&"trees"));
    assert!(tag_names.contains(&"flows"));
    assert!(tag_names.contains(&"graphs"));
    assert!(!tag_names.contains(&"math"));
    assert!(!tag_names.contains(&"fft"));
}

#[test]
fn cross_source_dedup_prevents_double_counting_oj_ac_problems() {
    let data_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();
    let pm = PluginManager::new(data_dir.path());

    // Workspace problem linked to Codeforces 1900A
    ws.create_problem_with_options(
        "cf-1900a",
        "Cover in Water",
        &CreateProblemOptions {
            sources: vec![ProblemSource {
                platform: "codeforces".into(),
                id: "1900A".into(),
                url: Some("https://codeforces.com/problemset/problem/1900/A".into()),
                difficulty: None,
            }],
            tags: vec!["greedy".into()],
            difficulty: Some(Difficulty::VeryEasy),
        },
    )
    .unwrap();

    // Already AC in oj_sync.db
    let mut db = SyncDb::open_in_memory().unwrap();
    let now = ymd_to_unix_secs(2026, 11, 24) + 12 * 3600;
    db.upsert_submissions(
        "codeforces",
        &[make_sub(
            "codeforces",
            "s-1900a",
            "1900A",
            "Cover in Water",
            Some(800),
            &["greedy"],
            "AC",
            ymd_to_unix_secs(2026, 11, 24) + 3600,
        )],
        "2026-11-24T10:00:00Z",
    )
    .unwrap();

    // User ALSO logs manual Ac on workspace problem `cf-1900a`
    log_training_record(
        &ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            problem_id: Some("cf-1900a".into()),
            status: TrainingLogStatus::Ac,
            at: Some("2026-11-24T09:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();

    let dash = compute_training_dashboard(
        &db,
        &SyncConfig::default(),
        Some(&ws),
        &TrainingDashboardQuery {
            window: TimeWindow::All,
            heatmap_year: Some(2026),
            tag_min_difficulty: None,
            platform: None,
            now_unix: Some(now),
        },
    )
    .unwrap();

    assert!(dash.has_local_records);
    assert_eq!(dash.local_solved_count, 0); // deduplicated against CF 1900A
    assert_eq!(dash.kpi.total_ac, 1);
    assert_eq!(dash.kpi.window_ac, 1);
    assert_eq!(dash.kpi.today_ac, 1);
    // The library problem's difficulty applies once to the deduplicated solve.
    assert_eq!(dash.difficulty_distribution.levels, [1, 0, 0, 0, 0]);
    assert_eq!(dash.tag_distribution.len(), 1);
    assert_eq!(dash.tag_distribution[0].ac_count, 1);
}

#[test]
fn log_training_record_standalone_and_readonly() {
    let data_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();
    let pm = PluginManager::new(data_dir.path());

    // 1. Standalone log keeps the record out of the library.
    let res = log_training_record(
        &ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            title: Some("Custom Segment Tree".into()),
            url: Some("https://example.org/p/seg-1".into()),
            platform: Some("custom".into()),
            difficulty: Some(Difficulty::Hard),
            tags: vec!["data structures".into(), "dp".into()],
            status: TrainingLogStatus::Ac,
            at: Some("2026-11-24T10:00:00Z".into()),
            note: Some("Lazy propagation".into()),
            ..Default::default()
        },
    )
    .unwrap();

    assert!(res.library_problem_id.is_none());
    assert!(res.entry.problem_id.is_none());
    assert_eq!(res.entry.status, TrainingLogStatus::Ac);
    assert_eq!(res.entry.difficulty, Some(Difficulty::Hard));
    assert!(ws.list_problems().unwrap().is_empty());

    // 2. Read-only workspace must reject log_training_record
    let ro_ws = Workspace::open(ws_dir.path(), true).unwrap();
    let err = log_training_record(
        &ro_ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            title: Some("Should Fail".into()),
            status: TrainingLogStatus::Ac,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(
        err,
        SyncError::Storage(xcpc_storage::Error::ReadOnly)
    ));
}

#[test]
fn query_submissions_includes_local_records_and_filters() {
    let data_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();
    let pm = PluginManager::new(data_dir.path());

    // Log one solved local record and one unsolved attempted local record
    log_training_record(
        &ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            title: Some("Local Solved".into()),
            difficulty: Some(Difficulty::Easy),
            tags: vec!["greedy".into()],
            status: TrainingLogStatus::Ac,
            at: Some("2026-11-24T10:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();
    log_training_record(
        &ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            title: Some("Local Unsolved".into()),
            difficulty: Some(Difficulty::Hard),
            tags: vec!["dp".into()],
            status: TrainingLogStatus::Attempted,
            at: Some("2026-11-24T11:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();

    // Also add one CF submission in oj_sync.db
    let mut db = SyncDb::open_in_memory().unwrap();
    db.upsert_submissions(
        "codeforces",
        &[make_sub(
            "codeforces",
            "cf-1",
            "1999A",
            "CF Problem",
            Some(900),
            &["math"],
            "AC",
            ymd_to_unix_secs(2026, 11, 24) + 5 * 3600,
        )],
        "2026-11-24T12:00:00Z",
    )
    .unwrap();

    // Filter by platform = "local"
    let local_all = query_submissions(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: true,
            platform: Some("local".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(local_all.total, 2);
    assert_eq!(
        local_all.items[0].problem_title.as_deref(),
        Some("Local Unsolved")
    );
    assert!(!local_all.items[0].solved);
    assert_eq!(local_all.items[0].verdict, "ATTEMPTED");
    assert_eq!(local_all.items[0].platform, "local");
    assert!(local_all.items[0].library_problem_id.is_none());

    assert_eq!(
        local_all.items[1].problem_title.as_deref(),
        Some("Local Solved")
    );
    assert!(local_all.items[1].solved);
    assert_eq!(local_all.items[1].verdict, "AC");

    // Filter by platform = "local" + unsolved_only = true
    let local_unsolved = query_submissions(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: true,
            platform: Some("local".into()),
            unsolved_only: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(local_unsolved.total, 1);
    assert_eq!(
        local_unsolved.items[0].problem_title.as_deref(),
        Some("Local Unsolved")
    );

    // Combined query (no platform filter) returns CF + 2 local records
    let combined = query_submissions(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(combined.total, 3);
}

#[test]
fn unknown_timestamp_submissions_excluded_from_years_but_counted_in_totals() {
    let mut db = SyncDb::open_in_memory().unwrap();
    let cfg = SyncConfig::default();
    let now = ymd_to_unix_secs(2026, 6, 15) + 12 * 3600;

    let mut subs = Vec::new();
    // 10 Luogu passedProblems backfill records with unknown timestamp (`submitted_at = 0`).
    for i in 0..10 {
        subs.push(make_sub(
            "luogu",
            &format!("passed-P{i}"),
            &format!("P100{i}"),
            &format!("Backfill {i}"),
            Some(2),
            &["greedy"],
            "AC",
            0,
        ));
    }
    // 6 timed Luogu submissions in 2026-05.
    for i in 0..6 {
        subs.push(make_sub(
            "luogu",
            &format!("real-P{i}"),
            &format!("P200{i}"),
            &format!("Timed {i}"),
            Some(4),
            &["dp"],
            "AC",
            ymd_to_unix_secs(2026, 5, 1 + i) + 3600,
        ));
    }
    db.upsert_submissions("luogu", &subs, "2026-06-15T12:00:00Z")
        .unwrap();

    let dash = compute_training_dashboard(
        &db,
        &cfg,
        None,
        &TrainingDashboardQuery {
            window: TimeWindow::All,
            now_unix: Some(now),
            ..Default::default()
        },
    )
    .unwrap();

    // All 16 distinct ACs are counted in total_ac and all-time window_ac.
    assert_eq!(dash.kpi.total_ac, 16);
    assert_eq!(dash.kpi.window_ac, 16);

    // Year 1970 must NOT appear in available_years.
    assert!(
        !dash.available_years.contains(&1970),
        "available_years should not contain 1970: {:?}",
        dash.available_years
    );
    assert!(dash.available_years.contains(&2026));
}

#[test]
fn practice_log_items_skip_board_and_cleared_and_merge_oj_status() {
    use crate::practice_log_items;

    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    let mut db = SyncDb::open_in_memory().unwrap();
    db.upsert_submissions(
        "codeforces",
        &[make_sub(
            "codeforces",
            "1",
            "1999A",
            "A+B Again?",
            Some(800),
            &["math"],
            "AC",
            crate::parse_rfc3339_to_unix_secs("2026-12-02T00:00:00Z").unwrap(),
        )],
        "2026-11-24T10:00:00Z",
    )
    .unwrap();

    let cf = ProblemSource {
        platform: "codeforces".into(),
        id: "1999A".into(),
        url: None,
        difficulty: None,
    };
    let log = |at: &str, source: ProblemSource, status, title: &str| TrainingLogEntry {
        title: Some(title.into()),
        ..TrainingLogEntry::for_problem(at, None, Some(source), status)
    };
    for entry in [
        log(
            "2026-12-01T00:00:00Z",
            cf.clone(),
            TrainingLogStatus::Todo,
            "A+B Again?",
        ),
        log(
            "2026-12-02T00:00:00Z",
            ProblemSource::board("c1", "F"),
            TrainingLogStatus::Ac,
            "F",
        ),
        log(
            "2026-12-03T00:00:00Z",
            ProblemSource {
                platform: "atcoder".into(),
                id: "abc300_a".into(),
                url: None,
                difficulty: None,
            },
            TrainingLogStatus::Todo,
            "N-choice",
        ),
        log(
            "2026-12-04T00:00:00Z",
            ProblemSource {
                platform: "atcoder".into(),
                id: "abc300_b".into(),
                url: None,
                difficulty: None,
            },
            TrainingLogStatus::Todo,
            "Gone",
        ),
        log(
            "2026-12-04T01:00:00Z",
            ProblemSource {
                platform: "atcoder".into(),
                id: "abc300_b".into(),
                url: None,
                difficulty: None,
            },
            TrainingLogStatus::Clear,
            "Gone",
        ),
    ] {
        ws.append_training_log(&entry).unwrap();
    }

    let items = practice_log_items(&db, &ws).unwrap();
    let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, ["atcoder:abc300_a", "codeforces:1999a"]);
    assert_eq!(items[0].status, TrainingStatus::Todo);
    // Added as todo, then accepted on the OJ.
    assert_eq!(items[1].status, TrainingStatus::Ac);
    assert_eq!(items[1].title.as_deref(), Some("A+B Again?"));
}

#[test]
fn add_to_practice_keeps_existing_status_and_set_practice_status_moves_loose_problems() {
    use crate::{practice_log_items, set_practice_status};

    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    let data_dir = TempDir::new().unwrap();
    let db = SyncDb::open_in_memory().unwrap();
    let add = |status| ManualLogRequest {
        platform: Some("codeforces".into()),
        problem_key: Some("1900A".into()),
        title: Some("Cover in Water".into()),
        status,
        keep_existing: true,
        ..Default::default()
    };

    // 「加入做题」 by platform + key (no URL to resolve).
    log_training_record(&ws, data_dir.path(), None, &add(TrainingLogStatus::Todo)).unwrap();
    let items = practice_log_items(&db, &ws).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].key, "codeforces:1900a");
    assert_eq!(items[0].status, TrainingStatus::Todo);

    // Moved on to 尝试中; adding again must not reset it.
    assert!(
        set_practice_status(&db, &ws, "codeforces:1900a", TrainingLogStatus::Attempted).unwrap()
    );
    log_training_record(&ws, data_dir.path(), None, &add(TrainingLogStatus::Todo)).unwrap();
    let items = practice_log_items(&db, &ws).unwrap();
    assert_eq!(items[0].status, TrainingStatus::Attempted);
    assert_eq!(items[0].title.as_deref(), Some("Cover in Water"));
    assert_eq!(ws.read_training_logs().unwrap().len(), 2);

    // 「移出」, then an unknown key.
    assert!(set_practice_status(&db, &ws, "CODEFORCES:1900A", TrainingLogStatus::Clear).unwrap());
    assert!(practice_log_items(&db, &ws).unwrap().is_empty());
    assert!(!set_practice_status(&db, &ws, "codeforces:1", TrainingLogStatus::Todo).unwrap());
}

#[test]
fn vp_bound_problem_deduplicates_against_oj_ac_and_keeps_earliest_timestamp() {
    use crate::parse_rfc3339_to_unix_secs;
    use xcpc_domain::{BoundProblem, ContestBinding, TrainingBindings};

    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();

    let mut db = SyncDb::open_in_memory().unwrap();
    let config = SyncConfig::default();

    // Day 1: 2026-06-01T10:00:00Z = 1780308000
    // Day 2 (today): 2026-06-02T10:00:00Z = 1780394400
    let day1 = parse_rfc3339_to_unix_secs("2026-06-01T10:00:00Z").unwrap();
    let day2 = parse_rfc3339_to_unix_secs("2026-06-02T10:00:00Z").unwrap();

    // OJ AC on Day 2 for CF Gym 105000A, and OJ AC on Day 1 for CF Gym 105000B.
    db.upsert_submissions(
        "codeforces",
        &[
            make_sub(
                "codeforces",
                "s1",
                "105000A",
                "Gym A",
                Some(1800),
                &[],
                "AC",
                day2,
            ),
            make_sub(
                "codeforces",
                "s2",
                "105000B",
                "Gym B",
                Some(1900),
                &[],
                "AC",
                day1,
            ),
        ],
        "2026-06-02T10:05:00Z",
    )
    .unwrap();

    // Bind board:icpc-2025/A -> codeforces:105000A, board:icpc-2025/B -> codeforces:105000B.
    let mut bindings = TrainingBindings::default();
    let mut cb = ContestBinding {
        url: "https://codeforces.com/gym/105000".into(),
        problems: Default::default(),
    };
    cb.problems.insert(
        "A".into(),
        BoundProblem {
            url: "https://codeforces.com/gym/105000/problem/A".into(),
            platform: Some("codeforces".into()),
            id: Some("105000A".into()),
            manual: false,
        },
    );
    cb.problems.insert(
        "B".into(),
        BoundProblem {
            url: "https://codeforces.com/gym/105000/problem/B".into(),
            platform: Some("codeforces".into()),
            id: Some("105000B".into()),
            manual: false,
        },
    );
    bindings.contests.insert("icpc-2025".into(), cb);
    ws.write_training_bindings(&bindings).unwrap();

    // VP AC for A on Day 1 (earlier than OJ AC on Day 2!)
    // VP AC for B on Day 2 (later than OJ AC on Day 1!)
    // VP AC for C (unbound) on Day 2
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-06-01T10:00:00Z",
        None,
        Some(ProblemSource::board("icpc-2025", "A")),
        TrainingLogStatus::Ac,
    ))
    .unwrap();
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-06-02T10:00:00Z",
        None,
        Some(ProblemSource::board("icpc-2025", "B")),
        TrainingLogStatus::Ac,
    ))
    .unwrap();
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-06-02T11:00:00Z",
        None,
        Some(ProblemSource::board("icpc-2025", "C")),
        TrainingLogStatus::Ac,
    ))
    .unwrap();

    let dash = compute_training_dashboard(
        &db,
        &config,
        Some(&ws),
        &TrainingDashboardQuery {
            window: TimeWindow::All,
            heatmap_year: Some(2026),
            now_unix: Some(day2 + 7200),
            ..Default::default()
        },
    )
    .unwrap();

    // 2 OJ ACs (105000A, 105000B) + 1 unbound VP AC (C) = 3 total, NOT 5.
    assert_eq!(dash.kpi.total_ac, 3);
    assert_eq!(dash.local_solved_count, 1);
    // Earliest AC for A is Day 1, B is Day 1, C is Day 2 -> today (Day 2) has only C (1 AC).
    assert_eq!(dash.kpi.today_ac, 1);
    assert_eq!(dash.kpi.month_ac, 3);

    let day1_cell = dash
        .heatmap
        .iter()
        .find(|c| c.date == "2026-06-01")
        .unwrap();
    let day2_cell = dash
        .heatmap
        .iter()
        .find(|c| c.date == "2026-06-02")
        .unwrap();
    assert_eq!(day1_cell.ac_count, 2); // A (moved to earliest Day 1) + B (Day 1)
    assert_eq!(day2_cell.ac_count, 1); // C only (A moved to Day 1, B skipped)
}

#[test]
fn practice_log_items_respects_newer_manual_open_state_and_auto_resolves_on_newer_ac() {
    use crate::{parse_rfc3339_to_unix_secs, practice_log_items};

    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    let mut db = SyncDb::open_in_memory().unwrap();

    let t1 = parse_rfc3339_to_unix_secs("2026-06-01T10:00:00Z").unwrap();
    let t3 = parse_rfc3339_to_unix_secs("2026-06-03T10:00:00Z").unwrap();

    // Old AC at t1.
    db.upsert_submissions(
        "codeforces",
        &[make_sub(
            "codeforces",
            "s1",
            "1999A",
            "A+B Again?",
            Some(800),
            &[],
            "AC",
            t1,
        )],
        "2026-06-01T10:01:00Z",
    )
    .unwrap();

    // User manually marks Todo at t2 > t1 (e.g. re-solving / upsolving).
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-06-02T10:00:00Z",
        None,
        Some(ProblemSource {
            platform: "codeforces".into(),
            id: "1999A".into(),
            url: None,
            difficulty: None,
        }),
        TrainingLogStatus::Todo,
    ))
    .unwrap();

    let items = practice_log_items(&db, &ws).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].status, TrainingStatus::Todo);

    // Newer AC arrives at t3 > t2 -> auto-resolves to Ac.
    db.upsert_submissions(
        "codeforces",
        &[make_sub(
            "codeforces",
            "s2",
            "1999A",
            "A+B Again?",
            Some(800),
            &[],
            "AC",
            t3,
        )],
        "2026-06-03T10:01:00Z",
    )
    .unwrap();
    let items_after = practice_log_items(&db, &ws).unwrap();
    assert_eq!(items_after[0].status, TrainingStatus::Ac);
}

#[test]
fn toggle_sheet_item_ac_preserves_existing_practice_queue_status_on_uncheck() {
    use crate::{ToggleSheetItemAcRequest, practice_log_items, toggle_sheet_item_ac};

    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    let db = SyncDb::open_in_memory().unwrap();

    let src = ProblemSource {
        platform: "luogu".into(),
        id: "P1001".into(),
        url: None,
        difficulty: None,
    };
    // Problem was explicitly in practice queue as Attempted.
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-06-01T10:00:00Z",
        None,
        Some(src.clone()),
        TrainingLogStatus::Attempted,
    ))
    .unwrap();

    let req = |solved| ToggleSheetItemAcRequest {
        platform: Some("luogu".into()),
        problem_key: Some("P1001".into()),
        problem_id: None,
        title: Some("A+B".into()),
        url: None,
        solved,
    };
    // Check AC in sheet, then uncheck AC -> should restore Attempted, not Clear.
    let e_ac = toggle_sheet_item_ac(&ws, &req(true)).unwrap();
    assert_eq!(e_ac.status, TrainingLogStatus::Ac);

    let e_uncheck = toggle_sheet_item_ac(&ws, &req(false)).unwrap();
    assert_eq!(e_uncheck.status, TrainingLogStatus::Attempted);

    let items = practice_log_items(&db, &ws).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].status, TrainingStatus::Attempted);

    // Another problem never in practice queue: check AC then uncheck -> Clear.
    let req2 = |solved| ToggleSheetItemAcRequest {
        platform: Some("luogu".into()),
        problem_key: Some("P1002".into()),
        problem_id: None,
        title: Some("Pawn".into()),
        url: None,
        solved,
    };
    toggle_sheet_item_ac(&ws, &req2(true)).unwrap();
    let e_clear = toggle_sheet_item_ac(&ws, &req2(false)).unwrap();
    assert_eq!(e_clear.status, TrainingLogStatus::Clear);
    let items2 = practice_log_items(&db, &ws).unwrap();
    assert_eq!(items2.len(), 1);
    assert_eq!(items2[0].key, "luogu:p1001");
}

#[test]
fn recent_official_contests_aggregates_unsolved_and_preserves_contest_group_note() {
    use crate::{
        DifficultyResolver, list_recent_official_contests, parse_rfc3339_to_unix_secs,
        practice_log_items, set_practice_status,
    };
    use xcpc_domain::encode_contest_group_note;

    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    let mut db = SyncDb::open_in_memory().unwrap();
    let resolver = DifficultyResolver::from_builtin();

    let t = parse_rfc3339_to_unix_secs("2026-06-05T14:00:00Z").unwrap();
    let mut s_a = make_sub(
        "codeforces",
        "1",
        "1999A",
        "A+B Again?",
        Some(800),
        &[],
        "AC",
        t,
    );
    s_a.contest_id = Some("1999".into());
    s_a.problem_index = Some("A".into());
    let mut s_b = make_sub(
        "codeforces",
        "2",
        "1999B",
        "Card Game",
        Some(1000),
        &[],
        "WA",
        t + 60,
    );
    s_b.contest_id = Some("1999".into());
    s_b.problem_index = Some("B".into());
    let mut s_c = make_sub(
        "codeforces",
        "3",
        "1999C",
        "Showering",
        Some(1100),
        &[],
        "TLE",
        t + 120,
    );
    s_c.contest_id = Some("1999".into());
    s_c.problem_index = Some("C".into());

    db.upsert_submissions("codeforces", &[s_a, s_b, s_c], "2026-06-05T15:00:00Z")
        .unwrap();
    db.upsert_contests(
        "codeforces",
        &[xcpc_plugin::OjContest {
            contest_id: "1999".into(),
            name: "Codeforces Round 964 (Div. 4)".into(),
            start_time: t,
            duration_sec: 7200,
            format: Some("ICPC".into()),
            url: Some("https://codeforces.com/contest/1999".into()),
        }],
        "2026-06-05T15:00:00Z",
    )
    .unwrap();

    let recent = list_recent_official_contests(&db, Some(&ws), &resolver, Some(10)).unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].platform, "codeforces");
    assert_eq!(recent[0].contest_id, "1999");
    assert_eq!(recent[0].contest_name, "Codeforces Round 964 (Div. 4)");
    assert_eq!(recent[0].solved_count, 1);
    assert_eq!(recent[0].unsolved_count, 2);
    assert_eq!(recent[0].unsolved_problems[0].problem_key, "1999B");
    assert_eq!(recent[0].unsolved_problems[1].problem_key, "1999C");

    // Import into logs with contest_group note and verify set_practice_status preserves it.
    let entry = TrainingLogEntry {
        title: Some("Card Game".into()),
        note: Some(encode_contest_group_note(
            "codeforces",
            "1999",
            "Codeforces Round 964 (Div. 4)",
        )),
        ..TrainingLogEntry::for_problem(
            "2026-06-05T16:00:00Z",
            None,
            Some(ProblemSource {
                platform: "codeforces".into(),
                id: "1999B".into(),
                url: None,
                difficulty: None,
            }),
            TrainingLogStatus::Todo,
        )
    };
    ws.append_training_log(&entry).unwrap();

    assert!(set_practice_status(&db, &ws, "codeforces:1999b", TrainingLogStatus::Ac).unwrap());
    let items = practice_log_items(&db, &ws).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].contest_id.as_deref(), Some("1999"));
    assert_eq!(
        items[0].contest_name.as_deref(),
        Some("Codeforces Round 964 (Div. 4)")
    );
    assert_eq!(items[0].status, TrainingStatus::Ac);
}

#[test]
fn query_submissions_timeline_excludes_manual_logs_and_filters_by_problem_key() {
    let data_dir = TempDir::new().unwrap();
    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();
    let pm = PluginManager::new(data_dir.path());

    // Record manual TODO and ATTEMPTED status transitions in training/logs.jsonl.
    log_training_record(
        &ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            platform: Some("luogu".into()),
            problem_key: Some("P1000".into()),
            title: Some("A+B Problem".into()),
            status: TrainingLogStatus::Todo,
            at: Some("2026-12-08T01:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();
    log_training_record(
        &ws,
        data_dir.path(),
        Some(&pm),
        &ManualLogRequest {
            platform: Some("luogu".into()),
            problem_key: Some("P1000".into()),
            title: Some("A+B Problem".into()),
            status: TrainingLogStatus::Attempted,
            at: Some("2026-12-08T02:00:00Z".into()),
            ..Default::default()
        },
    )
    .unwrap();

    // Seed 35 newer submissions on other Luogu problems plus 1 older submission on P1000.
    let mut db = SyncDb::open_in_memory().unwrap();
    let base_ts = ymd_to_unix_secs(2026, 12, 1);
    let mut subs = vec![make_sub(
        "luogu",
        "lg-p1000-old",
        "P1000",
        "A+B Problem",
        None,
        &[],
        "WA",
        base_ts,
    )];
    for i in 1..=35 {
        subs.push(make_sub(
            "luogu",
            &format!("lg-other-{i}"),
            &format!("P{}", 2000 + i),
            "Other",
            None,
            &[],
            "AC",
            base_ts + i * 60,
        ));
    }
    db.upsert_submissions("luogu", &subs, "2026-12-08T03:00:00Z")
        .unwrap();

    // Timeline query filtered by platform + problem_key finds the older OJ submission even
    // though >30 newer submissions exist on the same platform, and excludes TODO/ATTEMPTED logs.
    let page = query_submissions(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: false,
            platform: Some("luogu".into()),
            problem_key: Some("p1000".into()),
            limit: Some(30),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].submission_id, "lg-p1000-old");
    assert_eq!(page.items[0].verdict, "WA");
}

#[test]
fn query_submissions_sql_pushdown_filters_pagination_solved_and_tie_breaking() {
    use crate::{DifficultyResolver, query_submissions_with_resolver};

    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();

    ws.create_problem_with_options(
        "cf-1999a",
        "Prefix Title",
        &CreateProblemOptions {
            sources: vec![ProblemSource {
                platform: "codeforces".into(),
                id: "1999A".into(),
                url: None,
                difficulty: None,
            }],
            tags: vec!["math".into()],
            difficulty: Some(Difficulty::Easy),
        },
    )
    .unwrap();
    ws.set_training_difficulty(&["codeforces:1999B".into()], Some(Difficulty::Hard))
        .unwrap();
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-12-09T00:00:00Z",
        Some("cf-1999a".into()),
        None,
        TrainingLogStatus::Todo,
    ))
    .unwrap();

    let mut db = SyncDb::open_in_memory().unwrap();
    let base_ts = ymd_to_unix_secs(2026, 12, 1);

    // Codeforces submissions:
    // - 1999A has an older OK submission (t+100) and a newer WA submission (t+500).
    // - 1999B has only a WA submission (t+400) -> genuinely unsolved.
    // - Tie-breaking group all at t+300:
    //   same timestamp, different platforms / problem_keys / submission_ids.
    db.upsert_submissions(
        "codeforces",
        &[
            make_sub(
                "codeforces",
                "cf-1999a-old-ok",
                "1999A",
                "1999A - Prefix Title",
                Some(1200),
                &["math"],
                " ok ",
                base_ts + 100,
            ),
            make_sub(
                "codeforces",
                "cf-1999a-new-wa",
                "1999A",
                "1999A - Prefix Title",
                Some(1200),
                &["math"],
                "WA",
                base_ts + 500,
            ),
            make_sub(
                "codeforces",
                "cf-1999b-wa",
                "1999B",
                "Hard Graph",
                Some(2100),
                &["graphs"],
                "WA",
                base_ts + 400,
            ),
            make_sub(
                "codeforces",
                "sub-1",
                "2000B",
                "Tie B1",
                None,
                &["dp"],
                "TLE",
                base_ts + 300,
            ),
            make_sub(
                "codeforces",
                "sub-2",
                "2000B",
                "Tie B2",
                None,
                &["dp"],
                "AC",
                base_ts + 300,
            ),
            make_sub(
                "codeforces",
                "sub-0",
                "2000A",
                "Tie A",
                None,
                &["dp"],
                "AC",
                base_ts + 300,
            ),
        ],
        "2026-12-09T01:00:00Z",
    )
    .unwrap();
    db.upsert_submissions(
        "atcoder",
        &[make_sub(
            "atcoder",
            "ac-1",
            "abc300_a",
            "N-choice",
            Some(400),
            &["impl"],
            "AC",
            base_ts + 300,
        )],
        "2026-12-09T01:00:00Z",
    )
    .unwrap();

    let resolver = DifficultyResolver::from_builtin();

    // 1. Single-problem lookup with limit=1 excludes the older OK submission from the page,
    //    but `solved` must remain `true` and workspace enrichment must still attach library_problem_id.
    let single = query_submissions_with_resolver(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: false,
            platform: Some(" CodeForces ".into()),
            problem_key: Some("1999a".into()),
            limit: Some(1),
            offset: Some(0),
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    assert_eq!(single.total, 2);
    assert_eq!(single.items.len(), 1);
    assert_eq!(single.items[0].submission_id, "cf-1999a-new-wa");
    assert_eq!(single.items[0].verdict, "WA");
    assert!(single.items[0].solved);
    assert_eq!(
        single.items[0].library_problem_id.as_deref(),
        Some("cf-1999a")
    );
    assert_eq!(single.items[0].difficulty, Some(Difficulty::Easy));
    assert_eq!(
        single.items[0].problem_title.as_deref(),
        Some("Prefix Title")
    );

    // 2. Verdict filter `WA` in timeline mode excludes the AC/OK rows in SQL,
    //    yet `1999A` must still have `solved == true` while `1999B` has `solved == false`.
    let wa_only = query_submissions_with_resolver(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: false,
            verdict: Some(" wa ".into()),
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    assert_eq!(wa_only.total, 2);
    assert_eq!(wa_only.items[0].submission_id, "cf-1999a-new-wa");
    assert!(wa_only.items[0].solved);
    assert_eq!(wa_only.items[1].submission_id, "cf-1999b-wa");
    assert!(!wa_only.items[1].solved);

    // 3. Verdict filter `AC` matches both `AC` and trimmed ` ok `.
    let ac_only = query_submissions_with_resolver(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: false,
            verdict: Some("ac".into()),
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    assert_eq!(ac_only.total, 4);
    assert!(
        ac_only
            .items
            .iter()
            .any(|r| r.submission_id == "cf-1999a-old-ok")
    );

    // 4. `unsolved_only` + `verdict: WA` excludes `1999A` because an older OK exists.
    let unsolved_wa = query_submissions_with_resolver(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: false,
            verdict: Some("WA".into()),
            unsolved_only: true,
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    assert_eq!(unsolved_wa.total, 1);
    assert_eq!(unsolved_wa.items[0].submission_id, "cf-1999b-wa");

    // 5. `by_problem` mode promotes 1999A to AC, so verdict="WA" must NOT return 1999A
    //    and verdict="AC" MUST return 1999A.
    let by_prob_wa = query_submissions_with_resolver(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: true,
            platform: Some("codeforces".into()),
            verdict: Some("WA".into()),
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    assert_eq!(by_prob_wa.total, 1);
    assert_eq!(by_prob_wa.items[0].problem_key, "1999B");

    let by_prob_ac = query_submissions_with_resolver(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: true,
            platform: Some("codeforces".into()),
            verdict: Some("AC".into()),
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    assert!(by_prob_ac.items.iter().any(|r| r.problem_key == "1999A"));

    // 6. Tie-breaking order: submitted_at DESC, platform ASC, problem_key ASC, submission_id DESC.
    let all_timeline = query_submissions_with_resolver(
        &db,
        None,
        &SubmissionsQuery {
            by_problem: false,
            limit: Some(20),
            offset: Some(0),
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    let ids: Vec<&str> = all_timeline
        .items
        .iter()
        .map(|r| r.submission_id.as_str())
        .collect();
    assert_eq!(
        ids,
        vec![
            "cf-1999a-new-wa", // t+500
            "cf-1999b-wa",     // t+400
            "ac-1",            // t+300, platform="atcoder" < "codeforces"
            "sub-0",           // t+300, platform="codeforces", problem_key="2000A"
            "sub-2", // t+300, platform="codeforces", problem_key="2000B", id="sub-2" > "sub-1"
            "sub-1", // t+300, platform="codeforces", problem_key="2000B", id="sub-1"
            "cf-1999a-old-ok", // t+100
        ]
    );

    // 7. Paginated slices match the full timeline order and boundary edge cases.
    let page2 = query_submissions_with_resolver(
        &db,
        None,
        &SubmissionsQuery {
            by_problem: false,
            limit: Some(2),
            offset: Some(2),
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    assert_eq!(page2.total, 7);
    assert_eq!(
        page2
            .items
            .iter()
            .map(|r| r.submission_id.as_str())
            .collect::<Vec<_>>(),
        vec!["ac-1", "sub-0"]
    );

    let zero_limit = query_submissions_with_resolver(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: false,
            limit: Some(0),
            offset: Some(0),
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    assert_eq!(zero_limit.total, 7);
    assert!(zero_limit.items.is_empty());

    let past_end = query_submissions_with_resolver(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: false,
            limit: Some(10),
            offset: Some(50),
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    assert_eq!(past_end.total, 7);
    assert!(past_end.items.is_empty());

    // 8. Search runs after `strip_problem_id_prefix`, and difficulty range uses DifficultyBook.
    let search_page = query_submissions_with_resolver(
        &db,
        Some(&ws),
        &SubmissionsQuery {
            by_problem: false,
            search: Some("prefix title".into()),
            min_difficulty: Some(Difficulty::Easy),
            max_difficulty: Some(Difficulty::Easy),
            ..Default::default()
        },
        &resolver,
    )
    .unwrap();
    assert_eq!(search_page.total, 2);
    assert!(
        search_page
            .items
            .iter()
            .all(|r| r.problem_title.as_deref() == Some("Prefix Title"))
    );
}

#[test]
fn rolling_heatmap_window_covers_372_days_across_year_boundary() {
    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();

    // 2026-01-04 is a Sunday: 371 days prior is 2024-12-29 (crossing 2026 -> 2025 -> 2024),
    // and 372 days prior is 2024-12-28.
    let now = ymd_to_unix_secs(2026, 1, 4) + 12 * 3600;
    let day_secs = 86_400i64;
    let today_start = ymd_to_unix_secs(2026, 1, 4);

    let mut db = SyncDb::open_in_memory().unwrap();
    let subs = vec![
        // today_day - 372 (2024-12-28): outside rolling window
        make_sub(
            "codeforces",
            "s-372",
            "100A",
            "Too Old",
            None,
            &[],
            "AC",
            today_start - 372 * day_secs + 3600,
        ),
        // today_day - 371 (2024-12-29): earliest included day
        make_sub(
            "codeforces",
            "s-371",
            "100B",
            "Boundary Start",
            None,
            &[],
            "AC",
            today_start - 371 * day_secs + 3600,
        ),
        // today_day - 366 (2025-01-03): previously excluded when start was today_day - 365
        make_sub(
            "codeforces",
            "s-366",
            "100C",
            "Leading Grid Day",
            None,
            &[],
            "AC",
            today_start - 366 * day_secs + 3600,
        ),
        // today_day (2026-01-04): latest included day
        make_sub(
            "codeforces",
            "s-0",
            "100D",
            "Today",
            None,
            &[],
            "AC",
            today_start + 3600,
        ),
    ];
    db.upsert_submissions("codeforces", &subs, "2026-01-04T12:00:00Z")
        .unwrap();

    // Manual training logs should share the exact same 372-day rolling window.
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2024-12-28T10:00:00Z",
        Some("manual-372".into()),
        None,
        TrainingLogStatus::Ac,
    ))
    .unwrap();
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2024-12-30T10:00:00Z",
        Some("manual-370".into()),
        None,
        TrainingLogStatus::Ac,
    ))
    .unwrap();

    let cfg = SyncConfig::default();
    let rolling = compute_training_dashboard(
        &db,
        &cfg,
        Some(&ws),
        &TrainingDashboardQuery {
            window: TimeWindow::All,
            heatmap_year: None,
            tag_min_difficulty: None,
            platform: None,
            now_unix: Some(now),
        },
    )
    .unwrap();

    let dates: Vec<&str> = rolling.heatmap.iter().map(|c| c.date.as_str()).collect();
    assert_eq!(
        dates,
        vec!["2024-12-29", "2024-12-30", "2025-01-03", "2026-01-04"]
    );
    assert!(!dates.contains(&"2024-12-28"));

    // Explicit calendar-year filtering remains exact.
    let explicit_2025 = compute_training_dashboard(
        &db,
        &cfg,
        Some(&ws),
        &TrainingDashboardQuery {
            window: TimeWindow::All,
            heatmap_year: Some(2025),
            tag_min_difficulty: None,
            platform: None,
            now_unix: Some(now),
        },
    )
    .unwrap();
    let dates_2025: Vec<&str> = explicit_2025
        .heatmap
        .iter()
        .map(|c| c.date.as_str())
        .collect();
    assert_eq!(dates_2025, vec!["2025-01-03"]);
}

#[test]
fn manual_entry_context_tag_modes_url_normalization_and_canonical_key_fallback() {
    use std::collections::{HashMap, HashSet};

    use crate::WorkspaceProblemInfo;

    use crate::analytics::{ManualTagMergeMode, normalize_url, resolve_manual_entry_context};

    assert_eq!(
        normalize_url("  HTTPS://Codeforces.COM/problemset/problem/1999/A///  "),
        "https://codeforces.com/problemset/problem/1999/a"
    );
    assert_eq!(normalize_url("   ///   "), "");

    let mut problems_by_id: HashMap<String, WorkspaceProblemInfo> = HashMap::new();
    let meta_known = WorkspaceProblemInfo {
        title: "Workspace Known".into(),
        tags: vec!["dp".into(), "math".into()],
        difficulty: Some(Difficulty::Medium),
        sources: vec![
            ProblemSource {
                platform: "luogu".into(),
                id: "P1000".into(),
                url: Some("https://luogu.example/P1000".into()),
                difficulty: None,
            },
            ProblemSource {
                platform: "codeforces".into(),
                id: "1999A".into(),
                url: Some("https://codeforces.com/problemset/problem/1999/A".into()),
                difficulty: None,
            },
        ],
    };
    problems_by_id.insert("p-known".into(), meta_known);

    let meta_local = WorkspaceProblemInfo {
        title: "Local Only".into(),
        difficulty: None,
        tags: vec!["graphs".into()],
        sources: Vec::new(),
    };
    problems_by_id.insert("p-local".into(), meta_local);

    let mut source_map: HashMap<(String, String), String> = HashMap::new();
    source_map.insert(("codeforces".into(), "1999a".into()), "p-known".into());

    let mut oj_known_keys: HashSet<(String, String)> = HashSet::new();
    oj_known_keys.insert(("codeforces".into(), "1999a".into()));

    let mut oj_url_to_key: HashMap<String, (String, String)> = HashMap::new();
    oj_url_to_key.insert(
        "https://atcoder.jp/contests/abc300/tasks/abc300_a".into(),
        ("atcoder".into(), "abc300_a".into()),
    );

    // 1. Tag merge modes when entry.tags is non-empty and workspace problem has tags.
    let entry_with_tags = TrainingLogEntry {
        tags: vec!["greedy".into()],
        ..TrainingLogEntry::for_problem(
            "2026-06-05T10:00:00Z",
            Some("p-known".into()),
            None,
            TrainingLogStatus::Ac,
        )
    };
    let ctx_override = resolve_manual_entry_context(
        &entry_with_tags,
        &problems_by_id,
        &source_map,
        &oj_known_keys,
        &oj_url_to_key,
        ManualTagMergeMode::Override,
    )
    .unwrap();
    let ctx_union = resolve_manual_entry_context(
        &entry_with_tags,
        &problems_by_id,
        &source_map,
        &oj_known_keys,
        &oj_url_to_key,
        ManualTagMergeMode::Union,
    )
    .unwrap();
    assert_eq!(ctx_override.tags, vec!["greedy"]);
    assert_eq!(ctx_union.tags, vec!["dp", "math", "greedy"]);
    // Workspace source matching oj_known_keys is preferred over earlier unknown source.
    assert_eq!(
        ctx_override.canonical_key,
        ("codeforces".into(), "1999a".into())
    );
    assert_eq!(ctx_override.display_platform, "codeforces");
    assert_eq!(ctx_override.display_key, "1999A");

    // 2. When entry.tags is empty, both Override and Union fall back to workspace tags.
    let entry_no_tags = TrainingLogEntry::for_problem(
        "2026-06-05T10:05:00Z",
        Some("p-known".into()),
        None,
        TrainingLogStatus::Todo,
    );
    let ctx_override_empty = resolve_manual_entry_context(
        &entry_no_tags,
        &problems_by_id,
        &source_map,
        &oj_known_keys,
        &oj_url_to_key,
        ManualTagMergeMode::Override,
    )
    .unwrap();
    let ctx_union_empty = resolve_manual_entry_context(
        &entry_no_tags,
        &problems_by_id,
        &source_map,
        &oj_known_keys,
        &oj_url_to_key,
        ManualTagMergeMode::Union,
    )
    .unwrap();
    assert_eq!(ctx_override_empty.tags, vec!["dp", "math"]);
    assert_eq!(ctx_union_empty.tags, vec!["dp", "math"]);

    // 3. URL lookup via normalize_url resolves to external OJ canonical key.
    let entry_by_url = TrainingLogEntry {
        url: Some("  HTTPS://AtCoder.jp/contests/abc300/tasks/abc300_a/// ".into()),
        ..TrainingLogEntry::for_problem("2026-06-05T10:10:00Z", None, None, TrainingLogStatus::Ac)
    };
    let ctx_url_oj = resolve_manual_entry_context(
        &entry_by_url,
        &problems_by_id,
        &source_map,
        &oj_known_keys,
        &oj_url_to_key,
        ManualTagMergeMode::Override,
    )
    .unwrap();
    assert_eq!(
        ctx_url_oj.canonical_key,
        ("atcoder".into(), "abc300_a".into())
    );
    assert_eq!(ctx_url_oj.display_platform, "atcoder");
    assert_eq!(ctx_url_oj.display_key, "abc300_a");

    // 4. Canonical key fallback order: local id -> local normalized url -> local title -> None.
    let entry_local_id = TrainingLogEntry::for_problem(
        "2026-06-05T10:15:00Z",
        Some("p-local".into()),
        None,
        TrainingLogStatus::Todo,
    );
    let ctx_local_id = resolve_manual_entry_context(
        &entry_local_id,
        &problems_by_id,
        &source_map,
        &oj_known_keys,
        &oj_url_to_key,
        ManualTagMergeMode::Override,
    )
    .unwrap();
    assert_eq!(
        ctx_local_id.canonical_key,
        ("local".into(), "id:p-local".into())
    );

    let entry_local_url = TrainingLogEntry {
        url: Some(" HTTPS://Example.ORG/Task/42/ ".into()),
        title: Some("Some Title".into()),
        ..TrainingLogEntry::for_problem("2026-06-05T10:20:00Z", None, None, TrainingLogStatus::Todo)
    };
    let ctx_local_url = resolve_manual_entry_context(
        &entry_local_url,
        &problems_by_id,
        &source_map,
        &oj_known_keys,
        &oj_url_to_key,
        ManualTagMergeMode::Override,
    )
    .unwrap();
    assert_eq!(
        ctx_local_url.canonical_key,
        ("local".into(), "url:https://example.org/task/42".into())
    );

    let entry_local_title = TrainingLogEntry {
        title: Some("  Custom Problem  ".into()),
        ..TrainingLogEntry::for_problem("2026-06-05T10:25:00Z", None, None, TrainingLogStatus::Todo)
    };
    let ctx_local_title = resolve_manual_entry_context(
        &entry_local_title,
        &problems_by_id,
        &source_map,
        &oj_known_keys,
        &oj_url_to_key,
        ManualTagMergeMode::Override,
    )
    .unwrap();
    assert_eq!(
        ctx_local_title.canonical_key,
        ("local".into(), "title:custom problem".into())
    );

    let entry_empty =
        TrainingLogEntry::for_problem("2026-06-05T10:30:00Z", None, None, TrainingLogStatus::Todo);
    assert!(
        resolve_manual_entry_context(
            &entry_empty,
            &problems_by_id,
            &source_map,
            &oj_known_keys,
            &oj_url_to_key,
            ManualTagMergeMode::Override,
        )
        .is_none()
    );
}

#[test]
fn query_submissions_10k_benchmark_and_explain_query_plan() {
    use crate::{DifficultyResolver, query_submissions_with_resolver};

    let mut db = SyncDb::open_in_memory().unwrap();
    let base_ts = ymd_to_unix_secs(2025, 1, 1);

    let mut cf_subs = Vec::with_capacity(7_000);
    for i in 0..7_000 {
        let prob_num = 1000 + (i % 350);
        let key = format!("{prob_num}A");
        let verdict = if i % 3 == 0 { "AC" } else { "WA" };
        cf_subs.push(make_sub(
            "codeforces",
            &format!("cf-{i:05}"),
            &key,
            &format!("{key} - Problem {prob_num}"),
            Some(800 + ((i % 20) as i64) * 100),
            &["dp", "math", "greedy", "graphs", "implementation"],
            verdict,
            base_ts + (i as i64) * 30,
        ));
    }
    db.upsert_submissions("codeforces", &cf_subs, "2026-12-09T01:00:00Z")
        .unwrap();

    let mut ac_subs = Vec::with_capacity(3_000);
    for i in 0..3_000 {
        let prob_num = 200 + (i % 150);
        let key = format!("abc{prob_num}_a");
        let verdict = if i % 2 == 0 { "AC" } else { "WA" };
        ac_subs.push(make_sub(
            "atcoder",
            &format!("ac-{i:05}"),
            &key,
            &format!("AtCoder {prob_num}"),
            Some(400 + ((i % 15) as i64) * 100),
            &["implementation", "math", "binary search"],
            verdict,
            base_ts + (i as i64) * 45,
        ));
    }
    db.upsert_submissions("atcoder", &ac_subs, "2026-12-09T01:00:00Z")
        .unwrap();

    // Verify SQLite EXPLAIN QUERY PLAN uses the expected indexes.
    let problem_plan = db
        .explain_submissions_page_plan(Some("codeforces"), Some("1000A"), None, Some(50), Some(0))
        .unwrap();
    let problem_plan_joined = problem_plan.join(" | ");
    assert!(
        problem_plan_joined.contains("idx_oj_submissions_lower_pk"),
        "expected single-problem query to use idx_oj_submissions_lower_pk, got: {problem_plan_joined}"
    );

    let platform_time_plan = db
        .explain_submissions_page_plan(Some("codeforces"), None, None, Some(50), Some(0))
        .unwrap();
    let platform_time_plan_joined = platform_time_plan.join(" | ");
    assert!(
        platform_time_plan_joined.contains("idx_oj_submissions_platform_time"),
        "expected paginated platform timeline query to use idx_oj_submissions_platform_time, got: {platform_time_plan_joined}"
    );

    // Measure baseline full-platform scan vs post-fix indexed queries.
    let resolver = DifficultyResolver::from_builtin();
    let iterations = 5u32;

    let baseline_start = Instant::now();
    for _ in 0..iterations {
        let all = db.list_submissions(Some("codeforces")).unwrap();
        assert_eq!(all.len(), 7_000);
    }
    let baseline_elapsed = baseline_start.elapsed() / iterations;

    let single_start = Instant::now();
    for _ in 0..iterations {
        let page = query_submissions_with_resolver(
            &db,
            None,
            &SubmissionsQuery {
                by_problem: false,
                platform: Some("codeforces".into()),
                problem_key: Some("1000a".into()),
                limit: Some(50),
                offset: Some(0),
                ..Default::default()
            },
            &resolver,
        )
        .unwrap();
        assert_eq!(page.total, 20);
        assert_eq!(page.items.len(), 20);
        assert!(page.items.iter().all(|r| r.solved));
    }
    let single_elapsed = single_start.elapsed() / iterations;

    let timeline_start = Instant::now();
    for _ in 0..iterations {
        let page = query_submissions_with_resolver(
            &db,
            None,
            &SubmissionsQuery {
                by_problem: false,
                platform: Some("codeforces".into()),
                limit: Some(50),
                offset: Some(0),
                ..Default::default()
            },
            &resolver,
        )
        .unwrap();
        assert_eq!(page.total, 7_000);
        assert_eq!(page.items.len(), 50);
    }
    let timeline_elapsed = timeline_start.elapsed() / iterations;

    eprintln!(
        "10k oj_submissions benchmark (avg of {iterations}): baseline list_submissions={baseline_elapsed:?}, single_problem={single_elapsed:?}, paginated_timeline={timeline_elapsed:?}"
    );
    assert!(
        single_elapsed < baseline_elapsed,
        "expected single-problem query ({single_elapsed:?}) to be faster than full scan ({baseline_elapsed:?})"
    );
    assert!(
        timeline_elapsed < baseline_elapsed,
        "expected paginated timeline query ({timeline_elapsed:?}) to be faster than full scan ({baseline_elapsed:?})"
    );
}

#[test]
fn contest_group_note_preserved_on_clear_log_and_reset_in_resolved_state() {
    use crate::{practice_log_items, set_practice_status};
    use xcpc_domain::{encode_contest_group_note, parse_contest_group_note};

    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    let db = SyncDb::open_in_memory().unwrap();

    let note = encode_contest_group_note("codeforces", "1999", "Codeforces Round 964");
    let initial = TrainingLogEntry {
        title: Some("Slavic's Exam".into()),
        note: Some(note.clone()),
        ..TrainingLogEntry::for_problem(
            "2026-06-05T16:00:00Z",
            None,
            Some(ProblemSource {
                platform: "codeforces".into(),
                id: "1999D".into(),
                url: None,
                difficulty: None,
            }),
            TrainingLogStatus::Todo,
        )
    };
    ws.append_training_log(&initial).unwrap();

    // Non-clear status change preserves contest_group in practice_log_items.
    assert!(
        set_practice_status(&db, &ws, "codeforces:1999d", TrainingLogStatus::Attempted).unwrap()
    );
    let items = practice_log_items(&db, &ws).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].contest_id.as_deref(), Some("1999"));
    assert_eq!(
        items[0].contest_name.as_deref(),
        Some("Codeforces Round 964")
    );

    // Clear event preserves the contest_group note on the appended log entry while clearing active state.
    assert!(set_practice_status(&db, &ws, "codeforces:1999d", TrainingLogStatus::Clear).unwrap());
    let logs = ws.read_training_logs_arc().unwrap();
    let clear_entry = logs.last().unwrap();
    assert_eq!(clear_entry.status, TrainingLogStatus::Clear);
    assert_eq!(
        clear_entry
            .note
            .as_deref()
            .and_then(parse_contest_group_note),
        Some((
            "codeforces".into(),
            "1999".into(),
            "Codeforces Round 964".into()
        ))
    );
    assert!(practice_log_items(&db, &ws).unwrap().is_empty());

    // Re-adding without a contest_group note starts clean with no stale contest_group.
    let readded = TrainingLogEntry {
        title: Some("Slavic's Exam".into()),
        ..TrainingLogEntry::for_problem(
            "2026-06-06T16:00:00Z",
            None,
            Some(ProblemSource {
                platform: "codeforces".into(),
                id: "1999D".into(),
                url: None,
                difficulty: None,
            }),
            TrainingLogStatus::Todo,
        )
    };
    ws.append_training_log(&readded).unwrap();
    let readded_items = practice_log_items(&db, &ws).unwrap();
    assert_eq!(readded_items.len(), 1);
    assert_eq!(readded_items[0].contest_id, None);
    assert_eq!(readded_items[0].contest_name, None);
}

#[test]
fn dashboard_and_submissions_with_index_match_fallback_across_overlapping_days_and_filters() {
    use crate::{
        DifficultyResolver, compute_training_dashboard_with_index, query_submissions_with_index,
    };
    use xcpc_storage::WorkspaceIndex;

    let tmp = TempDir::new().unwrap();
    let ws_dir = tmp.path().join("ws");
    init_workspace(&ws_dir).unwrap();
    let ws = Workspace::open(&ws_dir, false).unwrap();
    ws.create_problem("p-cf-a", "CF 1900A Library").unwrap();
    ws.create_problem("p-local-only", "Local Only Prob")
        .unwrap();
    ws.write(
        "problems/p-cf-a/problem.toml",
        b"title = \"CF 1900A Library\"\ndifficulty = 3\ntags = [\"dp\", \"greedy\"]\n\n[[source]]\nplatform = \"codeforces\"\nid = \"1900A\"\n",
    )
    .unwrap();
    ws.write(
        "problems/p-local-only/problem.toml",
        b"title = \"Local Only Prob\"\ndifficulty = 4\ntags = [\"graphs\"]\n",
    )
    .unwrap();

    let mut db = SyncDb::open(tmp.path()).unwrap();
    // Seed OJ submissions:
    // - codeforces 1900A has AC on 2026-06-02 AND 2026-06-05 (multiple OJ AC days!)
    // - codeforces 1900B is unsolved (WA only)
    // - atcoder abc300_a is AC (OJ-only)
    db.upsert_submissions(
        "codeforces",
        &[
            make_sub(
                "codeforces",
                "s1",
                "1900A",
                "Cover in Water",
                Some(1400),
                &["greedy"],
                "AC",
                1_780_358_400, // 2026-06-02T00:00:00Z
            ),
            make_sub(
                "codeforces",
                "s2",
                "1900A",
                "Cover in Water",
                None,
                &[],
                "AC",
                1_780_617_600, // 2026-06-05T00:00:00Z
            ),
            make_sub(
                "codeforces",
                "s3",
                "1900B",
                "Laura and Operations",
                Some(1200),
                &["math"],
                "WA",
                1_780_531_200, // 2026-06-04T00:00:00Z
            ),
        ],
        "2026-06-05T12:00:00Z",
    )
    .unwrap();
    db.upsert_submissions(
        "atcoder",
        &[make_sub(
            "atcoder",
            "s4",
            "abc300_a",
            "N-choice question",
            Some(400),
            &["implementation"],
            "AC",
            1_780_444_800, // 2026-06-03T00:00:00Z
        )],
        "2026-06-05T12:00:00Z",
    )
    .unwrap();

    // Local manual logs:
    // - Earlier local AC on p-cf-a (2026-06-01) overlaps with OJ AC on 2026-06-02 and 2026-06-05
    // - Local-only AC on p-local-only
    // - Cleared manual entry on codeforces:1900C
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-06-01T08:00:00Z",
        Some("p-cf-a".into()),
        None,
        TrainingLogStatus::Ac,
    ))
    .unwrap();
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-06-04T09:00:00Z",
        Some("p-local-only".into()),
        None,
        TrainingLogStatus::Ac,
    ))
    .unwrap();
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-06-04T10:00:00Z",
        None,
        Some(ProblemSource {
            platform: "codeforces".into(),
            id: "1900C".into(),
            url: None,
            difficulty: None,
        }),
        TrainingLogStatus::Todo,
    ))
    .unwrap();
    ws.append_training_log(&TrainingLogEntry::for_problem(
        "2026-06-04T11:00:00Z",
        None,
        Some(ProblemSource {
            platform: "codeforces".into(),
            id: "1900C".into(),
            url: None,
            difficulty: None,
        }),
        TrainingLogStatus::Clear,
    ))
    .unwrap();

    let index = WorkspaceIndex::scan(&ws).unwrap();
    let cfg = SyncConfig::default();
    let resolver = DifficultyResolver::from_builtin();

    // 1. Dashboard equivalence (indexed vs fallback).
    let dquery = TrainingDashboardQuery {
        window: TimeWindow::All,
        heatmap_year: Some(2026),
        tag_min_difficulty: None,
        platform: None,
        now_unix: Some(1_780_704_000),
    };
    let dash_fallback =
        compute_training_dashboard_with_index(&db, &cfg, Some(&ws), None, &dquery, &resolver)
            .unwrap();
    let dash_indexed = compute_training_dashboard_with_index(
        &db,
        &cfg,
        Some(&ws),
        Some(&index),
        &dquery,
        &resolver,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(&dash_indexed).unwrap(),
        serde_json::to_value(&dash_fallback).unwrap()
    );
    // Earlier local AC (2026-06-01) must replace both later OJ AC days (2026-06-02, 2026-06-05)
    // so 1900A is counted once on 2026-06-01, not on 06-02 or 06-05.
    assert_eq!(dash_indexed.kpi.total_ac, 3); // 1900A + abc300_a + p-local-only

    // 2. Submissions equivalence across by_problem filter & pagination matrix.
    let queries = vec![
        SubmissionsQuery {
            by_problem: true,
            ..Default::default()
        },
        SubmissionsQuery {
            by_problem: true,
            unsolved_only: true,
            ..Default::default()
        },
        SubmissionsQuery {
            by_problem: true,
            verdict: Some("AC".into()),
            limit: Some(2),
            offset: Some(1),
            ..Default::default()
        },
        SubmissionsQuery {
            by_problem: true,
            tag: Some("graphs".into()),
            ..Default::default()
        },
        SubmissionsQuery {
            by_problem: true,
            search: Some("laura".into()),
            ..Default::default()
        },
        SubmissionsQuery {
            by_problem: true,
            min_difficulty: Some(Difficulty::Medium),
            max_difficulty: Some(Difficulty::Hard),
            ..Default::default()
        },
        SubmissionsQuery {
            by_problem: false,
            limit: Some(2),
            offset: Some(1),
            ..Default::default()
        },
    ];
    for q in queries {
        let p_fallback = query_submissions_with_index(&db, Some(&ws), None, &q, &resolver).unwrap();
        let p_indexed =
            query_submissions_with_index(&db, Some(&ws), Some(&index), &q, &resolver).unwrap();
        assert_eq!(
            serde_json::to_value(&p_indexed).unwrap(),
            serde_json::to_value(&p_fallback).unwrap(),
            "mismatch for query {q:?}"
        );
    }
}
