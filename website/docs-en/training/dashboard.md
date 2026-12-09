---
title: Dashboard Views & Manual Logging
---

# Dashboard Views & Manual Logging

Switching to the **Training** space in the desktop app presents three sub-views in the top toolbar — **Overview**, **Practice**, and **Progression** — alongside **Sync**. All core metrics and logging workflows are also exposed via the `xcpc training` CLI and MCP tools.

![XCPC Workstation Training Dashboard Overview](../assets/images/training.png)

---

## Sub-Views

### 1. Overview

The Overview is a panoramic dashboard, top to bottom: **next contest → header → progress band → heatmap → Difficulty & Tags → OJ section** (cross-platform numbers first, per-OJ data last; recent to long-term). Sections are separated by whitespace only.

- **Header**: three centered columns — **Solved** (all-time, with "+N in 30 days"), **Streak** (N days, with the longest streak), and **Today** (solved, with today's submission count). These numbers are fixed and never follow the time window; zero is shown like any other number.
- **Next contest**: when a contest is coming up, one line at the very top of the Overview reads "Next  contest name  in N h"; clicking it opens **Info → Schedule**. It is hidden when nothing is scheduled.
- **Progress band**: **Skills x / y** with a progress bar opens the Skill Tree on the next node to light; **Next** (problem key, title, and topic) opens the problem on its OJ; **Achievements x / y** with the latest unlock opens the Achievements page.
- **Past-Year Heatmap**: a rolling 52–53 week grid ending today with Monday-start weeks. Shades adapt to your own P25 / P50 / P75 daily solve counts over the past year, with a "Less → More" legend. The readout row shows today by default and switches to the hovered or pinned day (`Solved N, Hardest: <Problem> <Difficulty>`, picked by the difficulty you rated).
- **Difficulty & Tags**: the time window on the right of the section title — **90 Days `90d`**, **Past Year `year`**, **All Time `all`** (default All) — **only affects the difficulty bars and the tag table**. Difficulty is always the one you rate yourself (Very easy / Easy / Medium / Hard / Very hard, see "Rating difficulty" below); platform-native difficulty is never counted.
  - **Difficulty**: solved problems per level you rated (Very easy / Easy / Medium / Hard / Very hard), then **Unrated**; bars use a single brand color and their length shows the count. No platform switch and no trend.
  - **Tags**: solved count per tag across platforms; the list matches the height of the Difficulty block and scrolls inside to show every tag.
  - **Clicking any difficulty bar or tag row** lets you inspect the matching problem records.
- **OJ section**: one metric tab per platform with a rating (tier dot + platform name / current rating / max rating, sorted by current rating). Below it, the selected platform's rating curve uses a real-time axis with vertical ticks at the tier cutoffs declared in the plugin's `[rating]`; hover or click to read a contest's name, rank, and delta. The section is hidden when no platform has a rating.

### 2. Practice

**Practice** uses a **three-pane layout** (group sidebar + problem list + detail pane) to unify virtual contests (VP), standalone practice, and synced OJ submissions in one place. Problem status uses a three-state model: **To do**, **Attempted**, and **Solved**. See [Practice Window & Problem Receiving](practice-workbench.md) for the practice window and receiving.

- **Left sidebar**: lists **All**, **Ungrouped**, contest groups (with trophy icon and `solved/total`), and custom groups, plus a button at the bottom to create a new group.
- **Center list**: top toolbar holds the sidebar toggle, search, status filter (**To do** / **Solved** / **All**), **Filter** menu (including the **Group by** radio group), and **+** add button. Synced OJ submissions are merged automatically; single-click selects a problem to inspect in the right pane, and double-click or `Enter` opens the [practice window](practice-workbench.md). Each row shows a unified problem code (such as `CF 2025D`, `AT abc350_a`, `Luogu P4719`), the title, your self-rated difficulty, and a status mark (`✗` for Attempted, `✓` for Solved, nothing for To do) — **never algorithm tags** (no spoilers).
- **Right detail pane**: shows the problem title, status and difficulty controls, quick actions (**Start**, **Open in editor**, **Open problem page**), note preview, and the OJ submission timeline for that problem.

**No groups by default**: every problem sits in one list ordered by latest activity. Choose a grouping under **Filter → Group by** (by custom group, source platform, contest, or self-rated difficulty). Multi-select works as in the library, with a floating bar for batch status, group, difficulty, or removal.

- **A running VP** keeps ticking on a monotonic clock in the background when you switch back to **Practice** or another space, with a top bar showing the remaining time and **Continue VP**.
- **Linking an OJ contest**: right-click any VP problem of the round, choose **Link OJ contest…** and paste the contest link once (CF Gym, AtCoder, QOJ, and so on); enabled OJ plugins match problems by platform rules offline, report how many matched, and backfill titles. Links are saved in `training/bindings.json`; once OJ sync finds an accepted submission for a linked problem, it is automatically marked **Solved** and deduplicated in solve counts and the heatmap.

#### Rating difficulty

You rate difficulty yourself, on five levels: Very easy, Easy, Medium, Hard, Very hard. Rate it from the status menu in the practice window's bottom bar, the right detail pane, or via right-click / multi-select in **Practice**. Ratings go to `training/difficulty.toml` and drive grouping, filters, the dashboard's difficulty distribution, and achievement thresholds.

### 3. Progression

Derived from full-history training data (independent of the Overview time-window filter), the Progression view brings together the **Algorithm Skill Tree** (10 domains, 110 nodes, unified 0–100 proficiency and single counting standard), **three-layer Problem Sheets** (built-in SFOI Luogu sheet + plugin sheets + workspace sheets), and **42 Milestone Achievements**.

See the dedicated guide for full details, workspace customization (`training/progression.toml`), and progression CLI commands: [Progression: Skill Tree, Sheets & Achievements](./progression.md).

---

## Manual Logging & `training/logs.jsonl`

For platforms without automated sync (such as campus OJs, offline mock contests, or paper derivations), click **+** in the **Practice** toolbar and paste a link or type a title (it creates the practice folder and opens the practice window; see [Practice Window & Problem Receiving](./practice-workbench.md)), then set its status to **Solved** from the row's right-click menu or detail pane; or use the CLI to append records to `<workspace>/training/logs.jsonl`. Before there is any training data, the guide on **Overview** offers a manual log dialog that defaults to **To do**; choose **Solved** to record a problem you already solved offline.

The manual log dialog supports three input workflows:

1. **Link an existing library problem**: Search workspace problems by keyword and record a status update;
2. **Paste an external problem URL**: Enabled plugins parse the platform and problem key offline and enrich metadata from `oj_sync.db`;
3. **Create a standalone entry**: Enter a title, optional self-rated difficulty (1–5), tags, date, and note without creating a problem directory first.

---

## `xcpc training` CLI Reference

`xcpc training` provides 10 subcommands. All subcommands support the global `--json` flag for structured machine-readable output. This page covers the 6 dashboard, logging, and self-rated difficulty subcommands; the 4 progression subcommands (`progression`, `skill-set`, `domain-set`, `sheets`) are documented in [Progression: Skill Tree, Sheets & Achievements](./progression.md#progression-cli-reference).

### `xcpc training status` — Update a Workspace Problem's Training Status

Appends a status change record for an existing workspace problem to `training/logs.jsonl` and prints the resulting derived status after merging with external sync data.

```bash
# Mark library problems as ac / todo / attempted
xcpc training status cf-1999a ac
xcpc training status tree-dp todo

# Clear the manual override (revert to external sync status or none)
xcpc training status cf-1999a clear
```

Valid status values: `todo`, `attempted`, `ac`, `clear` (legacy `upsolved` is accepted and normalized to `ac`).

### `xcpc training log` — Record a Manual Training Entry

Logs a status update for a workspace problem or a standalone external/offline practice entry.

```bash
# Log a standalone external or offline practice entry
xcpc training log \
  --title "P3805 manacher" \
  --platform luogu \
  --difficulty 4 \
  --tags string,manacher \
  --status ac \
  --note "Watch sentinel boundary characters"

# Log via external URL (title and difficulty are filled in when an enabled plugin recognizes it)
xcpc training log \
  --url "https://codeforces.com/problemset/problem/1999/A" \
  --status upsolved

# Log an existing workspace problem with a backdated RFC 3339 timestamp
xcpc training log --problem cf-1999a --status ac --at "2026-11-20T14:30:00Z"
```

Common options:

| Option | Description |
| :--- | :--- |
| `--problem <ID>` | Associate with an existing workspace problem ID (omit for standalone entries) |
| `--title <TITLE>` | Problem title (required for standalone entries unless resolvable from `--url` or `--problem`) |
| `--status <STATUS>` | Training status: `ac` (default), `upsolved`, `attempted`, `todo`, `clear` |
| `--difficulty <1-5>` | Your own difficulty: 1 very easy, 2 easy, 3 medium, 4 hard, 5 very hard |
| `--tags <T1,T2>` | Comma-separated list of tags |
| `--platform <NAME>` | Platform identifier (e.g., `codeforces`, `luogu`, `local`) |
| `--url <URL>` | External problem URL (parsed offline when recognized by an enabled plugin) |
| `--at <RFC3339>` | Record timestamp (defaults to current UTC time) |
| `--note <TEXT>` | Short note or takeaway |

### `xcpc training dashboard` — Query Dashboard Metrics

Outputs per-platform account summaries, KPIs, streak stats, heatmap data, rating curves (full history), the self-rated difficulty of solved problems (5 levels plus unrated), and tag distribution.

```bash
# Default all-time window
xcpc training dashboard

# Inspect the last 90 days with tag stats limited to problems you rated Hard or harder (JSON output)
xcpc training dashboard --window 90d --min-difficulty 4 --json

# Specify the calendar year for heatmap aggregation
xcpc training dashboard --year 2026
```

- `--window <30d|90d|year|all>`: Aggregation window (default `all`; `year` is the past 365 days) for in-window solves, difficulty bands, and the tag distribution.
- `--year <YYYY>`: Calendar year for the heatmap (defaults to the current year).
- `--min-difficulty <1-5>`: Only count problems rated at least this level in the tag distribution.

### `xcpc training contests` — Query Contest Schedule (desktop: **Info → Schedule**)

```bash
# View upcoming and running contests across all enabled platforms
xcpc training contests

# View AtCoder contests only, including finished ones
xcpc training contests --platform atcoder --all
```

### `xcpc training submissions` — Search Submissions

```bash
# Deduplicate by problem and list unsolved Codeforces problems you rated Medium to Very hard
xcpc training submissions \
  --by-problem \
  --unsolved \
  --platform codeforces \
  --min-difficulty 3 \
  --max-difficulty 5

# Filter by tag, verdict, and keyword
xcpc training submissions --tag dp --verdict AC --search "tree" --limit 50 --offset 0 --json
```

Common options: `--by-problem`, `--unsolved`, `--platform <ID>`, `--verdict <V>`, `--min-difficulty <1-5>`, `--max-difficulty <1-5>` (by your own difficulty), `--tag <TAG>`, `--search <TEXT>`, `--limit <N>` (default `100`), `--offset <N>` (default `0`).

### `xcpc training difficulty` — Rate Training Problems

You rate difficulty yourself: 1 very easy, 2 easy, 3 medium, 4 hard, 5 very hard. Ratings go to the workspace `training/difficulty.toml` (versioned with your practice repository) and drive the dashboard's difficulty distribution, submission filters, and achievement thresholds. Platform-native difficulty (such as Codeforces 1600 or a Luogu tier) is shown as a reference only and never counted. Keys match `training/logs.jsonl`: `<platform>:<problem key>`, or `board:<contest>/<label>` for VP problems. Writes are blocked under `--read-only`.

```bash
# Rate two problems as Hard
xcpc training difficulty 4 codeforces:1999D atcoder:abc350_g

# Clear a rating
xcpc training difficulty --clear codeforces:1999D
```

Library problems keep their difficulty in `problem.toml` (`difficulty`), set in bulk with `xcpc problem difficulty`; a training problem without its own rating falls back to the matching library problem's difficulty.
