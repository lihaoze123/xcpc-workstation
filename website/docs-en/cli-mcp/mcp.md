---
title: MCP Server Integration
---

# MCP Server Integration

`xcpc mcp` provides a native [Model Context Protocol (MCP)](https://modelcontextprotocol.io/) server over standard input/output (`stdio`, newline-delimited JSON-RPC 2.0), supporting protocol versions `2025-11-25`, `2025-06-18`, `2025-03-26`, and `2024-11-05`.

Once connected, external MCP-compatible AI clients (such as Claude Desktop, Cursor, or Codex) can query training analytics and local VP sessions, curate notes and Algorithm Snippets, compose Team Reference Documents (TRDs), and search your problem library, compose contests, compile and diagnose Typst statements, inspect rendered page images, and run Problem Authoring & Export verification through structured tool calls. If you prefer a side-by-side experience directly inside the desktop app with zero MCP setup, use the [Built-in AI Assistant](./builtin-ai.md).

---

## Client Configuration

Install the CLI under **Settings → Toolchain & Environment → Command Line and MCP**. Open a workspace and select **Copy Config**. The generated JSON uses the absolute executable path and includes `--read-only` for read-only workspaces. In the examples below, use the actual executable path or add its directory to `PATH`, and replace the workspace path. See [Installation](../getting-started/installation.md).

=== "Claude Desktop"

    Edit the Claude Desktop configuration file (macOS: `~/Library/Application Support/Claude/claude_desktop_config.json`; Windows: `%APPDATA%\Claude\claude_desktop_config.json`; Linux: `~/.config/Claude/claude_desktop_config.json`):

    ```json
    {
      "mcpServers": {
        "xcpc": {
          "command": "xcpc",
          "args": ["-w", "/path/to/your/workspace", "mcp"]
        }
      }
    }
    ```

=== "Cursor"

    Create `.cursor/mcp.json` in your project root (or configure it in Cursor's global MCP settings):

    ```json
    {
      "mcpServers": {
        "xcpc": {
          "command": "xcpc",
          "args": ["-w", "/path/to/your/workspace", "mcp"]
        }
      }
    }
    ```

=== "Codex"

    Add the following to `~/.codex/config.toml`:

    ```toml
    [mcp_servers.xcpc]
    command = "xcpc"
    args = ["-w", "/path/to/your/workspace", "mcp"]
    ```

!!! tip "Read-Only Mode (`--read-only`)"
    If you only want an AI assistant to read the library, review statements, inspect rendered pages, audit a contest, or analyze training metrics without modifying any files, add `"--read-only"` to `args`:

    ```json
    "args": ["-w", "/path/to/your/workspace", "--read-only", "mcp"]
    ```

    In `--read-only` mode, all write and build-execution tools (such as `write_problem`, `export_pdf`, `build_package`, `write_snippet`, and `set_training_status`) are blocked at the Core layer with error code `read_only`. `manage_groups` permits only `action: "list"`, `run_external_solution` permits only `auto_build: false`, and `stress_practice` is allowed only when `save_hack` is omitted and `save_to_samples` is not `true`.

---

## Security Boundaries

All security boundaries are enforced inside the Rust Core rather than relying on client-side prompt instructions:

1. **No Unfreeze via MCP**:
   - `unfreeze_contest` and `unfreeze_trd` are **never exposed** as MCP tools (invoking them returns JSON-RPC `-32602` unknown tool error).
   - Once finalized, a contest or TRD is strictly read-only. Reopening requires explicit human confirmation in the desktop UI or via `xcpc contest unfreeze` / `xcpc trd unfreeze` in a terminal.
2. **Workspace Path Sandbox & Write Allowlist**:
   - All file writes use temporary files followed by atomic rename to prevent partial-write corruption.
   - Path traversal (`..` or symlinks escaping the workspace root) is rejected. `write_problem` and `write_snippet` accept only allowlisted relative paths (such as `problem.toml`, `statement*.md`, `editorial.md`, `samples/*`, `solutions/*`, `generators/*`, `tests/*`, `checker.cpp`, `validator.cpp`, `interactor.cpp`, `grader/grader.{cpp,17.cpp,20.cpp,23.cpp}`, `grader/sample_grader.{cpp,17.cpp,20.cpp,23.cpp}`, `grader/<name>.{h,hpp}`, etc.).
   - `bundle_code` is strictly sandboxed to paths inside the workspace or snippet slugs and cannot read arbitrary host files.
   - `import_polygon` enforces `.zip` extensions, Zip Slip checks, and uncompressed size limits, and refuses to overwrite an existing problem slug.
3. **Concurrent Write Conflict Detection & Reference Protection**:
   - `write_problem` accepts an optional `expected_hash` (SHA-256) and returns `conflict` instead of overwriting if the file was modified externally on disk.
   - `batch_delete_problems` automatically skips problems referenced by unfinalized contests and reports `problem_referenced`.

---

## Built-in Guide Resources (MCP Resources)

`xcpc mcp` embeds core statement and tool-ordering conventions in `initialize.instructions` and exposes 5 on-demand Markdown guides via standard MCP `resources/list` and `resources/read` (available even without installing Skills):

| Resource URI | Contents |
| :--- | :--- |
| `xcpc://guides/statement-format` | Statement & editorial Markdown rules (no H1 title, recognized `##` headings, `samples/01.{in,ans}` convention, math, local images, interactive/grader/subtasks sections) |
| `xcpc://guides/problem-toml` | Complete `problem.toml` schema reference (metadata, limits, sources, template options, `[package]`, `[[subtask]]`, `[[test]]`, `[solutions.*]`) |
| `xcpc://guides/package-workflow` | Canonical authoring & local judge workflow (`write_problem` before `init_package`, debug/stress iteration, strict verify gates) |
| `xcpc://guides/contest-and-templates` | Contest live references, overrides, templates, readiness audit, freezing/archiving, and OJ package export |
| `xcpc://guides/training-and-vp` | Post-contest VP review, training dashboard & practice queue, self-rated difficulty (1–5), incremental problem sheets, domain proficiency, and note/snippet capture (post-contest review & planning only) |

---

## Complete MCP Tool Reference (72 Tools)

The tables below list all 72 tools exposed by `xcpc mcp`, grouped by functional domain. The **Read-Only** column reflects each tool's `readOnlyHint` annotation and `--read-only` policy.

### 1. Typesetting, Preview & Templates (6 Tools)

| Tool Name | Read-Only | Description & Core Parameters |
| :--- | :---: | :--- |
| `compile_and_diagnose` | Yes | Compile a problem, contest, or TRD (`target: "problem" \| "contest" \| "trd"`, `id`, optional `book: "statements" \| "editorial"`, `language`); returns compile errors, `xcpc-lint` diagnostics, page count, and overflow page numbers |
| `render_page_png` | Yes | Render a specified page as Base64 PNG for visual inspection (`target`, `id`, optional `book`, `language`, `page` default `1`, `scale` default `1.5`) |
| `export_pdf` | No | Compile and export a problem, contest, or TRD PDF into the workspace (`target`, `id`, optional `book`, `language`, `output`); does not write if compile or lint errors exist |
| `list_templates` | Yes | List workspace Typst templates (`templates/*.typ`), parsed declarative `#let schema` fields, and installable built-in preset seeds |
| `add_template` | No | Install a built-in preset (`preset: "olymp-classic" \| "cnoi-classic" \| "minimal" \| "trd-compact" \| "trd-book"`, optional `name`) into `templates/` without overwriting existing files |
| `set_template_options` | No | Update template selection and namespaced options (`scope: "workspace" \| "contest" \| "problem"`, optional `id`, `template`, `options`) |

### 2. Problem Library Search & Management (7 Tools)

| Tool Name | Read-Only | Description & Core Parameters |
| :--- | :---: | :--- |
| `search_problems` | Yes | Search problem metadata summaries by keyword, tags, difficulty range (1–5), platform, or group (`query`/`text`, `tags`, `difficulty_min`, `difficulty_max`, `platform`, `group`, `ungrouped`) |
| `get_problem` | Yes | Read problem metadata, full `statement*.md` / `editorial.md` text with SHA-256 hashes, samples, and `solutions/` file inventory (`id`) |
| `write_problem` | No | Atomically create or update allowlisted problem files (`id`, `files`, optional `expected_hash` for optimistic concurrency); call this first to create `problem.toml` for a new problem; returns lightweight static lint `warnings` when writing statement/metadata/sample files |
| `duplicate_problem` | No | Duplicate a problem directory to a new slug (`source_id`, `new_id`, optional `title`), preserving `problem.toml` comments and unknown fields |
| `manage_groups` | Varies | Manage persistent groups (`action: "list" \| "create" \| "rename" \| "delete" \| "reorder"`, with `name`/`new_name`/`order` as needed); only `list` is allowed under `--read-only` |
| `batch_update_problems` | No | Batch-update group, tags, and difficulty across multiple problems (`ids`, optional `group`, `tags_add`, `tags_remove`, `difficulty`: 1–5, `null` clears) |
| `batch_delete_problems` | No | Batch-delete problems (`ids`), automatically skipping problems referenced by unfinalized contests |

### 3. Contest Composition, Overrides & Finalization (6 Tools)

| Tool Name | Read-Only | Description & Core Parameters |
| :--- | :---: | :--- |
| `get_contest` | Yes | Lists all contests when `id` is omitted; when `id` is provided, returns contest metadata, finalized status, per-problem overrides, compiled page ranges, and difficulty/tag statistics |
| `compose_contest` | No | Create or update a contest's ordered problem list (`A..Z`, up to 26 problems) and metadata (`id`, `problems`, optional `name`, `location`, `date`, `author`, `language`, `template`, `show-metadata`, `cover`, `blank-pages`) |
| `set_override` | No | Set or clear per-problem metadata overrides within a contest (`contest`, `label`, `fields: { title, limits, show-metadata, options }`) |
| `freeze_contest` | No | Validate, export snapshot PDFs, and finalize a contest into a read-only archive (`id`); rejects if compile or lint errors exist |
| `archive_contest` | No | Mark a contest as archived (read-only, orthogonal to frozen status; `id`) |
| `unarchive_contest` | No | Remove the archived flag and restore the contest's previous state (`id`) |

### 4. Problem Authoring, Verification & Package Exchange (11 Tools)

| Tool Name | Read-Only | Description & Core Parameters |
| :--- | :---: | :--- |
| `inspect_package` | Yes | Read-only package overview: file inventory (including `grader`, `sample_grader`, `grader_headers`), interactive/multi-run/OI subtask config, expanded tests, verification freshness, gate status, and next-step guidance (`id`) |
| `inspect_test_case` | Yes | Safely inspect a test case's generator command, byte size, line count, and bounded head/tail preview (`id`, `test`, optional `head_lines`, `tail_lines`) without flooding context |
| `init_package` | No | Generate problem authoring scaffolding inside an existing problem directory (`problem.toml` must exist first) without overwriting existing files (`id`, optional `grader`, `sample_grader`, `interactive`, `runs`, `subtasks`) |
| `build_package` | No | Compile components and run the test matrix (automatically links `grader/grader.cpp`; `verify` includes `sample_grader_compile` gate; `id`, `mode: "debug" \| "verify" \| "sanitize"`, optional `tests`, `solutions`, `jobs`, `contest`) |
| `stress_package` | No | Bounded randomized stress testing (supports traditional, interactive, functional `grader/`, and multi-run problems); writes the first counterexample to `tests/stress-<n>.in` (`id`, `gen`, optional `args`, `solutions`, `max_iter`, `timeout`) |
| `audit_contest` | Yes | Read-only contest readiness audit aggregating verification freshness, time-limit margins, data volume, solution coverage, and `xcpc-lint` risk flags (`id`, optional `fail_on: "none" \| "error" \| "warning"` overriding contest and workspace `[audit]` config, `strict: true` as an alias for `fail_on: "warning"` that cannot be combined with `fail_on`); `ok` reflects `policy_result.passed` |
| `run_external_solution` | Yes | Trial-run external `.cpp` files or a tester directory in a temporary folder without polluting the workspace (`target: "problem" \| "contest"`, `id`, `path`/`paths`, optional `auto_build`, `jobs`); `auto_build: true` is rejected under `--read-only` |
| `import_polygon` | No | Import a Polygon problem or contest `.zip` archive (`zip_path`, optional `id`, `group`, `no_auto_group`) |
| `export_oj_package` | No | Export a minimal DOMjudge / Hydro `.zip` package (`format: "domjudge" \| "hydro"`, `target: "problem" \| "contest" \| "problems"`, `id`/`ids`, optional `output`, `force`) |
| `export_xcpc_package` | No | Export a lossless source-only XCPC native package `.xcpc.zip` (`target: "problem" \| "contest" \| "problems"`, `id`/`ids`, optional workspace `output`) |
| `import_xcpc_package` | No | Import an XCPC native package `.xcpc.zip` (`zip_path`, optional `id`, `group`, `no_auto_group`) |

### 5. Training Dashboard, Post-Contest Review & Personal Records (19 Tools)

| Tool Name | Read-Only | Description & Core Parameters |
| :--- | :---: | :--- |
| `get_training_dashboard` | Yes | Read aggregated training analytics combining `oj_sync.db` and the current workspace (`window: "30d" \| "90d" \| "year" \| "all"`, optional `heatmap_year`, `tag_min_difficulty`) |
| `set_training_status` | No | Append a manual status update to `training/logs.jsonl` and return the derived status (`problem_id`, `status`, optional `platform` + `source_id`); address a VP problem as `board:<contest-id>/<label>` |
| `ingest_problem` | No | Add an external OJ problem to the workspace library by URL or `(platform, problem_key)`, deduplicating automatically and filling metadata (optional `id`, `title`, `tags`, `difficulty`, `initial_status`; the platform-native difficulty only goes to `[[source]].difficulty`) |
| `log_training_record` | No | Append a manual training entry (linked to a workspace problem or standalone external/offline record) |
| `get_training_progression` | Yes | Read full-history algorithm skill tree 0–100 proficiency, active problem sheets, concrete recommended problems (`recommended_problems`), and milestone achievement progress (optional `preset`) |
| `set_skill_status` | No | Atomically set or clear a skill tree node's manual status in `training/skill-states.toml` (`node_id`, `status: "auto" \| "learning" \| "proficient"`) |
| `set_domain_skill_status` | No | Batch-update manual proficiency overrides for an entire algorithm domain (`domain_id` such as `intro`/`basic`/`ds`/`graph`, `status: "auto" \| "learning" \| "proficient"`), atomically written to `training/skill-states.toml`; blocked under `--read-only` |
| `list_problem_sheets` | Yes | List all active problem sheets (built-in, plugin, and workspace) with completion progress and attribution summaries |
| `get_problem_sheet` | Yes | Read full sections, per-problem AC statuses, and attribution/license metadata for one active problem sheet (`sheet_id`) |
| `upsert_problem_sheet` | No | Validate and atomically write a workspace problem sheet to `training/sheets/<id>.toml` (`id`, `name`, optional `description`, `attribution`, `sections`); blocked under `--read-only` |
| `add_problem_sheet_item` | No | Incrementally append items to a workspace custom problem sheet without overwriting existing items (`sheet_id`, `section_id`, required non-empty `items` array with `platform`+`problem_key` or `problem_id` plus optional `title`/`url`/`required`/`note`; optional `section_name` and `section_skill_nodes` to create the section if missing); blocked under `--read-only` |
| `get_oj_platforms_metadata` | Yes | Read-only list of discovered `oj_source` plugins with their declared native `[difficulty]`, effective `[rating]`, and `[oj]` metadata (native difficulty is a reference only) |
| `set_training_difficulty` | No | Set or clear your own difficulty for training problems (`keys` such as `codeforces:1999a` or `board:<contest>/<label>`; `difficulty`: 1 very easy … 5 very hard, `null` clears), written to the workspace `training/difficulty.toml`; blocked under `--read-only` |
| `get_practice_view` | Yes | Read-only snapshot of the current workspace's practice queue (no parameters), returning active and historical VP groups (`vp_groups`), contest groups (`contest_groups`), loose to-do items (`loose`), completed items (`done`), derived contests, and custom groups |
| `bind_practice` | No | Bind or unbind a VP contest or individual problem labels to OJ URLs (required `contest_id`, at least one of `contest_url` or `problems: [{ label, url }]`; `""` unbinds), atomically written to `training/bindings.json`; blocked under `--read-only` |
| `list_training_submissions` | Yes | Search synced OJ submissions and local records (optional `by_problem` default `false`, `unsolved_only` default `false`, `platform`, `verdict`, `min_difficulty` 1–5, `max_difficulty` 1–5, `tag`, `search`, `limit` default `50` max `200`, `offset` default `0`) |
| `list_upcoming_contests` | Yes | List upcoming and running contests across enabled OJ platforms (optional `platform`, `include_finished` default `false`) |
| `run_practice` | Yes | Compile and run a local practice solution against disk samples or inline cases, returning per-case verdicts and timings (`source_file`, optional `practice_dir`, `samples_dir`, `problem`, `inline_cases`, `checker`, `time_limit_ms`, `memory_limit_mb`, `std`, `sanitize`, `use_pch`, `define_local`, `compiler`) |
| `stress_practice` | Varies | Run bounded randomized stress testing inside a local practice directory comparing `solution` against `brute` (`practice_dir`, `solution`, `brute`, `generator`, optional `gen_args`, `checker`, `max_iterations`, `timeout_secs`, `time_limit_ms`, `memory_limit_mb`, `std`, `sanitize`, `use_pch`, `define_local`, `save_hack`, `save_to_samples`, `compiler`); annotated `readOnlyHint: false`, and allowed under `--read-only` only when `save_hack` is omitted and `save_to_samples` is not `true` |

### 6. Algorithm Snippets & Team Reference Document (TRD) (8 Tools)

| Tool Name | Read-Only | Description & Core Parameters |
| :--- | :---: | :--- |
| `search_snippets` | Yes | Search Algorithm Snippets by keyword, tag, verification status (`unverified`/`passed`/`failed`/`stale`), or formula-only flag (`formula_only`) |
| `get_snippet` | Yes | Read full snippet metadata, `code.hpp`, `notes.md`, test files, dependency DAG, reverse references, cumulative short hash, and verification report (`slug`) |
| `write_snippet` | No | Atomically create or update snippet metadata and allowlisted files (`slug`, metadata fields, and `files`) |
| `verify_snippet` | No | Compile and run three-source snippet verification (`self`/`problem`/`library_checker`) for a single snippet, downstream dependents (`cascade: true`), or the entire library (`all: true`); leaves snippet sources untouched but writes verification reports to `.xcpc/snippet-verify/<slug>.json` and is rejected under `--read-only` |
| `bundle_code` | Yes | Expand a snippet `slug`, workspace-relative `path`, or inline `source` into a single self-contained C++ file (optional `include_dirs`, `compact`), strictly sandboxed within the workspace |
| `get_trd` | Yes | Lists all TRDs when `id` is omitted; when `id` is provided, returns chapter layout, finalized status, and preflight diagnostics |
| `compose_trd` | No | Create or update TRD chapters and metadata (`id`, `chapters`, optional `name`, `author`, `date`, `template`); rejects edits to finalized TRDs |
| `freeze_trd` | No | Validate, export PDF, archive source and template snapshots, and finalize a TRD (`id`, optional `strict: true` requiring all code snippets to pass verification) |

### 7. Info Hub, Offline Wiki & Notes (15 Tools)

All `info_*`, `wiki_*`, `list_notes`, and `read_note` tools are strictly read-only: they query the local `<dataDir>/info.db`, `<dataDir>/board_cache/`, `<dataDir>/wiki_index.db`, `<workspace>/training/vp/`, and workspace `notes/` stores without modifying sources or knowledge packs or initiating unauthorized network requests, and remain available under `--read-only`. `write_note` is blocked under `--read-only`.

| Tool Name | Read-Only | Description & Core Parameters |
| :--- | :---: | :--- |
| `info_list_sources` | Yes | List configured native and plugin information sources (name, kind, enabled status, last sync time; optional `kind: "feed_url" \| "nav_url" \| "declarative_feed" \| "plugin_feed" \| "plugin_nav" \| "xcpcio_board" \| "clics_board" \| "srk_board" \| "local_board" \| "plugin_board"`, `enabled_only`) |
| `info_list_items` | Yes | List cached dynamic feed item summaries (omits full Markdown body to keep context compact; optional `source_id`, `unread_only`, `starred_only`, `query` for FTS5 search, `limit` default 20, max 100) |
| `info_get_item` | Yes | Look up a single feed item by `id` (`<source_id>::<stable_item_key>`), returning full metadata and sanitized Markdown `content_md` |
| `info_list_nav` | Yes | Return aggregated directory categories (including `layout`, `column_labels`), entries (including `url`, `copy_value`, `copy_label`, `meta`, `note`, `detail`), personal entries, and pinned markers (optional `category`, `query`, `pinned_only`) |
| `info_list_boards` | Yes | Search indexed contest scoreboards (title, year, browse group and short name, problem count, local cache status; optional `source_id`, `query`, `year`, `group` (a type such as `ICPC`), `cached_only`, `limit` default 20, max 100). Never performs network requests |
| `info_get_board_summary` | Yes | Read-only offline summary of a locally cached contest scoreboard: Gold/Silver/Bronze medal cutoff lines, per-problem solve statistics and First Bloods, and top or filtered team/organization rankings (required `contest_id`; optional `team_query`, `org_query`, `group_filter`, `rule_set: "original" \| "icpc" \| "ccpc2026"`, `cutoff_minutes`, `apply_freeze`, `top_n` default 10, max 50). Returns `not_cached` if standings payload is not cached locally |
| `info_list_vp_sessions` | Yes | List local Virtual Participation (VP) history including contest title, team name, final rank/medal, solved count, and penalty (optional `contest_id`, `limit` default 20, max 100) |
| `info_get_vp_detail` | Yes | Aggregate full post-contest review detail for a VP session (required `session_id`, optional `group_filter` such as `official`/`unofficial`/`girl`), returning submission runs, per-problem WA counts and penalty, stuck intervals, field solve rates, medal-line gaps, and recommended upsolve order |
| `wiki_search` | Yes | Three-layer hybrid search over locally mounted offline algorithm wikis (required `query`; optional `pack_id`, `skill_node_id`, `limit` default 8). Returns one hit per page with lightweight metadata and a ≤180-character excerpt (`doc_uid`, `title`, `heading_path`, `section_id`, `est_tokens`, plus `match_kind` — `title` / `heading` / `body` — and `more_matches`, the other matching sections of the page) — never full article bodies |
| `wiki_get_toc` | Yes | Retrieve an article's title, license attribution, linked `skill_nodes`, and full H2/H3 table of contents with per-section `est_tokens` and `code_languages` (`doc_uid`) |
| `wiki_get_section` | Yes | Fetch a single H2/H3 section on demand (`doc_uid`, `section_id`; optional `include_intro` default `true`, `code_lang` such as `"cpp"` / `"none"` to filter multi-language tabs, `max_chars` character cap) |
| `wiki_resolve_skill` | Yes | One-stop resolution from a Skill Tree `skill_node_id` to linked offline wiki outlines, active workspace proficiency, and matching workspace `snippets/` paths |
| `list_notes` | Yes | List the workspace's notes (`notes/*.md`) newest first with body, inline tags, and links (optional `query` body substring, `tag`, `link` — `<kind>:<target>`, `contest:<contest>` for a whole VP round, or a bare target — and `limit` default 50) |
| `read_note` | Yes | Read one note by ID (its file stem under `notes/`) |
| `write_note` | No | Create (omit `id`) or overwrite a note's body by `id`, atomically; tags are written inline (`#tag`), `links` replaces the note's links when given, and unknown frontmatter fields are kept; unavailable under `--read-only`; there is no delete tool |

---

## Next Steps

- Pair MCP with the official Skills so AI agents follow standardized engineering workflows: [Official AI Skills Guide](./skills.md)
- Reference headless CLI commands and exit codes: [CLI Reference](./cli.md)
