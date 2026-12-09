---
title: Practice Window & Problem Receiving
---

# Practice Window & Problem Receiving

**Training → Practice** is also your everyday solving companion: receive a problem from the browser in one click, keep its samples and `main.cpp` in a folder, write code in your own editor while the practice window beside it judges every save, then set its status and write a review. Compilation uses the compiler on your machine (see [Installation](../getting-started/installation.md) and the environment check under **Settings → Toolchain & Environment**); only C++ is supported.

## Practice folder

One folder per problem, under the workspace's `practice/` by default. **Settings → Practice** can point it at an existing folder outside the workspace (such as `~/cp`):

```text
practice/
├── cf/1999/A/          # Codeforces 1999 A
│   ├── meta.toml       # title, link, limits, checker, time spent
│   ├── main.cpp        # from your template; an existing file is never overwritten
│   ├── samples/        # 01.in / 01.ans ...
│   └── stress/         # optional: brute.cpp / gen.cpp
├── atc/abc350/A/
├── luogu/P1001/
└── vp/<contest>/A/
```

On the same settings page, **Each problem goes to** lets you switch between built-in layout presets (By platform & contest, By date, By year / month, Compact contest) with a live example path below. Click **Customize** to edit separate path templates for contest problems, single problems, and virtual contests (VP), along with the default source filename (defaults to `main.cpp`; supports placeholders such as `{index}.cpp` or `{id}.cpp` for newly created folders) and platform short-name mappings (`codeforces → cf`, `atcoder → atc`, `luogu → luogu`, `nowcoder → nc`, plus custom platforms).

Path and filename templates support local-timezone placeholders `{year}`, `{month}`, `{day}`, `{date}`, `{ym}`, `{time}`, custom strftime formats (`{date:%Y%m%d}`, `{date:%Y/%m}`, `{time:%H-%M}`), and metadata placeholders `{platform}`, `{platform_full}`, `{contest}`, `{index}`, `{index_lower}`, `{id}`, `{id_lower}`, and `{title}`. When a template includes date or time placeholders, reopening the same problem on another day reuses its existing directory so existing code and elapsed time are preserved. A problem entered by title only goes to `local/<title>/`.

The built-in `main.cpp` template starts with `#include "snippets.h"`: the standard library and every workspace snippet at once, precompiled as a whole (see [Algorithm Snippets & Single-File Bundler](../templates-trd/snippets.md)). On the same settings page, **Edit** opens the `main.cpp` template file in your editor; it supports `{{title}}`, `{{url}}`, `{{platform}}`, `{{id}}` and `{{date}}`. Build outputs and temporary files live in the system cache directory and never enter your Git repository. The command line works too: `xcpc practice open|new|list|listen`, `xcpc run`, `xcpc stress` (see [CLI](../cli-mcp/cli.md)).

## Receiving problems from the browser (Competitive Companion)

1. Install the [Competitive Companion](https://github.com/jmerle/competitive-companion) browser extension;
2. Click the receiver toggle on the right end of the **Training → Practice** list toolbar (or **Enable Browser Receiver** in the empty state, or turn it on under **Settings → Practice**; off by default, accepts only local `127.0.0.1` payloads on port `10043` by default, with right-click access to **Receiver settings…**);
3. Click the extension on a problem page: the problem, its samples and `main.cpp` are saved to the practice folder, and it appears in **Problems** as To do.

After receiving one problem the app can **Just notify**, **Open the practice window** or **Open in editor** (which also opens the practice window). When a whole contest arrives at once, every problem is saved and the practice window opens on the first one; the problem row under its title bar switches to the others.

## Adding a problem by hand

When the browser extension cannot help (a campus OJ or an offline contest, for example), click **+** at the top right of the **Practice** list (or **+ Add Manually** in the empty state), then paste the problem link (platform and problem ID are recognized automatically) or type a title. The left sidebar brings together custom groups, VP rounds, and **Problem Sheets** so selecting a sheet shows its problems with the same detail pane and practice window. Limits default to 2s / 256MB and can be changed in the practice window's title bar; add samples in the practice window.

## Writing code in VS Code

**Open in editor** opens the **practice root** as the VS Code folder with this problem's `main.cpp` focused; the first time, `.vscode/` and `.clangd` are generated there. Then:

- `Ctrl+Shift+B` (the default build task, "XCPC: Run samples") runs `xcpc run` on the current problem, listing each sample's result, time and differing lines; compile errors go to the Problems panel;
- Tasks: Run Task also offers "XCPC: Check bounds & undefined behavior" (`xcpc run --sanitize`) and "XCPC: Copy expanded code" (`xcpc run --bundle --copy`);
- the "XCPC: Debug C++ (GDB)" configuration stays a plain gdb launch (gdb must be installed); its binary goes to the cache directory, never the problem folder. It needs the Microsoft C/C++ extension (`ms-vscode.cpptools`); the generated `extensions.json` makes VS Code offer to install it.

These tasks need the `xcpc` command line on your `PATH`, and they keep using the compiler found when the configuration was generated, the same one the practice window judges with. After changing compilers, press **Regenerate** on the editor configuration row in **Settings → Toolchain & Environment**.

## Practice window

The practice window is the one place to solve: click a row in **Problems** to open it (or switch it to that problem). It is about 360 points wide, first appears at the right edge of the screen, and remembers where you put it. From top to bottom:

- **Title bar**: one line with the source, problem ID, title and limits, such as "Luogu P1001 A+B Problem 1 s  128 MB" (press the limits to change them), and **Collapse** and a pin (keep on top) on the right;
- **Problem row**: when a contest has several problems, A B C … are listed under the title bar, each with its status mark (to do ○, attempted ✗, solved ✓); press one to switch, or use `Ctrl+Tab` / `Ctrl+Shift+Tab` for the next / previous problem. The row scrolls sideways when there are many; a problem on its own has no row;
- **Result area**: a ring on the left marks the result (green ✓ passed, red ✗ failed, `</>` compile error, `!` can't judge; while judging it fills as samples finish); beside it, two lines: the conclusion ("Not run", "All passed", "1/3 passed", "Compile error") above a summary (such as "Slowest 12ms  Peak 3MB", "Sample 2 Wrong answer", or the line of the first compiler error); **Judge** (`Ctrl+Enter`) is on the right and becomes **Stop** while judging. When judging cannot happen (no compiler found, for example), it says "Can't judge" with the reason and **Open toolchain settings**. On a compile error the compiler output appears under the result area. Opening a problem judges nothing; samples run when `main.cpp` is saved or on **Judge**;
- **Samples**: one per row (`Sample N`, with the result, time and memory on the right). Before a judge every sample is open; afterwards passing ones fold and failing ones stay open, and you can open or close a row by hand until the next judge. An open sample shows the input and expected output one above the other (hover a label to copy); a failing one shows expected and actual output side by side with the first differing line marked, and for a runtime error or timeout the actual column shows the first lines of standard error. Standard error debug output folds apart (`LOCAL` is defined at compile time). Blocks over 12 lines offer **Show all**. Hover a row for edit and delete (delete asks for a second press; right-click a row for the same), and **Add sample** is at the end; with no samples yet the add form is open right away;
- **Bottom bar**: on the left, the status (To do / Attempted / Solved; Solved pauses the timer; the **Difficulty** group in the lower half of the menu rates the problem in passing, and picking the checked level clears it, see [Rating difficulty](dashboard.md#rating-difficulty)) and the timer (press to start / pause, right-click to reset); on the right, **Copy** (`Ctrl+Shift+C`; only the snippets in use are expanded and the result is compiled once before it is copied, ready to submit; if not every snippet in use could be told apart, all are expanded and the result area says so), notes (switches to the main window's notes for this problem, the new note prefilled with the time spent), open in editor, and **More**: the bounds and undefined behavior check, the checker (token by token, reals with 1e-6 error, integer sequence, line by line, YES / NO), **Judge after saving** (on by default), open the problem page, reveal in folder, and **Remove from Practice**.

When you code on a single screen, press **Collapse** in the title bar to shrink the window to a capsule: the title bar keeps only the problem ID and title, and one row below holds the result ring, a one-line conclusion (such as "All passed  Slowest 12ms", "Sample 2 Wrong answer" or "Compile error  Line 14 …"), **Judge** and **Copy**. Judging after a save never makes it grow, whatever the result; press the conclusion or **Expand** to bring back the full window, its top left corner staying put (on Windows it moves up if it would run off the bottom of the screen). The timer is hidden in the capsule but keeps counting; collapsed and kept on top are remembered separately.

Time and memory limits come from the received problem; press them in the title bar to change them. Stress testing is command-line only for now (`xcpc stress`).
