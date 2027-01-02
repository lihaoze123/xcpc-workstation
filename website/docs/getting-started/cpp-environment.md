# C++ 与编辑器环境配置

如果你使用 XCPC Workstation 进行日常刷题（悬浮做题小窗、`xcpc run` / `xcpc stress` 本地评测与对拍）、算法模板验证或题目构建，按本页完成一次 C++ 工具链、预编译头、外部编辑器与浏览器接题配置，即可完成从 OJ 接题到本地跑样与单文件展开复制的准备。

桌面端 **「设置 → 工具链与环境」** 与命令行 `xcpc env` 共用同一套检测与配置逻辑；`xcpc env` 无需进入工作区即可全局运行，在工作区内运行则会自动引入 `snippets/` 头文件路径。

---

## 1. 安装与探测 C++ 编译器

先安装带 `<bits/stdc++.h>` 的现代 C++ 编译器，再通过桌面端或 `xcpc env doctor` 验证工具链状态。

### 推荐安装方式

=== "Windows"

    推荐使用 **MSYS2 (UCRT64)** 或 **WinLibs MinGW-w64** 安装新版 GNU `g++`（同时获得 `<bits/stdc++.h>` 与 `gdb`）：

    ```powershell
    # 使用 winget 安装 MSYS2，然后在 MSYS2 UCRT64 终端执行：
    pacman -S --needed mingw-w64-ucrt-x86_64-gcc mingw-w64-ucrt-x86_64-gdb
    ```

    安装后将 `C:\msys64\ucrt64\bin` 加入用户 `PATH`，或直接在桌面端 **「设置 → 工具链与环境」** 中指定 `g++.exe` 路径。

=== "macOS (Apple Silicon)"

    macOS 自带的 Apple Clang 不包含 `<bits/stdc++.h>`。推荐通过 Homebrew 安装 GNU GCC：

    ```bash
    brew install gcc
    ```

    XCPC Workstation 会自动扫描 `/opt/homebrew/bin` 下的版本化 `g++-*`（如 `g++-14`）并优先于 Apple Clang 使用。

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

### 一键环境体检

在桌面端打开 **「设置 → 工具链与环境」**，或在终端执行：

```bash
xcpc env doctor
```

体检会自动检查以下项目，并在缺失时给出对应平台的安装命令或原位一键修复入口：

- 本地 C++ 编译器路径、版本与 `c++17` / `c++20` / `c++23` 标准支持
- `<bits/stdc++.h>` 可用性与 `bits/stdc++.h.gch` 预编译头缓存状态
- ASan / UBSan 内存与未定义行为检查支持、进程栈大小限制
- `gdb` 调试器与 `clangd` 语言服务器
- 目标目录的 VS Code / `clangd` 配置文件状态
- Competitive Companion 本地接题端口（默认 `10043`）

常用参数：

```bash
# 指定检查目录、编译器路径、C++ 标准、关闭 -DLOCAL 或附加编译参数
xcpc env doctor --dir ~/XCPC --std c++20
xcpc env doctor --compiler /opt/homebrew/bin/g++-14
xcpc env doctor --no-local --flags "-Wall -Wextra"
```

!!! tip "编译器查找优先级"
    命令行 `--compiler` > 桌面端 **「设置 → 工具链与环境」** 中手动指定的路径 > 环境变量 `XCPC_CXX` > 系统自动探测（macOS 优先 Homebrew `g++-*`）。

### 默认编译参数

在桌面端 **「设置 → 工具链与环境」** 的 **「默认编译参数」** 区块中，可以配置三项全局编译默认值：**「默认 C++ 标准」**支持 `C++17`、`C++20` 与 `C++23`，**「定义 -DLOCAL 宏」**控制本地编译时是否注入 `-DLOCAL`，**「附加编译参数」**接受空格分隔的额外编译器参数如 `-Wall -Wextra -Wshadow`。这三项配置保存于 `<dataDir>/prefs.json`，对应的键依次为 `defaultCppStd`、`defineLocal` 与 `extraCompileFlags`。

本地编译、预编译头构建与编辑器配置严格遵循四级优先级：命令行显式参数 > 单题 `practice/**/meta.toml` 覆写 > `<dataDir>/prefs.json` 全局默认 > 出厂默认。未配置任何覆写时，出厂默认为 `C++20`、开启 `-DLOCAL`、附加编译参数为空以及 `use_pch = true`。所有自定义附加编译参数均按空格拆分并逐项校验，拒绝包含 Shell 元字符或控制字符的参数。

---

## 2. 构建 `bits/stdc++.h.gch` 预编译头（PCH）

算法竞赛代码通常在文件首行引入 `#include <bits/stdc++.h>`，每次编译重复解析数万行标准库头文件会带来明显延迟。开启预编译头缓存后，本地编译耗时可大幅缩短。

在桌面端 **「设置 → 工具链与环境」** 点击 **「构建预编译头」**，或在终端执行：

```bash
# 按当前默认编译参数构建预编译头
xcpc env pch build

# 按指定标准、关闭 -DLOCAL 或附加编译参数构建与查询状态
xcpc env pch build --std c++23 --no-local --flags "-Wall -Wextra"
xcpc env pch status --no-local --flags "-Wall -Wextra"

# 如需同时预构建 ASan/UBSan 版本
xcpc env pch build --sanitize

# 查看缓存状态、指纹与占用空间
xcpc env pch status

# 清理全部预编译头缓存（或仅清理指定指纹）
xcpc env pch clean --all
xcpc env pch clean --fingerprint <16位指纹>
```

- 预编译头按「编译器路径 + 语言标准 + 编译选项」指纹隔离缓存，切换编译器、修改 `-DLOCAL` 或附加编译参数以及开启 `--sanitize` 不会互相干扰。
- 做题小窗、`xcpc run` 与 `xcpc stress` 会自动命中就绪的预编译头，排查编译问题需要临时跳过时可在命令行传入 `--no-pch`，或在做题小窗的单题编译参数中关闭预编译头。

---

## 3. 一键生成 VS Code / Cursor 与 `clangd` 配置

为了让外部编辑器正确识别标准版本、`-DLOCAL` 开关、附加编译参数与工作区算法模板目录 `snippets/`，使 `#include "snippets.h"` 与各模板头文件拥有完整代码补全和跳转，可在桌面端 **「设置 → 做题」** 的 **「外部编辑器与配置」** 中点击 **「重新生成配置」** 一键写入，或在工作区目录执行：

```bash
# 同时生成/无损更新 VS Code (Cursor) 与 clangd 配置（继承全局默认编译参数）
xcpc env setup

# 仅生成其中一种，或显式覆盖目录、标准、-DLOCAL 与附加编译参数
xcpc env setup --editor vscode --std c++20
xcpc env setup --editor clangd --dir ~/XCPC --no-local --flags "-Wall -Wextra"
```

`xcpc env setup` 会将生效的附加编译参数与 `-DLOCAL` 开关同步镜像至 `.clangd` 与 `compile_flags.txt`，关闭 `-DLOCAL` 时会自动从这两个文件中移除该宏。重复执行时所有配置均自动无损合并，保留原有的无关字段与配置段：

| 目标生态 | 写入 / 更新的文件 | 主要注入内容 |
| :--- | :--- | :--- |
| **VS Code / Cursor** | `.vscode/c_cpp_properties.json`<br/>`.vscode/tasks.json`<br/>`.vscode/launch.json`<br/>`.vscode/settings.json`<br/>`.vscode/extensions.json` | 编译器路径、生效 C++ 标准、按配置注入或省略 `-DLOCAL`、`-I <workspace>/snippets`、构建与调试任务配置 |
| **`clangd`** | `.clangd`<br/>`compile_flags.txt` | 生效 C++ 标准、按配置注入或省略 `-DLOCAL`、镜像写入的附加编译参数、`-I <workspace>/snippets` 与编译器探测参数 |

!!! note "关于 `#include \"snippets.h\"`"
    在工作区内写题时，直接写 `#include "snippets.h"` 即可在本地引用全部算法模板；在悬浮做题小窗点击 **复制** 或运行 `xcpc run --bundle --copy` 时，XCPC Workstation 会自动分析当前代码实际用到的模板，仅按需展开为一份可直接提交到 OJ 的单文件 C++ 代码。详见 [算法模板与单文件展开](../templates-trd/snippets.md)。

---

## 4. 配置 Competitive Companion 浏览器一键接题

XCPC Workstation 内建与 **Competitive Companion** 兼容的本地接题监听服务，无需额外安装独立接题插件即可一键把浏览器中的题目和样例拉入本地做题队列。

1. **安装浏览器扩展**：在 Chrome Web Store 或 Firefox Add-ons 安装 [Competitive Companion](https://github.com/jmerle/competitive-companion)。
2. **确认监听端口**：
   - XCPC Workstation 桌面端默认在 `127.0.0.1:10043` 监听（可在 **「设置 → 做题」** 中查看或追加自定义端口）。
   - 打开浏览器 Competitive Companion 扩展设置，确认 **Custom ports** 中包含 `10043`（如需与多个工具共存，填写逗号分隔的端口列表即可）。
3. **一键接题**：
   - 在 Codeforces、AtCoder、洛谷、牛客竞赛、QOJ 等支持的 OJ 题目页或比赛页，点击浏览器工具栏的 Competitive Companion `+` 图标。
   - 桌面端收到后会自动在本地做题目录下创建题目文件夹（含 `meta.toml`、`main.cpp` 与全部样例 `samples/*.in|*.ans`），同步登记到 **「训练 → 做题」** 队列，并按你的偏好在外部编辑器打开源码及唤起悬浮做题小窗。

如果你在纯终端环境中刷题，也可以直接运行无头监听命令：

```bash
# 持续监听默认端口 10043（加 --once 接完一道题后自动退出）
xcpc practice listen
xcpc practice listen --port 10043 --once
```

---

## 下一步

- [快速上手](./quickstart.md)：沿着选手路线走通接题、做题小窗评测、本地 VP 与笔记复盘。
- [做题队列与悬浮小窗](../training/practice-workbench.md)：了解做题目录结构、胶囊态快捷键、自定义测试点与三文件对拍。
- [常见问题（FAQ）](../reference/faq.md)：遇到国内 OJ 登录、浏览器接题失败或 `snippets.h` 补全问题时快速排查。
