<p align="center">
  <img src="./assets/brand/icon-128.png" width="96" height="96" alt="XCPC Workstation" />
</p>

<h1 align="center">XCPC Workstation</h1>

<p align="center">
  本地优先的个人 XCPC 桌面工作站与命令行工具，用开放目录和 Git 组织日常刷题、本地模拟赛、算法模板与 Typst 题面出版。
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

桌面端与命令行共用同一套 Rust 核心，按训练、做题、备赛信息、算法模板、AI 辅助与命题出版六个工作流组织。

### 1. 多平台训练看板与成长体系

内置 Codeforces 与 AtCoder 增量同步，并支持就地安装洛谷、牛客竞赛、QOJ 等官方 OJ 扩展与内置网页登录。运行时将外部提交与本地 `training/logs.jsonl` 合并，呈现跨平台核心指标、年度活跃热力图、5 档自评难度分布、标签统计与各 OJ 独立 Rating 曲线。

算法技能树画布根据历史提交与已验证算法模板自动推导熟练度，同时允许手动覆写。题单融合内置综合题单、扩展题单与工作区自定义题单，里程碑成就按历史时间戳回溯解锁日期。

<p align="center">
  <img src="./docs/images/progression.png" width="100%" alt="XCPC Workstation 成长视图：算法技能树画布、领域进度栏与推荐卡片" />
</p>

### 2. 本地做题与富文本笔记复盘

内建 Competitive Companion 本地监听（默认端口 `10043`），可将浏览器中的题目与样例一键拉入本地做题队列。贴边置顶的悬浮做题小窗支持保存即自动评测、逐行差异对照与单文件展开复制，单屏写代码时可收起为单行高度的**胶囊态**。配套的 `xcpc env`、`xcpc run`、`xcpc stress` 与 `xcpc practice` 命令无需工作区即可运行，完成编译器体检、VS Code / `clangd` 配置与 `bits/stdc++.h.gch` 预编译头缓存。

在「笔记」空间中可以时间流记录思路、错题与赛后复盘，支持流式与全屏富文本编辑、KaTeX 公式、`/` 斜杠命令和 `#tag` 分类。输入 `@` 可关联题目、VP、百科词条、技能节点与算法模板，常用代码段也可一键沉淀为个人算法模板。

<p align="center">
  <img src="./docs/images/practice.png" width="100%" alt="XCPC Workstation 做题队列与贴边置顶做题小窗评测实景" />
</p>

<p align="center">
  <img src="./docs/images/notes.png" width="100%" alt="XCPC Workstation 笔记空间：富文本复盘时间流、公式与双向关联" />
</p>

### 3. 备赛信息中心

榜单视图原生解析 RankLand（`.srk.json`）、XCPCIO 与 CLICS Contest API，按赛事类型与赛季浏览且比赛页严格防剧透。一键发起 5 小时本地模拟赛后，榜单实时模拟封榜重算并置顶本队行支持快捷键记分，赛后自动揭榜、给出建议补题顺序并联动复盘。

离线算法百科支持一键安装知识包或只读直挂本地 OI-wiki / CP-Algorithms 目录，纯 Rust 离线渲染 KaTeX 公式与代码块，提供毫秒级全文检索与技能树跳转。同一空间还整合了近期赛程、精选资源导航与 RSS / Atom / JSON Feed 原生阅读器，支持 `j`/`k` 键盘浏览且不在侧栏显示未读角标。

<p align="center">
  <img src="./docs/images/info-vp.png" width="100%" alt="XCPC Workstation 信息中心：5 小时本地 VP 实时封榜榜单与置顶本队行记分" />
</p>

### 4. 算法模板与团队参考手册（TRD）

在开放目录 `snippets/` 中统一维护 C++ 代码、说明与测试。日常刷题直接 `#include "snippets.h"` 即可自动聚合与预编译，提交时通过做题小窗一键复制或 `xcpc bundle` 按需展开为单文件，并支持本地自测、工作区题库与 Library Checker 三源自动验证。

团队参考手册内置横向三栏紧凑风（`trd-compact`）与书册风（`trd-book`）模板，支持逐行累计校验短哈希、实时预览与可逆定稿快照。

<p align="center">
  <img src="./docs/images/trd.png" width="100%" alt="XCPC Workstation 团队参考手册（TRD）：章节大纲、横向三栏实时预览与逐行累计校验短哈希" />
</p>

### 5. 内置 AI 助手、命令行与 MCP

主界面右侧可随时展开内置 AI 伴随面板，自动感知当前打开的题目、模板、笔记或 VP 赛场，支持可折叠的过程展示、多模态看图与内置官方工作流 Skill。在 **「设置 → AI」** 关闭总开关后，界面会隐藏全部 AI 入口。

桌面端（非 Electron 原生架构，内置 9 套浅/深配色预设与中英双语切换）、`xcpc` CLI 与 `xcpc mcp`（stdio，支持 `--read-only`）共用同一套 Rust Core。全部扩展在 **「设置 → 扩展」** 或各空间「获取更多」统一管理，「工具」空间专注运行离线小工具（图论画板、CodeSnap、数论与字符串调试等）。

<p align="center">
  <img src="./docs/images/ai-companion.png" width="100%" alt="XCPC Workstation 内置 AI 伴随面板：并排看题辅助与赛后复盘" />
</p>

### 6. 命题、题面出版与数据包流转

纯文本开放目录适配多人 Git 协作。内置原生 [Typst](https://typst.app/) 引擎与 `olymp-classic`、`cnoi-classic`、`minimal` 三套声明式模板，支持自定义与插件模板、富文本块编辑与源码无损切换、实时预览与定稿快照。安装包内置 Latin Modern 与 JetBrains Mono，中文自动回退系统字体，方正出版字体配置见 [字体配置指南](https://lihaoze123.github.io/xcpc-workstation/publishing/fonts/)。

题目构建调用本机 `g++`/`clang++` 与内置 `testlib.h`，覆盖传统题、stdio / 函数式交互题、多轮通信题与 OI 子任务，支持对拍、ASan/UBSan 体检、外部验题人试跑与 `--strict` 门禁。数据包原生支持无损 `.xcpc.zip` 标准包、Polygon 导入与 DOMjudge / Hydro 导出。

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

> **Linux 运行依赖**：桌面端基于原生 GTK4 + WebKitGTK 6.0，`.deb` 与 `.pkg.tar.zst` 会自动声明依赖；使用 AppImage 或 `.tar.gz` 时请确保系统已安装 `gtk4` 与 `webkitgtk-6.0`。Ubuntu 24.04 及以上版本建议优先安装 `.deb`，以附带内置浏览器沙箱所需的 AppArmor 配置。

---

## 快速开始

安装后可从桌面端欢迎页进入个人工作区，或直接通过 `xcpc` 命令行执行本地刷题与构建命令。

### 桌面端

1. 启动 **XCPC Workstation**，在欢迎页选择入口：
   - 点击 **「快速开始」**：直接打开或初始化默认个人工作区并进入 **训练** 空间，可装配「选手常用推荐包」、绑定 OJ 账号、用 Competitive Companion 接题并在悬浮小窗跑样。训练工作区默认隐藏「出题」，随时可在 **「设置 → 导航」** 重新开启。
   - 点击 **「打开文件夹…」**：打开已有工作区或初始化自选目录；点击按钮右侧的下拉箭头可进入 **「新建工作区…」**，选择 **「刷题训练」** 或 **「出题与排版」**（勾选「包含示例题目和比赛」后可在出版工作室直接预览示例比赛）。
2. 按 `Ctrl+K`（macOS 为 `⌘+K`）打开命令面板快速跳转与执行动作，按 `Ctrl+/` 查看全部快捷键。

### 命令行（CLI）

在 **「设置 → 工具链与环境 → 命令行与 MCP」** 中安装 `xcpc`，或下载[独立 CLI 包](https://lihaoze123.github.io/xcpc-workstation/getting-started/installation/)。在终端中直接输入 `xcpc` 前，请将可执行文件所在目录加入 `PATH`。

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

- 在线用户与开发者文档：[https://lihaoze123.github.io/xcpc-workstation/](https://lihaoze123.github.io/xcpc-workstation/)
  - 常用入口：[C++ 与编辑器环境配置](https://lihaoze123.github.io/xcpc-workstation/getting-started/cpp-environment/)、[内置 AI 助手与 MCP 接入](https://lihaoze123.github.io/xcpc-workstation/cli-mcp/builtin-ai/)、[扩展安装与插件开发（SDK）](https://lihaoze123.github.io/xcpc-workstation/plugins/)、[字体配置指南](https://lihaoze123.github.io/xcpc-workstation/publishing/fonts/)
- 版本更新记录：[`CHANGELOG.md`](./CHANGELOG.md)；内部设计文档：[`docs/`](./docs/README.md)
- QQ 用户交流群：`1134941278`（交流日常刷题、本地 VP、离线百科、排版与出题体验）
- 问题与建议：提交 [GitHub Issue](https://github.com/lihaoze123/xcpc-workstation/issues)，可在桌面端 **「设置 → 关于 → 复制诊断信息」** 一键附带环境信息。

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
