---
title: Overview & Schedule
---

# Overview &amp; Schedule

The **Info** space brings five daily contest-prep workflows into one distraction-free hub: checking upcoming contests, browsing standings, running 5-hour local VPs, searching offline algorithm wikis, and reading competitor blogs. Five top-level tabs — **Schedule / Standings / Wiki / Feed / Directory** — default to **Schedule** and remember your last view, while the left navigation rail never shows unread red dots or numeric badges.

---

## Upcoming Schedule

Opening **Info** lands on **Schedule**, aggregating upcoming contests from every enabled OJ plugin (even for platforms where you have not configured a handle yet):

- **Local-time grouping**: Organized cleanly into **Today**, **This Week**, and **Later** (plus **Finished** when **Show finished** is toggled on).
- **Scannable monospace layout**: Monospace start times on the left, unified platform short names, and right-aligned duration and countdowns ("in N hours" under 24 hours).
- **Direct links &amp; desktop reminders**: Hover any row to open the contest page in your browser or subscribe to a **pre-contest desktop notification** (fires while the app is running; lead time is configured under **Settings → Practice**). From the terminal, run `xcpc training contests`.

---

## Four Core Workflows

- **[Offline Standings &amp; Local VP](./boards-and-vp.md)**: Browse ICPC, CCPC, Provincial, Campus, and UCup contests by type and season, with **spoiler-free contest pages**, **5-hour frozen local VP** recomputation, pinned team manual scoring, and post-contest training sync.
- **[Offline Algorithm Wiki](./wiki.md)**: Install offline knowledge packs in one click or mount local OI-wiki / CP-Algorithms / personal Markdown folders with zero copy — complete with offline KaTeX math, millisecond search, and Skill Tree, Notes, and Snippets linkages.
- **[Feed Reader](./nav-and-feed.md#feed-view)**: Ships with built-in Official Announcements and Release Notes, plus opt-in subscriptions to competitor blogs and RSS / Atom / JSON Feeds with native math/code rendering, per-source keyword filters, full keyboard navigation, and blocked remote images by default.
- **[Resource Directory](./nav-and-feed.md#directory-view)**: Search curated online judges, standings mirrors, community groups, and personal entries in grid or table layouts with pinning and one-click copy pills.

---

## Extending &amp; Hiding the Info Space

The app stays lean by default with no hardcoded third-party site lists (only built-in Official Announcements and Release Notes). Use **Get More** or **Manage Sources** in any tab to install community extensions, import OPML subscriptions, or mount local folders and standings archives. All sources and caches are shared across workspaces without cluttering your problem or practice Git repositories.

If you prefer not to use **Info**, turn it off under **Settings → Appearance** (Sidebar Navigation section) or right-click its sidebar icon and choose **Hide from Sidebar**. Later space shortcuts shift up automatically, and all saved subscriptions and VP history remain intact.

---

## Advanced: Custom Directory Manifests &amp; Declarative Feeds

Beyond standard RSS 2.0 / Atom 1.0 / JSON Feed 1.1 subscriptions and community extensions, you can load custom TOML/JSON directory manifests or map structured announcement pages into standard feeds using pure declarative descriptors (no executable script, no trust prompt).

??? note "Custom Directory Manifest (TOML) & Declarative Feed Descriptor Examples"

    **1. Custom Directory Manifest (`grid` and `table` category layouts)**

    ```toml
    schema_version = 1
    name = { zh = "XCPC 常用资源", en = "XCPC Resource Directory" }

    [[categories]]
    id = "oj"
    name = { zh = "评测平台", en = "Online Judges" }
    order = 10
    layout = "grid" # default "grid", optional "table"

    [[categories]]
    id = "groups"
    name = { zh = "赛事与交流群", en = "Contest & Community Groups" }
    order = 20
    layout = "table"
    column_labels = { copy = { zh = "群号", en = "Group ID" }, meta = { zh = "平台", en = "Platform" }, note = { zh = "备注", en = "Note" } }

    [[entries]]
    id = "codeforces"
    category = "oj"
    title = "Codeforces"
    url = "https://codeforces.com"
    description = { zh = "高频算法竞赛与题库平台", en = "Competitive programming contests and problemset" }
    tags = ["contest", "rating"]

    [[entries]]
    id = "icpc-east-asia-qq"
    category = "groups"
    title = { zh = "ICPC 东亚交流群", en = "ICPC East Asia Group" }
    copy_value = "123456789"                                    # at least one of url or copy_value is required
    copy_label = { zh = "复制群号", en = "Copy ID" }            # optional
    meta = "QQ"                                                 # optional
    note = { zh = "需备注学校与姓名", en = "Include school & name" } # optional
    detail = { zh = "入群规则与管理员说明……", en = "Group rules..." } # optional, expands inline in table rows
    tags = ["icpc", "qq"]
    ```

    **2. Pure Declarative Feed Descriptor (HTML CSS selectors or JSON paths)**

    ```toml
    schema_version = 1
    id = "example-announcements"
    name = { zh = "赛事公告", en = "Contest Announcements" }
    url = "https://example.org/news"
    mode = "html"                  # "html" or "json"
    ttl_seconds = 3600

    [extract]
    item_selector = "table.news tbody tr"   # HTML CSS selector, or dotted JSON path
    title = "td:nth-child(1) a"             # supports @attr attribute extraction
    url = "td:nth-child(1) a@href"
    published_at = "td:nth-child(2)"        # optional: ISO-8601 / YYYY-MM-DD / Unix seconds
    summary = "td:nth-child(3)"             # optional
    ```

    For full plugin manifest schemas, dynamic sources, and security boundaries, see [OJ Sources &amp; Extensions](../plugins/oj-and-extensions.md).

---

## Next Steps

- [Offline Standings &amp; Local VP](./boards-and-vp.md)
- [Offline Algorithm Wiki](./wiki.md)
- [Directory &amp; Feed Reader](./nav-and-feed.md)
- Manage sources, boards, local VPs, and offline wikis from the terminal: [CLI Reference](../cli-mcp/cli.md)
- Query cached feeds and offline wikis from AI agents: [MCP Server](../cli-mcp/mcp.md)
