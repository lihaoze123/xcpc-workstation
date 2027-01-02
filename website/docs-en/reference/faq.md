---
title: FAQ & Troubleshooting
---

# FAQ & Troubleshooting

This page starts with the five most common competitor troubleshooting topics (domestic OJ login, Competitive Companion reception, marketplace mirrors, VS Code `snippets.h` & `PATH`, and built-in AI proxy), followed by installation, fonts, Problem Authoring, and plugin sandbox fixes. Before filing an issue, copy your environment summary from **Settings → About → Copy Diagnostics**.

---

## 1. Domestic OJ Built-in Web Login Failed or Session Expired

If syncing Luogu, NowCoder, or QOJ under **Settings → Accounts** fails with an unauthenticated error, expired cookie, or empty submission history, check the following in order:

1. **Install the OJ extension first**: Codeforces and AtCoder are built in; Luogu (`luogu`), NowCoder (`nowcoder`), and QOJ (`qoj`) must be installed and trusted under **Settings → Extensions** (or via the one-click Recommended Pack).
2. **Use Built-in Web Login**: Click **Web Login** next to the platform in **Settings → Accounts**, complete sign-in in the embedded login window, and close it. Session credentials are extracted automatically and stored in your OS keychain without manual cookie copying. On Ubuntu 24.04+ with AppImage or `.tar.gz`, if AppArmor blocks the WebView sandbox, the app prompts you and opens the manual Cookie input fields; install the official `.deb` package to restore embedded Web Login.
3. **Re-authenticate on expiry**: If the platform invalidates your session, click **Web Login** again to refresh it. Previously synced submissions in `<dataDir>/oj_sync.db` are preserved.

---

## 2. Competitive Companion Fails to Send Problems

If clicking the Competitive Companion browser extension icon does nothing in the desktop app and creates no practice directory, verify these three items:

1. **Enable the receiver**: The desktop Competitive Companion receiver is off by default. Turn on **Competitive Companion Receiver** under **Settings → Practice** and verify the listening port (default `10043`, bound strictly to `127.0.0.1`).
2. **Check for port conflicts**: Running VS Code's Competitive Programming Helper (CPH) or another listener at the same time may occupy port `10043` (or `27121` / `10045`). Add a free port (e.g. `10044`) in **Settings → Practice** and add the same port under `Custom ports` in the browser extension settings.
3. **Check workspace or root directory**: If no workspace is open and `root_dir` is unset in `<dataDir>/practice.toml`, open a workspace or configure an external practice root under **Settings → Practice**.

---

## 3. Extension Marketplace Fails to Load or Downloads Very Slowly

If opening **Settings → Extensions** or installing the Recommended Pack hangs, times out, or fails to download archives, the cause is usually slow access to GitHub Releases. Switch to a mirror:

1. Open **Settings → Extensions** and enable **Prefer Mirror** under **Official Plugin Repository Mirror** (built-in default: `https://ghfast.top/`, with automatic fallback to GitHub on error).
2. If the default proxy is unreliable on your network, enter any working GitHub proxy prefix and save; click **Reset** anytime to restore the default.
3. For CLI usage, set `XCPC_OFFICIAL_PLUGIN_REPO_MIRROR`. See [Extensions & Competitor Toolbox](./extensions-and-tools.md).

---

## 4. VS Code Cannot Resolve `snippets.h`, or Terminal Cannot Find `xcpc`

If `#include "snippets.h"` shows red squiggles or no IntelliSense completions in VS Code, or running `xcpc env`, `xcpc run`, or `xcpc bundle` reports `command not found` / not recognized:

1. **Generate editor configuration**: Run the following in your workspace root, or click **Regenerate Config** under **Settings → Practice → External Editor & Config**:
   ```bash
   xcpc env setup
   ```
   This detects your C++ compiler and writes `compile_flags.txt` (for `clangd`) plus `.vscode/c_cpp_properties.json` with `-I <workspace>/snippets` and `-DLOCAL` (to precompile `<bits/stdc++.h>`, also run `xcpc env pch build`). Reload VS Code (**Reload Window**) or restart `clangd` afterward. See [C++ & Editor Environment](../getting-started/cpp-environment.md).
2. **Install `xcpc` and add it to `PATH`**: Install `xcpc` under **Settings → Toolchain & Environment → Command Line and MCP** or [download the standalone CLI](../getting-started/installation.md). Select **Copy path** to get the absolute executable path; the app leaves `PATH` unchanged, so add its directory to your Windows user `Path` or put `export PATH="/path/to/cli:$PATH"` in your Linux or macOS shell profile (using the actual directory). Restart the terminal and run `xcpc --version`.

---

## 5. Built-in AI Connection Failure, Timeout, or Proxy Setup

If sending a message in the right-side AI companion panel fails with a connection error, timeout, HTTP 401, or model-not-found error:

1. **Verify provider settings**: Check the Base URL (usually ends with `/v1`, e.g. `https://api.openai.com/v1`), API Key, and Model ID in **Settings → AI**, then test connectivity.
2. **Configure a network proxy**: By default, the built-in AI respects `HTTPS_PROXY`, `HTTP_PROXY`, and `ALL_PROXY`. To set an explicit HTTP, HTTPS, or SOCKS5 proxy, add a top-level `proxy` field in `<dataDir>/ai/ai.toml`:
   ```toml
   proxy = "http://127.0.0.1:7890"
   ```
3. **Environment-variable API keys**: On headless Linux systems without a keyring daemon, set `api_key_env = "OPENAI_API_KEY"` on the provider in `ai.toml` and supply the key via environment variable.
4. **Disable AI completely**: Toggle off the master switch in **Settings → AI** to hide all AI entry points.

---

## 6. Linux Launch Error or WebView Sandbox Unavailable

If launching the desktop app on Linux fails with missing `libgtk-4.so.1` or `libwebkitgtk-6.0.so.4`, install the native GTK4 and WebKitGTK 6.0 runtime packages for your distribution:

- **Debian / Ubuntu**:
  ```bash
  sudo apt install libgtk-4-1 libwebkitgtk-6.0-4
  ```
- **Arch Linux**:
  ```bash
  sudo pacman -S gtk4 webkitgtk-6.0
  ```
- **Fedora**:
  ```bash
  sudo dnf install gtk4 webkitgtk6.0
  ```

Official `.deb` and Arch `.pkg.tar.zst` packages declare these dependencies automatically.

If the desktop app launches normally but WebView plugin tools or OJ Web Login report that the built-in browser sandbox is unavailable, Ubuntu 24.04+ AppArmor rules are blocking unprivileged user namespaces for AppImage or `.tar.gz` builds. Install the official `.deb` package so `/etc/apparmor.d/xcpc-workstation` is installed and loaded automatically, or use manual Cookie sign-in for OJ accounts.

---

## 7. Chinese Statement Fonts Not Applied or Showing Missing-Glyph Boxes

If compiling or previewing Chinese statements shows missing glyphs (tofu boxes) or falls back to an unexpected typeface instead of FounderType, Noto Serif CJK, or system serif fonts:

1. **Inspect fonts visible to the engine**: Run the following command to list the font families currently loaded by the typesetting engine:
   ```bash
   xcpc fonts
   # Include operating system fonts in the scan
   xcpc --system-fonts fonts
   ```
2. **Understand font loading priority**: Release builds embed Latin Modern (body, math, and inline monospace) and JetBrains Mono (code blocks), but **do not embed CJK fonts**. At runtime, the engine loads directories from `XCPC_FONT_DIRS` first; when unset, it scans a `fonts/` directory next to the executable and falls back to installed system fonts (on Windows, core CJK fonts load on demand to keep memory low and expand to a full system scan if a template references another installed font).
3. **Install or supply CJK fonts**: Install Noto Serif/Sans CJK on your system (e.g. `fonts-noto-cjk` on Ubuntu/Debian or `noto-fonts-cjk` on Arch), or place `.ttf`/`.otf` CJK fonts into a `fonts/` directory next to the executable. To specify custom font directories explicitly, set `XCPC_FONT_DIRS=/path/to/fonts1:/path/to/fonts2` (use `;` on Windows). See [Font Configuration](../publishing/fonts.md) for full details.

---

## 8. C++ Compiler Not Found During Problem Authoring or Snippet Verification

Running `xcpc package build`, `xcpc snippet verify`, or clicking **Verify** in the desktop app reports:

```text
no C++ compiler found (install g++ or clang++, or set XCPC_CXX)
```

Core locates a C++ compiler in the following priority order:

1. An explicit absolute compiler path configured under **Settings → Toolchain & Environment** in the desktop app;
2. The `XCPC_CXX` environment variable;
3. `g++` (`g++.exe` on Windows) on `PATH`, followed by `clang++` (`clang++.exe`).

Run `xcpc env doctor` in the terminal or open **Settings → Toolchain & Environment** in the desktop app for structured diagnostics covering the compiler, `<bits/stdc++.h>`, precompiled header cache, debugger, and editor configurations, along with platform-specific install commands.

On Linux, install `g++` via your package manager (`sudo apt install g++` on Ubuntu / Debian, `sudo pacman -S gcc` on Arch Linux, or `sudo dnf install gcc-c++` on Fedora). On Windows, install [MSYS2](https://www.msys2.org/), run `pacman -S mingw-w64-ucrt-x86_64-gcc` inside the UCRT64 terminal, and either add `C:\msys64\ucrt64\bin` to `PATH` or select `g++.exe` directly in **Settings → Toolchain & Environment**.

---

## 9. Library Checker Verification Timeout or Offline Usage

If verifying an Algorithm Snippet with a `kind = "library_checker"` source times out or fails while fetching test data from `yosupo06/library-checker-problems`, note that previously fetched problem data is cached locally and does not require network access again. For first-time fetches or fully offline environments, configure **Library Checker Source** under **Settings → Extensions**:

1. **Mirror Prefix (`mirror_url`)**: Provide a GitHub Raw mirror prefix (for example, `https://ghproxy.net/https://raw.githubusercontent.com`) instead of connecting directly to `raw.githubusercontent.com`.
2. **Local Clone Directory (`local_repo_path`)**: Clone `yosupo06/library-checker-problems` to local disk and point to its absolute path for completely offline verification.

> Note: To prevent Typst from fetching external `@preview` packages when typesetting offline, set `XCPC_OFFLINE=1` (common packages `cetz`, `pinit`, `mannot`, `oxifmt`, and `tiptoe` are bundled with offline fallbacks).

---

## 10. How Do I Reopen a Finalized Contest or Team Reference Document (TRD)?

By design, **finalized (`frozen = true`) contests and Team Reference Document (TRD) handbooks are strictly read-only**, and **unfreezing is only available through the desktop GUI and `xcpc` CLI (with explicit confirmation)—never through MCP tools**, preventing AI agents from accidentally altering finalized deliverables.

In the desktop app, open the finalized contest or Team Reference Document (TRD), click **Reopen** in the top-right bar or Properties panel, review the diff between the snapshot and the current library, and confirm (this removes `snapshot/` and restores live references). From the terminal:

```bash
# Contest: interactive confirmation (shows diff between snapshot and problem library)
xcpc contest unfreeze <contest-id>
# Contest: non-interactive confirmation for scripts
xcpc contest unfreeze <contest-id> --yes

# Team Reference Document: interactive confirmation (shows diff between snapshot and snippet library)
xcpc trd unfreeze <trd-id>
# Team Reference Document: non-interactive confirmation for scripts
xcpc trd unfreeze <trd-id> --yes
```

> If the item is **Archived** (`archived = true`) rather than finalized, unarchive it first from the sidebar's Archived section or via `xcpc contest unarchive <id>`.

---

## 11. Plugin Errors: `PLUGIN_UNTRUSTED` / `TIMEOUT` / `SYMLINK_ESCAPE`

These three errors are the most common plugin sandbox blocks and how to resolve them.

### `PLUGIN_UNTRUSTED`

An external plugin declares sensitive permissions (`[permissions].domains`, `[[credentials]]`, or `workspace_read = true`) and is waiting for approval (`pending_trust = true`), or an upgrade expanded its permissions or switched repository origin, automatically resetting trust. Review its permissions and approve it under **Settings → Extensions**, or run:

```bash
xcpc plugin trust <plugin-id>
```

### `TIMEOUT` or `MEMORY_LIMIT`

A single plugin invocation in the QuickJS sandbox exceeded its execution time limit (`TIMEOUT`) or the 64 MiB memory cap (`MEMORY_LIMIT`). Check for infinite loops, oversized allocations, or unpaginated heavy computation; reproduce and debug locally with `xcpc plugin test <dir>`.

### `SYMLINK_ESCAPE`

A development plugin directory linked via `xcpc plugin link <dir>` contains a symlink pointing outside the plugin root directory and was blocked by the path sandbox. Remove external symlinks from the plugin directory, or bundle all dependencies into a self-contained `dist/` directory using `@xcpc-workstation/plugin-sdk/vite` and link `dist/` instead. See [Security Boundaries & Trust Gate](../plugins/security.md).
