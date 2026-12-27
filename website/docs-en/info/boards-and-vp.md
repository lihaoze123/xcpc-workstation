---
title: Offline Standings & Local VP
---

# Offline Standings & Local VP

![XCPC Workstation Info Hub Standings Browser: layered by contest type and season with VP history and cross-type search](../assets/images/info-board.png)

The **Standings** view follows a three-level hierarchy: **browse → spoiler-free contest page → final standings or local VP**. The contest page reveals nothing about final results, and final standings load only when you explicitly open them. All standings sources are normalized locally so rankings can be recomputed offline for any cutoff time, freeze window, or scoring ruleset.

---

## Browsing Contests & Spoiler-Free Contest Page

A segmented control on the left switches contest types (ICPC, CCPC, Provincial, Campus, UCup, etc.), while the right side provides an **All / Unplayed** filter (shown once you have at least one VP record and combined orthogonally with contest types and search) alongside a cross-type search box. Contests are grouped by season (newest first), province, or school, displaying short names, dates, and past VP badges. Warmup rounds fold beneath their main contest and toggle on the contest page.

Clicking a contest opens the spoiler-free contest page, showing the full title, date, duration, problem count, **Start VP / Options / View standings**, past VP records, and a two-column problem list with only problem letters and titles — never solve counts or first solves. When a writable workspace is open, the problem section header offers **Link OJ contest** (changing to **Edit OJ link** once bound) so you can attach a Gym or QOJ contest URL before starting a VP and refresh titles and external problem links in place. Clicking a problem adds it to **Training → Practice** and selects it; hovering reveals an external OJ link.

Navigate back one level with **←** at the top left. Switching to Practice or Wiki and returning to **Standings** restores your exact page and scroll position while a running VP keeps its clock; jump back anytime via **Continue VP** or the Command Palette (`Ctrl+K`).

---

## Local VP: Anti-Spoiler 5-Hour Simulation

![XCPC Workstation 5-hour local VP: frozen countdown progress bar, pinned team row scoring, and real-time recalculated high-density standings](../assets/images/info-vp.png)

Click **Start VP** to launch immediately under the original contest rules with a simulated final-hour freeze, reusing your last team name. Use the adjacent **Options** menu to switch scoring rulesets (original, ICPC, or CCPC 2026) or turn off the freeze. Standings recompute dynamically using only submissions up to your current elapsed time so future runs and post-freeze verdicts are never spoiled.

The header displays elapsed / total time over a slim progress bar with a tinted freeze window; pause and resume sit in the header while playback speed (`1× / 2× / 5× / 10×`), ±5-minute adjustments, and **Link OJ contest…** (available when a writable workspace is open, enabling one-click external problem links from scoreboard column headers mid-VP) live in the `⋯` menu. **Your team row stays pinned at the top** with a neutral tint and a left brand accent bar, showing your live rank, penalty, and exact gap to the next medal cutoff; click your team name to rename it.

Manual scoring needs no external service: click any problem cell in your pinned row to record `+AC` / `+WA` at the current elapsed time, or edit and delete earlier runs for that problem. Keyboard flow works just as fast — press a problem letter to open its popover, `Enter` for AC, and `W` for WA.

### Portable VP History & Post-Contest Sync

Starting, recording, and finishing a local VP all require an open writable workspace: operations return `no_workspace` without a workspace and `read_only` under `--read-only`. Each VP session and its run timeline are stored as an individual JSON file under `<workspace>/training/vp/<session_id>.json`, keeping sessions Git-friendly across machines and hot-reloaded on external changes. Clicking **Start VP** in the desktop app without an open workspace shows an error toast.

The VP concludes automatically when time expires, or early via **End** with confirmation. The scoreboard then unfreezes with a top summary of final rank, medal, solved count, and penalty; click **Review notes N** in the header to jump straight to that round's [Notes](../notes/index.md). Problems solved during the VP are recorded in the active workspace's training log and count toward Overview, the heatmap, and Progression, while unsolved problems appear in [Training → Practice](../training/practice-workbench.md) sorted by on-site solves so you know what to upsolve first. Once you link the round to an OJ contest from the contest page, active VP `⋯` menu, or **Practice**, subsequent ACs reconcile automatically. Finishing from the terminal also requires a writable workspace via `xcpc -w <workspace> info vp finish <session-id>`.

---

## Final Standings & Three Open Protocols

Final standings, live VPs, and post-VP reviews share one virtualized scrolling table with zero pagination lag. A single `#` column shows official ranks (`*` for unofficial teams; **Official only** is enabled by default). Cells distinguish accepted (green), rejected (red), and frozen pending (gray) verdicts; gold, silver, and bronze tiers show row-start accent bars and cutoff lines, with first solves highlighted. In narrow windows, problem columns scroll horizontally while rank and team stay pinned on the left. Filter by team or organization and click any row to inspect its submission timeline.

The standings engine natively supports three open protocols:

- **RankLand (`.srk.json`)**: Local `.srk.json` import, remote HTTPS subscriptions, or extensions.
- **XCPCIO Static Protocol**: Compatible HTTPS mirrors, local directories, or `.zip` archives.
- **CLICS Contest API**: Read-only HTTPS endpoints (DOMjudge `/api/v4`) or local packages.

Install standings extensions via **Get More**, or choose **Import from file** (CLI: `xcpc info board import-local <path>`) to auto-detect any of the three formats and open the contest page directly. Clear cached standings payloads anytime from **Manage Sources** or via `xcpc info board clear-cache` without affecting saved VP history.
