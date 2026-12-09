---
title: 首页
hide:
  - navigation
  - toc
---

<div class="xcpc-hero" markdown>

<img class="xcpc-hero-logo" src="assets/logo.png" alt="XCPC Workstation" />

# XCPC Workstation

<p class="xcpc-hero-lead">
本地优先的个人 XCPC 全流程工作站。面向算法竞赛选手的日常刷题、模拟赛复盘、模板沉淀与命题出版：集多平台训练看板与成长体系、悬浮做题小窗与富文本笔记、离线看榜与本地 VP、离线算法百科、算法模板与团队参考手册（TRD）、内置 AI 助手与命令行 / MCP、Typst 题面出版与题目构建于一体。
</p>

<div class="xcpc-hero-actions" markdown>
[快速开始](getting-started/index.md){ .md-button .md-button--primary }
[下载与安装](getting-started/installation.md){ .md-button }
[C++ 环境配置](getting-started/cpp-environment.md){ .md-button }
[GitHub Releases](https://github.com/lihaoze123/xcpc-workstation/releases){ .md-button }
</div>

![XCPC Workstation 训练总览：跨平台核心指标、年度热力图、5 档自评难度分布、标签统计与多平台 Rating 曲线](assets/images/training.png){ .xcpc-hero-shot }

</div>

---

## 核心场景一览

### 做题队列、悬浮做题小窗与富文本笔记

内建 Competitive Companion 本地接题，一键拉取题目与样例进入做题队列；独立悬浮做题小窗支持保存即自动评测、逐行差异对照、单文件展开复制与不挡编辑器的**胶囊态**。复盘与灵感随手记在 Memos 式「笔记」空间中，支持 KaTeX 公式、`/` 斜杠命令、`#tag` 与 `@` 关联题目 / VP / 百科 / 模板。

![做题队列与悬浮做题小窗评测实景](assets/images/practice.png)

![笔记空间：Memos 式富文本复盘时间流与双向关联](assets/images/notes.png)

### 离线看榜、5 小时本地 VP 与离线算法百科

原生解析 RankLand、XCPCIO 与 CLICS 榜单，比赛页严格防剧透，随时发起 5 小时本地模拟赛（实时封榜重算、置顶本队行记分与赛后复盘）。同空间整合离线算法百科（一键安装知识包或直挂本地 OI-wiki / CP-Algorithms 目录，纯 Rust 离线渲染公式与代码，毫秒级全文检索），以及近期赛程、精选导航与零打扰动态阅读器。

![信息中心：5 小时本地 VP 实时封榜榜单与置顶本队行记分](assets/images/info-vp.png)

![信息中心：离线算法百科全文检索与 KaTeX 排版](assets/images/info-wiki.png)

### 算法模板、团队参考手册（TRD）与内置 AI 助手

日常写题直接 `#include "snippets.h"`，提交时一键按需展开为单文件；支持本地自测、工作区题库与 Library Checker 三源自动验证，以及横向三栏印刷级 TRD 实时排版与校验短哈希。右侧全局 AI 伴随面板自动感知当前打开的题目、模板、笔记或 VP，随时看题辅助与赛后复盘，关闭总开关后零痕迹。

![团队参考手册（TRD）：章节大纲、横向三栏实时预览与校验短哈希](assets/images/trd.png)

![内置 AI 伴随面板：并排看题辅助与赛后复盘](assets/images/ai-companion.png)

### 命题、题面出版与题目构建

为命题组与办赛提供纯文本开放目录、活引用组卷与定稿快照；内置原生 Typst 引擎（`olymp-classic`、`cnoi-classic`、`minimal` 与插件模板，富文本块编辑 ⇄ 源码无损往返）零 TeX 毫秒级实时预览，配套原生 `g++` / `clang++` + `testlib.h` 严格验收与 `.xcpc.zip` / Polygon / DOMjudge / Hydro 数据包互通。

![出版工作室：左侧大纲、中间富文本编辑与右侧毫秒级 Typst 题面预览](assets/images/studio.png)

---

## 文档栏目导览

<div class="xcpc-grid">
  <a class="xcpc-card" href="getting-started/">
    <div class="xcpc-card-title">快速开始</div>
    <p class="xcpc-card-desc">产品概览、全平台安装包与自动更新、<code>xcpc env</code> C++ 与编辑器一键配置、Competitive Companion 接题，以及按选手与命题人分路的快速上手指南。</p>
  </a>
  <a class="xcpc-card" href="training/">
    <div class="xcpc-card-title">训练与做题</div>
    <p class="xcpc-card-desc">Codeforces / AtCoder 与洛谷 / 牛客 / QOJ 多平台同步、5 档自评难度与 Rating 曲线、做题队列与悬浮小窗（含胶囊态），以及算法技能树、三层题单与成就。</p>
  </a>
  <a class="xcpc-card" href="notes/">
    <div class="xcpc-card-title">笔记</div>
    <p class="xcpc-card-desc">Memos 时间流、流式与全屏富文本编辑、公式与 <code>/</code> 斜杠命令、<code>#tag</code>、<code>@</code> 关联题目 / VP / 词条 / 技能 / 模板，以及一键沉淀为算法模板。</p>
  </a>
  <a class="xcpc-card" href="info/">
    <div class="xcpc-card-title">信息中心</div>
    <p class="xcpc-card-desc">近期赛程、精选资源导航、零打扰 RSS / Atom / JSON Feed 阅读器、离线看榜与 5 小时防剧透本地 VP，以及离线算法百科。</p>
  </a>
  <a class="xcpc-card" href="templates-trd/">
    <div class="xcpc-card-title">算法库与手册</div>
    <p class="xcpc-card-desc"><code>#include "snippets.h"</code> 预编译与一键单文件展开（<code>xcpc bundle</code>）、三源自动验证、逐行累计校验短哈希与印刷级团队参考手册（TRD）。</p>
  </a>
  <a class="xcpc-card" href="cli-mcp/builtin-ai/">
    <div class="xcpc-card-title">AI 与命令行</div>
    <p class="xcpc-card-desc">内置右侧 AI 伴随面板（感知当前视图对象与多模态看图）、选手优先的 <code>xcpc</code> CLI 手册、<code>xcpc mcp</code> 外部客户端接入与官方 AI Skill。</p>
  </a>
  <a class="xcpc-card" href="publishing/workspace/">
    <div class="xcpc-card-title">命题与出版</div>
    <p class="xcpc-card-desc">开放目录题库、出版工作室、声明式 Typst 模板与字体配置、活引用组卷与定稿快照，以及传统 / 交互 / 通信 / OI 子任务构建验收与数据包导入导出。</p>
  </a>
  <a class="xcpc-card" href="reference/extensions-and-tools/">
    <div class="xcpc-card-title">开发与参考</div>
    <p class="xcpc-card-desc">扩展市场与选手工具箱、配置文件与快捷键速查、高频排障 FAQ，以及面向开发者的插件 SDK 与安全沙箱规范。</p>
  </a>
</div>

---

## 社区与支持

- **GitHub 仓库**：[lihaoze123/xcpc-workstation](https://github.com/lihaoze123/xcpc-workstation)
- **官方扩展仓库**：[lihaoze123/xcpc-plugins](https://github.com/lihaoze123/xcpc-plugins)
- **QQ 用户交流群**：`1134941278`（欢迎交流日常刷题、本地 VP、离线百科、排版与出题体验）
- **问题反馈**：提交 [GitHub Issue](https://github.com/lihaoze123/xcpc-workstation/issues)，可在桌面端 **「设置 → 关于 → 复制诊断信息」** 一键附带环境信息。
