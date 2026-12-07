---
title: Notes
---

# Notes

**Notes** is a timeline of quick records: contest reviews, why a problem got stuck, topics to revisit. Each note is one Markdown file under the workspace's `notes/`, so it can be versioned with the workspace and edited in any editor; the app picks up outside changes automatically.

---

## Writing a Note

- The composer at the top takes Markdown and formulas (`$…$`, `$$…$$`), starts at 3 rows and grows with its text; press ++ctrl+enter++ (++cmd+enter++ on macOS) to publish. Type `/` to open the slash command menu for display math, code blocks, tables, and matrices.
- Pasted images or files chosen via the bottom-left `+` button are saved to `notes/assets/` and referenced by relative path.
- Formulas, lists, and code blocks render as you type; the fullscreen page switches to the Markdown source in one click, and the source editor's fonts are under **Settings → Editor**.
- **Tags** are written inline: `#dp`, `#segment-tree`. A `#` inside code or math is not a tag.
- **Links**: type `@` in the text: recent problems and VPs come first, and typing searches every kind; pick a problem (from Practice), a VP, a wiki page, a skill, or a snippet. Links appear as chips under the composer and are never written into the text; × removes one.

## Browsing, Fullscreen &amp; Recall

- Notes are listed pinned-first, then newest-first; long notes fold, and **Show more** expands them. Use the card's `⋯` menu to **Pin / Unpin** (`pinned: true` in frontmatter); when pinned notes exist, the sidebar shows a **Pinned N** quick filter.
- Click **Fullscreen** on the composer or any card to open a centered paper over the Notes space and edit it directly (`/` slash commands, `@` links, the `+` beside a block, and atomic autosave); **Source** at the top right switches to a single column of Markdown source.
- Use **Save as Algorithm Snippet / Formula Card** in the card's `⋯` menu to extract code or prose into a new snippet and automatically link `snippets:<slug>` back to the note.
- Link chips open their object: a VP opens its standings, a problem jumps back to **Training → Practice** when still in your queue (or opens the external problem URL otherwise), and wiki pages, skills, and snippets open in the Wiki, the Skill Tree, and Snippets.
- Double-click a card, or hover and press **Edit**, to edit it in place; it saves as you type, and ++ctrl+enter++ or ++esc++ ends editing. The card's `⋯` menu deletes a note (after confirmation; its images stay).
- The collapsible sidebar holds full-text search (supporting space-separated multi-term AND queries and link-kind filtering) and the tag list. The global command palette (++ctrl+k++ / ++cmd+k++) also searches notes by summary, `#tag`, and linked object names and opens them directly.

## Entering from Other Spaces

These entries open **Notes** narrowed to one object, shown as a chip at the top (× returns to all notes); a note published while narrowed links that object automatically:

| Entry | Notes shown |
| :--- | :--- |
| **Contest Review Notes** on a problem's right-click menu in **Training → Practice**, and on the VP review header | Notes linking any VP of that round or any of its problems |
| The note count on a Practice row, or **Notes** on hover | Notes linking that problem |
| **Add a note / Notes N** at the end of a wiki page | Notes linking that page |
| **Add a note / Notes N** in the Skill Tree inspector | Notes linking that skill |

Hiding **Notes** in **Settings → Sidebar** hides these entries too.

## File Format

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

- Files are named after their creation time, `YYYYMMDD-HHmmss.md`; any `notes/*.md` written by another tool is a note too, its file stem being its ID.
- The app maintains only `created`, `updated`, and `links` in the frontmatter and keeps every other field (such as Obsidian's `title` or `tags`) as it is; frontmatter `tags` are shown together with inline tags.
- Every `links` list is optional: `problems` (`board:<contest>/<label>` or `<platform>:<key>`), `vps`, `wikis`, `skills`, `snippets`.

## CLI & MCP

```bash
xcpc notes list [--tag <tag>] [--link <object>] --json
xcpc notes show <id> --json
```

`--link` takes `<kind>:<target>` (such as `problems:board:<contest>/F`), `contest:<contest>` for a whole VP round, or a bare target. MCP provides `list_notes`, `read_note`, and `write_note` (create, or overwrite by ID; unavailable under `--read-only`) and no delete tool; see [MCP Server Integration](../cli-mcp/mcp.md).
