<p align="center">
  <img src="./assets/brand/icon-128.png" width="96" height="96" alt="XCPC Workstation" />
</p>

<h1 align="center">XCPC Workstation</h1>

<p align="center">
  本地优先的个人 XCPC 全流程工作站 —— 面向算法竞赛选手的日常训练、本地做题、模拟赛复盘与命题出版：集多平台训练看板与成长体系、悬浮做题小窗与富文本笔记、离线看榜与本地 VP、离线算法百科、算法模板与团队参考手册（TRD）、内置 AI 助手与命令行 / MCP、Typst 题面出版与题目构建于一体。
</p>

<p align="center">
  <strong>简体中文</strong> · <a href="./README_EN.md">English</a>
</p>

<p align="center">
  <a href="https://lihaoze123.github.io/xcpc-workstation/"><img src="https://img.shields.io/badge/Docs-%E5%9C%A8%E7%BA%BF%E6%96%87%E6%A1%A3-0B6989" alt="在线文档" /></a>
  <a href="https://github.com/lihaoze123/xcpc-workstation/releases"><img src="https://img.shields.io/github/v/release/lihaoze123/xcpc-workstation?include_prereleases&label=Release&color=0B6989" alt="Release" /></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/License-Apache--2.0-52525B" alt="License" /></a>
  <img src="https://img.shields.io/badge/Platform-Linux%20%7C%20Windows%20%7C%20macOS-52525B" alt="Platform" />
  <img src="https://img.shields.io/badge/QQ%E7%BE%A4-1134941278-0B6989" alt="QQ 群 1134941278" />
</p>

<p align="center">
  <img src="./docs/images/training.png" width="100%" alt="XCPC Workstation 训练总览：跨平台指标、年度热力图、5 档自评难度分布、标签统计与多平台 Rating 曲线" />
</p>

---

## 核心场景

### 1. 多平台训练看板与成长体系

- **跨平台提交同步与总览**：内置 Codeforces、AtCoder 增量同步，支持就地安装洛谷、牛客竞赛、QOJ 等官方 OJ 扩展与内置网页登录；运行时合并外部提交与本地 `training/logs.jsonl`，提供跨平台核心指标、年度活跃热力图、5 档自评难度分布、标签统计与各 OJ 独立 Rating 曲线。
- **算法技能树、题单与成就**：内置面向算法竞赛的知识图谱画布，基于历史提交与已验证算法模板自动推导熟练度并支持手动调整；融合内置综合题单、扩展题单与工作区自定义题单，并提供按历史时间戳回溯解锁日期的里程碑成就体系。

<p align="center">
  <img src="./docs/images/progression.png" width="100%" alt="XCPC Workstation 成长视图：算法技能树画布、领域进度栏与推荐卡片" />
</p>

### 2. 本地做题闭环与富文本笔记复盘

- **浏览器一键接题、悬浮做题小窗与本地评测**：内建 Competitive Companion 本地监听（默认端口 `10043`），在浏览器一键把题目与样例接入本地做题队列；贴边置顶的独立做题小窗支持保存即自动评测、逐行差异对照、单文件展开复制，以及仅占单行高度的**胶囊态**（单屏写代码不遮挡编辑器）。配套无工作区依赖的 `xcpc env`、`xcpc run`、`xcpc stress` 与 `xcpc practice` 命令行，开箱完成编译器体检、VS Code / `clangd` 配置与 `bits/stdc++.h.gch` 预编译头缓存。
- **时间流富文本笔记与双向关联**：在「笔记」空间随手记录思路、错题与赛后复盘，支持流式与全屏富文本编辑、KaTeX 公式、`/` 斜杠命令、`#tag` 分类、`@` 关联题目 / VP / 百科词条 / 技能节点 / 算法模板，以及一键沉淀为个人算法模板。

<p align="center">
  <img src="./docs/images/practice.png" width="100%" alt="XCPC Workstation 做题队列与贴边置顶做题小窗评测实景" />
</p>

<p align="center">
  <img src="./docs/images/notes.png" width="100%" alt="XCPC Workstation 笔记空间：富文本复盘时间流、公式与双向关联" />
</p>

### 3. 备赛信息中心

- **离线看榜与 5 小时防剧透本地 VP**：原生解析 RankLand（`.srk.json`）、XCPCIO 与 CLICS Contest API，按赛事类型与赛季分层浏览，比赛页严格防剧透；支持一键发起 5 小时本地模拟赛（实时封榜重算、置顶本队行快捷键记分、倍速与时间校正）、赛后自动揭榜、建议补题顺序与复盘联动。
- **离线算法百科、精选导航与零打扰动态**：支持一键安装离线知识包或零拷贝直挂本地 OI-wiki / CP-Algorithms 目录，纯 Rust 离线渲染 KaTeX 公式与代码块，提供毫秒级全文检索与技能树跳转；同空间整合近期赛程、精选资源导航与 RSS / Atom / JSON Feed 原生阅读器（`j`/`k` 全键盘浏览，侧栏零红点打扰）。

<p align="center">
  <img src="./docs/images/info-vp.png" width="100%" alt="XCPC Workstation 信息中心：5 小时本地 VP 实时封榜榜单与置顶本队行记分" />
</p>

### 4. 算法模板与团队参考手册（TRD）

- **日常写题联动与三源验证**：在开放目录 `snippets/` 中统一维护 C++ 代码、说明与测试；日常刷题直接 `#include "snippets.h"`（自动聚合与预编译），提交时通过做题小窗一键复制或 `xcpc bundle` 按需展开为单文件；支持本地自测、工作区题库与 Library Checker 三源自动验证。
- **印刷级参考手册排版**：内置横向三栏紧凑风（`trd-compact`）与书册风（`trd-book`）模板，支持逐行累计校验短哈希、实时预览与可逆定稿快照。

<p align="center">
  <img src="./docs/images/trd.png" width="100%" alt="XCPC Workstation 团队参考手册（TRD）：章节大纲、横向三栏实时预览与逐行累计校验短哈希" />
</p>

### 5. 内置 AI 助手、命令行与 MCP

- **全局右侧 AI 伴随面板**：无需切换窗口即可在主界面右侧展开 AI 伴随面板，自动感知当前打开的题目、模板、笔记或 VP 赛场（直接提问「检查这道题 / 复盘这场 VP」即可），支持清爽可折叠的过程披露、多模态看图与内置官方工作流 Skill；在「设置 → AI」关闭总开关后界面保持零痕迹。
- **统一 Rust Core 与沙箱扩展生态**：桌面端（非 Electron 原生架构，内置 9 套浅/深配色预设与中英双语切换）、`xcpc` CLI 与 `xcpc mcp`（stdio，支持 `--read-only`）共用同一套 Rust Core；全部扩展在「设置 → 扩展」或各空间「获取更多」统一管理，「工具」空间专注运行离线小工具（图论画板、CodeSnap、数论与字符串调试等）。

<p align="center">
  <img src="./docs/images/ai-companion.png" width="100%" alt="XCPC Workstation 内置 AI 伴随面板：并排看题辅助与赛后复盘" />
</p>

### 6. 命题、题面出版与数据包流转

- **零 TeX 毫秒级排版与活引用组卷**：纯文本开放目录天然适配多人 Git 协作；内置原生 [Typst](https://typst.app/) 引擎与 `olymp-classic`、`cnoi-classic`、`minimal` 三套声明式模板（支持自定义与插件模板、富文本块编辑 ⇄ 源码无损往返、实时预览与定稿快照）。安装包内置 Latin Modern 与 JetBrains Mono，中文自动回退系统字体，方正出版字体配置见 [字体配置指南](https://lihaoze123.github.io/xcpc-workstation/publishing/fonts/)。
- **严格题目构建与多生态互通**：调用本机 `g++`/`clang++` 与内置 `testlib.h`，覆盖传统题、stdio / 函数式交互题、多轮通信题与 OI 子任务，支持对拍、ASan/UBSan 体检、外部验题人试跑与 `--strict` 门禁；原生支持无损 `.xcpc.zip` 标准包、Polygon 导入与 DOMjudge / Hydro 导出。

<p align="center">
  <img src="./docs/images/studio.png" width="100%" alt="XCPC Workstation 出版工作室：左侧大纲、中间富文本编辑与右侧毫秒级 Typst 题面预览" />
</p>

---

## 下载与安装

前往 [GitHub Releases](https://github.com/lihaoze123/xcpc-workstation/releases) 下载对应平台的安装包。桌面端与 `xcpc` 命令行工具分开发布。内置 AI 助手无需安装 CLI。

| 平台 | 推荐安装包 | 说明 |
| :--- | :--- | :--- |
| **Windows (x86_64)** | `xcpc-workstation-*-windows-x86_64-setup.exe` | 每用户安装，无需管理员权限，支持应用内自动更新。 |
| **Windows (x86_64)** | `xcpc-workstation-*-windows-x86_64.zip` | 便携包，解压到可写目录即可启动桌面端。 |
| **macOS (Apple Silicon)** | `xcpc-workstation-*-macos-aarch64.dmg` / `.tar.gz` | 拖入 `/Applications`，支持应用内自动更新。 |
| **Debian / Ubuntu** | `xcpc-workstation_*_amd64.deb` | `sudo apt install ./xcpc-workstation_*_amd64.deb` |
| **Arch Linux** | `xcpc-workstation-*-x86_64.pkg.tar.zst` | `sudo pacman -U xcpc-workstation-*-x86_64.pkg.tar.zst` |
| **Linux 通用** | `xcpc-workstation-*-linux-x86_64.AppImage` / `.tar.gz` | AppImage 赋权即可运行；`.tar.gz` 支持应用内自动更新 |
| **纯 CLI / MCP** | `xcpc-cli-*-{linux,windows,macos}-*.{tar.gz,zip}` | 仅包含无头 `xcpc` 二进制，适合服务器与 Agent 环境 |

> **Linux 运行依赖**：桌面端基于原生 GTK4 + WebKitGTK 6.0，`.deb` 与 `.pkg.tar.zst` 会自动声明依赖；使用 AppImage 或 `.tar.gz` 时请确保系统已安装 `gtk4` 与 `webkitgtk-6.0`。

---

## 快速开始

### 桌面端

1. 启动 **XCPC Workstation**，按你的主要用途选择入口：
   - **「刷题训练」**：一键初始化个人工作区并进入 **训练** 空间，可装配「选手常用推荐包」、绑定 OJ 账号、用 Competitive Companion 接题并在悬浮做题小窗跑样，或在 **信息** / **笔记** / **算法库** 中完成本地 VP、百科检索、复盘与模板维护（默认隐藏「出题」，可随时在「设置 → 导航」重新开启）。
   - **「出题与排版」** 可从「打开文件夹…」右侧的下拉菜单进入「新建工作区…」。选择「出题与排版」和默认版式，开启「包含示例题目和比赛」，在新目录或空目录中创建工作区后即可在出版工作室预览示例比赛。
2. 按 `Ctrl+K`（macOS 为 `⌘+K`）打开命令面板快速跳转与执行动作，按 `Ctrl+/` 查看全部快捷键。

### 命令行（CLI）

在 **设置 → 工具链与环境 → 命令行与 MCP** 中安装 `xcpc`，或下载[独立 CLI 包](website/docs/getting-started/installation.md)。在终端中直接输入 `xcpc` 前，请将可执行文件所在目录加入 `PATH`。

```bash
# C++ 环境体检、预编译头构建与 VS Code / clangd 一键配置（无需工作区）
xcpc env doctor
xcpc env pch build
xcpc env setup

# 本地做题：打开题目、跑样并按需展开复制单文件、三文件对拍
xcpc practice open codeforces:1999A
xcpc run --bundle --copy
xcpc stress --save-to-samples

# 同步 OJ 训练数据、检索离线百科与查看榜单
xcpc sync
xcpc info wiki search "线段树"
xcpc info board list

# 命题与出版：释放示例工作区、构建整本 PDF、严格验收与导出
xcpc init --example ./my-xcpc
xcpc -w ./my-xcpc build contest welcome-round
xcpc -w ./my-xcpc package build interval-sum --strict
```

---

## 在线文档与社区反馈

- **在线用户与开发者文档**：[https://lihaoze123.github.io/xcpc-workstation/](https://lihaoze123.github.io/xcpc-workstation/)
  - [C++ 与编辑器环境配置](https://lihaoze123.github.io/xcpc-workstation/getting-started/cpp-environment/) · [内置 AI 助手与 MCP 接入](https://lihaoze123.github.io/xcpc-workstation/cli-mcp/builtin-ai/) · [扩展安装与插件开发（SDK）](https://lihaoze123.github.io/xcpc-workstation/plugins/) · [字体配置指南](https://lihaoze123.github.io/xcpc-workstation/publishing/fonts/)
- **版本更新记录**：[`CHANGELOG.md`](./CHANGELOG.md) · **内部设计文档**：[`docs/`](./docs/README.md)
- **QQ 用户交流群**：`1134941278`（欢迎交流日常刷题、本地 VP、离线百科、排版与出题体验）
- **问题与建议**：提交 [GitHub Issue](https://github.com/lihaoze123/xcpc-workstation/issues)，可在桌面端 **「设置 → 关于 → 复制诊断信息」** 一键附带环境信息。

<details>
<summary><strong>从源码构建与开发测试（Nix Flake）</strong></summary>

仓库使用 Nix Flake 锁定 Rust 工具链、NSH、`sccache` 与基准字体：

```bash
# 进入开发环境
nix develop

# 启动桌面端（加载示例工作区）
cd apps/desktop && XCPC_WORKSPACE=../../examples/workspace nsh dev

# 运行全量检查与回归测试
cargo fmt --all -- --check
cargo clippy --workspace --exclude xcpc-desktop --all-targets -- -D warnings
cargo test --workspace --exclude xcpc-desktop
scripts/olymp-regress.sh
cd apps/desktop && nsh check && nsh test

# 本地打包（默认关闭 UPX，如需开启可传 --upx）
scripts/package.sh --target linux
```

</details>

---

## 致谢与许可证

- 题面默认版式致谢 [`olymp.sty`](https://github.com/GassaFM/olymp.sty/)，预置 CNOI 模板灵感致谢 [`Wallbreaker5th/fuzzy-cnoi-statement`](https://github.com/Wallbreaker5th/fuzzy-cnoi-statement)，评测原语与标准校验器致谢 [`testlib.h`](https://github.com/MikeMirzayanov/testlib)。
- 内置综合题单 `builtin:sfoi-luogu` 改编自 **StudyingFather** 维护的 [`SFOI-Team/luogu-problem-list`](https://github.com/SFOI-Team/luogu-problem-list)（[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/deed.zh) / [SATA](https://github.com/zTrix/sata-license)）。
- 底层能力基于 [Typst](https://typst.app/)、[NSH](https://github.com/longbridge/nsh) 与 [MiTeX](https://github.com/mitex-rs/mitex)；内置离线回退包包含 [CeTZ](https://github.com/cetz-package/cetz)（LGPL-3.0）、[oxifmt](https://github.com/PgBiel/typst-oxifmt)、[Pinit](https://github.com/OrangeX4/typst-pinit)、[Mannot](https://github.com/y-nakagami/mannot) 与 [Tiptoe](https://github.com/Mc-Zen/tiptoe)。
- 本项目采用 [Apache License 2.0](./LICENSE) 开源许可。
