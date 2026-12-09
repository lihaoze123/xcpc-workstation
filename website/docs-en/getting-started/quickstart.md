# Quickstart

Pick the track that matches what you want to do first — you can get up and running in just a few minutes.

## Track 1: Daily Training &amp; Contest Prep (Recommended)

### 1. Create a Personal Workspace &amp; Sync OJs

1. Launch **XCPC Workstation** and click **Quick Start** on the welcome page to initialize and open your default personal space (e.g. `~/XCPC`), or click **Open Folder…** (`Ctrl+O`) to pick any folder (an existing workspace opens directly, an empty folder initializes silently, and a non-empty plain folder asks for confirmation before initializing). Use one long-lived workspace for personal practice and separate repositories for team problem authoring; choosing **Practice &amp; Training** hides the **Authoring** space from the sidebar automatically (re-enable anytime under **Settings → Sidebar**). Even without a workspace open, you can browse **Info** read-only (schedule, standings, directory, and installed offline wiki).
2. From the welcome page or the top of the **Get More** dialog, use **Competitor Recommended Pack** to install popular OJ sync plugins, open scoreboard sources, the OI-wiki offline pack, and Graph Editor in one click with a single combined permission confirmation.
3. Enter your Codeforces / AtCoder handles in the onboarding card or **Settings → Accounts**. To add Luogu, NowCoder, or QOJ individually, click **Add OJ…** at the bottom to install the official extension in place and complete built-in web sign-in if required.
4. Once verified, incremental sync starts automatically. Open **Training → Overview** for your past-year heatmap, self-rated difficulty distribution, tag breakdown, and Rating curves, and **Training → Progression** for the Algorithm Skill Tree, problem sheets, and achievements.
5. In **Training → Submissions**, click **Add to Library** on any problem you want to review to save its statement and samples locally for personal editorial notes.

### 2. Set Up the Info Hub (Local VP, Offline Wiki &amp; Feeds)

1. Press `Ctrl+2` (`⌘+2` on macOS) to switch to the **Info** space:
   - **Directory**: Click **Get More** to install curated directory packs, or click **Add** to maintain personal links and copyable group IDs.
   - **Feeds**: Official announcements and release notes are built in; click **Add Feed** to subscribe to any blog or community RSS / Atom / JSON Feed with `j` / `k` keyboard reading.
   - **Boards**: Install a standings source via **Get More** or import local `.srk.json` / XCPCIO / CLICS files. Open any contest's spoiler-free page and click **Start VP** to simulate a 5-hour frozen contest and sync your upsolve notes to training logs afterward.
   - **Wiki**: Install an offline knowledge pack via **Get More**, or mount a local `git clone` of OI-wiki / CP-Algorithms in **Manage Knowledge Bases** for millisecond search; quick records and reviews go to the **Notes** space, where `@` links problems, VPs, and wiki pages.

### 3. Curate Algorithm Snippets &amp; TRD

1. Switch to **Snippets** to organize C++ templates under `snippets/` with self-tests or Library Checker verification.
2. Create a **Team Reference Document (TRD)** to arrange chapters and preview print-grade 3-column (`trd-compact`) or book (`trd-book`) PDFs live.

---

## Track 2: Problem Authoring, Contests &amp; Publishing

### 1. Explore the Bundled Example Workspace

1. Launch **XCPC Workstation**, click **New Workspace** → **Authoring &amp; Publishing**, choose a default statement layout, and click **Create from Example** to unpack the bundled workspace (complete with sample problems, Typst typesetting showcases, 4 strictly verifiable problem packages, 2 example contests, snippets, and a TRD).
2. Browse groups and live previews in **Library**, then open any problem or **Contests → `welcome-round`** in **Publishing Studio**. Edit Markdown or math formulas to watch millisecond incremental PDF updates, and export statement and editorial PDFs.
3. Switch to the Studio **Build** view to run test matrices, stress tests, interactive &amp; OI subtask verification, or export lossless **XCPC packages (`.xcpc.zip`)**, **Hydro**, or **DOMjudge** packages.

!!! tip "Command Palette, Themes &amp; Extensions"
    - Press ++ctrl+k++ (++cmd+k++ on macOS) to jump to problems, contests, notes, algorithm snippets, wiki articles (`oi:` / `cp:` / `skill:`), or type `>` for actions; press ++ctrl+slash++ for all shortcuts.
    - Open **Settings → Appearance** to hot-switch English / Simplified Chinese and **9 built-in light/dark color presets**; open **Settings → Extensions** to manage all plugins and official repository mirror settings in one place.

---

## Track 3: Command Line (CLI)

The following commands demonstrate training sync, offline wiki search, PDF publishing, and strict verification from the terminal:

```bash
# 1. Configure an OJ handle and sync training data
xcpc sync handle codeforces tourist
xcpc sync

# 2. Search the offline wiki or list cached standings
xcpc info wiki search "segment tree"
xcpc info board list

# 3. Unpack the bundled example workspace (--with-skills installs official AI skills)
xcpc init --example --lang en ./my-xcpc

# 4. Pre-flight check and build contest statement & editorial PDFs (to my-xcpc/build/)
xcpc -w ./my-xcpc check contest welcome-round
xcpc -w ./my-xcpc build contest welcome-round
xcpc -w ./my-xcpc build contest welcome-round --editorial

# 5. Strictly verify a problem package and export XCPC / DOMjudge packages
xcpc -w ./my-xcpc package build interval-sum --strict
xcpc -w ./my-xcpc export xcpc contest welcome-round
xcpc -w ./my-xcpc export domjudge contest welcome-round
```

!!! note "Workspace Discovery"
    `xcpc` resolves the workspace root (marked by `workspace.toml`) in this order:
    1. `-w <DIR>` / `--workspace <DIR>`
    2. `XCPC_WORKSPACE` environment variable
    3. Walking upward from the current working directory

    When running commands inside `./my-xcpc`, `-w ./my-xcpc` can be omitted.

## Continue Exploring

- Multi-platform sync, skill tree, sheets, and achievements: [Training Dashboard](../training/index.md)
- Directory, feeds, offline standings &amp; local VP, and offline wiki: [Info Hub](../info/index.md)
- Verified templates and print-grade TRD publishing: [Snippets &amp; TRD](../templates-trd/index.md)
- Open directory layout and Git collaboration: [Workspace &amp; Open Directory](../publishing/workspace.md)
- Connect `xcpc` to Claude Desktop, Cursor, or Codex: [MCP Server](../cli-mcp/mcp.md)
