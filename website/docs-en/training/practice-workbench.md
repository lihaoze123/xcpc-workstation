---
title: Practice Workbench & Problem Receiving
---

# Practice Workbench & Problem Receiving

**Training → Practice** is also your everyday solving companion: receive a problem from the browser in one click, keep its samples and `main.cpp` in a folder, write code in your own editor, re-run the samples on every save, then mark it solved and write a review. Compilation uses the compiler on your machine (see [Installation](../getting-started/installation.md) and the environment check under **Settings → Toolchain & Environment**); only C++ is supported.

## Practice folder

One folder per problem, under the workspace's `practice/` by default. **Settings → Toolchain & Environment → Practice folder** can point it at an existing folder outside the workspace (such as `~/cp`):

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

The `main.cpp` template is edited on the same settings page and supports `{{title}}`, `{{url}}`, `{{platform}}`, `{{id}}` and `{{date}}`. Build outputs and temporary files live in the system cache directory and never enter your Git repository. The command line works too: `xcpc practice open|new|list|listen`, `xcpc run`, `xcpc stress` (see [CLI](../cli-mcp/cli.md)).

## Receiving problems from the browser (Competitive Companion)

1. Install the [Competitive Companion](https://github.com/jmerle/competitive-companion) browser extension;
2. Turn on **Receive problems from the browser extension** at the top of **Training → Practice → Local** or in **Settings → Toolchain & Environment → Practice companion** (off by default; only data from this computer, `127.0.0.1`, is accepted; the default port is `10043`, several ports may be listed, matching the extension's settings);
3. Click the extension on a problem page: the problem, its samples and `main.cpp` are saved to the practice folder, and it appears in **Upsolve** as To do.

After receiving one problem the app can **Just notify**, **Open the workbench** or **Open in editor**. When a whole contest arrives at once, every problem is saved quietly and a single summary notice appears; **View** opens **Local**.

## Local

**Practice → Local** lists every problem in the practice folder, grouped by the first-level folder (Codeforces, AtCoder, Luogu, virtual contests…), with its sample count and whether it is solved. Click a row to open the workbench.

## Practice workbench

Click a row in **Upsolve** or **Local** to open it; **←** at the top left returns. The workbench is a single column:

- **Header**: the title and folder, a timer (start / pause by hand; the time spent is saved when you leave), **Run**, copy expanded code (local includes such as `#include "<snippet>/code.hpp"` are inlined into one file ready to paste into the OJ), open in editor, and a `⋯` menu (check for out-of-bounds and undefined behavior, open problem page, pop out side window, run after saving, reset timer). On the right is **Mark solved** (**Mark upsolved** when opened from Upsolve); once marked it becomes **Write a review**, a note linked to this problem.
- **Summary bar**: passed count, slowest time and memory; on the right, the checker (token by token, reals with 1e-6 error, integer sequence, line by line, YES / NO) and the time and memory limits.
- **Samples**: one row per sample with its result, time and memory. A failing sample opens by itself, showing the input, expected output, actual output and the differing lines. Debug output written to standard error (such as `cerr` or `dbg(...)`; `LOCAL` is defined at compile time) is folded separately and never affects checking. Hover to edit or delete; **Add sample** is at the end of the list.
- **Stress test**: create `stress/brute.cpp` and `stress/gen.cpp` in one click the first time (the generator's last command-line argument is the random seed), then **Start** compares your code with the brute force on random inputs. When they differ, the input and both outputs are shown, and **Add as sample** saves it as a new sample.
- **Code**: a minimal text box to paste code written elsewhere and save it as `main.cpp`; if the file changed outside meanwhile you are asked to reload. There is no completion or debugger; use your own editor for everyday coding.

**Run after saving** is on by default: saving `main.cpp` in your editor recompiles and runs every sample. Compilation automatically uses the precompiled header, `-DLOCAL`, the workspace's `snippets/` include folder and a large stack on Windows.

Choose the external editor under **Settings → Toolchain & Environment → Practice folder**: VS Code, Cursor, Neovim (opened in a terminal), CLion, or a custom command (`{file}` becomes the file path and `{dir}` the problem folder).

## Side window

**Pop out side window** in the workbench's `⋯` menu opens a separate narrow window about 380 points wide, meant to sit beside your editor: the title, timer and results (expand to see differing lines and debug output), with Run, the bounds check, copy expanded code, open in editor, Mark solved and Keep on top. It shares its state with the main window; samples are not edited there.
