# 下载与安装

前往 [GitHub Releases](https://github.com/lihaoze123/xcpc-workstation/releases) 下载对应平台的安装包。桌面端与 `xcpc` 命令行工具分开发布。内置 AI 助手无需安装 CLI。

## 平台与安装包总览

| 平台 | 推荐产物 | 说明 |
| :--- | :--- | :--- |
| **macOS (Apple Silicon / aarch64)** | `xcpc-workstation-*-macos-aarch64.dmg` | 拖入 `/Applications`，支持应用内自动更新。 |
| **macOS (Apple Silicon / aarch64)** | `xcpc-workstation-*-macos-aarch64.tar.gz` | 便携 `.app` 压缩包，供应用内自动更新与自定义目录解压使用。 |
| **Windows (x86_64)** | `xcpc-workstation-*-windows-x86_64-setup.exe` | 每用户安装，无需管理员权限，支持应用内自动更新。 |
| **Windows (x86_64)** | `xcpc-workstation-*-windows-x86_64.zip` | 便携包，解压到可写目录即可启动桌面端。 |
| **Debian / Ubuntu (amd64)** | `xcpc-workstation_*_amd64.deb` | 安装桌面端、声明 GTK4 和 WebKitGTK 6.0 依赖，并安装 `/etc/apparmor.d/xcpc-workstation` 配置。 |
| **Arch Linux (x86_64)** | `xcpc-workstation-*-x86_64.pkg.tar.zst` | 通过 `pacman` 安装桌面端和运行时依赖。 |
| **Linux 通用 (x86_64)** | `xcpc-workstation-*-linux-x86_64.AppImage` / `.tar.gz` | AppImage 赋予执行权限即可运行；`.tar.gz` 解压后运行，支持应用内自动更新。 |
| **纯 CLI / MCP** | `xcpc-cli-*-{macos-aarch64,linux-x86_64,windows-x86_64}.{tar.gz,zip}` | 仅包含无头 `xcpc` 二进制，无需图形库依赖，适合服务器、CI 与 MCP 客户端。 |

---

## 分平台安装步骤

=== "macOS (Apple Silicon)"

    **方式一：`.dmg` 安装镜像（推荐）**

    1. 下载 `xcpc-workstation-<version>-macos-aarch64.dmg` 并双击挂载。
    2. 将 `XCPC Workstation.app` 拖入 `Applications` 文件夹。

    **方式二：`.tar.gz` 便携包**

    ```bash
    tar -xzf xcpc-workstation-*-macos-aarch64.tar.gz -C /Applications
    ```

    !!! note "首次启动 Gatekeeper 提示"
        当前未经过 Apple 公证的构建使用 ad-hoc 签名，从浏览器下载后 macOS 会附加隔离属性，双击可能提示「已损坏，无法打开」。拖入 `/Applications` 后在终端执行一次以下命令移除隔离属性即可正常打开：

        ```bash
        xattr -cr "/Applications/XCPC Workstation.app"
        ```

=== "Windows"

    **方式一：每用户安装器（推荐）**

    1. 下载 `xcpc-workstation-<version>-windows-x86_64-setup.exe` 并运行。
    2. 安装器默认采用每用户安装（无需 UAC 管理员提权），以便后续使用应用内自动更新。

    **方式二：绿色便携包**

    1. 下载 `xcpc-workstation-<version>-windows-x86_64.zip` 并解压到任意可写目录。
    2. 双击 `XCPC Workstation.exe` 启动桌面端。

=== "Debian / Ubuntu"

    下载 `xcpc-workstation_<version>_amd64.deb` 后使用 `apt` 安装（自动解析并安装缺失的 `libgtk-4-1` 与 `libwebkitgtk-6.0-4` 依赖）：

    ```bash
    sudo apt install ./xcpc-workstation_*_amd64.deb
    ```

    安装完成后：

    - 程序文件位于 `/opt/xcpc-workstation/`
    - 桌面端启动命令为 `/usr/bin/xcpc-workstation`
    - 桌面快捷方式已自动注册到应用菜单
    - 自动安装并加载 `/etc/apparmor.d/xcpc-workstation`，允许 Ubuntu 24.04 及以上版本正常启用 WebView 沙箱

=== "Arch Linux"

    下载 `xcpc-workstation-<pkgver>-1-x86_64.pkg.tar.zst` 后使用 `pacman` 安装：

    ```bash
    sudo pacman -U ./xcpc-workstation-*-x86_64.pkg.tar.zst
    ```

    安装后可从应用菜单启动桌面端。

=== "Linux AppImage / .tar.gz"

    **AppImage：**

    ```bash
    chmod +x xcpc-workstation-*-linux-x86_64.AppImage
    ./xcpc-workstation-*-linux-x86_64.AppImage
    ```

    **压缩包（`.tar.gz`）：**

    ```bash
    tar -xzf xcpc-workstation-*-linux-x86_64.tar.gz
    cd "XCPC Workstation"
    ./XCPCWorkstation
    ```

    !!! warning "Linux 运行时依赖"
        桌面端基于原生 **GTK4** 与 **WebKitGTK 6.0**。`.deb` 与 `.pkg.tar.zst` 会由包管理器自动安装依赖；使用 AppImage 或 `.tar.gz` 时，请确保系统已安装对应运行库：

        - **Debian / Ubuntu**：`sudo apt install libgtk-4-1 libwebkitgtk-6.0-4`
        - **Arch Linux**：`sudo pacman -S gtk4 webkitgtk-6.0`
        - **Fedora**：`sudo dnf install gtk4 webkitgtk6.0`

    在 Ubuntu 24.04 及以上版本中，系统默认限制非特权用户命名空间，AppImage 与 `.tar.gz` 便携版启动内置浏览器沙箱时会受限，导致 WebView 插件工具与 OJ 网页登录不可用。建议改用官方 `.deb` 安装包以自动安装 `/etc/apparmor.d/xcpc-workstation`；若只需同步 OJ 账号，也可在网页登录受限时改用手动填写 Cookie。

=== "CLI / MCP"

    打开 **「设置 → 工具链与环境 → 命令行与 MCP」**，选择 **安装 xcpc**。应用会下载与桌面端同版本的官方 CLI，校验 SHA-256 后安装到用户数据目录下的 `cli/`。桌面端升级后，可在同一位置选择 **更新 xcpc**。如果没有应用管理的副本，但在 `PATH` 中找到了手动安装的 CLI，应用直接使用该文件，更新由你自行管理。

    选择 **复制路径** 可获得可执行文件的绝对路径。应用不会修改 `PATH`。如需在终端直接运行 `xcpc`，请将文件所在目录加入 Windows 用户环境变量 `Path`，或在 Linux / macOS 的 shell 配置中添加 `export PATH="/path/to/cli:$PATH"`（替换为实际目录）。重启终端并运行 `xcpc --version` 验证。

    在服务器或 CI 中，直接下载 `xcpc-cli-*` 独立压缩包。Windows 使用 ZIP，Linux 和 macOS 使用 tar.gz。以 Linux 为例，确保 `$HOME/.local/bin` 已在 `PATH` 中。

    ```bash
    tar -xzf xcpc-cli-*-linux-x86_64.tar.gz
    install -Dm755 xcpc ~/.local/bin/xcpc
    xcpc --version
    ```

## 应用内自动更新

桌面端启动后会在后台静默检查更新（默认每 12 小时至多检查一次，发现新版本时才提示），也可随时在 **「设置 → 关于」** 中手动点击 **「立即检查」**。

在 **「设置 → 关于」** 的 **「更新通道」** 中可切换三种通道，未手动设置时默认统一为 **稳定版**：

- **稳定版**：仅接收正式版（`vX.Y.Z`）。
- **预览版**：接收最新预发布版（`rc`、`beta`）以及更高版本的正式版，可能不稳定。
- **Nightly**：接收 `main` 分支每日自动构建，包含最新改动，可能不稳定。

切换通道不支持自动降级。若当前安装的版本高于目标通道的最新版本，应用会停留在当前版本，直到目标通道发布更高版本。

- **支持应用内就地更新的形态**：macOS `.app`（`.dmg` 拖入 `/Applications` 或 `.tar.gz` 解压版）、Windows 每用户安装器（`setup.exe`）、Windows 绿色便携包（`.zip` 用户可写目录解压版）与 Linux `.tar.gz` 用户可写目录解压版。
- **系统包与只读运行形态**：Debian / Ubuntu `.deb` 与 Arch Linux `.pkg.tar.zst` 安装在 `/opt/xcpc-workstation/` 下，更新时请下载新版本包并通过 `apt` 或 `pacman` 升级；Linux `AppImage` 运行在只读挂载环境，请从 [GitHub Releases](https://github.com/lihaoze123/xcpc-workstation/releases) 下载新版替换。
- **开发构建**：从源码运行的开发构建默认不启用自动更新。

## 可选环境依赖

- **C++ 编译器（用于本地做题评测、算法模板验证与题目构建）**：如果需要使用 [做题队列与悬浮小窗](../training/practice-workbench.md)、[三源自动验证](../templates-trd/verification.md) 或 [题目构建与数据包](../problem-build/index.md)，请确保本机已安装 `g++` 或 `clang++`（可通过环境变量 `XCPC_CXX` 或桌面端 **「设置 → 工具链与环境」** 指定路径）。macOS 推荐通过 `brew install gcc` 安装 GNU GCC（完整支持 `<bits/stdc++.h>`，桌面端会自动扫描 `/opt/homebrew/bin` 下的 `g++-*` 并优先选用）。纯题面编写与 PDF 出版不需要 C++ 编译器。
- **中文字体**：安装包已内置 Latin Modern 与 JetBrains Mono，中文默认自动回退到系统字体。若需要与 `olymp.sty` 基准一致的方正字体效果，请参阅 [字体配置](../publishing/fonts.md)。

## 下一步：C++ 与编辑器环境配置

安装完成后，建议前往 [C++ 与编辑器环境配置](./cpp-environment.md) 完成一站式环境准备（通过桌面端 **「设置 → 工具链与环境」** 或 `xcpc env` 命令行）：

- 运行 `xcpc env doctor` 检查本地编译器、`<bits/stdc++.h>`、预编译头、ASan/UBSan、`gdb`/`clangd` 与 Competitive Companion 监听端口；
- 运行 `xcpc env pch build` 构建 `bits/stdc++.h.gch` 预编译头，大幅加速本地编译；
- 运行 `xcpc env setup` 一键无损生成 VS Code / Cursor 与 `clangd` 配置（自动注入 `-I snippets` 与 `-DLOCAL`），并配置浏览器接题插件。
