---
title: Problem Authoring & Export Overview
---

# Problem Authoring & Export

XCPC Workstation includes a complete problem authoring, data verification, and multi-platform export pipeline that operates directly on the open problem directory `problems/<slug>/` as its single source of truth. The same problem directory feeds the Typst typesetting engine for statement and editorial PDFs, while invoking the native C++ toolchain to compile reference solutions, validators, generators, and interactors—covering the full workflow from local iteration and strict verification to OJ package export.

![XCPC Workstation Build view: toolchain status, test matrix, strict verification gates, and build controls](../assets/images/build.png)

## Core Design Principles

The build engine is organized around four principles—a native C++ toolchain, a three-tier content-hash cache, strict verification gates, and separation of static and dynamic operations—to keep local iteration fast and verification reproducible.

### Native C++ Toolchain and Built-in `testlib.h`

The build engine does not rely on external virtual machines or containers; it invokes the host's native `g++` or `clang++` directly. Compiler resolution follows explicit path (**Settings → Toolchain & Environment**) → `XCPC_CXX` environment variable → first `g++` / `clang++` detected on `PATH`.

The C++ language standard is inferred automatically from the source file suffix (always compiled with `-O2`):

- `.cpp` / `.cc` / `.cxx`, `.20.cpp` / `.20.cc` → `-std=c++20` (default)
- `.17.cpp` / `.17.cc` → `-std=c++17`
- `.23.cpp` / `.23.cc` → `-std=c++23`

`testlib.h` is resolved in the following priority order:

1. Problem directory `<problem_dir>/testlib.h`
2. Workspace root `<workspace>/testlib.h`
3. Embedded up-to-date `testlib.h` shipped with the binary (materialized automatically into the header cache directory)

On Linux, the engine tracks and enforces resource limits via `rlimit`/`rusage`. On Windows, it launches compiler and judge child processes silently (without flashing a console window), enforces real peak-memory measurement and MLE detection via Windows Job Objects, passes `-DFOR_LINUX` automatically when compiling `testlib.h` targets, and normalizes line endings (CRLF → LF) before comparison.

### Three-Tier Content-Hash Cache

Build artifacts are cached under `~/.cache/xcpc/` (overridable via `XCPC_CACHE_DIR`) and shared across workspaces. All writes use a same-directory temporary file followed by atomic rename to ensure concurrency safety:

| Cache Tier | Directory | Cached Artifact | Hash Key Components |
| :--- | :--- | :--- | :--- |
| Level 1 (Compile) | `bin/` | Compiled executables and companion `<key>.deps.json` dependency manifests | Compiler metadata + flags + source content + `testlib.h` hash, plus SHA-256 verification of transitive local `#include` headers recorded in `<key>.deps.json` |
| Level 2 (Generate) | `gen/` | Generated test input `.in` files | Generator binary hash + expanded CLI arguments |
| Level 3 (Run) | `run/` | Solution execution and checker verdict JSON | Solution binary + input data + time/memory limits + checker + answer hash |

In addition, `sanitize/bin/` maintains a completely separate compilation cache (with its own `<key>.deps.json` manifests) for ASan/UBSan checks so sanitizer builds never mix with standard `-O2` artifacts.

### Debug Mode vs. Strict Verification Gates

The build pipeline operates in **Debug (development)** and **Strict Verification (`--strict`)** modes. The default Debug mode supports filtering by `--tests` and `--solutions` to run a subset of tests or solutions for fast generator and code iteration; non-blocking issues (such as missing self-tests or a reference solution exceeding half the time limit) are reported as warnings, and partial runs preserve the remaining cells from the last full matrix while automatically marking un-rerun cells as stale.

Strict verification (`--strict`) disallows subset filtering and enforces a full execution of all test cases against all solutions. Every hard gate—compilation, validator and its self-tests, custom checker self-tests, OI subtask structure, validator pass on all tests, solution verdict/score expectations, and main solution slowest time ≤ 50% of the time limit—must pass before the persistent verification report is written to `build/problems/<slug>/verified_report.json`.

!!! info "Isolated Build and Verification for Contests"
    Passing `--contest <contest_id>` runs verification under that contest's effective time and memory limits and writes `verified_report.json` and `tests/` to `build/contests/<contest_id>/<label>/`, isolated from standalone builds under `build/problems/<slug>/`.

### Separation of Static and Dynamic Operations

XCPC Workstation strictly separates **static inspection / publishing / export** from **dynamic compilation / execution**. Static commands—`xcpc check`, `xcpc package inspect`, contest finalization (`freeze`), and OJ package export (`xcpc export`)—**never** compile or execute any C++ code.

Freshness detection runs purely on content hashes: the engine computes a deterministic SHA-256 hash (`package_hash`) over the active C++ compiler identity (`path`, `version`, `target`), `problem.toml`, validator, checker, interactor, problem-root C/C++ headers (`*.h`, `*.hpp`, `*.hh`, `*.hxx`), `grader/` (judge grader, headers, and optional sample grader), `generators/`, `solutions/`, `samples/`, `tests/`, `resources/`, and any custom `testlib.h`, then compares it against `verified_report.json`. It also validates on-disk `tests/` files against the `test_outputs` SHA-256 manifest and checks the recorded `compiled_deps` local `#include` header manifest (marking the package `stale` if any entry is missing or changed) to derive one of five statuses immediately:

- `not_a_package`: Statement-only problem (no package files)
- `verified_fresh`: Latest strict verification passed and matches the current file hash
- `stale`: Previously passed strict verification, but package files, included local headers, built test outputs, or the active C++ compiler have since changed
- `unverified`: Has not passed strict verification yet (or only ran in Debug mode)
- `failed`: Most recent build for the current file hash failed

## Common Entry Points

Use the `xcpc package` subcommands from the terminal to scaffold packages, inspect manifests, run Debug builds, and perform strict verification.

### Initialize Package Scaffolding

Generate standard package files for an existing problem directory without overwriting any existing files:

```bash
# Traditional problem scaffold (validator.cpp, generators/gen_random.cpp, solutions/std.cpp, and validator self-tests)
xcpc package init a-plus-b

# Interactive problem scaffold (generates interactor.cpp and interactive std.cpp)
xcpc package init guess-number --interactive

# Functional interactive scaffold (generates grader/<slug_ident>.h, grader/grader.cpp, and optional sample_grader.cpp)
xcpc package init guess-fn --grader --sample-grader

# Multi-run communication scaffold (writes runs = 2 under [package])
xcpc package init encode-decode --interactive --runs 2

# OI subtask scaffold (writes example [[subtask]] entries into problem.toml)
xcpc package init tree-dp --subtasks
```

### Static Inspection and Building

```bash
# Read-only inspection of package manifest, expanded test cases, freshness, and gate status
xcpc package inspect a-plus-b

# Debug build (supports filtering tests and solutions by index, name, or tag)
xcpc package build a-plus-b
xcpc package build a-plus-b --tests 1,2,edge --solutions std,brute

# Strict verification (accepts multiple problem IDs to run sequentially)
xcpc package build a-plus-b tree-dp --strict

# Strict verification under a contest's effective limits, writing to build/contests/<contest_id>/<label>/
xcpc package build a-plus-b --strict --contest icpc-2026
```

!!! tip "Prerequisite for Export and Finalization"
    Before exporting a standalone problem to DOMjudge or Hydro, run `xcpc package build <id> --strict` so it reaches `verified_fresh`. Before running contest audit, finalization, or contest OJ export, run `xcpc package build <id> --strict --contest <contest_id>`.

## Further Reading

- [Traditional Problems & Strict Verification](./traditional.md): Directory layout, built-in checkers, `validator.cpp` self-tests, bounded stress testing, ASan/UBSan checks, and external tester trial runs.
- [Interactive, Multi-Run & OI Subtasks](./interactive-and-oi.md): stdio interaction protocol, multi-run cumulative timing, dual-pipe proxy with ILE deadlock detection, `[[subtask]]` scoring, and `quitp` partial scores.
- [Package Import & Export](./import-export.md): Single-problem and full-contest Polygon import, minimal-set export for DOMjudge and Hydro, and verification hash gating.
