# Getting Started

**XCPC Workstation** is a local-first all-in-one personal XCPC workstation built for daily competitive programming practice, virtual contest review, template curation, and problem authoring. It brings together a multi-platform training dashboard, a floating practice window, rich notes, offline standings and local virtual contests (VP), an offline algorithm wiki, Algorithm Snippets and Team Reference Documents (TRD), a built-in AI assistant, and Typst PDF publishing in one lightweight native desktop app.

Your problems, notes, snippets, and training logs are stored as plain-text Markdown and TOML files inside your chosen workspace directory for clean Git backup and team collaboration. Personal caches, synced OJ history, and preferences stay isolated in your user data directory so they never pollute workspace content files.

## For Competitive Programmers

Choose **Practice & Training** on first launch to start in a focused competitor layout (**Authoring** is hidden by default and can be toggled back anytime under **Settings → Appearance**):

1. **Training Dashboard & Progression**: Built-in incremental sync for Codeforces and AtCoder, plus in-place official OJ extensions (Luogu, NowCoder, QOJ) with built-in web sign-in. View your past-year heatmap, 5-level self-rated difficulty distribution, tag breakdown, per-OJ Rating curves, Algorithm Skill Tree, three-layer problem sheets, and milestone achievements. See [Training & Practice](../training/index.md).
2. **Local Practice Loop & Floating Window**: Capture problems and sample tests in one click via the Competitive Companion browser extension, then compile and test automatically on save inside a pinned floating practice window with line-by-line diffs, one-click bundled code copy, and a single-row **compact capsule mode** that stays out of your editor's way. Paired with standalone `xcpc env`, `xcpc run`, `xcpc stress`, and `xcpc practice` commands. See [C++ & Editor Environment](./cpp-environment.md) and [Practice Queue & Floating Window](../training/practice-workbench.md).
3. **Rich Notes & Postmortems**: Capture ideas, mistakes, and contest reviews in the timeline-based **Notes** space with KaTeX math, `/` slash commands, `#tag` filters, `@` links to problems, VPs, wiki pages, skills, and snippets, and one-click promotion to an algorithm snippet. See [Notes](../notes/index.md).
4. **Contest Info Hub**: Check upcoming contests, curated resource directories, and distraction-free RSS / Atom / JSON Feeds; browse spoiler-free standings and launch 5-hour local virtual contests (VP) with live frozen re-ranking; and search an offline algorithm wiki powered by knowledge packs or local OI-wiki / CP-Algorithms checkouts. See [Info Hub](../info/index.md).
5. **Algorithm Snippets & TRD**: Write `#include "snippets.h"` during daily practice and expand only the used snippets into a single submission file when copying. Verify snippets automatically against self-tests, workspace problems, and Library Checker, then typeset print-grade landscape 3-column (`trd-compact`) or book (`trd-book`) Team Reference Documents (TRD). See [Snippets & TRD](../templates-trd/index.md).
6. **Built-in AI Assistant & CLI**: Open the right-hand AI companion panel anytime to ask directly about the problem, snippet, note, or VP currently on screen (or disable it completely in **Settings → AI** with zero UI trace). [Install the standalone CLI](./installation.md) to run terminal commands with `xcpc` or external MCP clients via `xcpc mcp`, and install extensions and offline utilities under **Settings → Extensions**. See [Built-in AI Assistant](../cli-mcp/builtin-ai.md) and [Extensions & Competitor Toolbox](../reference/extensions-and-tools.md).

## For Problem Authors & Contest Teams

Create a dedicated workspace repository for a contest (optionally hiding **Training** and **Info** under **Settings → Appearance**) so authoring, verification, typesetting, and finalization flow through standard Git branches:

- **Zero-TeX Live Publishing**: Powered by a native [Typst](https://typst.app/) engine — no multi-gigabyte TeX Live required. Ships with `olymp-classic`, `cnoi-classic`, and `minimal` declarative templates plus custom/plugin template support, lossless rich Block Editor ⇄ source switching, millisecond live preview, live-reference contest assembly, and frozen read-only snapshots. See [Workspace & Open Directory](../publishing/workspace.md).
- **Problem Authoring, Verification & Packages**: Build and verify traditional, stdio/functional interactive, multi-run communication, and OI subtask problems locally with `g++` / `clang++` and bundled `testlib.h`, including stress testing, ASan/UBSan checks, and `--strict` gates. Exchange lossless **XCPC packages (`.xcpc.zip`)**, Polygon ZIP imports, and **DOMjudge** / **Hydro** exports. See [Problem Authoring & Packages](../problem-build/index.md).

!!! note "Scope"
    XCPC Workstation is strictly local-first: it does not include cloud accounts or real-time online collaboration, and it does not export LaTeX source. Syncing across machines and multi-author collaboration rely on plain-text open directories and Git.

## Next Steps

- [Installation](./installation.md): Download the desktop installer or standalone CLI for your OS.
- [C++ & Editor Environment](./cpp-environment.md): Run C++ toolchain diagnostics, generate VS Code / `clangd` and precompiled header configs, and set up Competitive Companion capture.
- [Quickstart](./quickstart.md): Follow the Competitor, Authoring & Publishing, or CLI track in a few minutes.
- [Font Configuration](../publishing/fonts.md): Learn about bundled fonts, CJK fallback chains, and FounderType setup when publishing Chinese statements.
