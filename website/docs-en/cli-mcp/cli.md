---
title: CLI Reference
---

# CLI Reference

`xcpc` is the headless command-line interface for XCPC Workstation. It shares the same Rust Core as the desktop application and `xcpc mcp`. Everyday local C++ environment setup, sample runs and stress testing, multi-platform training sync, note and Info Hub queries, Algorithm Snippets bundling and verification, as well as Typst typesetting, Problem Authoring & Export, and plugin management can all be executed from a terminal or CI pipeline.

Install `xcpc` under **Settings → Toolchain & Environment → Command Line and MCP** or [download the standalone CLI](../getting-started/installation.md). To run `xcpc` by name in a terminal, add its directory to `PATH`.

---

## Global Options & Exit Codes

All subcommands share the same global flags, JSON output envelope, and exit code conventions.

### Global Options

The following flags may be placed before or after any subcommand:

| Option | Short | Description |
| :--- | :--- | :--- |
| `--workspace <DIR>` | `-w <DIR>` | Specify the workspace root directory. When omitted, reads `XCPC_WORKSPACE` if set, otherwise walks upward from the current directory to locate a workspace |
| `--json` | — | Print a single machine-readable JSON object to `stdout` for scripting and automation |
| `--read-only` | — | Open the workspace in read-only mode (also applies to `xcpc mcp`): rejects writes inside the workspace, blocks mutating `info`, `plugin`, and `sync` commands (`xcpc sync` and mutating `xcpc sync handle`), and blocks uncached `xcpc info board show` network fetches. Explicit output paths outside the workspace (such as `-o`, `--emit-typst`, or `--markdown`) remain allowed, while paths resolving inside the workspace (including via relative traversal or symlinks) are rejected |
| `--system-fonts` | — | Load operating-system fonts in addition to `XCPC_FONT_DIRS` and embedded fonts |

### Exit Codes

| Exit Code | Meaning | Typical Causes |
| :---: | :--- | :--- |
| `0` | Success | Command completed normally; all compilation, validation, and gate checks passed |
| `1` | Document, check, or judge failure | `xcpc run` compile error or non-AC verdict, `xcpc stress` counterexample captured, `xcpc env doctor` missing checks, `xcpc info sync` failure, `snippet verify` / `package build` verification failure, `contest audit` policy failure, Typst compile error, `xcpc-lint` error, freeze gate blocked, etc. |
| `2` | Argument, workspace, I/O, or permission error | Invalid arguments, `package build --strict` combined with `--tests`/`--solutions`, workspace not found, missing target file, `--read-only` write rejection, frozen contest/TRD, conflict, or unconfirmed destructive action |

In `--json` mode, domain failures that exit with code `1` (such as `env doctor`, `info sync`, `run`, `stress`, `package stress`, `verify-external`, and `contest audit`) also emit a structured JSON object on `stdout` with `"ok": false` alongside the command's report fields. Fatal errors that exit with code `2` emit a uniform JSON error object on `stdout`:

```json
{
  "ok": false,
  "error": {
    "code": "read_only",
    "message": "the workspace is open read-only"
  }
}
```

In `--json` mode or when `stdin` is not a TTY, `problem delete`, `contest unfreeze`, `snippet delete`, and `trd unfreeze` require `--yes`; otherwise they exit with code `2` and error code `unconfirmed`.

---

## Subcommand Reference

The tables below group all CLI subcommands by frequency and functional domain.

### 1. Local C++ Environment, Practice Runs & Stress Testing

All commands below work globally without a workspace. When invoked inside a workspace, they automatically inherit `snippets/` as an include directory, `practice/` as the default practice root, and global compiler overrides:

| Command | Purpose & Key Options |
| :--- | :--- |
| `xcpc env doctor` | Run structured local C++ environment diagnostics (compiler and standard support, `<bits/stdc++.h>`, precompiled header cache, ASan/UBSan, stack size, `gdb`, `clangd`, editor configs, and Competitive Companion local port); usable globally without a workspace, automatically inheriting workspace `snippets/` and global compiler overrides. Supports `--dir <PATH>` (defaults to workspace root or current directory), `--compiler <PATH>`, `--std <c++17\|c++20\|c++23>` (inherits `<dataDir>/prefs.json`, falling back to `c++20`), `--no-local` (check PCH readiness without `-DLOCAL`), `--flags <FLAGS>` (whitespace-separated extra compile flags overriding global defaults), and `--port <PORT>` (default `10043`); exits with code `1` when any check is missing |
| `xcpc env pch <build\|status\|clean>` | Manage `bits/stdc++.h.gch` precompiled header cache entries (usable globally, isolated by compiler and flag fingerprint): `build` supports `--compiler <PATH>`, `--std <c++17\|c++20\|c++23>` (inherits `<dataDir>/prefs.json`, falling back to `c++20`), `--no-local`, `--flags <FLAGS>`, `--sanitize` (ASan + UBSan variant), and `--force` (force rebuild); `status` inspects readiness and cache usage and accepts `--compiler <PATH>`, `--std <c++17\|c++20\|c++23>`, `--no-local`, `--flags <FLAGS>`, and `--sanitize`; `clean` removes all entries (`--all`, default) or one entry by `--fingerprint <FP>`. `build` and `clean` respect `--read-only` |
| `xcpc env setup` | Generate or losslessly merge external editor configurations (`.vscode/c_cpp_properties.json`, `tasks.json`, `launch.json`, `settings.json`, `extensions.json` for VS Code / Cursor, plus `.clangd` and `compile_flags.txt` for `clangd`), preserving unrelated fields and sections; usable globally, automatically adding workspace `snippets/` to include paths when inside a workspace. Supports `--editor <vscode\|clangd\|all>` (default `all`), `--dir <PATH>`, `--compiler <PATH>`, `--std <c++17\|c++20\|c++23>` (inherits `<dataDir>/prefs.json`, falling back to `c++20`), `--no-local` (omit `-DLOCAL`), and `--flags <FLAGS>` (mirror extra compile flags into `.clangd` and `compile_flags.txt`); respects `--read-only` |
| `xcpc run [file.cpp]` | Compile and run local sample tests for a C++ source file. Inside a practice problem directory, zero-argument invocation automatically reads `main.cpp`, `samples/`, and `meta.toml`. Automatically hits the `bits/stdc++.h.gch` precompiled header cache (`--no-pch` to skip), resolves compile flags via CLI flags > `meta.toml` > `<dataDir>/prefs.json` > factory defaults (`c++20`, `-DLOCAL` enabled, empty extra flags), separates `stderr` debug output from `stdout`, prints passing-build compiler warnings to `stderr` even on binary cache hits, runs a compile-only check when no sample cases exist, reports per-case verdict, time, and memory, and prints line-level diffs on WA. Supports `--samples <DIR>`, `--problem <SLUG>` (use workspace `problems/<slug>/samples/`), `--checker <NAME\|PATH>` (the 9 built-in checkers `wcmp`/`ncmp`/`fcmp`/`lcmp`/`rcmp4`/`rcmp6`/`rcmp9`/`yesno`/`nyesno` or an existing custom `testlib.h` source file path), `--tl <MS>` (default `2000`), `--ml <MB>` (default `256`), `--std <c++17\|c++20\|c++23>`, `--no-local`, `--flags <FLAGS>`, `--compiler <PATH>`, `--sanitize` (ASan + UBSan), `-I/--include-dir <DIR>` (repeatable), `--bundle` (expand local `#include "..."` directives into a single self-contained C++ file; a file starting with `#include "snippets.h"` expands only the snippets it uses, checked by compiling, else all of them), `--copy` (copy bundled source to clipboard; requires `--bundle`), and `--json`; exits with code `1` on compile error or any non-AC verdict |
| `xcpc stress [sol.cpp] [brute.cpp] [gen.cpp]` | Run bounded randomized stress testing for a local C++ solution. Inside a practice problem directory, zero-argument invocation defaults to `main.cpp`, `stress/brute.cpp`, and `stress/gen.cpp`, resolving compile flags via CLI flags > `meta.toml` > `<dataDir>/prefs.json` > factory defaults. Supports `--args <ARGS>` (arguments passed to the generator before the seed), `--checker <NAME\|PATH>` (built-in checker name or custom `testlib.h` source file path; overrides `meta.toml` and default `wcmp`), `--max-iter <N>` (default `100`), `--timeout <S>` (default `30`), `--tl <MS>`, `--ml <MB>`, `--std <c++17\|c++20\|c++23>`, `--no-local`, `--flags <FLAGS>`, `--compiler <PATH>`, `--sanitize`, `--no-pch`, `-I/--include-dir <DIR>`, `--save-hack <PATH>` (write captured counterexample to a file or directory such as `samples/`), `--save-to-samples` (append counterexample as the next numbered sample in `<problem_dir>/samples/`), and `--json`; saving counterexamples respects `--read-only`, and exits with code `1` on compile error or when a counterexample is captured |
| `xcpc practice open <url-or-key>` | Open or create a one-problem-per-directory workspace (`meta.toml`, `samples/`, and `main.cpp`; never overwrites an existing `main.cpp`) from an OJ URL or short key (e.g. `codeforces:1999A`, `vp:icpc/A`). Supports `--dir <ROOT>`, `--title <TITLE>`, and `--json`; respects `--read-only` |
| `xcpc practice new <slug>` | Create a custom single-problem practice directory (`meta.toml`, `samples/`, and `main.cpp`). Supports `--title <TITLE>`, `--platform <NAME>` (default `custom`), `--dir <ROOT>`, and `--json`; respects `--read-only` |
| `xcpc practice list` | List practice problem directories grouped by top-level folder. Supports `--dir <ROOT>`, `--group <PREFIX>` (filter by group or relative path prefix), and `--json` |
| `xcpc practice listen` | Start a local Competitive Companion browser extension listener strictly bound to `127.0.0.1:<port>` (default `10043`; supports `--port 0` for an ephemeral port), writing `meta.toml` and samples per problem directory without overwriting an existing `main.cpp`. Supports `--port <PORT>`, `--dir <ROOT>`, `--once` (receive a single payload and exit cleanly), and `--json`; respects `--read-only` |

### 2. Training Sync, Notes & Info Hub

| Command | Purpose & Key Options |
| :--- | :--- |
| `xcpc sync` | Incrementally sync configured OJ platforms and contest schedules. Supports `--platform <ID>`, `--full` |
| `xcpc sync handle <platform> [handle]` | View, set, or clear (`--clear`) the account handle for an OJ platform |
| `xcpc training <status\|dashboard\|contests\|submissions\|log\|progression\|skill-set\|domain-set\|sheets\|difficulty>` | Training dashboard queries, self-rated difficulty (`difficulty`), algorithm skill tree (including per-node and per-domain overrides), problem sheets, achievements progression, and manual logging; see [Overview & Multi-Platform Sync](../training/index.md) and [Progression: Skill Tree, Sheets & Achievements](../training/progression.md) for full options |
| `xcpc notes <list\|show>` | Read the workspace's notes (`notes/*.md`): `list` supports `--tag <tag>` and `--link <object>` (`<kind>:<target>`, `contest:<contest>` for a whole VP round, or a bare target); `show <id>` prints one note; see [Notes](../notes/index.md) |
| `xcpc info sources <list\|add-feed\|add-nav\|add-board\|enable\|disable\|remove\|set-filter>` | Manage native and plugin info sources: `list` supports `--kind <TYPE>` and `--enabled-only`; `add-feed <url>` and `add-nav <url-or-path>` support `--name <NAME>` and `--ttl <SECONDS>`; `add-board <url>` adds a native remote board source (`--kind <xcpcio\|clics\|srk>`, auto-detected when omitted; `--name`, `--ttl` default 3600s); `set-filter <id>` configures keyword filters (`--exclude`, `--include`, `--clear`); `enable`/`disable`/`remove <id>` control source lifecycle |
| `xcpc info sync [--source <id>] [--force]` | Sync one or all enabled and trusted info sources (native feeds, navigation manifests, board sources, declarative feeds, and `info_source` plugins); `--force` bypasses TTL cooldown and backoff windows |
| `xcpc info feed <list\|read\|mark-read\|star>` | Browse and manage dynamic feed items: `list` supports `--source`, `--unread`, `--starred`, `--query` (full-text search), `--limit`; `read <item-id>` displays full metadata and sanitized Markdown; `mark-read <item-id> \| --all [--source <id>]`; `star <item-id> [--off]` |
| `xcpc info nav <list\|add\|remove\|pin\|unpin>` | Browse and manage aggregated directory entries and personal entries: `list` supports `--category`, `--query`, `--pinned`; `add --title <T> [--url <U>] [--copy <V>] [--copy-label <L>] [--meta <M>] [--note <N>] [--detail <D>] [--category <C>] [--desc <D>] [--tag <TAG>]` (requires at least `--url` or `--copy`); `remove <custom-id>`; `pin`/`unpin <entry-id>` |
| `xcpc info board <list\|show\|import-local\|clear-cache>` | Browse and manage offline contest scoreboards: `list` supports `--query`, `--year`, `--group <type>` (such as `ICPC`), `--source`, `--cached-only`, `--limit`; `show <contest-id>` computes standings on demand (`--at <MIN>`, `--team`, `--org`, `--group`, `--rule-set <original\|icpc\|ccpc2026>`, `--no-freeze`); `import-local <path>` imports local `.srk.json`, XCPCIO/CLICS directories, or `.zip` archives; `clear-cache` removes cached board payloads while preserving VP history |
| `xcpc info vp <start\|submit\|finish\|list>` | Run local 5-hour Virtual Participation (VP) sessions. All four subcommands require an open workspace via `-w <dir>` or current-directory detection, exiting with `no_workspace` and exit code `2` otherwise; `start`, `submit`, and `finish` require a writable workspace and fail with `read_only` and exit code `2` under `--read-only`, while `list` remains read-only: `start <contest-id>` starts a session (`--team <NAME>`, `--no-freeze`, `--rule-set <original\|icpc\|ccpc2026>`); `submit <session-id> <problem-label> <AC\|WA\|TLE\|MLE\|RE\|CE> [--at <MIN>]` records a manual run; `finish <session-id>` unfreezes, locks final rank/medal, returns recommended upsolve order, and records problems accepted during the VP in the workspace's `training/logs.jsonl`; `list [--contest <ID>] [--limit <N>]` lists saved sessions |
| `xcpc info opml <import\|export> <file>` | Import native feed sources from an OPML 2.0 XML file or export native `feed_url` sources; see [Info Hub](../info/index.md) |
| `xcpc info wiki <mount\|import-pack\|list-packs\|remove\|sync\|search\|toc\|section\|pack-build\|link\|unlink>` | Offline algorithm wiki management & search: `mount <local-dir> [--name <NAME>]` mounts a local Git repo (e.g. OI-wiki / CP-Algorithms); `import-pack <file.kpack.tar.zst>` imports a declarative knowledge pack; `list-packs` / `remove <pack-id>` / `sync [<pack-id>]` manage indices; `search <query> [--pack <ID>] [--skill <NODE>] [--limit <N>]` runs three-layer hybrid search (one hit per page); mounting a folder with no Markdown pages fails with `wiki_no_markdown`, and `sync <pack-id>` on a moved or deleted folder fails with `wiki_root_missing`; `toc <doc-uid>` and `section <doc-uid> <section-id> [--lang <LANG>] [--no-intro] [--max-chars <N>]` inspect structure and sections; `pack-build <source-dir> --out <DIR>` builds `.kpack.tar.zst` archives with 64 MiB and CC BY-SA 4.0 TASL checks; `link <skill> <doc-uid> [--anchor <ID>] [--kind primary\|reference]` and `unlink <skill> <doc-uid>` manage user skill links |

### 3. Algorithm Snippets & Team Reference Document (TRD)

| Command | Purpose & Key Options |
| :--- | :--- |
| `xcpc bundle [file]` | Expand a local C++ file or `--snippet <slug>` into a single self-contained C++ file. Supports `-I/--include-dir <DIR>`, `--compact` (strip comments and blank lines), `-o/--output <PATH>`, `--copy` (copy to clipboard) |
| `xcpc snippet list` | List Algorithm Snippets in `snippets/` with verification status. Supports `--tag <TAG>`, `--status <unverified\|passed\|failed\|stale>`, `--formula-only` |
| `xcpc snippet show <slug>` | Show snippet details, dependencies, reverse references, cumulative short hash, and latest verification report |
| `xcpc snippet new <slug>` | Create a new Algorithm Snippet. Supports `--title`, `--tag`, `--time`, `--space`, `--description`, `--formula-only` |
| `xcpc snippet delete <slug>` | Delete a snippet directory (`--yes` skips confirmation) |
| `xcpc snippet verify [slug]` | Verify a single snippet, downstream dependents (`--cascade`), or the entire library (`--all`). Supports `--compiler <PATH>`, `-j/--jobs <N>`, `--force` (ignore cache and re-run); writes verification reports to `.xcpc/snippet-verify/<slug>.json` and is rejected under `--read-only` |
| `xcpc trd list` | List all Team Reference Documents under `trds/` |
| `xcpc trd show <id>` | Inspect TRD chapter layout, finalized status, and preflight diagnostics |
| `xcpc trd compose <id> [SLUG...]` | Compose TRD chapters (`--chapter "Chapter Name:slug1,slug2"`, repeatable) and metadata (`--name`, `--author`, `--date`, `--template <trd-compact\|trd-book\|...>`) |
| `xcpc trd check <id>` | Run TRD dependency preflight and Typst compilation checks |
| `xcpc trd build <id>` | Compile and export a TRD PDF; supports `-o/--output <PATH>`, `--emit-typst <FILE>` |
| `xcpc trd render <id>` | Render TRD pages to PNG; supports `-o/--out <DIR>`, `--scale <F32>`, `--page <N>` |
| `xcpc trd freeze <id>` | Validate, export PDF, and finalize a TRD snapshot; `--strict` requires all code snippets to have passing verification |
| `xcpc trd unfreeze <id>` | Display snapshot diffs and reopen a finalized TRD (requires confirmation or `--yes`) |

### 4. Workspace & Problem Library Management

| Command | Purpose & Key Options |
| :--- | :--- |
| `xcpc init [dir]` | Initialize a workspace with `workspace.toml`, `problems/`, `contests/`, `.gitignore` and `AGENTS.md`. Preserves existing `AGENTS.md`. Use `--example` in an empty directory and `--lang <chinese\|zh\|english\|en>` to set the example language (default `chinese`). [Install external Skills separately](./skills.md). |
| `xcpc list` | List all problems and contests in the current workspace (including archived markers) |
| `xcpc show <problem\|contest> <id>` | Inspect single-problem metadata, content hash, and sample summary, or contest page ranges and difficulty/tag statistics |
| `xcpc fonts` | List all font families and weight counts currently visible to the typesetting engine |
| `xcpc search [QUERY...]` | Search the problem library. Supports `--tag <TAG>` (repeatable, AND semantics), `--difficulty-min <1-5>`, `--difficulty-max <1-5>`, `--platform <NAME>`, `--group <NAME>`, and `--ungrouped` |
| `xcpc group list` | List persistent groups declared in `workspace.toml` and the ungrouped problem count |
| `xcpc group create <name>` | Create a new group (1–64 characters) |
| `xcpc group rename <old> <new>` | Rename a group and update `problem.toml` across all member problems |
| `xcpc group delete <name>` | Delete a group (member problems become ungrouped; no problem files are deleted) |
| `xcpc group reorder <GROUP...>` | Reorder groups according to the given complete permutation |
| `xcpc problem duplicate <src> <new>` | Duplicate a problem directory to a new slug; optional `--title <TITLE>` |
| `xcpc problem group <GROUP> <ID...>` | Batch-assign problems to a group; pass `--clear <ID...>` to ungroup |
| `xcpc problem tag <ID...>` | Batch add/remove tags: `--add <T1,T2>`, `--remove <T1,T2>` |
| `xcpc problem difficulty <1-5> <ID...>` | Batch-set difficulty (1 very easy … 5 very hard); pass `--clear <ID...>` to clear it |
| `xcpc problem delete <ID...>` | Batch-delete problems (automatically skips problems referenced by unfinalized contests); `--yes` skips confirmation |
| `xcpc problem from-url <url>` | Create a problem from an external OJ URL (deduplicated by `[[source]]`); optional `--id <SLUG>`, `--title <TITLE>` |

### 5. Publishing, Templates & Contest Composition

| Command | Purpose & Key Options |
| :--- | :--- |
| `xcpc build <problem\|contest\|problems> <ID...>` | Compile and export PDF (writes to `build/` by default). Supports `--editorial` (editorial booklet), `--language <zh\|en>`, `--template <TEMPLATE>`, `-o/--output <PATH>`, `--emit-typst <FILE>`, `--stage <draft\|ready\|release>` (default `ready`); `build problems` also supports `--title <TITLE>` and `--cover <true\|false>` |
| `xcpc check <problem\|contest> <id>` | Run Typst typesetting and `xcpc-lint` preflight, reporting diagnostics, page count, and overflow page numbers without writing files. Supports `--editorial`, `--language <zh\|en>`, `--stage <draft\|ready\|release>` (default `ready`) |
| `xcpc render <problem\|contest> <id>` | Render pages to PNG (defaults to `build/<id>/page-<n>.png`). Supports `--editorial`, `--language <zh\|en>`, `--template <TEMPLATE>`, `-o/--out <DIR>`, `--scale <F32>` (default `2.0`), `--page <N>` (1-based) |
| `xcpc template list` | List workspace templates (`templates/*.typ`) and built-in preset seeds |
| `xcpc template schema <name>` | Inspect the parsed declarative `#let schema` of a workspace template |
| `xcpc template add <preset> [name]` | Install a built-in preset (`olymp-classic`, `cnoi-classic`, `minimal`) into `templates/<name>.typ` |
| `xcpc template fork <source> <new_name>` | Duplicate an existing workspace template (including its optional `templates/<source>/` companion directory) under a new name and rewrite relative import prefixes |
| `xcpc template eject <target> [name]` | Copy a mounted plugin-provided template into the workspace for local customization: single-file plugins write `templates/<name>.typ`, while multi-file plugins write `templates/<name>/` plus wrapper `templates/<name>.typ` |
| `xcpc contest compose <id> [PROBLEM_ID...]` | Create or update a contest's ordered problem list (`A..Z`, up to 26 problems) and metadata: `--name`, `--location`, `--date`, `--author`, `--language`, `--template`, `--cover`, `--blank-pages`, `--show-metadata` |
| `xcpc contest override <contest> <label>` | Set or clear per-problem metadata overrides: `--title` / `--clear-title`, `--time` / `--clear-time`, `--memory` / `--clear-memory`, `--input` / `--clear-input`, `--output` / `--clear-output`, `--show-metadata` / `--clear-show-metadata` |
| `xcpc contest freeze <id>` | Run preflight checks, export statement/editorial PDFs, and finalize the contest into a read-only snapshot at `contests/<id>/snapshot/`. Supports `--stage <ready\|release>` (default `ready`) and `--strict` (alias for `--stage release`, cannot be combined with `--stage`) |
| `xcpc contest unfreeze <id>` | Show diffs between the finalized snapshot and the current library, then reopen the contest (requires confirmation or `--yes`) |
| `xcpc contest archive <id>` | Archive a contest (marks it read-only and moves it to the archived section; orthogonal to frozen status) |
| `xcpc contest unarchive <id>` | Unarchive a contest, restoring its previous editable/finalized state |
| `xcpc contest audit <id>` | Run a read-only readiness audit across the entire contest (verification freshness, time-limit margin, data volume, solution coverage, and `xcpc-lint`); supports `--markdown <PATH>` to export a report, `--fail-on <none\|error\|warning>` (overrides contest and workspace `[audit]` config), and `--strict` (alias for `--fail-on warning`, cannot be combined with `--fail-on`), exiting with code `1` when the policy fails |
| `xcpc contest verify-external <id> <path>` | Trial-run an external tester submission directory without modifying the workspace (flat or `<dir>/<tester>/<prob>.cpp`). Supports `--auto-build`, `-j/--jobs <N>`, `--markdown <PATH>` |

### 6. Problem Authoring, Import & Export

| Command | Purpose & Key Options |
| :--- | :--- |
| `xcpc package inspect <id>` | Read-only inspection of a problem package: file inventory (including `grader`, `sample_grader`, `grader_headers`), subtask configuration, expanded test cases, and latest verification freshness |
| `xcpc package init <id>` | Generate problem authoring scaffolding without overwriting existing files. Supports `--grader` (functional `grader/`), `--sample-grader` (requires `--grader`; generates `grader/sample_grader.cpp`), `--interactive` (stdio `interactor.cpp`; combines with `--grader` for dual-process mode), `--runs <N>` (multi-run communication), `--subtasks` (OI subtasks) |
| `xcpc package build <ID...>` | Compile components, generate and validate tests, and run the solution matrix (automatically links `grader/grader.cpp` when present). Supports `--strict` (full strict verification, including `sample_grader_compile` gate; rejects `--tests` and `--solutions` with exit code `2`), `--sanitize` (isolated ASan/UBSan check), `--tests <LIST>`, `--solutions <LIST>`, `-j/--jobs <N>`, `--contest <CONTEST>` (apply contest limit overrides and write `build/contests/<CONTEST>/<label>/` required for contest audit, finalization, and OJ export) |
| `xcpc package stress <id> --gen <name>` | Bounded randomized stress testing (supports traditional, interactive, and functional `grader/` problems); saves the first counterexample to `tests/stress-<n>.in`. Supports `--args <TEMPLATE>` (`{i}` / `{seed}`), `--solutions <LIST>`, `--max-iter <N>` (default `100`), `--timeout <S>` (default `30`) |
| `xcpc package verify-external <id> <FILE...>` | Trial-run external `.cpp` solutions in a temporary directory without modifying the workspace. Supports `--auto-build`, `-j/--jobs <N>`, `--markdown <PATH>` |
| `xcpc package adopt <id> <file>` | Atomically adopt an external `.cpp` into `solutions/` and register it in `problem.toml`. Supports `--name`, `--expect <V1,V2>`, `--tag <T1,T2>`, `--main` |
| `xcpc import <target> <FILE...>` | Import external archives: `xcpc` (native source package), `polygon`, or `<plugin>:<importer>`. `xcpc` and `polygon` imports support `--id <SLUG>`, `--group <NAME>`, `--no-auto-group` |
| `xcpc export <format> <problem\|contest\|problems> <ID...>` | Export packages: `xcpc` (native source package), `domjudge` (alias `dj`), `hydro` (alias `hydrooj`), or `<plugin>:<exporter>`. Supports `-o/--output <PATH>`, `--force` (bypass strict verification gate while still requiring built test data), `--with-pdf` (attach Base64 PDF for plugin exporters) |

### 7. Plugins, Offline Tools & MCP

| Command | Purpose & Key Options |
| :--- | :--- |
| `xcpc plugin <list\|install\|uninstall\|enable\|disable\|trust\|export>` | Full plugin lifecycle management; see [Plugin Ecosystem & Development](../plugins/index.md) |
| `xcpc plugin <init\|link\|unlink\|check\|pack\|test>` | Plugin scaffolding, hot-reload linking, static/sandbox checks, and packaging (`init --kind` supports `tool`, `oj`, `template`, `training-pack`, `info-source`, `knowledge-pack`; optional `--vite` generates a TypeScript/Vite scaffold); see [Plugin Development Guide](../plugins/development.md) |
| `xcpc plugin sync-workspace [--trust]` | Install missing plugin repositories and extensions declared in `.xcpc/profile.toml`; pass `--trust` to trust extensions that declare executable permissions |
| `xcpc plugin repo <list\|catalog\|add\|remove>` | Manage decentralized plugin repository (`index.json`) subscriptions and browse catalogs |
| `xcpc tool list` / `xcpc tool run <plugin>:<tool>` | List or run offline tools provided by enabled plugins headlessly; supports `--input key=value` and `--input-json <JSON>` |
| `xcpc mcp` | Start the MCP server over `stdin`/`stdout` (typically with `-w <DIR>` and optional `--read-only`); see [MCP Server Integration](./mcp.md) |

---

## Common Pipeline Examples

These workflows combine subcommands for local environment setup, daily practice, snippet maintenance, and CI pre-contest verification.

### 1. Local C++ Environment Diagnostics, PCH Cache & Editor Setup

```bash
# 1. Inspect local C++ toolchain, debugger, clangd, and port readiness (works without a workspace)
xcpc env doctor

# 2. Build the bits/stdc++.h.gch precompiled header cache using active compile defaults
xcpc env pch build

# 3. Losslessly generate or update VS Code and clangd configs for a target directory
xcpc env setup --editor all --dir ./my-contest
```

### 2. Local Practice, Sample Run, Single-File Bundle & Stress Testing

```bash
# 1. Start the local Competitive Companion listener (exit after receiving one problem)
xcpc practice listen --once

# 2. Or open/create a practice directory by OJ key (never overwrites an existing main.cpp)
xcpc practice open codeforces:1999A

# 3. Inside the problem directory, run samples with zero arguments, sanitize, and bundle to clipboard
xcpc run --sanitize
xcpc run --bundle --copy

# 4. Run stress testing with default main.cpp + stress/brute.cpp + stress/gen.cpp and save hacks to samples
xcpc stress --max-iter 200 --save-to-samples
```

### 3. Daily Training Sync & Upsolving Triage

```bash
# Sync recent submissions and list unsolved Codeforces problems rated Medium to Very hard (3–5)
xcpc sync --platform codeforces
xcpc training submissions --by-problem --unsolved --platform codeforces --min-difficulty 3 --max-difficulty 5
```

### 4. Algorithm Snippet Refactoring, Cascade Verification & TRD Finalization

```bash
# 1. After editing a base snippet, cascade-verify all downstream dependents
xcpc snippet verify modint --cascade

# 2. Bundle into a compact single-file C++ snippet and copy to clipboard
xcpc bundle --snippet ntt --compact --copy

# 3. Run strict pre-contest TRD finalization (all code snippets must be passed)
xcpc trd check regional-2026
xcpc trd freeze regional-2026 --strict
```

### 5. CI Pre-Contest Verification & Export Pipeline

```bash
# 1. Run contest-scoped strict verification and standalone sanitizer checks on all contest problems
xcpc -w ./contest-ws package build prob-a prob-b prob-c --strict --contest icpc-2026
xcpc -w ./contest-ws package build prob-a prob-b prob-c --sanitize

# 2. Verify statement and editorial typesetting with zero errors
xcpc -w ./contest-ws check contest icpc-2026 --json
xcpc -w ./contest-ws check contest icpc-2026 --editorial --json

# 3. Export contest readiness audit report and DOMjudge package
xcpc -w ./contest-ws contest audit icpc-2026 --markdown ./build/audit.md
xcpc -w ./contest-ws export domjudge contest icpc-2026 -o ./build/domjudge
```
