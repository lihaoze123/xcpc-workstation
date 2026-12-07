---
title: Dashboard Views & Manual Logging
---

# Dashboard Views & Manual Logging

Switching to the **Training** space in the desktop app presents three sub-views in the top toolbar — **Overview**, **Practice**, and **Progression** — alongside **Sync**. **Practice** has two sections, **Problems** and **Submissions**; the **Problems** row also holds the status filter, **Group by**, search and **+ Add**. All core metrics and logging workflows are also exposed via the `xcpc training` CLI and MCP tools.

![XCPC Workstation Training Dashboard Overview](../assets/images/training.png)

---

## Sub-Views

### 1. Overview

The Overview is a panoramic dashboard, top to bottom: **header → next contest → progress band → heatmap → Difficulty & Tags → OJ section** (cross-platform numbers first, per-OJ data last; recent to long-term). Sections are separated by whitespace only.

- **Header**: three centered columns — **Solved** (all-time, with "+N in 30 days"), **Streak** (N days, with the longest streak), and **Today** (solved, with today's submission count). These numbers are fixed and never follow the time window; zero is shown like any other number.
- **Next contest**: when a contest is coming up, one line under the header reads "Next  contest name  in N h"; clicking it opens **Info → Schedule**. It is hidden when nothing is scheduled.
- **Progress band**: **Lit x / y** with a progress bar opens the Skill Tree on the next node to light; **Next** (problem key, title, and topic) opens the problem on its OJ; **Achievements x / y** with the latest unlock opens the Achievements page.
- **Past-Year Heatmap**: a rolling 52–53 week grid ending today with Monday-start weeks. Shades adapt to your own P25 / P50 / P75 daily solve counts over the past year, with a "Less → More" legend. The readout row shows today by default and switches to the hovered or pinned day (`Solved N, Hardest: <Problem> <Difficulty>`, picked by the difficulty you rated).
- **Difficulty & Tags**: the time window on the right of the section title — **90 Days `90d`**, **Past Year `year`**, **All Time `all`** (default All) — **only affects the difficulty bars and the tag table**. Difficulty is always the one you rate yourself (Very easy / Easy / Medium / Hard / Very hard, see "Rating difficulty" below); platform-native difficulty is never counted.
  - **Difficulty**: solved problems per level you rated (Very easy / Easy / Medium / Hard / Very hard), then **Unrated**; bars use a single brand color and their length shows the count. No platform switch and no trend.
  - **Tags**: solved count per tag across platforms; the list matches the height of the Difficulty block and scrolls inside to show every tag.
  - **Clicking any difficulty bar or tag row** opens **Practice → Submissions** with the matching filters.
- **OJ section**: one metric tab per platform with a rating (tier dot + platform name / current rating / max rating, sorted by current rating). Below it, the selected platform's rating curve uses a real-time axis with vertical ticks at the tier cutoffs declared in the plugin's `[rating]`; hover or click to read a contest's name, rank, and delta. The section is hidden when no platform has a rating.

### 2. Practice

**Practice** brings VP rounds and upsolving together: it is the one place for what to work on next, in two sections, **Problems** and **Submissions**. **Problems** manages solving status. On the right of its tab row sit the status filter **To do** (default; To do and Attempted) / **Done** (Solved and Upsolved) / **All**, **Group by**, search and **+ Add**. See [Practice Window & Problem Receiving](practice-workbench.md) for the practice window and receiving.

**No groups by default**: every problem (VP problems, problems of an imported or browser-received contest, problems added one by one) sits in one list, latest activity first. Activity means being added, a status change, or a newly synced submission; merely opening or judging a problem does not reorder the list. Problems added at the same moment (such as a whole contest received at once) are ordered by problem key, so a received contest lands on top as A, B, C… When you want sections, pick them in **Group by** (as in the library; the choice is remembered):

- **Group**: one section per group you created (such as "Number theory"), with **Ungrouped** last;
- **Source**: one section per platform (Codeforces, AtCoder, Luogu…);
- **Contest**: problems with the same platform and contest ID form one section (VP rounds, imported official contests, contests received whole and loose problems of the same round all land together), ordered by problem letter; each problem sheet gets a section of its own; the rest go to **Not in Any Contest**;
- **Difficulty**: one section per level you rated (Very easy … Very hard), with **Unrated** last.

Click a section title to fold it; the checkbox at its start selects the whole section. Create a group from **Move to Group → New Group…** on the floating bar or the right-click menu; with **Group by** set to **Group**, right-click a section title to rename or delete the group (its problems stay). A group exists only while it holds problems: once the last one is moved out, the group goes too. A problem belongs to at most one group; groups are saved in the workspace's `training/practice-groups.json`.

Multi-select works as in the library: hovering a row shows a checkbox at its start; press it, or Ctrl / Shift + click, to start selecting. While anything is selected, pressing a row toggles it instead of opening the practice window. The floating bar at the bottom can **Set Status**, **Move to Group** (including a new group or out of its group), **Set difficulty** or **Remove from Practice** (the problem folder stays); ✕ or Esc clears the selection.

Each row shows a code (such as `CF 2025D`, `ABC350 A`, `Luogu P4719`; only the letter when grouped by contest, without the platform when grouped by source), the title, the difficulty you rated (such as **Medium**; nothing when unrated) and a status mark, but **never algorithm tags** (no spoilers). The status mark sits quietly at the end: ✗ for Attempted, ✓ for Solved, ✓ with **U** for Upsolved, nothing for To do. A problem with notes shows a notes icon after its title; click it to open them. Clicking a row opens the [practice window](practice-workbench.md) (creating its problem folder the first time); hovering shows only **Open in editor** and **Open problem page**. Everything else is on the right-click menu: set status, set difficulty, move to a group, notes, contest review notes and remove from Practice; VP problems add **Standings**, **Edit link** and **Link OJ contest…**, and problems that match a workspace library problem add **Open in Authoring**. Manually setting a previously solved problem back to To do / Attempted is respected until a newer AC submission is synced.

- **A running VP** keeps ticking on a monotonic clock in the background when you switch back to **Practice** or another space, with a top bar showing the remaining time and **Continue VP**; clicking a linked problem letter header on the live scoreboard opens the original problem directly.
- **Official contest upsolving**: use **Import upsolve from recent contest** from **+ Add** or the **Submissions** toolbar to import unsolved problems from a recent Codeforces / AtCoder / NowCoder round; later synced AC submissions automatically mark them upsolved.

**Linking an OJ contest**: right-click any VP problem of the round, choose **Link OJ contest…** and paste the contest link once (CF Gym, AtCoder, QOJ, and so on); enabled OJ plugins match problems by platform rules offline, report how many matched, and backfill titles. Right-click **Edit link** for any unmatched problem. Links are saved in the workspace's `training/bindings.json`; once OJ sync finds an accepted submission for a linked problem, it is marked upsolved and deduplicated in solve counts and the heatmap.

#### Rating difficulty

You rate difficulty yourself, on five levels: Very easy, Easy, Medium, Hard, Very hard. In lists each level carries a dot in a Codeforces rank color: gray, green, blue, violet, red. Rate it in passing from the status menu in the practice window's bottom bar (the **Difficulty** group in its lower half; picking the checked level clears it), or right-click **Set difficulty** in **Problems**, or set it for a multi-selection. Ratings go to the workspace's `training/difficulty.toml`, versioned with your practice repository, and drive grouping, filters, the dashboard's difficulty distribution, and achievement thresholds. A problem you have not rated falls back to the matching workspace library problem's `problem.toml` difficulty, otherwise it is unrated. Platform-native difficulty (such as Codeforces 1600 or a Luogu tier) is shown only as a reference, for example in the submission feed.

#### Submissions

The second section of Practice, a read-only feed of OJ submissions; clicking a difficulty bar or tag in Overview brings you here with that filter. It searches external submissions from `oj_sync.db` together with local records in a compact single-row toolbar, ordered reverse-chronologically by submission time. Each record is one row: a gray problem-key column (such as `CF 165D`, `AT agc079_d`, `LG P5594`), the title, tags on the same line (shown through skill-tree aliases, or as the OJ wrote them), the platform-native difficulty (dot + number, a reference only), the verdict, and the time (the year is omitted within the current year):

- **Submissions only**: one row per submission, newest first; which problems to work on is managed in **Problems**, while this page answers "what did I submit lately".
- **Compact Single-Row Filter Bar**: Provides free-text search (problem key, title, or contest ID), platform dropdown, verdict dropdown (**All Verdicts** / **Passed** / **Not accepted**), a difficulty dropdown (by the level you rated), and tag filters carried over from Overview drill-downs. **Not accepted** lists submissions of problems never solved.
- **Add to Practice**: hover an unsolved problem and click **Add to Practice** to put it in Problems as To do; a problem already in Practice keeps its status. Problems in the library show **Open in Authoring**.

### 3. Progression

Derived from full-history training data (independent of the Overview time-window filter), the Progression view brings together the **Algorithm Skill Tree** (10 domains, 110 nodes, unified 0–100 proficiency and single counting standard), **three-layer Problem Sheets** (built-in SFOI Luogu sheet + plugin sheets + workspace sheets), and **42 Milestone Achievements**.

See the dedicated guide for full details, workspace customization (`training/progression.toml`), and progression CLI commands: [Progression: Skill Tree, Sheets & Achievements](./progression.md).

---

## Manual Logging & `training/logs.jsonl`

For platforms without automated sync (such as campus OJs, Luogu, offline mock contests, or paper derivations), or when manually annotating upsolve status, choose **Add → Add Problem** at the top right of **Practice → Problems** and paste a link or type a title (it creates the practice folder and opens the practice window; see [Practice Window & Problem Receiving](./practice-workbench.md)), then set its status to Solved or Upsolved from the row's right-click menu; or use the CLI to append records to `<workspace>/training/logs.jsonl`. Before there is any training data, the guide on **Overview** offers a manual log dialog that defaults to To do; choose Solved to record a problem you already solved offline.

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
# Mark library problems as upsolved / todo / attempted / ac
xcpc training status cf-1999a upsolved
xcpc training status tree-dp todo

# Clear the manual override (revert to external sync status or none)
xcpc training status cf-1999a clear
```

Valid status values: `todo`, `attempted`, `ac`, `upsolved`, `clear`.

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
