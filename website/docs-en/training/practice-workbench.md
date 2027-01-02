---
title: Practice Queue & Floating Window
---

# Practice Queue & Floating Window

**Training → Practice** is your daily workspace for solving, upsolving, and reconciling contests: organize problems by custom groups and sheets on the left, filter and batch-edit in the center, and inspect metadata and submission history on the right. Paired with one-click browser receiving and a floating practice window that judges every save in your external editor, it takes each problem from browser capture to difficulty rating and review notes. Local compilation uses your system C++ toolchain (see [C++ & Editor Environment](../getting-started/cpp-environment.md)).

![VS Code side-by-side with the floating practice window: C++ code in the editor on the left and live sample judging results in the floating window on the right](../assets/images/practice.png)

---

## Three-Pane Practice Queue

**Practice** uses a **three-pane layout** that brings together local VP rounds, received contests, manually added problems, and synced OJ submissions in one queue. Problem status uses three states: **To do**, **Attempted (`✗`)**, and **Solved (`✓`)**.

The **left pane (Groups & Sheets sidebar)** lists **All**, **Ungrouped**, contest groups (with a trophy icon and `solved/total`), custom groups, and **Problem Sheets**, with a button at the bottom to create new groups. Selecting a sheet lists its problems directly in the center pane using the same detail pane and practice window.

The **center pane (Problem list)** includes a toolbar with the sidebar toggle, live search, status filter (**To do / Solved / All**), **Filter** menu, **+** manual add button, and browser receiver toggle. Each row shows a normalized problem code (such as `CF 2025D`, `AT abc350_a`, `Luogu P4719`), title, self-rated difficulty dot, and status mark — **never algorithm tags** (spoiler-free). Rows stay ungrouped by default in reverse-activity order; choose **Filter → Group by** to section by Group, Source, Contest, or Difficulty. Hover a row checkbox or use `Ctrl` / `Shift` + click for multi-select batch actions (**Status**, **Move to group**, **Set difficulty**, or **Remove from Practice** without deleting local folders), and press `Esc` to clear selection. When a local VP from [Info → Standings](../info/boards-and-vp.md) is running in the background, a top banner displays remaining time and **Continue VP**.

The **right pane (Property detail)** shows the selected row's full title, status and self-rated difficulty controls, quick actions (**Start**, **Open in editor**, **Open problem page**), OJ submission timeline, an inline read-only local code preview, and linked notes preview; double-click a row or press `Enter` to open the floating practice window. When a non-empty local source file (such as `main.cpp`) exists, the code preview shows the first 18 lines by default with controls to expand, copy, or open in your editor. Click **Promote to Algorithm Snippet** in the code header or the detail pane's `⋯` menu to strip default skeleton header comments and `#include "snippets.h"` and prefill a new [Algorithm Snippet](../templates-trd/snippets.md) linked back to the source problem.

### VP-Linked OJ Contest Auto-Reconciliation

After finishing a local VP, you do not need to check off upsolved problems by hand:

1. Right-click any VP problem from that round in **Training → Practice** and choose **Link OJ contest…** — or link it directly from the [Info → Standings](../info/boards-and-vp.md) contest detail page or the active VP header `⋯` menu;
2. Paste the corresponding Codeforces Gym, AtCoder, or QOJ contest URL once; enabled OJ plugins match problems offline by platform rules, report the match count, and backfill titles (use right-click **Change link** to adjust any individual mismatch);
3. Bindings are saved in `<workspace>/training/bindings.json`. Whenever OJ sync pulls an accepted submission for a linked problem, it is automatically reconciled as **Solved** and deduplicated in overview counts and the heatmap.

---

## Receiving Problems & Manual Add

Capture problems directly from your browser with Competitive Companion, or add campus OJ and offline problems manually.

### Receiving from the Browser (Competitive Companion)

1. Install the [Competitive Companion](https://github.com/jmerle/competitive-companion) browser extension;
2. Turn on the receiver toggle at the right end of the **Training → Practice** list toolbar (or click **Enable Browser Receiver** in the empty state, or enable it in **Settings → Practice**). The receiver is off by default and listens only on `127.0.0.1` (port `10043` by default; multiple ports supported; right-click the toggle for **Receiver settings…**);
3. Click the extension icon on a problem or contest page: metadata, samples, and `main.cpp` are saved to your practice folder and added to the queue as **To do**.

Configure post-receive behavior as **Just notify**, **Open the practice window**, or **Open in editor** (which also opens the practice window). Receiving a full contest saves every problem and opens the first one, with a problem switcher row directly beneath the title bar.

### Adding a Problem Manually

When a browser extension is unavailable (campus OJs, offline rounds, or paper problems), click **+** at the top right of the list (or **+ Add Manually** in the empty state), paste a URL (platform and ID are detected automatically) or type a title, and press `Enter` to create the folder as **To do**. Default limits are `2s / 256MB` (editable in the practice window title bar) and samples can be added inside the window.

---

## Floating Practice Window (360pt Full & 96pt Capsule Mode)

Double-click any problem in **Training → Practice** (or click **Start** in the detail pane) to open or switch the standalone floating practice window. It defaults to `360pt` wide along the right edge of the screen and remembers where you place it.

### Full Mode

The expanded window stacks five regions from top to bottom. The **title bar** shows source, problem ID, title, and time/memory limits (click limits to edit in place), with **Collapse** and **Pin** (keep on top) on the right. For multi-problem contests, a **problem row** (`A B C …` with status marks `○` / `✗` / `✓`) sits directly beneath the title bar; click or press `Ctrl+Tab` / `Ctrl+Shift+Tab` to switch problems.

The **result area** pairs a progress ring (green `✓` passed, red `✗` failed, `</>` compile error, `!` can't judge; fills per completed sample while running) with a two-line verdict summary ("Slowest 12ms  Peak 3MB", "Sample 2 Wrong answer", or the first compile error line) and **Judge** (`Ctrl+Enter`, turning into **Stop** while running). Opening a problem does not auto-judge; judging runs on save or on **Judge**. When a passing build emits compiler warnings, a collapsible **Compile warnings ({count})** section appears below the result area and stays visible even on binary cache hits. When a problem has no samples yet, the action button switches to **Compile check** (`Ctrl+Enter`), reporting **Compiled** and **No samples** on success.

The **samples area** shows all samples open before the first run; after judging, passing samples fold while failing ones stay open with a side-by-side **Expected │ Actual** diff highlighting the first differing line (or stderr excerpts on runtime error or timeout). Debug output written to `stderr` folds separately; `-DLOCAL` is enabled by default at compile time and can be toggled globally or per problem. Long blocks over 12 lines offer **Show all**; hover or right-click to edit or delete, and use **Add sample** at the bottom.

The **bottom bar** places the **Status & Difficulty menu** (To do / Attempted / Solved; Solved pauses the stopwatch, and the lower half rates 5-tier difficulty, see [Rating Difficulty](./index.md#rating-difficulty)) and **Stopwatch** (click to start or pause, right-click to reset) on the left. On the right sit **Copy** (`Ctrl+Shift+C`, expanding only used snippets, test-compiling once, and copying ready-to-submit code), **Notes** (opens the main window's notes for this problem with elapsed time prefilled), **Open in editor**, and **More** (bounds/UB sanitizer check, **Stress test**, **Compile Flags**, 9 built-in `testlib.h` checkers `wcmp` / `ncmp` / `fcmp` / `lcmp` / `rcmp4` / `rcmp6` / `rcmp9` / `yesno` / `nyesno`, **Custom checker…**, **Judge after saving** toggle, open problem page, reveal in folder, and remove from Practice). Choosing **Custom checker…** opens a modal that accepts a `testlib.h` checker source path relative to the problem folder or absolute, with **Reset to default** to switch back to `wcmp`. Choosing **Compile Flags** opens the **Problem Compile Flags** modal to override **C++ Standard**, **`-DLOCAL`**, **PCH**, and **Extra Flags** for that problem, or **Reset to Global** to clear per-problem overrides.

Choosing **Stress test** from the **More** menu runs randomized stress testing in place against `stress/brute.cpp` and `stress/gen.cpp` with defaults of `100` iterations and a `30`s timeout. If either file is missing, an inline **Stress files missing** prompt offers **Create and open**, scaffolding only the missing files under `stress/` without overwriting existing ones. When a counterexample is found, the window shows the seed, input, and a diff comparing **Brute output** against your program's output, with a one-click **Save to samples** button that writes `samples/NN.in` and `samples/NN.ans`.

### 96pt Compact Capsule Mode (Single-Screen Coding)

On a single screen, click **Collapse** in the title bar to shrink the window into a `96pt`-tall compact capsule. The `44pt` title bar keeps only the problem ID, title, **Expand**, and **Pin**; one compact row below holds the result ring, a single-line verdict (`All passed  Slowest 12ms`, `Sample 2 Wrong answer`, or `Compile error  Line 14 …`), **Judge / Stop**, and **Copy** (with inline green checkmark confirmation). Limits, problem row, samples, and bottom bar tuck away while **the stopwatch keeps running in the background**.

Saving your code triggers auto-judging without ever popping the capsule open — whether the result is AC, WA, or CE. Click the verdict area or **Expand** only when you want to inspect diffs or compiler diagnostics. Collapse and pin states are remembered independently alongside your last expanded height, anchoring the top-left corner when toggling (shifting up on Windows only if expanding past the bottom edge). Height stays locked at `96pt` while width remains resizable, and `Ctrl+Enter`, `Ctrl+Shift+C`, and `Ctrl+Tab` continue to work normally.

---

## VS Code Integration & Practice Directory

Your practice directory integrates directly with VS Code tasks and also offers terminal counterparts via the `xcpc` CLI for judging and stress testing.

### Writing Code in VS Code

**Open in editor** opens your **practice root** in VS Code with the current problem's `main.cpp` focused, generating `.vscode/` and `.clangd` automatically on first run (see [C++ & Editor Environment](../getting-started/cpp-environment.md)):

- `Ctrl+Shift+B` (default build task `XCPC: Run samples`) runs `xcpc run` and feeds compiler errors into the Problems panel;
- **Tasks: Run Task** also provides `XCPC: Check bounds & undefined behavior` (`xcpc run --sanitize`) and `XCPC: Copy expanded code` (`xcpc run --bundle --copy`);
- `XCPC: Debug C++ (GDB)` places binaries in the system cache directory so problem folders stay clean.

### Practice Folder & Path Templates

Each problem gets its own directory under `<workspace>/practice/` by default, or any external folder (such as `~/cp`) configured in **Settings → Practice**:

```text
practice/
├── template.cpp        # optional: workspace C++ skeleton (overrides global template, Git-tracked)
├── cf/1999/A/          # Codeforces 1999 A
│   ├── meta.toml       # title, link, limits, checker, per-problem compile overrides, elapsed time
│   ├── main.cpp        # generated from template; existing files are never overwritten
│   ├── samples/        # 01.in / 01.ans ...
│   └── stress/         # optional: brute.cpp / gen.cpp for stress testing
├── atc/abc350/A/
├── luogu/P1001/
└── vp/<contest>/A/
```

In **Settings → Practice → Each problem goes to**, pick from built-in presets (By platform & contest, By date, By year / month, Compact contest) or click **Customize** to set separate path templates for contest problems, single problems, and VPs, along with default source filenames and platform short names (`codeforces → cf`, `atcoder → atc`, `luogu → luogu`, `nowcoder → nc`). When a template uses date placeholders, reopening the same problem on another day reuses its existing directory so your code and timer are preserved.

Skeleton resolution follows a three-level priority shared by the desktop app and CLI: `<effective_practice_root>/template.cpp` (default `<workspace>/practice/template.cpp`) → global `<dataDir>/practice/template.cpp` → built-in default. The built-in template starts with `#include "snippets.h"`, pulling in the standard library and every workspace snippet precompiled as a whole (see [Algorithm Snippets & Bundler](../templates-trd/snippets.md)). When a writable workspace is open, clicking **Edit** in **Settings → Practice** creates and opens `practice/template.cpp` inside the workspace (supporting `{{title}}`, `{{url}}`, `{{platform}}`, `{{id}}`, and `{{date}}` placeholders) so it syncs cleanly via Git.

Terminal counterparts for all practice actions and stress testing are also available via `xcpc practice open|new|list|listen`, `xcpc run`, and `xcpc stress`. After cloning a workspace on a new machine, run `xcpc plugin sync-workspace` (pass `--trust` for extensions declaring executable permissions) to install missing extensions declared in `.xcpc/profile.toml` (see [CLI Reference](../cli-mcp/cli.md) and [Configuration File Reference](../reference/workspace-files.md)).
