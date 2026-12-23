---
title: Official AI Skills Guide
---

# Official AI Skills Guide

In addition to the underlying [MCP Server](./mcp.md) and [CLI](./cli.md), XCPC Workstation provides four official AI Skills that codify engineering workflows for post-contest review & training planning, Algorithm Snippets & Team Reference Document (TRD) curation, Problem Authoring & Export, and plugin development into reusable agent instructions.

---

## Activation & Installation

### 1. Desktop Built-in AI Assistant (Out of the Box)

All **4 official Skills** (`xcpc-training-review`, `xcpc-trd-curator`, `xcpc-problem-creator`, and `xcpc-plugin-creator`) are built directly into the desktop [Built-in AI Assistant](./builtin-ai.md) with zero setup:

- Open the right-side AI companion panel and type `/` to invoke any official Skill on demand.
- To customize or override a built-in Skill, place a matching directory under `<workspace>/skills/<name>/SKILL.md` or `<dataDir>/skills/<name>/SKILL.md`.

### 2. External AI assistants

In **New Workspace** or **Settings → Workspace** for a writable workspace, select **Copy install command** under **Skills for external AI assistants**. The desktop app only copies the command. After creating the workspace, open a terminal in the directory containing `workspace.toml`. With Node.js, npm (including `npx`) and Git installed, run the following command.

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

### 1. `xcpc-training-review` — Post-Contest Review & Training Planning

- **Scope**: Focused strictly on **post-contest review, weakness diagnosis, and knowledge crystallization** — never live-contest or practice-time coding or debugging.
- **Core Workflow**:
  1. **Post-Contest VP Review**: Call `info_list_vp_sessions` / `info_get_vp_detail` and `get_practice_view` to inspect submission timestamps, WA counts, stuck intervals, field solve rates, and medal-line gaps, diagnose problem ordering and penalty loss, bind VP contests or OJ problem IDs with `bind_practice` when needed, and write structured review notes to `notes/` via `write_note`.
  2. **Weakness Diagnosis & Weekly Plan**: Combine `get_training_dashboard`, `get_training_progression`, `list_training_submissions`, and `list_upcoming_contests` to identify recurring mistakes, weak topics, and upcoming contest schedules; pair with self-rated difficulty (`set_training_difficulty`) to build weekly training plans, append targeted problems to `training/sheets/*.toml` via `add_problem_sheet_item`, and update domain proficiency via `set_domain_skill_status` as needed.
  3. **Post-Contest Knowledge Capture**: Review upsolved problem notes via `list_notes` / `read_note` and distill reusable techniques, implementations, or formula cards into `snippets/` using `search_snippets`, `write_snippet`, and `verify_snippet`.
- **Scope Boundary**: This Skill itself focuses on post-contest review, training planning, and knowledge curation rather than live-contest coding; when local sample runs or stress testing are needed on demand, MCP exposes `run_practice` and `stress_practice` separately.

### 2. `xcpc-trd-curator` — Algorithm Snippets & Team Reference Document (TRD)

- **Scope**: Curating and refactoring verifiable Algorithm Snippets (`snippets/`), maintaining cross-snippet dependencies and cascade verification, bundling single-file C++ for OJ submission, and composing printable Team Reference Documents (`trds/`).
- **Core Workflow**:
  1. **Add & Verify Snippets**: Check for duplicates via `search_snippets`, then use `write_snippet` to author valid C++ in `code.hpp` (starting with `#pragma once`, declaring dependencies directly via `#include "<slug>/code.hpp"` without maintaining a separate dependency list) and `notes.md` (also supporting code-free formula cards). Pair with `self` / `problem` / `library_checker` verification cases and confirm `passed` via `verify_snippet`.
  2. **Refactor & Cascade Regression**: Before refactoring a foundational snippet, inspect `reverse_deps` and its cumulative short hash with `get_snippet`. After editing, always run `verify_snippet(slug, cascade: true)` to regress all downstream dependents; never delete failing `[[verify]]` entries to hide regressions.
  3. **Single-File Bundling**: Expand modular snippets recursively into a single self-contained C++ file via `bundle_code` (or `xcpc bundle`), with optional compact comment-stripping mode.
  4. **Compose & Finalize**: Arrange chapters and choose a template (`trd-compact` landscape multi-column / `trd-book` portrait handbook) with `compose_trd`, run `compile_and_diagnose(target: "trd")` to catch missing transitive or cyclic dependencies, spot-check the table of contents and cumulative hash margin with `render_page_png`, and lock the snapshot with `freeze_trd(strict: true)`.

### 3. `xcpc-problem-creator` — Problem Authoring, Verification & Publishing

- **Scope**: End-to-end creation or refactoring of competitive programming problems, covering **standard problems**, **stdio interactive problems (`interactor.cpp`)**, **functional interactive problems (`grader/`)**, **multi-run communication problems (`runs = N`)**, and **OI subtasks / partial scoring (`[[subtask]]`)**.
- **Core Workflow (7-Step Loop)**:
  1. **Specification, Statement & Samples**: Confirm problem type, intended algorithm, constraints, time/memory limits, and judging mode; call `write_problem` first to create `problem.toml`, `statement.md` (no `#` H1 title, sectioned with `##` headings, adding `## Interaction` for interactive problems and `## Subtasks` for OI problems), and `samples/01..NN.{in,ans}` (keep sample I/O in `samples/`, not inline Markdown code blocks).
  2. **Package Scaffolding**: Once `problem.toml` exists, call `inspect_package` / `init_package` to scaffold `validator.cpp`, generators, `solutions/std.cpp`, and append initial `[[test]]` / `[solutions.std]` declarations.
  3. **Validator, Checker, Interactor & Self-Tests**: Implement `validator.cpp` using `testlib.h` (with `--group` subtask validation where applicable), write `interactor.cpp` or a custom `checker.cpp` as needed, and populate valid/invalid self-test directories.
  4. **Reference Solution, Brute Force & Stress Testing**: Write `std.cpp` and an independent `brute.cpp` (or partial solution), then run `stress_package` across diverse test shapes; counterexamples are saved automatically to `tests/stress-<n>.in`.
  5. **Adversarial Generators & Wrong-Solution Matrix**: Guided by `mistake-taxonomy.md`, build structured generators and targeted wrong solutions (WA / TLE / ILE / partial-score solutions), verifying with `build_package(mode: "debug")` that every wrong solution fails as expected.
  6. **Strict Verification & Editorial**: Run full `build_package(mode: "verify")` to satisfy all hard gates (including slowest `std` runtime `≤ 50%` of time limit and acyclic subtask dependencies), then write `editorial.md` matching `std.cpp`.
  7. **Typesetting & Visual Inspection**: Run `compile_and_diagnose` to ensure zero statement/editorial errors or page overflows, then inspect formulas, sample tables, and pagination with `render_page_png`.
- **Built-in Guardrails**: Strictly forbids silently relaxing `[limits]`, deleting failing tests or loosening `expect`/`score` to turn checks green, writing stub validators, silently overwriting hand-crafted sample outputs, or substituting `debug` mode for full `verify` acceptance.

### 4. `xcpc-plugin-creator` — Hybrid Sandbox Plugin Development

- **Scope**: Designing, implementing, testing, hot-reload debugging, and packaging XCPC plugins across **OJ Data Sources (`oj_source`)**, **Headless Form Tools (`tool`)**, and **Web `<WebView>` Interactive Tools (`tool` + `commands`)**.
- **Core Workflow (6-Step Loop)**:
  1. **Scaffold**: Choose `xcpc plugin init <dir> --kind <tool|oj> --vite` (recommended, using `@xcpc-workstation/plugin-sdk` and Vite single-file inline bundling) or zero-build plain files depending on complexity.
  2. **Implement `manifest.toml` & QuickJS Logic**: Follow `manifest.schema.json` and the principle of least privilege (declare only required `domains`, `credentials`, and `workspace_read`), implementing exported handlers in `src/index.ts` / `index.js` using `host.*` APIs.
  3. **Implement Web UI (Optional)**: Build a single-file self-contained `ui.html` consuming host `--xcpc-*` theme variables and subscribing to `window.xcpc.onThemeChange`, delegating all external network requests to `window.xcpc.runTool` and persisting state through `window.xcpc.storage`.
  4. **Build & Sandbox Validation**: Run `npm run build`, then `xcpc plugin check dist` (static validation and QuickJS export dry run) and `xcpc plugin test dist <action> --args ...`.
  5. **Desktop Hot-Reload Debugging**: Link with `xcpc plugin link dist` (run `xcpc plugin trust <id>` if sensitive permissions are declared) alongside `npx vite build --watch`, verifying light/dark theme switching, state restoration, and host bridge calls in the desktop app.
  6. **Package & Cold-Install Acceptance**: Build a SHA-256-verified archive with `xcpc plugin pack dist`, unlink the development copy, and perform a clean install check with `xcpc plugin install <.zip>`.
- **Built-in Security Guardrails**: Forbids direct network requests or external CDNs inside WebViews, forbids assuming `allow-same-origin` or accessing `localStorage` / `window.nsh`, forbids Node.js or DOM APIs inside QuickJS, and forbids delivering a plugin without passing `xcpc plugin check` and `xcpc plugin test`.

---

## Recommended Combinations

| Goal | Recommended Stack |
| :--- | :--- |
| Post-contest VP review & training planning | Built-in AI Assistant / `xcpc mcp` + `xcpc-training-review` Skill + [Overview & Multi-Platform Sync](../training/index.md) |
| Algorithm Snippet curation & TRD publishing | Built-in AI Assistant / `xcpc mcp` + `xcpc-trd-curator` Skill + [Algorithm Snippets & TRD](../templates-trd/index.md) |
| End-to-end problem authoring & verification | Built-in AI Assistant / `xcpc mcp` + `xcpc-problem-creator` Skill + [Problem Authoring & Export](../problem-build/index.md) |
| Building OJ data sources or interactive tool plugins | `xcpc plugin` CLI + `xcpc-plugin-creator` Skill + [Plugin Development Guide](../plugins/development.md) |
