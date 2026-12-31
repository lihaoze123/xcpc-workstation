# Download & Installation

Download your platform package from [GitHub Releases](https://github.com/lihaoze123/xcpc-workstation/releases). The desktop app and the `xcpc` CLI are distributed separately. The built-in assistant works without the CLI.

## Platforms & Packages

| Platform | Recommended Artifact | Notes |
| :--- | :--- | :--- |
| **macOS (Apple Silicon / aarch64)** | `xcpc-workstation-*-macos-aarch64.dmg` | Drag to `/Applications`. Supports in-app updates. |
| **macOS (Apple Silicon / aarch64)** | `xcpc-workstation-*-macos-aarch64.tar.gz` | Portable `.app` archive used for in-app auto-updates or manual extraction. |
| **Windows (x86_64)** | `xcpc-workstation-*-windows-x86_64-setup.exe` | Per-user installer with in-app updates. No administrator privileges required. |
| **Windows (x86_64)** | `xcpc-workstation-*-windows-x86_64.zip` | Portable desktop app. Extract to a writable directory. |
| **Debian / Ubuntu (amd64)** | `xcpc-workstation_*_amd64.deb` | Installs the desktop app with GTK4 and WebKitGTK 6.0 dependencies plus `/etc/apparmor.d/xcpc-workstation`. |
| **Arch Linux (x86_64)** | `xcpc-workstation-*-x86_64.pkg.tar.zst` | Installs the desktop app and runtime dependencies via `pacman`. |
| **Linux Generic (x86_64)** | `xcpc-workstation-*-linux-x86_64.AppImage` / `.tar.gz` | Make the AppImage executable and run directly; `.tar.gz` runs after extraction and supports in-app auto-updates. |
| **CLI / MCP Only** | `xcpc-cli-*-{macos-aarch64,linux-x86_64,windows-x86_64}.{tar.gz,zip}` | Contains only the headless `xcpc` binary with no GUI library dependencies; ideal for servers, CI, and MCP clients. |

---

## Platform Installation Steps

=== "macOS (Apple Silicon)"

    **Option 1: `.dmg` Disk Image (Recommended)**

    1. Download and open `xcpc-workstation-<version>-macos-aarch64.dmg`.
    2. Drag `XCPC Workstation.app` into the `Applications` folder.

    **Option 2: Portable `.tar.gz` Archive**

    ```bash
    tar -xzf xcpc-workstation-*-macos-aarch64.tar.gz -C /Applications
    ```

    !!! note "First-Launch Gatekeeper Notice"
        Unnotarized builds are ad-hoc signed. When downloaded via a browser, macOS attaches a quarantine attribute that may display `"XCPC Workstation.app" is damaged and can't be opened`. After copying the app to `/Applications`, clear the quarantine flag once:

        ```bash
        xattr -cr "/Applications/XCPC Workstation.app"
        ```

=== "Windows"

    **Option 1: Per-User Installer (Recommended)**

    1. Download and run `xcpc-workstation-<version>-windows-x86_64-setup.exe`.
    2. The installer defaults to a per-user installation (no UAC elevation required) so in-app auto-updates work smoothly.

    **Option 2: Portable ZIP Archive**

    1. Download `xcpc-workstation-<version>-windows-x86_64.zip` and extract it to any writable directory.
    2. Launch `XCPC Workstation.exe`.

=== "Debian / Ubuntu"

    Download `xcpc-workstation_<version>_amd64.deb` and install with `apt` (automatically resolves and installs missing `libgtk-4-1` and `libwebkitgtk-6.0-4` dependencies):

    ```bash
    sudo apt install ./xcpc-workstation_*_amd64.deb
    ```

    After installation:

    - Application files are located in `/opt/xcpc-workstation/`
    - Launch the desktop app with `/usr/bin/xcpc-workstation`
    - A desktop entry is registered in the application menu
    - `/etc/apparmor.d/xcpc-workstation` is installed and loaded so the WebView sandbox works on Ubuntu 24.04+

=== "Arch Linux"

    Download `xcpc-workstation-<pkgver>-1-x86_64.pkg.tar.zst` and install with `pacman`:

    ```bash
    sudo pacman -U ./xcpc-workstation-*-x86_64.pkg.tar.zst
    ```

    Launch the desktop app from the application menu.

=== "Linux AppImage / .tar.gz"

    **AppImage:**

    ```bash
    chmod +x xcpc-workstation-*-linux-x86_64.AppImage
    ./xcpc-workstation-*-linux-x86_64.AppImage
    ```

    **Archive (`.tar.gz`):**

    ```bash
    tar -xzf xcpc-workstation-*-linux-x86_64.tar.gz
    cd "XCPC Workstation"
    ./XCPCWorkstation
    ```

    !!! warning "Linux Runtime Dependencies"
        The desktop app relies on native **GTK4** and **WebKitGTK 6.0**. `.deb` and `.pkg.tar.zst` packages install these automatically via your package manager. When using AppImage or `.tar.gz`, make sure the runtime libraries are installed:

        - **Debian / Ubuntu**: `sudo apt install libgtk-4-1 libwebkitgtk-6.0-4`
        - **Arch Linux**: `sudo pacman -S gtk4 webkitgtk-6.0`
        - **Fedora**: `sudo dnf install gtk4 webkitgtk6.0`

    On Ubuntu 24.04+, AppArmor restricts unprivileged user namespaces by default, which blocks the WebKitGTK WebView sandbox for AppImage and `.tar.gz` builds and affects WebView plugin tools and OJ web sign-in. Install the official `.deb` package so `/etc/apparmor.d/xcpc-workstation` is configured automatically, or use manual Cookie sign-in for OJ accounts.

=== "CLI / MCP"

    Open **Settings → Toolchain & Environment → Command Line and MCP** and select **Install xcpc**. The app downloads the matching release, verifies its SHA-256 checksum and installs it in `cli/` under the user data directory. After a desktop upgrade, select **Update xcpc** in the same section. If there is no app-managed copy, the app checks `PATH` for a manual installation. You manage updates for that copy.

    Select **Copy path** to get the absolute executable path. The app leaves `PATH` unchanged. To run `xcpc` by name, add its directory to your Windows user `Path` or put `export PATH="/path/to/cli:$PATH"` in your Linux or macOS shell profile, using the actual directory. Restart the terminal and run `xcpc --version`.

    For servers and CI, download the `xcpc-cli-*` archive directly. Use ZIP on Windows and tar.gz on Linux and macOS. The Linux example assumes `$HOME/.local/bin` is on `PATH`.

    ```bash
    tar -xzf xcpc-cli-*-linux-x86_64.tar.gz
    install -Dm755 xcpc ~/.local/bin/xcpc
    xcpc --version
    ```

## In-App Auto-Update

The desktop client checks for updates quietly in the background after launch (at most once every 12 hours, prompting only when a newer version is available), and you can also trigger a check manually under **Settings → About**.

Under **Settings → About**, **Update Channel** switches between three channels and defaults to **Stable** when unset:

- **Stable**: Official releases (`vX.Y.Z`) only.
- **Preview**: Latest prereleases (`rc`, `beta`) and newer official releases; may be unstable.
- **Nightly**: Daily automated builds from `main` with the latest changes; may be unstable.

Switching channels does not downgrade automatically. If your installed version is newer than the selected channel, the app stays on its current version until that channel publishes a higher version.

- **In-place auto-update supported**: macOS `.app` (installed from `.dmg` into `/Applications` or extracted from `.tar.gz`), Windows per-user installer (`setup.exe`), Windows portable `.zip` (extracted to a user-writable directory), and Linux `.tar.gz` (extracted to a user-writable directory).
- **System packages & read-only bundles**: Debian / Ubuntu `.deb` and Arch Linux `.pkg.tar.zst` install under `/opt/xcpc-workstation/`; upgrade by downloading the new package and installing via `apt` or `pacman`. Linux `AppImage` runs from a read-only mount; replace it with the new release from [GitHub Releases](https://github.com/lihaoze123/xcpc-workstation/releases).
- **Development builds**: Builds run from source have automatic updates disabled by default.

## Optional Environment Dependencies

- **C++ Compiler (for local practice judging, snippet verification, and problem authoring)**: If you plan to use [Practice Queue & Floating Window](../training/practice-workbench.md), [Three-Source Verification](../templates-trd/verification.md), or [Problem Authoring & Packages](../problem-build/index.md), ensure `g++` or `clang++` is installed locally (configurable via the `XCPC_CXX` environment variable or **Settings → Toolchain & Environment** in the desktop app). On macOS, installing GNU GCC via `brew install gcc` is recommended for full `<bits/stdc++.h>` support; the desktop app automatically discovers versioned `g++-*` binaries in `/opt/homebrew/bin` and prefers them over Apple Clang. Pure statement authoring and PDF publishing do not require a C++ compiler.
- **CJK Fonts**: Release packages bundle Latin Modern and JetBrains Mono, and Chinese text automatically falls back to system fonts. To match the Founder font typography of the `olymp.sty` reference template, see [Font Configuration](../publishing/fonts.md).

## Next: C++ & Editor Environment Setup

After installing, continue to [C++ & Editor Environment](./cpp-environment.md) to finish local setup via **Settings → Toolchain & Environment** or the `xcpc env` CLI:

- Run `xcpc env doctor` to inspect your C++ compiler, `<bits/stdc++.h>`, precompiled header cache, ASan/UBSan, `gdb`/`clangd`, and Competitive Companion port;
- Run `xcpc env pch build` to cache `bits/stdc++.h.gch` for faster local compilation;
- Run `xcpc env setup` to generate or losslessly update VS Code / Cursor and `clangd` configs (automatically adding `-I snippets` and `-DLOCAL`), and configure browser problem capture.
