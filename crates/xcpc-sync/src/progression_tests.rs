use std::collections::BTreeMap;
use std::time::Instant;

use tempfile::TempDir;
use xcpc_domain::{
    AchievementDef, AchievementKind, AchievementMetric, AchievementRule, BUILTIN_DEFAULT_PRESET_ID,
    BUILTIN_SFOI_SHEET_ID, Difficulty, LocalizedText, MasteryLevel, PROGRESSION_CONFIG_REL_PATH,
    ProblemSheetDef, ProblemSheetItemDef, ProblemSheetSectionDef, ProficiencySource,
    SKILL_STATES_REL_PATH, SheetSourceKind, SkillDomainDef, SkillManualStatus, SkillNodeDef,
    SkillTreeDef, SnippetVerifyReport, SnippetVerifyStatus, TrainingLogEntry, TrainingLogStatus,
};
use xcpc_plugin::{OjAccountSync, OjContest, OjRatingChange, OjSubmission};
use xcpc_storage::{Workspace, init_workspace};

use crate::db::SyncDb;
use crate::progression::{
    PluginProgressionOverlay, PluginSkillTreePreset, ProgressionOptions, VerifiedSnippetRecord,
    compute_progression, read_skill_states, set_skill_node_manual_status,
};
use crate::sheets::{
    PluginProblemSheet, ToggleSheetItemAcRequest, add_workspace_sheet_item, create_workspace_sheet,
    toggle_sheet_item_ac, upsert_workspace_sheet_section,
};

#[allow(clippy::too_many_arguments)]
fn make_sub(
    platform: &str,
    sub_id: &str,
    problem_key: &str,
    verdict: &str,
    rating: Option<i64>,
    tags: &[&str],
    lang: Option<&str>,
    submitted_at: i64,
    contest_id: Option<&str>,
) -> OjSubmission {
    OjSubmission {
        submission_id: sub_id.to_owned(),
        handle: "alice".to_owned(),
        contest_id: contest_id.map(str::to_owned),
        problem_index: None,
        problem_key: problem_key.to_owned(),
        problem_title: format!("Problem {problem_key}"),
        problem_url: Some(format!("https://{platform}.example/p/{problem_key}")),
        raw_rating: rating.map(|r| r as f64),
        normalized_rating: rating,
        tags: tags.iter().map(|s| (*s).to_owned()).collect(),
        verdict: verdict.to_owned(),
        language: lang.map(str::to_owned),
        submitted_at,
    }
}

/// Maps a native rating onto the 5 self-rated levels the way the old rating bands did.
fn band_level(raw: Option<f64>) -> Difficulty {
    match raw.map(|r| r as i64) {
        Some(r) if r >= 2400 => Difficulty::VeryHard,
        Some(r) if r >= 2000 => Difficulty::Hard,
        Some(r) if r >= 1600 => Difficulty::Medium,
        Some(r) if r >= 1200 => Difficulty::Easy,
        _ => Difficulty::VeryEasy,
    }
}

/// A workspace whose `training/difficulty.toml` self-rates each rated submission's problem.
fn band_rated_workspace(platform: &str, subs: &[OjSubmission]) -> (TempDir, Workspace) {
    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    for sub in subs.iter().filter(|s| s.raw_rating.is_some()) {
        ws.set_training_difficulty(
            &[format!("{platform}:{}", sub.problem_key)],
            Some(band_level(sub.raw_rating)),
        )
        .unwrap();
    }
    (dir, ws)
}

fn find_node<'a>(
    prog: &'a crate::progression::TrainingProgression,
    id: &str,
) -> &'a crate::progression::SkillNodeState {
    prog.nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap_or_else(|| panic!("node {id:?} not found"))
}

fn find_ach<'a>(
    prog: &'a crate::progression::TrainingProgression,
    id: &str,
) -> &'a crate::progression::AchievementState {
    prog.achievements
        .iter()
        .find(|a| a.id == id)
        .unwrap_or_else(|| panic!("achievement {id:?} not found"))
}

#[test]
fn coarse_tag_isolation_and_unidirectional_domain_summary() {
    let mut db = SyncDb::open_in_memory().unwrap();
    let subs = vec![
        make_sub(
            "codeforces",
            "1",
            "1000A",
            "AC",
            Some(1600),
            &["dp"],
            Some("GNU C++20"),
            1_700_000_000,
            None,
        ),
        make_sub(
            "codeforces",
            "2",
            "1000B",
            "AC",
            Some(1800),
            &["dp", "tree-dp"],
            Some("GNU C++20"),
            1_700_000_100,
            None,
        ),
    ];
    db.upsert_submissions("codeforces", &subs, "2026-01-01T00:00:00Z")
        .unwrap();

    let prog = compute_progression(&db, None, &ProgressionOptions::default()).unwrap();

    assert_eq!(find_node(&prog, "dp-linear").solves, 2);
    assert_eq!(find_node(&prog, "dp-tree").solves, 1);
    assert_eq!(find_node(&prog, "dp-cht").solves, 0);
    assert_eq!(find_node(&prog, "dp-interval").solves, 0);

    let dp_dom = prog.domains.iter().find(|d| d.id == "dp").unwrap();
    assert_eq!(dp_dom.unique_solves, 2);
    assert_eq!(dp_dom.lit_nodes, 2);
}

#[test]
fn unified_proficiency_unrated_tags_snippet_bonus_and_dual_path() {
    let mut db = SyncDb::open_in_memory().unwrap();
    let mut subs = Vec::new();
    // 6 UNRATED Luogu problems on `greedy`: 6 * 15 = 90 >= 85 -> Proficient without any rating!
    for i in 0..6 {
        subs.push(make_sub(
            "luogu",
            &format!("g{i}"),
            &format!("U900{i}"),
            "AC",
            None,
            &["greedy"],
            Some("C++20"),
            1_700_000_000 + i * 100,
            None,
        ));
    }
    // 2 solves on `segtree` self-rated Medium (2 * 20 = 40) + verified snippet (+15) => 55 => Familiar!
    for i in 0..2 {
        subs.push(make_sub(
            "codeforces",
            &format!("s{i}"),
            &format!("1800{i}"),
            "AC",
            Some(1800),
            &["segtree"],
            Some("GNU C++20"),
            1_700_010_000 + i * 100,
            None,
        ));
    }
    db.upsert_submissions("luogu", &subs[..6], "2026-01-01T00:00:00Z")
        .unwrap();
    db.upsert_submissions("codeforces", &subs[6..], "2026-01-01T00:00:00Z")
        .unwrap();
    let (_ws_dir, ws) = band_rated_workspace("codeforces", &subs[6..]);

    let opts = ProgressionOptions {
        verified_snippets_override: Some(vec![
            VerifiedSnippetRecord {
                slug: "segtree".to_owned(),
                title: "Lazy Segment Tree".to_owned(),
                tags: vec!["segment-tree".to_owned()],
                verified_at: 1_700_010_050,
            },
            // Zero-solve node `hld` with verified snippet (+15) -> Novice, source = Snippet!
            VerifiedSnippetRecord {
                slug: "hld-template".to_owned(),
                title: "Heavy-Light Decomposition".to_owned(),
                tags: vec!["树链剖分".to_owned()],
                verified_at: 1_700_010_060,
            },
        ]),
        ..ProgressionOptions::default()
    };

    let prog = compute_progression(&db, Some(&ws), &opts).unwrap();

    let greedy = find_node(&prog, "greedy");
    assert_eq!(greedy.proficiency, 90);
    assert_eq!(greedy.proven_level, MasteryLevel::Proficient);
    assert_eq!(greedy.proficiency_source, ProficiencySource::Tags);
    assert!(greedy.max_difficulty.is_none());

    let seg = find_node(&prog, "segtree");
    assert_eq!(seg.proficiency, 55);
    assert_eq!(seg.proven_level, MasteryLevel::Familiar);
    assert_eq!(seg.proficiency_source, ProficiencySource::Tags);
    assert_eq!(seg.verified_snippets.len(), 1);

    let hld = find_node(&prog, "hld");
    assert_eq!(hld.proficiency, 15);
    assert_eq!(hld.proven_level, MasteryLevel::Novice);
    assert_eq!(hld.proficiency_source, ProficiencySource::Snippet);
}

#[test]
fn sheet_required_optional_weights_bidirectional_binding_and_recommendations() {
    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    let mut db = SyncDb::open_in_memory().unwrap();

    // Disable builtin SFOI sheet so we test a controlled workspace sheet cleanly.
    ws.write(
        PROGRESSION_CONFIG_REL_PATH,
        format!("disabled_sheets = [\"{BUILTIN_SFOI_SHEET_ID}\"]\n").as_bytes(),
    )
    .unwrap();

    // Create a workspace sheet with 2 required + 2 optional items bound to `intro-warmup`,
    // and another section bound to `intro-basics` (which depends on `intro-warmup`).
    create_workspace_sheet(
        &ws,
        "sprint-sheet",
        LocalizedText::bilingual("冲刺题单", "Sprint Sheet"),
        None,
    )
    .unwrap();
    upsert_workspace_sheet_section(
        &ws,
        "sprint-sheet",
        ProblemSheetSectionDef {
            id: "sec-warmup".to_owned(),
            name: LocalizedText::bilingual("热身章节", "Warmup"),
            description: None,
            skill_nodes: vec!["intro-warmup".to_owned()],
            items: vec![
                ProblemSheetItemDef {
                    platform: Some("luogu".to_owned()),
                    problem_key: Some("P1000".to_owned()),
                    problem_id: None,
                    title: Some("P1000".to_owned()),
                    url: Some("https://www.luogu.com.cn/problem/P1000".to_owned()),
                    rating: None,
                    required: true,
                    note: None,
                },
                ProblemSheetItemDef {
                    platform: Some("luogu".to_owned()),
                    problem_key: Some("P1001".to_owned()),
                    problem_id: None,
                    title: Some("P1001".to_owned()),
                    url: Some("https://www.luogu.com.cn/problem/P1001".to_owned()),
                    rating: None,
                    required: true,
                    note: None,
                },
                ProblemSheetItemDef {
                    platform: Some("luogu".to_owned()),
                    problem_key: Some("P1002".to_owned()),
                    problem_id: None,
                    title: Some("P1002".to_owned()),
                    url: Some("https://www.luogu.com.cn/problem/P1002".to_owned()),
                    rating: None,
                    required: false,
                    note: None,
                },
                ProblemSheetItemDef {
                    platform: Some("luogu".to_owned()),
                    problem_key: Some("P1003".to_owned()),
                    problem_id: None,
                    title: Some("P1003".to_owned()),
                    url: Some("https://www.luogu.com.cn/problem/P1003".to_owned()),
                    rating: None,
                    required: false,
                    note: None,
                },
            ],
        },
    )
    .unwrap();
    upsert_workspace_sheet_section(
        &ws,
        "sprint-sheet",
        ProblemSheetSectionDef {
            id: "sec-basics".to_owned(),
            name: LocalizedText::bilingual("基础章节", "Basics"),
            description: None,
            skill_nodes: vec!["intro-basics".to_owned()],
            items: vec![ProblemSheetItemDef {
                platform: Some("luogu".to_owned()),
                problem_key: Some("P1421".to_owned()),
                problem_id: None,
                title: Some("P1421".to_owned()),
                url: Some("https://www.luogu.com.cn/problem/P1421".to_owned()),
                rating: None,
                required: true,
                note: None,
            }],
        },
    )
    .unwrap();

    // Solve 1 of 2 required + 2 of 2 optional (75*0.5 + 25*1.0 = 62.5 -> 63) + snippet (+15) = 78 -> Familiar
    // Even if score reached >=85 via snippet (not here: 78), required gate blocks Proficient until all required AC!
    let base_ts = 1_770_000_000i64;
    db.upsert_submissions(
        "luogu",
        &[
            make_sub("luogu", "1", "P1000", "AC", None, &[], None, base_ts, None),
            make_sub(
                "luogu",
                "2",
                "P1002",
                "AC",
                None,
                &[],
                None,
                base_ts + 100,
                None,
            ),
            make_sub(
                "luogu",
                "3",
                "P1003",
                "AC",
                None,
                &[],
                None,
                base_ts + 200,
                None,
            ),
        ],
        "2026-02-01T00:00:00Z",
    )
    .unwrap();

    let prog1 = compute_progression(&db, Some(&ws), &ProgressionOptions::default()).unwrap();
    // Builtin sheet disabled, only workspace sheet active.
    assert_eq!(prog1.sheets.len(), 1);
    assert_eq!(prog1.sheets[0].id, "sprint-sheet");
    assert_eq!(prog1.sheets[0].source, SheetSourceKind::Workspace);
    assert!(prog1.sheets[0].editable);

    let warmup = find_node(&prog1, "intro-warmup");
    assert_eq!(warmup.proficiency, 63);
    assert_eq!(warmup.proven_level, MasteryLevel::Familiar);
    assert_eq!(warmup.proficiency_source, ProficiencySource::Sheet);
    assert_eq!(warmup.bound_sections.len(), 1);
    // Remaining required item P1001 should be the #1 recommended problem!
    assert!(!prog1.recommended_problems.is_empty());
    assert_eq!(
        prog1.recommended_problems[0].problem_key.as_deref(),
        Some("P1001")
    );
    assert_eq!(prog1.recommended_problems[0].node_id, "intro-warmup");

    // Now quick-mark P1001 and P1421 as AC via toggle_sheet_item_ac (writes to training/logs.jsonl)!
    toggle_sheet_item_ac(
        &ws,
        &ToggleSheetItemAcRequest {
            platform: Some("luogu".to_owned()),
            problem_key: Some("P1001".to_owned()),
            problem_id: None,
            title: Some("P1001".to_owned()),
            url: None,
            solved: true,
        },
    )
    .unwrap();
    toggle_sheet_item_ac(
        &ws,
        &ToggleSheetItemAcRequest {
            platform: Some("luogu".to_owned()),
            problem_key: Some("P1421".to_owned()),
            problem_id: None,
            title: Some("P1421".to_owned()),
            url: None,
            solved: true,
        },
    )
    .unwrap();

    let prog2 = compute_progression(&db, Some(&ws), &ProgressionOptions::default()).unwrap();
    assert_eq!(find_node(&prog2, "intro-warmup").proficiency, 100);
    assert_eq!(
        find_node(&prog2, "intro-warmup").proven_level,
        MasteryLevel::Proficient
    );
    assert!(prog2.sheets[0].completed);
    assert_eq!(prog2.sheets[0].completed_sections, 2);

    // Check 3 new sheet achievements!
    assert_eq!(find_ach(&prog2, "sheet-items").current_value, 5);
    assert_eq!(find_ach(&prog2, "sheet-chapters").current_value, 2);
    assert_eq!(find_ach(&prog2, "sheet-chapters").current_tier, 1);
    assert!(find_ach(&prog2, "sheet-clear").unlocked);
    assert_eq!(
        find_ach(&prog2, "sheet-clear").trigger_label.as_deref(),
        Some("冲刺题单")
    );

    // Undo P1421 AC via toggle_sheet_item_ac(solved = false) -> appends Clear!
    toggle_sheet_item_ac(
        &ws,
        &ToggleSheetItemAcRequest {
            platform: Some("luogu".to_owned()),
            problem_key: Some("P1421".to_owned()),
            problem_id: None,
            title: Some("P1421".to_owned()),
            url: None,
            solved: false,
        },
    )
    .unwrap();
    let prog3 = compute_progression(&db, Some(&ws), &ProgressionOptions::default()).unwrap();
    assert!(!prog3.sheets[0].completed);
    assert_eq!(prog3.sheets[0].completed_sections, 1);

    // Test add_workspace_sheet_item & read-only enforcement.
    add_workspace_sheet_item(
        &ws,
        "sprint-sheet",
        "sec-basics",
        ProblemSheetItemDef {
            platform: Some("luogu".to_owned()),
            problem_key: Some("P1909".to_owned()),
            problem_id: None,
            title: Some("P1909".to_owned()),
            url: None,
            rating: None,
            required: false,
            note: None,
        },
    )
    .unwrap();
    let ro_ws = Workspace::open(dir.path(), true).unwrap();
    assert!(create_workspace_sheet(&ro_ws, "ro-sheet", LocalizedText::from("RO"), None).is_err());
}

#[test]
fn manual_overrides_self_assessed_auto_upgrade_and_recommended_next() {
    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    let mut db = SyncDb::open_in_memory().unwrap();

    // Manually mark `intro-warmup` as Proficient (0 solves -> self_assessed = true) and `intro-arrays` as Learning.
    set_skill_node_manual_status(&ws, "intro-warmup", SkillManualStatus::Proficient).unwrap();
    set_skill_node_manual_status(&ws, "intro-arrays", SkillManualStatus::Learning).unwrap();

    let prog1 = compute_progression(&db, Some(&ws), &ProgressionOptions::default()).unwrap();
    let w1 = find_node(&prog1, "intro-warmup");
    assert_eq!(w1.level, MasteryLevel::Proficient);
    assert_eq!(w1.proven_level, MasteryLevel::Untouched);
    assert!(w1.self_assessed);

    // `intro-basics` depends on `intro-warmup` (lit via self-assessed Proficient) -> recommended_next = true!
    assert!(find_node(&prog1, "intro-basics").recommended_next);
    // `intro-strings` depends on `intro-arrays` (Learning, not lit) -> recommended_next = false!
    assert!(!find_node(&prog1, "intro-strings").recommended_next);
    assert_eq!(
        find_node(&prog1, "intro-arrays").level,
        MasteryLevel::Learning
    );

    // Solve all 3 SFOI items in `intro-warmup` (P1000, P1001, P1008) -> 100% sheet proficiency -> auto-upgrades!
    db.upsert_submissions(
        "luogu",
        &[
            make_sub(
                "luogu",
                "w1",
                "P1000",
                "AC",
                None,
                &[],
                None,
                1_700_000_000,
                None,
            ),
            make_sub(
                "luogu",
                "w2",
                "P1001",
                "AC",
                None,
                &[],
                None,
                1_700_000_100,
                None,
            ),
            make_sub(
                "luogu",
                "w3",
                "P1008",
                "AC",
                None,
                &[],
                None,
                1_700_000_200,
                None,
            ),
        ],
        "2026-01-01T00:00:00Z",
    )
    .unwrap();

    let prog2 = compute_progression(&db, Some(&ws), &ProgressionOptions::default()).unwrap();
    let w2 = find_node(&prog2, "intro-warmup");
    assert_eq!(w2.level, MasteryLevel::Proficient);
    assert_eq!(w2.proven_level, MasteryLevel::Proficient);
    assert!(
        !w2.self_assessed,
        "must auto-upgrade once sheet solves qualify"
    );
}

#[test]
fn skill_states_atomic_roundtrip_and_readonly_enforcement() {
    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();

    set_skill_node_manual_status(&ws, "dsu", SkillManualStatus::Proficient).unwrap();
    set_skill_node_manual_status(&ws, "bbst", SkillManualStatus::Learning).unwrap();

    let states = read_skill_states(&ws).unwrap();
    assert_eq!(states.get("dsu"), SkillManualStatus::Proficient);
    assert_eq!(states.get("bbst"), SkillManualStatus::Learning);

    set_skill_node_manual_status(&ws, "dsu", SkillManualStatus::Auto).unwrap();
    let raw = ws.read_text(SKILL_STATES_REL_PATH).unwrap();
    assert!(!raw.contains("dsu"));
    assert!(raw.contains("bbst = \"learning\""));

    let ro_ws = Workspace::open(dir.path(), true).unwrap();
    assert!(set_skill_node_manual_status(&ro_ws, "bbst", SkillManualStatus::Auto).is_err());
}

#[test]
fn all_core_achievement_metrics_and_exact_date_backtracking() {
    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    let mut db = SyncDb::open_in_memory().unwrap();

    let day0: i64 = 1_772_323_200; // 2026-03-01 00:00:00 UTC
    let day = 86_400i64;

    let contests = vec![OjContest {
        contest_id: "1984".to_owned(),
        name: "Codeforces Round 950".to_owned(),
        start_time: day0,
        duration_sec: 7200,
        url: None,
        format: None,
    }];
    db.upsert_contests("codeforces", &contests, "2026-03-10T00:00:00Z")
        .unwrap();

    let rating_history: Vec<OjRatingChange> = (0..5)
        .map(|i| OjRatingChange {
            contest_id: format!("{}", 1980 + i),
            contest_name: format!("CF Round {}", 946 + i),
            rating_before: 1500 + i * 50,
            rating_after: 1550 + i * 50,
            rank: Some(200),
            at: day0 + i * day,
        })
        .collect();
    db.upsert_account(
        "codeforces",
        &OjAccountSync {
            handle: "alice".to_owned(),
            rating: Some(1750),
            max_rating: Some(1750),
            rank: Some("expert".to_owned()),
            rating_history,
        },
        "2026-03-10T00:00:00Z",
    )
    .unwrap();

    let mut subs = Vec::new();
    // Post-contest upsolve
    subs.push(make_sub(
        "codeforces",
        "pc1",
        "1984C",
        "WA",
        Some(1700),
        &["dp"],
        Some("GNU C++20"),
        day0 + 1800,
        Some("1984"),
    ));
    subs.push(make_sub(
        "codeforces",
        "pc2",
        "1984C",
        "AC",
        Some(1700),
        &["dp"],
        Some("GNU C++20"),
        day0 + 2 * day,
        Some("1984"),
    ));

    // One-shot 2100 AC at 02:30 UTC lighting all 3 `geo` nodes (`convex`, `calipers`, `halfplane`)
    subs.push(make_sub(
        "codeforces",
        "os1",
        "1984D",
        "AC",
        Some(2100),
        &["convex", "calipers", "halfplane"],
        Some("Rust 2021"),
        day0 + 3 * day + 2 * 3600 + 1800,
        None,
    ));

    // Comeback after 5 failed attempts + 3rd language Python (`polyglot`)
    for attempt in 0..5 {
        subs.push(make_sub(
            "codeforces",
            &format!("cb_fail_{attempt}"),
            "1985E",
            "WA",
            Some(1900),
            &["greedy"],
            Some("PyPy 3-64"),
            day0 + 4 * day + attempt * 60,
            None,
        ));
    }
    subs.push(make_sub(
        "codeforces",
        "cb_ac",
        "1985E",
        "AC",
        Some(1900),
        &["greedy"],
        Some("PyPy 3-64"),
        day0 + 4 * day + 600,
        None,
    ));

    // 7-day streak + 11 ACs on day 15 (`daily-surge`)
    for d in 0..7 {
        subs.push(make_sub(
            "codeforces",
            &format!("stk_{d}"),
            &format!("190{d}A"),
            "AC",
            Some(1400),
            &["bsearch"],
            Some("GNU C++17"),
            day0 + (5 + d) * day + 3600,
            None,
        ));
    }
    for k in 0..11 {
        subs.push(make_sub(
            "codeforces",
            &format!("surge_{k}"),
            &format!("1999{k}"),
            "AC",
            Some(1500),
            &["prefix-diff"],
            Some("GNU C++20"),
            day0 + 15 * day + k * 300,
            None,
        ));
    }
    db.upsert_submissions("codeforces", &subs, "2026-03-20T00:00:00Z")
        .unwrap();

    let at_subs: Vec<OjSubmission> = (0..20)
        .map(|k| {
            make_sub(
                "atcoder",
                &format!("at_{k}"),
                &format!("abc300_{k}"),
                "AC",
                Some(1600),
                &["gcd"],
                Some("C++20 (gcc 12.2)"),
                day0 + 20 * day + k * 60,
                None,
            )
        })
        .collect();
    db.upsert_submissions("atcoder", &at_subs, "2026-03-25T00:00:00Z")
        .unwrap();
    // Self-ratings (Phase 11E) that mirror the old rating bands.
    for sub in subs.iter().chain(&at_subs) {
        let level = band_level(sub.raw_rating);
        let platform = if sub.submission_id.starts_with("at_") {
            "atcoder"
        } else {
            "codeforces"
        };
        ws.set_training_difficulty(&[format!("{platform}:{}", sub.problem_key)], Some(level))
            .unwrap();
    }

    for i in 0..5 {
        let slug = format!("prob-{i}");
        ws.write(
            &format!("problems/{slug}/problem.toml"),
            format!("title = \"Prob {i}\"\ntags = [\"dp\"]\n").as_bytes(),
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/editorial.md"),
            b"Use dynamic programming.\n",
        )
        .unwrap();
    }

    for (i, slug) in ["dsu-snip", "bit-snip", "st-snip"].iter().enumerate() {
        ws.write(
            &format!("snippets/{slug}/snippet.toml"),
            format!("title = \"Snippet {i}\"\ntags = [\"dsu\"]\n").as_bytes(),
        )
        .unwrap();
        let report_dir = dir.path().join(".xcpc/snippet-verify");
        std::fs::create_dir_all(&report_dir).unwrap();
        let report = SnippetVerifyReport {
            slug: (*slug).to_owned(),
            content_hash: "abc".to_owned(),
            status: SnippetVerifyStatus::Passed,
            verified_at_epoch_secs: (day0 + 10 * day + (i as i64) * 60) as u64,
            total_time_ms: 10,
            max_memory_kib: 1024,
            cases: Vec::new(),
            compiled_deps: Some(Vec::new()),
        };
        std::fs::write(
            report_dir.join(format!("{slug}.json")),
            serde_json::to_vec(&report).unwrap(),
        )
        .unwrap();
    }

    let mut vp_post_contest_ac_keys = std::collections::HashSet::new();
    for i in 0..4 {
        ws.append_training_log(&TrainingLogEntry {
            at: crate::unix_secs_to_rfc3339_utc(day0 + 12 * day + i * 60),
            status: TrainingLogStatus::Ac,
            problem_id: None,
            source: None,
            title: Some(format!("Manual Upsolve {i}")),
            platform: Some("local".to_owned()),
            url: None,
            difficulty: Some(Difficulty::Hard),
            tags: vec!["kmp".to_owned()],
            note: None,
        })
        .unwrap();
        vp_post_contest_ac_keys.insert(("local".to_owned(), format!("title:manual upsolve {i}")));
    }

    let opts = ProgressionOptions {
        tz_offset_secs: Some(0),
        now_unix: Some(day0 + 30 * day),
        vp_post_contest_ac_keys,
        ..ProgressionOptions::default()
    };
    let prog = compute_progression(&db, Some(&ws), &opts).unwrap();

    assert_eq!(
        find_ach(&prog, "one-shot-hard").trigger_label.as_deref(),
        Some("CF 1984D  2100")
    );
    assert_eq!(
        find_ach(&prog, "one-shot-hard").unlocked_date.as_deref(),
        Some("2026-03-04")
    );
    assert!(find_ach(&prog, "midnight-ac").unlocked);
    assert_eq!(
        find_ach(&prog, "comeback-5").trigger_label.as_deref(),
        Some("CF 1985E  1900")
    );
    assert_eq!(
        find_ach(&prog, "contest-revenge").trigger_label.as_deref(),
        Some("CF 1984C  1700")
    );
    assert_eq!(
        find_ach(&prog, "upsolve-volume").trigger_label.as_deref(),
        Some("Manual Upsolve 3")
    );
    assert!(find_ach(&prog, "domain-complete").unlocked);
    assert_eq!(
        find_ach(&prog, "domain-complete").trigger_label.as_deref(),
        Some("geo")
    );
    assert!(find_ach(&prog, "geo-craft").unlocked);
    assert!(find_ach(&prog, "polyglot").unlocked);
    assert!(find_ach(&prog, "daily-surge").unlocked);
    assert!(find_ach(&prog, "multi-platform").unlocked);
    assert_eq!(find_ach(&prog, "contest-count").current_tier, 1);
    assert_eq!(find_ach(&prog, "streak").current_tier, 1);
    assert_eq!(find_ach(&prog, "editorial-volume").current_tier, 1);
    assert_eq!(find_ach(&prog, "snippet-verified").current_tier, 1);
    assert_eq!(find_ach(&prog, "master-trial").current_tier, 0);

    // First-init zero-bombardment.
    assert!(prog.newly_unlocked.is_empty());

    // A later solve the user rates Very hard unlocks `master-trial` tier 1.
    db.upsert_submissions(
        "codeforces",
        &[make_sub(
            "codeforces",
            "peak2200",
            "2000F",
            "AC",
            Some(2200),
            &["ntt"],
            Some("GNU C++20"),
            day0 + 25 * day,
            None,
        )],
        "2026-03-26T00:00:00Z",
    )
    .unwrap();

    ws.set_training_difficulty(&["codeforces:2000F".into()], Some(Difficulty::VeryHard))
        .unwrap();

    let prog2 = compute_progression(&db, Some(&ws), &opts).unwrap();
    assert_eq!(find_ach(&prog2, "master-trial").current_tier, 1);
    assert!(find_ach(&prog2, "master-trial").is_new);

    let ws_key = ws.root().to_string_lossy().into_owned();
    let seen_pairs: Vec<(String, u8)> = prog2
        .newly_unlocked
        .iter()
        .map(|n| (n.id.clone(), n.tier))
        .collect();
    db.mark_achievements_seen(&ws_key, &seen_pairs, day0 + 30 * day)
        .unwrap();
    let prog3 = compute_progression(&db, Some(&ws), &opts).unwrap();
    assert!(prog3.newly_unlocked.is_empty());
}

#[test]
fn three_tier_merge_plugin_sheets_and_missing_preset_fallback() {
    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    let db = SyncDb::open_in_memory().unwrap();

    let ws_toml = r#"
preset = "plugin:missing-pack/noip"

[tag_aliases]
hld = ["shupou-custom"]

[[nodes]]
id = "matroid-intersection"
domain = "graph"
name = "拟阵交"
col = 3 # removed field: must be ignored, not rejected
prereqs = ["flow"]
tags = ["matroid-intersection"]

[[achievements]]
id = "custom-dp-sprint"
title = "DP 专项"
description = "DP 题目"
icon = "layers"
kind = "tiered"
tiers = [1, 5]
unit = "题"
[achievements.rule]
metric = "ac_count"
tags = ["dp"]
"#;
    ws.write(PROGRESSION_CONFIG_REL_PATH, ws_toml.as_bytes())
        .unwrap();

    let overlay = PluginProgressionOverlay {
        plugin_id: "alpha-pack".to_owned(),
        tree_overlay: Some(SkillTreeDef {
            id: "alpha".to_owned(),
            name: LocalizedText::from("Alpha"),
            domains: vec![],
            nodes: vec![SkillNodeDef {
                id: "smawk".to_owned(),
                domain: "dp".to_owned(),
                name: LocalizedText::from("SMAWK"),
                prereqs: vec!["dp-dnc".to_owned()],
                tags: vec!["smawk".to_owned()],
                sheet_sections: Vec::new(),
                thresholds: None,
            }],
            tag_aliases: BTreeMap::new(),
        }),
        achievements: vec![AchievementDef {
            id: "plugin-ach".to_owned(),
            title: LocalizedText::from("Plugin Milestone"),
            description: LocalizedText::default(),
            icon: "star".to_owned(),
            kind: AchievementKind::Highlight,
            hidden_hint: LocalizedText::default(),
            tiers: vec![1],
            display_tier: Some(2),
            unit: LocalizedText::default(),
            rule: AchievementRule::new(AchievementMetric::AcCount),
        }],
    };

    let custom_preset = PluginSkillTreePreset {
        id: "plugin:oi/tiny".to_owned(),
        name: LocalizedText::from("Tiny OI"),
        tree: SkillTreeDef {
            id: "plugin:oi/tiny".to_owned(),
            name: LocalizedText::from("Tiny OI"),
            domains: vec![SkillDomainDef {
                id: "core".to_owned(),
                name: LocalizedText::from("Core"),
                order: Some(0),
            }],
            nodes: vec![SkillNodeDef {
                id: "sort".to_owned(),
                domain: "core".to_owned(),
                name: LocalizedText::from("Sort"),
                prereqs: vec![],
                tags: vec!["sort".to_owned()],
                sheet_sections: Vec::new(),
                thresholds: None,
            }],
            tag_aliases: BTreeMap::new(),
        },
    };

    let plugin_sheet = PluginProblemSheet {
        plugin_id: "alpha-pack".to_owned(),
        sheet: ProblemSheetDef {
            id: "plugin-sheet-1".to_owned(),
            name: LocalizedText::from("Plugin Sheet"),
            description: None,
            attribution: None,
            sections: vec![ProblemSheetSectionDef {
                id: "s1".to_owned(),
                name: LocalizedText::from("S1"),
                description: None,
                skill_nodes: vec!["smawk".to_owned()],
                items: vec![ProblemSheetItemDef {
                    platform: Some("codeforces".to_owned()),
                    problem_key: Some("1000A".to_owned()),
                    problem_id: None,
                    title: Some("1000A".to_owned()),
                    url: None,
                    rating: None,
                    required: true,
                    note: None,
                }],
            }],
        },
    };

    let opts = ProgressionOptions {
        plugin_presets: vec![custom_preset],
        plugin_overlays: vec![overlay],
        plugin_sheets: vec![plugin_sheet],
        ..ProgressionOptions::default()
    };

    let prog = compute_progression(&db, Some(&ws), &opts).unwrap();
    assert_eq!(prog.active_preset_id, BUILTIN_DEFAULT_PRESET_ID);
    let notice = prog
        .fallback_notice
        .as_ref()
        .expect("expected fallback notice");
    assert_eq!(notice.resolve("zh"), "所选预设不可用，已回退至默认技能树");
    assert_eq!(prog.available_presets.len(), 2);
    // 110 builtin + 1 plugin overlay node + 1 workspace node = 112 nodes.
    assert_eq!(prog.nodes.len(), 112);
    assert!(
        find_node(&prog, "hld")
            .tags
            .iter()
            .any(|t| t == "shupou-custom")
    );
    // 42 builtin + 1 plugin + 1 workspace = 44 achievements.
    assert_eq!(prog.achievements.len(), 44);
    // 1 builtin SFOI sheet + 1 plugin sheet = 2 sheets.
    assert_eq!(prog.sheets.len(), 2);
}

#[test]
fn eight_extended_achievement_metrics_and_backtracking() {
    let mut db = SyncDb::open_in_memory().unwrap();
    let day0: i64 = 1_777_593_600; // 2026-05-01 00:00:00 UTC
    let day = 86_400i64;

    db.upsert_contests(
        "codeforces",
        &[OjContest {
            contest_id: "2100".to_owned(),
            name: "CF Round 999".to_owned(),
            start_time: day0,
            duration_sec: 7200,
            url: None,
            format: None,
        }],
        "2026-05-30T00:00:00Z",
    )
    .unwrap();

    db.upsert_account(
        "codeforces",
        &OjAccountSync {
            handle: "alice".to_owned(),
            rating: Some(1950),
            max_rating: Some(1950),
            rank: Some("candidate master".to_owned()),
            rating_history: vec![
                OjRatingChange {
                    contest_id: "2098".to_owned(),
                    contest_name: "CF Round 997".to_owned(),
                    rating_before: 1600,
                    rating_after: 1700,
                    rank: Some(500),
                    at: day0 - 10 * day,
                },
                OjRatingChange {
                    contest_id: "2099".to_owned(),
                    contest_name: "CF Round 998".to_owned(),
                    rating_before: 1700,
                    rating_after: 1830,
                    rank: Some(300),
                    at: day0 - 5 * day,
                },
                OjRatingChange {
                    contest_id: "2100".to_owned(),
                    contest_name: "CF Round 999".to_owned(),
                    rating_before: 1830,
                    rating_after: 1950,
                    rank: Some(150),
                    at: day0 + 7200,
                },
            ],
        },
        "2026-05-30T00:00:00Z",
    )
    .unwrap();

    let mut subs = Vec::new();
    // In-contest AC (self-rated Hard) lighting all 10 domains!
    subs.push(make_sub(
        "codeforces",
        "ic1",
        "2100D",
        "AC",
        Some(2100),
        &[
            "intro-warmup",
            "greedy",
            "dfs",
            "dp",
            "hashing",
            "math",
            "dsu",
            "graphs",
            "convex",
            "mo",
        ],
        Some("GNU C++20"),
        day0 + 3600,
        Some("2100"),
    ));

    // 25 distinct days in May 2026, first 4 days also push all 3 `geo` nodes to Proficient (4 * 28 = 100 >= 85)!
    for d in 1..26 {
        let tags: &[&str] = if d <= 4 {
            &["convex", "calipers", "halfplane"]
        } else {
            &["greedy"]
        };
        subs.push(make_sub(
            "codeforces",
            &format!("may_{d}"),
            &format!("2101{d}"),
            "AC",
            Some(2000),
            tags,
            Some("GNU C++20"),
            day0 + d * day + 3600,
            None,
        ));
    }

    db.upsert_submissions("codeforces", &subs, "2026-05-30T00:00:00Z")
        .unwrap();
    let (_ws_dir, ws) = band_rated_workspace("codeforces", &subs);

    let prog = compute_progression(
        &db,
        Some(&ws),
        &ProgressionOptions {
            tz_offset_secs: Some(0),
            now_unix: Some(day0 + 30 * day),
            ..ProgressionOptions::default()
        },
    )
    .unwrap();

    assert_eq!(find_ach(&prog, "contest-rating-peak").current_tier, 3);
    assert!(find_ach(&prog, "rating-surge").unlocked);
    assert!(find_ach(&prog, "rating-streak-3").unlocked);
    assert!(find_ach(&prog, "in-contest-hard").unlocked);
    assert!(find_ach(&prog, "all-domains-lit").current_tier >= 1);
    assert!(find_ach(&prog, "domain-proficient").unlocked);
    assert_eq!(
        find_ach(&prog, "domain-proficient")
            .trigger_label
            .as_deref(),
        Some("geo")
    );
    assert_eq!(find_ach(&prog, "clean-ac-streak").current_tier, 3);
    assert!(find_ach(&prog, "monthly-full-attendance").unlocked);
}

#[test]
fn performance_sanity_10k_submissions() {
    let mut db = SyncDb::open_in_memory().unwrap();
    let tag_pool = [
        "dp", "greedy", "segtree", "hld", "flow", "ntt", "kmp", "convex", "dsu", "bit",
    ];
    let subs: Vec<OjSubmission> = (0..10_000)
        .map(|i| {
            let verdict = if i % 3 == 0 { "AC" } else { "WA" };
            let tag = tag_pool[i % tag_pool.len()];
            make_sub(
                "codeforces",
                &format!("sub_{i}"),
                &format!("{}A", 1000 + (i / 4)),
                verdict,
                Some(1200 + ((i % 15) as i64) * 100),
                &[tag],
                Some("GNU C++20"),
                1_700_000_000 + (i as i64) * 600,
                None,
            )
        })
        .collect();
    db.upsert_submissions("codeforces", &subs, "2026-01-01T00:00:00Z")
        .unwrap();

    let start = Instant::now();
    let prog = compute_progression(&db, None, &ProgressionOptions::default()).unwrap();
    let elapsed = start.elapsed();

    assert_eq!(prog.nodes.len(), 110);
    assert_eq!(prog.achievements.len(), 42);
    assert_eq!(prog.sheets.len(), 1);
    assert!(find_ach(&prog, "ac-volume").current_value >= 2_000);
    assert!(
        elapsed.as_millis() < 2_500,
        "10k submission progression took too long: {elapsed:?}"
    );
}

fn layered_preset() -> PluginSkillTreePreset {
    let node = |id: &str, domain: &str, prereqs: &[&str], tags: &[&str]| SkillNodeDef {
        id: id.to_owned(),
        domain: domain.to_owned(),
        name: LocalizedText::from(id),
        prereqs: prereqs.iter().map(|s| (*s).to_owned()).collect(),
        tags: tags.iter().map(|s| (*s).to_owned()).collect(),
        sheet_sections: Vec::new(),
        thresholds: None,
    };
    let domain = |id: &str, order: u32| SkillDomainDef {
        id: id.to_owned(),
        name: LocalizedText::from(id),
        order: Some(order),
    };
    PluginSkillTreePreset {
        id: "plugin:t/layers".to_owned(),
        name: LocalizedText::from("Layers"),
        tree: SkillTreeDef {
            id: "plugin:t/layers".to_owned(),
            name: LocalizedText::from("Layers"),
            domains: vec![domain("d", 0), domain("e", 1)],
            nodes: vec![
                node("a", "d", &[], &["a-tag"]),
                node("b", "d", &["a"], &["b-tag"]),
                node("c", "d", &["b"], &["c-tag"]),
                node("x", "d", &["a"], &["x-tag"]),
                node("x2", "d", &["a"], &["x2-tag"]),
                node("y", "e", &["c"], &["y-tag"]),
            ],
            tag_aliases: BTreeMap::new(),
        },
    }
}

#[test]
fn auto_layers_inferred_proficiency_and_single_next_step_per_domain() {
    let mut db = SyncDb::open_in_memory().unwrap();
    // Two `c` solves self-rated Hard -> 56 proficiency -> `familiar`.
    db.upsert_submissions(
        "codeforces",
        &[
            make_sub(
                "codeforces",
                "s1",
                "1A",
                "OK",
                Some(2000),
                &["c-tag"],
                None,
                1_700_000_000,
                None,
            ),
            make_sub(
                "codeforces",
                "s2",
                "1B",
                "OK",
                Some(2000),
                &["c-tag"],
                None,
                1_700_000_100,
                None,
            ),
        ],
        "2026-01-01T00:00:00Z",
    )
    .unwrap();
    let (_ws_dir, ws) = band_rated_workspace(
        "codeforces",
        &[
            make_sub(
                "codeforces",
                "s1",
                "1A",
                "OK",
                Some(2000),
                &[],
                None,
                0,
                None,
            ),
            make_sub(
                "codeforces",
                "s2",
                "1B",
                "OK",
                Some(2000),
                &[],
                None,
                0,
                None,
            ),
        ],
    );
    let opts = ProgressionOptions {
        preset_override: Some("plugin:t/layers".to_owned()),
        plugin_presets: vec![layered_preset()],
        ..ProgressionOptions::default()
    };
    let prog = compute_progression(&db, Some(&ws), &opts).unwrap();

    // Layers follow in-domain prerequisite depth; cross-domain prerequisites are ignored.
    let layer = |id: &str| find_node(&prog, id).layer;
    assert_eq!(
        [layer("a"), layer("b"), layer("c"), layer("x"), layer("y")],
        [0, 1, 2, 1, 0]
    );

    // `c` is familiar -> its untouched ancestors are inferred as Proficient, never recommended.
    assert_eq!(find_node(&prog, "c").level, MasteryLevel::Familiar);
    for id in ["a", "b"] {
        let n = find_node(&prog, id);
        assert!(n.inferred, "{id} should be inferred");
        assert_eq!(n.level, MasteryLevel::Proficient);
        assert!(!n.recommended_next);
    }
    assert!(!find_node(&prog, "c").inferred);
    assert_eq!(prog.tree_summary.inferred_nodes, 2);
    assert_eq!(prog.tree_summary.lit_nodes, 3);
    let dom_d = prog.domains.iter().find(|d| d.id == "d").unwrap();
    assert_eq!(dom_d.lit_nodes, 3);

    // Exactly one next step per domain: `x` (declared before `x2`) in `d`, `y` in `e`.
    assert!(find_node(&prog, "x").recommended_next);
    assert!(!find_node(&prog, "x2").recommended_next);
    assert!(find_node(&prog, "y").recommended_next);
    assert_eq!(
        prog.recommended_next_ids,
        vec!["x".to_owned(), "y".to_owned()]
    );

    // Phase 8E-UI A-3: Inferred nodes count globally as proficient.
    assert_eq!(prog.tree_summary.proficient_nodes, 2);
    assert_eq!(dom_d.proficient_nodes, 2);
}

#[test]
fn builtin_recommendations_cap_per_domain_and_next_steps() {
    let db = SyncDb::open_in_memory().unwrap();
    let prog = compute_progression(&db, None, &ProgressionOptions::default()).unwrap();

    let mut next_per_domain: BTreeMap<&str, usize> = BTreeMap::new();
    for n in prog.nodes.iter().filter(|n| n.recommended_next) {
        *next_per_domain.entry(n.domain.as_str()).or_default() += 1;
    }
    assert!(
        next_per_domain.values().all(|&c| c == 1),
        "{next_per_domain:?}"
    );

    let mut recs_per_domain: BTreeMap<&str, usize> = BTreeMap::new();
    for r in &prog.recommended_problems {
        *recs_per_domain.entry(r.domain_id.as_str()).or_default() += 1;
        assert_eq!(find_node(&prog, &r.node_id).domain, r.domain_id);
    }
    assert!(!recs_per_domain.is_empty());
    assert!(
        recs_per_domain.values().all(|&c| c <= 3),
        "{recs_per_domain:?}"
    );
    assert_eq!(prog.recommended_problems[0].node_id, "intro-warmup");

    // Achievement descriptions say what to do, with `{n}` filled by the next tier target.
    let ac = find_ach(&prog, "ac-volume");
    assert_eq!(ac.description.resolve("zh"), "累计做出 50 道题");
    assert_eq!(ac.description.resolve("en"), "Solve 50 problems");
    assert!(
        prog.achievements
            .iter()
            .all(|a| !a.description.resolve("zh").contains("{n}"))
    );
}

#[test]
fn broken_skill_states_degrade_to_warning_and_broken_config_reports_position() {
    let dir = TempDir::new().unwrap();
    init_workspace(dir.path()).unwrap();
    let ws = Workspace::open(dir.path(), false).unwrap();
    let db = SyncDb::open_in_memory().unwrap();

    ws.write(
        SKILL_STATES_REL_PATH,
        b"[states]\ndsu = \"learning\"\nbbst = \"mastered\"\n",
    )
    .unwrap();
    let prog = compute_progression(&db, Some(&ws), &ProgressionOptions::default()).unwrap();
    assert_eq!(prog.warnings.len(), 1);
    let w = &prog.warnings[0];
    assert_eq!(w.file, SKILL_STATES_REL_PATH);
    assert_eq!(w.line, Some(3));
    assert!(w.message.contains("mastered"), "{}", w.message);
    // The whole file is ignored: no manual override applies.
    assert_eq!(
        find_node(&prog, "dsu").manual_status,
        SkillManualStatus::Auto
    );

    ws.write(
        PROGRESSION_CONFIG_REL_PATH,
        b"preset = \"x\"\n[tag_aliases\n",
    )
    .unwrap();
    match compute_progression(&db, Some(&ws), &ProgressionOptions::default()) {
        Err(crate::SyncError::ConfigFile(issue)) => {
            assert_eq!(issue.file, PROGRESSION_CONFIG_REL_PATH);
            assert_eq!(issue.line, Some(2));
        }
        other => panic!("expected ConfigFile error, got {other:?}"),
    }
}

#[test]
fn phase8e_unified_lit_proficient_marked_at_domain_batch_and_effective_priority_achievements() {
    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();

    // Legacy skill-states.toml without `marked_at` must fall back to file mtime.
    ws.write(
        "training/skill-states.toml",
        b"[states]\nintro-io = \"proficient\"\n",
    )
    .unwrap();
    let loaded = read_skill_states(&ws).unwrap();
    assert_eq!(loaded.get("intro-io"), SkillManualStatus::Proficient);
    assert!(
        loaded.marked_at("intro-io").is_some(),
        "legacy entry missing marked_at should fall back to file mtime"
    );

    // Custom 2-domain tree: d1 has a -> b; d2 has c.
    let tree = SkillTreeDef {
        id: "plugin:test/tree".into(),
        name: LocalizedText::from("Test"),
        domains: vec![
            SkillDomainDef {
                id: "d1".into(),
                name: LocalizedText::from("D1"),
                order: Some(0),
            },
            SkillDomainDef {
                id: "d2".into(),
                name: LocalizedText::from("D2"),
                order: Some(1),
            },
        ],
        nodes: vec![
            SkillNodeDef {
                id: "a".into(),
                domain: "d1".into(),
                name: LocalizedText::from("A"),
                prereqs: vec![],
                tags: vec!["tag-a".into()],
                sheet_sections: vec![],
                thresholds: None,
            },
            SkillNodeDef {
                id: "b".into(),
                domain: "d1".into(),
                name: LocalizedText::from("B"),
                prereqs: vec!["a".into()],
                tags: vec!["tag-b".into()],
                sheet_sections: vec![],
                thresholds: None,
            },
            SkillNodeDef {
                id: "c".into(),
                domain: "d2".into(),
                name: LocalizedText::from("C"),
                prereqs: vec![],
                tags: vec!["tag-c".into()],
                sheet_sections: vec![],
                thresholds: None,
            },
        ],
        tag_aliases: BTreeMap::new(),
    };

    // Seed two Luogu solves on `tag-b`, self-rated Hard, so `b` reaches Familiar (2 * 28 = 56 >= 50)
    // and triggers `a` as inferred Proficient, while also unlocking `one-shot-hard`.
    let mut db = SyncDb::open_in_memory().unwrap();
    let t1 = 1_700_000_000i64;
    let t2 = 1_700_086_400i64;
    db.upsert_submissions(
        "luogu",
        &[
            make_sub(
                "luogu",
                "1",
                "P5001",
                "AC",
                Some(5),
                &["tag-b"],
                None,
                t1,
                None,
            ),
            make_sub(
                "luogu",
                "2",
                "P5002",
                "AC",
                Some(5),
                &["tag-b"],
                None,
                t2,
                None,
            ),
        ],
        "2026-11-30T00:00:00Z",
    )
    .unwrap();

    let luogu_spec: xcpc_plugin::DifficultySpec = toml::from_str(
        r##"
kind = "tiers"
[[tiers]]
value = 5
label = "提高+/省选-"
label_en = "Medium+/Provincial-"
color = "#3498db"
"##,
    )
    .unwrap();
    let mut specs = std::collections::HashMap::new();
    specs.insert("luogu".to_owned(), luogu_spec);
    let resolver = crate::DifficultyResolver::new(specs);
    ws.set_training_difficulty(
        &["luogu:P5001".into(), "luogu:P5002".into()],
        Some(Difficulty::Hard),
    )
    .unwrap();

    // Batch-mark domain d2 as proficient (`c` becomes manual Proficient with marked_at).
    let (states_after, affected) =
        crate::set_domain_skill_status(&ws, &tree, None, "d2", SkillManualStatus::Proficient)
            .unwrap();
    assert_eq!(affected, vec!["c".to_owned()]);
    assert!(states_after.marked_at("c").is_some());

    let opts = ProgressionOptions {
        preset_override: Some("plugin:test/tree".into()),
        plugin_presets: vec![PluginSkillTreePreset {
            id: "plugin:test/tree".into(),
            name: LocalizedText::from("Test"),
            tree: tree.clone(),
        }],
        now_unix: Some(1_700_200_000),
        difficulty_resolver: Some(resolver),
        ..Default::default()
    };
    let prog = compute_progression(&db, Some(&ws), &opts).unwrap();

    // `a` inferred -> Proficient; `b` proven -> Familiar; `c` manual -> Proficient.
    assert_eq!(prog.tree_summary.lit_nodes, 3);
    assert_eq!(prog.tree_summary.proficient_nodes, 2);
    assert_eq!(prog.tree_summary.inferred_nodes, 1);

    // Unified achievement counts match tree summary!
    let skill_cov = prog
        .achievements
        .iter()
        .find(|a| a.id == "skill-coverage")
        .unwrap();
    assert_eq!(skill_cov.current_value, 3);
    let skill_prof = prog
        .achievements
        .iter()
        .find(|a| a.id == "skill-proficient")
        .unwrap();
    assert_eq!(skill_prof.current_value, 2);
    let all_doms = prog
        .achievements
        .iter()
        .find(|a| a.id == "all-domains-lit")
        .unwrap();
    assert_eq!(all_doms.current_value, 1);
    let dom_complete = prog
        .achievements
        .iter()
        .find(|a| a.id == "domain-complete")
        .unwrap();
    assert_eq!(dom_complete.current_value, 2);
    // `one-shot-hard` unlocked by the self-rated Luogu solves.
    let one_shot = prog
        .achievements
        .iter()
        .find(|a| a.id == "one-shot-hard")
        .unwrap();
    assert!(
        one_shot.unlocked,
        "self-rated Hard Luogu solves should unlock one-shot-hard"
    );

    // Batch-reset domain d2 to auto clears `c` override.
    let (cleared, affected_clear) =
        crate::set_domain_skill_status(&ws, &tree, None, "d2", SkillManualStatus::Auto).unwrap();
    assert_eq!(affected_clear, vec!["c".to_owned()]);
    assert_eq!(cleared.get("c"), SkillManualStatus::Auto);
    assert!(cleared.marked_at("c").is_none());
}

#[test]
fn unknown_timestamp_submissions_never_produce_1970_unlocks_or_fake_time_metrics() {
    let mut db = SyncDb::open_in_memory().unwrap();
    let ts_2026 = 1_780_000_000; // 2026-05-27

    let mut subs = Vec::new();
    // 50 untimed Luogu backfill ACs (`submitted_at = 0`), including high-rated ones.
    for i in 0..50 {
        subs.push(make_sub(
            "luogu",
            &format!("passed-{i}"),
            &format!("P3{i:03}"),
            "AC",
            Some(2600),
            &["dp", "graphs"],
            Some("C++"),
            0,
            None,
        ));
    }
    // 2 timed Codeforces ACs in 2026.
    for i in 0..2 {
        subs.push(make_sub(
            "codeforces",
            &format!("cf-{i}"),
            &format!("1900{}", if i == 0 { "A" } else { "B" }),
            "AC",
            Some(1200),
            &["greedy"],
            Some("C++"),
            ts_2026 + i * 86_400,
            None,
        ));
    }
    db.upsert_submissions("luogu", &subs[..50], "2026-06-01T00:00:00Z")
        .unwrap();
    db.upsert_submissions("codeforces", &subs[50..], "2026-06-01T00:00:00Z")
        .unwrap();

    let opts = ProgressionOptions {
        now_unix: Some(ts_2026 + 5 * 86_400),
        ..Default::default()
    };
    let prog = compute_progression(&db, None, &opts).unwrap();

    // No achievement may ever display 1970-01-01 as its unlock date.
    for a in &prog.achievements {
        assert_ne!(
            a.unlocked_date.as_deref(),
            Some("1970-01-01"),
            "achievement `{}` must not have 1970-01-01 unlock date",
            a.id
        );
        for u in &a.tier_unlocks {
            assert_ne!(
                u.unlocked_date, "1970-01-01",
                "tier unlock on `{}` must not be 1970-01-01",
                a.id
            );
        }
    }

    // Untimed backfill ACs must still count toward AC volume, with unknown (None) unlock date
    // when the threshold is crossed by an untimed problem.
    let ac_vol = prog
        .achievements
        .iter()
        .find(|a| a.id == "ac-volume")
        .unwrap();
    assert_eq!(ac_vol.current_value, 52);
    assert!(ac_vol.unlocked);
    assert!(ac_vol.unlocked_date.is_none());

    // Untimed backfill ACs must NOT trigger one-shot or clean-AC-streak achievements.
    let one_shot = prog
        .achievements
        .iter()
        .find(|a| a.id == "one-shot-hard")
        .unwrap();
    assert!(
        !one_shot.unlocked,
        "untimed backfill ACs must not unlock one-shot-hard"
    );

    let clean_streak = prog
        .achievements
        .iter()
        .find(|a| a.id == "clean-ac-streak")
        .unwrap();
    assert_eq!(
        clean_streak.current_value, 2,
        "only timed OJ submissions should count toward clean-ac-streak"
    );

    // Daily max AC must NOT pile all 50 untimed ACs onto 1970-01-01.
    let daily_surge = prog
        .achievements
        .iter()
        .find(|a| a.id == "daily-surge")
        .unwrap();
    assert_eq!(
        daily_surge.current_value, 1,
        "untimed ACs must not inflate max daily AC"
    );
}

#[test]
fn manual_logs_union_workspace_tags_and_match_normalized_oj_urls() {
    use xcpc_storage::CreateProblemOptions;

    let ws_dir = TempDir::new().unwrap();
    init_workspace(ws_dir.path()).unwrap();
    let ws = Workspace::open(ws_dir.path(), false).unwrap();

    // Workspace problem with tag "dp" and no external OJ sources.
    ws.create_problem_with_options(
        "p-union",
        "Workspace Union Problem",
        &CreateProblemOptions {
            sources: vec![],
            tags: vec!["dp".into()],
            difficulty: Some(Difficulty::Medium),
        },
    )
    .unwrap();

    // Manual AC entry adds "greedy" (and repeats "dp") -> Union keeps both "dp" and "greedy".
    let manual_local = TrainingLogEntry {
        tags: vec!["greedy".into(), "dp".into()],
        ..TrainingLogEntry::for_problem(
            "2026-06-05T10:00:00Z",
            Some("p-union".into()),
            None,
            TrainingLogStatus::Ac,
        )
    };
    ws.append_training_log(&manual_local).unwrap();

    // Seed an OJ submission with mixed-case URL and trailing slash.
    let mut db = SyncDb::open_in_memory().unwrap();
    let mut sub = make_sub(
        "codeforces",
        "cf-1900a",
        "1900A",
        "AC",
        Some(1200),
        &["greedy"],
        Some("GNU C++20"),
        1_780_000_000,
        None,
    );
    sub.problem_url = Some("  HTTPS://Codeforces.COM/problemset/problem/1900/A/ ".into());
    db.upsert_submissions("codeforces", &[sub], "2026-06-05T12:00:00Z")
        .unwrap();

    // Manual AC entry referencing only the normalized URL (plus title) with extra trailing slashes and a new tag.
    let manual_url = TrainingLogEntry {
        title: Some("CF 1900A".into()),
        url: Some("https://codeforces.com/problemset/problem/1900/a///".into()),
        tags: vec!["tree-dp".into()],
        ..TrainingLogEntry::for_problem("2026-06-05T11:00:00Z", None, None, TrainingLogStatus::Ac)
    };
    ws.append_training_log(&manual_url).unwrap();

    let prog = compute_progression(&db, Some(&ws), &ProgressionOptions::default()).unwrap();

    // Union tag mode preserves workspace "dp" alongside manual "greedy" on p-union.
    assert_eq!(find_node(&prog, "dp-linear").solves, 1);
    assert_eq!(find_node(&prog, "greedy").solves, 2);
    // Normalized URL matched the existing OJ submission and merged "tree-dp" into it without duplicating AC count.
    assert_eq!(find_node(&prog, "dp-tree").solves, 1);
    assert_eq!(find_ach(&prog, "ac-volume").current_value, 2);
}

#[test]
fn compute_progression_preloads_sheet_metadata_with_constant_query_count() {
    use crate::db::CachedProblemMeta;
    use crate::sheets::PluginProblemSheet;
    use xcpc_domain::{ProblemSheetDef, ProblemSheetItemDef, ProblemSheetSectionDef};

    let mut db = SyncDb::open_in_memory().unwrap();

    // Seed an oj_problem_meta row (takes precedence over submissions) and two submissions for
    // an unsolved (WA) problem to verify latest-timestamp fallback in preloaded metadata.
    db.upsert_problem_meta(&CachedProblemMeta {
        platform: "luogu".into(),
        problem_key: "P1001".into(),
        title: Some("A+B Problem".into()),
        url: None,
        raw_rating: Some(2),
        normalized_rating: Some(900),
        tags: vec![],
        updated_at: "2026-06-10T00:00:00Z".into(),
    })
    .unwrap();
    db.upsert_submissions(
        "codeforces",
        &[
            make_sub(
                "codeforces",
                "sub-old",
                "1900C",
                "WA",
                Some(1200),
                &[],
                None,
                1_780_000_100,
                None,
            ),
            make_sub(
                "codeforces",
                "sub-new",
                "1900C",
                "WA",
                Some(1500),
                &[],
                None,
                1_780_000_900,
                None,
            ),
        ],
        "2026-06-10T00:00:00Z",
    )
    .unwrap();

    // 1. Run with built-in sheets (includes the 726-item sfoi-luogu-sheet.toml).
    let q0 = db.query_count();
    let prog_builtin = compute_progression(&db, None, &ProgressionOptions::default()).unwrap();
    let q_builtin = db.query_count() - q0;

    let builtin_item_count: usize = prog_builtin
        .sheets
        .iter()
        .flat_map(|s| s.sections.iter())
        .map(|sec| sec.items.len())
        .sum();
    assert!(
        builtin_item_count >= 726,
        "expected built-in sfoi-luogu-sheet.toml (>=726 items), got {builtin_item_count}"
    );

    // 2. Add an extra 300-item plugin sheet (including items hitting meta, latest submission,
    //    and static item_def.rating fallback). Query count must remain identical!
    let mut extra_items = vec![
        ProblemSheetItemDef {
            platform: Some("Luogu".into()),
            problem_key: Some("p1001".into()),
            problem_id: None,
            title: None,
            url: None,
            rating: Some(99),
            required: true,
            note: None,
        },
        ProblemSheetItemDef {
            platform: Some("Codeforces".into()),
            problem_key: Some("1900c".into()),
            problem_id: None,
            title: None,
            url: None,
            rating: Some(800),
            required: true,
            note: None,
        },
        ProblemSheetItemDef {
            platform: Some("codeforces".into()),
            problem_key: Some("9999Z".into()),
            problem_id: None,
            title: None,
            url: None,
            rating: Some(2100),
            required: true,
            note: None,
        },
    ];
    for i in 0..300 {
        extra_items.push(ProblemSheetItemDef {
            platform: Some("codeforces".into()),
            problem_key: Some(format!("2000{i}")),
            problem_id: None,
            title: None,
            url: None,
            rating: None,
            required: false,
            note: None,
        });
    }
    let extra_sheet = PluginProblemSheet {
        plugin_id: "bench-plugin".into(),
        sheet: ProblemSheetDef {
            id: "extra-300".into(),
            name: LocalizedText::Plain("Extra 300".into()),
            description: None,
            attribution: None,
            sections: vec![ProblemSheetSectionDef {
                id: "sec-1".into(),
                name: LocalizedText::Plain("Section 1".into()),
                description: None,
                skill_nodes: vec![],
                items: extra_items,
            }],
        },
    };
    let opts_with_extra = ProgressionOptions {
        plugin_sheets: vec![extra_sheet],
        ..Default::default()
    };

    let q1 = db.query_count();
    let prog_extra = compute_progression(&db, None, &opts_with_extra).unwrap();
    let q_extra = db.query_count() - q1;

    assert_eq!(
        q_builtin, q_extra,
        "compute_progression query count must be constant regardless of sheet item count"
    );
    assert!(
        q_builtin <= 5,
        "expected constant O(1) SQLite queries for compute_progression, got {q_builtin}"
    );

    // Verify rating fallback precedence: oj_problem_meta > latest oj_submissions > item_def.rating.
    let sheet = prog_extra
        .sheets
        .iter()
        .find(|s| s.id == "extra-300")
        .unwrap();
    let items = &sheet.sections[0].items;
    assert_eq!(items[0].rating, Some(2));
    assert_eq!(items[1].rating, Some(1500));
    assert_eq!(items[2].rating, Some(2100));
}

#[test]
fn concurrent_set_skill_node_manual_status_preserves_all_overrides() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let tmp = tempfile::tempdir().unwrap();
    let ws = Arc::new(init_workspace(tmp.path()).unwrap());
    let threads = 16;
    let barrier = Arc::new(Barrier::new(threads));
    let mut handles = Vec::with_capacity(threads);

    for i in 0..threads {
        let ws = Arc::clone(&ws);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            let node_id = format!("node-{i:02}");
            set_skill_node_manual_status(&ws, &node_id, SkillManualStatus::Proficient).unwrap();
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let final_states = read_skill_states(&ws).unwrap();
    assert_eq!(final_states.states.len(), threads);
    for i in 0..threads {
        let node_id = format!("node-{i:02}");
        assert_eq!(
            final_states.get(&node_id),
            SkillManualStatus::Proficient,
            "missing skill override for {node_id}"
        );
    }
}

#[test]
fn toggle_sheet_item_ac_uncheck_reads_latest_logs_under_lock() {
    use std::sync::{Arc, Barrier};
    use std::thread;

    let tmp = tempfile::tempdir().unwrap();
    let ws = Arc::new(init_workspace(tmp.path()).unwrap());

    // Seed AC status so unchecking restores the prior open status (or clear).
    let ac_req = ToggleSheetItemAcRequest {
        platform: Some("codeforces".to_owned()),
        problem_key: Some("1900A".to_owned()),
        problem_id: None,
        title: Some("Cover in Water".to_owned()),
        url: None,
        solved: true,
    };
    toggle_sheet_item_ac(&ws, &ac_req).unwrap();

    // Run concurrent Todo appends and uncheck toggles; every append must survive without loss.
    let threads = 8;
    let barrier = Arc::new(Barrier::new(threads));
    let mut handles = Vec::with_capacity(threads);

    for i in 0..threads {
        let ws = Arc::clone(&ws);
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            barrier.wait();
            if i % 2 == 0 {
                ws.append_training_log(&TrainingLogEntry {
                    at: format!("2026-06-01T00:00:{i:02}Z"),
                    status: TrainingLogStatus::Todo,
                    problem_id: None,
                    source: Some(xcpc_domain::ProblemSource {
                        platform: "codeforces".to_owned(),
                        id: format!("{}A", 1900 + i),
                        url: None,
                        difficulty: None,
                    }),
                    title: Some(format!("Problem {i}")),
                    platform: Some("codeforces".to_owned()),
                    url: None,
                    difficulty: None,
                    tags: Vec::new(),
                    note: None,
                })
                .unwrap();
            } else {
                let req = ToggleSheetItemAcRequest {
                    platform: Some("codeforces".to_owned()),
                    problem_key: Some("1900A".to_owned()),
                    problem_id: None,
                    title: Some("Cover in Water".to_owned()),
                    url: None,
                    solved: false,
                };
                toggle_sheet_item_ac(&ws, &req).unwrap();
            }
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let logs = ws.read_training_logs().unwrap();
    assert_eq!(
        logs.len(),
        1 + threads,
        "all concurrent log appends and unchecks must be persisted"
    );
}

#[test]
fn workspace_sheets_custom_filenames_save_in_place_before_and_after_canonical() {
    for custom_name in ["01-dp.toml", "zz-dp.toml"] {
        let tmp = tempfile::tempdir().unwrap();
        let ws = init_workspace(tmp.path()).unwrap();
        let custom_rel = format!("training/sheets/{custom_name}");
        let canonical_rel = "training/sheets/dp-basics.toml";

        let initial = ProblemSheetDef {
            id: "dp-basics".to_owned(),
            name: LocalizedText::Plain("DP Basics".to_owned()),
            description: None,
            attribution: None,
            sections: vec![ProblemSheetSectionDef {
                id: "intro".to_owned(),
                name: LocalizedText::Plain("Intro".to_owned()),
                description: None,
                skill_nodes: Vec::new(),
                items: vec![ProblemSheetItemDef {
                    platform: Some("codeforces".to_owned()),
                    problem_key: Some("1000A".to_owned()),
                    problem_id: None,
                    title: Some("1000A".to_owned()),
                    url: None,
                    rating: None,
                    required: true,
                    note: None,
                }],
            }],
        };
        let body = toml::to_string_pretty(&initial).unwrap();
        ws.write(&custom_rel, body.as_bytes()).unwrap();

        add_workspace_sheet_item(
            &ws,
            "dp-basics",
            "intro",
            ProblemSheetItemDef {
                platform: Some("codeforces".to_owned()),
                problem_key: Some("1000B".to_owned()),
                problem_id: None,
                title: Some("1000B".to_owned()),
                url: None,
                rating: None,
                required: true,
                note: None,
            },
        )
        .unwrap();

        upsert_workspace_sheet_section(
            &ws,
            "dp-basics",
            ProblemSheetSectionDef {
                id: "knapsack".to_owned(),
                name: LocalizedText::Plain("Knapsack".to_owned()),
                description: None,
                skill_nodes: Vec::new(),
                items: Vec::new(),
            },
        )
        .unwrap();

        add_workspace_sheet_item(
            &ws,
            "dp-basics",
            "knapsack",
            ProblemSheetItemDef {
                platform: Some("codeforces".to_owned()),
                problem_key: Some("1000C".to_owned()),
                problem_id: None,
                title: Some("1000C".to_owned()),
                url: None,
                rating: None,
                required: true,
                note: None,
            },
        )
        .unwrap();

        // Original custom file must be updated in place; canonical duplicate must NOT exist.
        assert!(ws.root().join(&custom_rel).is_file());
        assert!(
            !ws.root().join(canonical_rel).exists(),
            "unexpected duplicate canonical file for {custom_name}"
        );

        let loaded = crate::read_workspace_sheet(&ws, "dp-basics")
            .unwrap()
            .unwrap();
        assert_eq!(loaded.sections.len(), 2);
        assert_eq!(loaded.sections[0].items.len(), 2);
        assert_eq!(
            loaded.sections[0].items[1].problem_key.as_deref(),
            Some("1000B")
        );
        assert_eq!(loaded.sections[1].id, "knapsack");
        assert_eq!(
            loaded.sections[1].items[0].problem_key.as_deref(),
            Some("1000C")
        );

        let active = crate::load_active_problem_sheets(Some(&ws), &[], &[]).unwrap();
        let active_dp = active.iter().find(|s| s.def.id == "dp-basics").unwrap();
        assert_eq!(active_dp.def.sections.len(), 2);
        assert_eq!(active_dp.def.sections[0].items.len(), 2);
        assert_eq!(active_dp.def.sections[1].items.len(), 1);
    }
}

#[test]
fn workspace_sheets_reject_duplicate_sheet_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = init_workspace(tmp.path()).unwrap();

    let sheet = ProblemSheetDef {
        id: "dp-basics".to_owned(),
        name: LocalizedText::Plain("DP Basics".to_owned()),
        description: None,
        attribution: None,
        sections: Vec::new(),
    };
    let body = toml::to_string_pretty(&sheet).unwrap();
    ws.write("training/sheets/01-dp.toml", body.as_bytes())
        .unwrap();
    ws.write("training/sheets/dp-basics.toml", body.as_bytes())
        .unwrap();

    let assert_dup_err = |err: crate::SyncError| match err {
        crate::SyncError::ConfigFile(issue) => {
            assert_eq!(issue.file, "training/sheets/dp-basics.toml");
            assert!(
                issue.message.contains("dp-basics")
                    && issue.message.contains("training/sheets/01-dp.toml")
                    && issue.message.contains("training/sheets/dp-basics.toml"),
                "unexpected message: {}",
                issue.message
            );
        }
        other => panic!("expected SyncError::ConfigFile, got {other:?}"),
    };

    assert_dup_err(crate::read_workspace_sheets(&ws).unwrap_err());
    assert_dup_err(crate::read_workspace_sheet(&ws, "dp-basics").unwrap_err());
    assert_dup_err(crate::load_active_problem_sheets(Some(&ws), &[], &[]).unwrap_err());
    assert_dup_err(crate::save_workspace_sheet(&ws, &sheet).unwrap_err());
}
