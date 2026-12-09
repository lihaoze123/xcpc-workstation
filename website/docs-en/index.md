---
title: Home
hide:
  - navigation
  - toc
---

<div class="xcpc-hero" markdown>

<img class="xcpc-hero-logo" src="assets/logo.png" alt="XCPC Workstation" />

# XCPC Workstation

<p class="xcpc-hero-lead">
A local-first all-in-one personal XCPC workstation for daily competitive programming practice, virtual contest review, template curation, and problem authoring — unifying a multi-platform training dashboard &amp; progression system, floating practice window &amp; rich notes, offline standings &amp; local VP, offline algorithm wiki, Algorithm Snippets &amp; Team Reference Documents (TRD), built-in AI assistant &amp; CLI / MCP, and Typst PDF publishing.
</p>

<div class="xcpc-hero-actions" markdown>
[Getting Started](getting-started/index.md){ .md-button .md-button--primary }
[Installation](getting-started/installation.md){ .md-button }
[C++ Environment](getting-started/cpp-environment.md){ .md-button }
[GitHub Releases](https://github.com/lihaoze123/xcpc-workstation/releases){ .md-button }
</div>

![XCPC Workstation Training Overview: cross-platform KPIs, past-year heatmap, 5-level self-rated difficulty distribution, tag breakdown, and per-OJ rating curves](assets/images/training.png){ .xcpc-hero-shot }

</div>

---

## Core Workflows at a Glance

### Practice Queue, Floating Practice Window &amp; Rich Notes

Built-in Competitive Companion capture pulls problems and sample cases straight into your local practice queue. The pinned floating practice window compiles and runs tests automatically on save, renders line-by-line diffs, copies bundled single-file code in one click, and folds into a single-row **compact capsule mode** that stays out of your editor's way. Capture thoughts and postmortems in the Memos-style **Notes** space with KaTeX math, `/` slash commands, `#tag` filters, and `@` links to problems, VPs, wiki pages, and snippets.

![Practice Workbench and floating practice window running sample tests](assets/images/practice.png)

![Notes space: Memos-style rich-text review stream with bidirectional links](assets/images/notes.png)

### Offline Standings, 5-Hour Local VP &amp; Offline Algorithm Wiki

Parse RankLand, XCPCIO, and CLICS standings natively with spoiler-free contest pages, and start a 5-hour local virtual contest with live frozen standings, pinned team-row scoring, and post-contest review. Alongside an offline algorithm wiki (install knowledge packs or mount local OI-wiki / CP-Algorithms directories with pure-Rust KaTeX rendering and millisecond full-text search), upcoming contest schedule, curated directory, and a distraction-free feed reader.

![Info Hub: 5-hour local VP live frozen standings with pinned team-row scoring](assets/images/info-vp.png)

![Info Hub: offline algorithm wiki full-text search and KaTeX rendering](assets/images/info-wiki.png)

### Algorithm Snippets, TRD &amp; Built-in AI Assistant

Use `#include "snippets.h"` in daily practice and expand only the used snippets into a single submission file on demand. Verify snippets automatically against self-tests, workspace problems, and Library Checker, and typeset print-grade 3-column Team Reference Documents (TRD) with cumulative line hashes. Open the right-hand AI companion panel anytime to ask directly about the problem, snippet, note, or VP currently on screen — or disable it completely with zero UI trace.

![Team Reference Document (TRD): chapter outline, 3-column landscape live preview, and cumulative line hashes](assets/images/trd.png)

![Built-in AI Companion Panel: side-by-side problem assistance and contest postmortem](assets/images/ai-companion.png)

### Problem Authoring, Typst Publishing &amp; Packages

For contest setters and teams, plain-text open directories, live-reference contest assembly, and frozen snapshots integrate cleanly with Git. Powered by a native Typst engine (`olymp-classic`, `cnoi-classic`, `minimal`, and plugin templates with lossless Block Editor ⇄ source switching), paired with native `g++` / `clang++` + `testlib.h` strict verification and `.xcpc.zip` / Polygon / DOMjudge / Hydro package exchange.

![Publishing Studio: outline on the left, rich block editor in the center, and millisecond Typst live preview on the right](assets/images/studio.png)

---

## Explore Documentation

<div class="xcpc-grid">
  <a class="xcpc-card" href="getting-started/">
    <div class="xcpc-card-title">Getting Started</div>
    <p class="xcpc-card-desc">Product overview, installers &amp; auto-update, one-click C++ and editor setup via <code>xcpc env</code>, Competitive Companion capture, and track-based quickstart guides.</p>
  </a>
  <a class="xcpc-card" href="training/">
    <div class="xcpc-card-title">Training &amp; Practice</div>
    <p class="xcpc-card-desc">Multi-platform sync (Codeforces, AtCoder, plus Luogu / NowCoder / QOJ extensions), 5-level self-rated difficulty &amp; Rating curves, practice queue &amp; floating window, skill tree, sheets, and achievements.</p>
  </a>
  <a class="xcpc-card" href="notes/">
    <div class="xcpc-card-title">Notes</div>
    <p class="xcpc-card-desc">Memos stream, inline and fullscreen rich-text editing, KaTeX math &amp; <code>/</code> slash commands, <code>#tag</code>, <code>@</code> links to problems / VPs / wiki / skills / snippets, and one-click promotion to snippets.</p>
  </a>
  <a class="xcpc-card" href="info/">
    <div class="xcpc-card-title">Info Hub</div>
    <p class="xcpc-card-desc">Contest schedule, curated resource directory, distraction-free RSS / Atom / JSON Feed reader, offline standings &amp; spoiler-free 5-hour local VP, and offline algorithm wiki.</p>
  </a>
  <a class="xcpc-card" href="templates-trd/">
    <div class="xcpc-card-title">Snippets &amp; TRD</div>
    <p class="xcpc-card-desc">Precompiled <code>#include "snippets.h"</code> and on-demand single-file bundler (<code>xcpc bundle</code>), three-source verification, cumulative line hashes, and print-grade Team Reference Documents (TRD).</p>
  </a>
  <a class="xcpc-card" href="cli-mcp/builtin-ai/">
    <div class="xcpc-card-title">AI &amp; CLI</div>
    <p class="xcpc-card-desc">Side-by-side built-in AI assistant (with implicit view awareness and image input), competitor-first <code>xcpc</code> CLI reference, <code>xcpc mcp</code> integration, and official AI skills.</p>
  </a>
  <a class="xcpc-card" href="publishing/workspace/">
    <div class="xcpc-card-title">Authoring &amp; Publishing</div>
    <p class="xcpc-card-desc">Open-directory library, Publishing Studio, declarative Typst templates &amp; font setup, live-reference contests &amp; snapshots, plus traditional / interactive / communication / OI subtask verification and package exchange.</p>
  </a>
  <a class="xcpc-card" href="reference/extensions-and-tools/">
    <div class="xcpc-card-title">Development &amp; Reference</div>
    <p class="xcpc-card-desc">Extension marketplace &amp; competitor toolbox, configuration files &amp; keyboard shortcuts, troubleshooting FAQ, and plugin SDK &amp; security sandbox guides.</p>
  </a>
</div>

---

## Community &amp; Support

- **GitHub Repository**: [lihaoze123/xcpc-workstation](https://github.com/lihaoze123/xcpc-workstation)
- **Official Extension Repository**: [lihaoze123/xcpc-plugins](https://github.com/lihaoze123/xcpc-plugins)
- **QQ User Group**: `1134941278`
- **Bug Reports &amp; Suggestions**: Open a [GitHub Issue](https://github.com/lihaoze123/xcpc-workstation/issues) (use **Settings → About → Copy Diagnostic Info** to attach environment details).
