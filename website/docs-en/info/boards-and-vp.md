---
title: Offline Standings & Local VP
---

# Offline Standings &amp; Local VP

![XCPC Workstation Info Hub Standings Browser: layered by contest type and season with VP history and cross-type search](../assets/images/info-board.png)

The **Standings** view follows a clean three-level hierarchy: **browse → spoiler-free contest page → final standings or local VP**. The contest page reveals nothing about final results, and final standings load only when you explicitly open them. All standings sources are normalized locally so rankings can be recomputed offline for any cutoff time, freeze window, or scoring ruleset.

---

## Browsing Contests &amp; Spoiler-Free Contest Page

- **By Type, Season, and Unplayed Filter**: A segmented control on the left switches contest types (ICPC, CCPC, Provincial, Campus, UCup, etc.), while the right side provides an **All / Unplayed** filter (shown once you have at least one VP record and combined orthogonally with contest types and search) alongside a cross-type search box. Contests are grouped by season (newest first), province, or school, displaying short names, dates, and past VP badges. Warmup rounds fold cleanly beneath their main contest and toggle on the contest page.
- **Spoiler-Free Contest Page &amp; In-Place OJ Contest Binding**: Displays the full title, date, duration, problem count, **Start VP / Options / View standings**, past VP records, and a **spoiler-free two-column problem list** showing only problem letters and titles — never solve counts or first solves. When a writable workspace is open, the problem section header offers **Link OJ contest** (changing to **Edit OJ link** once bound) so you can attach a Gym or QOJ contest URL before starting a VP and refresh titles and external problem links in place. Clicking a problem adds it to **Training → Practice** and selects it; hovering reveals an external OJ link.
- **Preserved State &amp; Instant Return**: Navigate back one level with **←** at the top left. Switching to Practice or Wiki and returning to **Standings** restores your exact page and scroll position while a running VP keeps its clock; jump back anytime via **Continue VP** or the Command Palette (`Ctrl+K`).

---

## Local VP: Anti-Spoiler 5-Hour Simulation

![XCPC Workstation 5-hour local VP: frozen countdown progress bar, pinned team row scoring, and real-time recalculated high-density standings](../assets/images/info-vp.png)

- **One-Click Start &amp; 5-Hour Frozen Recalculation**: Click **Start VP** to launch immediately under the original contest rules with a simulated final-hour freeze, reusing your last team name. Use the adjacent **Options** menu to switch scoring rulesets (original, ICPC, or CCPC 2026) or turn off the freeze. Standings recompute dynamically using only submissions up to your current elapsed time so future runs and post-freeze verdicts are never spoiled.
- **Clock Controls, Mid-VP Binding &amp; Pinned Team Row**: The header displays elapsed / total time over a slim progress bar with a tinted freeze window; pause/resume sit in the header while playback speed (`1× / 2× / 5× / 10×`), ±5-minute adjustments, and **Link OJ contest…** (available when a writable workspace is open, enabling one-click external problem links from scoreboard column headers mid-VP) live in the `⋯` menu. **Your team row stays pinned at the top** (distinct neutral tint with a brand accent bar on the left), showing your live rank, penalty, and exact gap to the next medal cutoff; click your team name to rename it.
- **Zero-Dependency Manual Scoring**: Click any problem cell in your pinned row to record `+AC` / `+WA` at the current elapsed time, or edit/delete earlier runs for that problem. Keyboard flow works just as fast: press a problem letter to open its popover, `Enter` for AC, and `W` for WA.
- **Portable VP History, Post-Contest Review &amp; Training Sync**:
  - When a workspace is open, each VP session and its run timeline are stored as an individual JSON file under `<workspace>/training/vp/<session_id>.json` (Git-friendly, synced across machines, and hot-reloaded on external changes; read-only browsing without a workspace falls back to `<dataDir>/info.db`).
  - The VP concludes automatically when time expires, or early via **End** with confirmation. The scoreboard then unfreezes with a top summary of final rank, medal, solved count, and penalty; click **Review notes N** in the header to jump straight to that round's [Notes](../notes/index.md).
  - Problems solved during the VP are automatically recorded in the active workspace's training log (counting toward Overview, the heatmap, and Progression; skipped if no workspace is open or under `--read-only`). Unsolved problems appear in [Training → Practice](../training/practice-workbench.md) sorted by on-site solves so you know what to upsolve first — and once you link the round to an OJ contest from the contest page, active VP `⋯` menu, or **Practice**, subsequent ACs reconcile automatically.
  - When finishing from the terminal, pass your workspace to sync records: `xcpc -w <workspace> info vp finish <session-id>`.

---

## Final Standings &amp; Three Open Protocols

- **High-Density Virtualized Scoreboard**: Final standings, live VPs, and post-VP reviews share one virtualized scrolling table with zero pagination lag. A single `#` column shows official ranks (`*` for unofficial teams; **Official only** is enabled by default). Cells distinguish accepted (green), rejected (red), and frozen pending (gray) verdicts cleanly; gold, silver, and bronze tiers show row-start accent bars and cutoff lines, with first solves highlighted. In narrow windows, problem columns scroll horizontally while rank and team stay pinned on the left. Filter instantly by team or organization and click any row to inspect its submission timeline.
- **Three Native Open Protocols**:
  - **RankLand (`.srk.json`)**: Import local `.srk.json` files, subscribe to remote HTTPS endpoints, or fetch on demand via standings extensions.
  - **XCPCIO Static Protocol**: Subscribe to compatible HTTPS mirrors or import local XCPCIO directories and `.zip` archives.
  - **CLICS Contest API**: Connect to read-only HTTPS REST endpoints (such as DOMjudge `/api/v4`) or import local CLICS Contest Package directories and `.zip` archives.
- **In-Place Sources &amp; Local Import**: Install standings extensions via **Get More**, or choose **Import from file** (CLI: `xcpc info board import-local <path>`) to auto-detect any of the three formats and open the contest page directly. Clear cached standings payloads anytime from **Manage Sources** or via `xcpc info board clear-cache` without affecting saved VP history.
