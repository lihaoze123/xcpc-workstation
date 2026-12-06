---
title: Offline Algorithm Wiki
---

# Offline Algorithm Wiki

![XCPC Workstation Offline Algorithm Wiki: sidebar TOC search with native offline KaTeX math and table rendering](../assets/images/info-wiki.png)

The **Wiki** view turns local open-source algorithm repositories and personal Markdown notes into an offline, millisecond-searchable reference book with Skill Tree / Algorithm Snippets / MCP linkages — with zero Python, MkDocs, or Node.js runtime dependencies.

## Dual-Track Content Sources &amp; Licensing

- **Install `knowledge_pack` Plugins in Place (Recommended) &amp; Standalone Packs**: Browse and install pure declarative `knowledge_pack` plugins via **Get More** in the Wiki empty state, **Manage Libraries**, or **Settings → Extensions** (zero JavaScript, exempt from `pending_trust` prompts). Enabling a plugin indexes it immediately; disabling or uninstalling removes it from the index and re-enabling restores its skill links. You can also import standalone `.kpack.tar.zst` archives from **Manage Libraries**. Each pack enforces a **64 MiB** size cap (`xcpc info wiki pack-build` automatically splits large bitmaps into a companion `*-media.kpack.tar.zst` archive when exceeded). CC BY-SA 4.0 and NonCommercial packs require full TASL attribution (`title`, `author`, `source`, `license_url`) plus a `LICENSE` file and render a fixed attribution footer on every article.
- **Direct Local Directory Mount**: Mount a local `git clone --depth=1` checkout of OI-wiki, CP-Algorithms, or your own Markdown notes directory directly (or run `xcpc info wiki mount <dir>`). The engine reads the directory without copying or writing back to upstream files; after running `git pull`, the Wiki syncs incrementally in the background when opened, and **Manage Libraries** (top right) syncs on demand. Folders with no Markdown pages are not mounted. If a mounted folder is moved or deleted, its index stays readable and **Manage Libraries** marks it **Folder not found**; **Locate** points it at the new location while keeping your skill links. The first mount of a large repository shows indexing progress in the bottom-right corner.
- **Custom Skill Tree Mapping**: Knowledge packs can declare `skill_map_file` in `pack.toml` (or place `xcpc-skills.toml` in a local mounted folder) with `[[links]]` entries targeting any skill node ID. You can also bind or unlink pages from both sides — either via **Link skill** in the Wiki article header, **Link page** in the Skill Tree node inspector, or `xcpc info wiki link|unlink` — with priority `user > pack > builtin`.

---

## Pure-Rust Offline Parsing &amp; Rendering

- **Tolerant Navigation Parsing**: Natively parses `mkdocs.yml` (safely ignoring Python-specific tags), `zensical.toml`, `literate-nav` (`navigation.md` / `SUMMARY.md`), and flat directory trees.
- **Static Markdown Extensions**: Safely expands `--8<--` snippet inclusions (strictly confined to the pack directory with cycle/depth guards and zero remote URL fetching), shows `!!!` admonitions as tinted callouts and `???` / `???+` as disclosures (`???+` open by default), and switches `===` tabbed code blocks together across a page by label; footnotes, tables, and syntax-highlighted code render natively.
- **Offline Math &amp; Asset Sandbox**: Inline and display formulas are typeset offline by the built-in KaTeX engine, appear together with the text on the baseline, and copy back as their `$…$` source; a formula that cannot be typeset shows its source in place without affecting the article. Local static images are validated against path traversal; remote `http://` / `https://` images are never loaded automatically and show an **External image not loaded** card that can open them in the browser.

---

## Three-Layer Hybrid Search &amp; Incremental Sync

- **Short-to-Long Query Recall**: Combines instant title and competitive-programming alias routing (e.g., `DP`, `BIT`, `SAM`), an external-content FTS5 `trigram` body index, and a pre-tokenized CJK bigram / ASCII short-term index for millisecond recall from single characters to full phrases.
- **One Row per Page**: Results are grouped by page across every library and ranked by exact title, alias, title prefix, title substring, section heading, then body matches. Section hits show the section path and how many other sections matched; body hits show an excerpt with the query in bold; opening a result jumps to the matched section.
- **Incremental Sync &amp; Refactor-Resilient Identity**: Incremental sync short-circuits unchanged files via metadata and SHA-256 hashes while tracking `--8<--` reverse dependencies. `<dataDir>/info.db` maintains logical `doc_uid` identities and transitive upstream redirect chains so skill links survive upstream directory reorganizations.

---

## Reading Workflow &amp; Bidirectional Linkages

- **Multi-Tab &amp; Keyboard Flow**: Supports multi-tab browsing (`Ctrl+T` / `Ctrl+W`; the tab strip appears with two or more tabs), and a new tab lists recently read pages. In-page find (`Ctrl+F` / `/`) floats over the top-right corner of the page, with `Enter` / `Shift+Enter` moving between matches; `[` / `]` open the previous / next page of the contents. The contents sidebar expands to and highlights the page shown; in narrow windows it collapses and floats over the page when opened. The **Wiki** group of the global Command Palette (`Ctrl+K`) supports Zeal/Dash-style prefix routing: `oi:` (OI-wiki), `cp:` (CP-Algorithms), and `skill:` (skill nodes).
- **Notes Entry**: **Add a note / Notes N** at the end of each page opens the page's notes in [Notes](../notes/index.md), where a new note links the page automatically; notes live in the workspace's `notes/` and never touch upstream files.
- **Skill Tree Linkage**: Article headers display linked Skill Tree nodes (with proficiency once above 0%; clicking jumps to **Training → Progression**), and the Skill Tree node inspector opens the associated wiki page at the linked section.
- **Algorithm Snippets Linkage**: Code blocks offer **Copy** on hover. Linked snippets in the **Snippets** space can jump back to the corresponding offline wiki article in one click.
