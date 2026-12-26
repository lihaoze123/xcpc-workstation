//! Reproducible benchmark measuring baseline (uncached + VP double-load) vs post-fix
//! (shared bounded `BoardMemoryCache` on `State` + single-load VP) latency and `BoardCache::read`
//! counts across 20 warm team timeline and 20 warm Virtual Participation calls on a 500-team,
//! 5,000-run contest.
//!
//! Run with:
//! ```bash
//! cargo run --release --example bench_board_cache -p xcpc-app
//! ```

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use xcpc_app::State;
use xcpc_info::{
    BoardContestData, BoardContestMeta, BoardRun, BoardRunStatus, BoardTeam, InfoService,
    LOCAL_BOARD_SOURCE_ID,
};

const TEAMS: usize = 500;
const RUNS: usize = 5_000;
const WARM_CALLS: usize = 20;

fn build_synthetic_contest() -> BoardContestData {
    let problem_labels: Vec<String> = (0..12)
        .map(|i| ((b'A' + i as u8) as char).to_string())
        .collect();
    let teams: Vec<BoardTeam> = (0..TEAMS)
        .map(|i| BoardTeam {
            team_id: format!("team-{i:04}"),
            name: format!("Team {i:04} — University Squad"),
            organization: Some(format!("University {:03}", i % 100)),
            members: vec![
                format!("Alice {i}"),
                format!("Bob {i}"),
                format!("Carol {i}"),
            ],
            groups: vec!["official".to_string()],
        })
        .collect();

    let runs: Vec<BoardRun> = (0..RUNS)
        .map(|i| {
            let team_idx = i % TEAMS;
            let problem_index = (i / TEAMS) % 12;
            let status = if i % 4 == 0 {
                BoardRunStatus::Ac
            } else {
                BoardRunStatus::Wa
            };
            BoardRun {
                run_id: format!("run-{i:05}"),
                team_id: format!("team-{team_idx:04}"),
                problem_index,
                timestamp_seconds: ((i as u64) * 3) % 18_000,
                status,
            }
        })
        .collect();

    let mut groups = BTreeMap::new();
    groups.insert("official".to_string(), "Official".to_string());

    BoardContestData {
        meta: BoardContestMeta {
            id: format!("{LOCAL_BOARD_SOURCE_ID}::bench-500t-5000r"),
            source_id: LOCAL_BOARD_SOURCE_ID.to_string(),
            title: "Benchmark Contest (500 teams, 5,000 runs)".to_string(),
            year: Some(2026),
            group: vec!["Benchmark".to_string()],
            short_title: Some("Bench".to_string()),
            index_order: Some(0),
            start_time: Some(1_760_000_000),
            duration_seconds: 18_000,
            frozen_seconds: 3_600,
            problem_count: 12,
            problem_labels,
            penalty_minutes: 20,
            medals: None,
            groups,
            data_url: None,
            extra: BTreeMap::new(),
        },
        teams,
        runs,
    }
}

fn percentile(sorted: &[Duration], pct: f64) -> Duration {
    if sorted.is_empty() {
        return Duration::ZERO;
    }
    let rank = ((pct / 100.0) * sorted.len() as f64).ceil() as usize;
    let idx = rank.saturating_sub(1).min(sorted.len() - 1);
    sorted[idx]
}

fn format_ms(d: Duration) -> String {
    format!("{:.3} ms", d.as_secs_f64() * 1_000.0)
}

fn main() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let data_dir = std::env::temp_dir().join(format!(
        "xcpc-bench-board-cache-{}-{nonce}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&data_dir);
    std::fs::create_dir_all(&data_dir).unwrap();

    // Seed info.db + .json.gz blob with a 500-team, 5,000-run contest and a VP session.
    let db_path = data_dir.join(xcpc_info::DB_FILENAME);
    let seed_svc = InfoService::open(&db_path).unwrap();
    let source = seed_svc
        .upsert_plugin_source(
            "bench",
            "boards",
            xcpc_info::SourceKind::PluginBoard,
            "Benchmark Boards",
            None,
            true,
        )
        .unwrap();
    let mut contest = build_synthetic_contest();
    contest.meta.source_id = source.id.clone();
    contest.meta.id = format!("{}::bench-500t-5000r", source.id);
    let contest_id = contest.meta.id.clone();
    seed_svc.ingest_plugin_board_data(&contest).unwrap();
    let ws_dir = data_dir.join("ws");
    xcpc_storage::init_workspace(&ws_dir).unwrap();
    let ws = xcpc_storage::Workspace::open(&ws_dir, false).unwrap();
    let vp_session = xcpc_app::vp_store::start_vp(
        &ws,
        &seed_svc,
        &contest_id,
        "BenchVPTeam",
        true,
        xcpc_info::BoardRuleSet::Original,
    )
    .unwrap();
    xcpc_app::vp_store::add_vp_run(
        &ws,
        &vp_session.id,
        0,
        900,
        BoardRunStatus::Ac,
        Some("manual"),
        None,
    )
    .unwrap();
    xcpc_app::vp_store::add_vp_run(
        &ws,
        &vp_session.id,
        1,
        2400,
        BoardRunStatus::Ac,
        Some("manual"),
        None,
    )
    .unwrap();
    drop(seed_svc);

    // -------------------------------------------------------------------------
    // Baseline (pre-fix behavior): ephemeral InfoService per call (no shared
    // cache across calls) + VP double-load (loads blob once, discards, then
    // loads again in compute_vp_standings_from_session).
    // -------------------------------------------------------------------------
    let mut base_tl_times = Vec::with_capacity(WARM_CALLS);
    let mut base_tl_reads = 0u64;
    for i in 0..WARM_CALLS {
        let team_id = format!("team-{:04}", i % TEAMS);
        let start = Instant::now();
        let svc = InfoService::open(&db_path).unwrap();
        let _ = svc
            .get_team_timeline(&contest_id, &team_id, None, false)
            .unwrap();
        base_tl_reads += svc.shared_board_cache().disk_read_count();
        base_tl_times.push(start.elapsed());
    }
    base_tl_times.sort();

    let mut base_vp_times = Vec::with_capacity(WARM_CALLS);
    let mut base_vp_reads = 0u64;
    for _ in 0..WARM_CALLS {
        let start = Instant::now();
        // Pre-fix: ensure_board_contest_data_loaded read disk & discarded, then vp_store read disk again.
        let svc1 = InfoService::open(&db_path).unwrap();
        let _ = svc1.load_board_contest_data(&contest_id, false).unwrap();
        base_vp_reads += svc1.shared_board_cache().disk_read_count();
        let svc2 = InfoService::open(&db_path).unwrap();
        let _ =
            xcpc_app::vp_store::compute_vp_standings(&ws, &svc2, &vp_session.id, None, None, None)
                .unwrap();
        base_vp_reads += svc2.shared_board_cache().disk_read_count();
        base_vp_times.push(start.elapsed());
    }
    base_vp_times.sort();

    // -------------------------------------------------------------------------
    // Post-fix: State with shared bounded BoardMemoryCache + single-load VP.
    // -------------------------------------------------------------------------
    let state = State::new_with_sources(Some(data_dir.clone()), Some(&ws_dir), &data_dir);
    // Warm up the shared cache with a single standings open (first user click).
    let warmup = state.info_get_board_standings(&contest_id, None, false, None, None, None, None);
    assert!(warmup.ok, "{:?}", warmup.error);

    let reads_before_tl = read_count(&state);
    let mut fix_tl_times = Vec::with_capacity(WARM_CALLS);
    for i in 0..WARM_CALLS {
        let team_id = format!("team-{:04}", i % TEAMS);
        let start = Instant::now();
        let res = state.info_get_board_team_timeline(&contest_id, &team_id, None, false);
        assert!(res.ok, "{:?}", res.error);
        fix_tl_times.push(start.elapsed());
    }
    let fix_tl_reads = read_count(&state) - reads_before_tl;
    fix_tl_times.sort();

    let reads_before_vp = read_count(&state);
    let mut fix_vp_times = Vec::with_capacity(WARM_CALLS);
    for _ in 0..WARM_CALLS {
        let start = Instant::now();
        let res = state.info_compute_vp_standings(&vp_session.id, None, None, None);
        assert!(res.ok, "{:?}", res.error);
        fix_vp_times.push(start.elapsed());
    }
    let fix_vp_reads = read_count(&state) - reads_before_vp;
    fix_vp_times.sort();

    println!("=== Board Cache Benchmark ({TEAMS} teams, {RUNS} runs, {WARM_CALLS} warm calls) ===");
    println!(
        "Timeline (baseline): p50 = {}, p95 = {}, BoardCache::read = {}",
        format_ms(percentile(&base_tl_times, 50.0)),
        format_ms(percentile(&base_tl_times, 95.0)),
        base_tl_reads,
    );
    println!(
        "Timeline (post-fix): p50 = {}, p95 = {}, BoardCache::read = {}",
        format_ms(percentile(&fix_tl_times, 50.0)),
        format_ms(percentile(&fix_tl_times, 95.0)),
        fix_tl_reads,
    );
    println!(
        "VP Standings (baseline): p50 = {}, p95 = {}, BoardCache::read = {}",
        format_ms(percentile(&base_vp_times, 50.0)),
        format_ms(percentile(&base_vp_times, 95.0)),
        base_vp_reads,
    );
    println!(
        "VP Standings (post-fix): p50 = {}, p95 = {}, BoardCache::read = {}",
        format_ms(percentile(&fix_vp_times, 50.0)),
        format_ms(percentile(&fix_vp_times, 95.0)),
        fix_vp_reads,
    );

    let _ = std::fs::remove_dir_all(&data_dir);
}

fn read_count(state: &State) -> u64 {
    state.board_cache_disk_read_count()
}
