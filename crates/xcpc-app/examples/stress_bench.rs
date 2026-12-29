//! Extreme stress benchmark for XCPC Workstation (v0.12.0 release gate).
//!
//! Workload:
//!   - 2,000 problems (with TOML metadata, Markdown+LaTeX statements, samples, 10% editorials)
//!   - 100 contests (12–15 problems each; `c001` is a 15-problem full ICPC contest)
//!   - 20,000 training log entries in `training/logs.jsonl`
//!
//! Usage:
//!   cargo run --release -p xcpc-app --example stress_bench
//!   cargo run --release -p xcpc-app --example stress_bench -- --json
//!   XCPC_STRESS_DIR=/tmp/xcpc-stress-2000 cargo run --release -p xcpc-app --example stress_bench

use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use serde_json::json;
use xcpc_app::{
    AppController, CancelToken, PreviewRequest, PreviewView, ProblemSearchQuery,
    TrainingSubmissionsQueryJs,
};

const NUM_PROBLEMS: usize = 2_000;
const NUM_CONTESTS: usize = 100;
const NUM_LOGS: usize = 20_000;

const TAGS: &[&str] = &[
    "dp",
    "graphs",
    "data-structures",
    "greedy",
    "math",
    "number-theory",
    "trees",
    "strings",
    "binary-search",
    "two-pointers",
    "flows",
    "geometry",
    "combinatorics",
    "constructive",
    "bitmasks",
    "dfs-and-similar",
    "shortest-paths",
    "dsu",
    "segment-tree",
    "fft",
    "games",
    "probabilities",
    "divide-and-conquer",
    "hashing",
    "interactive",
    "implementation",
    "sortings",
    "brute-force",
    "matrices",
    "ternary-search",
];

const PLATFORMS: &[&str] = &["codeforces", "atcoder", "luogu", "nowcoder"];
const GROUPS: &[&str] = &[
    "dp-training",
    "graph-theory",
    "data-structures",
    "icpc-regional",
    "ccpc-finals",
    "math-combo",
    "string-algo",
    "geometry-pack",
    "div1-hard",
    "div2-speed",
    "vp-2024",
    "vp-2025",
    "team-selection",
    "provincial",
    "summer-camp",
    "winter-camp",
    "classic-set",
    "adhoc-tricky",
    "interactive-lab",
    "misc",
];

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn percentile(mut v: Vec<f64>, p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let idx = (((v.len() - 1) as f64) * p).round() as usize;
    v[idx.min(v.len() - 1)]
}

/// Returns `(current_rss_mib, peak_hwm_mib)` on Linux by reading `/proc/self/status`.
fn rss_mib() -> (f64, f64) {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return (0.0, 0.0);
    };
    let mut rss_kb = 0.0;
    let mut hwm_kb = 0.0;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:")
            && let Some(val) = rest.split_whitespace().next()
        {
            rss_kb = val.parse::<f64>().unwrap_or(0.0);
        } else if let Some(rest) = line.strip_prefix("VmHWM:")
            && let Some(val) = rest.split_whitespace().next()
        {
            hwm_kb = val.parse::<f64>().unwrap_or(0.0);
        }
    }
    (round2(rss_kb / 1024.0), round2(hwm_kb / 1024.0))
}

fn generate_workspace(root: &Path) {
    xcpc_storage::init_workspace_with_template(root, Some("olymp-classic")).unwrap();
    fs::create_dir_all(root.join("problems")).unwrap();
    fs::create_dir_all(root.join("contests")).unwrap();
    fs::create_dir_all(root.join("training")).unwrap();

    // 1. 2,000 problems
    for i in 1..=NUM_PROBLEMS {
        let id = format!("p{i:04}");
        let pdir = root.join("problems").join(&id);
        let samples = pdir.join("samples");
        fs::create_dir_all(&samples).unwrap();

        let group = GROUPS[i % GROUPS.len()];
        let tag1 = TAGS[i % TAGS.len()];
        let tag2 = TAGS[(i * 7 + 3) % TAGS.len()];
        let tag3 = TAGS[(i * 13 + 5) % TAGS.len()];
        let diff = (i % 5) + 1;
        let platform = PLATFORMS[i % PLATFORMS.len()];
        let ext_id = format!("{}{}", 1000 + (i / 6), (b'A' + (i % 6) as u8) as char);
        let title_prefix = match i % 5 {
            0 => "动态规划与区间维护",
            1 => "图论最短路与网络流",
            2 => "数据结构与线段树分裂",
            3 => "数论反演与组合计数",
            _ => "构造与博弈策略",
        };
        let title = format!("{title_prefix} #{i}");

        let toml = format!(
            "title = \"{title}\"\n\
             time_limit_ms = 2000\n\
             memory_limit_mib = 512\n\
             difficulty = {diff}\n\
             group = \"{group}\"\n\
             tags = [\"{tag1}\", \"{tag2}\", \"{tag3}\"]\n\
             \n\
             [[source]]\n\
             platform = \"{platform}\"\n\
             id = \"{ext_id}\"\n\
             url = \"https://example.com/{platform}/{ext_id}\"\n"
        );
        fs::write(pdir.join("problem.toml"), toml).unwrap();

        let stmt = format!(
            "## 题目描述\n\n\
             给定一个长度为 $n$ ($1 \\le n \\le 2 \\times 10^5$) 的整数序列 $a_1, a_2, \\dots, a_n$，\
             你需要支持 $q$ 次操作，涉及 **{title_prefix}** 的经典性质。\n\n\
             对于每个查询区间 $[l, r]$，计算 $\\sum_{{i=l}}^{{r}} (a_i \\oplus k) \\bmod 998244353$。\n\n\
             ## 输入格式\n\n\
             第一行包含两个整数 $n, q$ ($1 \\le n, q \\le 2 \\times 10^5$)。\n\
             第二行包含 $n$ 个整数 $a_1, a_2, \\dots, a_n$ ($0 \\le a_i < 2^{{30}}$)。\n\n\
             ## 输出格式\n\n\
             对每个查询输出一行一个整数表示答案。\n\n\
             ## 提示\n\n\
             请使用 64 位整数避免溢出。\n"
        );
        fs::write(pdir.join("statement.md"), stmt).unwrap();
        fs::write(samples.join("01.in"), "5 2\n1 2 3 4 5\n1 5 3\n2 4 1\n").unwrap();
        fs::write(samples.join("01.ans"), "18\n10\n").unwrap();

        if i % 10 == 0 {
            fs::write(
                pdir.join("editorial.md"),
                "## 题解\n\n考虑按位拆分并使用线段树维护区间内每一位 $1$ 的个数，时间复杂度 $O((n + q) \\log n \\log V)$。\n",
            )
            .unwrap();
        }
    }

    // 2. 100 contests (c001 has 15 problems; others have 12-15)
    for c in 1..=NUM_CONTESTS {
        let cid = format!("c{c:03}");
        let cdir = root.join("contests").join(&cid);
        fs::create_dir_all(&cdir).unwrap();

        let count = if c == 1 { 15 } else { 12 + (c % 4) };
        let mut toml = format!(
            "name = \"2025 ICPC 区域赛模拟第 {c} 场\"\n\
             date = \"2025-{:02}-{:02}\"\n\
             location = \"Shanghai\"\n\
             language = \"chinese\"\n\
             template = \"olymp-classic\"\n\n",
            ((c - 1) % 12) + 1,
            ((c - 1) % 28) + 1
        );
        for k in 0..count {
            let pid = ((c * 17 + k * 31) % NUM_PROBLEMS) + 1;
            let label = (b'A' + k as u8) as char;
            toml.push_str(&format!(
                "[[problem]]\nlabel = \"{label}\"\nid = \"p{pid:04}\"\n\n"
            ));
        }
        fs::write(cdir.join("contest.toml"), toml).unwrap();
    }

    // 3. 20,000 training log entries in training/logs.jsonl
    let log_file = fs::File::create(root.join("training/logs.jsonl")).unwrap();
    let mut w = BufWriter::new(log_file);
    let statuses = ["ac", "ac", "ac", "attempted", "todo", "ac"];
    for i in 0..NUM_LOGS {
        let year = if i < NUM_LOGS / 2 { 2024 } else { 2025 };
        let month = (i % 12) + 1;
        let day = ((i / 12) % 28) + 1;
        let hour = (i / 336) % 24;
        let min = i % 60;
        let status = statuses[i % statuses.len()];
        let at = format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:00Z");

        if i % 2 == 0 {
            let pid = format!("p{:04}", (i % NUM_PROBLEMS) + 1);
            let tag = TAGS[i % TAGS.len()];
            writeln!(
                w,
                "{{\"at\":\"{at}\",\"problem_id\":\"{pid}\",\"status\":\"{status}\",\"tags\":[\"{tag}\"]}}"
            )
            .unwrap();
        } else {
            let platform = PLATFORMS[i % PLATFORMS.len()];
            let ext_id = format!("{}{}", 1200 + (i % 900), (b'A' + (i % 6) as u8) as char);
            let tag1 = TAGS[i % TAGS.len()];
            let tag2 = TAGS[(i * 5 + 1) % TAGS.len()];
            let diff = (i % 5) + 1;
            writeln!(
                w,
                "{{\"at\":\"{at}\",\"source\":{{\"platform\":\"{platform}\",\"id\":\"{ext_id}\"}},\"status\":\"{status}\",\"title\":\"OJ Problem {ext_id}\",\"platform\":\"{platform}\",\"difficulty\":{diff},\"tags\":[\"{tag1}\",\"{tag2}\"]}}"
            )
            .unwrap();
        }
    }
    w.flush().unwrap();
}

fn main() {
    let emit_json = std::env::args().any(|a| a == "--json");
    let custom_dir = std::env::var_os("XCPC_STRESS_DIR").map(PathBuf::from);
    let (ws_dir, cleanup) = match custom_dir {
        Some(dir) => (dir, false),
        None => {
            let dir = std::env::temp_dir().join(format!("xcpc-stress-{}", std::process::id()));
            (dir, true)
        }
    };
    let data_dir = ws_dir.join(".bench-data");
    let _ = fs::remove_dir_all(&data_dir);
    fs::create_dir_all(&data_dir).unwrap();

    let mut gen_ms = 0.0;
    if !ws_dir.join("workspace.toml").is_file() {
        let t = Instant::now();
        generate_workspace(&ws_dir);
        gen_ms = ms(t);
    }

    let (rss_start, _) = rss_mib();

    // Cold controller init + open_workspace
    let t_open = Instant::now();
    let app = AppController::new(Some(data_dir.to_string_lossy().into_owned()));
    let info = app.open_workspace(ws_dir.to_string_lossy().into_owned(), false);
    let open_ms = ms(t_open);
    assert!(
        info.error.is_none(),
        "open_workspace failed: {:?}",
        info.error
    );
    assert_eq!(info.problems.len(), NUM_PROBLEMS);
    assert_eq!(info.contests.len(), NUM_CONTESTS);
    let (rss_after_open, _) = rss_mib();

    // workspace_facets
    let t = Instant::now();
    let facets = app.workspace_facets();
    let facets_ms = ms(t);
    assert!(!facets.tags.is_empty());

    // search_problems: all 2000
    let mut search_all_times = Vec::new();
    let mut all_count = 0;
    for _ in 0..20 {
        let t = Instant::now();
        let res = app.search_problems(ProblemSearchQuery {
            text: None,
            tags: vec![],
            difficulty_min: None,
            difficulty_max: None,
            platform: None,
            group: None,
            ungrouped_only: false,
        });
        search_all_times.push(ms(t));
        all_count = res.len();
    }
    assert_eq!(all_count, NUM_PROBLEMS);

    // search_problems: text query
    let mut search_text_times = Vec::new();
    let mut text_count = 0;
    for _ in 0..20 {
        let t = Instant::now();
        let res = app.search_problems(ProblemSearchQuery {
            text: Some("动态规划".into()),
            tags: vec![],
            difficulty_min: None,
            difficulty_max: None,
            platform: None,
            group: None,
            ungrouped_only: false,
        });
        search_text_times.push(ms(t));
        text_count = res.len();
    }

    // search_problems: combined filter
    let mut search_filter_times = Vec::new();
    let mut filter_count = 0;
    for _ in 0..20 {
        let t = Instant::now();
        let res = app.search_problems(ProblemSearchQuery {
            text: None,
            tags: vec!["dp".into()],
            difficulty_min: Some(2),
            difficulty_max: Some(4),
            platform: Some("codeforces".into()),
            group: None,
            ungrouped_only: false,
        });
        search_filter_times.push(ms(t));
        filter_count = res.len();
    }

    // problem_detail & contest_detail
    let mut pdetail_times = Vec::new();
    for i in 1..=20 {
        let t = Instant::now();
        let d = app.problem_detail(format!("p{i:04}"));
        pdetail_times.push(ms(t));
        assert!(d.error.is_none());
    }
    let mut cdetail_times = Vec::new();
    for i in 1..=20 {
        let t = Instant::now();
        let d = app.contest_detail(format!("c{i:03}"));
        cdetail_times.push(ms(t));
        assert!(d.error.is_none());
    }

    // Training analytics on 20,000 logs
    let t = Instant::now();
    let dash = app.training_dashboard(Some("all".into()), Some(2025), None);
    let dash_ms = ms(t);
    assert!(dash.ok, "training_dashboard failed: {:?}", dash.error);

    let t = Instant::now();
    let prog = app.training_progression(None);
    let prog_ms = ms(t);
    assert!(prog.ok, "training_progression failed: {:?}", prog.error);

    let t = Instant::now();
    let prac = app.training_practice();
    let prac_ms = ms(t);
    assert!(prac.ok, "training_practice failed: {:?}", prac.error);

    let t = Instant::now();
    let subs = app.training_submissions(TrainingSubmissionsQueryJs {
        by_problem: true,
        platform: None,
        problem_key: None,
        verdict: None,
        unsolved_only: false,
        min_difficulty: None,
        max_difficulty: None,
        tag: None,
        search: None,
        limit: Some(50),
        offset: Some(0),
    });
    let subs_ms = ms(t);
    assert!(subs.ok, "training_submissions failed: {:?}", subs.error);

    // Append to 20,000-line training/logs.jsonl
    let mut log_append_times = Vec::new();
    for k in 0..5 {
        let req = xcpc_app::ManualLogRequestJs {
            problem_id: Some(format!("p{:04}", k + 1)),
            status: "ac".to_owned(),
            note: Some("stress bench append".to_owned()),
            ..Default::default()
        };
        let t = Instant::now();
        let r = app.training_log_record(req);
        log_append_times.push(ms(t));
        assert!(r.ok, "training_log_record failed: {:?}", r.error);
    }

    let (rss_after_training, _) = rss_mib();

    // Preview & PDF export: single problem + 15-problem contest
    let gen_counter = AtomicU64::new(1);
    let cancel = CancelToken {
        generation: 1,
        latest: &gen_counter,
    };
    let view = [PreviewView {
        page: 0,
        x: 0.0,
        y: 0.0,
        width: 595.0,
        height: 842.0,
    }];

    let p_req = PreviewRequest {
        target: "problem".into(),
        id: "p0001".into(),
        book: "statements".into(),
        path: String::new(),
        text: String::new(),
    };
    let t = Instant::now();
    let p_res = app.state.run(&p_req, 2.0, &view, cancel);
    let preview_single_ms = ms(t);
    assert!(
        p_res.error.is_none(),
        "preview single failed: {:?}",
        p_res.error
    );

    let c_req = PreviewRequest {
        target: "contest".into(),
        id: "c001".into(),
        book: "statements".into(),
        path: String::new(),
        text: String::new(),
    };
    let t = Instant::now();
    let c_res = app.state.run(&c_req, 2.0, &view, cancel);
    let preview_contest_ms = ms(t);
    assert!(
        c_res.error.is_none(),
        "preview 15p contest failed: {:?}",
        c_res.error
    );
    let contest_pages = c_res.pages.len();

    // Incremental edit inside 15-problem contest (edit p0001 statement)
    let first_pid = app
        .contest_detail("c001".into())
        .items
        .first()
        .map(|it| it.id.clone())
        .unwrap_or_else(|| "p0001".into());
    let stmt_rel = format!("problems/{first_pid}/statement.md");
    let orig_stmt = app.read(stmt_rel.clone()).text;
    let mut inc_edit_times = Vec::new();
    for k in 0..5 {
        let edited = format!("{orig_stmt}\n增量编辑第 {k} 次测试。\n");
        let edit_req = PreviewRequest {
            target: "contest".into(),
            id: "c001".into(),
            book: "statements".into(),
            path: stmt_rel.clone(),
            text: edited,
        };
        let t = Instant::now();
        let r = app.state.run(&edit_req, 2.0, &view, cancel);
        inc_edit_times.push(ms(t));
        assert!(r.error.is_none(), "incremental edit failed: {:?}", r.error);
    }

    // Export 15-problem contest PDF
    let t = Instant::now();
    let pdf_res = app.state.export(&c_req);
    let export_pdf_ms = ms(t);
    assert!(
        pdf_res.error.is_none(),
        "export pdf failed: {:?}",
        pdf_res.error
    );

    let (rss_after_preview, hwm_peak) = rss_mib();
    app.reclaim_memory(true);
    let (rss_after_reclaim, _) = rss_mib();

    let report = json!({
        "scale": {
            "problems": NUM_PROBLEMS,
            "contests": NUM_CONTESTS,
            "trainingLogs": NUM_LOGS,
            "contestPages": contest_pages,
        },
        "generateWorkspaceMs": round2(gen_ms),
        "timingsMs": {
            "openWorkspace": round2(open_ms),
            "workspaceFacets": round2(facets_ms),
            "searchAllP50": round2(percentile(search_all_times.clone(), 0.50)),
            "searchAllP95": round2(percentile(search_all_times, 0.95)),
            "searchTextP50": round2(percentile(search_text_times.clone(), 0.50)),
            "searchTextP95": round2(percentile(search_text_times, 0.95)),
            "searchTextHits": text_count,
            "searchFilterP50": round2(percentile(search_filter_times.clone(), 0.50)),
            "searchFilterP95": round2(percentile(search_filter_times, 0.95)),
            "searchFilterHits": filter_count,
            "problemDetailP50": round2(percentile(pdetail_times.clone(), 0.50)),
            "problemDetailP95": round2(percentile(pdetail_times, 0.95)),
            "contestDetailP50": round2(percentile(cdetail_times.clone(), 0.50)),
            "contestDetailP95": round2(percentile(cdetail_times, 0.95)),
            "trainingDashboardAll": round2(dash_ms),
            "trainingProgression": round2(prog_ms),
            "trainingPractice": round2(prac_ms),
            "trainingSubmissions": round2(subs_ms),
            "trainingLogAppendP50": round2(percentile(log_append_times, 0.50)),
            "previewSingleFirst": round2(preview_single_ms),
            "previewContest15pFirst": round2(preview_contest_ms),
            "previewContest15pEditP50": round2(percentile(inc_edit_times.clone(), 0.50)),
            "previewContest15pEditP95": round2(percentile(inc_edit_times, 0.95)),
            "exportPdfContest15p": round2(export_pdf_ms),
        },
        "memoryMiB": {
            "startRss": rss_start,
            "afterOpenRss": rss_after_open,
            "afterTrainingRss": rss_after_training,
            "afterPreviewRss": rss_after_preview,
            "afterReclaimRss": rss_after_reclaim,
            "peakHwm": hwm_peak,
        }
    });

    if emit_json {
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
    } else {
        println!(
            "=== XCPC Extreme Stress Benchmark (2,000 problems / 100 contests / 20,000 logs) ==="
        );
        if gen_ms > 0.0 {
            println!("  generate workspace            {:8.2} ms", gen_ms);
        }
        println!("  open_workspace                {:8.2} ms", open_ms);
        println!("  workspace_facets              {:8.2} ms", facets_ms);
        println!(
            "  search_problems (all 2000)    p50 {:6.2} ms  p95 {:6.2} ms",
            report["timingsMs"]["searchAllP50"].as_f64().unwrap(),
            report["timingsMs"]["searchAllP95"].as_f64().unwrap(),
        );
        println!(
            "  search_problems (text,{:4})   p50 {:6.2} ms  p95 {:6.2} ms",
            text_count,
            report["timingsMs"]["searchTextP50"].as_f64().unwrap(),
            report["timingsMs"]["searchTextP95"].as_f64().unwrap(),
        );
        println!(
            "  search_problems (filter,{:3}) p50 {:6.2} ms  p95 {:6.2} ms",
            filter_count,
            report["timingsMs"]["searchFilterP50"].as_f64().unwrap(),
            report["timingsMs"]["searchFilterP95"].as_f64().unwrap(),
        );
        println!(
            "  problem_detail                p50 {:6.2} ms  p95 {:6.2} ms",
            report["timingsMs"]["problemDetailP50"].as_f64().unwrap(),
            report["timingsMs"]["problemDetailP95"].as_f64().unwrap(),
        );
        println!(
            "  contest_detail (15p)          p50 {:6.2} ms  p95 {:6.2} ms",
            report["timingsMs"]["contestDetailP50"].as_f64().unwrap(),
            report["timingsMs"]["contestDetailP95"].as_f64().unwrap(),
        );
        println!("  training_dashboard (20k logs) {:8.2} ms", dash_ms);
        println!("  training_progression          {:8.2} ms", prog_ms);
        println!("  training_practice             {:8.2} ms", prac_ms);
        println!("  training_submissions          {:8.2} ms", subs_ms);
        println!(
            "  training_log_record (append)  p50 {:6.2} ms",
            report["timingsMs"]["trainingLogAppendP50"]
                .as_f64()
                .unwrap(),
        );
        println!(
            "  preview single (first+2x)     {:8.2} ms",
            preview_single_ms
        );
        println!(
            "  preview 15p contest ({:2}p)     {:8.2} ms",
            contest_pages, preview_contest_ms
        );
        println!(
            "  preview 15p inc edit          p50 {:6.2} ms  p95 {:6.2} ms",
            report["timingsMs"]["previewContest15pEditP50"]
                .as_f64()
                .unwrap(),
            report["timingsMs"]["previewContest15pEditP95"]
                .as_f64()
                .unwrap(),
        );
        println!("  export PDF 15p contest        {:8.2} ms", export_pdf_ms);
        println!(
            "  RSS (MiB): start={rss_start} -> open={rss_after_open} -> train={rss_after_training} -> preview={rss_after_preview} -> reclaim={rss_after_reclaim} (peak HWM={hwm_peak})"
        );
    }

    if cleanup {
        let _ = fs::remove_dir_all(&ws_dir);
    }
}
