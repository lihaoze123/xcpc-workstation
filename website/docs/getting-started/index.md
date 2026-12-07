# 快速开始

**XCPC Workstation** 是一款本地优先的个人 XCPC 全流程工作站，面向算法竞赛选手的日常刷题训练、备赛模拟、模板沉淀与命题出版：将多平台训练看板与成长体系、信息中心（导航 / 动态 / 离线看榜与本地 VP / 离线算法百科）、算法模板与团队参考手册（TRD）、开放目录题库与 Typst 题面出版、题目构建与导出以及 CLI / MCP 自动化收拢在同一个轻量原生桌面应用中。

## 为什么采用这套架构

算法竞赛的日常工具往往高度割裂：刷题记录分散在多个 OJ、历年榜单与赛时模拟依赖多个网页、离线查资料需要本地搭建站点、算法模板缺乏自动化验证、出题排版又依赖数 GB 的 TeX Live 与零散脚本。XCPC Workstation 围绕三项核心架构决策解决这些问题：

| 设计决策 | 具体做法 | 带来的实际收益 |
| :--- | :--- | :--- |
| **开放目录与双层存储** | 题目、比赛、算法模板与训练日志全部以纯文本 Markdown + TOML 存储在工作区目录中；跨工作区的 OJ 缓存、信息订阅、百科索引与外观主题隔离在用户数据目录。 | 天然兼容 Git 版本控制与多人协同，无私有数据库锁定；个人刷题状态与缓存永不污染工作区文件。 |
| **轻量原生与内置引擎** | 非 Electron 原生桌面端，内置 Rust 原生 [Typst](https://typst.app/) 排版引擎、离线 KaTeX 公式渲染、SQLite FTS5 全文检索与本地模拟赛实时重算引擎。 | 无需安装 TeX Live 或 Python/Node 运行时，资源占用低，排版预览、百科检索与榜单交互均在毫秒级响应。 |
| **统一 Rust Core** | 桌面客户端（GUI）、无头命令行（`xcpc`）与标准输入输出 MCP 服务（`xcpc mcp`）共用同一套 Rust Core。 | 同步、检索、排版、验收与只读安全守卫在三端完全一致；兼顾人工交互、脚本自动化与 AI Agent 协同。 |

## 核心工作流

```mermaid
flowchart LR
    Sync["多平台 OJ 同步<br/>CF · AT · 洛谷/牛客/QOJ"] --> Train["训练看板与成长<br/>技能树 · 题单 · 成就"]
    Sources["导航 · 动态 · 榜单 · 百科<br/>RSS · RankLand/XCPCIO · OI-wiki"] --> Info["信息中心<br/>本地 VP · 离线百科"]
    Snip["算法模板库<br/>snippets/ · 三源验证"] --> Trd["团队参考手册（TRD）<br/>单文件展开 · 校验短哈希"]
    Lib["开放目录题库<br/>problems/ · samples/"] --> Pub["出版工作室与组卷<br/>Typst PDF · 定稿快照"]
    Lib --> Build["题目构建与导出<br/>testlib.h · XCPC / OJ ZIP"]
    Core["统一 Rust Core"] -.-> Train
    Core -.-> Info
    Core -.-> Trd
    Core -.-> Pub
    Core -.-> Build
```

1. **训练看板与成长**：内置 Codeforces / AtCoder 增量同步，支持就地安装洛谷、牛客竞赛、QOJ 等 OJ 扩展与内置网页登录；自动合并外部提交与本地 `training/logs.jsonl`，提供热力图、自评难度分布、Rating 曲线，以及算法技能树、三层题单与里程碑成就。详见 [训练看板](../training/index.md)。
2. **信息中心**：在一个空间内整合精选资源导航、零打扰动态阅读器（含内置官方公告与更新日志源）、支持 RankLand / XCPCIO / CLICS 协议的离线看榜与 5 小时防剧透本地 VP，以及可直挂 OI-wiki / CP-Algorithms 或一键安装知识包的离线算法百科。详见 [信息中心](../info/index.md)。
3. **算法模板与团队参考手册（TRD）**：在 `snippets/` 与 `trds/` 中同源管理 C++ 算法模板、数学说明与验证脚本，支持 `#include` 依赖图解析、单文件展开（`xcpc bundle`）、三源自动验证以及印刷级 `trd-compact` / `trd-book` 排版。详见 [算法模板与参考手册](../templates-trd/index.md)。
4. **题库、组卷与题面出版**：以 `problems/<slug>/` 维护题面、样例、配图与题解；在 `contests/<id>/` 中通过活引用组卷，零 TeX 实时编译单题、整本试题册与题解册 PDF，定稿后固化只读快照。详见 [工作区与开放目录](../publishing/workspace.md)。
5. **题目构建与导出**：调用本机原生 `g++` / `clang++` 与内置 `testlib.h`，覆盖传统题、stdio/函数式交互、多轮通信与 OI 子任务；完成严格验收后导出无损 XCPC 标准包（`.xcpc.zip`）或 DOMjudge / Hydro 数据包，亦支持导入 Polygon ZIP。详见 [题目构建与导出](../problem-build/index.md)。
6. **插件生态与 AI Agent**：在 **「设置 → 扩展」** 或各空间 **「获取更多」** 弹窗按需安装工具、OJ、信息源、知识库与模板扩展；通过 `xcpc` CLI 与内置指南资源的 `xcpc mcp` 让脚本和 AI Agent 融入日常训练与命题。详见 [插件生态与开发](../plugins/index.md) 与 [MCP 服务接入](../cli-mcp/mcp.md)。

## 适用场景

- **个人日常刷题、备赛与知识沉淀**：追踪多平台提交与成长曲线、用本地 VP 复现历年区域赛、离线查阅算法百科并随手记笔记与沉淀个人模板库。
- **赛事命题组基于 Git 的多人协同**：为校赛、省赛或集训单独建立一个工作区仓库（可在「设置 → 侧栏」隐藏「训练」「信息」，只留「出题」），命题、验题、排版与定稿全部通过 Git 协作完成。
- **无头 CI 与 Agent 自动化环境**：在服务器或终端仅安装 `xcpc` CLI，执行 `xcpc sync`、`xcpc info`、`xcpc check`、`xcpc build`、`xcpc package build --strict` 或启动 `xcpc mcp`。

!!! note "范围说明"
    XCPC Workstation 定位为本地优先工具，不内置在线账号体系与云端实时协作服务，不导出 LaTeX 源码。多人协同命题统一依托开放目录与 Git 完成。

## 下一步

- [下载与安装](./installation.md)：获取适合你操作系统的桌面客户端或纯 CLI 安装包。
- [快速上手](./quickstart.md)：按「刷题与备赛」或「出题与排版」双路径，几分钟走通核心体验。
- [字体配置](./fonts.md)：了解内置字体、系统中文回退链以及与 `olymp.sty` 基准一致的方正字体配置。
