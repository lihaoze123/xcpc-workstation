---
title: 官方 AI Skill 指南
---

# 官方 AI Skill 指南

除了提供底层 [MCP 服务](./mcp.md) 与 [CLI 工具](./cli.md) 外，XCPC Workstation 还提供四套官方 AI Skill，用于将赛后复盘与训练规划、算法模板与团队参考手册（TRD）维护、算法竞赛出题验题以及插件开发的工程规范固化为可复用的 Agent 工作流。

---

## 启用与安装方式

官方 Skill 可直接在桌面端内置 AI 助手中使用，也可通过 Skills CLI 安装到外部 AI 助手。

### 1. 桌面端内置 AI 助手

全部 **4 套官方 Skill**（`xcpc-training-review`、`xcpc-trd-curator`、`xcpc-problem-creator`、`xcpc-plugin-creator`）均已内置于桌面端[内置 AI 助手](./builtin-ai.md)，无需手动安装。在主窗口右侧展开 AI 伴随面板后，输入 `/` 即可选择并调用任意官方 Skill。如需微调指令或追加个人习惯，可在工作区 `skills/<name>/SKILL.md` 或用户全局 `<dataDir>/skills/<name>/SKILL.md` 中放置同名文件覆盖默认版本。

### 2. 外部 AI 助手

在「新建工作区」或已打开可写工作区的 **「设置 → AI → 工作区 Agent 技能」** 中，选择 **复制安装命令**。桌面端只复制命令。工作区创建完成后，在包含 `workspace.toml` 的目录打开终端，确认已安装 Node.js、npm（含 `npx`）和 Git，然后运行以下命令。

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

每套 Skill 对应一条独立的工作流，内置工具调用顺序与质量约束。

### 1. `xcpc-training-review` — 赛后复盘与训练规划

该 Skill 聚焦赛后复盘、训练短板诊断与知识沉淀，不介入赛中或日常做题时的代码编写与调试。如需在本地调试阶段跑样例或做随机对拍，MCP 侧仍单独提供 `run_practice` 与 `stress_practice` 工具。

赛后 VP 复盘阶段，助手会调用 `info_list_vp_sessions`、`info_get_vp_detail` 与 `get_practice_view`，依据逐次提交时间、WA 次数、卡题间隔、全场过题率与奖牌线差距分析开题顺序与罚时损耗，按需调用 `bind_practice` 绑定 VP 场次与 OJ 题号，并通过 `write_note` 将结构化复盘写入工作区 `notes/`。

短板诊断与周计划阶段，助手综合 `get_training_dashboard`、`get_training_progression`、`list_training_submissions` 与 `list_upcoming_contests` 识别失分点、薄弱知识点与赛程节奏，结合自评难度 `set_training_difficulty` 生成每周训练计划，使用 `add_problem_sheet_item` 增量维护 `training/sheets/*.toml` 题单，并按需通过 `set_domain_skill_status` 更新领域熟练度。随后可通过 `list_notes` 与 `read_note` 回顾已补题复盘，配合 `search_snippets`、`write_snippet` 与 `verify_snippet` 将可复用的技巧、模板或纯公式卡沉淀进 `snippets/`。

### 2. `xcpc-trd-curator` — 算法模板库与团队参考手册（TRD）维护

该 Skill 用于整理与重构 `snippets/` 下的可验证算法模板、维护跨模板依赖与级联验证、展开单文件代码提交 OJ，以及编排出版 `trds/` 下的赛场团队参考手册。

新增与沉淀模板时，助手先用 `search_snippets` 查重，再通过 `write_snippet` 编写合法 C++ 的 `code.hpp` 与 `notes.md`（支持无代码的纯公式卡片）。`code.hpp` 以 `#pragma once` 开头，依赖直接通过 `#include "<slug>/code.hpp"` 声明，无需重复维护依赖表；随后配套 `self`、`problem` 或 `library_checker` 三源验证并调用 `verify_snippet` 确认 `passed`。

重构底层模板前，先用 `get_snippet` 检查 `reverse_deps` 与累计短哈希；修改后必须执行 `verify_snippet(slug, cascade: true)` 回归全部下游依赖，禁止删除失败的 `[[verify]]` 项消红。提交 OJ 时可通过 `bundle_code` 或终端 `xcpc bundle` 递归展开为单文件 C++，支持去注释紧凑模式。组册定稿阶段使用 `compose_trd` 编排章节与模板（`trd-compact` 横版多栏或 `trd-book` 竖版讲义），调用 `compile_and_diagnose(target: "trd")` 排查缺失传递依赖与环依赖，用 `render_page_png` 抽检目录与累计哈希边栏，最终通过 `freeze_trd(strict: true)` 固化快照。

### 3. `xcpc-problem-creator` — 题目构建、验收与出版

该 Skill 覆盖传统题、stdio 交互题 `interactor.cpp`、函数式交互题 `grader/`、多轮通信题 `runs = N` 与 OI 子任务部分分 `[[subtask]]` 的端到端创作或重构。

标准流程分为七步：第一步确认题型、核心做法、数据范围、时限内存与判定方式，调用 `write_problem` 创建 `problem.toml`、`statement.md`（不写 `#` 一级标题、按 `##` 划分章节，交互题补充 `## 交互方式`，OI 题补充 `## 子任务`）与 `samples/01..NN.{in,ans}`（样例只放文件，不写进正文代码块）；第二步调用 `inspect_package` 与 `init_package` 生成 `validator.cpp`、生成器、标程骨架并向 `problem.toml` 追加初始测试与解法声明；第三步编写带 `testlib.h` 校验的 `validator.cpp`（支持 `--group` 子任务校验），按需实现 `interactor.cpp` 或自定义 `checker.cpp`，并配齐正反例自测目录。

第四步编写 `std.cpp` 与独立思路的 `brute.cpp` 或部分分解，使用 `stress_package` 执行多场景随机对拍，反例自动落盘至 `tests/stress-<n>.in`；第五步依据 `mistake-taxonomy.md` 编写结构化生成器与定向错解（WA、TLE、ILE、部分分解），用 `build_package(mode: "debug")` 确认每个错解被稳定卡掉；第六步执行全量 `build_package(mode: "verify")` 满足全部硬门禁（含标程最慢点不超过 50% 时限、子任务依赖无环），并撰写与标程一致的 `editorial.md`；第七步调用 `compile_and_diagnose` 检查题面与题解册无错误无溢出，再调用 `render_page_png` 逐页目检公式、样例表与分页。

该 Skill 内建反偷懒红线：严禁私自放宽 `[limits]`、删除失败测试点或改松 `expect`/`score` 消红、编写空壳 Validator 或静默覆盖手工样例输出，也禁止以 `debug` 模式冒充全量 `verify` 验收。

### 4. `xcpc-plugin-creator` — 混合沙箱插件全生命周期开发

该 Skill 覆盖 OJ 数据源 `oj_source`、无头表单工具 `tool` 与纯 Web `<WebView>` 交互工具 `tool` + `commands` 的设计、实现、测试、热重载联调与打包。

开发流程分为六步：首先按复杂度选择 `xcpc plugin init <dir> --kind <tool|oj> --vite`（基于 `@xcpc-workstation/plugin-sdk` 与 Vite 单文件内联构建）或零构建纯文件模式；其次遵循 `manifest.schema.json` 与最小权限原则，仅声明必需的 `domains`、`credentials` 与 `workspace_read`，并在 `src/index.ts` 或 `index.js` 中使用 `host.*` API 实现导出函数；如需纯 Web UI，则编写单文件自包含 `ui.html`，消费宿主 `--xcpc-*` 主题变量并订阅 `window.xcpc.onThemeChange`，外部网络请求全部委托 `window.xcpc.runTool`，状态持久化使用 `window.xcpc.storage`。

随后执行 `npm run build`、`xcpc plugin check dist`（静态校验与 QuickJS 导出干跑）与 `xcpc plugin test dist <action> --args ...` 完成沙箱验证；再通过 `xcpc plugin link dist`（含敏感权限时执行 `xcpc plugin trust <id>`）配合 `npx vite build --watch` 在桌面端核查深浅主题切换、状态恢复与宿主能力桥接；最后运行 `xcpc plugin pack dist` 生成带 SHA-256 校验的 `.zip`，解除开发链接后用 `xcpc plugin install <.zip>` 完成冷安装验收。

该 Skill 内建安全红线：禁止在 WebView 内直连外网或引入外部 CDN，禁止假设 `allow-same-origin` 或访问 `localStorage` 与 `window.nsh`，禁止在 QuickJS 中混入 Node.js 或 DOM API，禁止跳过 `xcpc plugin check` 与 `xcpc plugin test` 直接交付。

---

## 推荐搭配方式

- 赛后 VP 复盘与训练规划：内置 AI 助手或 `xcpc mcp` + `xcpc-training-review`，配合[总览与多平台同步](../training/index.md)。
- 算法模板与赛前出册：内置 AI 助手或 `xcpc mcp` + `xcpc-trd-curator`，配合[算法模板与参考手册](../templates-trd/index.md)。
- 端到端出题与验题：内置 AI 助手或 `xcpc mcp` + `xcpc-problem-creator`，配合[题目构建与导出](../problem-build/index.md)。
- OJ 数据源或交互工具插件：`xcpc plugin` CLI + `xcpc-plugin-creator`，配合[插件开发指南](../plugins/development.md)。
