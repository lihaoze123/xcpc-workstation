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
2. Check **Receive Problems from Browser Extension** in the **+ Add** menu of **Training → Practice → Problems**, or turn on **Receive problems from the browser extension** in **Settings → Practice** (off by default; only data from this computer, `127.0.0.1`, is accepted; the default port is `10043`, several ports may be listed, matching the extension's settings);
3. Click the extension on a problem page: the problem, its samples and `main.cpp` are saved to the practice folder, and it appears in **Problems** as To do.

After receiving one problem the app can **Just notify**, **Open the practice window** or **Open in editor** (which also opens the practice window). When a whole contest arrives at once, every problem is saved and the practice window opens on the first one; the problem row under its title bar switches to the others.

## Adding a problem by hand

When the browser extension cannot help (a campus OJ or an offline contest, for example), choose **Add → Add Problem** at the top right of **Problems**, then paste the problem link (the platform and problem ID are recognized) or just type its title. Enter creates the practice folder, records it as To do and opens the practice window. Limits default to 2s / 256MB and can be changed in the practice window's title bar; add samples in the practice window.

## Writing code in VS Code

**Open in editor** opens the **practice root** as the VS Code folder with this problem's `main.cpp` focused; the first time, `.vscode/` and `.clangd` are generated there. Then:

- `Ctrl+Shift+B` (the default build task, "XCPC: Run samples") runs `xcpc run` on the current problem, listing each sample's result, time and differing lines; compile errors go to the Problems panel;
- Tasks: Run Task also offers "XCPC: Check bounds & undefined behavior" (`xcpc run --sanitize`) and "XCPC: Copy expanded code" (`xcpc run --bundle --copy`);
- the "XCPC: Debug C++ (GDB)" configuration stays a plain gdb launch (gdb must be installed); its binary goes to the cache directory, never the problem folder. It needs the Microsoft C/C++ extension (`ms-vscode.cpptools`); the generated `extensions.json` makes VS Code offer to install it.

These tasks need the `xcpc` command line on your `PATH`, and they keep using the compiler found when the configuration was generated, the same one the practice window judges with. After changing compilers, press **Regenerate** on the editor configuration row in **Settings → Toolchain & Environment**.

## Practice window

The practice window is the one place to solve: click a row in **Problems** to open it (or switch it to that problem). It is about 360 points wide, first appears at the right edge of the screen, and remembers where you put it. From top to bottom:

- **Title bar**: one line with the source, problem ID, title and limits, such as "Luogu P1001 A+B Problem 2s 256MB" (press the limits to change them), and a pin (keep on top) on the right;
- **Problem row**: when a contest has several problems, A B C … are listed under the title bar, solved or upsolved ones with ✓ and attempted ones with ✗; press one to switch, or use `Ctrl+Tab` / `Ctrl+Shift+Tab` for the next / previous problem. A problem on its own has no row;
- **Result badge**: a large circle showing not judged, judging, accepted (✓), not accepted (✗) or compile error (`</>`, with the errors below), and a line naming the result, such as "Accepted 3/3" or "Wrong answer (WA) 2/3". When judging cannot happen (no compiler found, for example), the line gives the reason in red, with **Open toolchain settings** for compiler trouble. Opening a problem judges nothing; samples run when `main.cpp` is saved or on **Judge**;
- **Judge** (`Ctrl+Enter`);
- **Samples**: one per row (the number, then time, short verdict and ✓ / ✗ on the right); press a row to open or close it, and failing ones open by themselves. An open sample shows input, expected and actual output, and debug output written to standard error folded apart (`LOCAL` is defined at compile time). An open sample ends with **Edit** and **Delete** (right-click a row for the same), and **Add sample** at the end;
- **Bottom bar**: on the left, the status (To do / Attempted / Solved / Upsolved / Remove from Practice; Solved and Upsolved pause the timer; the **Difficulty** group in the lower half of the menu rates the problem in passing, and picking the checked level clears it, see [Rating difficulty](dashboard.md#rating-difficulty)) and the timer (press to start / pause; once paused, ↺ beside it resets it); on the right, four icons: copy code (`Ctrl+Shift+C`; only the snippets in use are expanded and the result is compiled once before it is copied, ready to submit; if not every snippet in use could be told apart, all are expanded and a note under the result line says so), notes (switches to the main window's notes for this problem, the new note prefilled with the time spent), open in editor, and **More**: the bounds and undefined behavior check, the checker (token by token, reals with 1e-6 error, integer sequence, line by line, YES / NO), **Judge after saving** (on by default) and open the problem page.

Time and memory limits come from the received problem; press them in the title bar to change them. Stress testing is command-line only for now (`xcpc stress`).
