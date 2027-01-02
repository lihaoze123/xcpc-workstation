---
title: Configuration File Reference
---

# Configuration File Reference

XCPC Workstation uses an **open directory as the single source of truth**. Practice metadata, notes, training configurations, Algorithm Snippets, Team Reference Document (TRD) handbooks, and authoring files are all stored as human-readable TOML, JSON, or Markdown files suited for Git version control and manual review. This page places **competitor & general configurations first**, followed by authoring and publishing files.

> **Preserving unknown fields and comments**: Core writes to `workspace.toml`, `problem.toml`, `contest.toml`, `snippet.toml`, `trd.toml`, `ai.toml`, `theme.toml`, `.xcpc/profile.toml`, `.xcpc/info.toml`, and `practice/**/meta.toml` use atomic persistence (temporary file + rename) while preserving hand-written comments and unknown fields.

---

## Workspace Directory Layout & Multi-Machine Git Sync

XCPC Workstation uses a **global baseline + workspace override** storage model: your machine-local `<dataDir>` always serves as the default baseline, and matching files inside an open workspace take precedence. Only portable, credential-free, path-independent data is written into a workspace; secrets (OS keychain), machine-specific absolute paths, and rebuildable caches stay strictly local.

```text
<workspace>/
├── workspace.toml                  # Workspace root marker & shared typesetting config
├── .gitignore                      # New workspaces ignore only build/ and .xcpc/cache/
├── .xcpc/                          # Portable workspace personal config (Git-trackable)
│   ├── profile.toml                # Practice layout, appearance/sidebar, public OJ handles, extensions
│   ├── info.toml                   # Custom feeds/sources & custom directory entries
│   ├── theme.toml                  # Optional: custom color/typography overrides layered over global theme.toml
│   └── cache/                      # Machine-local derived cache (always ignored by .gitignore)
│       └── thumbs/                 # Asset thumbnail cache
├── practice/
│   ├── template.cpp                # Optional: workspace C++ skeleton (overrides global template)
│   └── ...                         # Per-problem practice folders (meta.toml, main.cpp, samples/, stress/)
├── training/
│   ├── logs.jsonl                  # Append-only manual training log
│   ├── bindings.json               # Local VP to OJ contest bindings
│   ├── difficulty.toml             # 5-tier self-rated difficulty
│   ├── progression.toml            # Skill tree, sheets & achievement customization
│   ├── skill-states.toml           # Manual skill node overrides
│   ├── practice-groups.json        # Custom practice groups
│   ├── sheets/*.toml               # Custom workspace problem sheets
│   └── vp/                         # Portable local VP sessions & run timelines (one JSON per session)
│       └── <session_id>.json
├── notes/                          # Timeline Rich Notes (<id>.md & notes/assets/)
├── snippets/                       # Algorithm Snippets (snippets/<slug>/)
├── trds/                           # Team Reference Documents (trds/<id>/)
├── templates/                      # Workspace Typst templates & preamble.typ
├── problems/                       # Problem library (problems/<slug>/)
└── contests/                       # Contests & frozen snapshots (contests/<id>/)
```

### Multi-Machine Git Sync Guide

1. **Automatic Activation & Clean Authoring Repos**:
   - Personal workspaces created via **Quick Start** or **New Workspace → Practice & Training** automatically create and activate `.xcpc/profile.toml`. Multi-author contest repositories created via **Authoring & Publishing** or `xcpc init` do not create `.xcpc/` personal config by default.
   - Toggle workspace config persistence anytime in **Settings → Workspace** (**Save personal settings in this workspace (`.xcpc/`)**). If an older `.gitignore` ignores all of `.xcpc/`, change that line to `.xcpc/cache/` to track personal settings in Git.
2. **Cloning on a New Machine**:
   - Open your cloned workspace to restore VP history (`training/vp/*.json`), your C++ skeleton (`practice/template.cpp`), practice path templates, appearance/sidebar preferences, public OJ handles, and custom feeds automatically.
   - When `.xcpc/profile.toml` lists extensions not yet installed on this machine, XCPC Workstation **never installs executable plugins silently** — it prompts to install missing extensions in one batch after a single trust confirmation. In headless or terminal environments, run `xcpc plugin sync-workspace` (pass `--trust` for extensions declaring executable permissions).
3. **Strictly Local (Never Written to the Workspace)**:
   - OJ login cookies, AI provider API keys (OS keychain / `<dataDir>/ai/credentials.json`), external `root_dir`, custom `editor_command`, compiler overrides, window geometry, and rebuildable cache databases (`<dataDir>/{oj_sync.db, info.db, wiki_index.db, board_cache/, plugins/}`) remain strictly machine-local.

### `.xcpc/profile.toml`, `.xcpc/info.toml`, and `training/vp/<session_id>.json`

- **`.xcpc/profile.toml`**: Stores portable personal preferences by section; every field is optional and falls back to your global `<dataDir>` baseline when omitted:
  - `[practice]`: `path_template_contest`, `path_template_single`, `path_template_vp`, `source_file_template`, `companion_enabled`, `companion_ports`, `companion_action`, `editor_preset`, and `[practice.platform_aliases]`;
  - `[appearance]`: `theme_preset`, `language`, `nav_order`, `nav_hidden`, `practice_group_by`, `library_group_by`, `ai_enabled`, `ai_mode`;
  - `[accounts]`: Public OJ handles only (never cookies);
  - `[extensions]`: `[[extensions.repos]]` (custom repositories) and `[[extensions.plugins]]` (extension IDs and enabled state).
- **`.xcpc/info.toml`**: Stores manually configured remote feeds/sources (`[[sources]]`, excluding local-path `local_board` entries and fetch caches) and custom directory entries (`[[custom_nav]]`), synced idempotently by stable `id` into the local search index when the workspace opens. Exporting to `.xcpc/info.toml` automatically scrubs embedded URL credentials, sensitive query parameters, and secret JSON fields in `config_json` with `[REDACTED]`.
- **`training/vp/<session_id>.json`**: One pretty-printed JSON file per local VP session storing `id`, `contest_id`, `contest_title`, `team_name`, `started_at`, `ended_at`, `elapsed_seconds`, `apply_freeze`, `rule_set`, final summary fields, and `runs` sorted deterministically by `(timestamp_seconds, id)` for clean Git diffs.

---

## 1. `<dataDir>/practice.toml` (Global Practice & Receiver Baseline)

Located in the user's global data directory at `<dataDir>/practice.toml` (optional, stored outside the workspace and never committed to Git). Serves as the machine-local baseline; when a workspace activates `.xcpc/profile.toml` or provides `practice/template.cpp`, portable fields and the code skeleton override this baseline (machine-specific paths `root_dir` and `editor_command` remain strictly local). Managed via **Settings → Practice** in the desktop app and shared with the `xcpc practice`, `xcpc run`, and `xcpc stress` CLI commands.

### Fields

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `root_dir` | `string` | No | `<workspace>/practice` | Optional external practice root directory (supports leading `~`, e.g. `"~/cp"`); defaults to `<workspace>/practice` when unset. |
| `path_template_contest` | `string` | No | `"{platform}/{contest}/{index}"` | Subdirectory template for contest-scoped problems. |
| `path_template_single` | `string` | No | `"{platform}/{id}"` | Subdirectory template for standalone problems. |
| `path_template_vp` | `string` | No | `"vp/{contest}/{index}"` | Subdirectory template for local VP problems. |
| `source_file_template` | `string` | No | `"main.cpp"` | Generated C++ filename template inside each problem directory (supports placeholders such as `{index}.cpp` or `{id}.cpp`). |
| `[platform_aliases]` | `table` | No | Built-in short names | Map from canonical platform names to short directory names (e.g. `codeforces = "cf"`, `atcoder = "atc"`). |
| `skeleton_default` | `string` | No | Built-in template | Global default C++ skeleton supporting `{{title}}`, `{{url}}`, `{{platform}}`, `{{id}}`, and `{{date}}`. |
| `[skeleton_by_platform]` | `table` | No | `{}` | Per-platform C++ skeleton overrides (keyed by platform name or alias). |
| `companion_enabled` | `bool` | No | `false` | Whether the desktop Competitive Companion browser capture listener is enabled. |
| `companion_ports` | `u16[]` | No | `[10043]` | Localhost-only (`127.0.0.1`) listening ports for the receiver. |
| `companion_action` | `string` | No | `"notify"` | Action after receiving a problem: `"notify"`, `"open"` (open in floating practice window), or `"editor"` (open in external editor). |
| `editor_preset` | `string` | No | `"vscode"` | External editor preset: `"vscode"`, `"cursor"`, `"nvim"`, `"clion"`, or `"custom"`. |
| `editor_command` | `string` | No | `""` | Custom editor command template when `editor_preset = "custom"` (supports `{file}` and `{dir}`). |

### Minimal Example

```toml
root_dir = "~/cp"
source_file_template = "main.cpp"
companion_enabled = true
companion_ports = [10043]
companion_action = "open"
editor_preset = "vscode"
```

---

## 2. `practice/**/meta.toml` (Per-Problem Practice Metadata)

Located inside each local practice directory (e.g. `practice/codeforces/1999/A/meta.toml`). Created and updated automatically by Competitive Companion ingestion, `xcpc practice new` / `xcpc practice open`, or the floating practice window; unknown fields are preserved on round-trips.

### Fields

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `title` | `string` | No | `""` | Problem title. |
| `url` | `string` | No | — | Problem URL. |
| `platform` | `string` | No | `""` | Platform identifier (e.g. `"codeforces"`, `"atcoder"`, `"luogu"`). |
| `contest` | `string` | No | — | Contest identifier (used by the floating practice window's `Ctrl+Tab` contest switcher). |
| `index` | `string` | No | — | Problem index inside the contest (e.g. `"A"`, `"B"`). |
| `problem_key` | `string` | No | `""` | Canonical training problem key (e.g. `"codeforces:1999a"`) linking with Training and Notes. |
| `time_limit_ms` | `u32` | No | `2000` | Time limit in milliseconds. |
| `memory_limit_mb` | `u32` | No | `256` | Memory limit in MiB. |
| `checker` | `string` | No | `"wcmp"` | Sample checker: any of the 9 built-in `testlib.h` checkers (`wcmp`, `ncmp`, `fcmp`, `lcmp`, `rcmp4`, `rcmp6`, `rcmp9`, `yesno`, `nyesno`) or a custom `testlib.h` source file path relative to the problem directory or absolute. |
| `source_file` | `string` | No | `"main.cpp"` | Effective C++ source filename inside the directory. |
| `cpp_std` | `string` | No | Inherits global | Per-problem C++ standard override: `"c++17"`, `"c++20"`, or `"c++23"`. |
| `define_local` | `bool` | No | Inherits global | Per-problem `-DLOCAL` macro toggle. |
| `extra_flags` | `array<string>` | No | Inherits global | Per-problem extra compile flag tokens; rejects shell metacharacters and control characters. |
| `use_pch` | `bool` | No | `true` | Per-problem `bits/stdc++.h.gch` precompiled header toggle. |
| `elapsed_seconds` | `u64` | No | `0` | Accumulated stopwatch time in seconds. |
| `created_at` / `updated_at` | `string` | No | `""` | Creation and last-updated timestamps (RFC 3339). |

When any of `cpp_std`, `define_local`, `extra_flags`, or `use_pch` is omitted, it inherits from `<dataDir>/prefs.json` and then falls back to factory defaults (`c++20`, `-DLOCAL` enabled, empty extra flags, and `use_pch = true`). Every token in `extra_flags` is validated to reject whitespace, shell metacharacters, and control characters.

---

## 3. `notes/<id>.md` (Notes)

Located under the workspace's `notes/`, one Markdown file per note; the file stem is the note's ID. Notes created by the app are named after their creation time (`YYYYMMDD-HHmmss.md`), and pasted images go to `notes/assets/`.

### Frontmatter Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `created` | `string` | No | Creation time (ISO-8601). When absent, the time in the file name is used, then the file's modification time. |
| `updated` | `string` | No | Time of the last edit (ISO-8601), updated by the app on save. |
| `links` | `table` | No | Linked objects; each list holds strings and may be omitted: `problems` (`board:<contest>/<label>` or `<platform>:<key>`), `vps` (VP session IDs), `wikis` (wiki `doc_uid`s), `skills` (skill node IDs), `snippets` (snippet slugs). |

Tags are written inline in the body (`#tag`, outside code and math); an existing frontmatter `tags` field is read as well but never written by the app. Any other field is kept as it is on save. See [Notes](../notes/index.md).

---

## 4. `training/difficulty.toml` (Self-Rated Training Difficulty)

Located at `training/difficulty.toml` (optional, Git-tracked). Records the 5-tier difficulty you assign to training problems (practice problems, synced OJ problems, VP problems). Written atomically by the desktop app, `xcpc training difficulty`, or MCP `set_training_difficulty`, preserving comments and other entries.

### Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `[problems]` | `table` | No | Keys are lowercase training keys (`<platform>:<problem_key>`, or `board:<contest>/<label>` for VP problems); values are `1`–`5` (`1` very easy … `5` very hard). |

### Example

```toml
[problems]
"codeforces:1999a" = 2
"atcoder:abc350_g" = 5
"board:icpc-2025-shanghai/c" = 4
```

---

## 5. `training/bindings.json` (Local VP to OJ Contest Bindings)

Located at `training/bindings.json` (optional, Git-tracked). Links a local VP board contest to an online judge contest (such as Codeforces Gym or QOJ) so OJ sync records automatically mark post-contest upsolves.

### Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `contests` | `object` | No | Map keyed by board contest ID. |
| `contests.<board_id>.url` | `string` | Yes | Bound OJ contest URL. |
| `contests.<board_id>.problems` | `object` | No | Map from board problem label (e.g. `"A"`) to `{ url, platform?, id?, manual? }` (`manual = true` preserves user-set row bindings when re-binding the contest). |

### Example

```json
{
  "contests": {
    "icpc-2025-shanghai": {
      "url": "https://qoj.ac/contest/1817",
      "problems": {
        "A": { "url": "https://qoj.ac/problem/9601", "platform": "qoj", "id": "9601" }
      }
    }
  }
}
```

---

## 6. `training/logs.jsonl` (Manual Training Log)

Located at `training/logs.jsonl` (optional, Git-tracked). An append-only JSON Lines file where each line is a standalone JSON object recording manual training status updates or offline/external practice entries; merged at runtime with `<dataDir>/oj_sync.db`.

### Fields

Each line must specify at least one of `problem_id`, a valid `source` (non-empty `platform` and `id`), or `title`.

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `at` | `string` | Yes | RFC 3339 UTC timestamp (e.g. `"2026-11-20T14:30:00Z"`). |
| `status` | `string` | Yes | Training status: `"todo"`, `"attempted"`, `"ac"`, `"upsolved"`, or `"clear"` (removes manual override). |
| `problem_id` | `string` | No | Associated workspace problem slug ID. |
| `source` | `object` | No | External OJ identifier object: `{ "platform": "...", "id": "...", "url": "..." }` (`url` optional). |
| `title` | `string` | No | Problem title (for standalone external or offline entries). |
| `platform` | `string` | No | Platform identifier (e.g. `"codeforces"`, `"luogu"`, `"local"`). |
| `url` | `string` | No | External problem URL. |
| `difficulty` | `integer` | No | Your own difficulty (`1`–`5`). |
| `tags` | `string[]` | No | List of algorithm tags (defaults to empty array when omitted). |
| `note` | `string` | No | Short note or review takeaway. |

### Example

```json
{"at":"2026-11-20T14:30:00Z","problem_id":"cf-1999a","status":"upsolved","note":"Upsolved after contest"}
{"at":"2026-11-21T09:15:00Z","status":"ac","title":"P3805 manacher","platform":"luogu","difficulty":4,"tags":["string","manacher"],"url":"https://www.luogu.com.cn/problem/P3805","note":"Watch sentinel boundary characters"}
```

---

## 7. `training/progression.toml` (Skill Tree, Sheets & Achievement Customization)

Located at `training/progression.toml` (optional). Selects the active algorithm skill tree preset (built-in or supplied by a `training_pack` plugin), optionally disables built-in or plugin sheets, and overlays custom tag aliases, domains, skill nodes, or declarative achievements. See [Training Pack Plugins](../plugins/training-packs.md) for the full schema.

### Fields

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `preset` | `string` | No | `"builtin:xcpc-default"` | Base skill tree preset ID (e.g. `"builtin:xcpc-default"` or `"plugin:<plugin-id>/<tree-id>"`). |
| `disabled_sheets` | `string[]` | No | `[]` | Sheet IDs to hide and exclude from proficiency, recommendations, and achievements (e.g. `["builtin:sfoi-luogu"]`). |
| `[tag_aliases]` | `table` | No | `{}` | Additive tag aliases keyed by node ID (`<node_id> = ["tag1", "tag2"]`), merged with the preset's existing tags. |
| `[[domains]]` | `table[]` | No | `[]` | Additional or overridden algorithm domains: `id` (required), `name` (plain string or `{ zh, en }`, required), and `order` (optional). |
| `[[nodes]]` | `table[]` | No | `[]` | Additional or overridden skill nodes: `id`, `domain`, and `name` (all required), `prereqs`, `tags`, `sheet_sections` (`"<sheet_id>/<section_id>"`), and optional `thresholds` (`{ familiar_proficiency, proficient_proficiency }`, defaults `50` / `85`). |
| `[[achievements]]` | `table[]` | No | `[]` | Additional or overridden declarative achievements: `id`, `title`, `icon` (host whitelist icon name), and `rule` (`metric` plus optional filters) are required; optional `description`, `kind` (`"tiered"` / `"highlight"` / `"hidden"`), `tiers`, `display_tier`, `unit`, and `hidden_hint`. |

### Minimal Example

```toml
preset = "builtin:xcpc-default"

[tag_aliases]
segtree = ["segment-tree", "zkw-segtree"]
dsu = ["union-find"]

[[domains]]
id = "icpc-special"
name = { zh = "校队专题", en = "Team Topics" }
order = 10

[[nodes]]
id = "slope-trick"
domain = "icpc-special"
name = { zh = "斜率维护（Slope Trick）", en = "Slope Trick" }
prereqs = ["dp-opt"]
tags = ["slope-trick"]
```

---

## 8. `training/skill-states.toml` (Manual Skill Node Overrides)

Located at `training/skill-states.toml` (optional). Stores manual status overrides set in the desktop skill tree inspector, via `xcpc training skill-set`, or via `xcpc training domain-set`, written atomically without modifying `problem.toml`. Only non-`auto` entries are persisted.

### Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `[states]` | `table` | No | Map of `<node_id> = "learning" \| "proficient"`. `auto` entries are omitted. |
| `[marked_at]` | `table` | No | Map of `<node_id> = "<RFC 3339>"` recording when each manual override was set for achievement unlock-date backtracking. |

### Minimal Example

```toml
[states]
bbst = "learning"
dsu = "proficient"

[marked_at]
bbst = "2026-11-28T10:00:00Z"
dsu = "2026-11-28T10:05:00Z"
```

---

## 9. `training/sheets/<sheet-id>.toml` (Workspace Problem Sheets)

Located at `training/sheets/<sheet-id>.toml` (optional, Git-tracked). Defines editable workspace problem sheets sharing the exact same TOML schema as built-in sheets and `training_pack` plugin sheets; a matching ID overrides lower-priority sources. AC states are never stored in sheet files and are derived at runtime.

### Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `id` | `string` | Yes | Sheet ID matching `^[a-z0-9][a-z0-9:_-]{0,63}$` and matching the filename. |
| `name` | `string \| { zh, en }` | Yes | Display name of the problem sheet. |
| `description` | `string \| { zh, en }` | No | Short description. |
| `[attribution]` | `table` | No | Optional attribution and license metadata: `author` (required), `license`, `source_url`, `homepage_url`, `notice`. |
| `[[sections]]` | `table[]` | No | Ordered list of sections: `id`, `name`, `description`, `skill_nodes` (bound skill node IDs), and `items`. |
| `[[sections.items]]` | `table[]` | No | Problem entries: must provide `(platform + problem_key)` and/or `problem_id`; optional `title`, `url` (`http://` or `https://` only), `rating`, `required` (default `true`), and `note`. |

### Minimal Example

```toml
id = "xcpc-dp-sprint"
name = { zh = "动态规划专项", en = "DP Sprint" }
description = { zh = "线性与区间 DP 核心题单。", en = "Core linear and interval DP problems." }

[[sections]]
id = "linear-dp"
name = { zh = "线性动态规划", en = "Linear DP" }
skill_nodes = ["dp-linear"]

  [[sections.items]]
  platform = "luogu"
  problem_key = "P1020"
  title = "导弹拦截"
  url = "https://www.luogu.com.cn/problem/P1020"
  required = true
  note = { zh = "Dilworth 定理 + 二分优化 LIS", en = "Dilworth theorem + binary-searched LIS" }
```

---

## 10. `<dataDir>/ai/ai.toml` (Built-in AI Assistant Configuration)

Located in the user's global data directory at `<dataDir>/ai/ai.toml` (optional, stored outside the workspace and never committed to Git). Managed via **Settings → AI** using comment-preserving `toml_edit`. **API keys are never written to this file**; they are stored in your OS keychain or resolved from `api_key_env`.

### Fields

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `default_provider` | `string` | No | — | Default provider `id`. |
| `default_model` | `string` | No | — | Default model `id`. |
| `max_tool_steps` | `usize` | No | `25` | Maximum consecutive tool-calling steps per user turn. |
| `proxy` | `string` | No | System proxy | Optional explicit HTTP, HTTPS, or SOCKS5 proxy URL (e.g. `"http://127.0.0.1:7890"`). |
| `[[providers]]` | `table[]` | No | `[]` | Provider definitions: `id`, `name`, `base_url`, optional `api_key_env` (environment variable name), `headers` (extra HTTP headers), `temperature`, and `models`. |
| `[[providers.models]]` | `table[]` | No | `[]` | Model entries: `id` (required), `name`, and `vision` (multimodal image input support). |

### Minimal Example

```toml
default_provider = "openai"
default_model = "gpt-4o"
# proxy = "http://127.0.0.1:7890"

[[providers]]
id = "openai"
name = "OpenAI"
base_url = "https://api.openai.com/v1"
api_key_env = "OPENAI_API_KEY"

  [[providers.models]]
  id = "gpt-4o"
  name = "GPT-4o"
  vision = true
```

---

## 11. `<dataDir>/theme.toml` & `.xcpc/theme.toml` (Appearance Theme Configuration)

Located in the user's global data directory at `<dataDir>/theme.toml` (optional, never committed to Git) as the baseline. When an optional `<workspace>/.xcpc/theme.toml` is present, its `[colors.*]`, `[editor]`, and `[radius]` fields layer on top of the global baseline (with `appearance.theme_preset` in `.xcpc/profile.toml` taking precedence for the active preset). Switching presets in **Settings → Appearance** atomically updates the preset while preserving comments and manual overrides.

### Fields

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `preset` | `string` | No | `"default"` | Built-in color preset ID: `default`, `sage-green`, `baby-blue`, `lavender-mist`, `mint-breeze`, `rose-blush`, `sage-meadow`, `indigo-dusk`, `amber-glow`. |
| `[colors.light]` | `table` | No | `{}` | Light-mode semantic color overrides (hex values, layered on top of `preset`). |
| `[colors.dark]` | `table` | No | `{}` | Dark-mode semantic color overrides (same token set). |
| `[editor]` | `table` | No | `{}` | Editor typography settings: `font_family`, `font_size` (11–22), and `line_height` (16–36). |
| `[radius]` | `table` | No | `{}` | Global corner radius settings: `base` (0–20). |

### Minimal Example

```toml
preset = "sage-green"

[editor]
font_family = "JetBrains Mono"
font_size = 14
line_height = 22

[radius]
base = 8
```

---

## 12. `snippet.toml` (Algorithm Snippet Metadata & Verification)

Located at `snippets/<slug>/snippet.toml`. The same directory holds `code.hpp` (omitted for formula-only reference cards), `notes.md`, and verification sources. Inter-snippet dependencies are resolved automatically from `#include "<slug>/code.hpp"` directives in `code.hpp`. Verification state is cached in `.xcpc/snippet-verify/<slug>.json`.

### Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `title` | `string` | Yes | Algorithm Snippet title. |
| `tags` | `string[]` | No | List of category tags. |
| `time_complexity` | `string` | No | Time complexity note (also accepts alias `time-complexity`). |
| `space_complexity` | `string` | No | Space complexity note (also accepts alias `space-complexity`). |
| `description` | `string` | No | Short summary of purpose or usage. |
| `source_problem` | `string` | No | Workspace problem ID from which the snippet was extracted (also accepts alias `source-problem`). |
| `[[verify]]` | `table[]` | No | Verification sources by `kind`: `self` (`file`), `problem` (`problem` + `adapter`), or `library_checker` (`problem` + `adapter`). |

### Minimal Example

```toml
title = "Number Theoretic Transform (NTT)"
tags = ["poly", "math"]
time_complexity = "O(n log n)"
space_complexity = "O(n)"
description = "Polynomial multiplication modulo 998244353"

[[verify]]
kind = "self"
file = "test.cpp"

[[verify]]
kind = "library_checker"
problem = "convolution_mod"
adapter = "verify_conv.cpp"
```

---

## 13. `trd.toml` (Team Reference Document Composition)

Located at `trds/<id>/trd.toml`. Organizes Algorithm Snippets into chapters via live references. When finalized, the source files, dependency closure, and exported PDF are frozen into `trds/<id>/snapshot/` under read-only protection.

### Fields

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `name` | `string` | Yes | — | Handbook title. |
| `author` | `string` | No | — | Team or author name. |
| `date` | `string` | No | — | Date text. |
| `template` | `string` | No | `"trd-compact"` | Typesetting template name (built-in preset `trd-compact` / `trd-book`, or a custom `templates/<name>.typ`). |
| `frozen` | `bool` | No | `false` | Whether the handbook is finalized; when `true`, it is read-only and rendered from `snapshot/`. |
| `archived` | `bool` | No | `false` | Whether the handbook is archived (orthogonal to `frozen`). |
| `[template-options.<tpl>]` | `table` | No | `{}` | Handbook-level template option overrides (such as `columns`, `hash-interval`, `strip-comments`). |
| `[[chapter]]` | `table[]` | No | `[]` | Ordered list of chapters: `title` (chapter title, required) and `items` (list of Algorithm Snippet slugs). |

### Minimal Example

```toml
name = "2026 ICPC Regional Team Reference Document"
author = "Team Name"
date = "November 2026"
template = "trd-compact"
frozen = false
archived = false

[template-options.trd-compact]
columns = 3
hash-interval = 10
strip-comments = false

[[chapter]]
title = "Math & Polynomials"
items = ["modint", "ntt"]

[[chapter]]
title = "Data Structures"
items = ["dsu", "segtree"]
```

---

## 14. `workspace.toml` (Workspace Root Configuration)

Located at the workspace root. It marks the workspace boundary and stores workspace-wide shared settings (personal preferences such as sidebar visibility/ordering and UI themes are stored in user global config rather than `workspace.toml`).

### Fields

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `template` | `string` | No | — | Default statement template name for the workspace (e.g. `"olymp-classic"`, `"cnoi-classic"`, a custom `templates/<name>.typ`, or a plugin template `"plugin:<plugin-id>/<template-id>"`). |
| `editorial-template` | `string` | No | — | Default independent editorial template name (supports `templates/<name>.typ` or `"plugin:<plugin-id>/<template-id>"`); if omitted, editorials inherit the statement template. |
| `groups` | `string[]` | No | `[]` | Declared persistent problem groups (displayed in declared order). |
| `[template-options.<tpl>]` | `table` | No | `{}` | Workspace-level default template options, namespaced by template ID (overridden by matching contest or problem keys). |
| `[audit]` | `table` | No | `{}` | Workspace-level default contest audit policy and thresholds, layered as `workspace.toml` → `contest.toml` → CLI/MCP `--fail-on`/`--strict`. Accepts five kebab-case keys (snake_case aliases also accepted): `fail-on` (`"none"` / `"error"` / `"warning"`, default `"none"`), `max-single-file-bytes` (warning limit for any single test file, default 20 MiB), `max-cumulative-std-ms` (warning limit for cumulative `std` runtime across all tests, default `30000` ms), `max-std-time-ratio` (warning limit for `std_max_time_ms / time_limit_ms`, default `0.50`), and `min-ac-tle-margin-ratio` (warning floor for `fastest_tle_time_ms / slowest_ac_time_ms`, default `1.5`). |

### Minimal Example

```toml
template = "olymp-classic"
groups = ["Regional Selection", "Warmup"]

[template-options.olymp-classic]
body-size = "11pt"

[audit]
fail-on = "error"
max-single-file-bytes = 20971520
max-cumulative-std-ms = 30000
max-std-time-ratio = 0.50
min-ac-tle-margin-ratio = 1.5
```

---

## 15. `problem.toml` (Problem Metadata & Build Specification)

Located at `problems/<slug>/problem.toml`. The directory name `<slug>` is the permanent problem ID and is never renamed after creation. Personal training records are never written into this file.

### Core Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `title` | `string` | Yes | Problem title. |
| `group` | `string` | No | Name of the persistent problem group. |
| `difficulty` | `integer` | No | Your own difficulty: `1` very easy, `2` easy, `3` medium, `4` hard, `5` very hard. |
| `tags` | `string[]` | No | List of algorithm or topic tags. |
| `author` | `string` | No | Author attribution. |
| `[limits]` | `table` | No | Time, memory, and file I/O limits: `time` (e.g. `"1s"`), `memory` (e.g. `"256MB"`), `input`, `output` (omit or leave empty for standard I/O). |
| `[[source]]` | `table[]` | No | External OJ identifiers: `platform` (required), `id` (required), `url` (optional), and `difficulty` (optional platform-native difficulty string such as `"1600"` or `"入门"`, kept for reference only, never filtered or counted). |
| `[template-options.<tpl>]` | `table` | No | Per-problem template option overrides, namespaced by template ID. |

### Problem Authoring & Export Fields (Optional)

| Field | Type | Description |
| :--- | :--- | :--- |
| `[package]` | `table` | `checker` (`wcmp`/`ncmp`/`fcmp`/`lcmp`/`rcmp4`/`rcmp6`/`rcmp9`/`yesno`/`nyesno`, or `"checker.cpp"`; if omitted, uses `checker.cpp` when present, otherwise `wcmp`); `runs` (multi-run communication pass count; enabled when `>= 2`). |
| `[[subtask]]` | `table[]` | OI subtasks: `id` (required), `score` (non-negative integer, required), `depends` (list of dependency subtask IDs), `scoring` (`"min"` for all-or-nothing or `"sum"` for proportional scoring; defaults to `"min"`). |
| `[[test]]` | `table[]` | Test declarations: hand-written `file` (e.g. `"tests/hand-01.in"`) or generator `gen` (mapping to `generators/<gen>.cpp`) + `args` (supports `{i}` expansion over `1..=repeat`), `repeat`, `tag`, `name`, `sample` (writes back to `samples/` when `true`), `subtask`. |
| `[solutions.<name>]` | `table` | Solution declaration (mapping to `solutions/<name>.cpp`): `main` (whether this is the main reference solution), `expect` (expected verdict, e.g. `"AC"` or `["WA", "TLE"]`), `tags` (run only on tests matching these tags), `score` (expected total score, integer or `[min, max]`), `subtasks` (map of subtask ID to expected verdict). |
| `[[attachment]]` | `table[]` | Problem attachments: `file` (required, path relative to the problem directory) and `name` (optional custom filename placed under `additional_file/` on Hydro export; defaults to the source filename). |

> **Functional interactive `grader/` directory convention**: Placing `grader.cpp` (the judging grader linked against contestant solutions) and header files (`*.h` / `*.hpp`) under `problems/<slug>/grader/` automatically enables functional interactive judging (combinable with `interactor.cpp` for dual-process mode). You may optionally include `grader/sample_grader.cpp` as the local debugging grader distributed to contestants.

### Minimal Example

```toml
title = "Tree Beacons"
group = "Regional Selection"
difficulty = 3
tags = ["tree", "dp"]
author = "Problem Committee"

[limits]
time = "1s"
memory = "256MB"

[[source]]
platform = "codeforces"
id = "1999A"
url = "https://codeforces.com/problemset/problem/1999/A"

[package]
checker = "wcmp"

[[test]]
gen = "gen_random"
args = "--n 100000 --seed {i}"
repeat = 5
tag = "max"

[solutions.std]
main = true
expect = "AC"

[solutions.brute]
expect = ["TLE", "WA"]
```

---

## 16. `contest.toml` (Contest Composition & Overrides)

Located at `contests/<id>/contest.toml`. Contests reference problems from the library via **live references**; `[[problem]]` overrides may only change metadata and per-problem template options, never statement prose, samples, or assets.

### Fields

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `name` | `string` | Yes | — | Contest name. |
| `location` | `string` | No | — | Contest venue or location. |
| `date` | `string` | No | — | Contest date text. |
| `author` | `string` | No | — | Author or organizing credits. |
| `language` | `string` | No | `"chinese"` | Publication language: `"chinese"` or `"english"`. |
| `show-metadata` | `bool` | No | `true` | Whether to display the problem limits header table (overridable per problem). |
| `cover` | `bool` | No | `true` when `>= 2` problems | Whether to generate a cover page with the problem list. |
| `blank-pages` | `bool` | No | `false` | Whether to force each problem to start on an odd page (inserting blank pages for duplex printing). |
| `template` | `string` | No | Inherits workspace default | Statement template name for this contest, supporting workspace `templates/<name>.typ` or plugin templates `"plugin:<plugin-id>/<template-id>"` (if `contests/<id>/template.typ` exists, the contest-specific template takes precedence). |
| `editorial-template` | `string` | No | Inherits workspace default or statement template | Independent editorial template name for this contest, also supporting `"plugin:<plugin-id>/<template-id>"`; when explicitly set, takes precedence over `contests/<id>/template.typ` and `template`. |
| `[template-options.<tpl>]` | `table` | No | `{}` | Contest-level template option overrides. |
| `[audit]` | `table` | No | Inherits `workspace.toml` | Contest-level audit policy and threshold overrides using the same five keys as `workspace.toml`: `fail-on`, `max-single-file-bytes`, `max-cumulative-std-ms`, `max-std-time-ratio`, and `min-ac-tle-margin-ratio` (snake_case aliases also accepted). `fail-on` is overridden by CLI `--fail-on`/`--strict` or MCP `fail_on`/`strict`. |
| `frozen` | `bool` | No | `false` | Whether the contest is finalized; when `true`, it is read-only and rendered from `snapshot/`. |
| `archived` | `bool` | No | `false` | Whether the contest is archived (orthogonal to `frozen`; archived contests are read-only and folded under the sidebar's Archived section). |
| `[[problem]]` | `table[]` | No | `[]` | Ordered list of referenced problems: `id` (problem slug, required), `label` (problem letter such as `"A"`, required), plus optional overrides `title`, `limits`, `show-metadata`, and `options.<tpl>`. |

### Minimal Example

```toml
name = "2026 Autumn Selection Contest"
location = "Beijing"
date = "November 2026"
language = "english"
show-metadata = true
blank-pages = false
template = "olymp-classic"
frozen = false

[[problem]]
id = "tree-beacon"
label = "A"

[[problem]]
id = "crc-check"
label = "B"
title = "Cyclic Redundancy Check (Adapted)"
limits = { time = "2s", memory = "512MB" }
```
