<p align="center">
  <img src="./assets/brand/icon-128.png" width="96" height="96" alt="XCPC Workstation" />
</p>

<h1 align="center">XCPC Workstation</h1>

<p align="center">
  A local-first personal desktop workstation and CLI for competitive programmers, built around plain-text open directories and Git for daily practice, local virtual contests, algorithm snippets, and Typst PDF publishing.
</p>

<p align="center">
  <a href="./README.md">简体中文</a> · <strong>English</strong>
</p>

<p align="center">
  <a href="https://lihaoze123.github.io/xcpc-workstation/en/"><img src="https://img.shields.io/badge/Docs-Online%20Guide-0B6989" alt="Documentation" /></a>
  <a href="https://github.com/lihaoze123/xcpc-workstation/releases"><img src="https://img.shields.io/github/v/release/lihaoze123/xcpc-workstation?include_prereleases&label=Release&color=0B6989" alt="Release" /></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-Apache--2.0-52525B" alt="License" /></a>
  <img src="https://img.shields.io/badge/Platform-Linux%20%7C%20Windows%20%7C%20macOS-52525B" alt="Platform" />
  <img src="https://img.shields.io/badge/QQ%20Group-1134941278-0B6989" alt="QQ Group 1134941278" />
</p>

<p align="center">
  <img src="./docs/images/training-en.png" width="100%" alt="XCPC Workstation Training Overview: cross-platform KPIs, past-year heatmap, 5-level self-rated difficulty distribution, tag breakdown, and per-OJ rating curves" />
</p>

---

## Core Workflows

The desktop app and CLI share one Rust core organized around six workflows: training analytics, local practice, contest info, algorithm snippets, AI assistance, and problem authoring.

### 1. Multi-Platform Training Dashboard & Progression

Codeforces and AtCoder sync incrementally out of the box, with in-place official OJ extensions for Luogu, NowCoder, and QOJ supporting built-in web sign-in. External submissions merge with local `training/logs.jsonl` at runtime into cross-platform KPIs, a past-year activity heatmap, 5-level self-rated difficulty distribution, tag breakdown, and per-OJ rating curves.

The interactive algorithm skill tree canvas derives proficiency from historical submissions and verified snippets while allowing manual overrides. Three-layer problem sheets combine built-in lists, extension packs, and workspace sheets, paired with milestone achievements that backtrack exact unlock dates from your history.

<p align="center">
  <img src="./docs/images/progression-en.png" width="100%" alt="XCPC Workstation Progression View: algorithm skill tree canvas, domain progress bar, and recommendation card" />
</p>

### 2. Local Practice & Rich Notes

A built-in Competitive Companion listener (default port `10043`) pulls problems and sample cases straight into your local practice queue. The pinned floating practice window compiles and tests on save, shows line-by-line diffs, copies bundled single-file code in one click, and folds into a single-row **compact capsule mode** on single-screen setups. Standalone `xcpc env`, `xcpc run`, `xcpc stress`, and `xcpc practice` commands run globally for compiler diagnostics, VS Code / `clangd` setup, and `bits/stdc++.h.gch` precompiled header caching.

In **Notes**, capture ideas, mistakes, and contest postmortems in a timeline stream with inline or fullscreen rich-text editing, KaTeX math, `/` slash commands, and `#tag` filtering. Type `@` to link problems, VPs, wiki pages, skill nodes, and snippets, or promote reusable code blocks into an algorithm snippet in one click.

<p align="center">
  <img src="./docs/images/practice-en.png" width="100%" alt="XCPC Workstation Practice Workbench and pinned floating practice window running local sample tests" />
</p>

<p align="center">
  <img src="./docs/images/notes-en.png" width="100%" alt="XCPC Workstation Notes space: rich-text review timeline with math formulas and bidirectional links" />
</p>

### 3. Contest Info Hub

The standings view parses RankLand (`.srk.json`), XCPCIO, and CLICS Contest API natively, grouping contests by type and season with spoiler-free contest pages. Launching a 5-hour local virtual contest recomputes live frozen standings with pinned team-row keyboard scoring, speed/time adjustments, post-contest unfreeze, suggested upsolve order, and review links.

The offline algorithm wiki installs knowledge packs or mounts local OI-wiki / CP-Algorithms directories read-only, rendering KaTeX formulas and code blocks in pure Rust with millisecond full-text search and skill-tree links. The same space includes upcoming schedules, curated resource directories, and a native RSS / Atom / JSON Feed reader with `j`/`k` navigation and no sidebar unread badges.

<p align="center">
  <img src="./docs/images/info-vp-en.png" width="100%" alt="XCPC Workstation Info Hub: 5-hour local VP live frozen standings with pinned team-row scoring" />
</p>

### 4. Algorithm Snippets & Team Reference Documents (TRD)

Maintain C++ code, notes, and tests together in `snippets/`. Write `#include "snippets.h"` during daily practice (auto-aggregated and precompiled) and expand only the used snippets into a single submission file via the practice window or `xcpc bundle`, verified automatically against self-tests, workspace problems, and Library Checker.

Built-in landscape 3-column (`trd-compact`) and book (`trd-book`) templates typeset print-grade Team Reference Documents with cumulative line verification hashes, live preview, and reversible finalization snapshots.

<p align="center">
  <img src="./docs/images/trd-en.png" width="100%" alt="XCPC Workstation Team Reference Document (TRD): chapter outline, 3-column landscape live preview, and cumulative line hashes" />
</p>

### 5. Built-in AI Assistant, CLI & MCP

Open the right-hand AI companion panel from any workspace view to ask about the active problem, snippet, note, or VP contest with collapsible process steps, multimodal image input, and built-in official workflow skills. Turning off the master switch in **Settings → AI** hides all AI entry points.

The native non-Electron desktop app (9 light/dark color presets, instant English / Simplified Chinese switching), `xcpc` CLI, and `xcpc mcp` (stdio, with `--read-only`) share one Rust core. Manage extensions under **Settings → Extensions** or in-place **Get More** dialogs, and run offline utilities in **Tools** (Graph Editor, CodeSnap, Number Theory, and String debuggers).

<p align="center">
  <img src="./docs/images/ai-companion-en.png" width="100%" alt="XCPC Workstation Built-in AI Companion Panel: side-by-side problem assistance and contest postmortem" />
</p>

### 6. Problem Authoring, Typst Publishing & Packages

Plain-text open directories fit standard Git-based team authoring. A native [Typst](https://typst.app/) engine ships with `olymp-classic`, `cnoi-classic`, and `minimal` declarative templates, custom/plugin template support, lossless Block Editor ⇄ source switching, millisecond live preview, and frozen snapshots. Bundles Latin Modern and JetBrains Mono with automatic system CJK fallback; see the [Font Configuration Guide](https://lihaoze123.github.io/xcpc-workstation/en/publishing/fonts/) for FounderType setup.

Problem building invokes local `g++`/`clang++` with bundled `testlib.h` across traditional, stdio/functional interactive, multi-run communication, and OI subtask problems, with stress testing, ASan/UBSan checks, external verifier runs, and `--strict` gates. Exchanges lossless `.xcpc.zip` archives, Polygon ZIP imports, and DOMjudge / Hydro exports.

<p align="center">
  <img src="./docs/images/studio-en.png" width="100%" alt="XCPC Workstation Publishing Studio: outline on the left, rich block editor in the center, and millisecond Typst live preview on the right" />
</p>

---

## Download & Installation

Download the latest release from [GitHub Releases](https://github.com/lihaoze123/xcpc-workstation/releases). The desktop app and the `xcpc` CLI are distributed separately. The built-in assistant works without the CLI.

| Platform | Recommended Package | Notes |
| :--- | :--- | :--- |
| **Windows (x86_64)** | `xcpc-workstation-*-windows-x86_64-setup.exe` | Per-user installer with in-app updates. No administrator privileges required. |
| **Windows (x86_64)** | `xcpc-workstation-*-windows-x86_64.zip` | Portable desktop app. Extract to a writable directory. |
| **macOS (Apple Silicon)** | `xcpc-workstation-*-macos-aarch64.dmg` / `.tar.gz` | Drag to `/Applications`. Supports in-app updates. |
| **Debian / Ubuntu** | `xcpc-workstation_*_amd64.deb` | `sudo apt install ./xcpc-workstation_*_amd64.deb` |
| **Arch Linux** | `xcpc-workstation-*-x86_64.pkg.tar.zst` | `sudo pacman -U xcpc-workstation-*-x86_64.pkg.tar.zst` |
| **Linux Generic** | `xcpc-workstation-*-linux-x86_64.AppImage` / `.tar.gz` | Make AppImage executable and run; `.tar.gz` supports in-app auto-update |
| **Headless CLI / MCP** | `xcpc-cli-*-{linux,windows,macos}-*.{tar.gz,zip}` | Standalone `xcpc` binary for servers, CI, and AI Agent environments |

> **Linux Runtime Dependencies**: The desktop app uses native GTK4 + WebKitGTK 6.0. `.deb` and `.pkg.tar.zst` declare these automatically; for AppImage or `.tar.gz`, make sure `gtk4` and `webkitgtk-6.0` are installed. On Ubuntu 24.04+, prefer the `.deb` package so the bundled AppArmor profile enables the WebView sandbox.

---

## Quickstart

Start from the desktop welcome screen or run local practice and build workflows directly from the `xcpc` CLI.

### Desktop App

1. Launch **XCPC Workstation** and choose an entry on the welcome screen:
   - Click **Quick Start** to open or initialize your default personal workspace in **Training**, install the Competitor Recommended Pack, link OJ accounts, and capture problems via Competitive Companion. Training workspaces hide **Authoring** by default; re-enable it anytime under **Settings → Navigation**.
   - Click **Open Folder…** to open an existing workspace or initialize a chosen folder, or use the dropdown arrow beside it to choose **New Workspace…** and pick **Practice & Training** or **Problem Authoring** (enable **Include example problems and contests** to preview a sample contest in Publishing Studio).
2. Press `Ctrl+K` (`⌘+K` on macOS) for the command palette and `Ctrl+/` for all keyboard shortcuts.

### Command Line (CLI)

Install `xcpc` under **Settings → Toolchain & Environment → Command Line and MCP** or [download the standalone CLI](https://lihaoze123.github.io/xcpc-workstation/en/getting-started/installation/). To run `xcpc` by name in a terminal, add its directory to `PATH`.

```bash
# C++ diagnostics, precompiled header cache, and VS Code / clangd setup (no workspace required)
xcpc env doctor
xcpc env pch build
xcpc env setup

# Local practice: open a problem, run samples + bundle & copy, and 3-file stress testing
xcpc practice open codeforces:1999A
xcpc run --bundle --copy
xcpc stress --save-to-samples

# Sync OJ training data, search offline wiki, and list cached standings
xcpc sync
xcpc info wiki search "segment tree"
xcpc info board list

# Authoring & publishing: unpack example workspace, build contest PDF, and strict verify
xcpc init --example --lang en ./my-xcpc
xcpc -w ./my-xcpc build contest welcome-round
xcpc -w ./my-xcpc package build interval-sum --strict
```

---

## Online Docs & Community

- [Online User & Developer Guide](https://lihaoze123.github.io/xcpc-workstation/en/): includes [C++ & Editor Environment](https://lihaoze123.github.io/xcpc-workstation/en/getting-started/cpp-environment/), [Built-in AI & MCP](https://lihaoze123.github.io/xcpc-workstation/en/cli-mcp/builtin-ai/), [Extensions & Plugin SDK](https://lihaoze123.github.io/xcpc-workstation/en/plugins/), and [Font Configuration](https://lihaoze123.github.io/xcpc-workstation/en/publishing/fonts/)
- Release History: [`CHANGELOG.md`](./CHANGELOG.md), Internal Specs: [`docs/`](./docs/README.md)
- QQ User Group: `1134941278`
- Issues & Feature Requests: Open a [GitHub Issue](https://github.com/lihaoze123/xcpc-workstation/issues) and attach environment details from **Settings → About → Copy Diagnostics** in the desktop app.

<details>
<summary><strong>Building from Source &amp; Testing (Nix Flake)</strong></summary>

The repository pins the Rust toolchain, NSH, `sccache`, and reference fonts via Nix Flake:

```bash
# Enter the development shell
nix develop

# Launch the desktop app with the example workspace
cd apps/desktop && XCPC_WORKSPACE=../../examples/workspace nsh dev

# Run full checks and regression tests
cargo fmt --all -- --check
cargo clippy --workspace --exclude xcpc-desktop --all-targets -- -D warnings
cargo test --workspace --exclude xcpc-desktop
scripts/olymp-regress.sh
cd apps/desktop && nsh check && nsh test

# Package release artifacts locally (UPX off by default; pass --upx to enable)
scripts/package.sh --target linux
```

</details>

---

## Acknowledgments & License

- Default statement layout inspired by [`olymp.sty`](https://github.com/GassaFM/olymp.sty/), CNOI preset inspired by [`Wallbreaker5th/fuzzy-cnoi-statement`](https://github.com/Wallbreaker5th/fuzzy-cnoi-statement), and judging primitives inspired by [`testlib.h`](https://github.com/MikeMirzayanov/testlib).
- Built-in problem sheet `builtin:sfoi-luogu` is adapted from [`SFOI-Team/luogu-problem-list`](https://github.com/SFOI-Team/luogu-problem-list) maintained by **StudyingFather** ([CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) / [SATA](https://github.com/zTrix/sata-license)).
- Powered by [Typst](https://typst.app/), [NSH](https://github.com/longbridge/nsh), and [MiTeX](https://github.com/mitex-rs/mitex), with offline fallback packages [CeTZ](https://github.com/cetz-package/cetz) (LGPL-3.0), [oxifmt](https://github.com/PgBiel/typst-oxifmt), [Pinit](https://github.com/OrangeX4/typst-pinit), [Mannot](https://github.com/y-nakagami/mannot), and [Tiptoe](https://github.com/Mc-Zen/tiptoe).
- Licensed under the [Apache License 2.0](./LICENSE).
