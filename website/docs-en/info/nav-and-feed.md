---
title: Directory & Feed Reader
---

# Directory &amp; Feed Reader

![XCPC Workstation Info Hub Directory: source-grouped category sidebar and compact resource table](../assets/images/info.png)

## Directory View

The **Directory** view aggregates remote or local navigation manifests, directories from info source extensions (such as `xcpc-link` and `acmer-info`), and your own personal entries:

- **Category Sidebar**: Lists **Pinned** and each source's categories on the left, grouped and collapsible by source when multiple sources are active. The right pane shows one category at a time.
- **Instant Search**: The sidebar search box filters every entry instantly across titles, descriptions, URLs, copyable values, metadata, notes, details, and tags, grouping matches by category.
- **Pinning**: Hover any entry to pin it. When pinned entries exist, **Directory** opens on **Pinned**.
- **Grid &amp; Table Layouts**:
  - **Grid layout (default)**: Equal-width, equal-height cards showing site icon, name, and a one-line description. Clicking opens the URL in your system browser; entries with copyable values also expose a one-click copy pill.
  - **Table layout**: Built for structured lists such as community groups or contest credentials. Empty optional columns hide automatically, and in narrow windows notes and descriptions fold into expandable row details; rows include one-click copy pills (with inline confirmation) and optional external links.
- **Personal Entries &amp; In-Place Sources**: Click **Add** in the toolbar to save custom URLs or copy-only entries (at least one of URL or copy value is required), with full editing, deletion, and pinning. Use **Get More** or **Manage Sources** to install directory extensions in place.

---

## Feed View

The **Feed** view is a clean list-detail local reader for competitor blogs, technical columns, and RSS / Atom / JSON Feed subscriptions:

- **Built-in Official Feeds &amp; Opt-In Subscriptions**: Ships with **Official Announcements** and **Release Notes** (toggleable in **Manage Sources** or **Settings → Extensions**), with no third-party feeds pre-installed. Click **Add Subscription** for any RSS / Atom / JSON Feed, or open **Get More** for community feed extensions. OPML import and export live in the **More** menu at the bottom of **Manage Sources**.
- **Distraction-Free List**: No unread red dots or numeric badges on the navigation rail. Timestamps appear only when provided by the feed, each row displays its source icon, and unread items are distinguished solely by bolder titles.
- **Filtering, Full-Text Search &amp; Keyword Rules**: Filter by full-text search, source, or status (**All / Unread / Starred**), and mark all matching items as read in one click. In **Manage Sources**, configure per-source inline **keyword filters** (exclude or keep only) that apply instantly without re-fetching while keeping starred items exempt.
- **Silent Refresh &amp; Starred Retention**: Opening the view silently refreshes eligible sources concurrently while rendering cached items immediately. Native HTTP feeds send conditional requests without a `Referer` header and apply per-source backoff on errors. Each source retains up to 200 unstarred items by default, while **starred items are never automatically pruned**.
- **Native Typography &amp; Privacy**: Article bodies are sanitized into clean Markdown and rendered natively with math (supporting MathJax, KaTeX, and Zhihu formulas), nested lists, tables, and syntax-highlighted code with zero flicker when switching posts. **Remote images are never fetched automatically** — they appear as an **External image not loaded** card with a button to open them in your browser, and outbound links allow only `http://` and `https://`.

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
