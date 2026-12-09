---
title: Info Hub Overview
---

# Info Hub Overview

The **Info** space (`Ctrl+2` by default, or `⌘+2` on macOS; the key follows the sidebar order) provides a unified information, contest-simulation, and offline reference workspace with five views in the top bar — **Schedule / Standings / Wiki / Feed / Directory** (defaulting to **Schedule** and remembering your last tab):

- **Schedule**: upcoming contests synced by enabled OJ plugins, grouped by local time into **Today**, **This Week**, and **Later** (plus **Finished** when **Show finished** is on). Each row shows a monospace start time, colored platform short name, duration, and right-aligned countdown (with a solid pill for live contests and "in N hours" under 24 hours). Hovering a row reveals links to open the contest page or schedule a **pre-contest desktop notification reminder** (fires while the app is running; lead time is configured under **Settings → Practice**). From the terminal, use `xcpc training contests`.
- **[Offline Standings &amp; Local VP](./boards-and-vp.md)**: Natively parses RankLand, XCPCIO, and CLICS open standings protocols, organizes contests by type and season, and provides spoiler-free contest pages, 5-hour frozen local Virtual Participation (VP), and post-contest training sync.
- **[Offline Algorithm Wiki](./wiki.md)**: Installs declarative knowledge packs in place or mounts local OI-wiki / CP-Algorithms / personal notes directories with zero copy, offering pure-Rust offline KaTeX rendering, millisecond search, and bidirectional Skill Tree &amp; Snippets linkages.
- **[Directory &amp; Feed Reader](./nav-and-feed.md)**: Aggregates curated online judges, standings boards, official schedules, community groups, and personal entries, alongside a distraction-free feed reader (with built-in official announcements &amp; release notes) featuring native math and code rendering.

Metadata and personal records live in the user-global database `<dataDir>/info.db` (shared across workspaces and isolated from problem repositories), full contest team/run payloads are cached as compressed files in `<dataDir>/board_cache/`, and rebuildable offline wiki full-text indices are stored separately in `<dataDir>/wiki_index.db`. The desktop app, the `xcpc info` CLI, and read-only MCP tools all share the same Rust Core. The left navigation rail never displays unread red dots or numeric badges.

---

## Three-Tier Extensible Sources

The Core ships with no hardcoded third-party directory list (only the built-in `xcpc-official` plugin providing Official Announcements and Release Notes). Through the in-place **Get More** dialog, **Manage Sources**, `xcpc info` CLI, or **Settings → Extensions**, you can combine three source tiers:

### 1. Native Standard Sources (No Plugin Required)

- **Standard Feeds**: Subscribe directly to **RSS 2.0**, **Atom 1.0**, and **JSON Feed 1.1** URLs (with automatic UTF-8 / GBK / GB18030 encoding detection and relative-URL resolution).
- **OPML 2.0 Import &amp; Export**: Bulk-import standard feeds from `.opml` files (with automatic deduplication and HTTPS validation), or export your native `feed_url` sources back to OPML 2.0.
- **Remote / Local Navigation Manifests (TOML / JSON)**: Subscribe to an HTTPS static manifest or load a local TOML/JSON file (up to 2 MiB, 64 categories, and 1,000 entries), supporting both `grid` and `table` category layouts and structured copy/detail fields:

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
copy_value = "123456789"                                    # at least one of url or copy_value is required (copy_value <= 256 chars)
copy_label = { zh = "复制群号", en = "Copy ID" }            # optional
meta = "QQ"                                                 # optional
note = { zh = "需备注学校与姓名", en = "Include school & name" } # optional
detail = { zh = "入群规则与管理员说明……", en = "Group rules..." } # optional (<= 4096 chars), expands inline in table rows
tags = ["icpc", "qq"]
```

### 2. Pure Declarative Feed Descriptors (No Trust Prompt)

For official announcement pages or public JSON endpoints that lack a standard RSS feed, a non-Turing-complete TOML/JSON descriptor maps a single read-only HTTPS GET response into standard feed items without executing any script. When bundled in a plugin via `[[declarative_feeds]]` with no sensitive permissions, it **does not trigger a trust prompt**:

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

Guardrails: single `https://` (loopback exempt) read-only GET request, descriptor file `≤ 256 KiB`, response body `≤ 2 MiB`, and at most `100` extracted items per fetch.

### 3. Info Source (`info_source`) &amp; Knowledge Pack (`knowledge_pack`) Plugins

- **Declarative-Only Plugins** (`[[nav_packs]]`, `[[declarative_feeds]]`, or `[[knowledge_packs]]` with no sensitive permissions): Require no `index.js` and activate immediately without a trust prompt.
- **QuickJS Dynamic Sources** (`[[info_feeds]]` / `nav_dynamic = true` / `[[board_sources]]`): Declare `[permissions].domains`, require explicit user trust, and run `fetchInfoFeed`, `fetchInfoNav`, `fetchBoardIndex`, and `fetchBoardContest` inside the QuickJS sandbox without filesystem or DOM access.

See [OJ Sources, Info Sources &amp; Extensions](../plugins/oj-and-extensions.md) for manifest fields and SDK contracts.

---

## Hiding the Info Space

To remove the **Info** entry, turn it off in **Settings → Sidebar**, or right-click its sidebar icon and choose **Hide from Sidebar**; later space shortcuts shift up. Hiding never deletes the subscriptions and starred items in your global `<dataDir>/info.db`.

---

## Next Steps

- [Directory &amp; Feed Reader](./nav-and-feed.md)
- [Offline Standings &amp; Local VP](./boards-and-vp.md)
- [Offline Algorithm Wiki](./wiki.md)
- Manage sources, sync feeds, inspect scoreboards, run local VP sessions, manage offline wikis, and import/export OPML from the terminal: [CLI Reference](../cli-mcp/cli.md)
- Query cached feeds, directory entries, scoreboards, VP sessions, and offline algorithm wikis from AI agents: [MCP Server](../cli-mcp/mcp.md)
