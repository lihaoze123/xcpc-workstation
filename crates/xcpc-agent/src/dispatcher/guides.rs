//! Built-in MCP server instructions and on-demand guide resources (`xcpc://guides/*`).

use serde_json::{Value, json};

/// Concise, high-density server instructions sent in `initialize.result.instructions`.
pub const MCP_INSTRUCTIONS: &str = "\
Manages, authors, judges, and typesets XCPC problems, contests, TRDs, and training records in a local XCPC Workstation workspace.

## Core Workspace Conventions
- Problems live in `problems/<id>/` (`problem.toml`, `statement.md` or `statement.{zh,en}.md`, `samples/01.{in,ans}`, `editorial.md`, plus optional package files). Directory slug `<id>` is permanent. Never write training status into `problem.toml`.
- Contests live in `contests/<id>/contest.toml` using live problem references and metadata-only overrides. Frozen contests are strictly read-only; unfreezing requires human confirmation in the GUI or CLI and is never exposed over MCP.
- Algorithm snippets live in `snippets/<id>/` and TRDs in `trds/<id>/trd.toml`.

## Statement Rules (Critical — Avoid Common Mistakes)
1. NO H1 heading (`# Title`) in `statement*.md`: the title and limits table are rendered automatically from `problem.toml`. Start directly with the problem description, then use H2 (`##`) section headings (`## 输入格式`/`## Input`, `## 输出格式`/`## Output`, `## 交互方式`/`## Interaction`, `## 实现细节`/`## Implementation Details`, `## 子任务`/`## Subtasks`, `## 提示`/`## Note`).
2. NO inline sample code blocks in `statement*.md`: always put sample inputs/outputs in `samples/01.in`, `samples/01.ans`, `samples/02.in`, `samples/02.ans`, ...; the template renders the formatted sample table automatically. Only write `## 样例` / `## Examples` if you want to reposition the sample table (with prose notes after it).

## Canonical Problem & Package Authoring Order
1. Call `write_problem` FIRST to create `problems/<id>/problem.toml`, `statement.md`, and `samples/01.{in,ans}`.
2. Call `init_package` SECOND to scaffold `validator.cpp`, `generators/`, `solutions/std.cpp` and append `[[test]]` / `[solutions.std]` to `problem.toml`. (`init_package` requires `problem.toml` to already exist.)
3. When updating `problem.toml` later via `write_problem`, read it first (`get_problem` / `inspect_package`) so you do not overwrite `[[test]]`, `[solutions.*]`, or `[[subtask]]`.
4. Iterate with `build_package(mode: \"debug\")` and `stress_package`, finish with `build_package(mode: \"verify\")`, and visually inspect rendered PDFs with `compile_and_diagnose` + `render_page_png`.

## Detailed Guides (MCP Resources)
Read these via `resources/read` when you need full schemas or workflows:
- `xcpc://guides/statement-format` — Markdown statement structure, recognized headings, math, images, samples, editorial
- `xcpc://guides/problem-toml` — Complete `problem.toml` schema (limits, sources, template-options, package, subtasks, tests, solutions)
- `xcpc://guides/package-workflow` — End-to-end local judge, interactive/grader/subtasks, stress testing, and strict verify gates
- `xcpc://guides/contest-and-templates` — Contest composition, overrides, templates, audit, freezing, and OJ package export
- `xcpc://guides/training-and-vp` — Post-contest VP review, practice queue & OJ binding, weakness diagnosis, problem sheets, 5-level self-rated difficulty, and knowledge crystallization";

struct GuideResource {
    uri: &'static str,
    name: &'static str,
    title: &'static str,
    description: &'static str,
    content: &'static str,
}

const GUIDES: &[GuideResource] = &[
    GuideResource {
        uri: "xcpc://guides/statement-format",
        name: "statement-format",
        title: "Statement & Editorial Markdown Format",
        description: "How to write statement.md / statement.{zh,en}.md and editorial.md: headings, samples/, math, images, interactive/grader/subtasks sections, and common pitfalls.",
        content: GUIDE_STATEMENT_FORMAT,
    },
    GuideResource {
        uri: "xcpc://guides/problem-toml",
        name: "problem-toml",
        title: "problem.toml Schema Reference",
        description: "Complete schema for problems/<id>/problem.toml: metadata, [limits], [[source]], [template-options], [package], [[subtask]], [[test]], and [solutions.*].",
        content: GUIDE_PROBLEM_TOML,
    },
    GuideResource {
        uri: "xcpc://guides/package-workflow",
        name: "package-workflow",
        title: "Problem Authoring & Local Judge Workflow",
        description: "Canonical tool order (write_problem -> init_package -> debug/stress -> verify -> compile/render), interactive/grader/subtask rules, and strict verification gates.",
        content: GUIDE_PACKAGE_WORKFLOW,
    },
    GuideResource {
        uri: "xcpc://guides/contest-and-templates",
        name: "contest-and-templates",
        title: "Contests, Templates & Publishing Guide",
        description: "Composing contests with live references, metadata overrides, template options, contest audit, freezing/archiving, and DOMjudge/Hydro export.",
        content: GUIDE_CONTEST_AND_TEMPLATES,
    },
    GuideResource {
        uri: "xcpc://guides/training-and-vp",
        name: "training-and-vp",
        title: "Training, Practice Queue & Post-Contest VP Review Guide",
        description: "Post-contest VP review, practice queue & OJ binding, weakness diagnosis, incremental problem sheets, 5-level self-rated difficulty, and snippet/note crystallization.",
        content: GUIDE_TRAINING_AND_VP,
    },
];

/// Return the MCP `resources/list` payload array.
pub fn list_resources() -> Value {
    Value::Array(
        GUIDES
            .iter()
            .map(|g| {
                json!({
                    "uri": g.uri,
                    "name": g.name,
                    "title": g.title,
                    "description": g.description,
                    "mimeType": "text/markdown",
                })
            })
            .collect(),
    )
}

/// Look up one resource by URI and return the MCP `resources/read` `contents` entry.
pub fn read_resource(uri: &str) -> Option<Value> {
    let g = GUIDES.iter().find(|g| g.uri == uri)?;
    Some(json!({
        "contents": [{
            "uri": g.uri,
            "mimeType": "text/markdown",
            "text": g.content,
        }]
    }))
}

/// Look up one guide's raw markdown text by full URI (`xcpc://guides/<name>`) or short name (`<name>`).
pub fn read_guide_text(uri_or_name: &str) -> Option<&'static str> {
    GUIDES
        .iter()
        .find(|g| g.uri == uri_or_name || g.name == uri_or_name)
        .map(|g| g.content)
}

const GUIDE_STATEMENT_FORMAT: &str = r#"# Statement & Editorial Markdown Format

## File Naming
- Monolingual: `problems/<id>/statement.md`
- Bilingual: `problems/<id>/statement.zh.md` and `problems/<id>/statement.en.md`
- Editorial: `problems/<id>/editorial.md` (typeset into the A4 editorial book)

## Golden Rules (Do Not Violate)
1. **Never write an H1 heading (`# Title`) in `statement*.md`.**
   The problem title and limits table are rendered automatically from `problem.toml`. Writing `# Title` duplicates the title in the PDF and triggers the `statement_h1_heading` lint warning.
2. **Never write sample inputs/outputs as Markdown code blocks in `statement*.md`.**
   Put all samples in `samples/01.in`, `samples/01.ans`, `samples/02.in`, `samples/02.ans`, ... (zero-padded contiguous numbering from `01`, ending with a trailing newline, LF only). The template automatically renders them as a formatted sample table. Writing `### 样例输入` / code blocks under `## 样例` triggers the `statement_inline_samples` lint warning.
3. **Start the problem description directly at the top** (before the first `##` heading). You do not need `## 题目描述` / `## Description` (if present, that heading is stripped). If you have a story/background section, you may place `## 题目背景` before the description or just include it in the opening paragraphs.

## Recognized H2 (`##`) Section Headings
Trailing colons (`:` / `：`) are ignored; English is case-insensitive. Recognized headings map to the active template's localized section keywords; unrecognized `##` headings are kept as custom sections.

| Role | Chinese | English |
| :--- | :--- | :--- |
| Background | `## 背景`, `## 题目背景` | `## Background` |
| Input | `## 输入`, `## 输入格式` | `## Input` |
| Output | `## 输出`, `## 输出格式` | `## Output` |
| Interaction | `## 交互`, `## 交互协议`, `## 交互方式` | `## Interaction` |
| Functional Grader | `## 实现细节`, `## 函数接口` | `## Implementation Details` |
| Samples placement | `## 样例` | `## Examples`, `## Samples` |
| Sample explanation | `## 样例解释`, `## 样例说明` | `## Explanation` |
| Constraints | `## 约束`, `## 数据范围`, `## 数据范围与约定` | `## Constraints` |
| Subtasks (OI) | `## 子任务` | `## Subtasks` |
| Scoring | `## 评分` | `## Scoring` |
| Notes / Hints | `## 提示`, `## 说明`, `## 备注` | `## Note`, `## Notes`, `## Hint`, `## Hints` |

- **Sample table position**: By default, the sample table is inserted automatically after Input / Output / Interaction and before the next section. Only add `## 样例` / `## Examples` if you want to place the sample table at a custom position; any prose written under `## 样例` appears right after the rendered table.
- **H3+ (`###`)** renders as a bold paragraph lead-in.

## Minimal Valid Example
```markdown
给定 $T$ 个正整数 $n_1, n_2, \dots, n_T$，请你依次判断每个数是否为质数。

## 输入格式

第一行包含一个正整数 $T$（$1 \le T \le 10^5$）。

接下来 $T$ 行，第 $i$ 行包含一个正整数 $n_i$（$2 \le n_i \le 10^{18}$）。

## 输出格式

输出 $T$ 行，第 $i$ 行输出 `YES` 或 `NO`。

## 提示

对于第一个样例，$2, 7$ 为质数，$4$ 为合数。
```
With `samples/01.in` and `samples/01.ans` written alongside via `write_problem`.

## Math & Images
- Inline math: `$n \le 10^5$`; display math: `$$...$$` on its own lines.
- Local images only: `![](./assets/fig.png)` or `![](./assets/fig.png){width=60%}` (width `10%–100%`, centered block). External URLs and `..` paths escaping the problem directory are lint errors.

## Special Problem Types
- **Interactive (`interactor.cpp`)**: must include `## 交互方式` / `## Interaction` (protocol, query limit, flush requirement, adaptive vs non-adaptive).
- **Functional Grader (`grader/grader.cpp`)**: must include `## 实现细节` / `## Implementation Details` (header `#include`, function signatures, no `main()`).
- **OI Subtasks (`[[subtask]]`)**: must include `## 子任务` / `## Subtasks` matching `problem.toml` scores, constraints, and dependencies.
"#;

const GUIDE_PROBLEM_TOML: &str = r#"# problem.toml Schema Reference

`problems/<id>/problem.toml` is the metadata and package manifest for a problem.
Remember: `write_problem` replaces each listed file in full, so read `problem.toml` first before modifying an existing problem to preserve `[[test]]`, `[solutions.*]`, `[[subtask]]`, and unknown fields.

## Minimal New Problem
```toml
title = "Two Sum"
tags = ["implementation"]
# difficulty = 2        # optional: 1 very easy .. 5 very hard
# author = "Author"     # optional
# group = "Contest A"   # optional persistent group

[limits]
time = "1s"             # e.g. "500ms", "1s", "2.5s"
memory = "256MB"        # e.g. "256MB", "512MB"
input = ""              # empty = standard input
output = ""             # empty = standard output
```

## External Sources (Optional, for imported / OJ problems)
```toml
[[source]]
platform = "codeforces"
id = "1999A"
url = "https://codeforces.com/problemset/problem/1999/A"
difficulty = "800"      # platform-native difficulty, kept as a reference only
```

## Single-Problem Template Options (Optional)
```toml
[template-options.olymp-classic]
sample-layout = "wide"  # stacked layout for wide samples
```

## Local Judge Package Declarations
```toml
[package]
checker = "wcmp"        # built-in: wcmp (default), ncmp, fcmp, lcmp, rcmp4, rcmp6, rcmp9, yesno, nyesno
                        # (if checker.cpp exists, it takes precedence over built-in checker)
# runs = 2              # optional: multi-run communication pass count (>= 2)

# Optional OI subtasks
[[subtask]]
id = "1"
score = 30
scoring = "min"         # "min" (bundled) or "sum" (per-test)

[[subtask]]
id = "2"
score = 70
depends = ["1"]
scoring = "min"

# Tests (ordered; samples/ are automatically included first for traditional problems)
[[test]]
file = "tests/edge-01.in"
tag = "edge"
# subtask = "1"         # required when [[subtask]] is declared

[[test]]
gen = "gen_random"      # generators/gen_random.cpp
args = "-n 100000 {i}"  # {i} / {seed} replaced per repeat (1..=repeat)
repeat = 5
tag = "max"
# sample = true         # only set if this generated test should be written to samples/

# Solutions (key matches solutions/<name>.cpp)
[solutions.std]
main = true             # generates expected .ans; must AC all tests within <= 50% time limit

[solutions.brute]
expect = "ac"           # ac | wa | tle | mle | re | ile | any (or array like ["tle", "ac"])
tags = ["sample", "small"]

[solutions.wa_greedy]
expect = "wa"

# For OI partial-score solutions:
# [solutions.sub1_only]
# score = 30            # exact score or [min, max]
# subtasks = { "1" = "ac", "2" = "tle" }
```
"#;

const GUIDE_PACKAGE_WORKFLOW: &str = r#"# Problem Authoring & Local Judge Workflow

## Canonical Step Order
1. **Create the problem first (`write_problem`)**:
   Write `problem.toml` (`title`, `[limits]`, `tags`), `statement.md` (no H1, no inline sample blocks), and `samples/01.in` + `samples/01.ans`.
   Check any `warnings` returned directly by `write_problem`.
2. **Initialize the package scaffold (`init_package`)**:
   Call `init_package(id: "<slug>", ...)` AFTER `problem.toml` exists.
   Options: `interactive: true`, `grader: true`, `sample_grader: true` (requires `grader: true`), `runs: N`, `subtasks: true`.
   `init_package` creates `validator.cpp`, `generators/gen_random.cpp`, `solutions/std.cpp`, validator self-tests, and appends initial `[[test]]` / `[solutions.std]` to `problem.toml` without overwriting existing files.
3. **Write judge components & self-tests (`write_problem`)**:
   - `validator.cpp` + `tests/validator/valid/*.in` + `tests/validator/invalid/*.in` (with `validator.group()` and per-subtask folders if using `[[subtask]]`).
   - Custom `checker.cpp` (only if built-in checkers are insufficient) + `tests/checker/ok-*/{in,out,ans}` & `wa-*/{in,out,ans}`.
   - Interactive `interactor.cpp` or functional `grader/<ident>.h` + `grader/grader.cpp` + `grader/sample_grader.cpp` if applicable.
4. **Write solutions & stress test (`write_problem` + `build_package` + `stress_package`)**:
   - Write `solutions/std.cpp` (`main = true`), an independent `solutions/brute.cpp`, and targeted wrong/TLE solutions.
   - Use `build_package(id, mode: "debug", tests: [...], solutions: [...])` for fast iteration.
   - Use `stress_package` to find counterexamples (saved to `tests/stress-<n>.in`).
   - Use `inspect_test_case` to preview test inputs safely — never read large `.in` files raw.
5. **Strict verification (`build_package(mode: "verify")`)**:
   Issues `verified = true` only when ALL hard gates pass:
   - `validator.cpp` compiles and passes valid/invalid self-tests.
   - Custom `checker.cpp` (if present) passes `ok-*` and `wa-*` self-tests.
   - `grader/sample_grader.cpp` (if present) compiles with `std`.
   - All tests pass `validator`.
   - `std` gets AC on all tests with slowest runtime <= 50% of time limit.
   - All other solutions match `expect` / `score` / `subtasks`.
   - Optionally run `build_package(mode: "sanitize")` for isolated ASan/UBSan checks.
6. **Publish & visual inspection (`compile_and_diagnose` + `render_page_png`)**:
   - Run `compile_and_diagnose(target: "problem", id, book: "statements")` and `book: "editorial"`.
   - Render pages with `render_page_png` to visually verify math, sample tables, images, and page breaks.

## Anti-Cheating Discipline
- Never loosen `[limits]` without user approval just to make `std` pass the 50% margin.
- Never remove failing tests or relax `expect` / `score` to hide failures.
- Never overwrite hand-crafted `samples/NN.ans` silently (especially on constructive problems).
"#;

const GUIDE_CONTEST_AND_TEMPLATES: &str = r#"# Contests, Templates & Publishing Guide

## Contest Composition (`compose_contest`)
- Contests hold an ordered list of up to 26 problem IDs (auto-labelled `A`..`Z`).
- References are **live**: editing a problem updates all unfrozen contests referencing it.
- To customize a problem's title, limits, or single-problem template options for one contest only, use `set_override` (never mutate the library problem if it's shared, or use `duplicate_problem` if statement/samples must diverge).

## Templates & Options
- Call `list_templates` to inspect installed `templates/*.typ`, their declarative `#let schema` options, current workspace defaults, and bundled presets (`olymp-classic`, `cnoi-classic`, `minimal`).
- Call `add_template` to install a preset into `templates/<name>.typ`.
- Call `set_template_options` to update `template`, `editorial_template`, or namespaced options at `workspace`, `contest`, or `problem` scope.

## Readiness, Freezing & Export
- Call `audit_contest` for a read-only readiness report across all problems (verification freshness, time margins, test sizes, lint findings, `next_steps`).
- Call `compile_and_diagnose(target: "contest", id)` and `render_page_png` to inspect the full booklet and cover.
- Call `export_pdf` to write the statement booklet or A4 editorial book into the workspace.
- Call `freeze_contest` to validate (zero lint/compile errors), export PDFs, and snapshot all source files into `contests/<id>/snapshot/`. Frozen contests are strictly read-only; unfreezing is human-only via GUI or `xcpc contest unfreeze`.
- Call `archive_contest` / `unarchive_contest` to hide/restore contests (orthogonal to `frozen`).
- Call `export_oj_package` (`format: "domjudge"` or `"hydro"`) once problems pass strict `verify`.
"#;

const GUIDE_TRAINING_AND_VP: &str = r#"# Training, Practice Queue & Post-Contest VP Review Guide

## Scope & Boundary
- AI coaching over MCP is strictly scoped to **post-contest VP review, weakness diagnosis, training planning, and post-contest knowledge crystallization**.
- Local practice sample execution and stress testing are intentionally NOT exposed over MCP; never offer to live-debug an ongoing contest or practice solve via MCP.
- **Never write training status into `problem.toml`.** Training status lives in `training/logs.jsonl`, bindings in `training/bindings.json`, self-rated difficulty in `training/difficulty.toml`, skill overrides in `training/skill-states.toml`, and custom problem sheets in `training/sheets/*.toml`.
- All write tools respect `--read-only` and workspace path boundaries.

## 1. Post-Contest VP Review
1. Call `info_list_vp_sessions` (or `get_practice_view`) to locate the target VP `session_id` and its `contest_id`.
2. Call `info_get_vp_detail(session_id)` to retrieve:
   - Chronological `runs` with inter-run deltas,
   - `per_problem` WA counts, penalty breakdown, and field solve rates,
   - `stuck_intervals` and `longest_stuck_seconds` (time between consecutive ACs and post-last-AC drought),
   - `medal_gaps` (gold / silver / bronze cutoffs vs. virtual team) and `upsolve_recommendations`.
3. Call `get_practice_view` to check current upsolve progress across VP groups, imported official contests, and loose practice items.
4. When VP problems are not yet linked to OJ URLs, call `bind_practice(contest_id, contest_url?, problems?)` to bind the contest and/or individual labels (`{ label, url }`; pass `""` to unbind) so synced OJ ACs automatically mark problems as `ac`.
5. Persist a structured post-contest review note via `write_note` (e.g. problem-opening order, WA penalty causes, stuck intervals, medal-line gap, and prioritized upsolve plan).

## 2. Weakness Diagnosis & Weekly Training Plan
1. Gather context (all read-only):
   - `get_training_dashboard` — recent AC volume, streak, 5-level self-rated difficulty distribution, tag distribution, and backlog.
   - `get_training_progression` — full-history algorithm skill tree proficiency, active problem sheets, and milestones.
   - `list_training_submissions(by_problem: true, unsolved_only: true)` — attempted-but-unsolved problems and recent submission verdicts.
   - `list_upcoming_contests` — upcoming multi-platform contest schedule for weekly planning.
2. Update custom problem sheets safely:
   - Prefer `add_problem_sheet_item(sheet_id, section_id, items, section_name?)` to incrementally append problem(s) to an existing workspace sheet (`training/sheets/<id>.toml`) without overwriting existing items (skips exact duplicates in the same section).
   - Use `upsert_problem_sheet` only when creating a brand-new sheet or intentionally replacing the full sheet definition.
3. Update skill status when the user requests self-assessment adjustments:
   - `set_skill_status(node_id, status)` for a single skill node (`auto` | `learning` | `proficient`).
   - `set_domain_skill_status(domain_id, status)` to batch-update all nodes in a skill domain (e.g. `intro`, `basic`, `ds`, `graph`).

## 3. 5-Level Self-Rated Difficulty
- Difficulty is strictly the user's own 5-level scale: `1` (Very easy), `2` (Easy), `3` (Medium), `4` (Hard), `5` (Very hard), or `null` to clear.
- Platform-native ratings (e.g. Codeforces 1600, Luogu tiers) are kept as read-only reference only; there is no cross-platform difficulty priority conversion.
- Call `set_training_difficulty(keys, difficulty)` only when the user explicitly asks to rate or clear training problems (`codeforces:1999a`, `board:<contest>/<label>`, etc.).

## 4. Post-Contest Knowledge Crystallization
- Inspect existing reflections with `list_notes` / `read_note` and existing algorithm templates with `search_snippets` / `get_snippet`.
- Distill reusable templates or formula cards into `snippets/<id>/` via `write_snippet`, and verify C++ templates with `verify_snippet`.
"#;
