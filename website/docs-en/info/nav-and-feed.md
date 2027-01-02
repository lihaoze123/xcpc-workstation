---
title: Directory & Feed Reader
---

# Directory & Feed Reader

![XCPC Workstation Info → Feed view: release notes list on the left and native Markdown reader on the right](../assets/images/info.png)

## Directory View

The **Directory** view aggregates remote or local navigation manifests, directories from info source extensions (such as `xcpc-link` and `acmer-info`), and your own personal entries. The left sidebar lists **Pinned** and each source's categories, grouped and collapsible by source when multiple sources are active, while the right pane displays one category at a time. The sidebar search box filters every entry instantly across titles, descriptions, URLs, copyable values, metadata, notes, details, and tags, grouping matches by category. Hover any entry to pin it; when pinned entries exist, **Directory** opens on **Pinned**.

Directory categories render in two layouts. **Grid layout** (default) shows equal-width cards with site icon, name, and a one-line description, opening URLs in your browser with optional copy pills. **Table layout** suits structured lists like community groups or credentials; empty columns hide automatically, narrow windows fold notes into expandable row details, and copy pills show inline confirmation.

Click **Add** in the toolbar to save custom URLs or copy-only entries (at least one of URL or copy value is required), with full editing, deletion, and pinning. Use **Get More** or **Manage Sources** to install directory extensions in place.

---

## Feed View

The **Feed** view is a list-detail local reader for competitor blogs, technical columns, and RSS / Atom / JSON Feed subscriptions. It ships with **Official Announcements** and **Release Notes** (toggleable in **Manage Sources** or **Settings → Extensions**), with no third-party feeds pre-installed. Click **Add Subscription** for any RSS / Atom / JSON Feed, or open **Get More** for community feed extensions; OPML import and export live in the **More** menu at the bottom of **Manage Sources**.

The navigation rail never shows unread red dots or numeric badges. Timestamps appear only when provided by the feed, each row displays its source icon, and unread items are distinguished solely by bolder titles. The toolbar supports full-text search, source filtering, **All / Unread / Starred** views, and marking all matching items as read; in **Manage Sources**, per-source inline **keyword filters** (exclude or keep only) apply immediately without re-fetching while keeping starred items exempt.

Opening the view silently refreshes eligible sources concurrently while rendering cached items immediately. Native HTTP feeds send conditional requests without a `Referer` header and apply per-source backoff on errors. Each source retains up to 200 unstarred items by default, while **starred items are never automatically pruned**.

Article bodies are sanitized into clean Markdown and rendered natively with math (supporting MathJax, KaTeX, and Zhihu formulas), nested lists, tables, and syntax-highlighted code with zero flicker when switching posts. **Remote images are never fetched automatically** — they appear as an **External image not loaded** card with a button to open them in your browser, and outbound links allow only `http://` and `https://`.

### Feed Keyboard Shortcuts

When no text input is focused, navigate the feed completely from the keyboard:

| Key | Action |
| :--- | :--- |
| `j` / `↓` | Next item |
| `k` / `↑` | Previous item |
| `m` | Toggle read / unread |
| `s` | Toggle star |
| `o` | Open original link in system browser |
| `r` | Refresh feed sources |
