---
title: Overview & Multi-Platform Sync
---

# Overview &amp; Multi-Platform Sync

The **Training** space is built for long-term personal practice and contest review, with four flat top-level tabs — **Overview**, **Practice**, **Skill Tree**, and **Achievements** — alongside **Sync**. It aggregates submissions and rating history across Codeforces, AtCoder, and installable OJ plugins while supporting manual entries for campus OJs and offline rounds. Every metric and logging action is also exposed through the `xcpc training` CLI and MCP tools.

![XCPC Workstation Training Overview: cross-platform KPIs, past-year heatmap, self-rated difficulty distribution, tag breakdown, and multi-platform rating curves](../assets/images/training.png)

---

## Overview Dashboard

The Overview is arranged top to bottom from cross-platform totals to per-platform curves, and from recent activity to long-term progress, separated by whitespace alone:

- **Next contest**: when an upcoming contest is scheduled, a single line at the top shows "Next  contest name  in N h" and jumps to **Info → Schedule** on click. Hidden when nothing is scheduled.
- **Header KPIs**: three centered columns — **Solved** (all-time total with "+N in 30 days"), **Streak** (current active streak with longest streak), and **Today** (today's solves and submission count). These numbers are fixed and unaffected by the time-window toggle below.
- **Progress band**:
  - **Skills**: progress bar for lit skills; clicking opens the [Skill Tree](./progression.md) focused on the next node to unlock;
  - **Next**: highlights the next problem from your Practice queue (jumping to **Practice** on click) or a recommended sheet problem (opening the OJ page);
  - **Achievements**: unlock progress with your latest milestone; clicking opens [Achievements](./progression.md).
- **Past-Year Heatmap**: a rolling 52–53 week grid ending today (weeks start on Monday), shaded adaptively by your own daily solve quantiles over the past year. The readout row shows today by default and switches to any hovered or clicked day with its solve count and hardest problem (picked by your self-rated difficulty).
- **Difficulty &amp; Tags**: the time window on the right (**90 Days `90d`** / **Past Year `year`** / **All Time `all`**, default All) applies only to this section.
  - **5-Tier Self-Rated Difficulty**: counts solved problems across the five levels you rate yourself (Very easy / Easy / Medium / Hard / Very hard) plus **Unrated**, rendered as single-color bars; platform-native difficulty is never mixed in.
  - **Cross-Platform Tags**: aggregates solved counts per algorithm tag across all platforms, matched in height to the difficulty chart with internal scrolling.
  - Clicking any difficulty bar or tag row inspects the matching problem records.
- **Multi-Platform Rating Curves**: one tab per platform with rating history (tier dot, platform name, current rating, and peak rating, sorted by current rating). Below it, the rating curve plots real calendar time against vertical ticks aligned to each platform's rating tier cutoffs; hover or click any point for contest name, rank, and rating delta. Hidden when no platform has rating data.

### Rating Difficulty

Difficulty is always rated by you on five levels — **Very easy / Easy / Medium / Hard / Very hard** (color-coded gray, green, blue, purple, red):

- Rate a problem directly from the status menu in the [practice window](./practice-workbench.md)'s bottom bar (clicking the active level clears it);
- Set or batch-update ratings from the **Practice** detail pane, row context menu, or multi-select floating bar;
- Ratings are saved in `<workspace>/training/difficulty.toml` (versioned with your practice repository) and drive the dashboard distribution, filters, and achievement thresholds. Platform-native difficulty (such as Codeforces ratings) is shown as reference only and never counted.

---

## Multi-Platform OJ Account Sync

Two official OJ source plugins are built in — **Codeforces** and **AtCoder** — syncing account profiles, contest rating history, submissions, and contest schedules. To connect more platforms (such as Luogu, NowCoder, or QOJ), click **Add OJ…** at the bottom of the Training empty state or **Settings → Accounts** to install official or community `oj_source` extensions (or build your own; see [Plugin Development](../plugins/index.md)).

### Built-in Web Sign-in &amp; Manual Cookie Auth

Platforms such as Luogu, NowCoder, and QOJ require a signed-in browser session to fetch complete submission histories. Desktop and CLI support two complementary authentication flows:

- **Built-in Desktop Web Sign-in (Recommended)**: For platforms that support web sign-in, an unauthenticated account shows a muted hint ("Not signed in — public data only"). Click **Web Sign-in** to open a dedicated sign-in window, complete login (including any CAPTCHA or security check), and let the app detect completion automatically (or confirm via **I'm signed in**); if the handle field is empty, your handle/UID is filled in automatically. Subsequent syncs transparently proxy same-origin requests through a hidden desktop WebView so `HttpOnly` and session cookies work without manual header copying. If a sync fails because a session expired, the bottom-right toast includes a direct **Sign in** action.
- **Manual Cookie (CLI / Advanced Fallback)**: Available in the `⋯` menu of that OJ row on desktop and stored in the OS keyring for both desktop and headless CLI usage. When both exist, an explicit manual Cookie takes precedence.

### Account Handles &amp; Incremental Sync

Each platform keeps one primary handle. Entering and verifying a handle in the Training onboarding view or **Settings → Accounts** displays the resolved identity and **triggers an immediate sync**. By default, the app runs incremental background sync on startup with per-platform error isolation so a timeout or rate limit on one platform never blocks others. Enabled OJ plugins also fetch upcoming contest schedules even before a handle is configured.

You can also manage handles and sync from the terminal:

```bash
# View, set, or clear a platform handle
xcpc sync handle codeforces
xcpc sync handle codeforces tourist
xcpc sync handle atcoder tourist
xcpc sync handle codeforces --clear

# Incrementally sync all configured platforms (and refresh schedules)
xcpc sync

# Sync a single platform or force a full re-sync
xcpc sync --platform codeforces
xcpc sync --full
xcpc sync --platform atcoder --full
```

!!! info "Automatic Cleanup When Switching or Clearing Handles"
    Switching or clearing a platform handle automatically clears that platform's cached personal profile, rating history, and submissions and resets its incremental progress so records from different accounts never mix, while keeping public contest schedules and problem metadata intact.

---

## Manual Logging for Offline &amp; Unsynced OJs

For campus OJs, offline mock contests, or paper derivations not covered by automatic sync:

- **Add in Practice (Recommended)**: Click **+** in the **Training → Practice** toolbar, paste a problem URL (platform and ID are recognized automatically) or type a title to create its practice folder and open the floating window, then mark it **Solved** from the context menu or detail pane (see [Practice Queue &amp; Floating Window](./practice-workbench.md)).
- **Onboarding Dialog or CLI**: Before any training data exists, the Overview onboarding screen offers a manual log dialog (by URL or freeform title, self-rated difficulty, tags, date, and note). You can also append entries anytime with `xcpc training log`.

---

## `xcpc training` CLI Reference

All `xcpc training` subcommands support `--json` for structured output. Below are the dashboard, submission search, manual logging, and difficulty commands; progression commands live in [Progression: Skill Tree, Sheets &amp; Achievements](./progression.md).

### Dashboard Metrics &amp; Schedules

```bash
# All-time dashboard overview (KPIs, heatmap, rating curves, self-rated difficulty & tags)
xcpc training dashboard

# Last 90 days, counting only problems rated Hard (4) or above in tag stats
xcpc training dashboard --window 90d --min-difficulty 4 --json

# Specify the calendar year for heatmap aggregation
xcpc training dashboard --year 2026

# Query upcoming and running contest schedules (desktop: Info → Schedule)
xcpc training contests
xcpc training contests --platform atcoder --all
```

### Searching Submissions &amp; Manual Logging

```bash
# Deduplicate by problem and list unsolved Codeforces problems rated Medium to Very hard
xcpc training submissions \
  --by-problem \
  --unsolved \
  --platform codeforces \
  --min-difficulty 3 \
  --max-difficulty 5

# Filter submissions by tag, verdict, and keyword
xcpc training submissions --tag dp --verdict AC --search "tree" --limit 50 --json

# Record an offline or external practice entry
xcpc training log \
  --title "P3805 manacher" \
  --platform luogu \
  --difficulty 4 \
  --tags string,manacher \
  --status ac \
  --note "Watch sentinel boundary characters"

# Record by external URL (metadata auto-filled when recognized by an enabled plugin)
xcpc training log \
  --url "https://codeforces.com/problemset/problem/1999/A" \
  --status ac

# Set or clear self-rated difficulty (1 very easy … 5 very hard)
xcpc training difficulty 4 codeforces:1999D atcoder:abc350_g
xcpc training difficulty --clear codeforces:1999D

# Update a workspace problem's manual status (todo / attempted / ac / clear)
xcpc training status cf-1999a ac
```

---

## Storage Layout &amp; Hiding the Space

- **Shared Cross-Workspace OJ Cache**: Account handles and external OJ sync caches live in the user-global application data directory (`<dataDir>`, shared by desktop and CLI), so your solve progress appears immediately across workspaces without committing binary caches into Git.
- **Workspace-Versioned Personal Logs**: Manual logs (`training/logs.jsonl`), self-rated difficulties (`training/difficulty.toml`), and VP-to-OJ contest bindings (`training/bindings.json`) live inside your workspace and can be tracked in Git. See [Configuration Files](../reference/workspace-files.md) for full paths and schemas.
- **Hiding Training**: Turn **Training** off under **Settings → Appearance** (Sidebar Navigation section), or right-click its sidebar icon and choose **Hide from Sidebar**. This preference follows your user profile and never deletes any logs or cached data.

---

## Next Steps

- Manage your daily solving queue, browser receiving, and floating practice window: [Practice Queue &amp; Floating Window](./practice-workbench.md)
- Explore the Algorithm Skill Tree, Problem Sheets, and Milestone Achievements: [Progression: Skill Tree, Sheets &amp; Achievements](./progression.md)
- Reference all `xcpc sync` and `xcpc training` flags: [CLI Reference](../cli-mcp/cli.md)
