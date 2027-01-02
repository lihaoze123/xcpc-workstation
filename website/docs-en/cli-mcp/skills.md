---
title: Official AI Skills Guide
---

# Official AI Skills Guide

In addition to the underlying [MCP Server](./mcp.md) and [CLI](./cli.md), XCPC Workstation provides four official AI Skills that codify engineering workflows for post-contest review & training planning, Algorithm Snippets & Team Reference Document (TRD) curation, Problem Authoring & Export, and plugin development into reusable agent instructions.

---

## Activation & Installation

Use the four official Skills directly inside the desktop Built-in AI Assistant, or install them into external AI assistants with the Skills CLI.

### 1. Desktop Built-in AI Assistant

All **4 official Skills** (`xcpc-training-review`, `xcpc-trd-curator`, `xcpc-problem-creator`, and `xcpc-plugin-creator`) are built into the desktop [Built-in AI Assistant](./builtin-ai.md) with no setup required. Open the right-side AI companion panel and type `/` to invoke any official Skill. To customize or override a built-in Skill, place a matching file at `<workspace>/skills/<name>/SKILL.md` or `<dataDir>/skills/<name>/SKILL.md`.

### 2. External AI assistants

In **New Workspace** or **Settings → AI → Workspace Agent Skills** for a writable workspace, select **Copy install command**. The desktop app only copies the command. After creating the workspace, open a terminal in the directory containing `workspace.toml`. With Node.js, npm (including `npx`) and Git installed, run the following command.

```bash
npx skills add lihaoze123/xcpc-workstation --skill "*"
```

Select your assistants and project scope when prompted. The command selects all official Skills for problem authoring, training review, TRD maintenance and plugin development. Problem authoring includes three subskills and reference material. To install one Skill, replace `"*"` with its name, such as `xcpc-training-review`.

Installing Skills requires no `xcpc` executable. [Configure MCP](./mcp.md) separately to let the assistant call workspace tools.

### 3. Existing workspaces and updates

Run the same command in an existing workspace without reinitializing it. The former `xcpc init --with-skills` option has been removed. Existing workspace files remain in place. You can manually replace obsolete installation instructions in your `AGENTS.md`.

Run `npx skills check` in the workspace to check for updates. Back up customized directories before installing or updating a Skill with the same name, especially for copies installed by older CLI versions without a lock entry. To update a specific project Skill, run a command such as `npx skills update xcpc-training-review -p`. See the [Skills CLI command reference](https://github.com/vercel-labs/skills/blob/main/docs/commands.md).

---

## Overview of the Four Official Skills

Each Skill codifies a dedicated workflow with tool call order and verification guardrails.

### 1. `xcpc-training-review` — Post-Contest Review & Training Planning

This Skill focuses strictly on post-contest review, weakness diagnosis, and knowledge capture rather than live-contest or practice-time coding. When local sample runs or stress testing are needed on demand, MCP exposes `run_practice` and `stress_practice` separately.

For post-contest VP review, the assistant calls `info_list_vp_sessions`, `info_get_vp_detail`, and `get_practice_view` to inspect submission timestamps, WA counts, stuck intervals, field solve rates, and medal-line gaps. It diagnoses problem ordering and penalty loss, binds VP contests or OJ problem IDs with `bind_practice` when needed, and writes structured review notes to `notes/` via `write_note`.

For weakness diagnosis and weekly planning, it combines `get_training_dashboard`, `get_training_progression`, `list_training_submissions`, and `list_upcoming_contests` with self-rated difficulty (`set_training_difficulty`) to build weekly training plans, appends targeted problems to `training/sheets/*.toml` via `add_problem_sheet_item`, and updates domain proficiency via `set_domain_skill_status`. Afterwards, it reviews upsolved notes with `list_notes` and `read_note`, distilling reusable techniques, implementations, or formula cards into `snippets/` using `search_snippets`, `write_snippet`, and `verify_snippet`.

### 2. `xcpc-trd-curator` — Algorithm Snippets & Team Reference Document (TRD)

This Skill curates and refactors verifiable Algorithm Snippets under `snippets/`, maintains cross-snippet dependencies and cascade verification, bundles single-file C++ for OJ submission, and composes printable Team Reference Documents under `trds/`.

When adding a snippet, the assistant checks for duplicates with `search_snippets` and writes valid C++ in `code.hpp` alongside `notes.md` (which also supports code-free formula cards) via `write_snippet`. Each `code.hpp` starts with `#pragma once` and declares dependencies directly via `#include "<slug>/code.hpp"` with no separate dependency list; it is then paired with `self`, `problem`, or `library_checker` verification cases and confirmed `passed` via `verify_snippet`.

Before refactoring a foundational snippet, inspect `reverse_deps` and its cumulative short hash with `get_snippet`. After editing, run `verify_snippet(slug, cascade: true)` to regress all downstream dependents, and never delete failing `[[verify]]` entries to hide regressions. Expand modular snippets into a single self-contained C++ file with `bundle_code` (or `xcpc bundle`), with optional compact comment-stripping mode. For publishing, arrange chapters and choose `trd-compact` (landscape multi-column) or `trd-book` (portrait handbook) with `compose_trd`, run `compile_and_diagnose(target: "trd")` to catch missing transitive or cyclic dependencies, spot-check the table of contents and cumulative hash margin with `render_page_png`, and finalize with `freeze_trd(strict: true)`.

### 3. `xcpc-problem-creator` — Problem Authoring, Verification & Publishing

This Skill covers end-to-end creation or refactoring of standard problems, stdio interactive problems (`interactor.cpp`), functional interactive problems (`grader/`), multi-run communication problems (`runs = N`), and OI subtasks with partial scoring (`[[subtask]]`).

The workflow runs in seven steps. First, confirm the problem type, intended algorithm, constraints, limits, and judging mode, then call `write_problem` to create `problem.toml`, `statement.md` (no `#` H1 title, sectioned with `##` headings, adding `## Interaction` for interactive problems and `## Subtasks` for OI problems), and `samples/01..NN.{in,ans}` (kept in `samples/`, not inline code blocks). Second, call `inspect_package` and `init_package` to scaffold `validator.cpp`, generators, `solutions/std.cpp`, and initial `[[test]]` / `[solutions.std]` declarations. Third, implement `validator.cpp` with `testlib.h` (including `--group` subtask validation where applicable), add `interactor.cpp` or a custom `checker.cpp` if needed, and populate valid/invalid self-test directories.

Fourth, write `std.cpp` and an independent `brute.cpp` (or partial solution), then run `stress_package` across diverse test shapes so counterexamples save automatically to `tests/stress-<n>.in`. Fifth, follow `mistake-taxonomy.md` to build structured generators and targeted wrong solutions (WA, TLE, ILE, or partial-score solutions), verifying with `build_package(mode: "debug")` that each wrong solution fails as expected. Sixth, run full `build_package(mode: "verify")` to satisfy all hard gates (including slowest `std` runtime `≤ 50%` of the time limit and acyclic subtask dependencies) and write `editorial.md` matching `std.cpp`. Seventh, run `compile_and_diagnose` for zero statement or editorial errors and page overflows, then inspect formulas, sample tables, and pagination with `render_page_png`.

Built-in guardrails forbid silently relaxing `[limits]`, deleting failing tests or loosening `expect`/`score` to turn checks green, writing stub validators, silently overwriting hand-crafted sample outputs, or substituting `debug` mode for full `verify` acceptance.

### 4. `xcpc-plugin-creator` — Hybrid Sandbox Plugin Development

This Skill covers designing, implementing, testing, hot-reload debugging, and packaging XCPC plugins across OJ Data Sources (`oj_source`), Headless Form Tools (`tool`), and Web `<WebView>` Interactive Tools (`tool` + `commands`).

The workflow runs in six steps. First, scaffold with `xcpc plugin init <dir> --kind <tool|oj> --vite` (using `@xcpc-workstation/plugin-sdk` and Vite single-file inline bundling) or zero-build plain files depending on complexity. Second, follow `manifest.schema.json` and the principle of least privilege—declaring only required `domains`, `credentials`, and `workspace_read`—and implement exported handlers in `src/index.ts` or `index.js` using `host.*` APIs. Third, if building a Web UI, author a self-contained `ui.html` that consumes `--xcpc-*` theme variables, subscribes to `window.xcpc.onThemeChange`, delegates all external network requests to `window.xcpc.runTool`, and persists state through `window.xcpc.storage`.

Fourth, run `npm run build`, `xcpc plugin check dist` (static validation and QuickJS export dry run), and `xcpc plugin test dist <action> --args ...`. Fifth, link with `xcpc plugin link dist` (running `xcpc plugin trust <id>` if sensitive permissions are declared) alongside `npx vite build --watch` to verify light/dark theme switching, state restoration, and host bridge calls in the desktop app. Sixth, build a SHA-256-verified archive with `xcpc plugin pack dist`, unlink the development copy, and run a clean install check with `xcpc plugin install <.zip>`.

Built-in security guardrails forbid direct network requests or external CDNs inside WebViews, assuming `allow-same-origin` or accessing `localStorage` / `window.nsh`, using Node.js or DOM APIs inside QuickJS, and delivering a plugin without passing `xcpc plugin check` and `xcpc plugin test`.

---

## Recommended Combinations

- Post-contest VP review & training planning: Built-in AI Assistant or `xcpc mcp` + `xcpc-training-review`, paired with [Overview & Multi-Platform Sync](../training/index.md).
- Algorithm Snippet curation & TRD publishing: Built-in AI Assistant or `xcpc mcp` + `xcpc-trd-curator`, paired with [Algorithm Snippets & TRD](../templates-trd/index.md).
- End-to-end problem authoring & verification: Built-in AI Assistant or `xcpc mcp` + `xcpc-problem-creator`, paired with [Problem Authoring & Export](../problem-build/index.md).
- OJ data sources or interactive tool plugins: `xcpc plugin` CLI + `xcpc-plugin-creator`, paired with [Plugin Development Guide](../plugins/development.md).
