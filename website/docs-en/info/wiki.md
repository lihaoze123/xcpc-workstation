---
title: Offline Algorithm Wiki
---

# Offline Algorithm Wiki

![XCPC Workstation Offline Algorithm Wiki: sidebar TOC search with native offline KaTeX math and table rendering](../assets/images/info-wiki.png)

The **Wiki** view turns open-source algorithm repositories and personal Markdown collections into an offline, millisecond-searchable local reference book linked with your Skill Tree, Notes, Algorithm Snippets, and read-only MCP tools — with zero Python, MkDocs, or Node.js dependencies.

---

## Dual-Track Sources &amp; Licensing Compliance

- **One-Click Knowledge Packs (Recommended)**: Install pure declarative `knowledge_pack` extensions via **Get More** in the Wiki empty state, **Manage Libraries**, or **Settings → Extensions** (zero scripts, no trust prompt). Enabling a pack indexes it immediately; disabling or uninstalling removes it cleanly while re-enabling restores your Skill Tree links. You can also import standalone `.kpack.tar.zst` archives from **Manage Libraries**. CC BY-SA 4.0 and NonCommercial packs enforce full author/source/license attribution and display a fixed attribution footer on every article.
- **Zero-Copy Local Directory Mount**: Mount a local `git clone --depth=1` checkout of OI-wiki, CP-Algorithms, or your own Markdown notes directory directly (CLI: `xcpc info wiki mount <dir>`). The engine reads upstream directories strictly read-only without copying or writing back; after running `git pull`, opening **Wiki** performs silent incremental updates in the background (or trigger sync manually in **Manage Libraries**). If a mounted folder is moved, its existing index remains readable and **Locate** in **Manage Libraries** rebinds it while preserving skill links.
- **Custom Skill Tree Mapping**: Packs and local folders can include mapping files that link articles to Skill Tree nodes. You can also add or remove bindings from either side — via **Link skill** in the Wiki header, **Link page** in the Skill Tree inspector, or `xcpc info wiki link|unlink` (user bindings always take highest priority).

---

## Offline Rendering &amp; Millisecond Full-Text Search

- **Native Navigation &amp; Static Extensions**: Parses `mkdocs.yml`, `zensical.toml`, `navigation.md` / `SUMMARY.md`, and flat directory trees natively. Safely expands `--8<--` snippet inclusions confined to the library directory, renders `!!!` admonitions, `???` / `???+` collapsible blocks, synchronized `===` tabbed code blocks, footnotes, tables, and syntax-highlighted code.
- **Offline KaTeX Math &amp; Asset Privacy**: Inline and display formulas typeset offline on the text baseline and copy back as `$…$` source; malformed formulas fall back to inline source without breaking the page. Local static images load directly, while remote `http://` / `https://` images are never fetched automatically and display an **External image not loaded** card with a link to open them in your browser.
- **Short-to-Long Full-Text Recall**: Supports instant competitive programming alias routing (such as `DP`, `BIT`, and `SAM`) alongside full-text matching from single characters to full phrases. Results group one row per article across all libraries — ranked by exact title, alias, title match, section heading, and body excerpt — and jump straight to the matching section. Upstream directory reorganizations and page renames are tracked via redirects so your Skill Tree links stay intact.

---

## Reading Workflow &amp; Cross-Space Linkages

- **Multi-Tab &amp; Keyboard Flow**: Browse across multiple tabs (`Ctrl+T` / `Ctrl+W`; the tab strip appears once two or more tabs are open), with new tabs listing recently read pages. In-page find (`Ctrl+F` / `/`) floats at the top right (`Enter` / `Shift+Enter` cycles hits), and `[` / `]` step to the previous or next page in the table of contents. In narrow windows the sidebar collapses and floats over the page when opened. The global Command Palette (`Ctrl+K`) supports prefix routing: `oi:` (OI-wiki), `cp:` (CP-Algorithms), and `skill:` (skill nodes).
- **Notes Linkage**: **Add a note / Notes N** at the bottom of every article opens [Notes](../notes/index.md) filtered to that page, automatically linking any new note you publish; notes stay in your workspace's `notes/` directory and never touch upstream wiki files.
- **Skill Tree Linkage**: Article headers display linked Skill Tree nodes (showing proficiency once above 0%; clicking jumps directly to **Training → Skill Tree**), and the Skill Tree node inspector opens the matching wiki article right at the linked section.
- **Algorithm Snippets Linkage**: Code blocks expose a hover **Copy** action, and linked snippets in the **Snippets** space jump back to the corresponding offline wiki article in one click.
