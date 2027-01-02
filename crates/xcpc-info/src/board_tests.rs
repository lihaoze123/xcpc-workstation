use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::sync::Arc;
use std::time::Instant;

use rusqlite::Connection;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;

use crate::board_cache::BOARD_CACHE_DIRNAME;
use crate::board_engine::{StandingsOptions, VIRTUAL_TEAM_ID, compute_standings, team_timeline};
use crate::board_model::{
    BoardContestData, BoardContestMeta, BoardContestQuery, BoardMedal, BoardMedalConfig,
    BoardProblemCellStatus, BoardRuleSet, BoardRun, BoardRunStatus, BoardTeam, VpRun,
};
use crate::board_parsers::{
    import_local_board_from_path, normalize_run_timestamp_seconds, parse_clics_contest_json,
    parse_clics_event_feed, parse_srk_bytes, parse_xcpcio_contest, parse_xcpcio_contest_list,
};
use crate::db::{InfoDb, SCHEMA_VERSION};
use crate::error::{InfoError, Result};
use crate::fetch::{FetchOptions, FetchOutcome, Fetcher};
use crate::model::{SourceKind, SyncStatus};
use crate::security::sha256_hex;
use crate::service::InfoService;

struct MockFetcher {
    routes: HashMap<String, Vec<u8>>,
}

impl MockFetcher {
    fn new(pairs: Vec<(&str, &str)>) -> Self {
        let mut routes = HashMap::new();
        for (k, v) in pairs {
            routes.insert(k.to_string(), v.as_bytes().to_vec());
        }
        Self { routes }
    }
}

impl Fetcher for MockFetcher {
    fn fetch(&self, url: &str, _opts: &FetchOptions) -> Result<FetchOutcome> {
        let Some(body) = self.routes.get(url) else {
            return Err(InfoError::Http(format!("404 mock not found: {url}")));
        };
        Ok(FetchOutcome::Ok {
            body: body.clone(),
            body_hash: sha256_hex(body),
            content_type: Some("application/json".to_string()),
            etag: None,
            last_modified: None,
            final_url: url.to_string(),
        })
    }
}

const SAMPLE_SRK_JSON: &str = r#"{
  "type": "general",
  "version": "0.3.14",
  "customExtensionField": { "preserved": true },
  "contest": {
    "title": { "fallback": "2024 ICPC Nanjing Regional", "text": { "zh-CN": "2024 ICPC 南京区域赛" } },
    "startAt": "2024-11-03T01:00:00Z",
    "duration": [5, "h"],
    "frozenDuration": [1, "h"],
    "refLinks": [{ "title": "Official", "link": "https://example.org" }]
  },
  "problems": [
    { "alias": "A" },
    { "alias": "B" },
    { "alias": "C" }
  ],
  "series": [
    {
      "title": "Official",
      "segments": [
        { "count": 1, "style": "gold", "title": "Gold" },
        { "count": 1, "style": "silver", "title": "Silver" },
        { "count": 1, "style": "bronze", "title": "Bronze" }
      ]
    }
  ],
  "markers": [
    { "id": "girl", "label": "女队" }
  ],
  "rows": [
    {
      "user": {
        "id": "t1",
        "name": "Alpha",
        "organization": "PKU",
        "teamMembers": [{ "name": "Alice" }, { "name": "Bob" }],
        "official": true
      },
      "statuses": [
        { "result": "FB", "tries": 1, "time": [12, "min"] },
        { "result": "AC", "tries": 3, "time": [80, "min"] },
        { "result": "RJ", "tries": 2 }
      ]
    },
    {
      "user": {
        "id": "t2",
        "name": "Beta",
        "organization": "THU",
        "markers": ["girl"],
        "official": true
      },
      "statuses": [
        { "result": "AC", "tries": 1, "time": [20, "min"] },
        { "result": "?", "tries": 1, "time": [260, "min"] },
        null
      ]
    },
    {
      "user": {
        "id": "t3",
        "name": "Gamma",
        "organization": "ZJU",
        "official": true
      },
      "statuses": [
        { "result": "AC", "tries": 2, "time": [50, "min"] },
        null,
        null
      ]
    }
  ]
}"#;

#[test]
fn parse_srk_v0314_preserves_unknown_fields_and_reconstructs_runs() {
    let data = parse_srk_bytes(
        SAMPLE_SRK_JSON.as_bytes(),
        "local:boards",
        Some("nanjing-2024"),
    )
    .expect("parse srk");

    assert_eq!(data.meta.id, "local:boards::nanjing-2024");
    assert_eq!(data.meta.title, "2024 ICPC 南京区域赛");
    assert_eq!(data.meta.year, Some(2024));
    // Native parsers never guess a browse path from the title.
    assert!(data.meta.group.is_empty());
    assert_eq!(data.meta.short_title, None);
    assert_eq!(data.meta.duration_seconds, 18_000);
    assert_eq!(data.meta.frozen_seconds, 3_600);
    assert_eq!(data.meta.problem_labels, vec!["A", "B", "C"]);
    assert_eq!(
        data.meta.medals,
        Some(BoardMedalConfig::Count {
            gold: 1,
            silver: 1,
            bronze: 1
        })
    );
    assert!(data.meta.extra.contains_key("customExtensionField"));
    assert_eq!(
        data.meta.extra.get("srk_version").and_then(|v| v.as_str()),
        Some("0.3.14")
    );
    assert_eq!(data.teams.len(), 3);
    assert_eq!(data.teams[0].members, vec!["Alice", "Bob"]);
    assert!(data.teams[1].groups.contains(&"girl".to_string()));

    // Standings check: t1 has 2 solved (12 + 80 + 2*20 = 132 penalty), t2 has 1 solved (20m), t3 has 1 solved (50 + 20 = 70m)
    let standings = compute_standings(&data, &StandingsOptions::default());
    assert_eq!(standings.rows.len(), 3);
    assert_eq!(standings.rows[0].team_id, "t1");
    assert_eq!(standings.rows[0].solved, 2);
    assert_eq!(standings.rows[0].penalty_minutes, 132);
    assert_eq!(standings.rows[0].medal, Some(BoardMedal::Gold));
    assert!(standings.rows[0].cells[0].is_first_blood);
    assert_eq!(standings.rows[0].cells[1].attempts, 2);

    assert_eq!(standings.rows[1].team_id, "t2");
    assert_eq!(standings.rows[1].medal, Some(BoardMedal::Silver));
    assert_eq!(
        standings.rows[1].cells[1].status,
        BoardProblemCellStatus::Frozen
    );

    assert_eq!(standings.rows[2].team_id, "t3");
    assert_eq!(standings.rows[2].penalty_minutes, 70);
    assert_eq!(standings.rows[2].medal, Some(BoardMedal::Bronze));
}

#[test]
fn xcpcio_contest_list_and_lenient_dialect_parsing() {
    let list_json = r#"{
      "icpc": {
        "2024": {
          "nanjing": {
            "config": {
              "contest_name": "49th ICPC Nanjing",
              "start_time": 1730595600,
              "end_time": 1730613600,
              "frozen_time": 3600,
              "problem_quantity": 13
            },
            "board_link": "/icpc/2024/nanjing"
          }
        }
      }
    }"#;
    let metas = parse_xcpcio_contest_list(
        list_json.as_bytes(),
        "xcpcio:abc",
        Some("https://board.xcpcio.com/data/index/contest_list.json"),
    )
    .expect("parse contest_list");
    assert_eq!(metas.len(), 1);
    assert_eq!(metas[0].id, "xcpcio:abc::icpc/2024/nanjing");
    assert_eq!(metas[0].year, Some(2024));
    assert!(metas[0].group.is_empty());
    assert_eq!(
        metas[0].data_url.as_deref(),
        Some("https://board.xcpcio.com/data/icpc/2024/nanjing")
    );

    // Dialect edge cases: ms timestamps, array team.json, status aliases, medal ratio, same-timestamp runs
    let config_json = r#"{
      "contest_name": { "zh_CN": "2025 CCPC 模拟赛" },
      "start_time": 1730595600000,
      "end_time": 1730613600000,
      "frozen_time": 3600000,
      "thaw_time": "2025-11-03T07:00:00Z",
      "penalty": 1200,
      "problem_id": ["A", "B", "C"],
      "group": { "official": "正式队", "girl": { "name": "女队" } },
      "medal": { "official": { "gold": 0.1, "silver": 0.2, "bronze": 0.3 } }
    }"#;
    let team_json = r#"[
      { "team_id": 101, "name": "Team One", "organization": { "name": "FDU" }, "members": "A, B, C", "official": 1 },
      { "id": "102", "name": "Team Two", "organization": "SJTU", "members": ["X", "Y"], "official": true, "girl": true },
      { "id": "103", "name": "Team Three", "organization_id": "7", "group": ["official"], "members": [{ "name": { "fallback_lang": "zh-CN", "texts": { "zh-CN": "张三" } } }, { "name": "Li" }] }
    ]"#;
    let run_json = r#"[
      { "submission_id": 1, "team_id": 101, "problem_id": "A", "timestamp": 600000, "status": "WRONG_ANSWER" },
      { "submission_id": 2, "team_id": 101, "problem_id": 0, "timestamp": 600000, "status": "CORRECT" },
      { "submission_id": 3, "team_id": "102", "problem_id": "B", "timestamp": 1730596800, "status": "COMPILATION_ERROR" },
      { "submission_id": 4, "team_id": "102", "problem_id": "B", "timestamp": 1730597400000, "status": "ACCEPTED" },
      { "submission_id": 5, "team_id": "102", "problem_id": "C", "timestamp": 15000, "status": "FROZEN" }
    ]"#;

    let data = parse_xcpcio_contest(
        config_json.as_bytes(),
        team_json.as_bytes(),
        run_json.as_bytes(),
        "xcpcio:abc",
        "ccpc-2025",
    )
    .expect("parse xcpcio contest");

    assert_eq!(data.meta.title, "2025 CCPC 模拟赛");
    assert_eq!(data.meta.duration_seconds, 18_000);
    assert_eq!(data.meta.frozen_seconds, 3_600);
    assert_eq!(data.meta.penalty_minutes, 20);
    assert_eq!(data.teams.len(), 3);
    assert_eq!(data.teams[0].organization.as_deref(), Some("FDU"));
    assert_eq!(data.teams[0].members, vec!["A", "B", "C"]);
    // XCPCIO 2026+: members as objects with localized names
    assert_eq!(data.teams[2].members, vec!["张三", "Li"]);
    assert_eq!(data.runs.len(), 5);
    // Relative ms (600_000 -> 600s), same-timestamp order preserved (WA before AC)
    assert_eq!(data.runs[0].timestamp_seconds, 600);
    assert_eq!(data.runs[0].status, BoardRunStatus::Wa);
    assert_eq!(data.runs[1].timestamp_seconds, 600);
    assert_eq!(data.runs[1].status, BoardRunStatus::Ac);
    // Absolute unix s & ms -> relative to start_time 1730595600
    assert_eq!(data.runs[2].timestamp_seconds, 1200);
    assert_eq!(data.runs[2].status, BoardRunStatus::Ce);
    assert_eq!(data.runs[3].timestamp_seconds, 1800);
    assert_eq!(data.runs[3].status, BoardRunStatus::Ac);
    // Contest-wide relative ms inferred from 600_000 -> 15_000 ms normalizes to 15s + FROZEN -> Pending
    assert_eq!(data.runs[4].timestamp_seconds, 15);
    assert_eq!(data.runs[4].status, BoardRunStatus::Pending);

    // Heuristic ns normalization
    assert_eq!(
        normalize_run_timestamp_seconds(3_600_000_000_000, Some(1_730_595_600), 18_000),
        3_600
    );

    let standings = compute_standings(&data, &StandingsOptions::default());
    // Team 101: 1 solved at 10m + 20m penalty = 30m
    // Team 102: 1 solved at 30m + 0m CE penalty = 30m, but 101 has earlier last_ac_seconds (600 < 1800)
    assert_eq!(standings.rows[0].team_id, "101");
    assert_eq!(standings.rows[0].penalty_minutes, 30);
    assert_eq!(standings.rows[1].team_id, "102");
    assert_eq!(standings.rows[1].penalty_minutes, 30);
}

#[test]
fn clics_remote_api_and_ndjson_event_feed() {
    let base = "https://judge.example.org/api/v4";
    let fetcher = Arc::new(MockFetcher::new(vec![
        (
            "https://judge.example.org/api/v4/contests",
            r#"[{"id":"wf2025","formal_name":"ICPC World Finals 2025","start_time":"2025-09-01T08:00:00Z","duration":"5:00:00","scoreboard_freeze_duration":"1:00:00","penalty_time":20}]"#,
        ),
        (
            "https://judge.example.org/api/v4/contests/wf2025",
            r#"{"id":"wf2025","formal_name":"ICPC World Finals 2025","start_time":"2025-09-01T08:00:00Z","duration":"5:00:00","scoreboard_freeze_duration":"1:00:00","penalty_time":20}"#,
        ),
        (
            "https://judge.example.org/api/v4/contests/wf2025/problems",
            r#"[{"id":"p1","label":"A","ordinal":0},{"id":"p2","label":"B","ordinal":1}]"#,
        ),
        (
            "https://judge.example.org/api/v4/contests/wf2025/groups",
            r#"[{"id":"g1","name":"Official"}]"#,
        ),
        (
            "https://judge.example.org/api/v4/contests/wf2025/organizations",
            r#"[{"id":"o1","formal_name":"MIT"}]"#,
        ),
        (
            "https://judge.example.org/api/v4/contests/wf2025/teams",
            r#"[{"id":"t1","display_name":"MIT 1","organization_id":"o1","group_ids":["g1"]}]"#,
        ),
        (
            "https://judge.example.org/api/v4/contests/wf2025/submissions",
            r#"[{"id":"s1","team_id":"t1","problem_id":"p1","contest_time":"0:15:30.123"},{"id":"s2","team_id":"t1","problem_id":"p2","contest_time":"1:00:00.000"}]"#,
        ),
        (
            "https://judge.example.org/api/v4/contests/wf2025/judgements",
            r#"[{"id":"j1","submission_id":"s1","judgement_type_id":"WA","valid":false},{"id":"j2","submission_id":"s1","judgement_type_id":"AC","valid":true},{"id":"j3","submission_id":"s2","judgement_type_id":"TLE","valid":true}]"#,
        ),
    ]));

    let db = InfoDb::open_in_memory().unwrap();
    let mut svc = InfoService::with_fetcher(db, fetcher);
    let src = svc
        .add_board_source(SourceKind::ClicsBoard, base, Some("DOMjudge"), None)
        .expect("add clics source");
    let sync = svc.sync_source(&src.id, true).expect("sync clics");
    assert_eq!(sync.status, SyncStatus::Updated);
    assert_eq!(sync.items_upserted, 1);

    let list = svc
        .list_board_contests(&BoardContestQuery::default())
        .expect("list contests");
    assert_eq!(list.len(), 1);
    let cid = &list[0].id;

    let data = svc
        .load_board_contest_data(cid, false)
        .expect("lazy fetch clics");
    assert_eq!(data.meta.title, "ICPC World Finals 2025");
    assert_eq!(data.teams[0].organization.as_deref(), Some("MIT"));
    assert_eq!(data.runs.len(), 2);
    assert_eq!(data.runs[0].status, BoardRunStatus::Ac);
    assert_eq!(data.runs[0].timestamp_seconds, 930);
    assert_eq!(data.runs[1].status, BoardRunStatus::Tle);

    // NDJSON event-feed fallback
    let ndjson = concat!(
        r#"{"type":"contest","id":"c1","data":{"id":"c1","name":"Campus 2026","duration":"5:00:00"}}"#,
        "\n",
        r#"{"type":"problems","id":"p1","data":{"id":"p1","label":"A","ordinal":0}}"#,
        "\n",
        r#"{"type":"teams","id":"t1","data":{"id":"t1","name":"LocalTeam"}}"#,
        "\n",
        r#"{"type":"teams","id":"t2","data":{"id":"t2","name":"DeletedTeam"}}"#,
        "\n",
        r#"{"type":"teams","id":"t2","op":"delete","data":null}"#,
        "\n",
        r#"{"type":"submissions","id":"s1","data":{"id":"s1","team_id":"t1","problem_id":"p1","contest_time":"0:10:00"}}"#,
        "\n",
        r#"{"type":"judgements","id":"j1","data":{"id":"j1","submission_id":"s1","judgement_type_id":"AC","valid":true}}"#,
        "\n",
    );
    let parsed = parse_clics_event_feed(ndjson.as_bytes(), "local:boards").expect("parse ndjson");
    assert_eq!(parsed.teams.len(), 1);
    assert_eq!(parsed.teams[0].team_id, "t1");
    assert_eq!(parsed.runs.len(), 1);
    assert_eq!(parsed.runs[0].status, BoardRunStatus::Ac);
}

#[test]
fn local_import_auto_detect_and_zip_slip_rejection() {
    let tmp = TempDir::new().unwrap();

    // 1. Safe XCPCIO ZIP with wrapper folder
    let safe_zip = tmp.path().join("xcpcio-demo.zip");
    {
        let file = File::create(&safe_zip).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = SimpleFileOptions::default();
        zip.start_file("wrapper/config.json", opts).unwrap();
        zip.write_all(br#"{"contest_name":"ZIP Demo","problem_id":["A","B"]}"#)
            .unwrap();
        zip.start_file("wrapper/team.json", opts).unwrap();
        zip.write_all(br#"{"t1":{"name":"ZipTeam"}}"#).unwrap();
        zip.start_file("wrapper/run.json", opts).unwrap();
        zip.write_all(br#"[{"team_id":"t1","problem_id":0,"timestamp":300,"status":"AC"}]"#)
            .unwrap();
        zip.finish().unwrap();
    }
    let imported =
        import_local_board_from_path(&safe_zip, "local:boards").expect("import safe zip");
    assert_eq!(imported.meta.title, "ZIP Demo");
    assert_eq!(imported.runs.len(), 1);

    // 2. Zip Slip attack must be rejected!
    let evil_zip = tmp.path().join("evil.zip");
    {
        let file = File::create(&evil_zip).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = SimpleFileOptions::default();
        zip.start_file("../escape.json", opts).unwrap();
        zip.write_all(b"{}").unwrap();
        zip.finish().unwrap();
    }
    let err = import_local_board_from_path(&evil_zip, "local:boards").unwrap_err();
    assert!(
        matches!(err, InfoError::Validation(_)),
        "expected Validation error for Zip Slip, got {err:?}"
    );

    // 3. Direct .srk.json file import via InfoService
    let srk_path = tmp.path().join("nanjing.srk.json");
    fs::write(&srk_path, SAMPLE_SRK_JSON).unwrap();
    let svc = InfoService::open(tmp.path().join("info.db")).unwrap();
    let summary = svc.import_local_board(&srk_path).expect("import local srk");
    assert!(summary.is_cached);
    assert_eq!(summary.title, "2024 ICPC 南京区域赛");
}

#[test]
fn standings_engine_freeze_rulesets_filters_and_virtual_team() {
    let meta = BoardContestMeta {
        id: "test::c1".to_string(),
        source_id: "test".to_string(),
        title: "Ruleset Test".to_string(),
        year: Some(2026),
        group: Vec::new(),
        short_title: None,
        index_order: None,
        start_time: Some(1_700_000_000),
        duration_seconds: 18_000,
        frozen_seconds: 3_600,
        problem_count: 3,
        problem_labels: vec!["A".into(), "B".into(), "C".into()],
        penalty_minutes: 15, // custom original penalty
        medals: Some(BoardMedalConfig::Count {
            gold: 1,
            silver: 1,
            bronze: 1,
        }),
        groups: Default::default(),
        data_url: None,
        extra: Default::default(),
    };
    let teams = vec![
        BoardTeam {
            team_id: "t1".into(),
            name: "Alpha".into(),
            organization: Some("PKU".into()),
            members: vec![],
            groups: vec!["official".into()],
        },
        BoardTeam {
            team_id: "t2".into(),
            name: "Beta".into(),
            organization: Some("THU".into()),
            members: vec![],
            groups: vec!["official".into()],
        },
        BoardTeam {
            team_id: "t3".into(),
            name: "Star".into(),
            organization: Some("PKU".into()),
            members: vec![],
            groups: vec!["unofficial".into()],
        },
    ];
    // t1 solves A at 1m50s (110s) and B at 2m50s (170s) -> ICPC: 1 + 2 = 3m; CCPC2026: (110+170)/60 = 4m (280s)
    // t2 solves A at 1m10s (70s) and B at 2m10s (130s) -> ICPC: 1 + 2 = 3m; CCPC2026: (70+130)/60 = 3m (200s)
    // t2 also solves C during freeze at 15000s (>= 14400s)
    let runs = vec![
        BoardRun {
            run_id: "r1".into(),
            team_id: "t1".into(),
            problem_index: 0,
            timestamp_seconds: 110,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "r2".into(),
            team_id: "t1".into(),
            problem_index: 1,
            timestamp_seconds: 170,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "r3".into(),
            team_id: "t2".into(),
            problem_index: 0,
            timestamp_seconds: 70,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "r4".into(),
            team_id: "t2".into(),
            problem_index: 1,
            timestamp_seconds: 130,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "r5".into(),
            team_id: "t2".into(),
            problem_index: 2,
            timestamp_seconds: 15_000,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "r6".into(),
            team_id: "t3".into(),
            problem_index: 0,
            timestamp_seconds: 60,
            status: BoardRunStatus::Ac,
        },
    ];
    let data = BoardContestData { meta, teams, runs };

    // 1. Freeze active at cutoff = 16000 (< 18000): t2's C submission at 15000 is frozen!
    let frozen = compute_standings(
        &data,
        &StandingsOptions {
            cutoff_seconds: Some(16_000),
            apply_freeze: true,
            rule_set: BoardRuleSet::Icpc,
            group_filter: Some("official"),
            ..Default::default()
        },
    );
    assert!(frozen.is_frozen);
    assert_eq!(frozen.total_teams, 2); // unofficial t3 excluded
    let t2_row = frozen.rows.iter().find(|r| r.team_id == "t2").unwrap();
    assert_eq!(t2_row.solved, 2);
    assert_eq!(t2_row.cells[2].status, BoardProblemCellStatus::Frozen);
    assert_eq!(t2_row.cells[2].pending_attempts, 1);

    // 2. Compare ICPC vs CCPC 2026 penalty precision at cutoff = 1000
    let icpc = compute_standings(
        &data,
        &StandingsOptions {
            cutoff_seconds: Some(1000),
            rule_set: BoardRuleSet::Icpc,
            group_filter: Some("official"),
            ..Default::default()
        },
    );
    assert_eq!(icpc.rows[0].team_id, "t2"); // tie on 3m, broken by last_ac_seconds (130 < 170)
    assert_eq!(icpc.rows[0].penalty_minutes, 3);
    assert_eq!(icpc.rows[1].penalty_minutes, 3);

    let ccpc2026 = compute_standings(
        &data,
        &StandingsOptions {
            cutoff_seconds: Some(1000),
            rule_set: BoardRuleSet::Ccpc2026,
            group_filter: Some("official"),
            ..Default::default()
        },
    );
    assert_eq!(ccpc2026.rows[0].team_id, "t2");
    assert_eq!(ccpc2026.rows[0].penalty_minutes, 3); // (70+130)/60 = 3
    assert_eq!(ccpc2026.rows[1].team_id, "t1");
    assert_eq!(ccpc2026.rows[1].penalty_minutes, 4); // (110+170)/60 = 4

    // 3. Virtual team + display org filter preserves true rank
    let vruns = vec![VpRun {
        id: "v1".into(),
        session_id: "s1".into(),
        problem_index: 0,
        timestamp_seconds: 120,
        status: BoardRunStatus::Ac,
        source: "manual".into(),
        external_run_id: None,
    }];
    let with_vp = compute_standings(
        &data,
        &StandingsOptions {
            cutoff_seconds: None,
            apply_freeze: false,
            rule_set: BoardRuleSet::Icpc,
            group_filter: Some("official"),
            org_query: Some("pku"),
            virtual_team: Some(("MyVP", &vruns)),
            ..Default::default()
        },
    );
    // Display filter shows only PKU (t1), which is rank 2 behind THU (t2)
    assert_eq!(with_vp.rows.len(), 1);
    assert_eq!(with_vp.rows[0].team_id, "t1");
    assert_eq!(with_vp.rows[0].rank, Some(2));

    let vr = with_vp.virtual_row.as_ref().expect("virtual row");
    assert_eq!(vr.team_id, VIRTUAL_TEAM_ID);
    assert_eq!(vr.rank, Some(3));
    assert_eq!(vr.medal, Some(BoardMedal::Bronze));
    assert!(with_vp.virtual_next_medal.is_some());
    // Unsolved problems B (solve_rate 1.0) and C (solve_rate 0.5) sorted DESC
    assert_eq!(with_vp.upsolve_recommendations.len(), 2);
    assert_eq!(with_vp.upsolve_recommendations[0].problem_label, "B");
    assert_eq!(with_vp.upsolve_recommendations[1].problem_label, "C");

    // 4. Team timeline
    let tl = team_timeline(&data, "t2", Some(16_000), true);
    assert_eq!(tl.len(), 3);
    assert_eq!(tl[2].status, BoardRunStatus::Pending);
}

#[test]
fn standings_engine_perf_500_teams_5000_runs_under_50ms_debug() {
    let team_count = 500usize;
    let problem_count = 13usize;
    let run_count = 5_000usize;

    let mut meta = BoardContestMeta {
        id: "perf::c1".into(),
        source_id: "perf".into(),
        title: "Perf Contest".into(),
        year: Some(2026),
        group: Vec::new(),
        short_title: None,
        index_order: None,
        start_time: Some(1_700_000_000),
        duration_seconds: 18_000,
        frozen_seconds: 3_600,
        problem_count,
        problem_labels: Vec::new(),
        penalty_minutes: 20,
        medals: Some(BoardMedalConfig::Ratio {
            gold: 0.1,
            silver: 0.2,
            bronze: 0.3,
        }),
        groups: Default::default(),
        data_url: None,
        extra: Default::default(),
    };
    meta.ensure_problem_labels();

    let teams: Vec<BoardTeam> = (0..team_count)
        .map(|i| BoardTeam {
            team_id: format!("team-{i:04}"),
            name: format!("Team {i}"),
            organization: Some(format!("Univ {}", i % 80)),
            members: Vec::new(),
            groups: vec!["official".into()],
        })
        .collect();

    let runs: Vec<BoardRun> = (0..run_count)
        .map(|i| {
            let team_idx = (i * 37) % team_count;
            let prob_idx = (i * 13) % problem_count;
            let ts = ((i as u64) * 18_000) / (run_count as u64);
            let status = if i % 3 == 0 {
                BoardRunStatus::Ac
            } else if i % 7 == 0 {
                BoardRunStatus::Ce
            } else {
                BoardRunStatus::Wa
            };
            BoardRun {
                run_id: format!("r-{i}"),
                team_id: format!("team-{team_idx:04}"),
                problem_index: prob_idx,
                timestamp_seconds: ts,
                status,
            }
        })
        .collect();

    let data = BoardContestData { meta, teams, runs };
    let start = Instant::now();
    let standings = compute_standings(
        &data,
        &StandingsOptions {
            cutoff_seconds: Some(16_200),
            apply_freeze: true,
            rule_set: BoardRuleSet::Icpc,
            ..Default::default()
        },
    );
    let elapsed = start.elapsed();

    assert_eq!(standings.total_teams, 500);
    assert_eq!(standings.problem_stats.len(), 13);
    assert!(
        elapsed.as_millis() < 50,
        "500x5000 standings recomputation took {:?} (expected < 50ms in debug)",
        elapsed
    );
}

#[test]
fn sqlite_migration_v5_to_v6_cache_clear_and_full_vp_lifecycle() {
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("info.db");

    // Seed a v5 database first to verify clean v5 -> v6 migration
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE info_sources (
                id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL, url TEXT,
                plugin_id TEXT, enabled INTEGER NOT NULL DEFAULT 1, ttl_seconds INTEGER NOT NULL DEFAULT 1800,
                etag TEXT, last_modified TEXT, body_hash TEXT, last_synced_at INTEGER, last_error TEXT,
                consecutive_failures INTEGER NOT NULL DEFAULT 0, next_retry_at INTEGER,
                config_json TEXT, filter_json TEXT, created_at INTEGER NOT NULL
            );
            INSERT INTO info_sources (id, kind, name, url, created_at)
            VALUES ('feed:legacy', 'feed_url', 'Legacy Feed', 'https://example.org/rss', 1700000000);
            PRAGMA user_version = 5;
            "#,
        )
        .unwrap();
    }

    let mut svc = InfoService::open(&db_path).expect("migrate v5 -> latest");
    assert_eq!(svc.db().schema_version().unwrap(), SCHEMA_VERSION);
    assert_eq!(SCHEMA_VERSION, 13);
    assert!(svc.get_source("feed:legacy").unwrap().is_some());

    // Register plugin board source and ingest index + full data
    let psrc = svc
        .upsert_plugin_source(
            "rankland-index",
            "rankland",
            SourceKind::PluginBoard,
            "RankLand Index",
            Some(3600),
            true,
        )
        .expect("register plugin board source");
    let mut parsed = parse_srk_bytes(SAMPLE_SRK_JSON.as_bytes(), &psrc.id, Some("nj2024")).unwrap();
    parsed.meta.source_id = psrc.id.clone();

    let idx_sync = svc
        .ingest_plugin_board_index(&psrc.id, std::slice::from_ref(&parsed.meta))
        .expect("ingest plugin board index");
    assert_eq!(idx_sync.items_upserted, 1);

    let cached_summary = svc
        .ingest_plugin_board_data(&parsed)
        .expect("ingest plugin board data");
    assert!(cached_summary.is_cached);
    let expected_counts = crate::compute_problem_solved_counts(&parsed);
    assert_eq!(
        cached_summary.solved_counts.as_deref(),
        Some(expected_counts.as_slice())
    );
    let cache_dir = tmp.path().join(BOARD_CACHE_DIRNAME);
    assert!(cache_dir.is_dir());

    // Pure in-memory VP standings & finish computation against cached board data
    let session = crate::VpSession {
        id: "vp-test-1".to_owned(),
        contest_id: cached_summary.id.clone(),
        contest_title: cached_summary.title.clone(),
        team_name: "MyTeam".to_owned(),
        started_at: 1_700_000_000,
        ended_at: None,
        elapsed_seconds: 6_000,
        apply_freeze: true,
        rule_set: BoardRuleSet::Icpc,
        final_rank: None,
        final_medal: None,
        solved_count: 0,
        penalty_minutes: 0,
    };
    let runs = vec![
        VpRun {
            id: "run-1".to_owned(),
            session_id: session.id.clone(),
            problem_index: 0,
            timestamp_seconds: 900,
            status: BoardRunStatus::Wa,
            source: "manual".to_owned(),
            external_run_id: None,
        },
        VpRun {
            id: "run-2".to_owned(),
            session_id: session.id.clone(),
            problem_index: 0,
            timestamp_seconds: 1_200,
            status: BoardRunStatus::Ac,
            source: "manual".to_owned(),
            external_run_id: None,
        },
        VpRun {
            id: "run-3".to_owned(),
            session_id: session.id.clone(),
            problem_index: 1,
            timestamp_seconds: 5_000,
            status: BoardRunStatus::Ac,
            source: "manual".to_owned(),
            external_run_id: None,
        },
    ];

    // Live VP standings at elapsed=6000
    let live = svc
        .compute_vp_standings_from_session(&session, &runs, None, None, None)
        .unwrap();
    assert_eq!(live.cutoff_seconds, 6_000);
    let live_vr = live.virtual_row.as_ref().unwrap();
    assert_eq!(live_vr.solved, 2);

    // Finish VP -> unfreezes, locks rank/medal/solved/penalty, returns upsolve recommendations
    let finished = svc
        .compute_vp_finish_from_session(&session, &runs, Some(18_000))
        .unwrap();
    assert!(finished.session.ended_at.is_some());
    assert!(!finished.session.apply_freeze);
    assert_eq!(finished.session.solved_count, 2);
    assert_eq!(finished.session.final_rank, Some(1)); // 2 solved at (20+20) + 83 = 123m < t1's 132m!
    assert_eq!(finished.session.final_medal, Some(BoardMedal::Gold));
    assert_eq!(finished.upsolve_recommendations.len(), 1);
    assert_eq!(finished.upsolve_recommendations[0].problem_label, "C");

    // Clear board cache: removes .json.gz files & resets DB cache flags
    let cleared = svc.clear_board_cache().unwrap();
    assert!(cleared >= 1);
    let meta_after = svc
        .get_board_contest_meta(&cached_summary.id)
        .unwrap()
        .unwrap();
    assert!(!meta_after.is_cached);
    assert!(meta_after.data_cached_at.is_none());
    assert!(meta_after.solved_counts.is_none());
}

#[test]
fn xcpcio_html_spa_discovery_and_2026_localized_team_format() {
    use crate::board_parsers::{XcpcioHtmlTarget, extract_xcpcio_html_config};

    // 1. xcpcio.com single-contest web page URL
    let xcpcio_html = r#"<script>try{let _="/board";window.BASE_URL=_}catch(_){}try{let _="/board/data/";_=normalizePath(_),window.DATA_HOST=_}catch(_){window.DATA_HOST="/data/"}</script>"#;
    let target =
        extract_xcpcio_html_config(xcpcio_html, "https://xcpcio.com/board/ccpc/12th/vocational")
            .expect("should discover single contest target");
    assert_eq!(
        target,
        XcpcioHtmlTarget::SingleContest {
            contest_key: "ccpc/12th/vocational".to_string(),
            data_base_url: "https://xcpcio.com/board/data/ccpc/12th/vocational".to_string(),
        }
    );

    // 2. board.xcpcio.com root page URL -> cross-host DATA_HOST index
    let board_root_html = r#"<script>try{let _=__BASE_URL__;window.BASE_URL=_}catch(_){}try{let _="https://board-data.xcpcio.com/data/";_=normalizePath(_),window.DATA_HOST=_}catch(_){window.DATA_HOST="/data/"}</script>"#;
    let root_target = extract_xcpcio_html_config(board_root_html, "https://board.xcpcio.com/")
        .expect("should discover root index target");
    assert_eq!(
        root_target,
        XcpcioHtmlTarget::Index {
            index_url: "https://board-data.xcpcio.com/data/index/contest_list.json".to_string(),
        }
    );

    // 3. End-to-end sync_source with XCPCIO 2026 localized team.name + problems[] + ms timestamps
    let config_json = r#"{
        "contest_name": "第 12 届 CCPC 高职专场",
        "start_time": 1795838400000,
        "end_time": 1795856400000,
        "penalty": 1200,
        "frozen_time": 3600,
        "problem_quantity": 2,
        "problems": [
            {"id": "0", "label": "A"},
            {"id": "1", "label": "B"}
        ]
    }"#;
    let team_json = r#"[
        {
            "id": "A01",
            "name": {
                "fallback_lang": "zh-CN",
                "texts": { "zh-CN": "队名怎么说", "en": "unknown-casual" }
            },
            "organization": "湖州学院",
            "group": ["unofficial"],
            "members": ["林宇俊", "应俊辉"]
        }
    ]"#;
    let run_json = r#"[
        {"id": "1126", "team_id": "A01", "problem_id": "1", "timestamp": 184000, "status": "ACCEPTED"}
    ]"#;

    let mut routes = HashMap::new();
    routes.insert(
        "https://xcpcio.com/board/ccpc/12th/vocational".to_string(),
        xcpcio_html.as_bytes().to_vec(),
    );
    routes.insert(
        "https://xcpcio.com/board/data/ccpc/12th/vocational/config.json".to_string(),
        config_json.as_bytes().to_vec(),
    );
    routes.insert(
        "https://xcpcio.com/board/data/ccpc/12th/vocational/team.json".to_string(),
        team_json.as_bytes().to_vec(),
    );
    routes.insert(
        "https://xcpcio.com/board/data/ccpc/12th/vocational/run.json".to_string(),
        run_json.as_bytes().to_vec(),
    );

    let fetcher = Arc::new(MockFetcher { routes });
    let mut svc = InfoService::with_fetcher(InfoDb::open_in_memory().unwrap(), fetcher);
    let src = svc
        .add_board_source(
            SourceKind::XcpcioBoard,
            "https://xcpcio.com/board/ccpc/12th/vocational",
            None,
            None,
        )
        .unwrap();
    let sync_res = svc.sync_source(&src.id, true).unwrap();
    assert_eq!(sync_res.items_upserted, 1);

    let contests = svc
        .list_board_contests(&BoardContestQuery::default())
        .unwrap();
    assert_eq!(contests.len(), 1);
    assert_eq!(contests[0].title, "第 12 届 CCPC 高职专场");
    assert!(contests[0].is_cached);

    let standings = svc
        .compute_board_standings(&contests[0].id, &StandingsOptions::default())
        .unwrap();
    assert_eq!(standings.rows.len(), 1);
    assert_eq!(standings.rows[0].team_name, "队名怎么说");
    assert_eq!(standings.rows[0].organization.as_deref(), Some("湖州学院"));
    assert_eq!(standings.rows[0].solved, 1);
    let labels: Vec<&str> = standings
        .problem_stats
        .iter()
        .map(|p| p.label.as_str())
        .collect();
    assert_eq!(labels, vec!["A", "B"]);
}

#[test]
fn plugin_board_index_keeps_group_order_and_prunes_dropped_contests() {
    let tmp = TempDir::new().unwrap();
    let mut svc = InfoService::open(tmp.path().join("info.db")).unwrap();
    let src = svc
        .upsert_plugin_source(
            "rankland-index",
            "rankland",
            SourceKind::PluginBoard,
            "RankLand",
            Some(3600),
            true,
        )
        .unwrap();
    let mut parsed = parse_srk_bytes(SAMPLE_SRK_JSON.as_bytes(), &src.id, Some("nj2024")).unwrap();
    let mut placed = parsed.meta.clone();
    placed.group = vec!["ICPC".into(), "ICPC 2024 (49th)".into()];
    placed.short_title = Some("南京站".into());
    let mut stale = parsed.meta.clone();
    stale.id = format!("{}::old-site-id", src.id);
    svc.ingest_plugin_board_index(&src.id, &[placed.clone(), stale.clone()])
        .unwrap();

    // The source's whole catalog shrinks to one contest: the dropped one goes.
    let res = svc
        .ingest_plugin_board_index(&src.id, std::slice::from_ref(&placed))
        .unwrap();
    assert_eq!(res.items_pruned, 1);
    let ids: Vec<String> = svc
        .list_board_contests(&BoardContestQuery::default())
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert!(ids.contains(&placed.id));
    assert!(!ids.contains(&stale.id));

    // Index position and browse placement survive loading the full data (which carries neither).
    let summary = svc.get_board_contest_meta(&placed.id).unwrap().unwrap();
    assert_eq!(summary.meta.index_order, Some(0));
    parsed.meta.id = placed.id.clone();
    let loaded = svc.ingest_plugin_board_data(&parsed).unwrap();
    assert_eq!(loaded.meta.group, vec!["ICPC", "ICPC 2024 (49th)"]);
    assert_eq!(loaded.meta.short_title.as_deref(), Some("南京站"));
    assert_eq!(loaded.meta.index_order, Some(0));

    // Top-level group filter and search over group / short name.
    let by_group = svc
        .list_board_contests(&BoardContestQuery {
            group: Some("icpc".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(by_group.len(), 1);
    let by_short = svc
        .list_board_contests(&BoardContestQuery {
            query: Some("南京站".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(by_short.len(), 1);
}

#[test]
fn v12_legacy_vp_tables_are_dropped_on_upgrade_to_v13() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("info.db");
    {
        let svc = InfoService::open(&db_path).unwrap();
        let srk_path = dir.path().join("keep.srk.json");
        std::fs::write(&srk_path, SAMPLE_SRK_JSON).unwrap();
        svc.import_local_board(&srk_path).unwrap();
        drop(svc);

        // Simulate an older v12 database containing legacy vp_sessions & vp_runs tables.
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS vp_sessions (
                id TEXT PRIMARY KEY, contest_id TEXT NOT NULL, contest_title TEXT NOT NULL,
                team_name TEXT NOT NULL, started_at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS vp_runs (
                id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES vp_sessions(id) ON DELETE CASCADE,
                problem_index INTEGER NOT NULL, timestamp_seconds INTEGER NOT NULL,
                status TEXT NOT NULL, source TEXT NOT NULL);
             INSERT INTO vp_sessions (id, contest_id, contest_title, team_name, started_at)
             VALUES ('vp:old', 'c', 'Old Contest', 'me', 1700000000);
             INSERT INTO vp_runs (id, session_id, problem_index, timestamp_seconds, status, source)
             VALUES ('r1', 'vp:old', 0, 600, 'AC', 'manual');",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 12).unwrap();
    }

    let db = InfoDb::open(&db_path).unwrap();
    assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);

    let conn = rusqlite::Connection::open(&db_path).unwrap();
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert!(!tables.iter().any(|t| t == "vp_sessions"));
    assert!(!tables.iter().any(|t| t == "vp_runs"));
    assert!(tables.iter().any(|t| t == "board_contests"));
    assert!(tables.iter().any(|t| t == "info_sources"));
    assert!(tables.iter().any(|t| t == "wiki_doc_registry"));

    // Existing board contests remain intact after dropping legacy VP tables.
    let svc = InfoService::open(&db_path).unwrap();
    let contests = svc
        .list_board_contests(&BoardContestQuery::default())
        .unwrap();
    assert_eq!(contests.len(), 1);

    // Non-empty legacy rows are preserved in <dataDir>/legacy-vp-export.json.
    let export_path = dir.path().join(crate::LEGACY_VP_EXPORT_FILENAME);
    assert!(export_path.is_file());
    let exported: crate::LegacyVpExportFile =
        serde_json::from_str(&std::fs::read_to_string(&export_path).unwrap()).unwrap();
    assert_eq!(
        exported.schema_version,
        crate::LEGACY_VP_EXPORT_SCHEMA_VERSION
    );
    assert_eq!(exported.sessions.len(), 1);
    assert_eq!(exported.sessions[0].id, "vp:old");
    assert_eq!(exported.sessions[0].runs.len(), 1);
    assert_eq!(exported.sessions[0].runs[0].id, "r1");
}

#[test]
fn v12_upgrade_exports_legacy_vp_sessions_and_runs_before_drop() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("info.db");
    {
        let _svc = InfoService::open(&db_path).unwrap();
    }
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE vp_sessions (
                id TEXT PRIMARY KEY,
                contest_id TEXT NOT NULL,
                contest_title TEXT NOT NULL,
                team_name TEXT NOT NULL,
                started_at INTEGER NOT NULL,
                ended_at INTEGER,
                elapsed_seconds INTEGER NOT NULL DEFAULT 0,
                apply_freeze INTEGER NOT NULL DEFAULT 1,
                rule_set TEXT NOT NULL DEFAULT 'original',
                final_rank INTEGER,
                final_medal TEXT,
                solved_count INTEGER NOT NULL DEFAULT 0,
                penalty_minutes INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE vp_runs (
                id TEXT PRIMARY KEY,
                session_id TEXT NOT NULL REFERENCES vp_sessions(id) ON DELETE CASCADE,
                problem_index INTEGER NOT NULL,
                timestamp_seconds INTEGER NOT NULL,
                status TEXT NOT NULL,
                source TEXT NOT NULL,
                external_run_id TEXT
            );
            INSERT INTO vp_sessions VALUES
                ('vp:legacy:1', 'c-hz', 'Hangzhou 2025', 'Team A', 1700001000, 1700019000, 18000, 1, 'icpc', 12, 'gold', 7, 650),
                ('vp-clean-2', 'c-nj', 'Nanjing 2025', 'Team B', 1700000500, NULL, 3600, 0, 'ccpc2026', NULL, NULL, 2, 120);
            INSERT INTO vp_runs VALUES
                ('r2', 'vp:legacy:1', 1, 1800, 'AC', 'oj_sync', 'ext-42'),
                ('r1', 'vp:legacy:1', 0, 600, 'WA', 'manual', NULL),
                ('r3', 'vp-clean-2', 0, 900, 'AC', 'manual', NULL);",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 12).unwrap();
    }

    let db = InfoDb::open(&db_path).unwrap();
    assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);

    let export_path = dir.path().join(crate::LEGACY_VP_EXPORT_FILENAME);
    assert!(export_path.is_file());
    let exported: crate::LegacyVpExportFile =
        serde_json::from_str(&std::fs::read_to_string(&export_path).unwrap()).unwrap();
    assert_eq!(
        exported.schema_version,
        crate::LEGACY_VP_EXPORT_SCHEMA_VERSION
    );
    assert_eq!(exported.sessions.len(), 2);

    assert_eq!(exported.sessions[0].id, "vp:legacy:1");
    assert_eq!(exported.sessions[0].contest_id, "c-hz");
    assert_eq!(exported.sessions[0].ended_at, Some(1700019000));
    assert_eq!(exported.sessions[0].elapsed_seconds, 18000);
    assert!(exported.sessions[0].apply_freeze);
    assert_eq!(exported.sessions[0].rule_set, "icpc");
    assert_eq!(exported.sessions[0].final_rank, Some(12));
    assert_eq!(exported.sessions[0].final_medal.as_deref(), Some("gold"));
    assert_eq!(exported.sessions[0].solved_count, 7);
    assert_eq!(exported.sessions[0].penalty_minutes, 650);
    assert_eq!(exported.sessions[0].runs.len(), 2);
    assert_eq!(exported.sessions[0].runs[0].id, "r1");
    assert_eq!(exported.sessions[0].runs[1].id, "r2");
    assert_eq!(
        exported.sessions[0].runs[1].external_run_id.as_deref(),
        Some("ext-42")
    );

    assert_eq!(exported.sessions[1].id, "vp-clean-2");
    assert!(!exported.sessions[1].apply_freeze);
    assert_eq!(exported.sessions[1].runs.len(), 1);
    assert_eq!(exported.sessions[1].runs[0].id, "r3");

    // Both SQLite tables must be dropped at schema version 13.
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    let has_sessions: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'vp_sessions')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let has_runs: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'vp_runs')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!has_sessions);
    assert!(!has_runs);
}

#[test]
fn v12_upgrade_aborts_when_legacy_vp_export_write_fails() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("info.db");
    {
        let _svc = InfoService::open(&db_path).unwrap();
    }
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE vp_sessions (
                id TEXT PRIMARY KEY, contest_id TEXT NOT NULL, contest_title TEXT NOT NULL,
                team_name TEXT NOT NULL, started_at INTEGER NOT NULL);
             CREATE TABLE vp_runs (
                id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES vp_sessions(id) ON DELETE CASCADE,
                problem_index INTEGER NOT NULL, timestamp_seconds INTEGER NOT NULL,
                status TEXT NOT NULL, source TEXT NOT NULL);
             INSERT INTO vp_sessions VALUES ('vp-keep', 'c1', 'Contest 1', 'Team Keep', 1700000000);
             INSERT INTO vp_runs VALUES ('run-keep', 'vp-keep', 0, 300, 'AC', 'manual');",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 12).unwrap();
    }

    // Create a directory at the export target path so atomic rename fails with an I/O error.
    let blocker = dir.path().join(crate::LEGACY_VP_EXPORT_FILENAME);
    std::fs::create_dir(&blocker).unwrap();

    let err = InfoDb::open(&db_path)
        .err()
        .expect("upgrade should fail when export write fails");
    assert!(
        matches!(err, crate::InfoError::Io(_)),
        "expected I/O error, got: {err:?}"
    );

    // Transaction must have rolled back: user_version remains 12 and both tables/rows stay intact.
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(version, 12);
    let session_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM vp_sessions", [], |r| r.get(0))
        .unwrap();
    let run_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM vp_runs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(session_count, 1);
    assert_eq!(run_count, 1);

    // No orphaned temporary files left behind.
    let leftover_temps: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
        .collect();
    assert!(leftover_temps.is_empty());
}

#[test]
fn v12_upgrade_empty_legacy_vp_tables_creates_no_export_file() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("info.db");
    {
        let _svc = InfoService::open(&db_path).unwrap();
    }
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE vp_sessions (
                id TEXT PRIMARY KEY, contest_id TEXT NOT NULL, contest_title TEXT NOT NULL,
                team_name TEXT NOT NULL, started_at INTEGER NOT NULL);
             CREATE TABLE vp_runs (
                id TEXT PRIMARY KEY, session_id TEXT NOT NULL REFERENCES vp_sessions(id) ON DELETE CASCADE,
                problem_index INTEGER NOT NULL, timestamp_seconds INTEGER NOT NULL,
                status TEXT NOT NULL, source TEXT NOT NULL);",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 12).unwrap();
    }

    let db = InfoDb::open(&db_path).unwrap();
    assert_eq!(db.schema_version().unwrap(), SCHEMA_VERSION);
    assert!(!dir.path().join(crate::LEGACY_VP_EXPORT_FILENAME).exists());
}

#[test]
fn compute_vp_standings_from_session_works_without_db_vp_rows() {
    let dir = tempfile::tempdir().unwrap();
    let svc = InfoService::open(dir.path().join("info.db")).unwrap();
    let srk_path = dir.path().join("demo.srk.json");
    let srk_json = r#"{
        "type": "general",
        "version": "0.3.14",
        "contest": {
            "title": { "text": "Demo Regional" },
            "startAt": "2025-11-01T09:00:00+08:00",
            "duration": [5, "h"],
            "frozenDuration": [1, "h"]
        },
        "problems": [{ "alias": "A" }, { "alias": "B" }],
        "rows": [
            {
                "user": { "id": "t1", "name": { "text": "RealTeam" }, "official": true },
                "score": { "value": 1, "time": [20, "min"] },
                "statuses": [
                    { "result": "AC", "tries": 1, "time": [20, "min"] },
                    { "result": null, "tries": 0 }
                ]
            }
        ]
    }"#;
    std::fs::write(&srk_path, srk_json).unwrap();
    let summary = svc.import_local_board(&srk_path).unwrap();

    // Construct in-memory VpSession + VpRuns without inserting into `info.db` vp tables.
    let session = crate::VpSession {
        id: "vp-mem-only-01".to_owned(),
        contest_id: summary.id.clone(),
        contest_title: summary.title.clone(),
        team_name: "MemoryTeam".to_owned(),
        started_at: 1_700_000_000,
        ended_at: None,
        elapsed_seconds: 3_600,
        apply_freeze: false,
        rule_set: BoardRuleSet::Original,
        final_rank: None,
        final_medal: None,
        solved_count: 0,
        penalty_minutes: 0,
    };
    let runs = vec![
        VpRun {
            id: "run-1".to_owned(),
            session_id: session.id.clone(),
            problem_index: 0,
            timestamp_seconds: 600,
            status: BoardRunStatus::Ac,
            source: "manual".to_owned(),
            external_run_id: None,
        },
        VpRun {
            id: "run-2".to_owned(),
            session_id: session.id.clone(),
            problem_index: 1,
            timestamp_seconds: 1200,
            status: BoardRunStatus::Ac,
            source: "manual".to_owned(),
            external_run_id: None,
        },
    ];

    let standings = svc
        .compute_vp_standings_from_session(&session, &runs, None, None, None)
        .unwrap();
    let vr = standings.virtual_row.expect("virtual row present");
    assert_eq!(vr.team_name, "MemoryTeam");
    assert_eq!(vr.solved, 2);
    assert_eq!(vr.penalty_minutes, 30);

    let finished = svc
        .compute_vp_finish_from_session(&session, &runs, Some(18_000))
        .unwrap();
    assert!(finished.session.ended_at.is_some());
    assert_eq!(finished.session.solved_count, 2);
    assert_eq!(finished.session.penalty_minutes, 30);
}

#[test]
fn persisted_solved_counts_match_standings_and_backfill_once() {
    let tmp = TempDir::new().unwrap();
    let db_path = tmp.path().join("info.db");
    let svc = InfoService::open(&db_path).unwrap();

    let srk_path = tmp.path().join("sample.srk.json");
    std::fs::write(&srk_path, SAMPLE_SRK_JSON).unwrap();
    let summary = svc.import_local_board(&srk_path).unwrap();
    assert!(summary.is_cached);

    let full_data = svc.load_board_contest_data(&summary.id, false).unwrap();
    let standings = compute_standings(&full_data, &StandingsOptions::default());
    let expected: Vec<usize> = standings
        .problem_stats
        .iter()
        .map(|p| p.solved_count)
        .collect();
    assert_eq!(summary.solved_counts.as_deref(), Some(expected.as_slice()));

    // Simulate a legacy v11 cached contest where solved_counts_json was NULL.
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    conn.execute(
        "UPDATE board_contests SET solved_counts_json = NULL WHERE id = ?1",
        rusqlite::params![&summary.id],
    )
    .unwrap();
    drop(conn);

    let before = svc.get_board_contest_meta(&summary.id).unwrap().unwrap();
    assert!(before.is_cached);
    assert!(before.solved_counts.is_none());

    // First ensure_board_solved_counts backfills from the .json.gz cache and persists to info.db.
    let backfilled = svc
        .ensure_board_solved_counts(&summary.id)
        .unwrap()
        .unwrap();
    assert_eq!(
        backfilled.solved_counts.as_deref(),
        Some(expected.as_slice())
    );

    // Corrupt every .json.gz file on disk so any subsequent decompression attempt would fail.
    let cache_dir = tmp.path().join(BOARD_CACHE_DIRNAME);
    for entry in std::fs::read_dir(&cache_dir).unwrap().flatten() {
        if entry.path().is_file() {
            std::fs::write(entry.path(), b"not-valid-gzip").unwrap();
        }
    }

    // Steady-state call must NOT read or decompress the .json.gz cache.
    let steady = svc
        .ensure_board_solved_counts(&summary.id)
        .unwrap()
        .unwrap();
    assert_eq!(steady.solved_counts.as_deref(), Some(expected.as_slice()));
}

#[test]
fn board_memory_cache_enforces_lru_entry_and_byte_bounds() {
    use crate::board_cache::{
        BoardBlobFingerprint, BoardMemoryCache, estimate_board_contest_bytes,
    };
    use std::path::PathBuf;
    use std::sync::Arc;

    let make_contest = |id: &str, run_count: usize| -> Arc<BoardContestData> {
        let mut runs = Vec::with_capacity(run_count);
        for i in 0..run_count {
            runs.push(BoardRun {
                run_id: format!("r-{id}-{i}"),
                team_id: "t1".to_string(),
                problem_index: i % 5,
                timestamp_seconds: (i as u64) * 10,
                status: BoardRunStatus::Ac,
            });
        }
        Arc::new(BoardContestData {
            meta: BoardContestMeta {
                id: id.to_string(),
                source_id: "local:boards".to_string(),
                title: format!("Contest {id}"),
                year: Some(2025),
                group: Vec::new(),
                short_title: None,
                index_order: None,
                start_time: None,
                duration_seconds: 18_000,
                frozen_seconds: 3_600,
                problem_count: 5,
                problem_labels: vec![
                    "A".to_string(),
                    "B".to_string(),
                    "C".to_string(),
                    "D".to_string(),
                    "E".to_string(),
                ],
                penalty_minutes: 20,
                medals: None,
                groups: std::collections::BTreeMap::new(),
                data_url: None,
                extra: std::collections::BTreeMap::new(),
            },
            teams: vec![BoardTeam {
                team_id: "t1".to_string(),
                name: "Alpha".to_string(),
                organization: Some("Uni".to_string()),
                members: Vec::new(),
                groups: Vec::new(),
            }],
            runs,
        })
    };

    let fp = |name: &str| BoardBlobFingerprint {
        path: PathBuf::from(format!("/tmp/{name}.json.gz")),
        len: 123,
        mtime: None,
    };

    // 1. Entry-count LRU eviction (max_entries = 2)
    let cache = BoardMemoryCache::with_limits(2, 10 * 1024 * 1024);
    let c1 = make_contest("c1", 10);
    let c2 = make_contest("c2", 10);
    let c3 = make_contest("c3", 10);

    cache.insert(
        "c1".into(),
        "/tmp/c1.json.gz".into(),
        Arc::clone(&c1),
        Some(fp("c1")),
    );
    cache.insert(
        "c2".into(),
        "/tmp/c2.json.gz".into(),
        Arc::clone(&c2),
        Some(fp("c2")),
    );
    assert_eq!(cache.len(), 2);

    // Touch c1 so c2 becomes the least-recently-used entry.
    let hit = cache.get_disk("c1", &fp("c1")).expect("c1 hit");
    assert!(Arc::ptr_eq(&hit, &c1));

    // Inserting c3 should evict c2 and keep c1 + c3.
    cache.insert(
        "c3".into(),
        "/tmp/c3.json.gz".into(),
        Arc::clone(&c3),
        Some(fp("c3")),
    );
    assert_eq!(cache.len(), 2);
    assert!(cache.get_disk("c1", &fp("c1")).is_some());
    assert!(cache.get_disk("c3", &fp("c3")).is_some());
    assert!(cache.get_disk("c2", &fp("c2")).is_none());

    // 2. Byte-size LRU eviction and oversized disk entry guard
    let entry_bytes = estimate_board_contest_bytes(&c1);
    let byte_cache = BoardMemoryCache::with_limits(10, entry_bytes + entry_bytes / 2);
    byte_cache.insert(
        "c1".into(),
        "/tmp/c1.json.gz".into(),
        Arc::clone(&c1),
        Some(fp("c1")),
    );
    assert_eq!(byte_cache.len(), 1);
    assert!(byte_cache.total_bytes() <= entry_bytes + entry_bytes / 2);

    // Inserting a second entry of the same size exceeds the 1.5x budget, evicting c1.
    byte_cache.insert(
        "c2".into(),
        "/tmp/c2.json.gz".into(),
        Arc::clone(&c2),
        Some(fp("c2")),
    );
    assert_eq!(byte_cache.len(), 1);
    assert!(byte_cache.get_disk("c1", &fp("c1")).is_none());
    assert!(byte_cache.get_disk("c2", &fp("c2")).is_some());

    // A single disk-backed entry larger than max_bytes is skipped rather than exceeding the cap.
    let huge = make_contest("huge", 500);
    assert!(estimate_board_contest_bytes(&huge) > entry_bytes + entry_bytes / 2);
    byte_cache.insert(
        "huge".into(),
        "/tmp/huge.json.gz".into(),
        huge,
        Some(fp("huge")),
    );
    assert!(byte_cache.get_disk("huge", &fp("huge")).is_none());
    assert!(byte_cache.total_bytes() <= entry_bytes + entry_bytes / 2);
}

#[test]
fn shared_board_cache_reuses_disk_blobs_and_invalidates_on_edit_reimport_clear_and_prune() {
    use crate::board_cache::{BoardCache, BoardMemoryCache};
    use std::sync::Arc;

    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("info.db");
    let shared = Arc::new(BoardMemoryCache::new());

    let srk_path = dir.path().join("contest.srk.json");
    let srk_v1 = r#"{
        "type": "general",
        "version": "0.3.14",
        "contest": {
            "title": { "text": "Shared Cache Contest" },
            "startAt": "2025-10-01T00:00:00Z",
            "duration": [5, "h"],
            "frozenDuration": [1, "h"]
        },
        "problems": [{ "alias": "A" }, { "alias": "B" }],
        "rows": [
            {
                "user": { "id": "t1", "name": { "text": "Team V1" }, "organization": { "text": "Uni" } },
                "score": { "value": 1, "time": [15, "min"] },
                "statuses": [{ "result": "AC", "time": [15, "min"], "tries": 1 }, {}]
            }
        ]
    }"#;
    std::fs::write(&srk_path, srk_v1).unwrap();

    let svc1 = InfoService::open(&db_path)
        .unwrap()
        .with_shared_board_cache(Arc::clone(&shared));
    let summary = svc1.import_local_board(&srk_path).unwrap();
    let cid = summary.id.clone();

    // Clear in-memory cache to force a cold disk read on the first load from a new InfoService.
    shared.clear();
    assert_eq!(shared.disk_read_count(), 0);

    let svc2 = InfoService::open(&db_path)
        .unwrap()
        .with_shared_board_cache(Arc::clone(&shared));
    let loaded1 = svc2.load_board_contest_data(&cid, false).unwrap();
    assert_eq!(loaded1.teams[0].name, "Team V1");
    assert_eq!(shared.disk_read_count(), 1);

    // Subsequent loads from fresh InfoService instances hit the shared Arc without reading disk.
    let svc3 = InfoService::open(&db_path)
        .unwrap()
        .with_shared_board_cache(Arc::clone(&shared));
    let loaded2 = svc3.load_board_contest_data(&cid, false).unwrap();
    assert!(Arc::ptr_eq(&loaded1, &loaded2));
    let _ = svc3
        .compute_board_standings(&cid, &StandingsOptions::default())
        .unwrap();
    let _ = svc3.get_team_timeline(&cid, "t1", None, false).unwrap();
    assert_eq!(shared.disk_read_count(), 1);

    // External modification of the .json.gz blob invalidates the cached fingerprint automatically.
    let mut modified = (*loaded1).clone();
    modified.teams[0].name = "Team Externally Edited".to_string();
    let disk_cache = BoardCache::new(dir.path().join(BOARD_CACHE_DIRNAME));
    disk_cache.write(&cid, &modified).unwrap();

    let svc4 = InfoService::open(&db_path)
        .unwrap()
        .with_shared_board_cache(Arc::clone(&shared));
    let loaded3 = svc4.load_board_contest_data(&cid, false).unwrap();
    assert_eq!(loaded3.teams[0].name, "Team Externally Edited");
    assert_eq!(shared.disk_read_count(), 2);

    // Re-importing via import_local_board updates the shared cache immediately.
    let srk_v2 = srk_v1.replace("Team V1", "Team V2 Reimported");
    std::fs::write(&srk_path, srk_v2).unwrap();
    svc4.import_local_board(&srk_path).unwrap();
    let loaded4 = svc4.load_board_contest_data(&cid, false).unwrap();
    assert_eq!(loaded4.teams[0].name, "Team V2 Reimported");
    assert_eq!(shared.disk_read_count(), 2);

    // clear_board_cache clears both disk blobs and shared memory cache.
    assert!(!shared.is_empty());
    svc4.clear_board_cache().unwrap();
    assert!(shared.is_empty());
}

#[test]
fn remote_xcpcio_and_clics_fetches_run_in_bounded_parallel_waves_and_reuse_pool() {
    use std::io::{BufRead, BufReader};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex};
    use std::time::Duration;

    use crate::board_parsers::{fetch_clics_contest_remote, fetch_xcpcio_contest_remote};
    use crate::fetch::HttpFetcher;

    struct WaveGateState {
        expected_waves: Vec<usize>,
        wave_idx: usize,
        arrived_in_wave: usize,
        generation: usize,
        in_flight: usize,
        peak_in_flight: usize,
        total_requests: usize,
        completed_waves: Vec<usize>,
        timed_out: bool,
        stopped: bool,
    }

    struct WaveGate {
        state: Mutex<WaveGateState>,
        cvar: Condvar,
        timeout: Duration,
    }

    impl WaveGate {
        fn new(expected_waves: Vec<usize>, timeout: Duration) -> Self {
            Self {
                state: Mutex::new(WaveGateState {
                    expected_waves,
                    wave_idx: 0,
                    arrived_in_wave: 0,
                    generation: 0,
                    in_flight: 0,
                    peak_in_flight: 0,
                    total_requests: 0,
                    completed_waves: Vec::new(),
                    timed_out: false,
                    stopped: false,
                }),
                cvar: Condvar::new(),
                timeout,
            }
        }

        /// Synchronize all concurrent requests in the current expected wave before releasing them.
        ///
        /// Decrements `in_flight` before returning so that bounded waves (where the client waits
        /// for wave N to finish before launching wave N+1) observe exact wave concurrency without
        /// racing against server-side response flushing.
        fn enter_and_wait(&self) {
            let mut st = self.state.lock().expect("wave gate lock");
            st.total_requests += 1;
            st.in_flight += 1;
            if st.in_flight > st.peak_in_flight {
                st.peak_in_flight = st.in_flight;
            }

            if let Some(&target) = st.expected_waves.get(st.wave_idx) {
                st.arrived_in_wave += 1;
                if st.arrived_in_wave >= target {
                    let arrived = st.arrived_in_wave;
                    st.completed_waves.push(arrived);
                    st.wave_idx += 1;
                    st.arrived_in_wave = 0;
                    st.generation += 1;
                    self.cvar.notify_all();
                } else {
                    let my_gen = st.generation;
                    let deadline = Instant::now() + self.timeout;
                    while st.generation == my_gen && !st.stopped {
                        let Some(remaining) = deadline.checked_duration_since(Instant::now())
                        else {
                            st.timed_out = true;
                            break;
                        };
                        let (guard, wait_res) =
                            self.cvar.wait_timeout(st, remaining).expect("wave wait");
                        st = guard;
                        if wait_res.timed_out() && st.generation == my_gen && !st.stopped {
                            st.timed_out = true;
                            break;
                        }
                    }
                }
            }

            st.in_flight -= 1;
        }

        fn stop(&self) {
            let mut st = self.state.lock().expect("wave gate lock");
            st.stopped = true;
            self.cvar.notify_all();
        }
    }

    struct WaveBoardServer {
        base_url: String,
        accepted: Arc<AtomicUsize>,
        gate: Arc<WaveGate>,
        stop: Arc<AtomicBool>,
        addr: std::net::SocketAddr,
        accept_handle: Option<std::thread::JoinHandle<()>>,
    }

    impl WaveBoardServer {
        fn start(routes: HashMap<String, String>, expected_waves: Vec<usize>) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
            let addr = listener.local_addr().expect("local addr");
            let accepted = Arc::new(AtomicUsize::new(0));
            let gate = Arc::new(WaveGate::new(expected_waves, Duration::from_secs(5)));
            let stop = Arc::new(AtomicBool::new(false));
            let routes = Arc::new(routes);

            let accepted_clone = Arc::clone(&accepted);
            let gate_clone = Arc::clone(&gate);
            let stop_clone = Arc::clone(&stop);
            let routes_clone = Arc::clone(&routes);

            let accept_handle = std::thread::spawn(move || {
                let mut workers = Vec::new();
                while !stop_clone.load(Ordering::Relaxed) {
                    let Ok((stream, _)) = listener.accept() else {
                        break;
                    };
                    if stop_clone.load(Ordering::Relaxed) {
                        break;
                    }
                    accepted_clone.fetch_add(1, Ordering::SeqCst);
                    let worker_gate = Arc::clone(&gate_clone);
                    let worker_stop = Arc::clone(&stop_clone);
                    let worker_routes = Arc::clone(&routes_clone);
                    workers.push(std::thread::spawn(move || {
                        let _ = stream.set_nodelay(true);
                        let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
                        let mut writer = match stream.try_clone() {
                            Ok(s) => s,
                            Err(_) => return,
                        };
                        let mut reader = BufReader::new(stream);
                        loop {
                            if worker_stop.load(Ordering::Relaxed) {
                                break;
                            }
                            let mut request_line = String::new();
                            match reader.read_line(&mut request_line) {
                                Ok(0) => break,
                                Ok(_) => {}
                                Err(e)
                                    if matches!(
                                        e.kind(),
                                        std::io::ErrorKind::WouldBlock
                                            | std::io::ErrorKind::TimedOut
                                    ) =>
                                {
                                    continue;
                                }
                                Err(_) => break,
                            }
                            let path = request_line
                                .split_whitespace()
                                .nth(1)
                                .unwrap_or("/")
                                .to_string();
                            let mut close_requested = false;
                            loop {
                                let mut header = String::new();
                                match reader.read_line(&mut header) {
                                    Ok(0) => {
                                        close_requested = true;
                                        break;
                                    }
                                    Ok(_) => {
                                        if header == "\r\n" || header == "\n" {
                                            break;
                                        }
                                        if header
                                            .to_ascii_lowercase()
                                            .starts_with("connection: close")
                                        {
                                            close_requested = true;
                                        }
                                    }
                                    Err(_) => {
                                        close_requested = true;
                                        break;
                                    }
                                }
                            }

                            worker_gate.enter_and_wait();

                            let (status_line, body) = match worker_routes.get(&path) {
                                Some(payload) => ("HTTP/1.1 200 OK", payload.as_bytes()),
                                None => ("HTTP/1.1 404 Not Found", b"not found".as_slice()),
                            };
                            let conn_header = if close_requested {
                                "close"
                            } else {
                                "keep-alive"
                            };
                            let headers = format!(
                                "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: {conn_header}\r\n\r\n",
                                body.len()
                            );
                            let mut response = Vec::with_capacity(headers.len() + body.len());
                            response.extend_from_slice(headers.as_bytes());
                            response.extend_from_slice(body);
                            if writer.write_all(&response).is_err() || writer.flush().is_err() {
                                break;
                            }
                            if close_requested {
                                break;
                            }
                        }
                    }));
                }
                for worker in workers {
                    let _ = worker.join();
                }
            });

            Self {
                base_url: format!("http://127.0.0.1:{}", addr.port()),
                accepted,
                gate,
                stop,
                addr,
                accept_handle: Some(accept_handle),
            }
        }

        fn accepted_count(&self) -> usize {
            self.accepted.load(Ordering::SeqCst)
        }

        fn snapshot(&self) -> (usize, usize, Vec<usize>, bool) {
            let st = self.gate.state.lock().expect("wave gate lock");
            (
                st.total_requests,
                st.peak_in_flight,
                st.completed_waves.clone(),
                st.timed_out,
            )
        }
    }

    impl Drop for WaveBoardServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
            self.gate.stop();
            let _ = TcpStream::connect(self.addr);
            if let Some(handle) = self.accept_handle.take() {
                let _ = handle.join();
            }
        }
    }

    // 1. XCPCIO: all 3 endpoints arrive concurrently in 1 wave and release together via the barrier.
    let xcpcio_routes = HashMap::from([
        (
            "/xcpcio/config.json".to_string(),
            r#"{"contest_name":"Parallel XCPCIO","start_time":1700000000,"end_time":1700018000,"frozen_time":3600,"problem_id":["A","B"]}"#.to_string(),
        ),
        (
            "/xcpcio/team.json".to_string(),
            r#"{"t1":{"name":"Alpha","organization":"PKU","official":true}}"#.to_string(),
        ),
        (
            "/xcpcio/run.json".to_string(),
            r#"[{"submission_id":"1","team_id":"t1","problem_id":0,"timestamp":600,"status":"ACCEPTED"}]"#.to_string(),
        ),
    ]);
    let xcpcio_server = WaveBoardServer::start(xcpcio_routes, vec![3]);
    let fetcher = HttpFetcher::with_fresh_pool();
    let xcpcio_data = fetch_xcpcio_contest_remote(
        &fetcher,
        &format!("{}/xcpcio", xcpcio_server.base_url),
        "xcpcio:bench",
        "parallel-demo",
    )
    .expect("parallel xcpcio fetch");
    assert_eq!(xcpcio_data.meta.title, "Parallel XCPCIO");
    assert_eq!(xcpcio_data.teams.len(), 1);
    assert_eq!(xcpcio_data.runs.len(), 1);
    let (xcpcio_reqs, xcpcio_peak, xcpcio_waves, xcpcio_timed_out) = xcpcio_server.snapshot();
    assert!(
        !xcpcio_timed_out,
        "expected XCPCIO 3 endpoints to arrive concurrently in 1 wave without timing out"
    );
    assert_eq!(xcpcio_reqs, 3);
    assert_eq!(xcpcio_waves, vec![3]);
    assert_eq!(
        xcpcio_peak, 3,
        "expected XCPCIO peak in-flight concurrency to be 3, got {xcpcio_peak}"
    );
    assert!(
        xcpcio_server.accepted_count() <= 3,
        "expected XCPCIO 3-endpoint fetch to open at most 3 TCP connections, got {}",
        xcpcio_server.accepted_count()
    );

    // 2. CLICS: 7 endpoints fetched in 2 bounded waves of [4, 3] and wave 2 reuses wave 1's
    // pooled keep-alive connections (<= 4 total TCP connections across all 7 requests).
    let clics_routes = HashMap::from([
        (
            "/api/v4/contests/c1".to_string(),
            r#"{"id":"c1","name":"Parallel CLICS","duration":"5:00:00","scoreboard_freeze_duration":"1:00:00"}"#.to_string(),
        ),
        (
            "/api/v4/contests/c1/problems".to_string(),
            r#"[{"id":"p1","label":"A","ordinal":0}]"#.to_string(),
        ),
        (
            "/api/v4/contests/c1/groups".to_string(),
            r#"[{"id":"g1","name":"Official"}]"#.to_string(),
        ),
        (
            "/api/v4/contests/c1/organizations".to_string(),
            r#"[{"id":"o1","name":"THU"}]"#.to_string(),
        ),
        (
            "/api/v4/contests/c1/teams".to_string(),
            r#"[{"id":"t1","name":"Team One","organization_id":"o1","group_ids":["g1"]}]"#.to_string(),
        ),
        (
            "/api/v4/contests/c1/submissions".to_string(),
            r#"[{"id":"s1","team_id":"t1","problem_id":"p1","contest_time":"0:15:00.000"}]"#.to_string(),
        ),
        (
            "/api/v4/contests/c1/judgements".to_string(),
            r#"[{"id":"j1","submission_id":"s1","judgement_type_id":"AC"}]"#.to_string(),
        ),
    ]);
    let clics_server = WaveBoardServer::start(clics_routes, vec![4, 3]);
    let clics_fetcher = HttpFetcher::with_fresh_pool();
    let clics_data = fetch_clics_contest_remote(
        &clics_fetcher,
        &format!("{}/api/v4/contests/c1", clics_server.base_url),
        "clics:bench",
    )
    .expect("parallel clics fetch");
    assert_eq!(clics_data.meta.title, "Parallel CLICS");
    assert_eq!(clics_data.teams.len(), 1);
    assert_eq!(clics_data.teams[0].organization.as_deref(), Some("THU"));
    assert_eq!(clics_data.runs.len(), 1);
    assert_eq!(clics_data.runs[0].status, BoardRunStatus::Ac);
    let (clics_reqs, clics_peak, clics_waves, clics_timed_out) = clics_server.snapshot();
    assert!(
        !clics_timed_out,
        "expected CLICS 7 endpoints to arrive in bounded parallel waves [4, 3] without timing out"
    );
    assert_eq!(clics_reqs, 7);
    assert_eq!(clics_waves, vec![4, 3]);
    assert_eq!(
        clics_peak, 4,
        "expected CLICS peak in-flight concurrency to be bounded at 4, got {clics_peak}"
    );
    assert!(
        clics_server.accepted_count() <= 4,
        "expected CLICS 7 requests across 2 waves to open at most 4 pooled TCP connections, got {}",
        clics_server.accepted_count()
    );
}

#[test]
fn remote_board_fetches_preserve_deterministic_error_order_and_optional_degradation() {
    use std::time::Duration;

    use crate::board_parsers::{fetch_clics_contest_remote, fetch_xcpcio_contest_remote};

    enum MockReply {
        Ok(Vec<u8>),
        Err(String),
    }

    struct DelayedOutcomeFetcher {
        routes: HashMap<String, (Duration, MockReply)>,
    }

    impl Fetcher for DelayedOutcomeFetcher {
        fn fetch(&self, url: &str, _opts: &FetchOptions) -> Result<FetchOutcome> {
            let Some((delay, reply)) = self.routes.get(url) else {
                return Err(InfoError::Http(format!("404 missing: {url}")));
            };
            if !delay.is_zero() {
                std::thread::sleep(*delay);
            }
            match reply {
                MockReply::Ok(body) => Ok(FetchOutcome::Ok {
                    body: body.clone(),
                    body_hash: sha256_hex(body),
                    content_type: Some("application/json".to_string()),
                    etag: None,
                    last_modified: None,
                    final_url: url.to_string(),
                }),
                MockReply::Err(msg) => Err(InfoError::Http(msg.clone())),
            }
        }
    }

    // 1. XCPCIO: config.json error takes precedence over faster team.json error.
    let xcpcio_base = "https://board.example.test/xcpcio";
    let xcpcio_config_first = DelayedOutcomeFetcher {
        routes: HashMap::from([
            (
                format!("{xcpcio_base}/config.json"),
                (
                    Duration::from_millis(40),
                    MockReply::Err("config-failed".to_string()),
                ),
            ),
            (
                format!("{xcpcio_base}/team.json"),
                (Duration::ZERO, MockReply::Err("team-failed".to_string())),
            ),
            (
                format!("{xcpcio_base}/run.json"),
                (Duration::ZERO, MockReply::Ok(b"[]".to_vec())),
            ),
        ]),
    };
    let err = fetch_xcpcio_contest_remote(&xcpcio_config_first, xcpcio_base, "xcpcio:t", "k")
        .expect_err("config failure");
    assert!(
        err.to_string().contains("config-failed"),
        "expected config.json error first, got: {err}"
    );

    // 2. XCPCIO: team.json error takes precedence over faster run.json error.
    let xcpcio_team_first = DelayedOutcomeFetcher {
        routes: HashMap::from([
            (
                format!("{xcpcio_base}/config.json"),
                (
                    Duration::ZERO,
                    MockReply::Ok(br#"{"contest_name":"Demo","problem_id":["A"]}"#.to_vec()),
                ),
            ),
            (
                format!("{xcpcio_base}/team.json"),
                (
                    Duration::from_millis(40),
                    MockReply::Err("team-failed".to_string()),
                ),
            ),
            (
                format!("{xcpcio_base}/run.json"),
                (Duration::ZERO, MockReply::Err("run-failed".to_string())),
            ),
        ]),
    };
    let err = fetch_xcpcio_contest_remote(&xcpcio_team_first, xcpcio_base, "xcpcio:t", "k")
        .expect_err("team failure");
    assert!(
        err.to_string().contains("team-failed"),
        "expected team.json error before run.json, got: {err}"
    );

    // 3. CLICS: wave-1 base_str error takes precedence over faster /problems error.
    let clics_base = "https://clics.example.test/api/v4/contests/c1";
    let clics_wave1_err = DelayedOutcomeFetcher {
        routes: HashMap::from([
            (
                clics_base.to_string(),
                (
                    Duration::from_millis(40),
                    MockReply::Err("contest-failed".to_string()),
                ),
            ),
            (
                format!("{clics_base}/problems"),
                (
                    Duration::ZERO,
                    MockReply::Err("problems-failed".to_string()),
                ),
            ),
            (
                format!("{clics_base}/groups"),
                (Duration::ZERO, MockReply::Err("groups-failed".to_string())),
            ),
            (
                format!("{clics_base}/organizations"),
                (Duration::ZERO, MockReply::Err("orgs-failed".to_string())),
            ),
        ]),
    };
    let err =
        fetch_clics_contest_remote(&clics_wave1_err, clics_base, "clics:t").expect_err("wave1 err");
    assert!(
        err.to_string().contains("contest-failed"),
        "expected base_str error first, got: {err}"
    );

    // 4. CLICS: wave-2 /teams error takes precedence over faster /submissions error.
    let clics_wave2_err = DelayedOutcomeFetcher {
        routes: HashMap::from([
            (
                clics_base.to_string(),
                (
                    Duration::ZERO,
                    MockReply::Ok(br#"{"id":"c1","name":"Demo","duration":"5:00:00"}"#.to_vec()),
                ),
            ),
            (
                format!("{clics_base}/problems"),
                (
                    Duration::ZERO,
                    MockReply::Ok(br#"[{"id":"p1","label":"A","ordinal":0}]"#.to_vec()),
                ),
            ),
            (
                format!("{clics_base}/groups"),
                (Duration::ZERO, MockReply::Err("groups-500".to_string())),
            ),
            (
                format!("{clics_base}/organizations"),
                (Duration::ZERO, MockReply::Err("orgs-500".to_string())),
            ),
            (
                format!("{clics_base}/teams"),
                (
                    Duration::from_millis(40),
                    MockReply::Err("teams-failed".to_string()),
                ),
            ),
            (
                format!("{clics_base}/submissions"),
                (
                    Duration::ZERO,
                    MockReply::Err("submissions-failed".to_string()),
                ),
            ),
            (
                format!("{clics_base}/judgements"),
                (Duration::ZERO, MockReply::Err("judgements-500".to_string())),
            ),
        ]),
    };
    let err =
        fetch_clics_contest_remote(&clics_wave2_err, clics_base, "clics:t").expect_err("wave2 err");
    assert!(
        err.to_string().contains("teams-failed"),
        "expected /teams error before /submissions, got: {err}"
    );

    // 5. CLICS: all 3 optional endpoints failing (/groups, /organizations, /judgements) still succeeds.
    let clics_optional_fail = DelayedOutcomeFetcher {
        routes: HashMap::from([
            (
                clics_base.to_string(),
                (
                    Duration::ZERO,
                    MockReply::Ok(
                        br#"{"id":"c1","name":"Optional Degrade","duration":"5:00:00"}"#.to_vec(),
                    ),
                ),
            ),
            (
                format!("{clics_base}/problems"),
                (
                    Duration::ZERO,
                    MockReply::Ok(br#"[{"id":"p1","label":"A","ordinal":0}]"#.to_vec()),
                ),
            ),
            (
                format!("{clics_base}/groups"),
                (Duration::ZERO, MockReply::Err("HTTP 500".to_string())),
            ),
            (
                format!("{clics_base}/organizations"),
                (Duration::ZERO, MockReply::Err("HTTP 404".to_string())),
            ),
            (
                format!("{clics_base}/teams"),
                (
                    Duration::ZERO,
                    MockReply::Ok(br#"[{"id":"t1","name":"Team Solo"}]"#.to_vec()),
                ),
            ),
            (
                format!("{clics_base}/submissions"),
                (
                    Duration::ZERO,
                    MockReply::Ok(
                        br#"[{"id":"s1","team_id":"t1","problem_id":"p1","contest_time":"0:10:00.000"}]"#
                            .to_vec(),
                    ),
                ),
            ),
            (
                format!("{clics_base}/judgements"),
                (Duration::ZERO, MockReply::Err("HTTP 503".to_string())),
            ),
        ]),
    };
    let data = fetch_clics_contest_remote(&clics_optional_fail, clics_base, "clics:t")
        .expect("optional endpoint errors should degrade to None");
    assert_eq!(data.meta.title, "Optional Degrade");
    assert_eq!(data.teams.len(), 1);
    assert_eq!(data.teams[0].organization, None);
    assert_eq!(data.runs.len(), 1);
    assert_eq!(data.runs[0].status, BoardRunStatus::Pending);
}

#[test]
fn virtual_official_rank_and_medals_exclude_unofficial_teams() {
    let meta = BoardContestMeta {
        id: "test::vp-unofficial".into(),
        source_id: "test".into(),
        title: "VP Unofficial Ranking Test".into(),
        year: Some(2026),
        group: Vec::new(),
        short_title: None,
        index_order: None,
        start_time: Some(1_700_000_000),
        duration_seconds: 18_000,
        frozen_seconds: 3_600,
        problem_count: 4,
        problem_labels: vec!["A".into(), "B".into(), "C".into(), "D".into()],
        penalty_minutes: 20,
        medals: Some(BoardMedalConfig::Count {
            gold: 1,
            silver: 1,
            bronze: 1,
        }),
        groups: Default::default(),
        data_url: None,
        extra: Default::default(),
    };

    // Unofficial teams u1 (4 solved) and u2 (3 solved) are ahead of the virtual team (2 solved),
    // while official teams are o1 (3 solved, Gold line), o2 (1 solved, Silver line), o3 (1 solved, Bronze line).
    let teams = vec![
        BoardTeam {
            team_id: "u1".into(),
            name: "Star One".into(),
            organization: Some("StarU".into()),
            members: Vec::new(),
            groups: vec!["unofficial".into()],
        },
        BoardTeam {
            team_id: "u2".into(),
            name: "Star Two".into(),
            organization: Some("StarU".into()),
            members: Vec::new(),
            groups: vec!["打星队伍".into()],
        },
        BoardTeam {
            team_id: "o1".into(),
            name: "Official One".into(),
            organization: Some("UnivA".into()),
            members: Vec::new(),
            groups: vec!["official".into()],
        },
        BoardTeam {
            team_id: "o2".into(),
            name: "Official Two".into(),
            organization: Some("UnivB".into()),
            members: Vec::new(),
            groups: vec!["official".into()],
        },
        BoardTeam {
            team_id: "o3".into(),
            name: "Official Three".into(),
            organization: Some("UnivC".into()),
            members: Vec::new(),
            groups: vec!["official".into()],
        },
    ];

    let runs = vec![
        // u1: 4 solved
        BoardRun {
            run_id: "u1-a".into(),
            team_id: "u1".into(),
            problem_index: 0,
            timestamp_seconds: 600,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "u1-b".into(),
            team_id: "u1".into(),
            problem_index: 1,
            timestamp_seconds: 1_200,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "u1-c".into(),
            team_id: "u1".into(),
            problem_index: 2,
            timestamp_seconds: 1_800,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "u1-d".into(),
            team_id: "u1".into(),
            problem_index: 3,
            timestamp_seconds: 2_400,
            status: BoardRunStatus::Ac,
        },
        // u2: 3 solved
        BoardRun {
            run_id: "u2-a".into(),
            team_id: "u2".into(),
            problem_index: 0,
            timestamp_seconds: 600,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "u2-b".into(),
            team_id: "u2".into(),
            problem_index: 1,
            timestamp_seconds: 1_200,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "u2-c".into(),
            team_id: "u2".into(),
            problem_index: 2,
            timestamp_seconds: 1_800,
            status: BoardRunStatus::Ac,
        },
        // o1: 3 solved, penalty = 10 + 20 + 30 = 60m (official #1, Gold)
        BoardRun {
            run_id: "o1-a".into(),
            team_id: "o1".into(),
            problem_index: 0,
            timestamp_seconds: 600,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "o1-b".into(),
            team_id: "o1".into(),
            problem_index: 1,
            timestamp_seconds: 1_200,
            status: BoardRunStatus::Ac,
        },
        BoardRun {
            run_id: "o1-c".into(),
            team_id: "o1".into(),
            problem_index: 2,
            timestamp_seconds: 1_800,
            status: BoardRunStatus::Ac,
        },
        // o2: 1 solved (official #2, Silver)
        BoardRun {
            run_id: "o2-a".into(),
            team_id: "o2".into(),
            problem_index: 0,
            timestamp_seconds: 900,
            status: BoardRunStatus::Ac,
        },
        // o3: 1 solved (official #3, Bronze)
        BoardRun {
            run_id: "o3-a".into(),
            team_id: "o3".into(),
            problem_index: 0,
            timestamp_seconds: 1_500,
            status: BoardRunStatus::Ac,
        },
    ];

    let data = BoardContestData {
        meta: meta.clone(),
        teams,
        runs,
    };

    // Virtual team solves 2 problems (penalty = 15 + 35 = 50m):
    // Overall ahead: u1, u2, o1 -> rank 4
    // Official ahead: o1 only -> official_rank 2 -> Silver (not Honorable!)
    let vruns = vec![
        VpRun {
            id: "v1".into(),
            session_id: "s1".into(),
            problem_index: 0,
            timestamp_seconds: 900,
            status: BoardRunStatus::Ac,
            source: "manual".into(),
            external_run_id: None,
        },
        VpRun {
            id: "v2".into(),
            session_id: "s1".into(),
            problem_index: 1,
            timestamp_seconds: 2_100,
            status: BoardRunStatus::Ac,
            source: "manual".into(),
            external_run_id: None,
        },
    ];

    let standings = compute_standings(
        &data,
        &StandingsOptions {
            cutoff_seconds: None,
            apply_freeze: false,
            rule_set: BoardRuleSet::Icpc,
            virtual_team: Some(("MyVP", &vruns)),
            ..Default::default()
        },
    );
    let vr = standings.virtual_row.as_ref().expect("virtual row");
    assert_eq!(vr.rank, Some(4));
    assert_eq!(vr.official_rank, Some(2));
    assert_eq!(vr.medal, Some(BoardMedal::Silver));
    let next = standings
        .virtual_next_medal
        .as_ref()
        .expect("next medal delta to Gold");
    assert_eq!(next.target_medal, BoardMedal::Gold);
    assert_eq!(next.solved_gap, 1);
    assert_eq!(next.penalty_gap_minutes, -10);

    // Zero official teams fallback: all active teams are unofficial -> official_rank falls back to rank.
    let all_unofficial = BoardContestData {
        meta,
        teams: data.teams[0..2].to_vec(),
        runs: data.runs[0..7].to_vec(),
    };
    let fallback = compute_standings(
        &all_unofficial,
        &StandingsOptions {
            cutoff_seconds: None,
            apply_freeze: false,
            rule_set: BoardRuleSet::Icpc,
            virtual_team: Some(("MyVP", &vruns)),
            ..Default::default()
        },
    );
    let fallback_vr = fallback.virtual_row.as_ref().expect("virtual row");
    assert_eq!(fallback.official_teams, 0);
    assert_eq!(fallback_vr.rank, Some(3));
    assert_eq!(fallback_vr.official_rank, Some(3));
    assert_eq!(fallback_vr.medal, Some(BoardMedal::Bronze));

    // Real teams receive fallback medals while preserving official_rank: None and is_unofficial: true.
    assert_eq!(fallback.rows.len(), 2);
    assert_eq!(fallback.rows[0].team_id, "u1");
    assert_eq!(fallback.rows[0].official_rank, None);
    assert!(fallback.rows[0].is_unofficial);
    assert_eq!(fallback.rows[0].medal, Some(BoardMedal::Gold));
    assert_eq!(fallback.rows[1].team_id, "u2");
    assert_eq!(fallback.rows[1].official_rank, None);
    assert!(fallback.rows[1].is_unofficial);
    assert_eq!(fallback.rows[1].medal, Some(BoardMedal::Silver));

    let gold_line = fallback
        .medal_lines
        .gold
        .as_ref()
        .expect("fallback gold line");
    assert_eq!(gold_line.cutoff_rank, 1);
    assert_eq!(gold_line.solved, 4);
    let silver_line = fallback
        .medal_lines
        .silver
        .as_ref()
        .expect("fallback silver line");
    assert_eq!(silver_line.cutoff_rank, 2);
    assert_eq!(silver_line.solved, 3);
    assert!(fallback.medal_lines.bronze.is_none());

    let fallback_next = fallback
        .virtual_next_medal
        .as_ref()
        .expect("fallback next medal delta to Silver");
    assert_eq!(fallback_next.target_medal, BoardMedal::Silver);
    assert_eq!(fallback_next.solved_gap, 1);
    assert_eq!(fallback_next.penalty_gap_minutes, -10);
}

#[test]
fn team_timeline_and_standings_honor_freeze_at_duration() {
    let meta = BoardContestMeta {
        id: "test::freeze-at-duration".into(),
        source_id: "test".into(),
        title: "Freeze At Duration".into(),
        year: Some(2026),
        group: Vec::new(),
        short_title: None,
        index_order: None,
        start_time: Some(1_700_000_000),
        duration_seconds: 18_000,
        frozen_seconds: 3_600,
        problem_count: 2,
        problem_labels: vec!["A".into(), "B".into()],
        penalty_minutes: 20,
        medals: None,
        groups: Default::default(),
        data_url: None,
        extra: Default::default(),
    };

    let teams = vec![BoardTeam {
        team_id: "t1".into(),
        name: "Team One".into(),
        organization: Some("UnivA".into()),
        members: Vec::new(),
        groups: vec!["official".into()],
    }];

    let runs = vec![
        // Pre-freeze first blood on A
        BoardRun {
            run_id: "r1".into(),
            team_id: "t1".into(),
            problem_index: 0,
            timestamp_seconds: 1_200,
            status: BoardRunStatus::Ac,
        },
        // Frozen-hour first blood on B (freeze_start = 14_400)
        BoardRun {
            run_id: "r2".into(),
            team_id: "t1".into(),
            problem_index: 1,
            timestamp_seconds: 15_600,
            status: BoardRunStatus::Ac,
        },
    ];

    let data = BoardContestData { meta, teams, runs };

    // At cutoff == duration (both explicit Some(18_000) and None) with apply_freeze == true,
    // frozen-hour verdicts are masked as Pending and first-blood flags are hidden.
    for cutoff in [Some(18_000), None] {
        let tl = team_timeline(&data, "t1", cutoff, true);
        assert_eq!(tl.len(), 2);
        assert_eq!(tl[0].status, BoardRunStatus::Ac);
        assert!(tl[0].is_first_blood);
        assert_eq!(tl[1].status, BoardRunStatus::Pending);
        assert!(!tl[1].is_first_blood);

        let st = compute_standings(
            &data,
            &StandingsOptions {
                cutoff_seconds: cutoff,
                apply_freeze: true,
                ..Default::default()
            },
        );
        assert!(st.is_frozen);
        assert_eq!(st.rows[0].solved, 1);
        assert_eq!(st.rows[0].cells[1].status, BoardProblemCellStatus::Frozen);
        assert!(!st.rows[0].cells[1].is_first_blood);
    }

    // With apply_freeze == false (final unfrozen board viewer), frozen-hour verdict & FB show.
    let unfrozen_tl = team_timeline(&data, "t1", None, false);
    assert_eq!(unfrozen_tl.len(), 2);
    assert_eq!(unfrozen_tl[1].status, BoardRunStatus::Ac);
    assert!(unfrozen_tl[1].is_first_blood);
}

#[test]
fn vp_finish_from_session_clears_freeze_and_matches_sqlite_finish() {
    let dir = tempfile::tempdir().unwrap();
    let mut svc = InfoService::open(dir.path().join("info.db")).unwrap();

    let psrc = svc
        .upsert_plugin_source(
            "vp-finish-parity",
            "vp-finish-parity",
            SourceKind::PluginBoard,
            "VP Finish Parity",
            Some(3600),
            true,
        )
        .unwrap();

    let data = BoardContestData {
        meta: BoardContestMeta {
            id: format!("{}::c1", psrc.id),
            source_id: psrc.id.clone(),
            title: "Finish Parity Contest".into(),
            year: Some(2026),
            group: Vec::new(),
            short_title: None,
            index_order: None,
            start_time: Some(1_700_000_000),
            duration_seconds: 18_000,
            frozen_seconds: 3_600,
            problem_count: 3,
            problem_labels: vec!["A".into(), "B".into(), "C".into()],
            penalty_minutes: 20,
            medals: Some(BoardMedalConfig::Count {
                gold: 1,
                silver: 1,
                bronze: 1,
            }),
            groups: Default::default(),
            data_url: None,
            extra: Default::default(),
        },
        teams: vec![
            BoardTeam {
                team_id: "u1".into(),
                name: "Unofficial Leader".into(),
                organization: Some("StarU".into()),
                members: Vec::new(),
                groups: vec!["unofficial".into()],
            },
            BoardTeam {
                team_id: "o1".into(),
                name: "Official One".into(),
                organization: Some("UnivA".into()),
                members: Vec::new(),
                groups: vec!["official".into()],
            },
            BoardTeam {
                team_id: "o2".into(),
                name: "Official Two".into(),
                organization: Some("UnivB".into()),
                members: Vec::new(),
                groups: vec!["official".into()],
            },
        ],
        runs: vec![
            // u1: 3 solved (ahead of VP, unofficial)
            BoardRun {
                run_id: "u1-a".into(),
                team_id: "u1".into(),
                problem_index: 0,
                timestamp_seconds: 600,
                status: BoardRunStatus::Ac,
            },
            BoardRun {
                run_id: "u1-b".into(),
                team_id: "u1".into(),
                problem_index: 1,
                timestamp_seconds: 1_200,
                status: BoardRunStatus::Ac,
            },
            BoardRun {
                run_id: "u1-c".into(),
                team_id: "u1".into(),
                problem_index: 2,
                timestamp_seconds: 15_000,
                status: BoardRunStatus::Ac,
            },
            // o1: 1 solved (behind VP)
            BoardRun {
                run_id: "o1-a".into(),
                team_id: "o1".into(),
                problem_index: 0,
                timestamp_seconds: 1_800,
                status: BoardRunStatus::Ac,
            },
            // o2: 1 solved (behind VP)
            BoardRun {
                run_id: "o2-a".into(),
                team_id: "o2".into(),
                problem_index: 0,
                timestamp_seconds: 2_400,
                status: BoardRunStatus::Ac,
            },
        ],
    };

    svc.ingest_plugin_board_index(&psrc.id, std::slice::from_ref(&data.meta))
        .unwrap();
    let cached = svc.ingest_plugin_board_data(&data).unwrap();

    // In-memory session with apply_freeze = true
    let mem_session = crate::VpSession {
        id: "vp-mem-parity".into(),
        contest_id: cached.id.clone(),
        contest_title: cached.title.clone(),
        team_name: "ParityVP".into(),
        started_at: 1_700_000_000,
        ended_at: None,
        elapsed_seconds: 0,
        apply_freeze: true,
        rule_set: BoardRuleSet::Icpc,
        final_rank: None,
        final_medal: None,
        solved_count: 0,
        penalty_minutes: 0,
    };
    let mem_runs = vec![
        VpRun {
            id: "r1".into(),
            session_id: mem_session.id.clone(),
            problem_index: 0,
            timestamp_seconds: 900,
            status: BoardRunStatus::Ac,
            source: "manual".into(),
            external_run_id: None,
        },
        VpRun {
            id: "r2".into(),
            session_id: mem_session.id.clone(),
            problem_index: 1,
            timestamp_seconds: 1_800,
            status: BoardRunStatus::Ac,
            source: "manual".into(),
            external_run_id: None,
        },
    ];
    assert!(mem_session.apply_freeze);

    let mem_finished = svc
        .compute_vp_finish_from_session(&mem_session, &mem_runs, Some(18_000))
        .unwrap();

    // Finishing clears apply_freeze and persists official rank (#1, Gold) rather than overall rank (#2).
    assert!(mem_finished.session.ended_at.is_some());
    assert!(!mem_finished.session.apply_freeze);
    assert!(!mem_finished.standings.is_frozen);
    assert_eq!(mem_finished.session.final_rank, Some(1));
    assert_eq!(mem_finished.session.final_medal, Some(BoardMedal::Gold));
    assert_eq!(mem_finished.session.solved_count, 2);
    assert_eq!(mem_finished.session.penalty_minutes, 45);
}

#[test]
fn xcpcio_millisecond_board_infers_contest_wide_unit_for_early_runs() {
    let config_json = r#"{
      "contest_name": "5h Millisecond XCPCIO Board",
      "start_time": 1730595600,
      "end_time": 1730613600,
      "frozen_time": 3600,
      "penalty": 1200,
      "problem_id": ["A", "B", "C", "D"]
    }"#;
    let team_json = r#"{
      "t1": { "name": "Fast Team", "organization": "PKU", "official": true }
    }"#;
    // All early runs between 5s and 120s in milliseconds, plus one out-of-contest run at 20000s (20_000_000 ms).
    let run_json = r#"[
      { "submission_id": 1, "team_id": "t1", "problem_id": "A", "timestamp": 5000, "status": "AC" },
      { "submission_id": 2, "team_id": "t1", "problem_id": "B", "timestamp": 45000, "status": "AC" },
      { "submission_id": 3, "team_id": "t1", "problem_id": "C", "timestamp": 120000, "status": "AC" }
    ]"#;

    let data = parse_xcpcio_contest(
        config_json.as_bytes(),
        team_json.as_bytes(),
        run_json.as_bytes(),
        "xcpcio:ms",
        "ms-early",
    )
    .expect("parse ms xcpcio board");

    assert_eq!(data.meta.duration_seconds, 18_000);
    assert_eq!(data.runs.len(), 3);
    assert_eq!(data.runs[0].timestamp_seconds, 5);
    assert_eq!(data.runs[1].timestamp_seconds, 45);
    assert_eq!(data.runs[2].timestamp_seconds, 120);

    let standings = compute_standings(&data, &StandingsOptions::default());
    assert_eq!(standings.rows.len(), 1);
    assert_eq!(standings.rows[0].solved, 3);
    assert_eq!(standings.rows[0].cells[0].ac_time_seconds, Some(5));
    assert_eq!(standings.rows[0].cells[1].ac_time_seconds, Some(45));
    assert_eq!(standings.rows[0].cells[2].ac_time_seconds, Some(120));

    // Also verify out-of-contest runs (> duration_seconds) are still dropped by compute_standings.
    let run_with_overtime = r#"[
      { "submission_id": 1, "team_id": "t1", "problem_id": "A", "timestamp": 5000, "status": "AC" },
      { "submission_id": 2, "team_id": "t1", "problem_id": "B", "timestamp": 45000, "status": "AC" },
      { "submission_id": 3, "team_id": "t1", "problem_id": "C", "timestamp": 120000, "status": "AC" },
      { "submission_id": 4, "team_id": "t1", "problem_id": "D", "timestamp": 20000000, "status": "AC" }
    ]"#;
    let data_overtime = parse_xcpcio_contest(
        config_json.as_bytes(),
        team_json.as_bytes(),
        run_with_overtime.as_bytes(),
        "xcpcio:ms",
        "ms-overtime",
    )
    .expect("parse ms xcpcio board with overtime");
    assert_eq!(data_overtime.runs[3].timestamp_seconds, 20_000);
    let standings_overtime = compute_standings(&data_overtime, &StandingsOptions::default());
    assert_eq!(standings_overtime.rows[0].solved, 3);
    assert_eq!(standings_overtime.rows[0].cells[3].ac_time_seconds, None);
}

#[test]
fn clics_hidden_and_observer_groups_mark_teams_unofficial() {
    let contest = br#"{"id":"c1","name":"CLICS Groups Test","duration":"5:00:00"}"#;
    let problems = br#"[{"id":"p1","label":"A","ordinal":0}]"#;
    let groups = br#"[
      {"id":"g_off","name":"Participants","hidden":false},
      {"id":"g_obs","name":"Observers","hidden":false},
      {"id":"g_hid","name":"System","hidden":true}
    ]"#;
    let teams = br#"[
      {"id":"t_obs","name":"Observer Team","group_ids":["g_obs"]},
      {"id":"t_hid_grp","name":"Hidden Group Team","group_ids":["g_hid"]},
      {"id":"t_hid_team","name":"Hidden Team","group_ids":["g_off"],"hidden":true},
      {"id":"t_off","name":"Official Team","group_ids":["g_off"]}
    ]"#;
    let submissions = br#"[
      {"id":"s1","team_id":"t_obs","problem_id":"p1","contest_time":"0:05:00"},
      {"id":"s2","team_id":"t_hid_grp","problem_id":"p1","contest_time":"0:10:00"},
      {"id":"s3","team_id":"t_hid_team","problem_id":"p1","contest_time":"0:15:00"},
      {"id":"s4","team_id":"t_off","problem_id":"p1","contest_time":"0:20:00"}
    ]"#;
    let judgements = br#"[
      {"id":"1","submission_id":"s1","judgement_type_id":"AC","valid":true},
      {"id":"2","submission_id":"s2","judgement_type_id":"AC","valid":true},
      {"id":"3","submission_id":"s3","judgement_type_id":"AC","valid":true},
      {"id":"4","submission_id":"s4","judgement_type_id":"AC","valid":true}
    ]"#;

    let data = parse_clics_contest_json(
        contest,
        problems,
        Some(groups),
        None,
        teams,
        submissions,
        Some(judgements),
        "clics:test",
    )
    .expect("parse clics contest");

    // Verify meta.groups maps canonical group IDs to display labels, team.groups stores canonical
    // group IDs, and unofficial tags were applied.
    assert_eq!(
        data.meta.groups.get("g_off").map(String::as_str),
        Some("Participants")
    );
    assert_eq!(
        data.meta.groups.get("g_obs").map(String::as_str),
        Some("Observers")
    );
    assert_eq!(
        data.meta.groups.get("g_hid").map(String::as_str),
        Some("System")
    );

    let by_id: HashMap<&str, &BoardTeam> =
        data.teams.iter().map(|t| (t.team_id.as_str(), t)).collect();
    assert!(by_id["t_obs"].groups.iter().any(|g| g == "g_obs"));
    assert!(by_id["t_obs"].groups.iter().any(|g| g == "unofficial"));
    assert!(by_id["t_hid_grp"].groups.iter().any(|g| g == "g_hid"));
    assert!(by_id["t_hid_grp"].groups.iter().any(|g| g == "unofficial"));
    assert!(by_id["t_hid_team"].groups.iter().any(|g| g == "g_off"));
    assert!(by_id["t_hid_team"].groups.iter().any(|g| g == "unofficial"));
    assert!(by_id["t_off"].groups.iter().any(|g| g == "g_off"));
    assert!(!by_id["t_off"].groups.iter().any(|g| g == "unofficial"));

    let standings = compute_standings(&data, &StandingsOptions::default());
    let row_by_id: HashMap<&str, &crate::board_model::BoardRow> = standings
        .rows
        .iter()
        .map(|r| (r.team_id.as_str(), r))
        .collect();
    assert_eq!(row_by_id["t_obs"].official_rank, None);
    assert_eq!(row_by_id["t_hid_grp"].official_rank, None);
    assert_eq!(row_by_id["t_hid_team"].official_rank, None);
    assert_eq!(row_by_id["t_off"].official_rank, Some(1));

    // Filtering by canonical CLICS group IDs from meta.groups returns matching teams.
    let g_off_standings = compute_standings(
        &data,
        &StandingsOptions {
            group_filter: Some("g_off"),
            ..Default::default()
        },
    );
    let g_off_ids: Vec<&str> = g_off_standings
        .rows
        .iter()
        .map(|r| r.team_id.as_str())
        .collect();
    assert_eq!(g_off_ids, vec!["t_hid_team", "t_off"]);

    let g_obs_standings = compute_standings(
        &data,
        &StandingsOptions {
            group_filter: Some("g_obs"),
            ..Default::default()
        },
    );
    let g_obs_ids: Vec<&str> = g_obs_standings
        .rows
        .iter()
        .map(|r| r.team_id.as_str())
        .collect();
    assert_eq!(g_obs_ids, vec!["t_obs"]);
}

#[test]
fn xcpcio_explicit_official_false_marks_team_unofficial() {
    let config_json = r#"{
      "contest_name": "XCPCIO Official False Test",
      "start_time": 1730595600,
      "end_time": 1730613600,
      "problem_id": ["A"]
    }"#;
    let team_json = r#"{
      "t_false": { "name": "Star Bool", "official": false },
      "t_zero": { "name": "Star Zero", "official": 0 },
      "t_str_false": { "name": "Star Str", "official": "false" },
      "t_omitted": { "name": "Default Official" },
      "t_true": { "name": "Explicit Official", "official": true }
    }"#;
    let run_json = r#"[
      { "team_id": "t_false", "problem_id": "A", "timestamp": 100, "status": "AC" },
      { "team_id": "t_zero", "problem_id": "A", "timestamp": 200, "status": "AC" },
      { "team_id": "t_str_false", "problem_id": "A", "timestamp": 300, "status": "AC" },
      { "team_id": "t_omitted", "problem_id": "A", "timestamp": 400, "status": "AC" },
      { "team_id": "t_true", "problem_id": "A", "timestamp": 500, "status": "AC" }
    ]"#;

    let data = parse_xcpcio_contest(
        config_json.as_bytes(),
        team_json.as_bytes(),
        run_json.as_bytes(),
        "xcpcio:test",
        "official-false",
    )
    .expect("parse xcpcio");

    let standings = compute_standings(&data, &StandingsOptions::default());
    let row_by_id: HashMap<&str, &crate::board_model::BoardRow> = standings
        .rows
        .iter()
        .map(|r| (r.team_id.as_str(), r))
        .collect();
    assert_eq!(row_by_id["t_false"].official_rank, None);
    assert_eq!(row_by_id["t_zero"].official_rank, None);
    assert_eq!(row_by_id["t_str_false"].official_rank, None);
    assert_eq!(row_by_id["t_omitted"].official_rank, Some(1));
    assert_eq!(row_by_id["t_true"].official_rank, Some(2));
}

#[test]
fn clics_event_feed_and_rest_rejudge_ordering() {
    // Event feed: judgement "2" (WA) arrives before judgement "10" (AC).
    // Lexicographical BTreeMap ordering would put "10" before "2" and revert to WA.
    let ndjson = concat!(
        r#"{"type":"contest","id":"c1","data":{"id":"c1","name":"Rejudge Test","duration":"5:00:00"}}"#,
        "\n",
        r#"{"type":"problems","id":"p1","data":{"id":"p1","label":"A","ordinal":0}}"#,
        "\n",
        r#"{"type":"teams","id":"t1","data":{"id":"t1","name":"Team 1"}}"#,
        "\n",
        r#"{"type":"submissions","id":"s1","data":{"id":"s1","team_id":"t1","problem_id":"p1","contest_time":"0:10:00"}}"#,
        "\n",
        r#"{"type":"judgements","id":"2","data":{"id":"2","submission_id":"s1","judgement_type_id":"WA","valid":true}}"#,
        "\n",
        r#"{"type":"judgements","id":"10","data":{"id":"10","submission_id":"s1","judgement_type_id":"AC","valid":true}}"#,
        "\n",
    );
    let feed_data =
        parse_clics_event_feed(ndjson.as_bytes(), "clics:feed").expect("parse event feed");
    assert_eq!(feed_data.runs.len(), 1);
    assert_eq!(feed_data.runs[0].status, BoardRunStatus::Ac);

    // REST API: judgements returned in lexicographical order ("10" before "2") or out-of-order timestamps.
    let contest = br#"{"id":"c1","name":"REST Rejudge","duration":"5:00:00"}"#;
    let problems = br#"[{"id":"p1","label":"A","ordinal":0},{"id":"p2","label":"B","ordinal":1}]"#;
    let teams = br#"[{"id":"t1","name":"Team 1"}]"#;
    let submissions = br#"[
      {"id":"s1","team_id":"t1","problem_id":"p1","contest_time":"0:10:00"},
      {"id":"s2","team_id":"t1","problem_id":"p2","contest_time":"0:20:00"}
    ]"#;
    let judgements = br#"[
      {"id":"10","submission_id":"s1","judgement_type_id":"AC","valid":true},
      {"id":"2","submission_id":"s1","judgement_type_id":"WA","valid":true},
      {"id":"j_new","submission_id":"s2","judgement_type_id":"AC","valid":true,"start_time":"2025-09-01T08:25:00Z"},
      {"id":"j_old","submission_id":"s2","judgement_type_id":"TLE","valid":true,"start_time":"2025-09-01T08:21:00Z"}
    ]"#;
    let rest_data = parse_clics_contest_json(
        contest,
        problems,
        None,
        None,
        teams,
        submissions,
        Some(judgements),
        "clics:rest",
    )
    .expect("parse rest clics");
    assert_eq!(rest_data.runs.len(), 2);
    assert_eq!(rest_data.runs[0].status, BoardRunStatus::Ac);
    assert_eq!(rest_data.runs[1].status, BoardRunStatus::Ac);
}

#[test]
fn je_and_se_verdicts_add_zero_penalty_while_penalized_verdicts_remain() {
    for non_penalized in ["JE", "SE", "JUDGE_ERROR", "SYSTEM_ERROR", "CE"] {
        let status = BoardRunStatus::parse_lenient(non_penalized);
        assert!(
            !status.counts_as_penalty(),
            "{non_penalized} should not count as penalty"
        );
        assert!(
            !status.is_pending(),
            "{non_penalized} should not be treated as pending"
        );
    }

    for penalized in ["WA", "TLE", "MLE", "RE", "PE", "OLE"] {
        let status = BoardRunStatus::parse_lenient(penalized);
        assert!(
            status.counts_as_penalty(),
            "{penalized} should count as penalty"
        );
    }

    let config_json = r#"{
      "contest_name": "Verdict Penalty Test",
      "start_time": 1730595600,
      "end_time": 1730613600,
      "penalty": 1200,
      "problem_id": ["A"]
    }"#;
    let team_json = r#"{
      "t_je": { "name": "Judge Error Team" },
      "t_pe": { "name": "Presentation Error Team" }
    }"#;
    let run_json = r#"[
      { "team_id": "t_je", "problem_id": "A", "timestamp": 300, "status": "JE" },
      { "team_id": "t_je", "problem_id": "A", "timestamp": 400, "status": "SE" },
      { "team_id": "t_je", "problem_id": "A", "timestamp": 600, "status": "AC" },
      { "team_id": "t_pe", "problem_id": "A", "timestamp": 300, "status": "PE" },
      { "team_id": "t_pe", "problem_id": "A", "timestamp": 400, "status": "OLE" },
      { "team_id": "t_pe", "problem_id": "A", "timestamp": 600, "status": "AC" }
    ]"#;

    let data = parse_xcpcio_contest(
        config_json.as_bytes(),
        team_json.as_bytes(),
        run_json.as_bytes(),
        "xcpcio:verdict",
        "je-se",
    )
    .expect("parse verdict contest");

    let standings = compute_standings(&data, &StandingsOptions::default());
    assert_eq!(standings.rows[0].team_id, "t_je");
    assert_eq!(standings.rows[0].cells[0].attempts, 0);
    assert_eq!(standings.rows[0].penalty_minutes, 10);

    assert_eq!(standings.rows[1].team_id, "t_pe");
    assert_eq!(standings.rows[1].cells[0].attempts, 2);
    assert_eq!(standings.rows[1].penalty_minutes, 50);
}
