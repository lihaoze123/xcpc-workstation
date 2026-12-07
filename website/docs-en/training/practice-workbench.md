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

On the same settings page, **Edit** opens the `main.cpp` template file in your editor; it supports `{{title}}`, `{{url}}`, `{{platform}}`, `{{id}}` and `{{date}}`. Build outputs and temporary files live in the system cache directory and never enter your Git repository. The command line works too: `xcpc practice open|new|list|listen`, `xcpc run`, `xcpc stress` (see [CLI](../cli-mcp/cli.md)).

## Receiving problems from the browser (Competitive Companion)

1. Install the [Competitive Companion](https://github.com/jmerle/competitive-companion) browser extension;
2. Press the receiving button at the top right of **Training → Practice → Problems**, or turn on **Receive problems from the browser extension** in **Settings → Practice** (off by default; only data from this computer, `127.0.0.1`, is accepted; the default port is `10043`, several ports may be listed, matching the extension's settings);
3. Click the extension on a problem page: the problem, its samples and `main.cpp` are saved to the practice folder, and it appears in **Problems** as To do.

After receiving one problem the app can **Just notify**, **Open the practice window** or **Open in editor** (which also opens the practice window). When a whole contest arrives at once, every problem is saved quietly into a group of its own and a single summary notice appears.

## Writing code in VS Code

**Open in editor** opens the **practice root** as the VS Code folder with this problem's `main.cpp` focused; the first time, `.vscode/` and `.clangd` are generated there. Then:

- `Ctrl+Shift+B` (the default build task, "XCPC: Run samples") runs `xcpc run` on the current problem, listing each sample's result, time and differing lines; compile errors go to the Problems panel;
- Tasks: Run Task also offers "XCPC: Check bounds & undefined behavior" (`xcpc run --sanitize`) and "XCPC: Copy expanded code" (`xcpc run --bundle --copy`);
- the "XCPC: Debug C++ (GDB)" configuration stays a plain gdb launch (gdb must be installed); its binary goes to the cache directory, never the problem folder. It needs the Microsoft C/C++ extension (`ms-vscode.cpptools`); the generated `extensions.json` makes VS Code offer to install it.

These tasks need the `xcpc` command line on your `PATH`, and they keep using the compiler found when the configuration was generated, the same one the practice window judges with. After changing compilers, press **Regenerate** on the editor configuration row in **Settings → Toolchain & Environment**.

## Practice window

The practice window is the one place to solve: click a row in **Problems** to open it (or switch it to that problem). It is about 360 points wide, first appears at the right edge of the screen, and remembers where you put it. From top to bottom:

- **Title bar**: one line with the source, problem ID, title and limits, such as "Luogu P1001 A+B Problem 2s 256MB" (press the limits to change them), and a pin (keep on top) on the right;
- **Result badge**: a large circle showing not judged, judging, accepted (✓), not accepted (✗) or compile error (`</>`, with the errors below), and a line naming the result, such as "Accepted 3/3" or "Wrong answer (WA) 2/3". When judging cannot happen (no compiler found, for example), the line gives the reason in red, with **Open toolchain settings** for compiler trouble. Opening a problem judges nothing; samples run when `main.cpp` is saved or on **Judge**;
- **Judge** (`Ctrl+Enter`);
- **Samples**: one per row (the number, then time, short verdict and ✓ / ✗ on the right); press a row to open or close it, and failing ones open by themselves. An open sample shows input, expected and actual output, and debug output written to standard error folded apart (`LOCAL` is defined at compile time). An open sample ends with **Edit** and **Delete** (right-click a row for the same), and **Add sample** at the end;
- **Bottom bar**: on the left, the status (To do / Attempted / Solved / Upsolved / Remove from Practice; Solved and Upsolved pause the timer) and the timer (press to start / pause; once paused, ↺ beside it resets it); on the right, four icons: copy code (`Ctrl+Shift+C`; local `#include`s are expanded so it is ready to submit), notes (switches to the main window's notes for this problem, the new note prefilled with the time spent), open in editor, and **More**: the bounds and undefined behavior check, the checker (token by token, reals with 1e-6 error, integer sequence, line by line, YES / NO), **Judge after saving** (on by default) and open the problem page.

Time and memory limits come from the received problem; edit `meta.toml` in the problem folder if needed. Stress testing is command-line only for now (`xcpc stress`).
