---
title: MCP 服务接入
---

# MCP 服务接入

`xcpc mcp` 通过标准输入输出（`stdio`，换行分隔的 JSON-RPC 2.0）提供原生 [Model Context Protocol (MCP)](https://modelcontextprotocol.io/) 服务，支持协议版本 `2025-11-25`、`2025-06-18`、`2025-03-26` 与 `2024-11-05`。

接入后，支持 MCP 的外部 AI 客户端（如 Claude Desktop、Cursor、Codex 等）可直接以结构化方式查询训练看板与本地 VP 复盘、整理笔记与算法模板、编排团队参考手册（TRD），以及检索题库、编排比赛、编译诊断 Typst 题面、查看页面渲染图并执行题目构建与严格验收。如果你希望直接在桌面端右侧边看边问，也可零配置使用[内置 AI 助手](./builtin-ai.md)。

---

## 客户端接入配置

在 **「设置 → 工具链与环境 → 命令行与 MCP」** 中安装 CLI，打开工作区后选择 **复制配置**。生成的 JSON 使用可执行文件的绝对路径，只读工作区会自动附加 `--read-only`。使用下方示例时，请将 `xcpc` 替换为实际路径（或将其所在目录加入 `PATH`），并替换工作区路径。详见[下载与安装](../getting-started/installation.md)。

=== "Claude Desktop"

    编辑 Claude Desktop 配置文件（macOS：`~/Library/Application Support/Claude/claude_desktop_config.json`；Windows：`%APPDATA%\Claude\claude_desktop_config.json`；Linux：`~/.config/Claude/claude_desktop_config.json`）：

    ```json
    {
      "mcpServers": {
        "xcpc": {
          "command": "xcpc",
          "args": ["-w", "/path/to/your/workspace", "mcp"]
        }
      }
    }
    ```

=== "Cursor"

    在项目根目录创建 `.cursor/mcp.json`（或在 Cursor 全局 MCP 设置中配置）：

    ```json
    {
      "mcpServers": {
        "xcpc": {
          "command": "xcpc",
          "args": ["-w", "/path/to/your/workspace", "mcp"]
        }
      }
    }
    ```

=== "Codex"

    在 `~/.codex/config.toml` 中添加：

    ```toml
    [mcp_servers.xcpc]
    command = "xcpc"
    args = ["-w", "/path/to/your/workspace", "mcp"]
    ```

!!! tip "只读接入模式（`--read-only`）"
    如果仅希望 AI 协助阅读题库、审查题面、查看渲染图、执行整场体检或分析训练数据，而不允许任何写入操作，请在 `args` 中追加 `"--read-only"`：

    ```json
    "args": ["-w", "/path/to/your/workspace", "--read-only", "mcp"]
    ```

    在 `--read-only` 模式下，所有写入型与构建执行型工具（如 `write_problem`、`export_pdf`、`build_package`、`write_snippet`、`set_training_status` 等）均会被 Core 层拦截并返回 `read_only` 错误码；`manage_groups` 仅放行 `action: "list"`，`run_external_solution` 仅放行 `auto_build: false`，`stress_practice` 仅在省略 `save_hack` 且 `save_to_samples` 不为 `true` 时放行。

---

## 安全边界设计

所有安全边界均在 Rust Core 层强制执行，不依赖 AI 客户端提示词约束：

1. **禁止通过 MCP 解冻（Unfreeze）**：
   - `unfreeze_contest` 与 `unfreeze_trd` **从未暴露**为 MCP 工具（直接调用会返回 JSON-RPC `-32602` 未知工具错误）。
   - 比赛或 TRD 一旦冻结即进入只读状态，解冻必须由人工在桌面端 GUI 或终端 `xcpc contest unfreeze` / `xcpc trd unfreeze` 中二次确认执行。
2. **工作区路径沙箱与写入白名单**：
   - 所有写入操作均采用「临时文件 + 原子重命名（atomic rename）」，防止半写入损坏文件。
   - 严禁路径穿越（`..` 或越出工作区根目录的符号链接）；`write_problem` 与 `write_snippet` 仅允许写入白名单内的相对路径（如 `problem.toml`、`statement*.md`、`editorial.md`、`samples/*`、`solutions/*`、`generators/*`、`tests/*`、`checker.cpp`、`validator.cpp`、`interactor.cpp`、`grader/grader.{cpp,17.cpp,20.cpp,23.cpp}`、`grader/sample_grader.{cpp,17.cpp,20.cpp,23.cpp}`、`grader/<name>.{h,hpp}` 等）。
   - `bundle_code` 严格限制在工作区内部路径或算法模板 slug 内展开，不可读取宿主机任意文件。
   - `import_polygon` 强制检查 `.zip` 扩展名、Zip Slip 与解压体量上限，并拒绝覆盖已有题目 slug。
3. **并发写冲突检测与引用保护**：
   - `write_problem` 支持传入 `expected_hash`（SHA-256），当磁盘文件已被外部编辑器修改时拒绝覆盖并返回 `conflict`。
   - `batch_delete_problems` 自动跳过被未冻结比赛引用的题目并返回 `problem_referenced`。

---

## 内置指南资源（MCP Resources）

`xcpc mcp` 在握手阶段的 `initialize.instructions` 中内建了题面格式与工具调用顺序核心约定，并通过标准 MCP `resources/list` 与 `resources/read` 按需提供 5 份指南文档（无需额外安装 Skill 即可读取）：

| 资源 URI | 内容 |
| :--- | :--- |
| `xcpc://guides/statement-format` | 题面与题解 Markdown 规范（禁止一级标题、二级标题识别清单、`samples/01.{in,ans}` 样例约定、数学公式、本地配图与交互/`grader`/子任务章节） |
| `xcpc://guides/problem-toml` | `problem.toml` 完整字段参考（元数据、限制、外部来源、模板选项、`[package]`、`[[subtask]]`、`[[test]]`、`[solutions.*]`） |
| `xcpc://guides/package-workflow` | 出题与本地评测工作流（先 `write_problem` 后 `init_package`、调试对拍、严格验收门禁与反偷懒红线） |
| `xcpc://guides/contest-and-templates` | 组卷活引用、元数据覆写、模板参数、赛前体检、定稿归档与 OJ 数据包导出 |
| `xcpc://guides/training-and-vp` | 赛后 VP 复盘、训练看板与做题队列、自评难度（1–5）、题单增量维护、领域熟练度与笔记/算法模板沉淀工作流（仅限赛后复盘与训练规划） |

---

## 完整 MCP 工具清单（共 72 个）

下表列出 `xcpc mcp` 当前暴露的全部 72 个工具，按功能模块分组；「只读」列对应工具的 `readOnlyHint` 声明与 `--read-only` 放行策略。

### 1. 排版、预览与模板（6 个）

| 工具名 | 只读 | 说明与核心参数 |
| :--- | :---: | :--- |
| `compile_and_diagnose` | 是 | 编译题目、比赛或 TRD（`target: "problem" \| "contest" \| "trd"`, `id`, 可选 `book: "statements" \| "editorial"`, `language`），返回编译错误、`xcpc-lint` 诊断、页数与溢出页码 |
| `render_page_png` | 是 | 将指定页面渲染为 Base64 PNG 供视觉检查（`target`, `id`, 可选 `book`, `language`, `page` 默认 `1`, `scale` 默认 `1.5`） |
| `export_pdf` | 否 | 编译并导出题目、比赛或 TRD 的 PDF 到工作区（`target`, `id`, 可选 `book`, `language`, `output`）；存在编译或 lint 错误时不写入 |
| `list_templates` | 是 | 列出工作区 Typst 模板（`templates/*.typ`）、声明式 `#let schema` 字段及可安装的内置预设种子 |
| `add_template` | 否 | 安装内置预设（`preset: "olymp-classic" \| "cnoi-classic" \| "minimal" \| "trd-compact" \| "trd-book"`, 可选 `name`）至 `templates/`，不覆盖已有文件 |
| `set_template_options` | 否 | 更新模板选择与命名空间选项（`scope: "workspace" \| "contest" \| "problem"`, 可选 `id`, `template`, `options`） |

### 2. 题库检索与管理（7 个）

| 工具名 | 只读 | 说明与核心参数 |
| :--- | :---: | :--- |
| `search_problems` | 是 | 按关键词、标签、难度区间（1–5）、平台或分组检索题库元数据摘要（`query`/`text`, `tags`, `difficulty_min`, `difficulty_max`, `platform`, `group`, `ungrouped`） |
| `get_problem` | 是 | 读取单题元数据、`statement*.md` / `editorial.md` 全文与 SHA-256 哈希、样例及 `solutions/` 文件清单（`id`） |
| `write_problem` | 否 | 原子创建或更新题目白名单文件（`id`, `files`, 可选 `expected_hash` 并发校验）；新题须先调此工具创建 `problem.toml`；写入题面/元数据/样例时自动附带轻量静态 lint `warnings` |
| `duplicate_problem` | 否 | 复制题目目录至新 slug（`source_id`, `new_id`, 可选 `title`），保留 `problem.toml` 注释与未知字段 |
| `manage_groups` | 视操作 | 管理持久化分组（`action: "list" \| "create" \| "rename" \| "delete" \| "reorder"`, 按需传 `name`/`new_name`/`order`）；仅 `list` 允许在 `--read-only` 下执行 |
| `batch_update_problems` | 否 | 批量更新多题的分组、标签与难度（`ids`, 可选 `group`, `tags_add`, `tags_remove`, `difficulty`：1–5，`null` 清除） |
| `batch_delete_problems` | 否 | 批量删除题目（`ids`），自动跳过被未冻结比赛引用的题目 |

### 3. 组卷、覆写与定稿（6 个）

| 工具名 | 只读 | 说明与核心参数 |
| :--- | :---: | :--- |
| `get_contest` | 是 | 省略 `id` 时列出全部比赛；提供 `id` 时返回比赛元数据、冻结状态、各题覆写、编译页码范围及难度/标签统计 |
| `compose_contest` | 否 | 创建或更新比赛有序题单（`A..Z`，最多 26 题）及元数据（`id`, `problems`, 可选 `name`, `location`, `date`, `author`, `language`, `template`, `show-metadata`, `cover`, `blank-pages`） |
| `set_override` | 否 | 设置或清除比赛内单题的元数据覆写（`contest`, `label`, `fields: { title, limits, show-metadata, options }`） |
| `freeze_contest` | 否 | 校验、导出快照 PDF 并冻结比赛为只读归档（`id`）；存在编译或 lint 错误时拒绝冻结 |
| `archive_contest` | 否 | 将比赛标记为已归档（只读，与冻结状态正交，`id`） |
| `unarchive_contest` | 否 | 取消比赛归档标记，恢复原有状态（`id`） |

### 4. 题目构建、验收与数据包流转（11 个）

| 工具名 | 只读 | 说明与核心参数 |
| :--- | :---: | :--- |
| `inspect_package` | 是 | 只读查看题目构建包全景：文件清单（含 `grader`、`sample_grader`、`grader_headers`）、交互/多轮通信/OI 子任务配置、展开测试点、验收新鲜度、门禁状态与下一步建议（`id`） |
| `inspect_test_case` | 是 | 安全查看指定测试点的生成命令、文件大小、行数与有界首尾预览（`id`, `test`, 可选 `head_lines`, `tail_lines`），避免撑爆上下文 |
| `init_package` | 否 | 在已有题目目录（须先存在 `problem.toml`）内生成题目构建脚手架，不覆盖已有文件（`id`, 可选 `grader`, `sample_grader`, `interactive`, `runs`, `subtasks`） |
| `build_package` | 否 | 编译组件并执行测试矩阵（自动联编 `grader/grader.cpp`，`verify` 含 `sample_grader_compile` 门禁；`id`, `mode: "debug" \| "verify" \| "sanitize"`, 可选 `tests`, `solutions`, `jobs`, `contest`） |
| `stress_package` | 否 | 有界随机对拍（支持传统题、交互题、函数式 `grader/` 联编与多轮通信），首个反例落盘 `tests/stress-<n>.in`（`id`, `gen`, 可选 `args`, `solutions`, `max_iter`, `timeout`） |
| `audit_contest` | 是 | 只读执行整场比赛验题体检，聚合验收新鲜度、时限余量、数据体量、解法覆盖与 `xcpc-lint` 风险标记（`id`，可选 `fail_on: "none" \| "error" \| "warning"` 覆写比赛与工作区 `[audit]` 配置、`strict: true` 等价于 `fail_on: "warning"` 且不可与 `fail_on` 同时传入）；返回中的 `ok` 反映策略是否通过 |
| `run_external_solution` | 是 | 在临时目录零污染试跑外部 `.cpp` 或验题人目录（`target: "problem" \| "contest"`, `id`, `path`/`paths`, 可选 `auto_build`, `jobs`）；`auto_build: true` 在 `--read-only` 下被拒绝 |
| `import_polygon` | 否 | 导入 Polygon 题目或比赛 `.zip` 归档（`zip_path`, 可选 `id`, `group`, `no_auto_group`） |
| `export_oj_package` | 否 | 导出 DOMjudge / Hydro 最小集合 `.zip`（`format: "domjudge" \| "hydro"`, `target: "problem" \| "contest" \| "problems"`, `id`/`ids`, 可选 `output`, `force`） |
| `export_xcpc_package` | 否 | 导出纯源码无损 XCPC 原生标准题包 `.xcpc.zip`（`target: "problem" \| "contest" \| "problems"`, `id`/`ids`, 可选工作区内 `output`） |
| `import_xcpc_package` | 否 | 导入 XCPC 原生标准题包 `.xcpc.zip`（`zip_path`, 可选 `id`、`group`、`no_auto_group`） |

### 5. 训练看板、做题复盘与个人记录（19 个）

| 工具名 | 只读 | 说明与核心参数 |
| :--- | :---: | :--- |
| `get_training_dashboard` | 是 | 读取融合 `oj_sync.db` 与当前工作区的训练统计（`window: "30d" \| "90d" \| "year" \| "all"`, 可选 `heatmap_year`, `tag_min_difficulty`） |
| `set_training_status` | 否 | 向 `training/logs.jsonl` 追加题目的手动状态变更并返回派生结果（`problem_id`, `status`, 可选 `platform` + `source_id`）；VP 题用 `board:<比赛 ID>/<题号>` 作为 `problem_id` |
| `ingest_problem` | 否 | 按 URL 或 `(platform, problem_key)` 将外部 OJ 题目收入工作区题库，自动去重并补全元数据（可选 `id`, `title`, `tags`, `difficulty`, `initial_status`；平台原生难度只写入 `[[source]].difficulty`） |
| `log_training_record` | 否 | 追加手动训练记录（支持工作区题目或独立外站/离线条目） |
| `get_training_progression` | 是 | 读取全量历史派生的算法技能树 0–100 熟练度、激活题单、具体推荐题目（`recommended_problems`）与里程碑成就进度（可选 `preset`） |
| `set_skill_status` | 否 | 原子更新 `training/skill-states.toml` 中指定技能树节点的手动状态（`node_id`, `status: "auto" \| "learning" \| "proficient"`） |
| `set_domain_skill_status` | 否 | 批量更新指定算法领域的手动熟练度状态（`domain_id` 如 `intro`/`basic`/`ds`/`graph`, `status: "auto" \| "learning" \| "proficient"`），原子写入 `training/skill-states.toml`，受 `--read-only` 拦截 |
| `list_problem_sheets` | 是 | 列出全部激活题单（内置、插件与工作区）的完成进度及归属许可摘要 |
| `get_problem_sheet` | 是 | 按 `sheet_id` 读取单份题单的完整章节、题目 AC 状态与归属/许可详情 |
| `upsert_problem_sheet` | 否 | 校验并原子写入工作区题单 `training/sheets/<id>.toml`（`id`, `name`, 可选 `description`, `attribution`, `sections`），受 `--read-only` 拦截 |
| `add_problem_sheet_item` | 否 | 增量向工作区自定义题单追加题目而不覆盖已有条目（`sheet_id`, `section_id`, `items` 非空数组：每项含 `platform`+`problem_key` 或 `problem_id` 及可选 `title`/`url`/`required`/`note`；可选 `section_name`、`section_skill_nodes` 在章节不存在时自动创建），受 `--read-only` 拦截 |
| `get_oj_platforms_metadata` | 是 | 只读列出已发现的 `oj_source` 插件及其声明的原生 `[difficulty]`、生效 `[rating]`、`[oj]` 元信息（原生难度只作参考） |
| `set_training_difficulty` | 否 | 设置或清除训练侧题目的自评难度（`keys`：如 `codeforces:1999a`、`board:<比赛>/<题号>`；`difficulty`：1 很简单 … 5 很难，`null` 清除），写入工作区 `training/difficulty.toml`，受 `--read-only` 拦截 |
| `get_practice_view` | 是 | 只读获取当前工作区的做题队列视图（无参数），返回进行中与历史 VP 组（`vp_groups`）、比赛组（`contest_groups`）、零散待做（`loose`）、已完成（`done`）、派生比赛与自定义分组 |
| `bind_practice` | 否 | 绑定或解绑 VP 场次与 OJ 比赛/题目链接（必填 `contest_id`，至少提供 `contest_url` 或 `problems: [{ label, url }]` 之一；空字符串 `""` 表示解绑），原子写入 `training/bindings.json`，受 `--read-only` 拦截 |
| `list_training_submissions` | 是 | 检索同步的 OJ 提交与本地记录（可选 `by_problem` 默认 `false`、`unsolved_only` 默认 `false`、`platform`、`verdict`、`min_difficulty` 1–5、`max_difficulty` 1–5、`tag`、`search`、`limit` 默认 `50` 上限 `200`、`offset` 默认 `0`） |
| `list_upcoming_contests` | 是 | 列出近期与进行中的多平台赛程日历（可选 `platform`、`include_finished` 默认 `false`） |
| `run_practice` | 是 | 编译并在本地样例或内联用例上运行做题源码，返回逐样例判定与耗时（`source_file`，可选 `practice_dir`、`samples_dir`、`problem`、`inline_cases`、`checker`、`time_limit_ms`、`memory_limit_mb`、`std`、`sanitize`、`use_pch`、`define_local`、`compiler`） |
| `stress_practice` | 视操作 | 在本地做题目录内执行有界随机对拍，对比 `solution` 与 `brute`（`practice_dir`、`solution`、`brute`、`generator`，可选 `gen_args`、`checker`、`max_iterations`、`timeout_secs`、`time_limit_ms`、`memory_limit_mb`、`std`、`sanitize`、`use_pch`、`define_local`、`save_hack`、`save_to_samples`、`compiler`）；声明 `readOnlyHint: false`，`--read-only` 下仅在省略 `save_hack` 且 `save_to_samples` 不为 `true` 时放行 |

### 6. 算法模板与团队参考手册（TRD）（8 个）

| 工具名 | 只读 | 说明与核心参数 |
| :--- | :---: | :--- |
| `search_snippets` | 是 | 按关键词、标签、验证状态（`unverified`/`passed`/`failed`/`stale`）或纯公式卡（`formula_only`）检索算法模板 |
| `get_snippet` | 是 | 读取算法模板完整元数据、`code.hpp`、`notes.md`、测试文件、依赖 DAG、反向引用、累计短哈希与验证报告（`slug`） |
| `write_snippet` | 否 | 原子创建或更新算法模板元数据与白名单文件（`slug`, 元数据字段及 `files`） |
| `verify_snippet` | 否 | 编译运行算法模板的三源验证（`self`/`problem`/`library_checker`），支持单条目、`cascade: true` 级联验证或 `all: true` 全库验证；不修改模板源文件，但会将验证报告写入 `.xcpc/snippet-verify/<slug>.json`，在 `--read-only` 模式下被拒绝 |
| `bundle_code` | 是 | 将算法模板 `slug`、工作区相对 `path` 或内联 `source` 展开为单文件自包含 C++（可选 `include_dirs`, `compact`），严格沙箱化在工作区内 |
| `get_trd` | 是 | 省略 `id` 时列出全部 TRD；提供 `id` 时返回章节编排、冻结状态与 preflight 诊断 |
| `compose_trd` | 否 | 创建或更新 TRD 章节列表与元数据（`id`, `chapters`, 可选 `name`, `author`, `date`, `template`），拒绝修改已冻结 TRD |
| `freeze_trd` | 否 | 校验、导出 PDF、归档源码与模板快照并冻结 TRD（`id`, 可选 `strict: true` 要求全部代码模板已通过验证） |

### 7. 信息中心、离线百科与笔记（15 个）

其中全部 `info_*` 与 `wiki_*` 工具以及 `list_notes`、`read_note` 均为只读工具，仅查询本地缓存 `<dataDir>/info.db`、`<dataDir>/board_cache/`、`<dataDir>/wiki_index.db` 与工作区 `<workspace>/training/vp/`、`notes/`，不修改订阅或知识包配置，也不会触发非授权外网请求；`write_note` 在 `--read-only` 模式下被拦截。

| 工具名 | 只读 | 说明与核心参数 |
| :--- | :---: | :--- |
| `info_list_sources` | 是 | 列出已配置的原生源与插件信息源（含名称、类型、启用状态、上次同步时间；可选 `kind: "feed_url" \| "nav_url" \| "declarative_feed" \| "plugin_feed" \| "plugin_nav" \| "xcpcio_board" \| "clics_board" \| "srk_board" \| "local_board" \| "plugin_board"`、`enabled_only`） |
| `info_list_items` | 是 | 列出缓存的动态条目摘要（不含完整正文以控制上下文体积；可选 `source_id`、`unread_only`、`starred_only`、`query` FTS5 全文检索、`limit` 默认 20、上限 100） |
| `info_get_item` | 是 | 按条目 `id`（`<source_id>::<stable_item_key>`）读取单条动态的完整元数据与清洗后的安全 Markdown 正文（`content_md`） |
| `info_list_nav` | 是 | 读取聚合后的导航分类（含 `layout`、`column_labels`）、条目（含 `url`、`copy_value`、`copy_label`、`meta`、`note`、`detail`）、个人条目与置顶标记（可选 `category`、`query`、`pinned_only`） |
| `info_list_boards` | 是 | 检索已索引赛站榜单列表（含标题、年份、分层与短名、题数与本地缓存状态；可选 `source_id`、`query`、`year`、`group`（类型，如 `ICPC`）、`cached_only`、`limit` 默认 20、上限 100），绝不发起外网请求 |
| `info_get_board_summary` | 是 | 离线查询单场已缓存赛站的奖牌线（金/银/铜）、逐题过题统计与一血、以及前 N 名或指定学校/队伍排名（必填 `contest_id`，可选 `team_query`、`org_query`、`group_filter`、`rule_set: "original" \| "icpc" \| "ccpc2026"`、`cutoff_minutes`、`apply_freeze`、`top_n` 默认 10、上限 50）；未缓存时返回 `not_cached` |
| `info_list_vp_sessions` | 是 | 查询本地历史 VP 会话记录（含赛站标题、虚拟队名、最终排名与奖牌、过题数、罚时；可选 `contest_id`、`limit` 默认 20、上限 100） |
| `info_get_vp_detail` | 是 | 聚合单场 VP 的完整复盘详情（必填 `session_id`，可选 `group_filter` 如 `official`/`unofficial`/`girl`），返回逐次提交时间、单题汇总与 WA 罚时、卡题间隔、全场过题率、奖牌线差距与推荐补题顺序 |
| `wiki_search` | 是 | 三层混合检索本地离线算法百科（必填 `query`，可选 `pack_id`、`skill_node_id`、`limit` 默认 8）；按文档聚合为每篇一条命中，仅返回轻量元数据与不超过 180 字摘录（`doc_uid`、`title`、`heading_path`、`section_id`、`est_tokens`，以及命中位置 `match_kind`（`title` / `heading` / `body`）与同篇其他命中小节数 `more_matches`），不返回全文以控制上下文窗口 |
| `wiki_get_toc` | 是 | 按 `doc_uid` 读取单篇离线百科词条的标题、许可署名、关联 `skill_nodes` 及完整 H2/H3 章节大纲（含每节 `est_tokens` 与 `code_languages`） |
| `wiki_get_section` | 是 | 按需读取单节离线百科正文（必填 `doc_uid`、`section_id`，可选 `include_intro` 默认 `true`、`code_lang` 如 `"cpp"` / `"none"` 按语言过滤代码块、`max_chars` 截断上限） |
| `wiki_resolve_skill` | 是 | 从技能节点 `skill_node_id` 一次解析关联的离线百科大纲、当前工作区熟练度与匹配的 `snippets/` 算法模板路径 |
| `list_notes` | 是 | 按创建时间倒序列出工作区笔记（`notes/*.md`），含正文、行内标签与关联（可选 `query` 正文子串、`tag`、`link`（`<类型>:<目标>`、整场 VP 的 `contest:<比赛>` 或不带类型的目标）、`limit` 默认 50） |
| `read_note` | 是 | 按 ID（`notes/` 下的文件名）读取单条笔记 |
| `write_note` | 否 | 新建（省略 `id`）或按 `id` 覆盖笔记正文，原子写入；标签写在正文中（`#tag`），给出 `links` 时整体替换关联，frontmatter 未知字段原样保留；`--read-only` 下不可用，不提供删除 |

---

## 下一步

- 搭配官方 Skill 让 AI 按标准工程流程调用上述工具：[官方 AI Skill 指南](./skills.md)
- 查看无头终端命令与退出码规范：[命令行手册（CLI）](./cli.md)
