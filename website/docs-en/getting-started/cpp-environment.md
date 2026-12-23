# C++ & Editor Environment

If you use XCPC Workstation for daily practice (the floating practice window, `xcpc run`, and `xcpc stress`), snippet verification, or problem authoring, follow this guide once to set up your C++ compiler, precompiled header cache, external editor configs, and Competitive Companion browser capture.

Both **Settings → Toolchain & Environment** in the desktop app and the `xcpc env` CLI commands share the same detection and configuration logic. `xcpc env` works globally without requiring a workspace; when run inside a workspace, it automatically includes your `snippets/` directory.

---

## 1. Install & Detect a C++ Compiler

Install a modern C++ compiler with `<bits/stdc++.h>`, then verify detection from the desktop app or `xcpc env doctor`.

### Recommended Compilers

=== "Windows"

    Install modern GNU `g++` via **MSYS2 (UCRT64)** or **WinLibs MinGW-w64** (includes `<bits/stdc++.h>` and `gdb`):

    ```powershell
    # After installing MSYS2, run inside the MSYS2 UCRT64 shell:
    pacman -S --needed mingw-w64-ucrt-x86_64-gcc mingw-w64-ucrt-x86_64-gdb
    ```

    Add `C:\msys64\ucrt64\bin` to your user `PATH`, or point directly to `g++.exe` in **Settings → Toolchain & Environment**.

=== "macOS (Apple Silicon)"

    Apple Clang does not ship `<bits/stdc++.h>`. Install GNU GCC via Homebrew:

    ```bash
    brew install gcc
    ```

    XCPC Workstation automatically discovers versioned `g++-*` binaries in `/opt/homebrew/bin` (such as `g++-14`) and prefers them over Apple Clang.

=== "Linux"

    === "Debian / Ubuntu"

        ```bash
        sudo apt install g++ gdb clangd
        ```

    === "Arch Linux"

        ```bash
        sudo pacman -S gcc gdb clang
        ```

    === "Fedora"

        ```bash
        sudo dnf install gcc-c++ gdb clang-tools-extra
        ```

### Run Environment Diagnostics

Open **Settings → Toolchain & Environment** in the desktop app, or run:

```bash
xcpc env doctor
```

Diagnostics check the following items and provide platform-specific install commands or in-place quick fixes:

- Local C++ compiler path, version, and `c++17` / `c++20` / `c++23` standard support
- `<bits/stdc++.h>` availability and `bits/stdc++.h.gch` precompiled header readiness
- ASan / UBSan sanitizer support and stack size limits
- `gdb` debugger and `clangd` language server
- VS Code / `clangd` config status in the target directory
- Competitive Companion local receiver port (default `10043`)

Useful flags:

```bash
# Specify target directory, compiler path, or C++ standard (default c++20)
xcpc env doctor --dir ~/XCPC --std c++20
xcpc env doctor --compiler /opt/homebrew/bin/g++-14
```

!!! tip "Compiler Resolution Order"
    CLI `--compiler` flag > path configured in **Settings → Toolchain & Environment** > `XCPC_CXX` environment variable > automatic detection (prefers Homebrew `g++-*` on macOS).

---

## 2. Build the `bits/stdc++.h.gch` Precompiled Header (PCH)

Competitive programming solutions typically begin with `#include <bits/stdc++.h>`. Precompiling this header once significantly speeds up every local compile during sample runs and stress testing.

Click **Build PCH** in **Settings → Toolchain & Environment**, or run:

```bash
# Build the C++20 precompiled header for the active compiler (includes -DLOCAL)
xcpc env pch build

# Optionally build the ASan/UBSan variant as well
xcpc env pch build --sanitize

# Inspect readiness, fingerprints, and cache disk usage
xcpc env pch status

# Clean all cached entries (or remove a single fingerprint)
xcpc env pch clean --all
xcpc env pch clean --fingerprint <16-char-fingerprint>
```

- Cache entries are isolated by a fingerprint of compiler path, C++ standard, and flags, so switching compilers or toggling `--sanitize` never collides.
- The floating practice window, `xcpc run`, and `xcpc stress` use a ready PCH automatically (pass `--no-pch` in the CLI to bypass it).

---

## 3. Generate VS Code / Cursor & `clangd` Configs

To give your external editor accurate `-DLOCAL`, C++ standard, and `-I <workspace>/snippets` include paths (so `#include "snippets.h"` and individual snippet headers get full completion and jump-to-definition without red squiggles), click **Setup Editor** in **Settings → Toolchain & Environment** or run:

```bash
# Generate or losslessly update both VS Code (Cursor) and clangd configs (default c++20)
xcpc env setup

# Target a single editor ecosystem, directory, or C++ standard
xcpc env setup --editor vscode --std c++20
xcpc env setup --editor clangd --dir ~/XCPC
```

Generated files (re-running merges losslessly and preserves unrelated keys and sections):

| Target Ecosystem | Files Created / Updated | Key Injected Settings |
| :--- | :--- | :--- |
| **VS Code / Cursor** | `.vscode/c_cpp_properties.json`<br/>`.vscode/tasks.json`<br/>`.vscode/launch.json`<br/>`.vscode/settings.json`<br/>`.vscode/extensions.json` | Compiler path, `-std=c++20`, `-DLOCAL`, `-I <workspace>/snippets`, build and debug tasks |
| **`clangd`** | `.clangd`<br/>`compile_flags.txt` | Language standard, `-DLOCAL`, `-I <workspace>/snippets`, and compiler query flags |

!!! note "Using `#include \"snippets.h\"`"
    Write `#include "snippets.h"` during local practice to access all your workspace snippets. When you click **Copy** in the floating practice window or run `xcpc run --bundle --copy`, XCPC Workstation automatically detects which snippets your solution uses and expands only those into a clean single-file C++ submission. See [Algorithm Snippets & Bundler](../templates-trd/snippets.md).

---

## 4. Set Up Competitive Companion Browser Capture

XCPC Workstation includes a built-in listener compatible with **Competitive Companion**, letting you pull problems and sample tests from your browser straight into your local practice queue.

1. **Install the browser extension**: Install [Competitive Companion](https://github.com/jmerle/competitive-companion) from the Chrome Web Store or Firefox Add-ons.
2. **Verify the listening port**:
   - The desktop app listens on `127.0.0.1:10043` by default (view or add custom ports under **Settings → Practice**).
   - Open Competitive Companion's extension settings and ensure `10043` is listed under **Custom ports**.
3. **Capture a problem or contest**:
   - On any supported OJ problem or contest page (Codeforces, AtCoder, Luogu, NowCoder, QOJ, etc.), click the Competitive Companion `+` icon.
   - XCPC Workstation automatically creates the local problem directory (`meta.toml`, `main.cpp`, and `samples/*.in|*.ans`), adds it to **Training → Practice**, and optionally opens the file in your editor alongside the floating practice window.

For terminal-only workflows, run the headless listener directly:

```bash
# Listen continuously on port 10043 (add --once to exit after receiving one problem)
xcpc practice listen
xcpc practice listen --port 10043 --once
```

---

## Next Steps

- [Quickstart](./quickstart.md): Walk through problem capture, floating-window testing, local VP, and notes review.
- [Practice Queue & Floating Window](../training/practice-workbench.md): Learn about directory layout, compact capsule shortcuts, custom tests, and 3-file stress testing.
- [FAQ & Troubleshooting](../reference/faq.md): Quick fixes for OJ web sign-in, Competitive Companion issues, and `snippets.h` completion.
