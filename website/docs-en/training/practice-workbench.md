---
title: Practice Queue & Floating Window
---

# Practice Queue &amp; Floating Window

**Training → Practice** is your daily workspace for solving, upsolving, and reconciling contests: organize problems by custom groups and sheets on the left, filter and batch-edit in the center, and inspect metadata and submission history on the right. Paired with one-click browser receiving and a floating practice window that judges every save in your external editor, it closes the loop from receiving a problem to rating difficulty and writing a review. Local compilation uses your system C++ toolchain (see [C++ &amp; Editor Environment](../getting-started/cpp-environment.md)).

![XCPC Workstation Practice Queue and Floating Practice Window: three-pane group/sheet sidebar, problem list, property detail pane, and docked floating judge window](../assets/images/practice.png)

---

## Three-Pane Practice Queue

**Practice** uses a **three-pane layout** that brings together local VP rounds, received contests, manually added problems, and synced OJ submissions in one queue. Problem status uses three states: **To do**, **Attempted (`✗`)**, and **Solved (`✓`)**.

- **Left pane (Groups &amp; Sheets sidebar)**: Lists **All**, **Ungrouped**, contest groups (with a trophy icon and `solved/total`), custom groups, and **Problem Sheets** (selecting a sheet lists its problems right in the center pane using the same detail pane and practice window), with a button at the bottom to create new groups.
- **Center pane (Problem list)**:
  - Top toolbar provides the sidebar toggle, live search, status filter (**To do / Solved / All**), **Filter** menu, **+** manual add button, and the browser receiver toggle.
  - Each row shows a normalized problem code (such as `CF 2025D`, `AT abc350_a`, `Luogu P4719`), title, self-rated difficulty dot, and status mark — **never algorithm tags** (spoiler-free).
  - **Ungrouped by default**, ordered by latest activity; choose **Filter → Group by** to section by **Group / Source / Contest / Difficulty**.
  - **Multi-select batch actions**: Hover a row to reveal its checkbox or use `Ctrl` / `Shift` + click; the bottom floating bar batch-updates **Status**, **Move to group** (including creating or removing from a group), **Set difficulty**, or **Remove from Practice** (without deleting local code folders). Press `Esc` to clear selection.
  - **Active VP banner**: When you switch away from a running local VP in [Info → Standings](../info/boards-and-vp.md), its monotonic clock keeps ticking in the background with a top banner showing remaining time and **Continue VP**.
- **Right pane (Property detail)**: Single-click any row to view its full title, status and self-rated difficulty controls, quick actions (**Start**, **Open in editor**, **Open problem page**), the OJ submission timeline, an **inline read-only local code preview**, and linked notes preview. Double-click a row or press `Enter` to open the floating practice window.
  - **Local Code Preview &amp; Promote to Algorithm Snippet**: When the problem has a non-empty local source file (such as `main.cpp`), the detail pane displays a collapsible read-only code block between the submission timeline and linked notes (showing the first 18 lines by default, with controls to expand all, copy, or open in your editor). Click the **Promote to Algorithm Snippet** action in the code header or the detail pane's top `⋯` menu to strip default skeleton header comments and `#include "snippets.h"` and prefill a new [Algorithm Snippet](../templates-trd/snippets.md) linked back to the source problem.

### VP-Linked OJ Contest Auto-Reconciliation

After finishing a local VP, you do not need to check off upsolved problems by hand:

1. Right-click any VP problem from that round in **Practice** and choose **Link OJ contest…** — or link it directly from the [Info → Standings](../info/boards-and-vp.md) contest detail page or the active VP header `⋯` menu;
2. Paste the corresponding Codeforces Gym, AtCoder, or QOJ contest URL once; enabled OJ plugins match problems offline by platform rules, report the match count, and backfill titles (use right-click **Change link** to adjust any individual mismatch);
3. Bindings are saved in `<workspace>/training/bindings.json`. Whenever OJ sync pulls an accepted submission for a linked problem, it is automatically reconciled as **Solved** and deduplicated in overview counts and the heatmap.

---

## Receiving Problems &amp; Manual Add

### Receiving from the Browser (Competitive Companion)

1. Install the [Competitive Companion](https://github.com/jmerle/competitive-companion) browser extension;
2. Turn on the receiver toggle at the right end of the **Training → Practice** list toolbar (or click **Enable Browser Receiver** in the empty state, or enable it in **Settings → Practice**). The receiver is off by default and listens only on `127.0.0.1` (port `10043` by default; multiple ports supported; right-click the toggle for **Receiver settings…**);
3. Click the extension icon on a problem or contest page: metadata, samples, and `main.cpp` are saved to your practice folder and added to the queue as **To do**.

Configure post-receive behavior as **Just notify**, **Open the practice window**, or **Open in editor** (which also opens the practice window). Receiving a full contest saves every problem and opens the first one, with a problem switcher row directly beneath the title bar.

### Adding a Problem Manually

When a browser extension is unavailable (campus OJs, offline rounds, or paper problems), click **+** at the top right of the list (or **+ Add Manually** in the empty state), paste a URL (platform and ID are detected automatically) or type a title, and press `Enter` to create the folder as **To do**. Default limits are `2s / 256MB` (editable in the practice window title bar) and samples can be added inside the window.

---

## Floating Practice Window (360pt Full &amp; 96pt Capsule Mode)

Double-click any problem in **Practice** (or click **Start** in the detail pane) to open or switch the standalone floating practice window. It defaults to `360pt` wide along the right edge of the screen and remembers where you place it.

### Full Mode

From top to bottom:

- **Title bar**: Shows source, problem ID, title, and time/memory limits (click limits to edit in place), plus **Collapse** and **Pin** (keep on top) on the right.
- **Problem row**: Shown for multi-problem contests (`A B C …` with status marks `○` / `✗` / `✓`); click or press `Ctrl+Tab` / `Ctrl+Shift+Tab` to switch problems.
- **Result area**: Progress ring on the left (green `✓` passed, red `✗` failed, `</>` compile error, `!` can't judge; fills per completed sample while running), two-line verdict and summary ("Slowest 12ms  Peak 3MB", "Sample 2 Wrong answer", or the first compile error line), and **Judge** (`Ctrl+Enter`, turning into **Stop** while running). Opening a problem does not auto-judge; judging runs on save or on **Judge**.
- **Samples**: All open before the first run; after judging, passing samples fold while failing ones stay open with side-by-side **Expected │ Actual** diff highlighting the first differing line (or stderr excerpts on runtime error / timeout). Debug output written to `stderr` folds separately (`LOCAL` is defined automatically at compile time). Long blocks over 12 lines offer **Show all**; hover or right-click to edit/delete, and use **Add sample** at the bottom.
- **Bottom bar**:
  - Left: **Status &amp; Difficulty menu** (To do / Attempted / Solved; Solved pauses the stopwatch; the lower half rates 5-tier difficulty in passing, see [Rating Difficulty](./index.md#rating-difficulty)) and **Stopwatch** (click to start/pause, right-click to reset);
  - Right: **Copy** (`Ctrl+Shift+C` — expands only the snippets actually used, test-compiles once to verify, and copies ready-to-submit code), **Notes** (switches to the main window's notes for this problem with elapsed time prefilled), **Open in editor**, and **More** (bounds/UB sanitizer check, 5 built-in checkers, **Judge after saving** toggle, open problem page, reveal in folder, and remove from Practice).

### 96pt Compact Capsule Mode (Single-Screen Coding)

On a single screen, keeping the full window pinned on top can cover your editor. Click **Collapse** in the title bar to shrink the window into a **`96pt`-tall compact capsule**:

- **Minimal footprint**: The `44pt` title bar keeps only the problem ID, title, **Expand**, and **Pin**; one compact row below holds the result ring, a single-line verdict (`All passed  Slowest 12ms` / `Sample 2 Wrong answer` / `Compile error  Line 14 …`), **Judge / Stop**, and **Copy** (inline green checkmark confirmation). Limits, problem row, samples, and bottom bar tuck away while **the stopwatch keeps running in the background**.
- **Calm, non-intrusive judging**: Saving your code triggers auto-judging without ever popping the capsule open — whether the result is AC, WA, or CE. Click the verdict area or **Expand** only when you want to inspect diffs or compiler diagnostics.
- **Independent state &amp; geometry**: Collapse and pin states are independent and remembered separately alongside your last expanded height. Expanding and collapsing keep the top-left corner anchored (moving up on Windows only if expanding would extend past the bottom of the screen). Height is locked at `96pt` in capsule mode while width remains resizable, and `Ctrl+Enter` (Judge), `Ctrl+Shift+C` (Copy bundled code), and `Ctrl+Tab` (Switch problem) continue to work normally.

---

## VS Code Integration &amp; Practice Directory

### Writing Code in VS Code

**Open in editor** opens your **practice root** in VS Code with the current problem's `main.cpp` focused, generating `.vscode/` and `.clangd` automatically on first run (see [C++ &amp; Editor Environment](../getting-started/cpp-environment.md)):

- `Ctrl+Shift+B` (default build task `XCPC: Run samples`) runs `xcpc run` and feeds compiler errors into the Problems panel;
- **Tasks: Run Task** also provides `XCPC: Check bounds & undefined behavior` (`xcpc run --sanitize`) and `XCPC: Copy expanded code` (`xcpc run --bundle --copy`);
- `XCPC: Debug C++ (GDB)` places binaries in the system cache directory so problem folders stay clean.

### Practice Folder &amp; Path Templates

Each problem gets its own directory under `<workspace>/practice/` by default, or any external folder (such as `~/cp`) configured in **Settings → Practice**:

```text
practice/
├── template.cpp        # optional: workspace C++ skeleton (overrides global template, Git-tracked)
├── cf/1999/A/          # Codeforces 1999 A
│   ├── meta.toml       # title, link, limits, checker, elapsed time
│   ├── main.cpp        # generated from template; existing files are never overwritten
│   ├── samples/        # 01.in / 01.ans ...
│   └── stress/         # optional: brute.cpp / gen.cpp for stress testing
├── atc/abc350/A/
├── luogu/P1001/
└── vp/<contest>/A/
```

- **Layout presets &amp; custom templates**: In **Settings → Practice → Each problem goes to**, pick from built-in presets (By platform &amp; contest, By date, By year / month, Compact contest) or click **Customize** to set separate path templates for contest problems, single problems, and VPs, along with default source filenames and platform short names (`codeforces → cf`, `atcoder → atc`, `luogu → luogu`, `nowcoder → nc`). When a template uses date placeholders, reopening the same problem on another day reuses its existing directory so your code and timer are preserved.
- **Workspace `practice/template.cpp` &amp; single-file bundling**: Skeleton resolution follows a three-level priority shared by the desktop app and CLI: `<effective_practice_root>/template.cpp` (default `<workspace>/practice/template.cpp`) → global `<dataDir>/practice/template.cpp` → built-in default. The built-in template starts with `#include "snippets.h"`, pulling in the standard library and every workspace snippet precompiled as a whole (see [Algorithm Snippets &amp; Bundler](../templates-trd/snippets.md)). When a writable workspace is open, clicking **Edit** in **Settings → Practice** creates and opens `practice/template.cpp` inside the workspace (supporting `{{title}}`, `{{url}}`, `{{platform}}`, `{{id}}`, and `{{date}}` placeholders) so it syncs cleanly via Git.
- **Terminal workflow &amp; syncing workspace extensions**: All practice actions and automated stress testing are available from the CLI via `xcpc practice open|new|list|listen`, `xcpc run`, and `xcpc stress`. After cloning a workspace on a new machine, run `xcpc plugin sync-workspace` (pass `--trust` for extensions declaring executable permissions) to install missing extensions declared in `.xcpc/profile.toml` (see [CLI Reference](../cli-mcp/cli.md) and [Configuration File Reference](../reference/workspace-files.md)).
