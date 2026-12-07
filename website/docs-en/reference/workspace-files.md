---
title: Configuration File Reference
---

# Configuration File Reference

XCPC Workstation uses an **open directory as the single source of truth**. All workspace settings, problem metadata, contest definitions, Algorithm Snippets, and Team Reference Document (TRD) handbooks are stored as standard TOML files suited for Git version control and manual review.

> **Preserving unknown fields and comments**: All Core writes to `workspace.toml`, `problem.toml`, `contest.toml`, `snippet.toml`, and `trd.toml` perform semantic in-place edits with `toml_edit` and atomic persistence (temporary file + rename). Hand-written comments and custom unknown fields are preserved when files are edited through the desktop app, CLI, or MCP.

---

## 1. `workspace.toml` (Workspace Root Configuration)

Located at the workspace root. It marks the workspace boundary and stores workspace-wide shared settings (personal preferences and UI themes are stored separately in the user's global `<dataDir>/prefs.json` and `<dataDir>/theme.toml`).

### Fields

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `template` | `string` | No | — | Default statement template name for the workspace (e.g. `"olymp-classic"`, `"cnoi-classic"`, a custom `templates/<name>.typ`, or a plugin template `"plugin:<plugin-id>/<template-id>"`). |
| `editorial-template` | `string` | No | — | Default independent editorial template name (supports `templates/<name>.typ` or `"plugin:<plugin-id>/<template-id>"`); if omitted, editorials inherit the statement template. |
| `groups` | `string[]` | No | `[]` | Declared persistent problem groups (displayed in declared order). |
| `training` | `bool` | No | `true` | Whether to enable the **Training** space in the desktop app. |
| `snippets` | `bool` | No | `true` | Whether to enable the **Snippets** space (Algorithm Snippets and Team Reference Document (TRD)) in the desktop app. |
| `info` | `bool` | No | `true` | Whether to enable the **Info** space (Directory & Feed) in the desktop app. |
| `[template-options.<tpl>]` | `table` | No | `{}` | Workspace-level default template options, namespaced by template ID (overridden by matching contest or problem keys). |

### Minimal Example

```toml
template = "olymp-classic"
groups = ["Regional Selection", "Warmup"]
training = true
snippets = true
info = true

[template-options.olymp-classic]
body-size = "11pt"
```

---

## 2. `problem.toml` (Problem Metadata & Build Specification)

Located at `problems/<slug>/problem.toml`. The directory name `<slug>` is the permanent problem ID and is never renamed after creation. Training status is never written into this file; it is derived at runtime by merging `training/logs.jsonl` with the global `<dataDir>/oj_sync.db`.

### Core Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `title` | `string` | Yes | Problem title. |
| `group` | `string` | No | Name of the persistent problem group. |
| `difficulty` | `integer` | No | Your own difficulty: `1` very easy, `2` easy, `3` medium, `4` hard, `5` very hard. Left unset when ingesting from external OJs. |
| `tags` | `string[]` | No | List of algorithm or topic tags. |
| `author` | `string` | No | Author attribution. |
| `[limits]` | `table` | No | Time, memory, and file I/O limits: `time` (e.g. `"1s"`), `memory` (e.g. `"256MB"`), `input`, `output` (omit or leave empty for standard I/O). |
| `[[source]]` | `table[]` | No | External OJ identifiers: `platform` (required), `id` (required), `url` (optional), and `difficulty` (optional platform-native difficulty string such as `"1600"` or `"入门"`, populated automatically on OJ ingestion; a reference only, never filtered or counted). |
| `[template-options.<tpl>]` | `table` | No | Per-problem template option overrides, namespaced by template ID. |

### Problem Authoring & Export Fields (Optional)

| Field | Type | Description |
| :--- | :--- | :--- |
| `[package]` | `table` | `checker` (`wcmp`/`ncmp`/`fcmp`/`lcmp`/`rcmp4`/`rcmp6`/`rcmp9`/`yesno`/`nyesno`, or `"checker.cpp"`; if omitted, uses `checker.cpp` when present, otherwise `wcmp`); `runs` (multi-run communication pass count; enabled when `>= 2`). |
| `[[subtask]]` | `table[]` | OI subtasks: `id` (required), `score` (non-negative integer, required), `depends` (list of dependency subtask IDs), `scoring` (`"min"` for all-or-nothing or `"sum"` for proportional scoring; defaults to `"min"`). |
| `[[test]]` | `table[]` | Test declarations: hand-written `file` (e.g. `"tests/hand-01.in"`) or generator `gen` (mapping to `generators/<gen>.cpp`) + `args` (supports `{i}` expansion over `1..=repeat`), `repeat`, `tag`, `name`, `sample` (writes back to `samples/` when `true`), `subtask`. |
| `[solutions.<name>]` | `table` | Solution declaration (mapping to `solutions/<name>.cpp`): `main` (whether this is the main reference solution), `expect` (expected verdict, e.g. `"AC"` or `["WA", "TLE"]`), `tags` (run only on tests matching these tags), `score` (expected total score, integer or `[min, max]`), `subtasks` (map of subtask ID to expected verdict). |

> **Functional interactive `grader/` directory convention**: Placing `grader.cpp` (the judging grader linked against contestant solutions) and header files (`*.h` / `*.hpp`) under `problems/<slug>/grader/` automatically enables functional interactive judging (combinable with `interactor.cpp` for dual-process mode). You may optionally include `grader/sample_grader.cpp` as the local debugging grader distributed to contestants; builds and verification automatically check that it compiles and links cleanly with the main solution.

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

## 3. `contest.toml` (Contest Composition & Overrides)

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

---

## 4. `snippet.toml` (Algorithm Snippet Metadata & Verification)

Located at `snippets/<slug>/snippet.toml`. The same directory holds `code.hpp` (omitted for formula-only reference cards), `notes.md`, and verification sources. Inter-snippet dependencies are not written into this file; Core automatically resolves the dependency graph from `#include "<slug>/code.hpp"` directives (with optional `./` or `../` prefixes) in `code.hpp`. Verification state (`passed` / `stale` / `failed` / `unverified`) is cached in `.xcpc/snippet-verify/<slug>.json` without modifying this file.

### Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `title` | `string` | Yes | Algorithm Snippet title. |
| `tags` | `string[]` | No | List of category tags. |
| `time_complexity` | `string` | No | Time complexity note (also accepts alias `time-complexity`). |
| `space_complexity` | `string` | No | Space complexity note (also accepts alias `space-complexity`). |
| `description` | `string` | No | Short summary of purpose or usage. |
| `source_problem` | `string` | No | Workspace problem ID from which the snippet was extracted (also accepts alias `source-problem`). |
| `[[verify]]` | `table[]` | No | Verification sources, classified by `kind`:<br>- `kind = "self"`: `file` (path to self-test source inside the snippet directory; exit code 0 passes);<br>- `kind = "problem"`: `problem` (workspace problem ID) + `adapter` (adapter source path);<br>- `kind = "library_checker"`: `problem` (Library Checker problem ID) + `adapter` (adapter source path). |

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

## 5. `trd.toml` (Team Reference Document Composition)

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

## 6. `training/progression.toml` (Skill Tree, Sheets & Achievement Customization)

Located at `training/progression.toml` (optional). Selects the active algorithm skill tree preset (built-in or supplied by a `training_pack` plugin), optionally disables built-in or plugin sheets, and overlays custom tag aliases, domains, skill nodes, or declarative achievements. For the full schema and all 26 declarative achievement metrics, see [Training Pack Plugins](../plugins/training-packs.md).

### Fields

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `preset` | `string` | No | `"builtin:xcpc-default"` | Base skill tree preset ID (e.g. `"builtin:xcpc-default"` or a plugin preset `"plugin:<plugin-id>/<tree-id>"`). |
| `disabled_sheets` | `string[]` | No | `[]` | Sheet IDs to hide and exclude from proficiency, recommendations, and achievements (e.g. `["builtin:sfoi-luogu"]`). |
| `[tag_aliases]` | `table` | No | `{}` | Additive tag aliases keyed by node ID (`<node_id> = ["tag1", "tag2"]`), merged with the preset's existing tags. |
| `[[domains]]` | `table[]` | No | `[]` | Additional or overridden algorithm domains: `id` (required), `name` (plain string or `{ zh, en }`, required), and `order` (optional sort order). |
| `[[nodes]]` | `table[]` | No | `[]` | Additional or overridden skill nodes: `id`, `domain`, and `name` (all required), `prereqs` (prerequisite node IDs; canvas layers are derived automatically from prerequisites), `tags` (matching tag list), `sheet_sections` (bidirectional bindings `"<sheet_id>/<section_id>"`), and optional `thresholds` (`{ familiar_proficiency, proficient_proficiency }`, defaults `50` / `85`). |
| `[[achievements]]` | `table[]` | No | `[]` | Additional or overridden declarative achievements: `id`, `title`, `icon` (host whitelist icon name), and `rule` (`metric` plus optional filters, including `sheet_id`/`include_optional`) are required; optional `description`, `kind` (`"tiered"` / `"highlight"` / `"hidden"`), `tiers`, `display_tier`, `unit`, and `hidden_hint`. |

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

[[achievements]]
id = "team-dp-sprint"
title = { zh = "动态规划专项突破", en = "DP Specialist" }
description = { zh = "做出指定数量自评「难」及以上的 DP 题", en = "Solve DP problems you rated Hard or harder" }
icon = "flame"
kind = "tiered"
tiers = [5, 15, 30, 50]
unit = { zh = "题", en = "problems" }

[achievements.rule]
metric = "ac_count"
min_difficulty = 4
tags = ["dp"]
```

---

## 7. `training/skill-states.toml` (Manual Skill Node Overrides)

Located at `training/skill-states.toml` (optional). Stores manual status overrides set in the desktop skill tree inspector (single node or batch domain action), via `xcpc training skill-set`, or via `xcpc training domain-set`, written atomically without modifying `problem.toml`. Only non-`auto` entries are persisted; setting a node back to `auto` removes both its status and timestamp entries.

### Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `[states]` | `table` | No | Map of `<node_id> = "learning" \| "proficient"`. `"learning"` marks an untouched node as actively in progress; `"proficient"` marks a manually set proficient node (counted globally toward lit/proficient totals and achievements). `auto` entries are omitted. |
| `[marked_at]` | `table` | No | Map of `<node_id> = "<RFC 3339>"` recording when each manual override was set, used for deterministic achievement unlock-date backtracking (legacy entries without a timestamp fall back to the file mtime). |

### Minimal Example

```toml
# Manual skill node overrides (learning | proficient). Auto nodes are omitted.
[states]
bbst = "learning"
dsu = "proficient"

[marked_at]
bbst = "2026-11-28T10:00:00Z"
dsu = "2026-11-28T10:05:00Z"
```

---

## 8. `training/logs.jsonl` (Manual Training Log)

Located at `training/logs.jsonl` (optional). An append-only JSON Lines file where each line is a standalone JSON object recording a workspace problem status change or an independent external/offline practice entry. At runtime, it is merged with `<dataDir>/oj_sync.db` to derive each problem's effective training status.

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

## 9. `training/difficulty.toml` (Self-Rated Training Difficulty)

Located at `training/difficulty.toml` (optional, version-controlled). Records the difficulty you gave training problems (practice problems, synced OJ problems, VP problems). Written atomically by the desktop app, `xcpc training difficulty`, or MCP `set_training_difficulty`, preserving comments and other entries. The dashboard's difficulty distribution, submission filters, and achievement thresholds all use it; a problem without its own rating falls back to the matching library problem's `difficulty`, otherwise it is unrated.

### Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `[problems]` | `table` | No | Keys are training keys (same as `training/logs.jsonl`, lowercase): `<platform>:<problem key>`, or `board:<contest>/<label>` for VP problems; values are `1`–`5`. |

### Example

```toml
[problems]
"codeforces:1999a" = 2
"atcoder:abc350_g" = 5
"board:icpc-2025-shanghai/c" = 4
```

---

## 10. `training/sheets/<sheet-id>.toml` (Workspace Problem Sheets)

Located at `training/sheets/<sheet-id>.toml` (optional, Git-tracked). Defines editable workspace problem sheets sharing the exact same TOML schema as the built-in sheet (`builtin:sfoi-luogu`) and declarative `training_pack` plugin sheets. A workspace sheet with the same ID overrides lower-priority sources. Written atomically by the desktop Problem Sheets view, `xcpc training sheets`, or MCP `upsert_problem_sheet`. AC states are never stored in sheet files; they are derived at runtime from `oj_sync.db`, the workspace library, and `training/logs.jsonl`.

### Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `id` | `string` | Yes | Sheet ID matching `^[a-z0-9][a-z0-9:_-]{0,63}$` and matching the filename. |
| `name` | `string \| { zh, en }` | Yes | Display name of the problem sheet. |
| `description` | `string \| { zh, en }` | No | Short description. |
| `[attribution]` | `table` | No | Optional attribution and license metadata: `author` (required), `license`, `source_url`, `homepage_url`, `notice`. |
| `[[sections]]` | `table[]` | No | Ordered list of sections (up to 256): `id`, `name`, `description`, `skill_nodes` (bound skill node IDs), and `items` (up to 2000 total items per sheet). |
| `[[sections.items]]` | `table[]` | No | Problem entries: must provide `(platform + problem_key)` and/or `problem_id`; optional `title` (the problem name only; a title starting with the problem key triggers a warning), `url` (`http://` or `https://` only), `rating`, `required` (default `true`), and `note`. |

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

## 11. `<dataDir>/theme.toml` (Global Appearance Theme Configuration)

Located in the user's global data directory at `<dataDir>/theme.toml` (optional, stored outside the workspace and never committed to Git). It serves as the single configuration source for desktop UI color presets, manual semantic token overrides, editor typography, and corner radius.

In the desktop app under **Settings → Appearance**, you can switch built-in presets with one click. The app atomically updates the top-level `preset` field while preserving comments and any existing `[editor]`, `[radius]`, and `[colors.*]` manual overrides. Colors resolve in order from lowest to highest priority: base theme → selected `preset` → manual `[colors.light]` / `[colors.dark]` overrides.

### Fields

| Field | Type | Required | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `preset` | `string` | No | `"default"` | Built-in color preset ID (omitted or unrecognized values fall back to `"default"`). Valid IDs: `default`, `sage-green`, `baby-blue`, `lavender-mist`, `mint-breeze`, `rose-blush`, `sage-meadow`, `indigo-dusk`, `amber-glow`. |
| `[colors.light]` | `table` | No | `{}` | Light-mode semantic color overrides (hex values, layered on top of `preset`), supporting 22 tokens including `background`, `foreground`, `card`, `muted`, `border`, `primary`, `accent`, `secondary`, `sidebar`, `ring`, `destructive`, and more. |
| `[colors.dark]` | `table` | No | `{}` | Dark-mode semantic color overrides (same token set as above). |
| `[editor]` | `table` | No | `{}` | Editor typography settings: `font_family`, `font_size` (11–22), and `line_height` (16–36). |
| `[radius]` | `table` | No | `{}` | Global corner radius settings: `base` (0–20). |

### Minimal Example

```toml
# Global appearance theme configuration (all fields are optional)
preset = "sage-green"

[editor]
font_family = "JetBrains Mono"
font_size = 14
line_height = 22

[radius]
base = 8
```

---

## 12. `notes/<id>.md` (Notes)

Located under the workspace's `notes/`, one Markdown file per note; the file stem is the note's ID. Notes created by the app are named after their creation time (`YYYYMMDD-HHmmss.md`), and pasted images go to `notes/assets/`.

### Fields

| Field | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `created` | `string` | No | Creation time (ISO-8601). When absent, the time in the file name is used, then the file's modification time. |
| `updated` | `string` | No | Time of the last edit (ISO-8601), updated by the app on save. |
| `links` | `table` | No | Linked objects; each list holds strings and may be omitted: `problems` (`board:<contest>/<label>` or `<platform>:<key>`), `vps` (VP session IDs), `wikis` (wiki `doc_uid`s), `skills` (skill node IDs), `snippets` (snippet slugs). |

Tags are written inline in the body (`#tag`, outside code and math); an existing frontmatter `tags` field is read as well but never written by the app. Any other field is kept as it is on save. See [Notes](../notes/index.md).
