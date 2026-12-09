---
title: Offline Standings & Local VP
---

# Offline Standings &amp; Local VP

![XCPC Workstation Info Hub Standings Browser: layered by contest type and season with VP history and cross-type search](../assets/images/info-board.png)

The **Standings** view has three levels: **browse → contest page → final standings or a VP**. The contest page shows nothing that gives results away, and final standings load only when you ask for them. Every standings source is normalized into a unified model before caching, and rankings are recomputed in memory by the Rust engine for any cutoff time, freeze window, or scoring ruleset.

## Browsing Contests

- **By Type and Season**: A segmented control on the left of the toolbar switches contest types (ICPC, CCPC, Provincial, Campus, UCup, etc.) on the same row as the search box; below, contests are grouped by season (newest first), province, or school in a fixed-column grid showing short name (such as "Xi'an"), date, and VP status. The grouping comes entirely from the standings sources; contests without one are filed under **Other** by year. Same-named types from several sources are shown together.
- **Cross-Type Search**: The search field on the right searches every type and groups results as "type › season".
- **Folded Warmups**: A contest's warmup round is folded under it; switch between **Contest** and **Warmup** on the contest page.
- **Spoiler-Free Contest Page**: The contest page shows the full title, date, duration, problem count, **Start VP / Options / View standings**, your past VPs (when present), and a spoiler-free two-column problem list (letters and titles only, without solve counts or first solves; clicking adds the problem to Practice and selects it, while hovering reveals an external OJ link). While a VP is running, **Training → Overview** shows a line above the stats with the contest name and time remaining; click it to return to the live standings, or choose **Continue VP** from the **Go to** group in the command palette (`Ctrl+K`).
- **State Preservation**: The contest page, final standings, and a VP each return one level with **←** at the top left. Switching to another section and back to **Standings** returns to the same page and scroll position, and a running VP keeps its clock.

---

## Final Standings &amp; Three Open Protocols

- **One High-Density Virtualized Scoreboard**: Final standings, a running VP, and its review share the same virtualized scrolling table with zero pagination lag. A single `#` column shows the official rank, with `*` for unofficial teams; **Official only** is on by default and hides them. Cells use text color alone: green for accepted, red for rejected, and gray for pending after the freeze. Gold, silver, and bronze appear as a bar at the row start and a cutoff line under the last medalist of each tier. Problem headers show the label and solve count, and first solves are highlighted. In a narrow window the problem columns scroll sideways while rank and team stay pinned on the left. Filter instantly by team or organization, and press a team row to see its submission timeline in a side panel. Final standings use the original contest rules.
- **Three Native Open Protocols**:
  - **RankLand (`.srk.json`)**: Import local `.srk.json` files directly, subscribe to remote HTTPS `.srk.json` endpoints, or fetch on demand via official directory index plugins.
  - **XCPCIO Static Protocol**: Subscribe to XCPCIO-compatible HTTPS mirrors (`contest_list.json` + `config.json`/`team.json`/`run.json`) or import local XCPCIO directories and `.zip` archives.
  - **CLICS Contest API**: Connect to read-only HTTPS REST endpoints (such as DOMjudge `/api/v4`) or import local CLICS Contest Package directories and `.zip` archives.
- **In-Place Sources &amp; Local Import**: Install standings source plugins via **Get More** in the empty state or **Manage Sources**, or choose **Import from file** (or run `xcpc info board import-local <path>`) to auto-detect `.srk.json`, XCPCIO directories/ZIPs, and CLICS directories/ZIPs; the imported contest opens on its contest page. Remote fetches enforce `https://` (loopback exempt), and both remote payloads and local ZIP extraction enforce strict size caps and Zip Slip protection.
- **Compressed Cache &amp; Cleanup**: Full team and run payloads are stored as compressed files under `<dataDir>/board_cache/` to keep `info.db` compact. Clear cached board payloads at any time from **Manage Sources** or via `xcpc info board clear-cache` without affecting saved VP history.

---

## Local VP: Anti-Spoiler 5-Hour Simulation

- **One-Click Start**: **Start VP** begins immediately with the original contest rules and a simulated last-hour freeze, reusing your last team name. Use the **Options** menu next to it to switch the scoring ruleset (original, ICPC, or CCPC 2026) or turn the freeze off.
- **Clock &amp; Live Standings**: The header shows elapsed / total time over a thin progress line whose freeze window is tinted. Pause and resume are in the header; playback speed (`1× / 2× / 5× / 10×`) and ±5-minute corrections are in the `⋯` menu. Standings include only runs up to the current elapsed time, with your team pinned on top along with its gap to the next medal cutoff. Press your team name to rename it.
- **Zero-Dependency Manual Scoring**: Press a problem cell in your pinned row to open a popover that records `+AC` / `+WA` at the current elapsed time and lists that problem's earlier runs for editing or deletion. Keyboard: a problem letter opens its popover, `Enter` records AC, `W` records WA.
- **Post-VP Review &amp; Training Sync**:
  - The VP ends by itself when time is up; press **End** and confirm to finish early. The scoreboard then unfreezes, one summary line shows your final rank, medal, solved count, and penalty. **Review notes N** on the header opens the round's notes in [Notes](../notes/index.md). What to upsolve lives in **Training → Practice**, where the round's open problems come first, most solved on site first.
  - When the session finishes, problems accepted during the VP are recorded in the active workspace's training log (`training/logs.jsonl`) and count toward the Training overview and Progression; nothing is written when no workspace is open or in `--read-only` mode. When finishing from the CLI, pass the workspace: `xcpc -w <workspace> info vp finish <session-id>`.
