---
title: Training Pack Plugin Guide
---

# Training Pack Plugin Guide

Training pack (`training_pack`) plugins extend XCPC Workstation's personal training progression system with pure declarative TOML—no JavaScript, no bundler, and no Node.js required.

Because pure `training_pack` plugins declare no executable script, network domains, credentials, or workspace read/write permissions, they **skip the trust confirmation prompt** (`pending_trust = false`) on install or link and are evaluated deterministically by Rust Core over full-history training data.

---

## 1. Four Extension Modes & 3-Tier Merge Order

A single `training_pack` plugin can combine any of the following four declarative extensions inside `manifest.toml`:

| Extension | Manifest Table | Behavior |
| :--- | :--- | :--- |
| **Full Skill Tree Preset** | `[[skill_trees]]` (`mode = "preset"`) | Provides a complete standalone skill tree registered as `plugin:<plugin_id>/<tree_id>`. Users can select it in the desktop preset switcher, `training/progression.toml`, or CLI `--preset`. |
| **Additive Skill Tree Overlay** | `[[skill_trees]]` (`mode = "overlay"`) | Merges additional or overridden domains (`domains`), nodes (`nodes`), and tag aliases (`tag_aliases`) on top of the active base tree whenever the plugin is enabled. |
| **Curated Problem Sheet** | `[[problem_sheets]]` | Declares structured problem sheets and sections that bind bidirectionally with skill nodes (`skill_nodes` / `sheet_sections`), driving the 0–100 proficiency model and problem-level next-step recommendations. |
| **Achievement Pack** | `[[achievement_packs]]` | Adds new declarative milestone achievements (or overrides existing ones by `id`), evaluated deterministically by Rust Core's 26 built-in metric primitives with ascending-timestamp unlock date backtracking. |

Rust Core resolves the effective definitions using a strict **3-tier merge order**.

First is the base preset layer: `builtin:xcpc-default` (the built-in default algorithm skill tree) and `builtin:sfoi-luogu` (the built-in problem sheet, disableable via `disabled_sheets` in `training/progression.toml`), or the user-selected `plugin:<plugin_id>/<tree_id>`. If the selected preset is unavailable, Rust Core falls back to `builtin:xcpc-default` with a notice.

Second is the enabled plugin layer: all enabled, validated `training_pack` plugins' `overlay` trees, `problem_sheets`, and `achievement_packs` are applied in deterministic lexicographical order by `plugin_id`, with matching sheet IDs overriding the built-in sheet.

Third is the workspace override layer: `<workspace>/training/progression.toml` and `<workspace>/training/sheets/*.toml` take highest priority and can add or override domains, nodes, tag aliases, problem sheets, and custom achievements.

After merging, Rust Core validates the resolved skill tree (DAG acyclicity, domain/prerequisite existence, and count limits) and all achievements (icon whitelist, tier bounds, and metric rule parameters).

---

## 2. Directory Layout & Scaffolding

Scaffold a ready-to-run training pack with `xcpc plugin init`:

```bash
xcpc plugin init ./my-training-pack --kind training-pack
```

A typical layout combining a preset, an overlay, and an achievement pack looks like this:

```text
my-training-pack/
├── manifest.toml            # Plugin manifest with capabilities = ["training_pack"]
├── README.md                # Documentation (automatically included by pack)
├── trees/
│   ├── preset.toml          # Full replacement skill tree (mode = "preset")
│   └── overlay.toml         # Additive nodes and tag aliases (mode = "overlay")
├── sheets/
│   └── sprint.toml          # Curated problem sheet ([[problem_sheets]])
└── achievements/
    └── pack.toml            # Declarative achievement pack
```

> Pure `training_pack` plugins do not need `index.js`, `package.json`, or Node.js.

---

## 3. Complete Runnable Example

The four files below are copy-paste-ready and pass `xcpc plugin check` as-is.

### `manifest.toml`

```toml
id = "icpc-sprint-pack"
name = "ICPC Sprint Pack"
version = "0.1.0"
description = "Regional contest skill tree preset, additive tag aliases, and milestone achievements."
author = "Your Name"
capabilities = ["training_pack"]

[[skill_trees]]
id = "regional-core"
name = { zh = "区域赛核心技能树", en = "Regional Core Skill Tree" }
mode = "preset"
entry = "trees/preset.toml"

[[skill_trees]]
id = "extra-tags"
name = { zh = "竞赛常用标签补充", en = "Contest Tag Aliases Overlay" }
mode = "overlay"
entry = "trees/overlay.toml"

[[problem_sheets]]
id = "icpc-sprint-sheet"
name = { zh = "区域赛冲刺题单", en = "Regional Sprint Sheet" }
entry = "sheets/sprint.toml"

[[achievement_packs]]
id = "regional-milestones"
name = { zh = "区域赛备赛成就", en = "Regional Prep Milestones" }
entry = "achievements/pack.toml"
```

### `trees/preset.toml`

```toml
# Full skill tree preset (mode = "preset")
# Activate in <workspace>/training/progression.toml with:
#   preset = "plugin:icpc-sprint-pack/regional-core"

[[domains]]
id = "fundamentals"
name = { zh = "基础与思维", en = "Fundamentals" }
order = 0

[[domains]]
id = "ds"
name = { zh = "数据结构", en = "Data Structures" }
order = 1

[[domains]]
id = "graph"
name = "Graph Theory" # Plain string LocalizedText is also supported
order = 2

[[nodes]]
id = "greedy"
domain = "fundamentals"
name = { zh = "贪心", en = "Greedy" }
prereqs = []
tags = ["greedy", "贪心"]

[[nodes]]
id = "bsearch"
domain = "fundamentals"
name = { zh = "二分与三分", en = "Binary & Ternary Search" }
prereqs = ["greedy"]
tags = ["binary-search", "ternary-search", "二分"]

[[nodes]]
id = "segtree"
domain = "ds"
name = { zh = "线段树", en = "Segment Tree" }
prereqs = []
tags = ["segment-tree", "segtree", "data-structures", "线段树"]

# Optional: reverse-bind problem sheet sections ("<sheet_id>/<section_id>")
sheet_sections = ["icpc-sprint-sheet/segtree-core"]

# Optional: override 0–100 proficiency thresholds for this node (defaults: familiar = 50, proficient = 85)
[nodes.thresholds]
familiar_proficiency = 55
proficient_proficiency = 90

[[nodes]]
id = "hld"
domain = "ds"
name = { zh = "重链剖分", en = "Heavy-Light Decomposition" }
prereqs = ["segtree"]
tags = ["hld", "heavy-light-decomposition", "树链剖分"]

[[nodes]]
id = "shortest-path"
domain = "graph"
name = { zh = "最短路", en = "Shortest Paths" }
prereqs = []
tags = ["shortest-paths", "dijkstra", "spfa", "最短路"]

[[nodes]]
id = "flow"
domain = "graph"
name = { zh = "网络流", en = "Network Flow" }
prereqs = ["shortest-path"]
tags = ["flows", "max-flow", "min-cost-flow", "网络流"]
```

### `trees/overlay.toml`

```toml
# Additive overlay (mode = "overlay")
# Applied on top of the active base skill tree (e.g. builtin:xcpc-default)

[[nodes]]
id = "cdq-dnc"
domain = "ds"
name = { zh = "CDQ 分治", en = "CDQ Divide & Conquer" }
prereqs = ["segtree"]
tags = ["cdq", "cdq-divide-and-conquer", "cdq分治"]

[tag_aliases]
segtree = ["lazy-propagation", "懒标记线段树"]
bsearch = ["parametric-search", "二分答案"]
```

### `achievements/pack.toml`

```toml
# Declarative achievement pack
# Demonstrates tiered, highlight, and hidden achievements

[[achievements]]
id = "regional-hard-ac"
title = { zh = "高难攻坚", en = "Hard Problem Grinder" }
description = { zh = "累计做出自评「难」及以上的题", en = "Solve problems you rated Hard or harder" }
icon = "trophy"
kind = "tiered"
tiers = [5, 15, 35, 80]
unit = { zh = "题", en = "problems" }

[achievements.rule]
metric = "ac_count"
min_difficulty = 4

[[achievements]]
id = "quick-upsolve"
title = { zh = "赛后速补", en = "Rapid Upsolver" }
description = { zh = "在比赛结束后 3 天内补通赛中未过题目 5 次", en = "Upsolve 5 in-contest failed problems within 3 days" }
icon = "rotate-ccw"
kind = "highlight"
tiers = [5]
display_tier = 3
unit = { zh = "次", en = "upsolves" }

[achievements.rule]
metric = "post_contest_upsolve"
within_days = 3

[[achievements]]
id = "midnight-clutch"
title = { zh = "子夜绝杀", en = "Midnight Clutch" }
description = { zh = "在当地时间 00:00–05:00 之间做出一道自评「难」及以上的题", en = "Solve a problem you rated Hard or harder between 00:00 and 05:00 local time" }
icon = "moon"
kind = "hidden"
hidden_hint = { zh = "在深夜完成一次高难突破", en = "Break through a hard problem late at night" }
tiers = [1]
display_tier = 4
unit = { zh = "次", en = "solves" }

[achievements.rule]
metric = "local_hour_ac"
hour_start = 0
hour_end = 5
min_difficulty = 4
```

---

## 4. Field Reference

The tables below list every field and metric primitive supported across `manifest.toml`, skill trees, problem sheets, and achievement packs.

### 4.1 `manifest.toml` Fields

| Field | Type | Required | Description |
| :--- | :--- | :---: | :--- |
| `id` | `string` | Yes | Unique plugin ID: 1–64 chars, starts with lowercase ASCII letter or digit, contains only `a-z`, `0-9`, `-`, `_`. |
| `name` | `string` | Yes | Display name (non-empty). |
| `version` | `string` | Yes | Semantic version string (e.g. `"0.1.0"`, non-empty). |
| `description` | `string` | No | Short description. |
| `author` | `string` | No | Author name or organization. |
| `homepage` | `string` | No | Homepage or repository URL. |
| `capabilities` | `string[]` | Yes | Must include `"training_pack"`. Pure training packs omit `entry` and `permissions`. |
| `[[skill_trees]]` | `table[]` | No* | Skill tree declarations (at least one `[[skill_trees]]`, `[[problem_sheets]]`, or `[[achievement_packs]]` is required). |
| `skill_trees[].id` | `string` | Yes | Skill tree ID (unique within the plugin; follows the same character rules as plugin `id`). |
| `skill_trees[].name` | `LocalizedText` | Yes | Display name (plain string or `{ zh = "...", en = "..." }`; must be non-empty). |
| `skill_trees[].mode` | `string` | No | `"preset"` (default, full replacement tree) or `"overlay"` (additive merge). |
| `skill_trees[].entry` | `string` | Yes | Relative `.toml` path inside the plugin directory (no `..` or symlinks). |
| `[[problem_sheets]]` | `table[]` | No* | Curated problem sheet declarations (at least one `[[skill_trees]]`, `[[problem_sheets]]`, or `[[achievement_packs]]` is required). |
| `problem_sheets[].id` | `string` | Yes | Unique sheet ID (`^[a-z0-9][a-z0-9:_-]{0,63}$`, must match the `id` inside the sheet TOML file). |
| `problem_sheets[].name` | `LocalizedText` | No | Optional display name override (defaults to `name` inside the sheet TOML file). |
| `problem_sheets[].entry` | `string` | Yes | Relative `.toml` path inside the plugin directory (`file` accepted as an alias; no `..` or symlinks). |
| `[[achievement_packs]]` | `table[]` | No* | Achievement pack declarations (at least one `[[skill_trees]]`, `[[problem_sheets]]`, or `[[achievement_packs]]` is required). |
| `achievement_packs[].id` | `string` | Yes | Pack ID (unique within the plugin; follows the same character rules as plugin `id`). |
| `achievement_packs[].name` | `LocalizedText` | Yes | Display name (plain string or `{ zh = "...", en = "..." }`; must be non-empty). |
| `achievement_packs[].entry` | `string` | Yes | Relative `.toml` path inside the plugin directory (no `..` or symlinks). |

### 4.2 `trees/*.toml` Fields

| Field | Type | Required | Description |
| :--- | :--- | :---: | :--- |
| `[[domains]]` | `table[]` | Preset | Domain list (maximum 16). |
| `domains[].id` | `string` | Yes | Unique non-empty domain ID. |
| `domains[].name` | `LocalizedText` | Yes | Domain label (plain string or `{ zh = "...", en = "..." }`). |
| `domains[].order` | `u32` | No | Display sort order (defaults to declaration index). |
| `[[nodes]]` | `table[]` | Preset | Skill node list (maximum 256). |
| `nodes[].id` | `string` | Yes | Unique non-empty node ID; also registered automatically as a normalized matching tag. |
| `nodes[].domain` | `string` | Yes | Parent domain ID. Must exist in `[[domains]]` for `preset`; may reference a base-tree domain for `overlay`. |
| `nodes[].name` | `LocalizedText` | Yes | Node label. |
| `nodes[].prereqs` | `string[]` | No | Prerequisite node IDs. Self-dependencies and cycles are rejected; canvas layers are derived automatically from in-domain prerequisites, so no column index is needed; all prerequisites must exist locally for `preset`. |
| `nodes[].tags` | `string[]` | No | Attribution matching tags. |
| `nodes[].sheet_sections` | `string[]` | No | Reverse-bound problem sheet sections formatted as `"<sheet_id>/<section_id>"`; merged with section `skill_nodes` into a bidirectional index. |
| `[nodes.thresholds]` | `table` | No | Optional per-node 0–100 proficiency threshold overrides (see below). |
| `[tag_aliases]` | `map<string, string[]>` | No | Additive tag aliases keyed by node ID, e.g. `segtree = ["lazy-tag"]`. |

#### `[nodes.thresholds]` Unified 0–100 Proficiency Thresholds & 5-Level Naming

Each node evaluates both the **sheet section path** (75% required / 25% optional when both exist, or 100% when uniform) and the **tag path** (15 points for unrated problems plus tiered weights), adds a fixed `+15` bonus for a matched verified Algorithm Snippet (capped at `100`), and takes the higher score to derive one of 5 levels (`untouched`, `learning`, `novice`, `familiar`, `proficient`):

| Field | Type | Default | Description |
| :--- | :--- | :---: | :--- |
| `familiar_proficiency` | `u8` | `50` | Minimum 0–100 proficiency score required to reach `familiar`. |
| `proficient_proficiency` | `u8` | `85` | Minimum 0–100 proficiency score required to reach `proficient` (the sheet path also requires all required items solved when both required and optional items exist). |

### 4.2.1 `sheets/*.toml` Problem Sheet Schema & Bidirectional Binding

```toml
id = "icpc-sprint-sheet"
name = { zh = "区域赛冲刺题单", en = "Regional Sprint Sheet" }
description = { zh = "面向数据结构专题的精选训练题单。", en = "Curated data-structure practice sheet." }

[attribution]
author = "Your Team"
license = "CC BY-SA 4.0"
source_url = "https://example.com/sheet"

[[sections]]
id = "segtree-core"
name = { zh = "线段树核心", en = "Segment Tree Core" }
skill_nodes = ["segtree"]   # Recommended direction: reuses the default skill tree with zero edits

  [[sections.items]]
  platform = "luogu"
  problem_key = "P3372"
  title = "Segment Tree 1"
  url = "https://www.luogu.com.cn/problem/P3372"
  required = true           # Defaults to true; false marks optional/bonus problems
  note = { zh = "区间加与区间求和基础模板", en = "Range add and range sum baseline" }

  [[sections.items]]
  problem_id = "my-custom-segtree"   # Or reference a workspace library problem ID directly
  required = false
```

| Field | Type | Required | Description |
| :--- | :--- | :---: | :--- |
| `id` | `string` | Yes | Unique sheet ID (`^[a-z0-9][a-z0-9:_-]{0,63}$`), must match the `id` declared in `manifest.toml`. |
| `name` | `LocalizedText` | Yes | Sheet display name. |
| `description` | `LocalizedText` | No | Short description. |
| `[attribution]` | `table` | No | Source attribution and license (`author`, `license`, `source_url`, `homepage_url`, `notice`); URLs must use `http://` or `https://`. |
| `[[sections]]` | `table[]` | No | Ordered chapters (up to `256` per sheet; `section.id` must be unique). |
| `sections[].skill_nodes` | `string[]` | No | Bound skill node IDs; unknown node IDs emit a non-fatal warning without blocking load. |
| `[[sections.items]]` | `table[]` | No | Sheet problems (up to `2000` total per sheet); each item must provide `(platform + problem_key)` and/or `problem_id`, plus optional `title` (the problem name only; `xcpc plugin check` warns when it starts with the problem key), `url`, `rating`, `required` (default `true`), and `note`. |

#### `LocalizedText`, Tag Normalization & Codeforces Coarse-Tag Isolation

Any `LocalizedText` field accepts either a plain string (`"Graph Theory"`) or a bilingual table (`{ zh = "图论", en = "Graph Theory" }`).

Problem tags, node `id`/`tags`, and snippet `slug`/`tags` are normalized before matching: trimmed, lowercased, whitespace and `_` converted to `-`, consecutive `-` collapsed, and trailing `-` stripped, so `"Binary Search"`, `"binary_search"`, and `"binary-search"` are identical.

Codeforces uses broad umbrella tags (`dp`, `data structures`, `trees`, `graphs`, `math`, `strings`, `geometry`, `number theory`, `implementation`). Map each coarse tag to a **single backbone node** rather than repeating it on fine-grained child nodes, so a single solve does not light up an entire subtree unintentionally.

### 4.3 `achievements/*.toml` Fields

Declare entries under the top-level `[[achievements]]` array (maximum 128 per pack and per resolved set):

| Field | Type | Required | Description |
| :--- | :--- | :---: | :--- |
| `id` | `string` | Yes | Unique non-empty achievement ID. Matching an existing ID overrides the lower-priority definition. |
| `title` | `LocalizedText` | Yes | Achievement title. |
| `description` | `LocalizedText` | No | Achievement description, phrased as what to do (e.g. "Solve {n} problems"); `{n}` is replaced with the tier target the user is working toward (the top tier once maxed). |
| `icon` | `string` | Yes | Host linear icon name from the 34-icon whitelist below. |
| `kind` | `string` | No | `"tiered"` (default, 1–4 progression tiers), `"highlight"` (single-tier milestone), or `"hidden"` (details masked until unlocked). |
| `hidden_hint` | `LocalizedText` | No | Hint text shown while a `hidden` achievement is locked. |
| `tiers` | `u64[]` | For `tiered` | `1..=4` strictly increasing positive integers for `tiered`; at most 1 positive integer for `highlight` / `hidden` (defaults to `[1]`). |
| `display_tier` | `u8` | No | Badge visual tier (`1..=4`) for single-tier `highlight` / `hidden` achievements once unlocked. |
| `unit` | `LocalizedText` | No | Unit label for progress values (e.g. `{ zh = "题", en = "problems" }`). |
| `[achievements.rule]` | `table` | Yes | Declarative evaluation rule containing `metric` and optional filter fields. |

### 4.4 All 26 `AchievementMetric` Primitives

Rust Core evaluates all 26 `snake_case` metrics deterministically in ascending chronological order:

| `metric` | Category | What It Computes | Supported `[achievements.rule]` Filters |
| :--- | :--- | :--- | :--- |
| `ac_count` | Cumulative | Deduplicated AC problem count. | `min_difficulty`, `tags`, `platform`, `domain_id`, `upsolved_only` |
| `longest_streak_days` | Cumulative | Longest consecutive local calendar days with at least one AC. | None |
| `contest_count` | Cumulative | Rated contest participations in rating history. | `platform` |
| `editorial_count` | Cumulative | Workspace problems with an `editorial.md`. | None |
| `verified_snippet_count` | Cumulative | Verified Algorithm Snippets in the workspace. | None |
| `skill_lit_count` | Cumulative | Lit skill nodes (`novice`, `familiar`, or `proficient`, including proven, inferred, and self-assessed). | `domain_id` |
| `skill_proficient_count` | Cumulative | Proficient skill nodes (`proficient`, including proven, inferred, and manual self-assessment). | None |
| `distinct_languages` | Cumulative | Distinct normalized programming language families across AC submissions (e.g. `c++`, `python`, `rust`). | None |
| `distinct_platforms` | Cumulative | Distinct non-local OJ platforms meeting the minimum AC count. | `min_ac_per_platform` (default `1`, must be `>= 1`) |
| `max_daily_ac` | Cumulative | Maximum deduplicated ACs within a single local calendar day. | None |
| `max_contest_rating` | Cumulative | Peak post-contest rating (`rating_after > 0`). | `platform` |
| `max_rating_gain` | Cumulative | Largest single-contest positive rating gain (`rating_after - rating_before`). | `platform` |
| `longest_rating_gain_streak` | Cumulative | Longest consecutive positive rating gains within a single platform. | `platform` |
| `in_contest_ac` | Cumulative | Deduplicated problems solved during an official contest window. | `min_difficulty`, `platform` |
| `all_domains_lit` | Cumulative | Minimum lit node count (including proven, inferred, and self-assessed) across all domains in the active skill tree. | None |
| `longest_clean_ac_streak` | Cumulative | Longest consecutive streak of OJ-synced problems solved on the first attempt (`0` prior non-AC submissions). | None |
| `max_monthly_active_days` | Cumulative | Maximum distinct local AC days (`YYYY-MM-DD`) within any single calendar month (`YYYY-MM`). | None |
| `sheet_items_solved` | Cumulative | Deduplicated solved items across all active problem sheets (or a single sheet). | `sheet_id` |
| `sheet_sections_completed` | Cumulative | Completed problem sheet sections (all required items solved by default; all items when `include_optional = true`). | `sheet_id`, `include_optional` |
| `sheets_completed` | Cumulative | Fully completed problem sheets (all sections completed). | `sheet_id`, `include_optional` |
| `one_shot_ac` | Event | First-attempt AC events (no prior failed attempts on that problem). | `min_difficulty` |
| `comeback_ac` | Event | First AC after at least `min_failed_attempts` prior non-AC submissions. | `min_failed_attempts` (default `1`, must be `>= 1`), `min_difficulty` |
| `post_contest_upsolve` | Event | Problems failed during a contest and solved after the contest ended. | `within_days` (must be `>= 1`) |
| `local_hour_ac` | Event | AC submission events whose local hour falls in `[hour_start, hour_end)` (supports overnight wrap when `hour_start > hour_end`). | `hour_start` (`0..=23`), `hour_end` (`0..=24`, `!= hour_start`), `min_difficulty` |
| `domain_fully_lit` | Event | Non-empty domains where every node is lit (proven, inferred, or self-assessed). | `domain_id` |
| `domain_fully_proficient` | Event | Non-empty domains where every node is proficient (proven, inferred, or self-assessed). | `domain_id` |

### 4.5 All 34 Whitelisted `icon` Names

`achievements[].icon` must be one of the following host linear icons:

`activity`, `award`, `book-open`, `calendar`, `check-circle`, `clock`, `code`, `compass`, `cpu`, `crown`, `flag`, `flame`, `gem`, `git-branch`, `globe`, `hexagon`, `layers`, `map`, `medal`, `moon`, `mountain`, `pen-tool`, `rocket`, `rotate-ccw`, `shield`, `shield-check`, `sparkles`, `star`, `swords`, `target`, `terminal`, `trending-up`, `trophy`, `zap`

---

## 5. Local Development, Verification & Troubleshooting

After authoring your TOML resources, use the CLI to validate, link, preview progression, and pack the plugin, and refer to the limits table when diagnosing validation errors.

### 5.1 Check, Link, Activate & Pack

```bash
# 1. Validate manifest, TOML syntax, size caps, DAG acyclicity, icons, and metric rules
xcpc plugin check ./my-training-pack

# 2. Register a dev symlink (edits take effect immediately; no trust prompt for pure training packs)
xcpc plugin link ./my-training-pack

# 3. Preview progression evaluation for a preset without modifying workspace config
xcpc -w /path/to/workspace training progression \
  --preset plugin:icpc-sprint-pack/regional-core \
  --json

# 4. Pack into a distributable .zip (runs check automatically and prints SHA-256)
xcpc plugin pack ./my-training-pack
```

To make a plugin preset the default for a workspace, select it in the desktop **Training → Skill Tree** preset switcher or add the following to `<workspace>/training/progression.toml`:

```toml
preset = "plugin:icpc-sprint-pack/regional-core"
```

### 5.2 Validation Limits & Troubleshooting

| Limit / Error | Rule & Resolution |
| :--- | :--- |
| **2 MiB size limit** | Both the total unpacked directory size of a pure `training_pack` plugin and the combined byte size of declared TOML resources must be `<= 2 MiB` (`2,097,152` bytes). |
| **Domain & node limits** | At most `16` domains and `256` nodes per skill tree (including after overlay merging). |
| **Problem sheet limits & warnings** | At most `256` sections and `2000` items per sheet; URLs must use `http://` or `https://`; unknown `skill_nodes` references emit a non-fatal `warning` without blocking load. |
| **Achievement count limit** | At most `128` achievements per pack and per resolved achievement list. |
| **DAG cycles & missing refs** | `prereqs` cannot reference the node itself or form a cycle; in `preset` mode, every `domain` and `prereqs` ID must exist in the same file. |
| **Symlinks & path traversal** | `entry` must be a relative `.toml` path inside the plugin directory; `..`, absolute paths, backslashes `\`, and symlinks are rejected. |
| **Invalid icon / metric / rule** | Icons outside the 34-icon whitelist, unknown `metric` names, non-increasing or >4 `tiers`, `display_tier` outside `1..=4`, invalid `local_hour_ac` bounds (`hour_start == hour_end` or out of range), or `0` for `within_days` / `min_failed_attempts` / `min_ac_per_platform` fail validation. |
| **Graceful runtime isolation** | If a `training_pack` plugin fails validation at load time, the host skips that plugin cleanly with a structured error without disrupting other plugins or the built-in default tree. |
