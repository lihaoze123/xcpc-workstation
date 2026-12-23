# Getting Started

Once installed, pick the track that matches how you plan to use the workstation. Problems, notes, snippets, and training logs live as plain-text Markdown and TOML files in your workspace directory for Git backup and collaboration, while personal caches, synced OJ history, and preferences stay isolated in your user data directory.

## For Competitive Programmers

On first launch, click **Quick Start** on the welcome screen to open your default personal workspace. To pick a custom folder, click **Open Folder…**, or use the dropdown arrow beside it to choose **New Workspace… → Practice & Training**. Training workspaces hide **Authoring** by default; you can re-enable it anytime under **Settings → Navigation**.

Jump straight to the guide you need:

1. [Training & Practice](../training/index.md): Sync Codeforces, AtCoder, and installable OJ extensions, and review your heatmap, self-rated difficulty, rating curves, skill tree, and achievements.
2. [C++ & Editor Environment](./cpp-environment.md) and [Practice Queue & Floating Window](../training/practice-workbench.md): Configure your compiler, precompiled headers, and Competitive Companion capture, then use the floating window for auto-judging, bundled code copy, and local stress testing.
3. [Notes](../notes/index.md): Keep timeline notes for ideas, mistakes, and contest reviews with `@` links to problems, VPs, wiki pages, skill nodes, and snippets.
4. [Info Hub](../info/index.md): Check upcoming schedules, curated directories, RSS / Atom / JSON feeds, 5-hour spoiler-free local VPs, and offline algorithm wikis.
5. [Snippets & TRD](../templates-trd/index.md): Write `#include "snippets.h"` during practice, expand only used snippets on copy, verify against three sources, and typeset Team Reference Documents (TRD).
6. [Built-in AI Assistant](../cli-mcp/builtin-ai.md) and [Extensions & Competitor Toolbox](../reference/extensions-and-tools.md): Use the optional right-hand AI panel (turn off the master switch in **Settings → AI** to hide all AI entry points), [install the standalone CLI](./installation.md), or manage offline tool extensions.

## For Problem Authors & Contest Teams

To set up a dedicated repository for a contest or team problem bank, open the dropdown next to **Open Folder…** and choose **New Workspace… → Problem Authoring**. You can hide **Training** and **Info** under **Settings → Navigation** when working in an authoring-only repository.

- [Workspace & Open Directory](../publishing/workspace.md): Edit statements with the built-in Typst engine (`olymp-classic`, `cnoi-classic`, and `minimal` templates), preview changes live, assemble live-reference contests, and freeze finalized snapshots.
- [Problem Authoring & Packages](../problem-build/index.md): Build and verify traditional, interactive, communication, and OI subtask problems with local `g++` / `clang++` and `testlib.h`, and exchange `.xcpc.zip`, Polygon, DOMjudge, and Hydro packages.

!!! note "Scope"
    XCPC Workstation is strictly local-first: it does not include cloud accounts or real-time online collaboration, and it does not export LaTeX source. Syncing across machines and multi-author collaboration rely on plain-text open directories and Git.

## Next Steps

- [Installation](./installation.md): Download the desktop installer or standalone CLI for your OS.
- [C++ & Editor Environment](./cpp-environment.md): Run C++ toolchain diagnostics, generate VS Code / `clangd` and precompiled header configs, and set up Competitive Companion capture.
- [Quickstart](./quickstart.md): Follow the Competitor, Authoring & Publishing, or CLI track in a few minutes.
- [Font Configuration](../publishing/fonts.md): Learn about bundled fonts, CJK fallback chains, and FounderType setup when publishing Chinese statements.
