---
title: 常见问题与排障
---

# 常见问题与排障

本页前置汇总选手日常高频问题（国内 OJ 登录、浏览器接题、扩展镜像、VS Code 与 `PATH`、内置 AI 代理），随后列出安装运行、字体排版、题目构建与插件沙箱排查步骤。反馈问题前，建议先在桌面端 **「设置 → 关于 → 复制诊断信息」** 复制环境摘要。

---

## 1. 国内 OJ 内置网页登录失败或同步提示会话过期

### 现象

在 **「设置 → 账号」** 中同步洛谷、牛客或 QOJ 时提示未登录、Cookie 失效或无法拉取提交记录。

### 排查与解决

1. **先安装对应 OJ 扩展**：Codeforces 与 AtCoder 为内置支持，洛谷（`luogu`）、牛客（`nowcoder`）与 QOJ（`qoj`）需先在 **「设置 → 扩展」** 中安装并信任（或一键装配选手推荐包）。
2. **使用内置网页登录**：在 **「设置 → 账号」** 点击对应平台的 **「网页登录」**，在弹出的登录窗口完成验证后关闭窗口，应用会自动安全提取会话凭据并存入系统钥匙串，无需手动复制 Cookie。
3. **会话过期重新登录**：若平台侧主动清除了会话或更换了设备，只需再次点击 **「网页登录」** 刷新会话即可；此前已同步到 `<dataDir>/oj_sync.db` 的历史记录不会丢失。

---

## 2. Competitive Companion 浏览器接题无反应

### 现象

在浏览器点击 Competitive Companion 扩展图标后，桌面端没有弹出接题提示，也未生成做题目录。

### 排查与解决

1. **确认桌面端接收器已开启**：Competitive Companion 接收器默认关闭。请前往 **「设置 → 做题」** 开启 **「Competitive Companion 接收器」**，确认监听端口（默认 `10043`，仅监听 `127.0.0.1`）。
2. **排查端口冲突**：如果同时打开了 VS Code 的 Competitive Programming Helper (CPH) 或其他接题工具，可能会占用默认端口 `10043`（或 `27121`、`10045`）。可在 **「设置 → 做题」** 中添加一个未占用端口（如 `10044`），并在浏览器 Competitive Companion 扩展设置的 `Custom ports` 中填入相同端口。
3. **检查工作区与保存目录**：若未打开工作区且未在 `<dataDir>/practice.toml` 配置外部 `root_dir`，请先打开一个工作区或在 **「设置 → 做题」** 指定外部做题根目录。

---

## 3. 扩展市场目录拉取失败或下载极慢

### 现象

打开 **「设置 → 扩展」** 或安装官方推荐包时长时间加载、超时或提示下载失败。

### 解决方式

官方扩展源托管在 GitHub Releases。国内网络环境下请按以下步骤切换镜像：

1. 在 **「设置 → 扩展」** 顶部找到 **「官方插件源国内镜像」**，开启 **优先走镜像**（默认内置 `https://ghfast.top/`，失败时会自动回退到 GitHub 官方源）。
2. 若默认镜像在当前校园网或运营商下不稳定，可替换为任意可用的 GitHub 代理前缀并保存；随时可点击 **「恢复默认」** 重置。
3. 命令行场景可通过环境变量 `XCPC_OFFICIAL_PLUGIN_REPO_MIRROR` 指定镜像前缀。详见 [扩展安装与选手工具箱](./extensions-and-tools.md)。

---

## 4. VS Code 找不到 `snippets.h` 补全，或终端提示找不到 `xcpc` 命令

### 现象

- 在 VS Code 写 `#include "snippets.h"` 时标红报错或无代码补全；
- 在终端执行 `xcpc env`、`xcpc run` 或 `xcpc bundle` 时提示 `command not found` / `不是内部或外部命令`。

### 排查与解决

1. **一键生成编辑器配置**：在工作区根目录执行以下命令（或在桌面端 **「设置 → 工具链与环境」** 点击生成）：
   ```bash
   xcpc env setup
   ```
   该命令会自动探测编译器并生成带 `-I <workspace>/snippets` 与 `-DLOCAL` 的 `compile_flags.txt`（供 `clangd` 使用）及 `.vscode/c_cpp_properties.json`（如需预编译 `<bits/stdc++.h>` 可再运行 `xcpc env pch build`）。生成后在 VS Code 中执行 **Reload Window** 或重启 `clangd` 语言服务器即可生效。详见 [C++ 与编辑器环境配置](../getting-started/cpp-environment.md)。
2. 在 **设置 → 工作区 → 命令行与 MCP** 中安装 `xcpc`，或下载[独立 CLI 包](../getting-started/installation.md)。在终端中直接输入 `xcpc` 前，请将可执行文件所在目录加入 `PATH`。
   选择 **复制路径** 可获得可执行文件的绝对路径。应用不会修改 `PATH`。如需在终端直接运行 `xcpc`，请将文件所在目录加入 Windows 用户环境变量 `Path`，或在 Linux / macOS 的 shell 配置中添加 `export PATH="/path/to/cli:$PATH"`（替换为实际目录）。重启终端并运行 `xcpc --version` 验证。

---

## 5. 内置 AI 助手连接失败、超时或需要配置代理

### 现象

在右侧 AI 伴随面板发送消息时报错连接失败、超时、401 鉴权错误或找不到模型。

### 排查与解决

1. **核对服务商配置**：在 **「设置 → AI」** 检查 Base URL（通常需包含 `/v1`，如 `https://api.openai.com/v1` 或兼容服务商的完整端点）、API Key 与模型 ID 是否拼写正确；点击测试连接确认连通性。
2. **配置网络代理**：
   - 默认情况下内置 AI 会自动遵循系统环境变量 `HTTPS_PROXY` / `HTTP_PROXY` / `ALL_PROXY`；
   - 如需单独指定代理（支持 HTTP / HTTPS / SOCKS5），可在 `<dataDir>/ai/ai.toml` 顶层添加：
     ```toml
     proxy = "http://127.0.0.1:7890"
     ```
3. **环境变量托管 Key**：若系统钥匙串不可用（如无头 Linux 环境），可在 `ai.toml` 中为服务商设置 `api_key_env = "OPENAI_API_KEY"` 并通过环境变量注入密钥。
4. **完全关闭内置 AI**：如果你在赛前模拟或日常中不需要 AI，可在 **「设置 → AI」** 关闭总开关，界面不留任何入口痕迹。

---

## 6. Linux 启动报错：缺少 GTK4 或 WebKitGTK 依赖

### 现象

在 Linux 上运行桌面端时提示找不到 `libgtk-4.so.1` 或 `libwebkitgtk-6.0.so.4`，或工具插件的 `<WebView>` 界面无法打开。

### 原因与解决

桌面端依赖系统原生 GTK4 与 WebKitGTK 6.0（用于纯 Web 插件沙箱）。请按发行版安装对应运行库：

- **Debian / Ubuntu**：
  ```bash
  sudo apt install libgtk-4-1 libwebkitgtk-6.0-4
  ```
- **Arch Linux**：
  ```bash
  sudo pacman -S gtk4 webkitgtk-6.0
  ```
- **Fedora**：
  ```bash
  sudo dnf install gtk4 webkitgtk6.0
  ```

若使用官方 `.deb` 或 Arch `.pkg.tar.zst` 安装包，包管理器会自动拉取上述依赖。

---

## 7. 中文题面字体未生效或出现方块字

### 现象

编译或预览中文题面时，汉字缺失、显示豆腐块，或未按预期使用方正/思源/系统衬线字体。

### 排查步骤

1. **检查引擎可见字体**：在终端运行以下命令查看排版引擎当前加载到的字体族列表：
   ```bash
   xcpc fonts
   # 如需同时扫描操作系统字体
   xcpc --system-fonts fonts
   ```
2. **了解字体加载优先级**：
   - Release 构建已内嵌 Latin Modern（西文/数学/行内等宽）与 JetBrains Mono（代码块），但**不包含中文字体**；
   - 运行时优先加载环境变量 `XCPC_FONT_DIRS` 指定的目录；未设置 `XCPC_FONT_DIRS` 时，自动扫描可执行文件旁的 `fonts/` 目录并回退至系统已安装字体（Windows 默认按需加载核心中文字体以保持低内存，模板引用其他系统字体时自动扩展扫描全量系统字体）。
3. **补充中文字体**：
   - 推荐在系统中安装思源宋体 / 思源黑体（如 Ubuntu/Debian 安装 `fonts-noto-cjk`，Arch 安装 `noto-fonts-cjk`），或将方正/自定义中文字体 `.ttf`/`.otf` 放入可执行文件同级的 `fonts/` 目录；
   - 若手动指定自定义字体目录，可设置 `XCPC_FONT_DIRS=/path/to/fonts1:/path/to/fonts2`（Windows 下用 `;` 分隔）。完整说明见 [字体配置](../publishing/fonts.md)。

---

## 8. 题目构建或模板验证提示未检出 C++ 编译器

### 现象

执行 `xcpc package build`、`xcpc snippet verify` 或在桌面端点击构建验证时报错：

```text
没有找到 C++ 编译器（g++ 或 clang++）。请安装后重试，或在「设置 → 工具链与环境」中指定编译器路径。
```

### 解决方式

Core 按以下优先级自动定位 C++ 编译器：

1. 桌面端 **「设置 → 工具链与环境」** 中手动指定的编译器绝对路径；
2. 环境变量 `XCPC_CXX`；
3. 系统 `PATH` 中的 `g++`（Windows 为 `g++.exe`），其次 `clang++`（`clang++.exe`）。

可在终端运行 `xcpc env doctor` 或在桌面端 **「设置 → 工具链与环境」** 查看本地 C++ 工具链、`<bits/stdc++.h>`、预编译头、调试器与编辑器配置的结构化诊断与对应平台的安装命令。

按平台安装建议：

- **Linux**：
  - Ubuntu / Debian：`sudo apt install g++`
  - Arch Linux：`sudo pacman -S gcc`
  - Fedora：`sudo dnf install gcc-c++`
- **Windows**：
  - 推荐安装 [MSYS2](https://www.msys2.org/)，在 UCRT64 终端执行 `pacman -S mingw-w64-ucrt-x86_64-gcc`，将 `C:\msys64\ucrt64\bin` 加入系统 `PATH`，或在 **「设置 → 工具链与环境」** 中直接选择 `g++.exe`。

---

## 9. Library Checker 模板验证网络超时或离线环境使用

### 现象

运行包含 `kind = "library_checker"` 验证源的算法模板时，拉取 `yosupo06/library-checker-problems` 题面数据超时或失败。

### 解决方式

已拉取过的题目数据会自动缓存在本地，后续无需重复联网。针对首次拉取或完全离线环境，提供两种配置方式（在桌面端 **「设置 → 工具链与环境」** 中配置 Library Checker 选项）：

1. **配置 GitHub Raw 镜像前缀（`mirror_url`）**：填入可用的 GitHub Raw 镜像前缀（例如 `https://ghproxy.net/https://raw.githubusercontent.com`），替代直连 `raw.githubusercontent.com`。
2. **指向本地仓库克隆（`local_repo_path`）**：预先将 `yosupo06/library-checker-problems` 克隆至本地磁盘，并配置本地仓库绝对路径，即可完全离线完成验证。

> 另注：若 Typst 排版时需要在离线环境禁止拉取 `@preview` 外部包，可设置环境变量 `XCPC_OFFLINE=1`（常用包 `cetz`、`pinit`、`mannot`、`oxifmt`、`tiptoe` 已内置离线回退包）。

---

## 10. 已定稿冻结的比赛或团队参考手册如何解冻？

### 安全规则说明

出于安全边界设计，**已定稿冻结（`frozen = true`）的比赛与团队参考手册（TRD）严格只读**，且**解冻操作仅开放给桌面 GUI 与 `xcpc` CLI（需二次确认），不向 MCP 工具开放**，避免 AI Agent 误改已交付归档。

### 解冻步骤

- **桌面端**：打开对应比赛或团队参考手册，在右上角或属性面板点击 **「重新编辑」**，确认弹窗中展示的快照与当前题库/算法库的差异列表后即可解除冻结（同时移除 `snapshot/`，恢复活引用跟随）。
- **CLI（比赛）**：
  ```bash
  # 交互式确认（会先展示快照与题库的差异）
  xcpc contest unfreeze <contest-id>

  # 脚本场景跳过交互确认
  xcpc contest unfreeze <contest-id> --yes
  ```
- **CLI（团队参考手册）**：
  ```bash
  # 交互式确认（会先展示快照与算法库的差异）
  xcpc trd unfreeze <trd-id>

  # 脚本场景跳过交互确认
  xcpc trd unfreeze <trd-id> --yes
  ```

> 若对象处于「已归档（`archived = true`）」状态而非冻结状态，请先在侧栏「已归档」区块或通过 `xcpc contest unarchive <id>` 取消归档。

---

## 11. 插件调用报错 `PLUGIN_UNTRUSTED` / `TIMEOUT` / `SYMLINK_ESCAPE`

### `PLUGIN_UNTRUSTED`

- **原因**：该外部插件声明了敏感权限（外网域名 `[permissions].domains`、凭据 `[[credentials]]` 或工作区只读 `workspace_read = true`），处于强制待信任状态（`pending_trust = true`）；或升级时扩大了权限范围/发生跨仓库覆写导致信任状态被自动重置。
- **解决**：在桌面端 **「设置 → 扩展」** 中核对权限并点击信任，或在终端执行：
  ```bash
  xcpc plugin trust <plugin-id>
  ```

### `TIMEOUT` 或 `MEMORY_LIMIT`

- **原因**：插件在 QuickJS 沙箱中的单次执行触发了时间上限（`TIMEOUT`）或 64 MiB 内存上限（`MEMORY_LIMIT`）。
- **解决**：检查插件脚本是否存在死循环、超大数组分配或未分页的大规模计算；开发阶段可用 `xcpc plugin test <dir>` 复现并排查。

### `SYMLINK_ESCAPE`

- **原因**：通过 `xcpc plugin link <dir>` 链接的开发插件目录内部包含指向插件根目录之外的符号链接，被路径沙箱拦截。
- **解决**：移除插件目录内的外部符号链接，或使用 `@xcpc-workstation/plugin-sdk/vite` 将所有依赖打包为自包含的 `dist/` 产物后再链接 `dist/`。详见 [安全边界与信任门控](../plugins/security.md)。
