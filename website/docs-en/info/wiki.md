---
title: Offline Algorithm Wiki
---

# Offline Algorithm Wiki

![XCPC Workstation Offline Algorithm Wiki: sidebar TOC search with native offline KaTeX math and table rendering](../assets/images/info-wiki.png)

The **Wiki** view turns open-source algorithm repositories and personal Markdown collections into an offline, millisecond-searchable local reference book linked with your Skill Tree, Notes, Algorithm Snippets, and read-only MCP tools — with zero Python, MkDocs, or Node.js dependencies.

---

## Dual-Track Sources & Licensing Compliance

The recommended way to add content is installing pure declarative `knowledge_pack` extensions via **Get More** in the Wiki empty state, **Manage Libraries**, or **Settings → Extensions** (zero scripts, no trust prompt). Enabling a pack indexes it immediately; disabling or uninstalling removes it cleanly while re-enabling restores your Skill Tree links. You can also import standalone `.kpack.tar.zst` archives from **Manage Libraries**. CC BY-SA 4.0 and NonCommercial packs enforce full author, source, and license attribution and display a fixed attribution footer on every article.

You can also mount a local `git clone --depth=1` checkout of OI-wiki, CP-Algorithms, or your own Markdown notes directory with zero copy (CLI: `xcpc info wiki mount <dir>`). The engine reads upstream directories strictly read-only without copying or writing back; after running `git pull`, opening **Wiki** runs silent incremental updates in the background (or trigger sync manually in **Manage Libraries**). If a mounted folder is moved, its existing index remains readable and **Locate** in **Manage Libraries** rebinds it while preserving skill links.

Packs and local folders can include mapping files that link articles to Skill Tree nodes. You can also add or remove bindings from either side via **Link skill** in the Wiki header, **Link page** in the Skill Tree inspector, or `xcpc info wiki link|unlink` (user bindings always take highest priority).

---

## Offline Rendering & Millisecond Full-Text Search

The renderer parses `mkdocs.yml`, `zensical.toml`, `navigation.md` / `SUMMARY.md`, and flat directory trees natively. It safely expands `--8<--` snippet inclusions confined to the library directory, and renders `!!!` admonitions, `???` / `???+` collapsible blocks, synchronized `===` tabbed code blocks, footnotes, tables, and syntax-highlighted code.

Inline and display formulas typeset offline via KaTeX on the text baseline and copy back as `$…$` source; malformed formulas fall back to inline source without breaking the page. Local static images load directly, while remote `http://` / `https://` images are never fetched automatically and display an **External image not loaded** card with a link to open them in your browser.

Full-text search supports competitive programming aliases (such as `DP`, `BIT`, and `SAM`) alongside matching from single characters to full phrases. Results group one row per article across all libraries — ranked by exact title, alias, title match, section heading, and body excerpt — and jump straight to the matching section. Upstream directory reorganizations and page renames are tracked via redirects so your Skill Tree links stay intact.

---

## Reading Workflow & Cross-Space Linkages

Browse across multiple tabs (`Ctrl+T` / `Ctrl+W`; the tab strip appears once two or more tabs are open), with new tabs listing recently read pages. In-page find (`Ctrl+F` / `/`) floats at the top right (`Enter` / `Shift+Enter` cycles hits), and `[` / `]` step to the previous or next page in the table of contents. In narrow windows the sidebar collapses and floats over the page when opened. The global Command Palette (`Ctrl+K`) supports prefix routing: `oi:` (OI-wiki), `cp:` (CP-Algorithms), and `skill:` (skill nodes).

Articles connect directly with three other spaces. **Add a note / Notes N** at the bottom opens [Notes](../notes/index.md) filtered to that article, keeping notes inside your workspace's `notes/` directory. Article headers link to **Training → Skill Tree** nodes (with proficiency when above 0%), and the Skill Tree inspector opens the matching section. Code blocks expose a hover **Copy** action, while linked snippets in **Snippets** jump back to the matching wiki article in one click.
