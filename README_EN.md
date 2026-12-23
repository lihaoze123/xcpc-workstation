<p align="center">
  <img src="./assets/brand/icon-128.png" width="96" height="96" alt="XCPC Workstation" />
</p>

<h1 align="center">XCPC Workstation</h1>

<p align="center">
  A local-first all-in-one personal XCPC workstation for daily competitive programming practice, local problem solving, virtual contest review, and problem authoring — unifying a multi-platform training dashboard &amp; progression system, floating practice window &amp; rich notes, offline standings &amp; local VP, offline algorithm wiki, Algorithm Snippets &amp; Team Reference Documents (TRD), built-in AI assistant &amp; CLI / MCP, and Typst PDF publishing.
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

### 1. Multi-Platform Training Dashboard &amp; Progression

- **Cross-Platform Sync &amp; Overview**: Built-in incremental sync for Codeforces and AtCoder, plus in-place official OJ extensions for Luogu, NowCoder, and QOJ with built-in web sign-in. External submissions merge with local `training/logs.jsonl` at runtime into cross-platform KPIs, a past-year activity heatmap, 5-level self-rated difficulty distribution, tag breakdown, and per-OJ Rating curves.
- **Algorithm Skill Tree, Problem Sheets &amp; Achievements**: Interactive algorithm skill tree canvas deriving proficiency from historical submissions and verified snippets with manual overrides; three-layer problem sheets (built-in, extension packs, and workspace sheets) and milestone achievements with deterministic unlock-date backtracking.

<p align="center">
  <img src="./docs/images/progression-en.png" width="100%" alt="XCPC Workstation Progression View: algorithm skill tree canvas, domain progress bar, and recommendation card" />
</p>

### 2. Local Practice Loop &amp; Rich Notes

- **Browser Capture, Floating Practice Window &amp; Local Judging**: Built-in Competitive Companion listener (default port `10043`) pulls problems and sample tests straight into your local practice queue. The pinned floating practice window runs tests automatically on save, displays line-by-line diffs, copies bundled single-file code in one click, and collapses into a single-row **compact capsule mode** so it never blocks your editor on single-screen setups. Standalone `xcpc env`, `xcpc run`, `xcpc stress`, and `xcpc practice` commands work globally for compiler diagnostics, VS Code / `clangd` setup, and `bits/stdc++.h.gch` precompiled header caching.
- **Timeline Rich Notes &amp; Bidirectional Links**: Capture ideas, mistakes, and contest postmortems in the **Notes** space with stream and fullscreen rich-text editing, KaTeX math, `/` slash commands, `#tag` filtering, `@` links to problems, VPs, wiki pages, skills, and snippets, plus one-click promotion to an algorithm snippet.

<p align="center">
  <img src="./docs/images/practice-en.png" width="100%" alt="XCPC Workstation Practice Workbench and pinned floating practice window running local sample tests" />
</p>

<p align="center">
  <img src="./docs/images/notes-en.png" width="100%" alt="XCPC Workstation Notes space: rich-text review timeline with math formulas and bidirectional links" />
</p>

### 3. Contest Info Hub

- **Offline Standings &amp; Spoiler-Free 5-Hour Local VP**: Native parsers for RankLand (`.srk.json`), XCPCIO, and CLICS Contest API with contest-type and season browsing and spoiler-free contest pages. Launch a 5-hour local virtual contest with live frozen standings, pinned team-row keyboard scoring, speed/time adjustments, post-contest unfreeze, suggested upsolve order, and review notes.
- **Offline Algorithm Wiki, Directory &amp; Distraction-Free Feeds**: Install offline knowledge packs or zero-copy mount local OI-wiki / CP-Algorithms repositories with pure-Rust KaTeX rendering, millisecond full-text search, and skill-tree links. Alongside upcoming contests, curated resource directories, and a native RSS / Atom / JSON Feed reader (`j`/`k` navigation, zero sidebar unread badges).

<p align="center">
  <img src="./docs/images/info-vp-en.png" width="100%" alt="XCPC Workstation Info Hub: 5-hour local VP live frozen standings with pinned team-row scoring" />
</p>

### 4. Algorithm Snippets &amp; Team Reference Documents (TRD)

- **Daily Practice Integration &amp; Three-Source Verification**: Maintain C++ code, notes, and tests together in `snippets/`. Use `#include "snippets.h"` directly during practice (auto-aggregated and precompiled) and expand only the used snippets into a single submission file via the practice window or `xcpc bundle`. Verify snippets automatically against self-tests, workspace problems, and Library Checker.
- **Print-Grade TRD Publishing**: Built-in landscape 3-column (`trd-compact`) and book (`trd-book`) templates with cumulative line verification hashes, live preview, and reversible finalization snapshots.

<p align="center">
  <img src="./docs/images/trd-en.png" width="100%" alt="XCPC Workstation Team Reference Document (TRD): chapter outline, 3-column landscape live preview, and cumulative line hashes" />
</p>

### 5. Built-in AI Assistant, CLI &amp; MCP

- **Side-by-Side AI Companion Panel**: Open the built-in AI assistant on the right side of any workspace view. It automatically knows which problem, snippet, note, or VP contest you are viewing so you can ask directly ("check this solution", "review this VP"), with clean collapsible process disclosure, multimodal image input, and built-in official workflow skills. Turning off the master toggle in **Settings → AI** leaves zero trace in the UI.
- **Unified Rust Core &amp; Sandboxed Extensions**: The native non-Electron desktop app (9 light/dark color presets, instant English / Simplified Chinese switching), `xcpc` CLI, and `xcpc mcp` (stdio, with `--read-only` guard) share one Rust Core. Manage all extensions in **Settings → Extensions** or in-place **Get More** dialogs, and run offline utilities in the **Tools** space (Graph Editor, CodeSnap, Number Theory &amp; String debuggers).

<p align="center">
  <img src="./docs/images/ai-companion-en.png" width="100%" alt="XCPC Workstation Built-in AI Companion Panel: side-by-side problem assistance and contest postmortem" />
</p>

### 6. Problem Authoring, Typst Publishing &amp; Packages

- **Zero-TeX Live Publishing &amp; Live-Reference Contests**: Plain-text open directories designed for Git-based team authoring. Powered by a native [Typst](https://typst.app/) engine with `olymp-classic`, `cnoi-classic`, and `minimal` declarative templates (plus custom/plugin templates, lossless rich Block Editor ⇄ source switching, millisecond live preview, and frozen snapshots). Bundles Latin Modern and JetBrains Mono with automatic system CJK fallback; see the [Font Configuration Guide](https://lihaoze123.github.io/xcpc-workstation/en/publishing/fonts/) for FounderType parity.
- **Strict Verification &amp; Package Exchange**: Invokes local `g++`/`clang++` with bundled `testlib.h` across traditional, stdio/functional interactive, multi-run communication, and OI subtask problems, with stress testing, ASan/UBSan checks, zero-pollution external verifier runs, and `--strict` gates. Exchanges lossless `.xcpc.zip` archives, Polygon ZIP imports, and DOMjudge / Hydro exports.

<p align="center">
  <img src="./docs/images/studio-en.png" width="100%" alt="XCPC Workstation Publishing Studio: outline on the left, rich block editor in the center, and millisecond Typst live preview on the right" />
</p>

---

## Download &amp; Installation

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

> **Linux Runtime Dependencies**: The desktop app uses native GTK4 + WebKitGTK 6.0. `.deb` and `.pkg.tar.zst` declare these automatically; for AppImage or `.tar.gz`, make sure `gtk4` and `webkitgtk-6.0` are installed.

---

## Quickstart

### Desktop App

1. Launch **XCPC Workstation** and pick your starting path:
   - **Practice &amp; Training**: Initialize a personal workspace in one click and enter **Training**, install the Competitor Recommended Pack, link OJ accounts, capture problems via Competitive Companion into the floating practice window, and use **Info**, **Notes**, and **Snippets** for local VP, offline wiki, reviews, and templates (**Authoring** is hidden by default and can be re-enabled anytime under **Settings → Navigation**).
   - **Problem Authoring** — Open the dropdown next to **Open Folder…** and select **New Workspace… → Problem Authoring**. Choose a layout, enable **Include example problems and contests**, and create the workspace in a new or empty folder to preview a contest in Publishing Studio.
2. Press `Ctrl+K` (`⌘+K` on macOS) for the command palette and `Ctrl+/` for all keyboard shortcuts.

### Command Line (CLI)

Install `xcpc` under **Settings → Toolchain &amp; Environment → Command Line and MCP** or [download the standalone CLI](website/docs-en/getting-started/installation.md). To run `xcpc` by name in a terminal, add its directory to `PATH`.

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

## Online Docs &amp; Community

- **Online User &amp; Developer Guide**: [https://lihaoze123.github.io/xcpc-workstation/en/](https://lihaoze123.github.io/xcpc-workstation/en/)
  - [C++ &amp; Editor Environment](https://lihaoze123.github.io/xcpc-workstation/en/getting-started/cpp-environment/) · [Built-in AI &amp; MCP](https://lihaoze123.github.io/xcpc-workstation/en/cli-mcp/builtin-ai/) · [Extensions &amp; Plugin SDK](https://lihaoze123.github.io/xcpc-workstation/en/plugins/) · [Font Configuration](https://lihaoze123.github.io/xcpc-workstation/en/publishing/fonts/)
- **Release History**: [`CHANGELOG.md`](./CHANGELOG.md) · **Internal Specs**: [`docs/`](./docs/README.md)
- **QQ User Group**: `1134941278`
- **Issues &amp; Feature Requests**: Open a [GitHub Issue](https://github.com/lihaoze123/xcpc-workstation/issues) (use **Settings → About → Copy Diagnostic Info** in the desktop app to attach environment details).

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

## Acknowledgments &amp; License

- Default statement layout inspired by [`olymp.sty`](https://github.com/GassaFM/olymp.sty/), CNOI preset inspired by [`Wallbreaker5th/fuzzy-cnoi-statement`](https://github.com/Wallbreaker5th/fuzzy-cnoi-statement), and judging primitives inspired by [`testlib.h`](https://github.com/MikeMirzayanov/testlib).
- Built-in problem sheet `builtin:sfoi-luogu` is adapted from [`SFOI-Team/luogu-problem-list`](https://github.com/SFOI-Team/luogu-problem-list) maintained by **StudyingFather** ([CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) / [SATA](https://github.com/zTrix/sata-license)).
- Powered by [Typst](https://typst.app/), [NSH](https://github.com/longbridge/nsh), and [MiTeX](https://github.com/mitex-rs/mitex), with offline fallback packages [CeTZ](https://github.com/cetz-package/cetz) (LGPL-3.0), [oxifmt](https://github.com/PgBiel/typst-oxifmt), [Pinit](https://github.com/OrangeX4/typst-pinit), [Mannot](https://github.com/y-nakagami/mannot), and [Tiptoe](https://github.com/Mc-Zen/tiptoe).
- Licensed under the [Apache License 2.0](./LICENSE).
