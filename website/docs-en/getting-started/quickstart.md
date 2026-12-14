# Quickstart

Pick the track that matches what you want to do first — you can get up and running in just a few minutes.

## Track 1: Competitive Programming Practice & Review (Recommended)

### 1. Create a Personal Workspace & Complete the 3-Step Checklist

1. Launch **XCPC Workstation** and click **Quick Start** on the welcome page to initialize and open your default personal space (e.g. `~/XCPC`), or click **New Workspace → Practice & Training** / **Open Folder…** (`Ctrl+O`) to pick any directory (an existing workspace opens directly, an empty folder initializes silently, and a non-empty plain folder asks for confirmation). Use one long-lived workspace for personal practice; choosing **Practice & Training** hides the **Authoring** space automatically (re-enable anytime under **Settings → Appearance**) and enables portable workspace configuration (`.xcpc/profile.toml`) for multi-machine Git sync. Even without a workspace open, you can browse **Info** read-only (schedule, standings, directory, and installed offline wiki).
2. In a newly created blank personal workspace, **Training → Overview** displays a **3-step skippable onboarding checklist** (click **Skip** at the top right anytime to go straight to the overview):
   - **Step 1 — Extensions & OJ Accounts**: Install the **Competitor Recommended Pack** in one click with a single combined permission confirmation (popular OJ sync plugins, open standings sources, the OI-wiki offline pack, and Graph Editor), then enter your Codeforces / AtCoder handles or add Luogu, NowCoder, and QOJ in place.
   - **Step 2 — External Editor & Browser Capture**: Choose your external editor preset (VS Code, Cursor, Neovim, CLion, or a custom command) and optionally turn on the localhost-only Browser Capture toggle (off by default, listening on `127.0.0.1:10043`).
   - **Step 3 — Compiler Check & First Problem**: Automatically checks your local `g++` / `clang++` toolchain (offering one-click editor config generation when ready, or concise OS-specific install commands when missing), then paste any problem URL or enter a title to open your first problem in the floating practice window.
3. Once verified, incremental sync starts automatically. Open **Training → Overview** for your past-year heatmap, 5-level self-rated difficulty distribution, tag breakdown, and per-OJ Rating curves, and explore **Skill Tree**, **Problem Sheets**, and **Achievements** in the same space. You can adjust any setting later under **Settings → Accounts / Extensions / Practice**.

### 2. Browser Capture & Floating Practice Window

After completing [C++ & Editor Environment](./cpp-environment.md), run through your daily solving loop:

1. Open any supported problem page (Codeforces, AtCoder, Luogu, NowCoder, QOJ, etc.) and click the **Competitive Companion** browser icon. The problem and its sample cases are captured into **Training → Practice** and a local practice directory is created automatically.
2. Open the pinned **floating practice window** alongside VS Code / Cursor editing `main.cpp`:
   - Every save triggers automatic compilation and sample testing, with line-by-line diffs on mismatches;
   - On single-screen setups, click the title-bar **Collapse** button to fold the window into a single-row **compact capsule mode** that stays out of your editor's way (collapsed and pinned states are remembered independently, and auto-runs on save never pop the window open unexpectedly);
   - Both expanded and compact modes support `Ctrl+Enter` (re-run), `Ctrl+Shift+C` (expand used snippets from `#include "snippets.h"` and copy single-file code), and `Ctrl+Tab` (switch problems).

### 3. Local VP, Offline Wiki & Rich Notes Review

1. Switch to **Info**:
   - **Schedule / Directory / Feeds**: Check upcoming contests, maintain favorite links and group IDs, and read official announcements plus custom RSS / Atom / JSON Feeds with `j` / `k` keyboard navigation.
   - **Boards & Local VP**: Install a standings source via **Get More** or import local `.srk.json` / XCPCIO / CLICS files. Open any spoiler-free contest page and click **Start VP** for a 5-hour live frozen simulation with pinned team-row keyboard scoring, post-contest unfreeze, and suggested upsolve order.
   - **Offline Wiki**: Install an offline knowledge pack or mount a local `git clone` of OI-wiki / CP-Algorithms for millisecond full-text search and offline KaTeX rendering.
2. Switch to **Notes**: Write ideas, mistake logs, and VP postmortems in a timeline stream with KaTeX math, `/` slash commands, `#tag` filters, and `@` links to problems, VPs, wiki pages, skill nodes, and snippets. Promote reusable code blocks into **Snippets** in one click, and typeset a print-grade **Team Reference Document (TRD)** before contests.
3. Toggle the **Built-in AI Companion Panel** on the right anytime to ask directly about the problem, snippet, note, or VP currently open (e.g., "check edge cases in this solution", "review this VP") — or turn off the master switch in **Settings → AI** for zero UI trace.

---

## Track 2: Problem Authoring, Contests & Publishing

1. Launch **XCPC Workstation**, click **New Workspace** → **Authoring & Publishing**, choose a default statement layout, and click **Create from Example** to unpack the bundled example workspace (complete with sample problems, Typst typesetting showcases, strictly verifiable problem packages, example contests, snippets, and a TRD).
2. Browse groups and live previews in **Authoring → Library**, then open any problem or **Contests → `welcome-round`** in **Publishing Studio**. Edit with the rich Block Editor (with lossless switching to raw source), watch millisecond incremental PDF previews, and export statement and editorial booklets.
3. Switch to the Studio **Build** view to run test matrices, stress tests, interactive & OI subtask strict verification, or export lossless **XCPC packages (`.xcpc.zip`)**, **Hydro**, or **DOMjudge** packages.

!!! tip "Command Palette, Appearance & Extensions"
    - Press ++ctrl+k++ (++cmd+k++ on macOS) to jump to problems, contests, notes, snippets, wiki articles (`oi:` / `cp:` / `skill:`), or type `>` for actions; press ++ctrl+slash++ for all shortcuts.
    - Open **Settings → Appearance** to hot-switch English / Simplified Chinese, **9 built-in light/dark color presets**, sidebar visibility/order, and editor typography; open **Settings → Extensions** to manage all plugins and official mirror settings.

---

## Track 3: Command Line (CLI)

Install `xcpc` under **Settings → Workspace → Command Line and MCP** or [download the standalone CLI](./installation.md). To run `xcpc` by name in a terminal, add its directory to `PATH`.

The commands below walk through daily competitor workflows first, followed by authoring and publishing (`env`, `practice`, `run`, and `stress` work globally without a workspace):

```bash
# 1. C++ diagnostics, precompiled header cache, and VS Code / clangd setup
xcpc env doctor
xcpc env pch build
xcpc env setup

# 2. Local practice: open a problem, run samples + bundle & copy, and 3-file stress testing
xcpc practice open codeforces:1999A
xcpc run --bundle --copy
xcpc stress --save-to-samples

# 3. Configure an OJ handle, sync training data, search offline wiki, and list standings
xcpc sync handle codeforces tourist
xcpc sync
xcpc info wiki search "segment tree"
xcpc info board list

# 4. Authoring & publishing: unpack example workspace, build PDFs, strict verify & export
xcpc init --example --lang en ./my-xcpc
xcpc -w ./my-xcpc build contest welcome-round
xcpc -w ./my-xcpc build contest welcome-round --editorial
xcpc -w ./my-xcpc package build interval-sum --strict
xcpc -w ./my-xcpc export xcpc contest welcome-round
```

!!! note "Workspace Discovery"
    `xcpc` resolves the workspace root (marked by `workspace.toml`) in this order:
    1. `-w <DIR>` / `--workspace <DIR>`
    2. `XCPC_WORKSPACE` environment variable
    3. Walking upward from the current working directory

    When running commands inside `./my-xcpc`, `-w ./my-xcpc` can be omitted.

## Continue Exploring

- Multi-platform sync, floating practice window, skill tree, and sheets: [Training & Practice](../training/index.md)
- Rich-text notes timeline and bidirectional links: [Notes](../notes/index.md)
- Schedule, directory, feeds, offline standings & local VP, and offline wiki: [Info Hub](../info/index.md)
- `snippets.h` single-file bundler, three-source verification, and TRD publishing: [Snippets & TRD](../templates-trd/index.md)
- Built-in AI companion panel and external MCP clients: [Built-in AI Assistant](../cli-mcp/builtin-ai.md) · [MCP Server](../cli-mcp/mcp.md)
- Open directory layout and Git collaboration: [Workspace & Open Directory](../publishing/workspace.md)
