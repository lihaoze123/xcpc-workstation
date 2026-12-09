---
title: Directory & Feed Reader
---

# Directory &amp; Feed Reader

![XCPC Workstation Info Hub Directory: source-grouped category sidebar and compact schedule/group table](../assets/images/info.png)

## Directory View (Default)

The **Directory** view aggregates remote or local navigation manifests, directories provided by info source plugins (such as `xcpc-link` and `acmer-info`), and personal entries:

- **Category Sidebar**: The left sidebar lists **Pinned** and each source's categories, grouped and collapsible by source when there are several. The right pane shows one category at a time.
- **Search**: The search field at the top of the sidebar filters all entries instantly (title, description, URL, copyable values, metadata, notes, details, and tags), with results grouped by category.
- **Pinning**: Hover any entry to pin it. When pinned entries exist, the Directory opens on **Pinned**.
- **Grid &amp; Table Layouts**:
  - **Grid layout (`layout = "grid"`, default)**: Equal-width, equal-height tiles that adapt to the window, each showing the site icon, name, and a one-line description. Clicking opens the URL in your system browser; entries with `copy_value` also expose a one-click copy pill.
  - **Table layout (`layout = "table"`)**: Designed for structured reference lists such as contest or community groups. Empty optional columns (`copy_value`, `meta`, `note`) hide automatically, and in a narrow window the note and description columns move into the row's expandable detail; rows offer a one-click copy pill (with inline transient confirmation), optional external links, and inline detail expansion for entries with `detail`.
- **Personal Entries &amp; In-Place Sources**: In the Directory view, use **Add** in the toolbar to save custom URLs or copy-only entries (at least one of `url` or `copy_value` is required), with full editing, deletion, and pinning. Use **Get More** or **Manage Sources** to install directory-providing info source plugins directly in place.

---

## Feed View

The **Feed** view is a local reader for competitor blogs, technical columns, and community RSS / Atom / JSON Feed subscriptions, built with a list-detail split layout and native typography:

- **Built-in Official Feeds &amp; Opt-In Subscriptions**: The app bundles `xcpc-official` providing **Official Announcements** and **Release Notes** (which can be toggled off in **Manage Sources** or **Settings → Extensions**), with no third-party feeds pre-installed. Click **Add Subscription** for any RSS / Atom / JSON Feed, or open **Get More** to install community feed plugins in place. OPML import and export live in the **More** menu at the bottom of **Manage Sources**.
- **Distraction-Free List**: The left navigation rail never shows unread red dots or counts. The list shows a timestamp only when an item has a publish date, each row carries its feed source's own icon, and unread items are marked only by a bolder title, while read titles are dimmed.
- **Filtering, Full-Text Search &amp; Keyword Rules**: Filter by keyword (FTS5 full-text search), source, or status (`All` / `Unread` / `Starred`), and mark all matching items as read in one action. In **Manage Sources**, configure inline per-source **keyword filters** (exclude keywords / keep only keywords) evaluated at query time with starred items exempt and no re-fetch required.
- **Non-Blocking Refresh &amp; Retention**: Opening the view silently refreshes enabled sources whose TTL has elapsed (concurrently) while rendering local cache immediately. Native HTTP sources send `If-None-Match` / `If-Modified-Since` conditional requests without a `Referer` header, skip reparsing when the SHA-256 response hash is unchanged, and apply exponential backoff per failing source. Items merge by a stable deduplication key without overwriting read/starred flags; each source keeps up to 200 unstarred items by default, and **starred items are never automatically pruned**.
- **Native Typography &amp; Privacy**: HTML and Markdown bodies are sanitized in the Rust Core into clean Markdown (preserving headings, tables, fenced code blocks, and math delimiters while stripping scripts and forms). The native reader typesets formulas (including MathJax, KaTeX, and Zhihu articles), nested lists, tables, and highlighted code with zero flicker when switching articles. **Remote images are never fetched automatically** — they show an **External image not loaded** card that can open them in the browser. Outbound links allow only `http://` and `https://` schemes.

### Feed Keyboard Shortcuts

When no text input is focused, you can navigate the feed entirely from the keyboard:

| Key | Action |
| :--- | :--- |
| `j` / `↓` | Next item |
| `k` / `↑` | Previous item |
| `m` | Toggle read / unread |
| `s` | Toggle star |
| `o` | Open original link in system browser |
| `r` | Refresh feed sources |
