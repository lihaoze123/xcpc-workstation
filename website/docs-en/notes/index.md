---
title: Notes
---

# Notes

**Notes** is a **Memos-style timeline** designed for fast, everyday competitive programming capture: contest postmortems, why a problem got stuck, key observations, edge cases, and topics to revisit. Every note is a plain Markdown file under `<workspace>/notes/`, versioned cleanly with Git and automatically synced if you edit it in VS Code, Obsidian, or any other external editor.

![XCPC Workstation Notes timeline: collapsible single-line composer, KaTeX math, code blocks, #tags, and @ cross-space link chips](../assets/images/notes.png)

---

## Quick Capture: Collapsible Composer &amp; Fullscreen Rich Editor

- **Single-line collapsible composer**: The composer at the top stays compact as a single line until focused, then expands smoothly into a multi-line rich editor. Press ++ctrl+enter++ (++cmd+enter++ on macOS) to publish.
- **Fullscreen rich editor**: Click **Fullscreen** on the composer or any note card to open a centered paper over the Notes space — ideal for full contest reviews or math derivations. Formatting renders live with atomic autosave and a `+` block inserter beside each paragraph; click **Source** at the top right to switch to single-column Markdown source (configure source editor fonts under **Settings → Appearance**).
- **KaTeX math &amp; `/` slash commands**: Inline (`$…$`) and display (`$$…$$`) formulas typeset live as you type. Type **`/`** anywhere in the body to open the slash command menu for display math, code blocks, tables, matrices, and callouts.
- **Images &amp; local attachments**: Paste a screenshot or click the bottom-left `+` button to attach local files — assets are saved under `notes/assets/` and referenced by relative path so notes stay portable and offline-ready.

### Inline `#tag` &amp; `@` Cross-Space Links

- **Inline `#tag`**: Write `#dp`, `#segment-tree`, or `#postmortem` directly in your prose; `#` inside code blocks or math formulas is never treated as a tag.
- **`@` links across five object types**: Type **`@`** to open the link picker. Recent practice problems and VPs appear first, and typing filters across every kind:
  - **Practice problems** (`problems`)
  - **Local VP rounds** (`vps`)
  - **Offline wiki articles** (`wikis`)
  - **Skill Tree nodes** (`skills`)
  - **Algorithm Snippets** (`snippets`)
- Linked objects appear as clean chips beneath the composer and note cards without cluttering the prose. Click `×` on a composer chip to unlink; click any chip on a card to jump straight back — VPs open their standings, problems jump back to **Training → Practice** (falling back to the external problem URL if not in your queue), and wiki pages, skills, and snippets open in their respective spaces.

---

## One-Click Save to Algorithm Snippets

When a review note contains a reusable implementation or a clean mathematical formula worth keeping for contests:

- Open the note card's `⋯` menu and select **Save as Algorithm Snippet / Formula Card**;
- The app extracts the code block or formula prose to prefill the new snippet dialog and saves it under `snippets/`;
- The newly created snippet is automatically linked back to the note so you can jump between your derivation and verified template anytime.

---

## Browsing, Pinning, In-Place Editing &amp; Instant Recall

- **Pinning &amp; folding**: Notes are ordered pinned-first, then newest-first; long notes fold with **Show more** to expand. Use the card's `⋯` menu to **Pin / Unpin** (`pinned: true` in frontmatter); whenever pinned notes exist, the sidebar surfaces a **Pinned N** quick filter.
- **In-place editing**: Double-click any card (or hover and click **Edit**) to edit inline with automatic saving; press ++ctrl+enter++ or ++esc++ when done. Deletion lives in the `⋯` menu with confirmation (attached images remain on disk to prevent accidental loss).
- **Sidebar search &amp; Command Palette**: The collapsible sidebar offers full-text search (space-separated multi-term AND matching), link-kind filtering, and a `#tag` index. From anywhere in the app, press ++ctrl+k++ (++cmd+k++ on macOS) to search notes by excerpt, `#tag`, or linked object name and open them directly in fullscreen.

---

## Context-Filtered Jump-In from Other Spaces

You can jump straight into **Notes** scoped to whatever you are working on. A filter chip appears at the top (click `×` to return to all notes), and **any note published while filtered links that object automatically**:

| Entry Point | Filtered &amp; Auto-Linked Scope |
| :--- | :--- |
| **Notes** button in the [floating practice window](../training/practice-workbench.md) bottom bar | Notes for the current problem, prefilling elapsed solve time in the composer |
| Note count badge or hover **Notes** on a **Training → Practice** row | Notes linked to that problem |
| Right-click **Contest Review Notes** in **Practice**, or **Review notes** in the [VP review header](../info/boards-and-vp.md) | Notes linked to any VP of that round or any problem in it |
| **Add a note / Notes N** at the end of an [Offline Wiki](../info/wiki.md) page | Notes linked to that wiki article |
| **Add a note / Notes N** in a [Skill Tree](../training/progression.md) node inspector | Notes linked to that skill node |

If you prefer not to use Notes, toggle **Notes** off under **Settings → Appearance** (Sidebar Navigation section) or right-click its sidebar icon to hide it; the cross-space entry points hide along with it without deleting any `notes/*.md` files.

---

## File Format, CLI &amp; MCP

Each note is named after its creation timestamp (`notes/YYYYMMDD-HHmmss.md`) with standard YAML frontmatter and Markdown content:

```markdown
---
created: 2026-12-04T14:30:00+08:00
updated: 2026-12-04T14:42:00+08:00
links:
  vps: ["<vp_session_id>"]
  problems: ["board:<contest_id>/F"]
  snippets: ["segtree-lazy"]
---

Stuck on F at the merge boundary. #dp #segment-tree Compress coordinates first.
```

- Any `notes/*.md` file created by external tools is recognized automatically (its filename stem becomes its ID). The app maintains only `created`, `updated`, `pinned`, and `links`, preserving external fields like Obsidian's `title` or `tags` (frontmatter `tags` merge with inline `#tag`s).
- Terminal search and inspection:

```bash
xcpc notes list [--tag <tag>] [--link <object>] --json
xcpc notes show <id> --json
```

`--link` accepts `<kind>:<target>` (such as `problems:board:<contest>/F`), `contest:<contest>` for a full VP round, or a bare target. MCP exposes `list_notes`, `read_note`, and `write_note` (create or update by ID; disabled under `--read-only`, no delete tool) — see [MCP Server](../cli-mcp/mcp.md).
