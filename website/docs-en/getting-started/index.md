# Getting Started

**XCPC Workstation** is a local-first all-in-one personal XCPC workstation for daily competitive programming practice, contest preparation, template curation, and problem authoring. It brings together a multi-platform training dashboard &amp; progression system, an Info Hub (directory, feed reader, offline standings &amp; local VP, offline algorithm wiki), Algorithm Snippets &amp; Team Reference Documents (TRD), an open-directory problem library &amp; Typst PDF publisher, problem authoring &amp; export, and native CLI / MCP automation in one lightweight native desktop app.

## Why This Architecture

Everyday competitive programming workflows are often scattered across browser tabs, standalone scripts, and gigabyte-sized TeX installations. XCPC Workstation is built around three architectural decisions:

| Design Choice | How It Works | Practical Benefit |
| :--- | :--- | :--- |
| **Open Directory &amp; Split Storage** | Problems, contests, snippets, and training logs live as plain Markdown + TOML files inside your workspace; cross-workspace OJ caches, feeds, wiki indexes, and UI themes live separately in your user data directory. | Naturally compatible with Git and team collaboration without proprietary database lock-in; personal practice state never pollutes problem files. |
| **Lightweight Native &amp; Built-in Engines** | Non-Electron native desktop app bundling a Rust-native [Typst](https://typst.app/) engine, offline KaTeX math rendering, SQLite FTS5 full-text search, and a real-time local VP standings engine. | No TeX Live, Python, or Node runtime required; low memory footprint with millisecond preview, wiki search, and standings updates. |
| **Unified Rust Core** | The desktop GUI, headless CLI (`xcpc`), and stdio MCP server (`xcpc mcp`) share a single Rust Core. | Identical sync, search, rendering, verification, and read-only safety guards across interactive use, scripts, and AI Agents. |

## Core Workflows

```mermaid
flowchart LR
    Sync["Multi-OJ Sync<br/>CF · AT · Luogu/NowCoder/QOJ"] --> Train["Training &amp; Progression<br/>Skill Tree · Sheets · Achievements"]
    Sources["Directory · Feeds · Boards · Wiki<br/>RSS · RankLand/XCPCIO · OI-wiki"] --> Info["Info Hub<br/>Local VP · Offline Wiki"]
    Snip["Algorithm Snippets<br/>snippets/ · 3-Source Verify"] --> Trd["Team Reference Document (TRD)<br/>Single-File Bundler · Line Hashes"]
    Lib["Open-Directory Library<br/>problems/ · samples/"] --> Pub["Publishing Studio &amp; Contests<br/>Typst PDF · Frozen Snapshots"]
    Lib --> Build["Problem Authoring &amp; Export<br/>testlib.h · XCPC / OJ ZIP"]
    Core["Unified Rust Core"] -.-> Train
    Core -.-> Info
    Core -.-> Trd
    Core -.-> Pub
    Core -.-> Build
```

1. **Training &amp; Progression**: Built-in incremental sync for Codeforces and AtCoder plus in-place official OJ extensions (Luogu, NowCoder, QOJ) with built-in web sign-in. Merges external submissions with local `training/logs.jsonl` into a past-year heatmap, self-rated difficulty distribution, Rating curves, Algorithm Skill Tree, three-layer problem sheets, and milestone achievements. See [Training Dashboard](../training/index.md).
2. **Info Hub**: Unifies curated resource directories, a distraction-free feed reader (with built-in official announcements &amp; release notes), offline standings &amp; spoiler-free 5-hour local VP (RankLand / XCPCIO / CLICS), and an offline algorithm wiki supporting local OI-wiki / CP-Algorithms mounts and knowledge packs. See [Info Hub](../info/index.md).
3. **Algorithm Snippets &amp; TRD**: Single-source management for C++ templates, math notes, and verification scripts under `snippets/` and `trds/`, with `#include` dependency DAG resolution, single-file bundler (`xcpc bundle`), three-source verification, and print-grade `trd-compact` / `trd-book` templates. See [Snippets &amp; TRD](../templates-trd/index.md).
4. **Library &amp; Publishing**: Store statements, samples, images, and editorials under `problems/<slug>/`, assemble contests by live reference in `contests/<id>/`, compile statement and editorial PDFs in milliseconds with zero TeX setup, and freeze read-only snapshots. See [Workspace &amp; Open Directory](../publishing/workspace.md).
5. **Problem Authoring &amp; Export**: Build and verify traditional, stdio/functional interactive, multi-run communication, and OI subtask problems locally with `g++` / `clang++` and bundled `testlib.h`, then exchange lossless XCPC packages (`.xcpc.zip`), Polygon ZIPs, or DOMjudge / Hydro packages. See [Problem Authoring &amp; Export](../problem-build/index.md).
6. **Plugins &amp; AI Agent**: Manage extensions in **Settings → Extensions** or install in place via **Get More** dialogs; connect `xcpc` CLI and `xcpc mcp` (with built-in guide resources) to scripts and AI coding assistants. See [Plugins](../plugins/index.md) and [MCP Server](../cli-mcp/mcp.md).

## Typical Use Cases

- **Daily Competitive Programming Workstation**: Track cross-platform practice and skill growth, simulate past regional contests offline via local VP, read offline algorithm references with personal notes, and maintain a verified template library.
- **Git-Based Contest Authoring Teams**: Create a dedicated workspace repository for a contest (optionally hiding **Training** and **Info** in **Settings → Sidebar** to keep only **Authoring**) so authoring, verification, typesetting, and finalization flow through standard Git branches and pull requests.
- **Headless CI &amp; AI Agent Environments**: Install only the `xcpc` CLI on servers or terminals to run `xcpc sync`, `xcpc info`, `xcpc check`, `xcpc build`, `xcpc package build --strict`, or `xcpc mcp`.

!!! note "Scope"
    XCPC Workstation is strictly local-first: it does not ship cloud accounts or real-time online collaboration, and it does not export LaTeX source. Multi-author collaboration relies on plain-text open directories and Git.

## Next Steps

- [Installation](./installation.md): Download the desktop installer or standalone CLI for your OS.
- [Quickstart](./quickstart.md): Follow either the Training &amp; Contest Prep track or the Authoring &amp; Publishing track in minutes.
- [Fonts](./fonts.md): Learn about bundled fonts, CJK fallback chains, and FounderType setup for exact `olymp.sty` parity.
