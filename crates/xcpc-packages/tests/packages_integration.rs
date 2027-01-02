use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use tempfile::TempDir;
use xcpc_domain::{
    ContestItem, ContestMeta, ExpectVerdict, Language, Limits, PackageConfig, ProblemMeta,
    SolutionSpec, TestSpec,
};
use xcpc_judge::{BuildMode, BuildOptions, build_package};
use xcpc_packages::{
    BatchExportEvent, BatchExportItemStatus, ExportOjOptions, ExportTarget, OjFormat,
    PolygonImportKind, PolygonImportOptions, export_oj_package, export_oj_packages_batch,
    import_polygon,
};
use xcpc_storage::{Workspace, init_workspace};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

fn shared_test_cache_dir() -> PathBuf {
    let dir = std::env::var_os("XCPC_CACHE_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("xcpc-judge-test-cache"));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn create_zip(path: &Path, entries: &[(&str, &[u8])]) {
    let file = File::create(path).expect("create test zip");
    let mut writer = ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        writer.start_file(*name, opts).expect("start zip entry");
        writer.write_all(data).expect("write zip entry");
    }
    writer.finish().expect("finish test zip");
}

fn read_zip_entries(path: &Path) -> BTreeMap<String, (Vec<u8>, Option<u32>)> {
    let file = File::open(path).expect("open output zip");
    let mut archive = ZipArchive::new(file).expect("read output zip");
    let mut map = BTreeMap::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).expect("zip entry");
        let name = entry.name().to_owned();
        let mode = entry.unix_mode();
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf).expect("read zip bytes");
        map.insert(name, (buf, mode));
    }
    map
}

fn build_synthetic_polygon_problem_entries(short_name: &str) -> Vec<(String, Vec<u8>)> {
    let problem_xml = format!(
        r#"<?xml version="1.0" encoding="utf-8" standalone="no"?>
<problem revision="3" short-name="{short_name}" url="https://polygon.codeforces.com/p/demo/{short_name}">
  <names>
    <name language="chinese" value="A 加 B"/>
    <name language="english" value="A Plus B"/>
  </names>
  <statements>
    <statement charset="UTF-8" language="chinese" mathjax="true" path="statements/chinese/problem.tex" type="application/x-tex"/>
    <statement charset="UTF-8" language="english" mathjax="true" path="statements/english/problem.tex" type="application/x-tex"/>
  </statements>
  <judging cpu-name="Intel" input-file="" output-file="" run-count="1">
    <testset name="tests">
      <time-limit>1500</time-limit>
      <memory-limit>268435456</memory-limit>
      <test-count>4</test-count>
      <input-path-pattern>tests/%02d</input-path-pattern>
      <answer-path-pattern>tests/%02d.a</answer-path-pattern>
      <groups>
        <group feedback-policy="complete" name="1" points="100" points-policy="complete-group"/>
      </groups>
      <tests>
        <test method="manual" sample="true" group="1"/>
        <test method="generated" cmd="gen_rand 10 42" group="1"/>
        <test method="manual" group="1"/>
        <test method="generated" cmd="gen_multi 5" from-file="2" group="1"/>
      </tests>
    </testset>
  </judging>
  <files>
    <executables>
      <executable>
        <source path="files/gen_rand.cpp" type="cpp.g++17"/>
      </executable>
      <executable>
        <source path="files/gen_py.py" type="python.3"/>
      </executable>
    </executables>
  </files>
  <assets>
    <checker name="std::rcmp6.cpp" type="testlib">
      <source path="files/check.cpp" type="cpp.g++17"/>
    </checker>
    <validators>
      <validator>
        <source path="files/val.cpp" type="cpp.g++17"/>
        <testset>
          <input-path-pattern>files/tests/validator-tests/%02d</input-path-pattern>
          <tests>
            <test verdict="valid"/>
            <test verdict="invalid"/>
          </tests>
        </testset>
      </validator>
    </validators>
    <solutions>
      <solution tag="main">
        <source path="solutions/std.cpp" type="cpp.g++17"/>
      </solution>
      <solution tag="wrong-answer">
        <source path="solutions/wa.cpp" type="cpp.g++17"/>
      </solution>
      <solution tag="time-limit-exceeded-or-accepted">
        <source path="solutions/slow.cpp" type="cpp.g++17"/>
      </solution>
      <solution tag="accepted">
        <source path="solutions/sol.py" type="python.3"/>
      </solution>
    </solutions>
    <interactor>
      <source path="files/interactor.cpp" type="cpp.g++17"/>
    </interactor>
  </assets>
</problem>
"#
    );

    vec![
        ("problem.xml".into(), problem_xml.into_bytes()),
        (
            "statement-sections/chinese/name.tex".into(),
            "A 加 B".as_bytes().to_vec(),
        ),
        (
            "statement-sections/chinese/legend.tex".into(),
            r#"给定两个整数 $a, b$，请计算 \textbf{它们的和}。
\includegraphics[width=5cm]{diagram.png}
\begin{tabular}{|c|c|}
\hline
1 & 2 \\
\hline
\end{tabular}
"#
            .as_bytes()
            .to_vec(),
        ),
        (
            "statement-sections/chinese/input.tex".into(),
            r#"一行两个整数 $a, b$（$1 \le a, b \le 10^9$）。"#.as_bytes().to_vec(),
        ),
        (
            "statement-sections/chinese/output.tex".into(),
            r#"输出一个整数表示 $a + b$。"#.as_bytes().to_vec(),
        ),
        (
            "statement-sections/chinese/notes.tex".into(),
            r#"\begin{itemize}\item 样例中 $1 + 2 = 3$。\end{itemize}"#
                .as_bytes()
                .to_vec(),
        ),
        (
            "statement-sections/chinese/diagram.png".into(),
            b"\x89PNG\r\n\x1a\nfake".to_vec(),
        ),
        (
            "statement-sections/english/legend.tex".into(),
            r#"Given $a$ and $b$, compute $a + b$."#.as_bytes().to_vec(),
        ),
        (
            "statement-sections/english/input.tex".into(),
            r#"Two integers $a, b$."#.as_bytes().to_vec(),
        ),
        (
            "statement-sections/english/output.tex".into(),
            r#"One integer $a + b$."#.as_bytes().to_vec(),
        ),
        ("tests/01".into(), b"1 2\n".to_vec()),
        ("tests/01.a".into(), b"3\n".to_vec()),
        ("tests/02".into(), b"10 20\n".to_vec()),
        ("tests/02.a".into(), b"30\n".to_vec()),
        ("tests/03".into(), b"5 7\n".to_vec()),
        ("tests/03.a".into(), b"12\n".to_vec()),
        ("tests/04".into(), b"9 9\n".to_vec()),
        ("tests/04.a".into(), b"18\n".to_vec()),
        (
            "files/gen_rand.cpp".into(),
            b"#include \"testlib.h\"\nint main(){}\n".to_vec(),
        ),
        ("files/gen_py.py".into(), b"print(1, 2)\n".to_vec()),
        (
            "files/val.cpp".into(),
            b"#include \"testlib.h\"\nint main(){}\n".to_vec(),
        ),
        ("files/tests/validator-tests/01".into(), b"1 2\n".to_vec()),
        ("files/tests/validator-tests/02".into(), b"-1 -2\n".to_vec()),
        ("files/interactor.cpp".into(), b"// interactor\n".to_vec()),
        ("solutions/std.cpp".into(), b"int main(){}\n".to_vec()),
        ("solutions/wa.cpp".into(), b"int main(){}\n".to_vec()),
        ("solutions/slow.cpp".into(), b"int main(){}\n".to_vec()),
        (
            "solutions/sol.py".into(),
            b"print(sum(map(int, input().split())))\n".to_vec(),
        ),
    ]
}

#[test]
fn polygon_single_problem_import_full() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let zip_path = tmp.path().join("a-plus-b.zip");

    let owned = build_synthetic_polygon_problem_entries("a-plus-b");
    let refs: Vec<(&str, &[u8])> = owned
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    create_zip(&zip_path, &refs);

    let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
    assert_eq!(res.kind, PolygonImportKind::Problem);
    assert_eq!(res.contest_id, None);
    assert_eq!(res.problems.len(), 1);

    let p = &res.problems[0];
    assert_eq!(p.id, "a-plus-b");
    assert_eq!(p.title, "A 加 B");
    assert_eq!(p.samples_count, 1);
    assert_eq!(p.tests_count, 3); // gen_rand + manual 03 + from-file static 04
    assert_eq!(p.checker, "rcmp6");
    assert!(p.has_validator);
    assert_eq!(p.assets_count, 1);

    // Check structured warnings emitted for unsupported/fallback features.
    // Phase 3C supports <groups> and <interactor>, so those Phase 3B placeholder warnings are gone.
    let warn_codes: Vec<&str> = res.warnings.iter().map(|w| w.code.as_str()).collect();
    assert!(!warn_codes.contains(&"subtasks_preserved"));
    assert!(!warn_codes.contains(&"interactive_not_supported"));
    assert!(warn_codes.contains(&"non_cpp_program"));
    assert!(warn_codes.contains(&"fallback_static_test"));
    assert!(warn_codes.contains(&"latex_fallback_typst"));
    assert!(p.has_interactor);
    assert_eq!(p.subtasks_count, 1);

    // Verify loaded problem metadata & files in workspace.
    let loaded = ws.load_problem("a-plus-b").unwrap();
    assert_eq!(loaded.meta.limits.time.as_deref(), Some("1.5s"));
    assert_eq!(loaded.meta.limits.memory.as_deref(), Some("256MB"));
    assert_eq!(
        loaded
            .meta
            .package
            .as_ref()
            .and_then(|p| p.checker.as_deref()),
        Some("rcmp6")
    );
    assert_eq!(loaded.samples.len(), 1);
    assert_eq!(loaded.samples[0].input, "1 2\n");
    assert_eq!(loaded.samples[0].output, "3\n");

    // Check declarative generator test + static fallbacks.
    assert_eq!(loaded.meta.test.len(), 3);
    assert_eq!(loaded.meta.test[0].generator.as_deref(), Some("gen_rand"));
    assert_eq!(loaded.meta.test[0].args.as_deref(), Some("10 42"));
    assert_eq!(loaded.meta.test[1].file.as_deref(), Some("tests/03.in"));
    assert_eq!(loaded.meta.test[2].file.as_deref(), Some("tests/04.in"));

    // Check solutions mapping (non-C++ sol.py preserved on disk, excluded from [solutions.*]).
    assert_eq!(loaded.meta.solutions["std"].main, Some(true));
    assert_eq!(
        loaded.meta.solutions["wa"].expect,
        Some(ExpectVerdict::Single("WA".into()))
    );
    assert_eq!(
        loaded.meta.solutions["slow"].expect,
        Some(ExpectVerdict::Multiple(vec!["TLE".into(), "AC".into()]))
    );
    assert!(!loaded.meta.solutions.contains_key("sol"));
    assert!(
        ws.resolve("problems/a-plus-b/solutions/sol.py")
            .unwrap()
            .is_file()
    );
    assert!(
        ws.resolve("problems/a-plus-b/interactor.cpp")
            .unwrap()
            .is_file()
    );
    assert!(
        ws.resolve("problems/a-plus-b/assets/diagram.png")
            .unwrap()
            .is_file()
    );
    assert!(
        ws.resolve("problems/a-plus-b/tests/validator/valid/01.in")
            .unwrap()
            .is_file()
    );
    assert!(
        ws.resolve("problems/a-plus-b/tests/validator/invalid/01.in")
            .unwrap()
            .is_file()
    );

    // Check Chinese statement Markdown conversion (math preserved, image rewritten, tabular -> ```typst).
    let zh_stmt = ws.read_text("problems/a-plus-b/statement.zh.md").unwrap();
    assert!(zh_stmt.contains("$a, b$"));
    assert!(zh_stmt.contains("**它们的和**"));
    assert!(zh_stmt.contains("![](assets/diagram.png)"));
    assert!(zh_stmt.contains("```typst"));
    assert!(zh_stmt.contains("## 输入格式"));
    assert!(zh_stmt.contains("## 输出格式"));
    assert!(zh_stmt.contains("## 提示"));

    // Slug conflict refusal & explicit target_id override.
    let err = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap_err();
    assert_eq!(err.code(), "target_exists");

    let res2 = import_polygon(
        &ws,
        &zip_path,
        &PolygonImportOptions {
            target_id: Some("a-plus-b-copy".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(res2.problems[0].id, "a-plus-b-copy");
}

#[test]
fn polygon_contest_import_expands_problems_and_contest_toml() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let zip_path = tmp.path().join("round-1.zip");

    let contest_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<contest url="https://polygon.codeforces.com/c/1">
  <names>
    <name language="chinese" value="校赛第一场"/>
    <name language="english" value="Campus Round 1"/>
  </names>
  <problems>
    <problem index="A" path="problems/prob-a" short-name="prob-a"/>
    <problem index="B" path="problems/prob-b" short-name="prob-b"/>
  </problems>
</contest>
"#;

    let mut entries: Vec<(String, Vec<u8>)> = vec![("contest.xml".into(), contest_xml.into())];
    for (sub, sn) in [("problems/prob-a", "prob-a"), ("problems/prob-b", "prob-b")] {
        for (k, v) in build_synthetic_polygon_problem_entries(sn) {
            entries.push((format!("{sub}/{k}"), v));
        }
    }

    let refs: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    create_zip(&zip_path, &refs);

    let res = import_polygon(
        &ws,
        &zip_path,
        &PolygonImportOptions {
            target_id: Some("campus-r1".into()),
            ..Default::default()
        },
    )
    .unwrap();

    assert_eq!(res.kind, PolygonImportKind::Contest);
    assert_eq!(res.contest_id.as_deref(), Some("campus-r1"));
    assert_eq!(res.problems.len(), 2);
    assert_eq!(res.problems[0].label.as_deref(), Some("A"));
    assert_eq!(res.problems[1].label.as_deref(), Some("B"));

    let contest = ws.load_contest("campus-r1").unwrap();
    assert_eq!(contest.meta.name, "校赛第一场");
    assert_eq!(contest.meta.problems.len(), 2);
    assert_eq!(contest.meta.problems[0].id, "prob-a");
    assert_eq!(contest.meta.problems[0].label, "A");
    assert_eq!(contest.meta.problems[1].id, "prob-b");
    assert_eq!(contest.meta.problems[1].label, "B");
}

#[test]
fn zip_slip_and_size_limit_are_rejected() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();

    // 1. Zip Slip `../` traversal
    let evil_zip = tmp.path().join("evil.zip");
    create_zip(
        &evil_zip,
        &[
            ("problem.xml", b"<problem short-name=\"ok\"/>"),
            ("../../escaped.txt", b"pwned"),
        ],
    );
    let err = import_polygon(&ws, &evil_zip, &PolygonImportOptions::default()).unwrap_err();
    assert_eq!(err.code(), "zip_slip");
    assert!(!ws.resolve("problems/ok").unwrap().exists());

    // 2. Decompression budget exceeded
    let big_zip = tmp.path().join("big.zip");
    let big_blob = vec![b'A'; 4096];
    create_zip(
        &big_zip,
        &[
            ("problem.xml", b"<problem short-name=\"big\"/>"),
            ("tests/01", &big_blob),
        ],
    );
    let err = import_polygon(
        &ws,
        &big_zip,
        &PolygonImportOptions {
            max_uncompressed_bytes: Some(512),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "archive_too_large");
}

/// Helper: creates a real compilable & strictly verifiable A+B problem in `ws`.
fn seed_verifiable_problem(ws: &Workspace, slug: &str, custom_checker: bool) {
    let checker_name = if custom_checker {
        "checker.cpp"
    } else {
        "rcmp6"
    };
    let mut solutions = BTreeMap::new();
    solutions.insert(
        "std".to_owned(),
        SolutionSpec {
            main: Some(true),
            expect: Some(ExpectVerdict::Single("AC".to_owned())),
            tags: None,
            score: None,
            subtasks: BTreeMap::new(),
        },
    );
    solutions.insert(
        "wa".to_owned(),
        SolutionSpec {
            main: None,
            expect: Some(ExpectVerdict::Single("WA".to_owned())),
            tags: None,
            score: None,
            subtasks: BTreeMap::new(),
        },
    );

    let meta = ProblemMeta {
        title: format!("Sum Problem {slug}"),
        tags: vec!["math".into(), "easy".into()],
        limits: Limits {
            time: Some("1s".into()),
            memory: Some("256MB".into()),
            ..Default::default()
        },
        package: Some(PackageConfig {
            checker: Some(checker_name.to_owned()),
            runs: None,
        }),
        test: vec![TestSpec {
            file: Some("tests/01.in".into()),
            ..Default::default()
        }],
        solutions,
        ..Default::default()
    };

    ws.save_problem_meta(slug, &meta).unwrap();
    ws.write(
        &format!("problems/{slug}/statement.zh.md"),
        b"Compute $a + b$.\n\n![fig](assets/fig.png)\n\n## \xE8\xBE\x93\xE5\x85\xA5\xE6\xA0\xBC\xE5\xBC\x8F\n\nTwo integers $a, b$.\n\n## \xE8\xBE\x93\xE5\x87\xBA\xE6\xA0\xBC\xE5\xBC\x8F\n\nOne integer $a + b$.\n",
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/editorial.md"),
        b"Just print `a + b`.\n",
    )
    .unwrap();
    // 1x1 transparent PNG so Typst PDF compilation succeeds cleanly with image embedded.
    let png_1x1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    ws.write(&format!("problems/{slug}/assets/fig.png"), png_1x1)
        .unwrap();

    ws.write(&format!("problems/{slug}/samples/01.in"), b"1 2\n")
        .unwrap();
    ws.write(&format!("problems/{slug}/samples/01.ans"), b"3\n")
        .unwrap();
    ws.write(&format!("problems/{slug}/tests/01.in"), b"10 20\n")
        .unwrap();

    let validator_cpp = br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 1000, "a");
    inf.readSpace();
    inf.readInt(1, 1000, "b");
    inf.readEoln();
    inf.readEof();
}
"#;
    ws.write(&format!("problems/{slug}/validator.cpp"), validator_cpp)
        .unwrap();
    ws.write(
        &format!("problems/{slug}/tests/validator/valid/01.in"),
        b"3 4\n",
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/tests/validator/invalid/01.in"),
        b"-5 4\n",
    )
    .unwrap();

    let std_cpp = br#"#include <iostream>
int main() {
    long long a, b;
    if (std::cin >> a >> b) std::cout << (a + b) << "\n";
}
"#;
    let wa_cpp = br#"#include <iostream>
int main() {
    long long a, b;
    if (std::cin >> a >> b) std::cout << (a + b + 1) << "\n";
}
"#;
    ws.write(&format!("problems/{slug}/solutions/std.cpp"), std_cpp)
        .unwrap();
    ws.write(&format!("problems/{slug}/solutions/wa.cpp"), wa_cpp)
        .unwrap();

    if custom_checker {
        let checker_cpp = br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerTestlibCmd(argc, argv);
    long long ja = ans.readLong();
    long long pa = ouf.readLong();
    if (ja != pa) quitf(_wa, "expected %lld, found %lld", ja, pa);
    quitf(_ok, "ok");
}
"#;
        ws.write(&format!("problems/{slug}/checker.cpp"), checker_cpp)
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/ok-01/in"), b"1 2\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/ok-01/out"), b"3\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/ok-01/ans"), b"3\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/wa-01/in"), b"1 2\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/wa-01/out"), b"4\n")
            .unwrap();
        ws.write(&format!("problems/{slug}/tests/checker/wa-01/ans"), b"3\n")
            .unwrap();
    }
}

#[test]
fn export_strict_gate_and_domjudge_hydro_formats() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let cache_dir = shared_test_cache_dir();

    seed_verifiable_problem(&ws, "sum-std", false);
    seed_verifiable_problem(&ws, "sum-custom", true);

    // 1. Strict gate rejects unverified problem.
    let dj_out = tmp.path().join("out/sum-std-dj.zip");
    let err = export_oj_package(
        &ws,
        &ExportTarget::Problem("sum-std".into()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: dj_out.clone(),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "not_verified");

    // 2. Even with `force: true`, missing built testdata is rejected.
    let err = export_oj_package(
        &ws,
        &ExportTarget::Problem("sum-std".into()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: tmp.path().join("out/sum-std-hydro.zip"),
            force: true,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "missing_testdata");

    // 3. Strictly build & verify both problems via `xcpc-judge`.
    let build_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(cache_dir),
        ..Default::default()
    };
    let r1 = build_package(&ws, "sum-std", &build_opts, None, None).unwrap();
    assert!(r1.verified, "sum-std verify failed: {:?}", r1.gates);
    let r2 = build_package(&ws, "sum-custom", &build_opts, None, None).unwrap();
    assert!(r2.verified, "sum-custom verify failed: {:?}", r2.gates);

    // 4. DOMjudge export with standard checker (`rcmp6`).
    let res_dj_std = export_oj_package(
        &ws,
        &ExportTarget::Problem("sum-std".into()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: dj_out.clone(),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    assert_eq!(res_dj_std.artifacts.len(), 1);
    assert!(res_dj_std.artifacts[0].verified);
    assert_eq!(res_dj_std.artifacts[0].sample_count, 1);
    assert_eq!(res_dj_std.artifacts[0].secret_count, 1);

    let dj_entries = read_zip_entries(&dj_out);
    let ini = String::from_utf8(dj_entries["domjudge-problem.ini"].0.clone()).unwrap();
    assert!(ini.contains("short-name = sum-std\n"));
    assert!(ini.contains("externalid = sum-std\n"));
    assert!(ini.contains("timelimit = 1.0\n"));
    assert!(!ini.contains("color"));

    let pyaml = String::from_utf8(dj_entries["problem.yaml"].0.clone()).unwrap();
    assert!(pyaml.contains("name: Sum Problem sum-std\n"));
    assert!(pyaml.contains("memory: 256\n"));
    assert!(pyaml.contains("validation: default\n"));
    assert!(pyaml.contains("validator_flags: float_tolerance 1e-6\n"));

    assert!(dj_entries["problem.pdf"].0.starts_with(b"%PDF-"));
    assert_eq!(dj_entries["data/sample/01.in"].0, b"1 2\n");
    assert_eq!(dj_entries["data/sample/01.ans"].0, b"3\n");
    assert_eq!(dj_entries["data/secret/01.in"].0, b"10 20\n");
    assert_eq!(dj_entries["data/secret/01.ans"].0, b"30\n");

    // Minimal-set leak check for DOMjudge.
    for key in dj_entries.keys() {
        assert!(!key.contains("validator.cpp"), "leaked {key}");
        assert!(!key.contains("solutions/"), "leaked {key}");
        assert!(!key.contains("generators/"), "leaked {key}");
        assert!(!key.contains("editorial"), "leaked {key}");
        assert!(!key.starts_with("tests/"), "leaked {key}");
        assert!(!key.starts_with("output_validators/"), "unexpected {key}");
    }

    // 5. DOMjudge export with custom `checker.cpp` (Kattis 42/43 adapter + embedded `testlib.h`).
    let dj_custom_out = tmp.path().join("out/sum-custom-dj.zip");
    export_oj_package(
        &ws,
        &ExportTarget::Problem("sum-custom".into()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: dj_custom_out.clone(),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    let dj_c_entries = read_zip_entries(&dj_custom_out);
    let pyaml_c = String::from_utf8(dj_c_entries["problem.yaml"].0.clone()).unwrap();
    assert!(pyaml_c.contains("validation: custom\n"));
    assert!(!pyaml_c.contains("validator_flags"));
    assert!(dj_c_entries.contains_key("output_validators/checker/checker.cpp"));
    assert_eq!(
        dj_c_entries["output_validators/checker/testlib.h"].0,
        xcpc_judge::TESTLIB_H.as_bytes()
    );
    let run_sh =
        String::from_utf8(dj_c_entries["output_validators/checker/run"].0.clone()).unwrap();
    assert!(run_sh.contains("exit 42"));
    assert!(run_sh.contains("exit 43"));
    assert!(run_sh.contains("judgemessage.txt"));
    assert_eq!(
        dj_c_entries["output_validators/checker/build"]
            .1
            .map(|m| m & 0o777),
        Some(0o755)
    );
    assert_eq!(
        dj_c_entries["output_validators/checker/run"]
            .1
            .map(|m| m & 0o777),
        Some(0o755)
    );

    // 6. Hydro export (`rcmp6` -> `checker_type: testlib` + `checker.cpp`, NO `testlib.h`).
    let hydro_out = tmp.path().join("out/sum-std-hydro.zip");
    export_oj_package(
        &ws,
        &ExportTarget::Problem("sum-std".into()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: hydro_out.clone(),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    let h_entries = read_zip_entries(&hydro_out);
    let h_pyaml = String::from_utf8(h_entries["problem.yaml"].0.clone()).unwrap();
    assert!(h_pyaml.contains("title: Sum Problem sum-std\n"));
    assert!(h_pyaml.contains("  - math\n"));
    let h_md = String::from_utf8(h_entries["problem_zh.md"].0.clone()).unwrap();
    assert_eq!(h_md, "@[pdf](file://problem.pdf?noDisposition=1)\n");
    assert!(
        h_entries
            .get("additional_file/problem.pdf")
            .is_some_and(|(b, _)| b.starts_with(b"%PDF-")),
        "Hydro ZIP must contain compiled additional_file/problem.pdf"
    );
    let h_cfg = String::from_utf8(h_entries["testdata/config.yaml"].0.clone()).unwrap();
    assert!(h_cfg.contains("type: default\n"));
    assert!(h_cfg.contains("time: 1000ms\n"));
    assert!(h_cfg.contains("memory: 256m\n"));
    assert!(h_cfg.contains("checker_type: testlib\n"));
    assert!(h_cfg.contains("checker: checker.cpp\n"));
    assert!(h_entries.contains_key("testdata/checker.cpp"));
    assert_eq!(h_entries["testdata/01.in"].0, b"1 2\n");
    assert_eq!(h_entries["testdata/01.out"].0, b"3\n");
    assert_eq!(h_entries["testdata/02.in"].0, b"10 20\n");
    assert_eq!(h_entries["testdata/02.out"].0, b"30\n");

    // Minimal-set leak check for Hydro (including NO testlib.h!).
    for key in h_entries.keys() {
        assert!(
            !key.contains("testlib.h"),
            "Hydro must not bundle testlib.h: {key}"
        );
        assert!(!key.contains("validator.cpp"), "leaked {key}");
        assert!(!key.contains("solutions/"), "leaked {key}");
        assert!(!key.contains("generators/"), "leaked {key}");
        assert!(!key.contains("editorial"), "leaked {key}");
        assert!(!key.starts_with("tests/"), "leaked {key}");
    }

    // 7. Contest batch export (DOMjudge): `A-sum-std.zip` and `B-sum-custom.zip` with overrides.
    let contest_meta = ContestMeta {
        name: "Test Contest".into(),
        language: Language::Chinese,
        show_metadata: true,
        problems: vec![
            ContestItem {
                id: "sum-std".into(),
                label: "A".into(),
                title: Some("Overridden Title A".into()),
                ..Default::default()
            },
            ContestItem {
                id: "sum-custom".into(),
                label: "B".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    ws.save_contest_meta("test-contest", &contest_meta).unwrap();

    for slug in ["sum-std", "sum-custom"] {
        let rep = build_package(
            &ws,
            slug,
            &BuildOptions {
                mode: BuildMode::Verify,
                contest: Some("test-contest".to_owned()),
                cache_dir: Some(shared_test_cache_dir()),
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap();
        assert!(
            rep.verified,
            "contest build failed for {slug}: {:?}",
            rep.gates
        );
    }

    let contest_out_dir = tmp.path().join("out/contest-dj");
    let res_contest = export_oj_package(
        &ws,
        &ExportTarget::Contest("test-contest".into()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: contest_out_dir.clone(),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    assert_eq!(res_contest.artifacts.len(), 2);
    assert!(contest_out_dir.join("A-sum-std.zip").is_file());
    assert!(contest_out_dir.join("B-sum-custom.zip").is_file());

    let a_entries = read_zip_entries(&contest_out_dir.join("A-sum-std.zip"));
    let a_ini = String::from_utf8(a_entries["domjudge-problem.ini"].0.clone()).unwrap();
    assert!(a_ini.contains("short-name = A\n"));
    let a_yaml = String::from_utf8(a_entries["problem.yaml"].0.clone()).unwrap();
    assert!(a_yaml.contains("name: Overridden Title A\n"));
}

#[test]
fn polygon_fallback_problem_tex_and_custom_checker_self_tests() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let zip_path = tmp.path().join("fallback.zip");

    let problem_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="fallback-prob">
  <names>
    <name language="english" value="Fallback Problem"/>
  </names>
  <statements>
    <statement language="english" path="statements/english/problem.tex" type="application/x-tex"/>
  </statements>
  <judging>
    <testset name="tests">
      <time-limit>2000</time-limit>
      <memory-limit>536870912</memory-limit>
      <input-path-pattern>tests/%02d</input-path-pattern>
      <answer-path-pattern>tests/%02d.a</answer-path-pattern>
      <tests>
        <test method="manual" sample="true"/>
      </tests>
    </testset>
  </judging>
  <assets>
    <checker type="testlib">
      <source path="files/my_checker.cpp" type="cpp.g++20"/>
      <testset>
        <input-path-pattern>files/tests/checker-tests/%02d</input-path-pattern>
        <output-path-pattern>files/tests/checker-tests/%02d.o</output-path-pattern>
        <answer-path-pattern>files/tests/checker-tests/%02d.a</answer-path-pattern>
        <tests>
          <test verdict="ok"/>
          <test verdict="wrong-answer"/>
          <test verdict="presentation-error"/>
        </tests>
      </testset>
    </checker>
  </assets>
</problem>
"#;
    let problem_tex = r#"\begin{problem}{Fallback Title}{standard input}{standard output}{2 seconds}{512 megabytes}
Find the sum of $x$ and $y$.
\InputFile
Two integers $x, y$.
\OutputFile
Print $x + y$.
\Examples
\Note
Easy!
\end{problem}
"#;

    create_zip(
        &zip_path,
        &[
            ("topdir/problem.xml", problem_xml.as_bytes()),
            (
                "topdir/statements/english/problem.tex",
                problem_tex.as_bytes(),
            ),
            ("topdir/tests/01", b"2 3\n"),
            ("topdir/tests/01.a", b"5\n"),
            ("topdir/files/my_checker.cpp", b"// custom checker\n"),
            ("topdir/files/tests/checker-tests/01", b"2 3\n"),
            ("topdir/files/tests/checker-tests/01.o", b"5\n"),
            ("topdir/files/tests/checker-tests/01.a", b"5\n"),
            ("topdir/files/tests/checker-tests/02", b"2 3\n"),
            ("topdir/files/tests/checker-tests/02.o", b"6\n"),
            ("topdir/files/tests/checker-tests/02.a", b"5\n"),
            ("topdir/files/tests/checker-tests/03", b"2 3\n"),
            ("topdir/files/tests/checker-tests/03.o", b"abc\n"),
            ("topdir/files/tests/checker-tests/03.a", b"5\n"),
        ],
    );

    let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
    assert_eq!(res.problems[0].id, "fallback-prob");
    assert_eq!(res.problems[0].checker, "checker.cpp");
    assert!(
        ws.resolve("problems/fallback-prob/checker.cpp")
            .unwrap()
            .is_file()
    );
    assert!(
        ws.resolve("problems/fallback-prob/tests/checker/ok-01/out")
            .unwrap()
            .is_file()
    );
    assert!(
        ws.resolve("problems/fallback-prob/tests/checker/wa-02/out")
            .unwrap()
            .is_file()
    );
    assert!(
        ws.resolve("problems/fallback-prob/tests/checker/pe-03/out")
            .unwrap()
            .is_file()
    );

    let en_stmt = ws
        .read_text("problems/fallback-prob/statement.en.md")
        .unwrap();
    assert!(en_stmt.contains("Find the sum of $x$ and $y$."));
    assert!(en_stmt.contains("## Input"));
    assert!(en_stmt.contains("## Output"));
    assert!(en_stmt.contains("## Note"));
}

#[test]
fn polygon_std_checker_without_cpp_suffix_maps_to_builtin() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let zip_path = tmp.path().join("std-no-ext.zip");

    let problem_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="std-wcmp-no-ext">
  <names>
    <name language="english" value="Std Checker Test"/>
  </names>
  <judging>
    <testset name="tests">
      <time-limit>1000</time-limit>
      <memory-limit>268435456</memory-limit>
      <input-path-pattern>tests/%02d</input-path-pattern>
      <answer-path-pattern>tests/%02d.a</answer-path-pattern>
      <tests>
        <test method="manual" sample="true"/>
      </tests>
    </testset>
  </judging>
  <assets>
    <checker name="std::wcmp" type="testlib">
      <source path="files/check.cpp" type="cpp.g++17"/>
    </checker>
  </assets>
</problem>
"#;
    create_zip(
        &zip_path,
        &[
            ("problem.xml", problem_xml.as_bytes()),
            ("tests/01", b"1\n"),
            ("tests/01.a", b"1\n"),
            ("files/check.cpp", b"// std wcmp\n"),
        ],
    );

    let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
    assert_eq!(res.problems[0].checker, "wcmp");
    assert!(
        !ws.resolve("problems/std-wcmp-no-ext/checker.cpp")
            .unwrap()
            .exists(),
        "standard checker without .cpp suffix should map to builtin, not copy checker.cpp"
    );
}

#[test]
fn polygon_contest_xml_resolves_problems_by_url_slug() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let zip_path = tmp.path().join("contest-57383.zip");

    let contest_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<contest url="https://polygon.codeforces.com/c/57383">
  <names>
    <name language="chinese" value="2026 选拔赛"/>
  </names>
  <problems>
    <problem index="a" url="https://polygon.codeforces.com/p90Lvc2/user/spiral-matrix"/>
  </problems>
</contest>
"#;
    let prob_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="spiral-matrix" url="https://polygon.codeforces.com/p90Lvc2/user/spiral-matrix">
  <names><name language="chinese" value="回形矩阵"/></names>
  <judging><testset name="tests"><time-limit>1000</time-limit><memory-limit>268435456</memory-limit><tests/></testset></judging>
</problem>
"#;

    create_zip(
        &zip_path,
        &[
            ("contest.xml", contest_xml.as_bytes()),
            ("problems/spiral-matrix/problem.xml", prob_xml.as_bytes()),
            (
                "problems/spiral-matrix/statement-sections/chinese/legend.tex",
                "输出回形矩阵。".as_bytes(),
            ),
        ],
    );

    let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
    assert_eq!(res.kind, PolygonImportKind::Contest);
    assert_eq!(res.contest_id.as_deref(), Some("contest-57383"));
    assert_eq!(res.group.as_deref(), Some("2026 选拔赛"));
    assert_eq!(res.problems.len(), 1);
    assert_eq!(res.problems[0].id, "spiral-matrix");
    assert_eq!(res.problems[0].label.as_deref(), Some("A"));
}

#[test]
fn polygon_contest_import_auto_grouping_modes() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();

    // Seed workspace.toml with an existing group and a comment to verify preservation.
    ws.write(
        "workspace.toml",
        b"# keep this comment\ngroups = [\"existing-group\"]\n",
    )
    .unwrap();

    let make_contest_zip = |name: &str, contest_title: &str, prob_slug: &str| {
        let zip_path = tmp.path().join(name);
        let contest_xml = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<contest>
  <names>
    <name language="chinese" value="{contest_title}"/>
  </names>
  <problems>
    <problem index="A" path="problems/{prob_slug}"/>
  </problems>
</contest>
"#
        );
        let prob_xml = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="{prob_slug}">
  <names><name language="chinese" value="题 {prob_slug}"/></names>
  <judging><testset name="tests"><time-limit>1000</time-limit><memory-limit>268435456</memory-limit><tests/></testset></judging>
</problem>
"#
        );
        create_zip(
            &zip_path,
            &[
                ("contest.xml", contest_xml.as_bytes()),
                (
                    &format!("problems/{prob_slug}/problem.xml"),
                    prob_xml.as_bytes(),
                ),
            ],
        );
        zip_path
    };

    // 1. Default auto-grouping collapses whitespace and registers in workspace.toml.
    let zip1 = make_contest_zip("c1.zip", "  2026   春季  热身赛  ", "p-auto");
    let res1 = import_polygon(
        &ws,
        &zip1,
        &PolygonImportOptions {
            target_id: Some("c-auto".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(res1.group.as_deref(), Some("2026 春季 热身赛"));
    assert_eq!(
        ws.load_problem("p-auto").unwrap().meta.group.as_deref(),
        Some("2026 春季 热身赛")
    );
    assert_eq!(
        ws.workspace_groups(),
        vec!["existing-group".to_owned(), "2026 春季 热身赛".to_owned()]
    );
    let ws_toml = std::fs::read_to_string(ws.resolve("workspace.toml").unwrap()).unwrap();
    assert!(
        ws_toml.contains("# keep this comment"),
        "workspace.toml comment should be preserved: {ws_toml}"
    );

    // 2. `no_auto_group: true` leaves problems ungrouped.
    let zip2 = make_contest_zip("c2.zip", "不自动分组比赛", "p-noauto");
    let res2 = import_polygon(
        &ws,
        &zip2,
        &PolygonImportOptions {
            target_id: Some("c-noauto".into()),
            no_auto_group: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(res2.group, None);
    assert_eq!(ws.load_problem("p-noauto").unwrap().meta.group, None);

    // 3. Explicit `group` overrides contest name (even if `no_auto_group` is set).
    let zip3 = make_contest_zip("c3.zip", "原比赛名", "p-explicit");
    let res3 = import_polygon(
        &ws,
        &zip3,
        &PolygonImportOptions {
            target_id: Some("c-explicit".into()),
            group: Some("  省赛候选  ".into()),
            no_auto_group: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(res3.group.as_deref(), Some("省赛候选"));
    assert_eq!(
        ws.load_problem("p-explicit").unwrap().meta.group.as_deref(),
        Some("省赛候选")
    );
    assert!(ws.workspace_groups().contains(&"省赛候选".to_owned()));

    // 4. Single-problem import supports explicit `group` and rejects invalid group names.
    let single_zip = tmp.path().join("single.zip");
    let single_entries = build_synthetic_polygon_problem_entries("single-grouped");
    let single_refs: Vec<(&str, &[u8])> = single_entries
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    create_zip(&single_zip, &single_refs);

    let bad_err = import_polygon(
        &ws,
        &single_zip,
        &PolygonImportOptions {
            group: Some("bad\nname".into()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(bad_err.code(), "invalid_group_name");
    assert!(ws.load_problem("single-grouped").is_err());

    let ok_single = import_polygon(
        &ws,
        &single_zip,
        &PolygonImportOptions {
            group: Some("单题分组".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(ok_single.group.as_deref(), Some("单题分组"));
    assert_eq!(
        ws.load_problem("single-grouped")
            .unwrap()
            .meta
            .group
            .as_deref(),
        Some("单题分组")
    );
    assert!(ws.workspace_groups().contains(&"单题分组".to_owned()));
}

#[test]
fn batch_export_oj_mixed_gates_cancellation_and_readonly() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();

    seed_verifiable_problem(&ws, "pkg-verified", false);
    seed_verifiable_problem(&ws, "pkg-unverified", false);

    // Pure publishing problem (no package files).
    ws.create_problem("pure-stmt", "纯题面").unwrap();
    ws.write(
        "problems/pure-stmt/statement.md",
        b"Just a statement.\n\n## Input\n\nx\n\n## Output\n\ny\n",
    )
    .unwrap();

    // Strictly verify only `pkg-verified`.
    let build_opts = BuildOptions {
        mode: BuildMode::Verify,
        cache_dir: Some(shared_test_cache_dir()),
        ..Default::default()
    };
    let build_res = build_package(&ws, "pkg-verified", &build_opts, None, None).unwrap();
    assert!(
        build_res.verified,
        "pkg-verified failed: {:?}",
        build_res.gates
    );

    // 1. Mixed batch: verified + duplicate + unverified + pure publishing + missing.
    let out_dir = tmp.path().join("batch-out");
    let events = Arc::new(Mutex::new(Vec::<BatchExportEvent>::new()));
    let events_cb = Arc::clone(&events);
    let slugs = vec![
        "pkg-verified".to_owned(),
        "pkg-verified".to_owned(), // duplicate should be deduplicated
        "pkg-unverified".to_owned(),
        "pure-stmt".to_owned(),
        "missing-prob".to_owned(),
    ];
    let opts = ExportOjOptions {
        format: OjFormat::Domjudge,
        output_path: out_dir.clone(),
        force: false,
        language: None,
        plugin_mounts: Vec::new(),
        font_options: None,
    };
    let report = export_oj_packages_batch(
        &ws,
        &slugs,
        &opts,
        None,
        Some(&move |ev| {
            events_cb.lock().unwrap().push(ev);
        }),
    )
    .unwrap();

    assert!(!report.ok, "missing-prob failed so ok should be false");
    assert!(!report.cancelled);
    assert_eq!(report.total, 4);
    assert_eq!(report.exported, 1);
    assert_eq!(report.skipped, 2);
    assert_eq!(report.failed, 1);
    assert_eq!(report.cancelled_count, 0);

    assert_eq!(report.items[0].problem_id, "pkg-verified");
    assert_eq!(report.items[0].status, BatchExportItemStatus::Exported);
    assert!(out_dir.join("pkg-verified.zip").is_file());
    let zip_entries = read_zip_entries(&out_dir.join("pkg-verified.zip"));
    assert!(zip_entries.contains_key("domjudge-problem.ini"));
    assert!(zip_entries.contains_key("problem.pdf"));

    assert_eq!(report.items[1].problem_id, "pkg-unverified");
    assert_eq!(report.items[1].status, BatchExportItemStatus::Skipped);
    assert_eq!(report.items[1].code.as_deref(), Some("not_verified"));

    assert_eq!(report.items[2].problem_id, "pure-stmt");
    assert_eq!(report.items[2].status, BatchExportItemStatus::Skipped);
    assert_eq!(report.items[2].code.as_deref(), Some("not_a_package"));

    assert_eq!(report.items[3].problem_id, "missing-prob");
    assert_eq!(report.items[3].status, BatchExportItemStatus::Failed);
    assert_eq!(report.items[3].code.as_deref(), Some("not_found"));

    // Verify event ordering & serde `kind` tag.
    let evs = events.lock().unwrap();
    assert!(matches!(
        evs.first(),
        Some(BatchExportEvent::ProblemStarted { index: 0, .. })
    ));
    assert!(matches!(
        evs.last(),
        Some(BatchExportEvent::AllFinished {
            exported: 1,
            skipped: 2,
            failed: 1,
            cancelled: 0,
            total: 4,
            ..
        })
    ));
    let ev_json = serde_json::to_string(evs.last().unwrap()).unwrap();
    assert!(ev_json.contains(r#""kind":"all_finished""#));

    // 2. Cancellation between problems via AtomicBool.
    let cancel_flag = Arc::new(AtomicBool::new(false));
    let cancel_trigger = Arc::clone(&cancel_flag);
    let cancel_out = tmp.path().join("batch-cancel");
    let cancel_report = export_oj_packages_batch(
        &ws,
        &[
            "pure-stmt".to_owned(),
            "pkg-verified".to_owned(),
            "pkg-unverified".to_owned(),
        ],
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: cancel_out,
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
        Some(cancel_flag),
        Some(&move |ev| {
            if matches!(ev, BatchExportEvent::ProblemFinished { index: 0, .. }) {
                cancel_trigger.store(true, Ordering::Relaxed);
            }
        }),
    )
    .unwrap();
    assert!(cancel_report.cancelled);
    assert!(!cancel_report.ok);
    assert_eq!(cancel_report.skipped, 1);
    assert_eq!(cancel_report.cancelled_count, 2);
    assert_eq!(
        cancel_report.items[1].status,
        BatchExportItemStatus::Cancelled
    );
    assert_eq!(
        cancel_report.items[2].status,
        BatchExportItemStatus::Cancelled
    );

    // 3. Read-only workspace is rejected upfront.
    let ro_ws = Workspace::open(ws.root(), true).unwrap();
    let ro_err = export_oj_packages_batch(&ro_ws, &["pkg-verified".to_owned()], &opts, None, None)
        .unwrap_err();
    assert_eq!(ro_err.code(), "read_only");
}

#[test]
fn polygon_import_interactive_multirun_and_subtasks() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = init_workspace(tmp.path().join("ws").as_path()).unwrap();
    let zip_path = tmp.path().join("poly-3c.zip");

    let problem_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="guess-num" url="https://polygon.codeforces.com/p/guess-num">
  <names>
    <name language="chinese" value="猜数交互"/>
  </names>
  <judging input-file="" output-file="" run-count="2">
    <testset name="tests">
      <time-limit>1000</time-limit>
      <memory-limit>268435456</memory-limit>
      <test-count>4</test-count>
      <input-path-pattern>tests/%02d</input-path-pattern>
      <answer-path-pattern>tests/%02d.a</answer-path-pattern>
      <tests>
        <test method="manual" sample="true" group="0"/>
        <test method="generated" cmd="gen_small 1" group="1"/>
        <test method="generated" cmd="gen_full 1" group="2"/>
        <test method="manual" group="2"/>
      </tests>
      <groups>
        <group name="0" feedback-policy="complete" points-policy="complete-group" points="0"/>
        <group name="1" feedback-policy="icpc" points-policy="complete-group" points="30"/>
        <group name="2" feedback-policy="points" points-policy="each-test" points="70">
          <dependencies>
            <dependency group="0"/>
            <dependency group="1"/>
          </dependencies>
        </group>
      </groups>
    </testset>
  </judging>
  <files>
    <executables>
      <executable><source path="files/gen_small.cpp" type="cpp.g++20"/></executable>
      <executable><source path="files/gen_full.cpp" type="cpp.g++20"/></executable>
    </executables>
  </files>
  <assets>
    <interactor>
      <source path="files/my_interactor.cpp" type="cpp.g++20"/>
    </interactor>
    <solutions>
      <solution tag="main"><source path="solutions/std.cpp" type="cpp.g++20"/></solution>
    </solutions>
  </assets>
</problem>"#;

    let files: Vec<(&str, &[u8])> = vec![
        ("problem.xml", problem_xml.as_bytes()),
        (
            "statement-sections/chinese/legend.tex",
            b"Guess the hidden number.",
        ),
        (
            "statement-sections/chinese/interaction.tex",
            b"Print your guess and flush.",
        ),
        ("tests/01", b"5\n"),
        ("tests/01.a", b"5\n"),
        ("tests/04", b"42\n"),
        ("files/gen_small.cpp", b"int main(){}\n"),
        ("files/gen_full.cpp", b"int main(){}\n"),
        ("files/my_interactor.cpp", b"// cpp interactor\n"),
        ("solutions/std.cpp", b"int main(){}\n"),
    ];
    create_zip(&zip_path, &files);

    let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
    assert_eq!(res.problems.len(), 1);
    let p = &res.problems[0];
    assert_eq!(p.id, "guess-num");
    assert!(p.has_interactor);
    assert_eq!(p.runs, Some(2));
    assert_eq!(p.subtasks_count, 2);

    let warn_codes: Vec<&str> = res.warnings.iter().map(|w| w.code.as_str()).collect();
    assert!(!warn_codes.contains(&"subtasks_preserved"));
    assert!(!warn_codes.contains(&"interactive_not_supported"));

    // Interactor is normalized to `interactor.cpp`.
    assert!(
        ws.resolve("problems/guess-num/interactor.cpp")
            .unwrap()
            .is_file()
    );

    let loaded = ws.load_problem("guess-num").unwrap();
    assert_eq!(loaded.meta.run_count(), 2);
    assert_eq!(loaded.meta.package.as_ref().unwrap().checker, None);
    assert_eq!(loaded.meta.subtask.len(), 2);
    assert_eq!(loaded.meta.subtask[0].id, "1");
    assert_eq!(loaded.meta.subtask[0].score, 30);
    assert_eq!(
        loaded.meta.subtask[0].scoring,
        xcpc_domain::SubtaskScoring::Min
    );
    assert!(loaded.meta.subtask[0].depends.is_empty());

    assert_eq!(loaded.meta.subtask[1].id, "2");
    assert_eq!(loaded.meta.subtask[1].score, 70);
    assert_eq!(
        loaded.meta.subtask[1].scoring,
        xcpc_domain::SubtaskScoring::Sum
    );
    // Dropped sample-only group "0" should be pruned from depends; "1" remains.
    assert_eq!(loaded.meta.subtask[1].depends, vec!["1".to_owned()]);

    assert_eq!(loaded.meta.test.len(), 3);
    assert_eq!(loaded.meta.test[0].subtask.as_deref(), Some("1"));
    assert_eq!(loaded.meta.test[1].subtask.as_deref(), Some("2"));
    assert_eq!(loaded.meta.test[2].subtask.as_deref(), Some("2"));
}

#[test]
fn export_hydro_and_domjudge_interactive_subtasks_and_runs_warnings() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = init_workspace(tmp.path().join("ws").as_path()).unwrap();
    let slug = "inter-oi";

    // Build an interactive + multi-run (runs=2) + OI subtasks problem.
    let mut solutions = BTreeMap::new();
    solutions.insert(
        "std".to_owned(),
        SolutionSpec {
            main: Some(true),
            expect: Some(ExpectVerdict::Single("AC".to_owned())),
            tags: None,
            score: None,
            subtasks: BTreeMap::new(),
        },
    );
    let meta = ProblemMeta {
        title: "Interactive Subtasks".to_owned(),
        limits: Limits {
            time: Some("1s".into()),
            memory: Some("256MB".into()),
            ..Default::default()
        },
        package: Some(PackageConfig {
            checker: None,
            runs: Some(2),
        }),
        subtask: vec![
            xcpc_domain::SubtaskSpec {
                id: "1".to_owned(),
                score: 30,
                depends: vec![],
                scoring: xcpc_domain::SubtaskScoring::Min,
            },
            xcpc_domain::SubtaskSpec {
                id: "2".to_owned(),
                score: 70,
                depends: vec!["1".to_owned()],
                scoring: xcpc_domain::SubtaskScoring::Sum,
            },
        ],
        test: vec![
            TestSpec {
                file: Some("tests/01.in".into()),
                subtask: Some("1".into()),
                ..Default::default()
            },
            TestSpec {
                file: Some("tests/02.in".into()),
                subtask: Some("2".into()),
                ..Default::default()
            },
        ],
        solutions,
        ..Default::default()
    };
    ws.save_problem_meta(slug, &meta).unwrap();
    ws.write(
        &format!("problems/{slug}/statement.zh.md"),
        "交互题测试。\n\n## 交互方式\n\n读入一个数并输出它。\n\n## 子任务\n\n子任务 1 30 分，子任务 2 70 分。\n"
            .as_bytes(),
    )
    .unwrap();
    ws.write(&format!("problems/{slug}/tests/01.in"), b"7\n")
        .unwrap();
    ws.write(&format!("problems/{slug}/tests/02.in"), b"42\n")
        .unwrap();
    ws.write(
        &format!("problems/{slug}/validator.cpp"),
        br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 100, "x");
    inf.readEoln();
    inf.readEof();
    return 0;
}
"#,
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/tests/validator/valid/01.in"),
        b"5\n",
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/tests/validator/invalid/01.in"),
        b"999\n",
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/interactor.cpp"),
        br#"#include "testlib.h"
#include <iostream>
int main(int argc, char* argv[]) {
    registerInteraction(argc, argv);
    int x = inf.readInt();
    std::cout << x << std::endl;
    int y = ouf.readInt();
    if (y != x) quitf(_wa, "expected %d, got %d", x, y);
    tout << x << "\n";
    quitf(_ok, "ok");
}
"#,
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/solutions/std.cpp"),
        br#"#include <iostream>
int main() {
    int x;
    if (std::cin >> x) std::cout << x << std::endl;
    return 0;
}
"#,
    )
    .unwrap();

    let build_res = xcpc_judge::build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(build_res.verified, "gates={:?}", build_res.gates);

    // 1. Hydro export: interactive + subtasks + runs warning (no checker warning).
    let hydro_zip = tmp.path().join("inter-oi-hydro.zip");
    let hydro_res = export_oj_package(
        &ws,
        &ExportTarget::Problem(slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: hydro_zip.clone(),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    let hydro_warns: Vec<&str> = hydro_res.warnings.iter().map(|w| w.code.as_str()).collect();
    assert!(
        hydro_warns.contains(&"hydro_multi_run_unsupported"),
        "{hydro_warns:?}"
    );
    assert!(!hydro_warns.contains(&"hydro_interactive_checker_ignored"));

    let hydro_entries = read_zip_entries(&hydro_zip);
    assert!(hydro_entries.contains_key("testdata/interactor.cpp"));
    assert!(hydro_entries.contains_key("testdata/testlib.h"));
    let cfg = String::from_utf8(hydro_entries["testdata/config.yaml"].0.clone()).unwrap();
    assert!(cfg.contains("type: interactive\n"), "{cfg}");
    assert!(cfg.contains("interactor: interactor.cpp\n"), "{cfg}");
    assert!(cfg.contains("subtasks:\n"), "{cfg}");
    assert!(cfg.contains("  - score: 30\n    type: min\n"), "{cfg}");
    assert!(
        cfg.contains("  - score: 70\n    type: sum\n    if:\n      - 1\n"),
        "{cfg}"
    );
    assert!(
        cfg.contains("input: 01.in\n        output: 01.out\n"),
        "{cfg}"
    );
    assert!(
        cfg.contains("input: 02.in\n        output: 02.out\n"),
        "{cfg}"
    );

    // 2. DOMjudge export: also add a standalone checker.cpp to verify explicit checker warning.
    ws.write(
        &format!("problems/{slug}/checker.cpp"),
        b"// dummy standalone checker\n",
    )
    .unwrap();
    let dj_zip = tmp.path().join("inter-oi-dj.zip");
    let dj_res = export_oj_package(
        &ws,
        &ExportTarget::Problem(slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: dj_zip.clone(),
            force: true,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    let dj_warns: Vec<&str> = dj_res.warnings.iter().map(|w| w.code.as_str()).collect();
    assert!(
        dj_warns.contains(&"domjudge_interactive_checker_ignored"),
        "{dj_warns:?}"
    );
    assert!(
        dj_warns.contains(&"domjudge_multi_run_unsupported"),
        "{dj_warns:?}"
    );
    assert!(
        dj_warns.contains(&"domjudge_subtasks_flattened"),
        "{dj_warns:?}"
    );

    let dj_entries = read_zip_entries(&dj_zip);
    let prob_yaml = String::from_utf8(dj_entries["problem.yaml"].0.clone()).unwrap();
    assert!(
        prob_yaml.contains("validation: custom interactive\n"),
        "{prob_yaml}"
    );
    assert!(dj_entries.contains_key("output_validators/interactor/interactor.cpp"));
    assert!(dj_entries.contains_key("output_validators/interactor/testlib.h"));
    assert!(dj_entries.contains_key("output_validators/interactor/build"));
    let run_sh =
        String::from_utf8(dj_entries["output_validators/interactor/run"].0.clone()).unwrap();
    assert!(run_sh.contains("exit 42"), "{run_sh}");
    assert!(run_sh.contains("exit 43"), "{run_sh}");
    assert!(run_sh.contains("-eq 4"), "{run_sh}");
    assert!(run_sh.contains("-eq 8"), "{run_sh}");
    assert!(dj_entries.contains_key("data/secret/01.in"));
    assert!(dj_entries.contains_key("data/secret/02.in"));
}

#[test]
fn export_hydro_and_domjudge_functional_grader_single_and_dual_process() {
    if xcpc_judge::detect_toolchain(None).active.is_none() {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path()).unwrap();

    // 1. Single-process functional grader with sample_grader.cpp -> Hydro + DOMjudge.
    let slug = "func-single";
    let meta = ProblemMeta {
        title: "Functional Single".into(),
        ..Default::default()
    };
    ws.save_problem_meta(slug, &meta).unwrap();
    ws.write(
        &format!("problems/{slug}/statement.zh.md"),
        "函数式交互题。\n\n## 实现细节\n\n实现 `guess(int n)`。\n".as_bytes(),
    )
    .unwrap();
    xcpc_judge::init_package_with_options(
        &ws,
        slug,
        &xcpc_judge::InitPackageOptions {
            interactive: false,
            grader: true,
            sample_grader: true,
            runs: None,
            subtasks: false,
        },
    )
    .unwrap();

    let build_res = xcpc_judge::build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(build_res.verified, "gates={:?}", build_res.gates);

    let hydro_zip = tmp.path().join("func-single-hydro.zip");
    let hydro_res = export_oj_package(
        &ws,
        &ExportTarget::Problem(slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: hydro_zip.clone(),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    let hydro_warns: Vec<&str> = hydro_res.warnings.iter().map(|w| w.code.as_str()).collect();
    assert!(
        hydro_warns.contains(&"hydro_functional_grader_compile_hint"),
        "{hydro_warns:?}"
    );
    let hydro_entries = read_zip_entries(&hydro_zip);
    assert!(hydro_entries.contains_key("testdata/grader.cpp"));
    assert!(hydro_entries.contains_key("testdata/func_single.h"));
    assert!(hydro_entries.contains_key("additional_file/func_single.h"));
    assert!(hydro_entries.contains_key("additional_file/sample_grader.cpp"));
    let judge_hdr = String::from_utf8(hydro_entries["testdata/func_single.h"].0.clone()).unwrap();
    let contestant_hdr =
        String::from_utf8(hydro_entries["additional_file/func_single.h"].0.clone()).unwrap();
    assert!(
        judge_hdr.contains("#include \"grader.cpp\""),
        "testdata header should auto-include grader.cpp for HydroOJ: {judge_hdr}"
    );
    assert!(
        !contestant_hdr.contains("grader.cpp"),
        "additional_file header must remain clean for local debugging: {contestant_hdr}"
    );
    // Simulate HydroOJ's default single-file compilation (`g++ foo.cc -o foo`) in a dir
    // populated only with `user_extra_files` (`grader.cpp`, `func_single.h`).
    let tc = xcpc_judge::detect_toolchain(None).active.unwrap();
    let hydro_compile_dir = tmp.path().join("hydro-compile-single");
    std::fs::create_dir_all(&hydro_compile_dir).unwrap();
    std::fs::write(
        hydro_compile_dir.join("grader.cpp"),
        &hydro_entries["testdata/grader.cpp"].0,
    )
    .unwrap();
    std::fs::write(
        hydro_compile_dir.join("func_single.h"),
        &hydro_entries["testdata/func_single.h"].0,
    )
    .unwrap();
    std::fs::copy(
        ws.root().join(format!("problems/{slug}/solutions/std.cpp")),
        hydro_compile_dir.join("foo.cc"),
    )
    .unwrap();
    let compile_status = std::process::Command::new(&tc.path)
        .current_dir(&hydro_compile_dir)
        .args(["-O2", "-std=c++17", "foo.cc", "-o", "foo"])
        .output()
        .unwrap();
    assert!(
        compile_status.status.success(),
        "Hydro single-file compile failed: {}",
        String::from_utf8_lossy(&compile_status.stderr)
    );
    let cfg = String::from_utf8(hydro_entries["testdata/config.yaml"].0.clone()).unwrap();
    assert!(cfg.contains("type: default\n"), "{cfg}");
    assert!(
        cfg.contains("user_extra_files:\n  - grader.cpp\n  - func_single.h\n"),
        "{cfg}"
    );

    // DOMjudge export does not block packaging, emits `domjudge_functional_grader_unsupported`.
    let dj_zip = tmp.path().join("func-single-dj.zip");
    let dj_res = export_oj_package(
        &ws,
        &ExportTarget::Problem(slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: dj_zip.clone(),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    let dj_warns: Vec<&str> = dj_res.warnings.iter().map(|w| w.code.as_str()).collect();
    assert!(
        dj_warns.contains(&"domjudge_functional_grader_unsupported"),
        "{dj_warns:?}"
    );
    let dj_entries = read_zip_entries(&dj_zip);
    assert!(dj_entries.contains_key("data/secret/01.in"));

    // 2. Dual-process (`grader/grader.cpp` + `interactor.cpp`) -> Hydro preserves `type: interactive`.
    let dual_slug = "func-dual";
    let dual_meta = ProblemMeta {
        title: "Functional Dual".into(),
        ..Default::default()
    };
    ws.save_problem_meta(dual_slug, &dual_meta).unwrap();
    ws.write(
        &format!("problems/{dual_slug}/statement.zh.md"),
        "双进程函数式交互题。\n\n## 实现细节\n\n实现 `guess(int n)`。\n".as_bytes(),
    )
    .unwrap();
    xcpc_judge::init_package_with_options(
        &ws,
        dual_slug,
        &xcpc_judge::InitPackageOptions {
            interactive: true,
            grader: true,
            sample_grader: true,
            runs: None,
            subtasks: false,
        },
    )
    .unwrap();
    let dual_build = xcpc_judge::build_package(
        &ws,
        dual_slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(dual_build.verified, "gates={:?}", dual_build.gates);

    let dual_hydro_zip = tmp.path().join("func-dual-hydro.zip");
    let dual_hydro_res = export_oj_package(
        &ws,
        &ExportTarget::Problem(dual_slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: dual_hydro_zip.clone(),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    assert!(
        dual_hydro_res
            .warnings
            .iter()
            .any(|w| w.code == "hydro_functional_grader_compile_hint")
    );
    let dual_entries = read_zip_entries(&dual_hydro_zip);
    assert!(dual_entries.contains_key("testdata/interactor.cpp"));
    assert!(dual_entries.contains_key("testdata/testlib.h"));
    assert!(dual_entries.contains_key("testdata/grader.cpp"));
    assert!(dual_entries.contains_key("testdata/func_dual.h"));
    assert!(dual_entries.contains_key("additional_file/func_dual.h"));
    assert!(dual_entries.contains_key("additional_file/sample_grader.cpp"));
    let dual_judge_hdr = String::from_utf8(dual_entries["testdata/func_dual.h"].0.clone()).unwrap();
    let dual_contestant_hdr =
        String::from_utf8(dual_entries["additional_file/func_dual.h"].0.clone()).unwrap();
    assert!(dual_judge_hdr.contains("#include \"grader.cpp\""));
    assert!(!dual_contestant_hdr.contains("grader.cpp"));
    let hydro_dual_dir = tmp.path().join("hydro-compile-dual");
    std::fs::create_dir_all(&hydro_dual_dir).unwrap();
    std::fs::write(
        hydro_dual_dir.join("grader.cpp"),
        &dual_entries["testdata/grader.cpp"].0,
    )
    .unwrap();
    std::fs::write(
        hydro_dual_dir.join("func_dual.h"),
        &dual_entries["testdata/func_dual.h"].0,
    )
    .unwrap();
    std::fs::copy(
        ws.root()
            .join(format!("problems/{dual_slug}/solutions/std.cpp")),
        hydro_dual_dir.join("foo.cc"),
    )
    .unwrap();
    let dual_compile = std::process::Command::new(&tc.path)
        .current_dir(&hydro_dual_dir)
        .args(["-O2", "-std=c++17", "foo.cc", "-o", "foo"])
        .output()
        .unwrap();
    assert!(
        dual_compile.status.success(),
        "Hydro dual single-file compile failed: {}",
        String::from_utf8_lossy(&dual_compile.stderr)
    );
    let dual_cfg = String::from_utf8(dual_entries["testdata/config.yaml"].0.clone()).unwrap();
    assert!(dual_cfg.contains("type: interactive\n"), "{dual_cfg}");
    assert!(
        dual_cfg.contains("interactor: interactor.cpp\n"),
        "{dual_cfg}"
    );
    assert!(
        dual_cfg.contains("user_extra_files:\n  - grader.cpp\n  - func_dual.h\n"),
        "{dual_cfg}"
    );
}

#[test]
fn hydro_export_bundles_configured_attachments_and_enforces_safety() {
    if xcpc_judge::detect_toolchain(None).active.is_none() {
        eprintln!("skipping: no C++ compiler available");
        return;
    }
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();

    let slug = "hydro-att";
    let mut meta = ProblemMeta {
        title: "Hydro Attachments".to_owned(),
        ..Default::default()
    };
    meta.limits.time = Some("1s".to_owned());
    meta.limits.memory = Some("256MB".to_owned());
    ws.write(
        &format!("problems/{slug}/problem.toml"),
        toml::to_string_pretty(&meta).unwrap().as_bytes(),
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/statement.zh.md"),
        b"Given two integers $a, b$, output $a+b$.\n\n## \xE8\xBE\x93\xE5\x85\xA5\n\n$a, b$.\n\n## \xE8\xBE\x93\xE5\x87\xBA\n\n$a+b$.\n",
    )
    .unwrap();
    ws.write(&format!("problems/{slug}/samples/01.in"), b"1 2\n")
        .unwrap();
    ws.write(&format!("problems/{slug}/samples/01.ans"), b"3\n")
        .unwrap();
    xcpc_judge::init_package(&ws, slug).unwrap();

    // Strict verify BEFORE adding any attachments.
    let report = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(report.verified, "strict verify failed: {:#?}", report.gates);

    // Add contestant attachments AFTER strict verify — package must stay VerifiedFresh!
    ws.write(
        &format!("problems/{slug}/attachments/local_interactor.cpp"),
        b"// local interactor source\n",
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/tools/sample_helper.py"),
        b"print('helper')\n",
    )
    .unwrap();
    xcpc_judge::add_package_attachment(&ws, slug, "attachments/local_interactor.cpp", None)
        .unwrap();
    xcpc_judge::add_package_attachment(&ws, slug, "tools/sample_helper.py", Some("helper.py"))
        .unwrap();

    // Export Hydro ZIP WITHOUT --force (proves VerifiedFresh is preserved).
    let hydro_zip = tmp.path().join("hydro-att.zip");
    export_oj_package(
        &ws,
        &ExportTarget::Problem(slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: hydro_zip.clone(),
            force: false,
            language: Some(Language::Chinese),
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .expect("Hydro export with attachments should succeed without --force");

    let entries = read_zip_entries(&hydro_zip);
    assert!(entries.contains_key("additional_file/problem.pdf"));
    assert_eq!(
        entries
            .get("additional_file/local_interactor.cpp")
            .expect("default-named attachment")
            .0,
        b"// local interactor source\n"
    );
    assert_eq!(
        entries
            .get("additional_file/helper.py")
            .expect("custom-named attachment")
            .0,
        b"print('helper')\n"
    );

    // DOMjudge export remains unaffected (no additional_file/).
    let dj_zip = tmp.path().join("dj-att.zip");
    export_oj_package(
        &ws,
        &ExportTarget::Problem(slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: dj_zip.clone(),
            force: false,
            language: Some(Language::Chinese),
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    let dj_entries = read_zip_entries(&dj_zip);
    assert!(!dj_entries.keys().any(|k| k.starts_with("additional_file/")));

    // Helper to test invalid problem.toml attachment configs fail Hydro export cleanly.
    let base_toml = ws
        .read_text(&format!("problems/{slug}/problem.toml"))
        .unwrap();
    let base_without_att = base_toml.split("[[attachment]]").next().unwrap().to_owned();

    // 1. Collision with problem.pdf
    ws.write(
        &format!("problems/{slug}/problem.toml"),
        format!("{base_without_att}\n[[attachment]]\nfile = \"tools/sample_helper.py\"\nname = \"problem.pdf\"\n").as_bytes(),
    )
    .unwrap();
    let err = export_oj_package(
        &ws,
        &ExportTarget::Problem(slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: tmp.path().join("bad-pdf.zip"),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "invalid_format", "{err:?}");

    // 2. Duplicate target name
    ws.write(
        &format!("problems/{slug}/problem.toml"),
        format!("{base_without_att}\n[[attachment]]\nfile = \"attachments/local_interactor.cpp\"\nname = \"same.txt\"\n\n[[attachment]]\nfile = \"tools/sample_helper.py\"\nname = \"same.txt\"\n").as_bytes(),
    )
    .unwrap();
    let err = export_oj_package(
        &ws,
        &ExportTarget::Problem(slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: tmp.path().join("bad-dup.zip"),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "invalid_format", "{err:?}");

    // 3. Missing file
    ws.write(
        &format!("problems/{slug}/problem.toml"),
        format!("{base_without_att}\n[[attachment]]\nfile = \"attachments/does_not_exist.cpp\"\n")
            .as_bytes(),
    )
    .unwrap();
    let err = export_oj_package(
        &ws,
        &ExportTarget::Problem(slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: tmp.path().join("bad-missing.zip"),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "invalid_format", "{err:?}");

    // 4. Escaping path
    ws.write(
        &format!("problems/{slug}/problem.toml"),
        format!("{base_without_att}\n[[attachment]]\nfile = \"../escape.txt\"\n").as_bytes(),
    )
    .unwrap();
    let err = export_oj_package(
        &ws,
        &ExportTarget::Problem(slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: tmp.path().join("bad-escape.zip"),
            force: false,
            language: None,
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "invalid_format", "{err:?}");

    // 5. Symlink rejected
    #[cfg(unix)]
    {
        let outside = tmp.path().join("outside-secret.txt");
        std::fs::write(&outside, b"secret").unwrap();
        let link = ws
            .root()
            .join(format!("problems/{slug}/attachments/link.txt"));
        std::os::unix::fs::symlink(&outside, &link).unwrap();
        ws.write(
            &format!("problems/{slug}/problem.toml"),
            format!("{base_without_att}\n[[attachment]]\nfile = \"attachments/link.txt\"\n")
                .as_bytes(),
        )
        .unwrap();
        let err = export_oj_package(
            &ws,
            &ExportTarget::Problem(slug.to_owned()),
            &ExportOjOptions {
                format: OjFormat::Hydro,
                output_path: tmp.path().join("bad-symlink.zip"),
                force: false,
                language: None,
                plugin_mounts: Vec::new(),
                font_options: None,
            },
        )
        .unwrap_err();
        assert_eq!(err.code(), "path_escape", "{err:?}");
    }
}

#[test]
fn frozen_contest_end_to_end_isolation_after_live_deletion_and_build_wipe() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let slug = "frozen-iso";
    let contest_id = "icpc-frozen-e2e";

    // Seed workspace-root testlib.h with a unique marker comment.
    let frozen_testlib = format!(
        "// FROZEN_WORKSPACE_TESTLIB_MARKER\n{}",
        xcpc_judge::TESTLIB_H
    );
    ws.write("testlib.h", frozen_testlib.as_bytes()).unwrap();

    // Seed workspace preamble.typ.
    ws.write(
        "templates/preamble.typ",
        b"#let frozen_badge = \"FROZEN-PREAMBLE-OK\"\n",
    )
    .unwrap();

    // Seed a verifiable problem with custom checker, then add attachments, local Typst helper, and custom marker.
    seed_verifiable_problem(&ws, slug, true);
    let orig_toml = ws
        .read_text(&format!("problems/{slug}/problem.toml"))
        .unwrap();
    ws.write(
        &format!("problems/{slug}/problem.toml"),
        format!("{orig_toml}\n[[attachment]]\nfile = \"attachments/hint.txt\"\n").as_bytes(),
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/figures.typ"),
        b"#let helper_note() = [FROZEN_HELPER_OK]\n",
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/statement.md"),
        format!(
            "Read $a, b$ and output $a + b$.\n\n```typst\n#import \"/problems/{slug}/figures.typ\": helper_note\n#helper_note()\n```\n\n## Input\n\nTwo integers.\n\n## Output\n\nOne integer.\n"
        )
        .as_bytes(),
    )
    .unwrap();
    ws.write(
        &format!("problems/{slug}/attachments/hint.txt"),
        b"frozen-attachment-v1\n",
    )
    .unwrap();
    let orig_checker = ws
        .read_text(&format!("problems/{slug}/checker.cpp"))
        .unwrap();
    ws.write(
        &format!("problems/{slug}/checker.cpp"),
        format!("// FROZEN_CHECKER_MARKER\n{orig_checker}").as_bytes(),
    )
    .unwrap();

    ws.write(
        &format!("contests/{contest_id}/contest.toml"),
        format!(
            "name = \"Frozen E2E Contest\"\nlanguage = \"english\"\n\n[[problem]]\nid = \"{slug}\"\nlabel = \"A\"\n"
        )
        .as_bytes(),
    )
    .unwrap();

    // Verify package before freezing (strict freeze requires verified packages).
    let pre_build = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            contest: Some(contest_id.to_owned()),
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(
        pre_build.verified,
        "pre-freeze build failed: {:?}",
        pre_build.gates
    );

    // Freeze contest via publish::freeze_contest.
    let mut engine = xcpc_convert::publish::engine(&ws, &xcpc_engine::FontOptions::from_env());
    let freeze_outcome =
        xcpc_convert::publish::freeze_contest(&ws, &mut engine, contest_id).unwrap();
    assert!(
        freeze_outcome.report.ok && freeze_outcome.frozen,
        "freeze_contest failed: {:#?}",
        freeze_outcome.report.diagnostics
    );

    // Verify self-contained snapshot files exist (including workspace testlib.h and helper).
    assert!(
        ws.root()
            .join(format!("contests/{contest_id}/snapshot/testlib.h"))
            .is_file()
    );
    assert!(
        ws.root()
            .join(format!("contests/{contest_id}/snapshot/A/figures.typ"))
            .is_file()
    );
    assert!(
        ws.root()
            .join(format!("contests/{contest_id}/snapshot/A/checker.cpp"))
            .is_file()
    );
    assert!(
        ws.root()
            .join(format!(
                "contests/{contest_id}/snapshot/A/attachments/hint.txt"
            ))
            .is_file()
    );

    // Now delete live problem, break live preamble, mutate live testlib.h, and wipe build/.
    ws.delete_problem(slug).unwrap();
    ws.write("templates/preamble.typ", b"#let broken = (\n")
        .unwrap();
    ws.write("testlib.h", b"// MUTATED_LIVE_TESTLIB\n#error live leak\n")
        .unwrap();
    let build_root = ws.root().join("build");
    if build_root.exists() {
        std::fs::remove_dir_all(&build_root).unwrap();
    }

    // 1. Rebuild strictly for the frozen contest -> writes to build/contests/<id>/A/.
    let build_res = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            contest: Some(contest_id.to_owned()),
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(
        build_res.verified,
        "frozen contest rebuild failed: {:?}",
        build_res.gates
    );
    assert!(
        ws.root()
            .join(format!(
                "build/contests/{contest_id}/A/verified_report.json"
            ))
            .is_file()
    );

    // 2. publish::check on frozen contest renders cleanly without live problem or broken preamble.
    let (_compiled, _doc, check_report) = xcpc_convert::publish::check(
        &ws,
        &mut engine,
        &xcpc_convert::publish::Target::Contest(contest_id.to_owned()),
        xcpc_convert::publish::Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(
        check_report.ok,
        "frozen contest check failed: {:#?}",
        check_report.diagnostics
    );

    // 3. audit_contest succeeds against the frozen snapshot.
    let audit =
        xcpc_judge::audit_contest(&ws, contest_id, &xcpc_judge::AuditOptions::default()).unwrap();
    assert!(
        audit.problems.len() == 1 && audit.problems[0].problem_id == slug,
        "unexpected audit result: {audit:?}"
    );

    // 4. DOMjudge and Hydro exports succeed as verified, using frozen checker/testlib/attachments.
    let dj_out = tmp.path().join("frozen-dj");
    let dj_res = export_oj_package(
        &ws,
        &ExportTarget::Contest(contest_id.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: dj_out.clone(),
            force: false,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    assert_eq!(dj_res.artifacts.len(), 1);
    assert!(dj_res.artifacts[0].verified && !dj_res.artifacts[0].forced);
    let dj_entries = read_zip_entries(Path::new(&dj_res.artifacts[0].zip_path));
    let dj_testlib = String::from_utf8_lossy(&dj_entries["output_validators/checker/testlib.h"].0);
    assert!(dj_testlib.contains("FROZEN_WORKSPACE_TESTLIB_MARKER"));
    assert!(!dj_testlib.contains("MUTATED_LIVE_TESTLIB"));
    let dj_checker =
        String::from_utf8_lossy(&dj_entries["output_validators/checker/checker.cpp"].0);
    assert!(dj_checker.contains("FROZEN_CHECKER_MARKER"));

    let hydro_out = tmp.path().join("frozen-hydro");
    let hydro_res = export_oj_package(
        &ws,
        &ExportTarget::Contest(contest_id.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Hydro,
            output_path: hydro_out.clone(),
            force: false,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    assert_eq!(hydro_res.artifacts.len(), 1);
    assert!(hydro_res.artifacts[0].verified && !hydro_res.artifacts[0].forced);
    let hydro_entries = read_zip_entries(Path::new(&hydro_res.artifacts[0].zip_path));
    assert_eq!(
        hydro_entries["additional_file/hint.txt"].0,
        b"frozen-attachment-v1\n"
    );

    // 5. XCPC export produces non-empty manifest.problems from snapshot and imports cleanly.
    let xcpc_zip = tmp.path().join("frozen.xcpc.zip");
    let xcpc_res = xcpc_packages::export_xcpc_package(
        &ws,
        &ExportTarget::Contest(contest_id.to_owned()),
        &xcpc_packages::ExportXcpcOptions {
            output_path: xcpc_zip.clone(),
        },
    )
    .unwrap();
    assert_eq!(xcpc_res.artifacts[0].problems_count, 1);

    let dst_ws = init_workspace(tmp.path().join("dst-ws")).unwrap();
    let imported = xcpc_packages::import_xcpc_package(
        &dst_ws,
        &xcpc_zip,
        &xcpc_packages::ImportXcpcOptions::default(),
    )
    .unwrap();
    let imported_ids: Vec<&str> = imported.problems.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(imported_ids, vec![slug]);
    assert!(
        dst_ws
            .root()
            .join(format!("problems/{slug}/checker.cpp"))
            .is_file()
    );
}

#[test]
fn legacy_frozen_snapshot_without_judge_files_emits_diagnostic_without_live_fallback() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let slug = "legacy-prob";
    let contest_id = "legacy-frozen";

    seed_verifiable_problem(&ws, slug, false);
    ws.write(
        &format!("contests/{contest_id}/contest.toml"),
        format!(
            "name = \"Legacy Contest\"\nlanguage = \"english\"\n\n[[problem]]\nid = \"{slug}\"\nlabel = \"A\"\n"
        )
        .as_bytes(),
    )
    .unwrap();

    // Freeze contest, then strip judge files from snapshot/A/ to simulate a legacy snapshot.
    ws.freeze_commit(contest_id, b"%PDF-1.7", None).unwrap();
    let snap_a = ws.root().join(format!("contests/{contest_id}/snapshot/A"));
    for rel in ["solutions", "tests", "generators"] {
        let p = snap_a.join(rel);
        if p.exists() {
            std::fs::remove_dir_all(p).unwrap();
        }
    }

    // 1. Freshness check reports Failed with a clear unfreeze/refreeze diagnostic (never falls back to live).
    let fresh = xcpc_judge::check_package_freshness_in(&ws, slug, Some(contest_id)).unwrap();
    match fresh {
        xcpc_judge::PackageFreshness::Failed { summary, .. } => {
            assert!(
                summary.contains("unfreeze") || summary.contains("解冻"),
                "expected unfreeze/refreeze hint in freshness summary, got: {summary}"
            );
        }
        other => panic!("expected PackageFreshness::Failed for legacy snapshot, got: {other:?}"),
    }

    // 2. build_package for the legacy frozen contest fails with the same clear diagnostic.
    let build_err = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            contest: Some(contest_id.to_owned()),
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap_err();
    let build_msg = build_err.to_string();
    assert!(
        build_msg.contains("unfreeze") || build_msg.contains("解冻"),
        "expected unfreeze/refreeze hint in build error, got: {build_msg}"
    );

    // 3. export_oj_package fails closed without falling back to live problems/<slug>/.
    let export_err = export_oj_package(
        &ws,
        &ExportTarget::Contest(contest_id.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: tmp.path().join("legacy-out"),
            force: true,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap_err();
    let export_msg = export_err.to_string();
    assert!(
        export_msg.contains("unfreeze") || export_msg.contains("解冻"),
        "expected unfreeze/refreeze hint in export error, got: {export_msg}"
    );
}

#[test]
fn contest_export_scopes_verification_to_contest_limit_overrides() {
    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let slug = "slow-override-prob";

    // Seed a verifiable problem, then make std.cpp burn ~40ms of CPU time:
    // passes default 1s limit (well under 50% margin), fails 10ms contest override!
    seed_verifiable_problem(&ws, slug, false);
    ws.write(
        &format!("problems/{slug}/solutions/std.cpp"),
        br#"#include <ctime>
#include <iostream>
int main() {
    clock_t start = std::clock();
    volatile long long sink = 0;
    while ((std::clock() - start) * 1000 / CLOCKS_PER_SEC < 40) {
        sink += 1;
    }
    long long a, b;
    if (std::cin >> a >> b) std::cout << (a + b + (sink & 0)) << '\n';
    return 0;
}
"#,
    )
    .unwrap();

    // 1. Default strict build passes (1000ms).
    let default_build = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(
        default_build.verified,
        "default build failed: {:?}",
        default_build.gates
    );

    // 2. Contest with 10ms override + contest without override.
    ws.write(
        "contests/tight-contest/contest.toml",
        format!(
            "name = \"Tight Contest\"\nlanguage = \"english\"\n\n[[problem]]\nid = \"{slug}\"\nlabel = \"A\"\n\n[problem.limits]\ntime = \"10ms\"\n"
        )
        .as_bytes(),
    )
    .unwrap();
    ws.write(
        "contests/normal-contest/contest.toml",
        format!(
            "name = \"Normal Contest\"\nlanguage = \"english\"\n\n[[problem]]\nid = \"{slug}\"\nlabel = \"A\"\n"
        )
        .as_bytes(),
    )
    .unwrap();

    // 3. Before any contest-scoped build, tight-contest export MUST fail closed for both formats.
    for fmt in [OjFormat::Domjudge, OjFormat::Hydro] {
        let err = export_oj_package(
            &ws,
            &ExportTarget::Contest("tight-contest".to_owned()),
            &ExportOjOptions {
                format: fmt,
                output_path: tmp.path().join(format!("tight-unbuilt-{fmt:?}")),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
                font_options: None,
            },
        )
        .unwrap_err();
        assert_eq!(
            err.code(),
            "not_verified",
            "expected not_verified for {fmt:?}: {err:?}"
        );
    }

    // 4. Scoped strict build for tight-contest fails (TLE at 10ms).
    let tight_build = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            contest: Some("tight-contest".to_owned()),
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(
        !tight_build.verified,
        "expected tight-contest 10ms build to fail verification"
    );

    // 5. After failed scoped build, export_oj_package still rejects both formats without --force.
    for fmt in [OjFormat::Domjudge, OjFormat::Hydro] {
        let err = export_oj_package(
            &ws,
            &ExportTarget::Contest("tight-contest".to_owned()),
            &ExportOjOptions {
                format: fmt,
                output_path: tmp.path().join(format!("tight-failed-{fmt:?}")),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
                font_options: None,
            },
        )
        .unwrap_err();
        assert_eq!(
            err.code(),
            "not_verified",
            "expected not_verified for {fmt:?}: {err:?}"
        );
    }

    // 6. With built testdata present in the contest scope (e.g., from an earlier looser build)
    //    and force = true, both formats export with forced = true and forced_unverified_export warning.
    let tight_tests = ws.root().join("build/contests/tight-contest/A/tests");
    let default_tests = ws.root().join(format!("build/problems/{slug}/tests"));
    std::fs::create_dir_all(&tight_tests).unwrap();
    for entry in std::fs::read_dir(&default_tests).unwrap() {
        let entry = entry.unwrap();
        std::fs::copy(entry.path(), tight_tests.join(entry.file_name())).unwrap();
    }
    for fmt in [OjFormat::Domjudge, OjFormat::Hydro] {
        let res = export_oj_package(
            &ws,
            &ExportTarget::Contest("tight-contest".to_owned()),
            &ExportOjOptions {
                format: fmt,
                output_path: tmp.path().join(format!("tight-forced-{fmt:?}")),
                force: true,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
                font_options: None,
            },
        )
        .unwrap();
        assert_eq!(res.artifacts.len(), 1);
        assert!(res.artifacts[0].forced);
        assert!(!res.artifacts[0].verified);
        assert!(
            res.warnings
                .iter()
                .any(|w| w.code == "forced_unverified_export"),
            "expected forced_unverified_export warning for {fmt:?}, got: {:?}",
            res.warnings
        );
    }

    // 7. Contest without limit override exports as verified after its own contest-scoped build.
    let normal_build = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            contest: Some("normal-contest".to_owned()),
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(
        normal_build.verified,
        "normal-contest build failed: {:?}",
        normal_build.gates
    );
    let normal_res = export_oj_package(
        &ws,
        &ExportTarget::Contest("normal-contest".to_owned()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: tmp.path().join("normal-out"),
            force: false,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    assert_eq!(normal_res.artifacts.len(), 1);
    assert!(normal_res.artifacts[0].verified);
    assert!(!normal_res.artifacts[0].forced);
}

#[test]
fn contest_build_freeze_audit_release_check_export_without_post_freeze_rebuild() {
    use xcpc_convert::publish::{self, Kind, Target};
    use xcpc_domain::{AuditFailOn, CheckStage};
    use xcpc_engine::FontOptions;
    use xcpc_judge::{AuditOptions, VerificationStatus, audit_contest};

    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();

    // Seed two verifiable problems with full release-readiness metadata
    // (statement, editorial, validator self-tests, independent AC, wrong WA).
    for slug in ["plain-prob", "override-prob"] {
        seed_verifiable_problem(&ws, slug, false);
        ws.write(
            &format!("problems/{slug}/editorial.md"),
            b"## Editorial\n\nSum the two integers.\n",
        )
        .unwrap();
        ws.write(
            &format!("problems/{slug}/solutions/alt_ac.cpp"),
            b"#include <iostream>\nint main(){long long a,b;if(std::cin>>a>>b)std::cout<<(a+b)<<\"\\n\";}\n",
        )
        .unwrap();
        let mut toml =
            std::fs::read_to_string(ws.root().join(format!("problems/{slug}/problem.toml")))
                .unwrap();
        toml.push_str("\n[solutions.alt_ac]\nexpect = \"AC\"\n");
        ws.write(&format!("problems/{slug}/problem.toml"), toml.as_bytes())
            .unwrap();
    }

    let cid = "unified-round";
    ws.write(
        &format!("contests/{cid}/contest.toml"),
        br#"name = "Unified Contest"
language = "english"

[[problem]]
label = "A"
id = "plain-prob"

[[problem]]
label = "B"
id = "override-prob"
title = "Overridden Contest Title B"

[problem.limits]
time = "2s"
memory = "512MB"
"#,
    )
    .unwrap();

    let cache = shared_test_cache_dir();
    for slug in ["plain-prob", "override-prob"] {
        let rep = build_package(
            &ws,
            slug,
            &BuildOptions {
                mode: BuildMode::Verify,
                contest: Some(cid.to_owned()),
                cache_dir: Some(cache.clone()),
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap();
        assert!(
            rep.verified,
            "pre-freeze build failed for {slug}: {:?}",
            rep.gates
        );
    }

    // Both unfrozen contest builds must live under `build/contests/<cid>/<label>/`,
    // with no standalone `build/problems/` artifacts created.
    assert!(
        ws.root()
            .join(format!("build/contests/{cid}/A/verified_report.json"))
            .is_file()
    );
    assert!(
        ws.root()
            .join(format!("build/contests/{cid}/B/verified_report.json"))
            .is_file()
    );
    assert!(!ws.root().join("build/problems").exists());

    // Freeze the contest (with CheckStage::Release) — must succeed without rebuilding.
    let mut engine = publish::engine(&ws, &FontOptions::from_env());
    let freeze_res =
        publish::freeze_contest_with_stage(&ws, &mut engine, cid, CheckStage::Release).unwrap();
    assert!(
        freeze_res.frozen,
        "freeze should succeed with pre-freeze contest-scoped builds: {:#?}",
        freeze_res.report.diagnostics
    );

    // Zero post-freeze rebuilds: audit_contest (fail_on: Error) must pass with both problems Fresh.
    let audit = audit_contest(
        &ws,
        cid,
        &AuditOptions {
            fail_on: AuditFailOn::Error,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        audit.policy_result.passed,
        "post-freeze audit failed: {:#?}",
        audit.policy_result.violations
    );
    assert_eq!(audit.problems.len(), 2);
    assert_eq!(
        audit.problems[0].verification_status,
        VerificationStatus::Fresh
    );
    assert_eq!(
        audit.problems[1].verification_status,
        VerificationStatus::Fresh
    );
    assert_eq!(audit.problems[1].time_limit_ms, Some(2000));

    // Zero post-freeze rebuilds: check --stage release must pass.
    let (_, _, release_check) = publish::check_with_stage(
        &ws,
        &mut engine,
        &Target::Contest(cid.to_owned()),
        Kind::Statements,
        None,
        None,
        CheckStage::Release,
    )
    .unwrap();
    assert!(
        release_check.ok,
        "post-freeze release check failed: {:#?}",
        release_check.diagnostics
    );

    // Zero post-freeze rebuilds: DOMjudge export (force = false) must succeed for both problems.
    let out_dir = tmp.path().join("domjudge-frozen");
    let export_res = export_oj_package(
        &ws,
        &ExportTarget::Contest(cid.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: out_dir.clone(),
            force: false,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    assert_eq!(export_res.artifacts.len(), 2);
    for art in &export_res.artifacts {
        assert!(art.verified, "artifact should be verified: {art:?}");
        assert!(!art.forced, "artifact should not be forced: {art:?}");
    }
    let b_entries = read_zip_entries(&out_dir.join("B-override-prob.zip"));
    let b_yaml = String::from_utf8(b_entries["problem.yaml"].0.clone()).unwrap();
    assert!(
        b_yaml.contains("name: Overridden Contest Title B\n"),
        "overridden title missing from exported problem.yaml:\n{b_yaml}"
    );
}

#[test]
fn package_error_human_message_includes_contest_flag_when_scoped() {
    use xcpc_packages::PackageError;

    let not_verified_contest = PackageError::NotVerified {
        slug: "prob-a".to_owned(),
        reason: "no strict verification report found".to_owned(),
        contest_id: Some("round-1".to_owned()),
    };
    let msg = not_verified_contest.human_message();
    assert!(
        msg.contains("xcpc package build prob-a --strict --contest round-1"),
        "expected --contest flag in NotVerified message: {msg}"
    );

    let not_verified_standalone = PackageError::NotVerified {
        slug: "prob-a".to_owned(),
        reason: "no strict verification report found".to_owned(),
        contest_id: None,
    };
    let msg = not_verified_standalone.human_message();
    assert!(msg.contains("xcpc package build prob-a"));
    assert!(!msg.contains("--contest"), "unexpected --contest: {msg}");

    let missing_contest = PackageError::MissingTestdata {
        slug: "prob-a".to_owned(),
        detail: "missing 001.in".to_owned(),
        contest_id: Some("round-1".to_owned()),
    };
    let msg = missing_contest.human_message();
    assert!(
        msg.contains("xcpc package build prob-a --strict --contest round-1"),
        "expected --contest flag in MissingTestdata message: {msg}"
    );

    let missing_standalone = PackageError::MissingTestdata {
        slug: "prob-a".to_owned(),
        detail: "missing 001.in".to_owned(),
        contest_id: None,
    };
    let msg = missing_standalone.human_message();
    assert!(msg.contains("xcpc package build prob-a"));
    assert!(!msg.contains("--contest"), "unexpected --contest: {msg}");
}

#[test]
fn xcpc_export_is_byte_deterministic_emits_provenance_and_imports_legacy_v1() {
    use sha2::{Digest, Sha256};
    use xcpc_packages::{
        ExportXcpcOptions, ImportXcpcOptions, XcpcPackageManifest, export_xcpc_package,
        import_xcpc_package,
    };

    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    seed_verifiable_problem(&ws, "det-p1", false);
    ws.compose_contest("det-c1", &["det-p1".into()], None)
        .unwrap();

    // 1. Export the same problem twice across a >1s boundary -> byte-identical archive.
    let p_zip1 = tmp.path().join("det-p1-a.zip");
    let p_zip2 = tmp.path().join("det-p1-b.zip");
    let res1 = export_xcpc_package(
        &ws,
        &ExportTarget::Problem("det-p1".into()),
        &ExportXcpcOptions {
            output_path: p_zip1.clone(),
        },
    )
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let res2 = export_xcpc_package(
        &ws,
        &ExportTarget::Problem("det-p1".into()),
        &ExportXcpcOptions {
            output_path: p_zip2.clone(),
        },
    )
    .unwrap();

    let bytes1 = std::fs::read(&p_zip1).unwrap();
    let bytes2 = std::fs::read(&p_zip2).unwrap();
    assert_eq!(bytes1, bytes2, "two XCPC exports must be byte-identical");
    assert_eq!(res1.artifacts[0].sha256, res2.artifacts[0].sha256);
    assert_eq!(
        res1.artifacts[0].content_sha256,
        res2.artifacts[0].content_sha256
    );
    assert_eq!(res1.exporter_version, env!("CARGO_PKG_VERSION"));
    let actual_sha = format!("{:x}", Sha256::digest(&bytes1));
    assert_eq!(res1.artifacts[0].sha256, actual_sha);
    assert_eq!(res1.artifacts[0].frozen, None);

    let entries = read_zip_entries(&p_zip1);
    let manifest_str = std::str::from_utf8(&entries["xcpc-package.toml"].0).unwrap();
    let manifest: XcpcPackageManifest = toml::from_str(manifest_str).unwrap();
    assert_eq!(manifest.exported_at, None);
    assert_eq!(manifest.exporter_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(manifest.content_sha256, res1.artifacts[0].content_sha256);
    assert!(manifest.content_sha256.is_some());
    assert_eq!(manifest.frozen, None);

    // 2. Contest export records `frozen = Some(false)` when unfrozen.
    let c_zip = tmp.path().join("det-c1.zip");
    let c_res = export_xcpc_package(
        &ws,
        &ExportTarget::Contest("det-c1".into()),
        &ExportXcpcOptions {
            output_path: c_zip.clone(),
        },
    )
    .unwrap();
    assert_eq!(c_res.artifacts[0].frozen, Some(false));
    let c_entries = read_zip_entries(&c_zip);
    let c_manifest_str = std::str::from_utf8(&c_entries["xcpc-package.toml"].0).unwrap();
    let c_manifest: XcpcPackageManifest = toml::from_str(c_manifest_str).unwrap();
    assert_eq!(c_manifest.frozen, Some(false));

    // 3. Legacy v1 archive (with exported_at and without frozen/content_sha256/source_commit) imports cleanly.
    let legacy_zip = tmp.path().join("legacy-v1.zip");
    let legacy_manifest = r#"format_version = 1
kind = "problem"
id = "legacy-p1"
title = "Legacy Problem"
exported_at = "2024-01-01T00:00:00Z"
exporter_version = "0.12.0"
"#;
    create_zip(
        &legacy_zip,
        &[
            ("xcpc-package.toml", legacy_manifest.as_bytes()),
            (
                "problem/problem.toml",
                b"title = \"Legacy Problem\"\n\n[limits]\ntime = \"1s\"\nmemory = \"256MB\"\n",
            ),
            (
                "problem/statement.md",
                b"## Description\n\nLegacy statement.\n",
            ),
        ],
    );
    let imported = import_xcpc_package(&ws, &legacy_zip, &ImportXcpcOptions::default()).unwrap();
    assert_eq!(imported.problems.len(), 1);
    assert_eq!(imported.problems[0].id, "legacy-p1");
    assert!(ws.load_problem("legacy-p1").is_ok());
}

#[test]
fn oj_export_unifies_template_resolution_and_emits_provenance() {
    use sha2::{Digest, Sha256};

    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let slug = "tpl-err-prob";
    seed_verifiable_problem(&ws, slug, false);

    let rep = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(rep.ok && rep.verified);

    // 1. Successful export populates sha256, package_hash, and exporter_version.
    let ok_zip = tmp.path().join("ok-dj.zip");
    let ok_res = export_oj_package(
        &ws,
        &ExportTarget::Problem(slug.to_owned()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: ok_zip.clone(),
            force: false,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
            font_options: Some(xcpc_engine::FontOptions::from_env()),
        },
    )
    .unwrap();
    assert_eq!(ok_res.exporter_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(ok_res.artifacts.len(), 1);
    let actual_sha = format!("{:x}", Sha256::digest(std::fs::read(&ok_zip).unwrap()));
    assert_eq!(ok_res.artifacts[0].sha256, actual_sha);
    assert_eq!(
        ok_res.artifacts[0].package_hash.as_deref(),
        Some(rep.package_hash.as_str())
    );

    // 2. Missing custom template on a contest returns pdf_compile_failed (no silent olymp-classic fallback).
    ws.compose_contest("missing-tpl-c", &[slug.to_owned()], None)
        .unwrap();
    let mut c_meta = ws.load_contest("missing-tpl-c").unwrap().meta;
    c_meta.language = Language::English;
    c_meta.template = Some("does-not-exist-tpl".into());
    ws.save_contest_meta("missing-tpl-c", &c_meta).unwrap();

    // Build contest scope so verification passes and we hit PDF compilation.
    let c_rep = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            contest: Some("missing-tpl-c".into()),
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(c_rep.ok && c_rep.verified);

    let err = export_oj_package(
        &ws,
        &ExportTarget::Contest("missing-tpl-c".into()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: tmp.path().join("missing-tpl-out"),
            force: false,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.code(), "pdf_compile_failed");
    assert!(
        err.to_string().contains("missing_template"),
        "expected missing_template detail, got: {err}"
    );

    // 3. Missing plugin template returns pdf_compile_failed with plugin_template_not_found.
    c_meta.template = Some("plugin:no-such-plugin/no-tpl".into());
    ws.save_contest_meta("missing-tpl-c", &c_meta).unwrap();
    let err_plug = export_oj_package(
        &ws,
        &ExportTarget::Contest("missing-tpl-c".into()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: tmp.path().join("missing-plug-out"),
            force: false,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap_err();
    assert_eq!(err_plug.code(), "pdf_compile_failed");
    assert!(
        err_plug.to_string().contains("PLUGIN_TEMPLATE_NOT_FOUND"),
        "expected PLUGIN_TEMPLATE_NOT_FOUND detail, got: {err_plug}"
    );
}

#[test]
fn frozen_oj_export_and_renamed_contest_import_with_root_template_and_image_assets() {
    use xcpc_convert::publish;
    use xcpc_packages::{
        ExportXcpcOptions, ImportXcpcOptions, export_xcpc_package, import_xcpc_package,
    };

    let tmp = TempDir::new().unwrap();
    let ws = init_workspace(tmp.path().join("ws")).unwrap();
    let slug = "snap-img-prob";
    seed_verifiable_problem(&ws, slug, false);

    // Multi-file template using root-relative `/templates/<name>/...` import.
    let base = xcpc_domain::preset_source("olymp-classic").unwrap();
    let mut tpl_files = BTreeMap::new();
    tpl_files.insert("core/base.typ".to_owned(), base.as_bytes().to_vec());
    let entry = b"#import \"/templates/oj-root-tpl/core/base.typ\": *\n";
    ws.eject_template_bundle("oj-root-tpl", entry, &tpl_files)
        .unwrap();

    // Seed a 1x1 PNG asset for book image option.
    let png_1x1: &[u8] = &[
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f,
        0x15, 0xc4, 0x89, 0x00, 0x00, 0x00, 0x0a, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0d, 0x0a, 0x2d, 0xb4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    ws.write("assets/contest-logo.png", png_1x1).unwrap();

    ws.compose_contest("orig", &[slug.to_owned()], None)
        .unwrap();
    let mut meta = ws.load_contest("orig").unwrap().meta;
    meta.language = Language::English;
    meta.template = Some("oj-root-tpl".into());
    meta.template_options
        .entry("oj-root-tpl".to_owned())
        .or_default()
        .insert(
            "logo".to_owned(),
            xcpc_domain::TemplateOptionValue::String("assets/contest-logo.png".into()),
        );
    ws.save_contest_meta("orig", &meta).unwrap();

    // Verify contest package before freezing (freeze requires verified packages).
    let b_rep = build_package(
        &ws,
        slug,
        &BuildOptions {
            mode: BuildMode::Verify,
            contest: Some("orig".into()),
            cache_dir: Some(shared_test_cache_dir()),
            ..Default::default()
        },
        None,
        None,
    )
    .unwrap();
    assert!(b_rep.ok && b_rep.verified);

    // Freeze contest and delete live template + live image asset.
    let mut engine = xcpc_engine::Engine::new(
        &xcpc_engine::FontOptions::from_env(),
        Some(ws.root().to_path_buf()),
    );
    let freeze = publish::freeze_contest(&ws, &mut engine, "orig").unwrap();
    assert!(freeze.frozen, "{:?}", freeze.report.diagnostics);

    std::fs::remove_file(ws.root().join("templates/oj-root-tpl.typ")).unwrap();
    std::fs::remove_dir_all(ws.root().join("templates/oj-root-tpl")).unwrap();
    std::fs::remove_file(ws.root().join("assets/contest-logo.png")).unwrap();

    // Export OJ package from frozen contest (Fix 3: remaps /templates/oj-root-tpl/).
    let oj_orig = export_oj_package(
        &ws,
        &ExportTarget::Contest("orig".into()),
        &ExportOjOptions {
            format: OjFormat::Domjudge,
            output_path: tmp.path().join("oj-orig"),
            force: false,
            language: Some(Language::English),
            plugin_mounts: Vec::new(),
            font_options: None,
        },
    )
    .unwrap();
    assert_eq!(oj_orig.artifacts.len(), 1);

    // Fix 4: Export frozen contest as XCPC, import with `--id copy`, delete `contests/orig/` ->
    // `copy` builds and exports OJ cleanly without referencing `contests/orig/`.
    let xcpc_zip = tmp.path().join("orig.xcpc.zip");
    let xcpc_res = export_xcpc_package(
        &ws,
        &ExportTarget::Contest("orig".into()),
        &ExportXcpcOptions {
            output_path: xcpc_zip.clone(),
        },
    )
    .unwrap();
    assert_eq!(xcpc_res.artifacts[0].frozen, Some(true));

    let ws2 = init_workspace(tmp.path().join("ws2")).unwrap();
    let imp = import_xcpc_package(
        &ws2,
        &xcpc_zip,
        &ImportXcpcOptions {
            target_id: Some("copy".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(imp.contest_id.as_deref(), Some("copy"));
    assert!(!ws2.root().join("contests/orig").exists());

    let mut engine2 = xcpc_engine::Engine::new(
        &xcpc_engine::FontOptions::from_env(),
        Some(ws2.root().to_path_buf()),
    );
    let (compiled_copy, _, rep_copy) = publish::check(
        &ws2,
        &mut engine2,
        &publish::Target::Contest("copy".into()),
        publish::Kind::Statements,
        None,
        None,
    )
    .unwrap();
    assert!(
        compiled_copy.is_some() && rep_copy.ok,
        "renamed frozen contest build failed: {:?}",
        rep_copy.diagnostics
    );

    // Legacy frozen archive with hardcoded `contests/orig/snapshot/assets/...` and `assets/shared.png`
    // rewrites `contests/orig/` to `contests/renamed/` while preserving `assets/shared.png`.
    let legacy_frozen_zip = tmp.path().join("legacy-frozen.zip");
    let legacy_manifest = r#"format_version = 1
kind = "contest"
id = "orig"
title = "Legacy Frozen"
exporter_version = "0.12.0"
problems = []
"#;
    create_zip(
        &legacy_frozen_zip,
        &[
            ("xcpc-package.toml", legacy_manifest.as_bytes()),
            (
                "contest/contest.toml",
                b"name = \"Legacy Frozen\"\nlanguage = \"english\"\nfrozen = true\n\n[template-options.olymp-classic]\nlogo = \"contests/orig/assets/local.png\"\nshared = \"assets/shared.png\"\n",
            ),
            (
                "contest/snapshot/template.toml",
                b"template = \"olymp-classic\"\n\n[options]\nlogo = \"contests/orig/snapshot/assets/logo.png\"\nshared = \"assets/shared.png\"\n",
            ),
        ],
    );
    let imp_legacy = import_xcpc_package(
        &ws2,
        &legacy_frozen_zip,
        &ImportXcpcOptions {
            target_id: Some("renamed".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(imp_legacy.contest_id.as_deref(), Some("renamed"));
    let renamed_contest_toml = ws2.read_text("contests/renamed/contest.toml").unwrap();
    assert!(renamed_contest_toml.contains("contests/renamed/assets/local.png"));
    assert!(renamed_contest_toml.contains("assets/shared.png"));
    let renamed_snap_toml = ws2
        .read_text("contests/renamed/snapshot/template.toml")
        .unwrap();
    assert!(renamed_snap_toml.contains("contests/renamed/snapshot/assets/logo.png"));
    assert!(renamed_snap_toml.contains("assets/shared.png"));
}

#[test]
fn failed_xcpc_and_polygon_contest_imports_leave_zero_orphans_and_retry_cleanly() {
    use xcpc_packages::{
        ExportXcpcOptions, ImportXcpcOptions, export_xcpc_package, import_xcpc_package,
    };

    let tmp = TempDir::new().unwrap();
    let src_ws = init_workspace(tmp.path().join("src")).unwrap();
    seed_verifiable_problem(&src_ws, "tx-p1", false);
    seed_verifiable_problem(&src_ws, "tx-p2", false);
    src_ws
        .compose_contest("tx-round", &["tx-p1".into(), "tx-p2".into()], None)
        .unwrap();

    let xcpc_zip = tmp.path().join("tx-round.xcpc.zip");
    export_xcpc_package(
        &src_ws,
        &ExportTarget::Contest("tx-round".into()),
        &ExportXcpcOptions {
            output_path: xcpc_zip.clone(),
        },
    )
    .unwrap();

    // Target workspace already has contest `tx-round` (causing a conflict at contest commit).
    let dst_ws = init_workspace(tmp.path().join("dst")).unwrap();
    dst_ws.create_problem("blocker", "Blocker").unwrap();
    dst_ws
        .compose_contest("tx-round", &["blocker".into()], None)
        .unwrap();

    let err = import_xcpc_package(&dst_ws, &xcpc_zip, &ImportXcpcOptions::default()).unwrap_err();
    assert_eq!(err.code(), "target_exists");
    assert!(!dst_ws.root().join("problems/tx-p1").exists());
    assert!(!dst_ws.root().join("problems/tx-p2").exists());

    // Retrying with a free contest ID succeeds cleanly.
    let ok = import_xcpc_package(
        &dst_ws,
        &xcpc_zip,
        &ImportXcpcOptions {
            target_id: Some("tx-round-2".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(ok.contest_id.as_deref(), Some("tx-round-2"));
    assert!(dst_ws.load_problem("tx-p1").is_ok());
    assert!(dst_ws.load_problem("tx-p2").is_ok());

    // Polygon contest import whose contest ID collides must also leave zero orphan problems.
    let poly_zip = tmp.path().join("poly-contest.zip");
    let p_entries = build_synthetic_polygon_problem_entries("poly-tx-a");
    let mut zip_entries: Vec<(String, Vec<u8>)> = vec![(
        "contest.xml".to_owned(),
        br#"<?xml version="1.0" encoding="utf-8"?>
<contest url="https://polygon.codeforces.com/c/1">
  <names><name language="english" value="Poly Round"/></names>
  <problems>
    <problem index="A" url="https://polygon.codeforces.com/p/demo/poly-tx-a"/>
  </problems>
</contest>"#
            .to_vec(),
    )];
    for (k, v) in p_entries {
        zip_entries.push((format!("problems/A/{k}"), v));
    }
    let refs: Vec<(&str, &[u8])> = zip_entries
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_slice()))
        .collect();
    create_zip(&poly_zip, &refs);

    let poly_err = import_polygon(
        &dst_ws,
        &poly_zip,
        &PolygonImportOptions {
            target_id: Some("tx-round".into()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(poly_err.code(), "target_exists");
    assert!(
        !dst_ws.root().join("problems/poly-tx-a").exists(),
        "failed polygon contest import must not leave orphan problems"
    );

    let poly_ok = import_polygon(
        &dst_ws,
        &poly_zip,
        &PolygonImportOptions {
            target_id: Some("poly-round-free".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(poly_ok.kind, PolygonImportKind::Contest);
    assert_eq!(poly_ok.contest_id.as_deref(), Some("poly-round-free"));
    assert!(dst_ws.load_problem("poly-tx-a").is_ok());
}
