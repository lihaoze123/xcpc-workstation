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
本地优先的个人 XCPC 全流程工作站。面向算法竞赛日常训练、备赛与命题：集多平台训练看板与成长体系、离线看榜与本地模拟赛（VP）、离线算法百科与资讯阅读、算法模板与团队参考手册（TRD）、开放目录题库与 Typst 题面出版、题目构建与导出、沙箱扩展生态及原生 CLI / MCP 于一体。
</p>

<div class="xcpc-hero-actions" markdown>
[快速开始](getting-started/index.md){ .md-button .md-button--primary }
[下载与安装](getting-started/installation.md){ .md-button }
[快速上手](getting-started/quickstart.md){ .md-button }
[GitHub Releases](https://github.com/lihaoze123/xcpc-workstation/releases){ .md-button }
</div>

![XCPC Workstation 训练看板总览：跨平台核心指标、成长进度、过去一年热力图、自评难度分布、标签统计与多平台 Rating 曲线](assets/images/training.png){ .xcpc-hero-shot }

</div>

---

## 核心能力导览

<div class="xcpc-grid">
  <a class="xcpc-card" href="training/">
    <div class="xcpc-card-title">训练看板与成长</div>
    <p class="xcpc-card-desc">内置 Codeforces / AtCoder 增量同步，支持就地安装洛谷 / 牛客 / QOJ 扩展与内置网页登录；运行时合并外部提交与本地日志，提供热力图、自评难度分布、Rating 曲线，以及算法技能树、三层题单与里程碑成就。</p>
  </a>
  <a class="xcpc-card" href="info/">
    <div class="xcpc-card-title">信息中心</div>
    <p class="xcpc-card-desc">一站聚合精选资源导航、零打扰动态阅读器（含内置官方公告与更新日志源）、离线看榜与 5 小时防剧透本地 VP，以及可直挂 OI-wiki / CP-Algorithms 或安装知识包的离线算法百科。</p>
  </a>
  <a class="xcpc-card" href="templates-trd/">
    <div class="xcpc-card-title">算法模板与参考手册</div>
    <p class="xcpc-card-desc">开放目录同源管理代码、数学说明与验证脚本；支持依赖图解析、一键单文件展开（<code>xcpc bundle</code>）、逐行累计校验短哈希、三源自动验证与 <code>trd-compact</code> / <code>trd-book</code> 印刷级排版。</p>
  </a>
  <a class="xcpc-card" href="publishing/workspace/">
    <div class="xcpc-card-title">题库与出版</div>
    <p class="xcpc-card-desc">开放目录纯文本存储、活引用组卷与定稿快照；内置 <code>olymp-classic</code> / <code>cnoi-classic</code> / <code>minimal</code> 声明式 Typst 模板与插件模板支持，零 TeX 环境毫秒级实时预览。</p>
  </a>
  <a class="xcpc-card" href="problem-build/">
    <div class="xcpc-card-title">题目构建与导出</div>
    <p class="xcpc-card-desc">基于原生 <code>g++</code> / <code>clang++</code> 与内置 <code>testlib.h</code>，覆盖传统题、stdio/函数式交互、多轮通信与 OI 子任务，支持严格验收、对拍、ASan 体检，以及 XCPC 标准包（<code>.xcpc.zip</code>）与 Polygon / DOMjudge / Hydro 互通。</p>
  </a>
  <a class="xcpc-card" href="plugins/">
    <div class="xcpc-card-title">插件生态与开发</div>
    <p class="xcpc-card-desc">统一「设置 → 扩展」管理与各空间就地「获取更多」安装；Core 层 QuickJS 沙箱 + 桌面端纯 Web <code>&lt;WebView&gt;</code> 沙箱，强制信任门控，提供 <code>@xcpc-workstation/plugin-sdk</code> 与热重载 CLI 工具链。</p>
  </a>
  <a class="xcpc-card" href="cli-mcp/cli/">
    <div class="xcpc-card-title">CLI 与 AI Agent</div>
    <p class="xcpc-card-desc">桌面端、<code>xcpc</code> CLI 与 <code>xcpc mcp</code>（stdio）共用同一套 Rust Core；内建 MCP 指南资源、支持 <code>--read-only</code> 守卫与官方 Skill，端到端辅助训练分析、出题验题与模板维护。</p>
  </a>
</div>

---

## 社区与支持

- **GitHub 仓库**：[lihaoze123/xcpc-workstation](https://github.com/lihaoze123/xcpc-workstation)
- **官方插件仓库**：[lihaoze123/xcpc-plugins](https://github.com/lihaoze123/xcpc-plugins)
- **QQ 用户交流群**：`1134941278`（欢迎交流日常刷题、本地 VP、离线百科、排版与出题体验）
- **问题反馈**：提交 [GitHub Issue](https://github.com/lihaoze123/xcpc-workstation/issues)，可在桌面端 **「设置 → 关于 → 复制诊断信息」** 一键附带环境信息。
