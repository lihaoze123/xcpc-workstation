---
title: Interactive, Multi-Run & OI Subtasks
---

# Interactive, Multi-Run & OI Subtasks

Beyond traditional batch problems, XCPC Workstation natively supports stdio interactive problems, functional interactive problems using `grader/` (single-process and dual-process modes), multi-run communication problems (`runs = N`), and OI subtask scoring with dependency DAGs and partial scores. All of these run directly in the local native process runner.

## stdio Interactive Problems

Standard I/O interactive problems judge solutions through bidirectional communication with a local `interactor.cpp`.

### Automatic Detection and Interactor Contract

When `interactor.cpp` (or `interactor.{17,20,23}.cpp`) is present in the problem directory, the build engine automatically treats the problem as **interactive**:

- The interactor initializes via `testlib.h`'s `registerInteraction(argc, argv)` and is launched by the engine as `interactor <input_path> <tout_path>`.
- Interactive problems do **not** automatically add `samples/*.in` to the test case list (since statement samples typically illustrate an example dialogue rather than hidden input); all test cases must be declared explicitly via `[[test]]`.
- By default, judging is **single-stage**: the final verdict (`_ok`, `_wa`, `_pe`, or `quitp` partial score) is determined directly from `interactor.cpp`'s exit code and stderr.
- If `[package].checker` is explicitly configured or `checker.cpp` exists in the problem directory, judging switches to **two-stage**: after the interactor finishes, the engine passes the `<tout_path>` written by the interactor to `checker <in> <tout> <ans>` for secondary verification.

```bash
# Generate an interactive problem scaffold (interactor.cpp and interactive solutions/std.cpp)
xcpc package init guess-number --interactive
```

### Dual-Pipe Proxy, ILE Deadlock Detection, and Transcript

Instead of connecting the interactor and solution processes directly via raw OS pipes, the engine places **two managed proxy pipes** between them (`Interactor → Solution` and `Solution → Interactor`):

1. **Accurate separation of TLE and ILE**:
   - The runner independently tracks the solution process's CPU time and the last I/O activity timestamp across both pipes.
   - The idle timeout threshold is set to $\min(\text{TL} + 1500\text{ms}, \text{wall\_limit})$, avoiding false timeouts during legitimate heavy computation while immediately catching deadlocks (such as forgetting `fflush(stdout)` / `std::endl`), terminating both processes with **`ILE` (Idleness Limit Exceeded)**.
   - Exceeding the CPU time limit is accurately reported as **`TLE`**.
2. **Bidirectional Interaction Transcript**:
   - The proxy threads record exchanged lines in real time with direction (`→` / `←`) and run index, using a bounded head/tail window (keeping up to 30 leading and 30 trailing lines, capped at 512 characters per line) while tracking omitted line counts and total bytes in each direction so heavy interactions never exhaust memory.
   - On `WA`, `ILE`, or `RE`, you can inspect the **Interaction Transcript** directly in the desktop **Diagnostics** panel or CLI JSON report to pinpoint protocol mismatches or deadlocks.

## Functional Interactive Problems (`grader/`)

In functional interactive problems, contestants do not write `main()`. Instead, they `#include` problem headers and implement the specified C++ functions, while the build engine compiles and links the judge grader with each solution. This mode follows **convention over configuration** and requires no new mandatory fields in `problem.toml`.

### `grader/` Directory Layout and Automatic Detection

```text
problems/<slug>/
├── problem.toml
├── statement.md
├── validator.cpp
├── checker.cpp                 # Optional; custom checker for single-process or two-stage verification
├── interactor.cpp              # Optional; combined with grader/ to form dual-process functional interaction
├── grader/                     # Presence of grader.cpp automatically enables linked functional mode
│   ├── grader.cpp              # Judge grader (supports grader.{17,20,23}.cpp), linked in judging
│   ├── <name>.h                # 1..N Headers (*.h / *.hpp), automatically exposed via -I grader/
│   └── sample_grader.cpp       # Optional; Sample grader (supports sample_grader.{17,20,23}.cpp)
└── solutions/
    └── std.cpp                 # No main(); implements the interface declared in Headers
```

The engine looks for the judge grader in the fixed order `grader/grader.cpp`, `grader/grader.20.cpp`, `grader/grader.23.cpp`, `grader/grader.17.cpp` (same priority for `sample_grader`), and collects all top-level `.h` / `.hpp` files under `grader/` in lexicographical order as **Headers**. Whenever a judge grader exists, `samples/*.in` files are not automatically added as leading test cases (matching `interactor.cpp`), so declare any runnable sample input explicitly via `[[test]]`. Use `xcpc package init` to scaffold functional interactive problems directly:

```bash
# Single-process functional interactive scaffold (grader/<slug_ident>.h, grader/grader.cpp, functional std.cpp & wa.cpp)
xcpc package init guess-fn --grader

# Also generate grader/sample_grader.cpp for contestant local debugging
xcpc package init guess-fn --grader --sample-grader

# Dual-process functional interactive scaffold (interactor.cpp + protocol-proxy grader/grader.cpp)
xcpc package init guess-dual --grader --interactive --sample-grader
```

In the Publishing Studio **Data** mode's **Problem Type** settings, use the orthogonal **Submission** control to switch between **Standalone** and **Function**. When **Function** is enabled, the sidebar displays the **Grader** entry for managing the **Judge grader** (`grader.cpp`), **Headers** (`*.h` / `*.hpp`), and optional **Sample grader** (`sample_grader.cpp`).

### Orthogonal Single-Process vs. Dual-Process Matrix

`grader/grader.cpp` composes orthogonally with `interactor.cpp`, `[package].runs`, and `[[subtask]]`:

| Judge grader (`grader/grader.cpp`) | Interactor (`interactor.cpp`) | Problem Semantics | Linked Contestant Binary | Judging Pipeline |
| :---: | :---: | :--- | :--- | :--- |
| Absent | Absent | Traditional batch (`runs >= 2`: chained multi-run) | `solution.cpp` | `[package].checker` (default `wcmp`) |
| Absent | Present | stdio interactive (`runs >= 2`: stdio multi-run communication) | `solution.cpp` | `interactor.cpp` (optional two-stage `checker`) |
| **Present** | **Absent** | **Single-process functional interactive** | `grader/grader.cpp` + `solution.cpp` | `[package].checker` (default `wcmp` or custom `checker.cpp`) |
| **Present** | **Present** | **Dual-process functional interactive** (`runs >= 2`: dual-process functional communication) | `grader/grader.cpp` + `solution.cpp` | `interactor.cpp` (optional two-stage `checker`), reusing dual-pipe proxy, `ILE` detection, and bidirectional transcript |

Both functional modes combine freely with `[[subtask]]` and `quitp` partial scoring.

### Linked Compilation, Header Isolation, and Strict Verification Gate

1. **Separate translation units and header isolation**:
   - The engine compiles the judge grader and solution as two separate translation units: `<cxx> <flags> -I <problem>/grader <grader_cpp> <solution_cpp> -o <bin>`.
   - Solution compilation passes **only** `-I <problem>/grader` — never the problem root or `testlib.h` — keeping judge components isolated from contestant code.
   - When the judge grader and solution specify different C++ standard suffixes, the engine negotiates `max(grader_std, solution_std)`.
2. **Caching and end-to-end integration**:
   - Level 1 compilation cache keys include the judge grader, all `grader/*.{h,hpp}` paths and contents, and the solution source. Modifying any header or grader immediately invalidates the cache and updates `package_hash`.
   - Bounded stress testing (`xcpc package stress`), ASan/UBSan checks (`--sanitize`), and external tester trial runs (`verify-external`) automatically link against `grader/grader.cpp` with `-I grader/`.
3. **Sample grader compile gate (`sample_grader_compile`)**:
   - When `grader/sample_grader.cpp` exists, it is **never** executed on test cases. Under strict verification (`--strict`), the engine links `grader/sample_grader.cpp` with the primary `std` solution using `-I <problem>/grader` (compile-only).
   - If a header signature changes without updating the sample grader, `sample_grader_compile` fails and blocks `verified`.
4. **Statement lint and external OJ export**:
   - `xcpc-lint` emits non-blocking warnings when a judge grader is present but `statement.md` lacks an implementation/interaction section (merged into a single warning if `interactor.cpp` is also present) or when `grader/` contains no `.h`/`.hpp` headers.
   - For **Hydro** export, the engine copies the judge grader and headers into `testdata/` (writing `user_extra_files` in `testdata/config.yaml` and wrapping `testdata/` headers with a guarded `#include "grader.cpp"` so standard Hydro single-file compilation links automatically), places unmodified headers and the optional sample grader into `additional_file/` for contestant download, and emits `hydro_functional_grader_compile_hint`. **DOMjudge** export does not block packaging and emits `domjudge_functional_grader_unsupported`.

## Multi-Run Communication Problems (`runs = N`)

For encoder/decoder problems or communication tasks requiring multiple independent invocations of the same executable, declare `runs` ($\ge 2$) in `problem.toml`:

```toml
[package]
runs = 2
```

You can also scaffold one directly:

```bash
xcpc package init encode-decode --interactive --runs 2
```

Multi-run passes chain sequentially: in interactive mode (`interactor.cpp` present), `<tout_path>` written by the interactor in run $k$ automatically becomes `<input_path>` for run $k+1$ with a fresh solution process spawned each run to prevent cross-run memory leaks; in non-interactive mode (no `interactor.cpp`), `stdout` from run $k$ is redirected into `stdin` of run $k+1$.

CPU time accumulates across all runs, with each run starting at a remaining budget of `time_limit_ms - total_cpu_ms`; once cumulative CPU time exceeds `time_limit_ms`, the engine immediately returns `TLE` and aborts subsequent runs. Memory limit is enforced independently per run while the report records peak RSS across all runs. Any run returning a non-`AC` verdict immediately aborts remaining runs and identifies the failing pass in diagnostics (e.g., `Run 2` of 2); when all runs pass, the overall `score_ratio` is the minimum across all runs.

!!! warning "External OJ Export Note"
    Neither DOMjudge nor Hydro natively supports Polygon-style multi-run communication (`runs >= 2`). Exporting such problems emits a structured warning; manual adaptation to the target OJ's rules is required.

## OI Subtasks and Partial Scoring

XCPC Workstation natively supports declarative subtask dependency DAGs, per-test `quitp` partial credit, `validator --group` constraint checks, and per-subtask solution score assertions.

### `[[subtask]]` Declarations and Dependency DAG

Declare subtasks with `[[subtask]]` in `problem.toml` and assign each non-sample `[[test]]` to a single subtask via `subtask = "<id>"`:

```toml
[[subtask]]
id = "1"
score = 20
scoring = "min"               # Bundled all-or-nothing scoring (default)

[[subtask]]
id = "2"
score = 30
depends = ["1"]               # Prerequisite: must pass subtask 1 first
scoring = "min"

[[subtask]]
id = "3"
score = 50
depends = ["2"]
scoring = "sum"               # Equal-share per-test scoring

[[test]]
gen = "gen_tree"
args = "--n 100 --seed {i}"
repeat = 3
subtask = "1"

[[test]]
gen = "gen_tree"
args = "--n 5000 --seed {i}"
repeat = 4
subtask = "2"

[[test]]
gen = "gen_tree"
args = "--n 100000 --seed {i}"
repeat = 5
subtask = "3"
```

Before running tests, the build engine statically validates the subtask graph (`subtasks` gate):

- Every subtask `id` must be non-empty and unique; all `depends` references must point to declared subtasks without forming cycles (enforced as a DAG).
- Every declared subtask must contain at least 1 test case (empty subtasks are rejected).
- When `[[subtask]]` is declared, every non-sample test case must belong to a valid subtask (single-assignment rule; test reuse is expressed via `depends`).
- If the sum of subtask scores is not `100`, a non-blocking warning is emitted.

### Scoring Policies and `quitp` Partial Scores

A checker or interactor can award per-test partial credit using `testlib.h`'s `quitp(ratio, ...)` (exit code `7`, stderr format `points <ratio> [message]`, with `ratio` clamped to $[0.0, 1.0]$; `ratio > 0` is recorded as `AC` with its ratio preserved, while `ratio == 0` is recorded as `WA`).

The two subtask scoring policies work as follows:

| Policy (`scoring`) | Semantics | Dependency Requirement | Subtask Score Formula |
| :--- | :--- | :--- | :--- |
| `min` (default) | Bundled | All tests in this subtask and all transitive dependencies must pass | $\text{score} \times \min(\text{ratio across self and transitive dependencies})$; `0` if any test is non-`AC` or `ratio == 0` |
| `sum` | Per-test average | All transitive dependencies must achieve full score (`AC` with `ratio == 1.0`) | $\frac{\text{score}}{k} \sum_{i=1}^{k} \text{ratio}_i$ ($k$ = tests in this subtask) if dependencies have full score; otherwise `0` |

### Subtask Constraint Validation via `validator --group`

When a test belongs to `subtask = "<id>"`, the engine automatically passes `--group <id>` to the validator (compatible with `testlib.h`'s `validator.group()`):

```cpp
#include "testlib.h"
#include <string>

int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    std::string grp = validator.group();
    int max_n = (grp == "1") ? 100 : (grp == "2" ? 5000 : 100000);
    int n = inf.readInt(1, max_n, "n");
    inf.readEoln();
    inf.readEof();
}
```

### Solution Score and Per-Subtask Assertions

For OI problems, in addition to overall `expect`, each solution can declare an expected total score (exact value or closed range `[min, max]`) and per-subtask verdict expectations:

```toml
[solutions.std]
main = true                    # Main solution must achieve full score on all subtasks

[solutions.brute_n2]
score = 50                     # Exact total score assertion
subtasks = { "1" = "AC", "2" = "AC", "3" = "TLE" }

[solutions.greedy_partial]
score = [20, 40]               # Closed-interval total score assertion
subtasks = { "1" = "AC", "2" = ["WA", "TLE"] }
```

!!! tip "Default `expect` Behavior with Subtask Assertions"
    For non-main solutions, whenever `score` or `subtasks` is configured and `expect` is omitted, the engine automatically defaults the overall `expect` to `"ANY"` so partial-score solutions do not conflict with an implicit `"AC"` expectation.
