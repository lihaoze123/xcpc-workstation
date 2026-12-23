---
title: 官方 AI Skill 指南
---

# 官方 AI Skill 指南

除了提供底层 [MCP 服务](./mcp.md) 与 [CLI 工具](./cli.md) 外，XCPC Workstation 还提供四套官方 AI Skill，用于将赛后复盘与训练规划、算法模板与团队参考手册（TRD）维护、算法竞赛出题验题以及插件开发的工程规范固化为可复用的 Agent 工作流。

---

## 启用与安装方式

### 1. 桌面端内置 AI 助手（开箱即用）

全部 **4 套官方 Skill**（`xcpc-training-review`、`xcpc-trd-curator`、`xcpc-problem-creator`、`xcpc-plugin-creator`）均已直接内置于桌面端 [内置 AI 助手](./builtin-ai.md) 中，无需任何手动安装：

- 在主窗口右侧展开 AI 伴随面板后，输入 `/` 即可直接选择并调用任意官方 Skill；
- 如需微调指令或追加个人习惯，可在工作区 `skills/<name>/SKILL.md` 或用户全局 `<dataDir>/skills/<name>/SKILL.md` 中放置同名文件覆盖默认版本。

### 2. 外部 AI 助手

在「新建工作区」或已打开的可写工作区的「设置 → 工作区」中，选择 **外部 AI 助手 Skills → 复制安装命令**。桌面端只复制命令。工作区创建完成后，在包含 `workspace.toml` 的目录打开终端，确认已安装 Node.js、npm（含 `npx`）和 Git，然后运行以下命令。

```bash
npx skills add lihaoze123/xcpc-workstation --skill "*"
```

根据提示选择助手和项目范围。此命令选择仓库中的全部官方 Skills，包括出题、训练复盘、TRD 维护和插件开发。出题目录包含三个子技能和参考资料。只需一套时，将 `"*"` 替换为对应名称，例如 `xcpc-training-review`。

安装 Skills 无需 `xcpc`。需要通过助手调用工作区工具时，另行[配置 MCP](./mcp.md)。

### 3. 已有工作区与更新

已有工作区可直接运行相同命令，无需重新初始化。旧版 `xcpc init --with-skills` 已移除。已有文件和手动编辑的 `AGENTS.md` 会保留，其中的旧安装指令可手动替换。

在工作区运行 `npx skills check` 检查更新。安装或更新前先备份自行修改的同名目录，尤其是旧版 CLI 写入、没有锁文件记录的副本。确认后可按名称更新，例如 `npx skills update xcpc-training-review -p`。详见 [Skills CLI 命令参考](https://github.com/vercel-labs/skills/blob/main/docs/commands.md)。

---

## 四大官方 Skill 详解

### 1. `xcpc-training-review` — 赛后复盘与训练规划

- **适用场景**：聚焦**赛后复盘、训练短板诊断与知识沉淀**，不介入赛中或日常做题时的代码编写与调试。
- **核心协作流程**：
  1. **赛后 VP 复盘**：调用 `info_list_vp_sessions` / `info_get_vp_detail` 与 `get_practice_view`，基于逐次提交时间、WA 次数、卡题间隔、全场过题率与奖牌线差距分析开题顺序与罚时损耗；按需调用 `bind_practice` 绑定 VP 场次与 OJ 题号，并通过 `write_note` 将结构化复盘写入工作区 `notes/`。
  2. **短板诊断与周计划**：综合 `get_training_dashboard`、`get_training_progression`、`list_training_submissions` 与 `list_upcoming_contests` 诊断近期失分点、薄弱知识点与赛程节奏，结合自评难度（`set_training_difficulty`）生成每周训练计划，使用 `add_problem_sheet_item` 增量维护 `training/sheets/*.toml` 自定义题单，按需用 `set_domain_skill_status` 更新领域熟练度。
  3. **赛后知识沉淀**：通过 `list_notes` / `read_note` 回顾已补题复盘与代码总结，配合 `search_snippets` / `write_snippet` / `verify_snippet` 将可复用的通用技巧、模板或纯公式卡沉淀进 `snippets/`。
- **职责边界**：该 Skill 本身聚焦赛后复盘、训练规划与知识整理，不用于赛中代写代码；如需在本地做题调试阶段跑样例或做随机对拍，MCP 侧仍按需提供 `run_practice` 与 `stress_practice` 工具。

### 2. `xcpc-trd-curator` — 算法模板库与团队参考手册（TRD）维护

- **适用场景**：整理与重构可验证算法模板（`snippets/`）、维护跨模板依赖与级联验证、展开单文件代码提交 OJ，以及编排出版赛场团队参考手册（`trds/`）。
- **核心协作流程**：
  1. **新增与沉淀模板**：先用 `search_snippets` 查重，再通过 `write_snippet` 编写合法 C++ 的 `code.hpp`（以 `#pragma once` 开头，依赖直接通过 `#include "<slug>/code.hpp"` 声明，无需重复维护依赖表）与 `notes.md`（支持无代码的纯公式卡片），配套 `self` / `problem` / `library_checker` 三源验证并调用 `verify_snippet` 确认 `passed`。
  2. **重构精简与级联回归**：重构底层模板前先用 `get_snippet` 检查 `reverse_deps` 与累计短哈希；修改后必须执行 `verify_snippet(slug, cascade: true)` 一次性回归全部下游依赖，禁止删除失败的 `[[verify]]` 项消红。
  3. **单文件展开**：通过 `bundle_code`（或终端 `xcpc bundle`）将模块化模板递归展开为单文件 C++，支持去注释紧凑模式。
  4. **组册与赛前定稿**：使用 `compose_trd` 编排章节与模板（`trd-compact` 横版多栏 / `trd-book` 竖版讲义），调用 `compile_and_diagnose(target: "trd")` 排查缺失传递依赖与环依赖，用 `render_page_png` 抽检目录与累计哈希边栏，最终通过 `freeze_trd(strict: true)` 固化快照。

### 3. `xcpc-problem-creator` — 题目构建、验收与出版

- **适用场景**：端到端创作或重构算法竞赛题目，覆盖**传统题**、**stdio 交互题（`interactor.cpp`）**、**函数式交互题（`grader/`）**、**多轮通信题（`runs = N`）**与 **OI 子任务 / 部分分（`[[subtask]]`）**。
- **核心协作流程（7 步流程）**：
  1. **审题、建题与编写题面样例**：确认题型、核心做法、数据范围、时限/内存与判定方式，先通过 `write_problem` 创建 `problem.toml`、`statement.md`（不写 `#` 一级标题、按 `##` 划分章节，交互题补充 `## 交互方式`，OI 题补充 `## 子任务`）与 `samples/01..NN.{in,ans}`（样例只放文件，不写进正文代码块）。
  2. **初始化题目包骨架**：在 `problem.toml` 就绪后，调用 `inspect_package` / `init_package` 生成 `validator.cpp`、生成器、标程骨架并向 `problem.toml` 追加初始测试与解法声明。
  3. **Validator / Checker / Interactor 与自测**：编写带 `testlib.h` 校验的 `validator.cpp`（支持 `--group` 子任务校验）、按需编写 `interactor.cpp` / 自定义 `checker.cpp`，并配齐正反例自测目录。
  4. **标程、暴力与对拍**：编写 `std.cpp` 与独立思路的 `brute.cpp`（或部分分解），使用 `stress_package` 进行多形态随机对拍，反例自动落盘 `tests/stress-<n>.in`。
  5. **对抗造数与错解矩阵**：依据 `mistake-taxonomy.md` 编写结构化生成器与定向错解（WA / TLE / ILE / 部分分解），用 `build_package(mode: "debug")` 确认每个错解被数据稳定卡掉。
  6. **严格验收与撰写题解**：执行全量 `build_package(mode: "verify")` 满足全部硬门禁（含标程最慢点 `≤ 50%` 时限、子任务依赖无环等），并撰写与标程一致的 `editorial.md`。
  7. **出版与视觉自检**：调用 `compile_and_diagnose` 检查题面与题解册无错误/无溢出，再调用 `render_page_png` 逐页目检公式、样例表与分页。
- **内建反偷懒红线**：严禁私自放宽 `[limits]`、严禁删除失败测试点或改松 `expect`/`score` 消红、严禁空壳 Validator 或静默覆盖手工样例输出、严禁以 `debug` 模式冒充全量 `verify` 验收。

### 4. `xcpc-plugin-creator` — 混合沙箱插件全生命周期开发

- **适用场景**：设计、编写、测试、热重载联调与打包 XCPC 插件，覆盖 **OJ 数据源（`oj_source`）**、**无头表单工具（`tool`）**与 **纯 Web `<WebView>` 交互工具（`tool` + `commands`）**。
- **核心协作流程（6 步流程）**：
  1. **初始化脚手架**：根据复杂度选择 `xcpc plugin init <dir> --kind <tool|oj> --vite`（推荐，基于 `@xcpc-workstation/plugin-sdk` 与 Vite 单文件内联构建）或零构建纯文件模式。
  2. **实现 `manifest.toml` 与 QuickJS 逻辑**：遵循 `manifest.schema.json` 与最小权限原则（仅声明必需 `domains`、`credentials`、`workspace_read`），在 `src/index.ts` / `index.js` 中使用 `host.*` API 实现导出函数。
  3. **实现纯 Web UI（可选）**：单文件自包含 `ui.html`，消费宿主 `--xcpc-*` 主题变量并订阅 `window.xcpc.onThemeChange`，所有外部网络请求委托 `window.xcpc.runTool`，状态持久化使用 `window.xcpc.storage`。
  4. **构建与沙箱验证**：执行 `npm run build` 后运行 `xcpc plugin check dist`（静态校验与 QuickJS 导出干跑）与 `xcpc plugin test dist <action> --args ...`。
  5. **桌面端热重载联调**：运行 `xcpc plugin link dist`（含敏感权限时执行 `xcpc plugin trust <id>`）配合 `npx vite build --watch`，在桌面端逐项检查深浅主题切换、状态恢复与宿主能力桥接。
  6. **打包与冷安装验收**：运行 `xcpc plugin pack dist` 生成带 SHA-256 校验的 `.zip`，解除开发链接后用 `xcpc plugin install <.zip>` 做完整冷安装验收。
- **内建安全红线**：禁止在 WebView 内直连外网或引入外部 CDN、禁止假设 `allow-same-origin` 或访问 `localStorage` / `window.nsh`、禁止在 QuickJS 中混入 Node.js 或 DOM API、禁止跳过 `xcpc plugin check` 与 `xcpc plugin test` 直接交付。

---

## 推荐搭配方式

| 任务目标 | 推荐工具组合 |
| :--- | :--- |
| 赛后 VP 复盘与训练规划 | 内置 AI 助手 / `xcpc mcp` + `xcpc-training-review` Skill + [总览与多平台同步](../training/index.md) |
| 维护算法模板与赛前出册 | 内置 AI 助手 / `xcpc mcp` + `xcpc-trd-curator` Skill + [算法模板与参考手册](../templates-trd/index.md) |
| 端到端出题与验题 | 内置 AI 助手 / `xcpc mcp` + `xcpc-problem-creator` Skill + [题目构建与导出](../problem-build/index.md) |
| 开发 OJ 数据源或交互工具插件 | `xcpc plugin` CLI + `xcpc-plugin-creator` Skill + [插件开发指南](../plugins/development.md) |
