---
title: Algorithm Snippets & TRD Overview
---

# Algorithm Snippets & Team Reference Document (TRD)

XCPC Workstation keeps your daily algorithm snippet library and print-ready Team Reference Document (TRD) in the same open-directory workspace: snippet sources are real C++ headers that can be precompiled via `#include`, verified automatically, and expanded on demand for OJ submission—while also serving as the single source of truth for TRD typesetting, eliminating code/handbook drift before contests.

![XCPC Workstation TRD workbench: chapter and snippet outline on the left, live A4 typesetting and cumulative checksum preview in the center, and Info/Layout properties drawer on the right](../assets/images/trd.png)

## Daily Competitor Workflow

From everyday practice to pre-contest printing, one source tree drives the entire pipeline:

1. **One-line include while coding (`#include "snippets.h"`)**: The workspace automatically maintains an aggregate header `snippets/snippets.h` (including `<bits/stdc++.h>` and every code snippet). Place it as your first `#include` to use any snippet directly; with GCC, local sample runs precompile the standard library and all snippets once so editing your solution never reparses the library.
2. **On-demand single-file expansion before submitting**: Clicking **Copy code** in the floating practice window (or running `xcpc run --bundle --copy`) expands only the snippets actually referenced by your solution plus their transitive dependencies, verifies the expanded file with a local compile check, and copies it to the clipboard. For arbitrary files or explicit full expansion, use `xcpc bundle`.
3. **Three-source automatic verification & cascading regression**: Attach self-contained unit tests (`self`), local workspace problems (`problem`), or [Library Checker](https://judge.yosupo.jp/) tests (`library_checker`). Editing an upstream snippet (such as `modint`) automatically marks downstream dependents (such as `ntt`) as stale so you can cascade-verify them in topological order.
4. **Live-reference TRD composition & printing**: Under **Snippets → TRD**, organize snippets and formula cards into chapters with live references, switch between `trd-compact` (landscape multi-column) and `trd-book` (portrait study handbook), and preview A4 layout with KACTL++ cumulative line checksums in real time. Before printing, run pre-checks and finalize to lock the exact sources and PDF into a read-only snapshot.

## Desktop Snippets Space

The main navigation provides a dedicated **Snippets** space with two tabs—**Snippets** and **TRD**:

- **Snippet library & editor**: The detail view features **Copy Single File** as its primary action alongside full code, dependencies, reverse references, and **Verify**. Opening the snippet workbench lets you edit `code.hpp` and `notes.md`, inspect per-source verification details, and preview the single-snippet Typst layout with cumulative checksums.
- **TRD composition & finalization**: In the TRD workbench, arrange `[[chapter]]` sections and snippet order via live references, tune column count, font size, hash interval, and comment stripping in the right-hand properties drawer, run pre-print checks (missing dependencies, cycles, stale or failed items), and finalize to lock the snapshot under `snapshot/`.

!!! tip "Try the Built-in Example"
    Initializing a workspace with `xcpc init --example` creates a ready-to-use snippet library containing `modint`, `ntt` (depending on `modint`), `dsu`, and the formula-only card `number-theory-facts`, together with an example Team Reference Document `icpc-regional`.

## Workspace Directory Layout

Algorithm snippets and Team Reference Documents live under `snippets/` and `trds/` at the workspace root. Everything is plain text for clean Git / jj version control and team collaboration:

```text
<workspace>/
├── workspace.toml
├── snippets/                       # Algorithm snippet library (one directory per snippet)
│   ├── snippets.h                  # Auto-maintained aggregate header (<bits/stdc++.h> + all code snippets)
│   ├── modint/
│   │   ├── snippet.toml            # Title, tags, complexity, [[verify]] declarations
│   │   ├── code.hpp                # C++ template header (omit for formula-only cards)
│   │   ├── notes.md                # Algorithm notes, derivations, and caveats
│   │   └── test.cpp                # Self-contained unit test
│   ├── ntt/
│   │   ├── snippet.toml
│   │   ├── code.hpp                # Declares dependency via #include "modint/code.hpp"
│   │   ├── test.cpp
│   │   └── verify_conv.cpp         # Library Checker or workspace problem adapter
│   └── number-theory-facts/        # Formula-only reference card (no code.hpp)
│       ├── snippet.toml
│       └── notes.md
├── trds/                           # Team Reference Documents (live references to snippets/)
│   └── icpc-regional/
│       ├── trd.toml                # Metadata, template selection, [[chapter]] layout
│       └── snapshot/               # Read-only snapshot and archived PDF created on finalize
└── .xcpc/
    └── snippet-verify/             # Runtime verification cache (never pollutes snippet source files)
```

!!! info "Separation of Status and Content"
    Snippet verification statuses (`passed` / `stale` / `failed` / `unverified`) are **never** written into `snippet.toml`. They are stored in `.xcpc/snippet-verify/<slug>.json` and derived on the fly from the content hash of the snippet and all of its upstream dependencies.

## Further Reading

- [Algorithm Snippets & Single-File Bundler](./snippets.md): `snippets.h` precompilation and on-demand expansion, `xcpc bundle`, dependency DAG, `snippet.toml` schema, and KACTL++ cumulative checksums.
- [Three-Source Automatic Verification](./verification.md): `self` unit tests, workspace `problem` verification, `library_checker` online/offline verification, cascading regressions, and status transitions.
- [Team Reference Document (TRD)](./trd.md): `trd.toml` chapter composition, `trd-compact` and `trd-book` templates, pre-print checks, and reversible finalization.
