---
title: 配置文件速查
---

# 配置文件速查

XCPC Workstation 采用**开放目录作为单一事实源**，所有工作区配置、题目元数据、比赛编排、算法模板与团队参考手册（TRD）均以标准 TOML 文件存储，天然适合 Git 版本管理与人工审阅。

> **未知字段与注释保留策略**：Core 对 `workspace.toml`、`problem.toml`、`contest.toml`、`snippet.toml` 与 `trd.toml` 的写操作均基于语义级 `toml_edit` 原位修改并配合原子落盘（临时文件 + rename）。你在文件中手写的注释与自定义未知字段在桌面端、CLI 或 MCP 编辑后都会被完整保留。

---

## 1. `workspace.toml`（工作区根配置）

位于工作区根目录，标识工作区边界并存放工作区级共享设置（不包含个人偏好或界面主题，后者保存在用户全局 `<dataDir>/prefs.json` 与 `<dataDir>/theme.toml`）。

### 字段说明

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `template` | `string` | 否 | — | 工作区默认题面模板名（如 `"olymp-classic"`、`"cnoi-classic"`、自定义 `templates/<name>.typ`，或插件模板 `"plugin:<plugin-id>/<template-id>"`）。 |
| `editorial-template` | `string` | 否 | — | 工作区默认独立题解模板名（支持 `templates/<name>.typ` 或 `"plugin:<plugin-id>/<template-id>"`）；省略时题解沿用题面模板。 |
| `groups` | `string[]` | 否 | `[]` | 声明的持久化题目分组列表（按声明顺序展示）。 |
| `training` | `bool` | 否 | `true` | 是否在桌面端启用「训练」空间。 |
| `snippets` | `bool` | 否 | `true` | 是否在桌面端启用「算法库」空间（算法模板与团队参考手册）。 |
| `info` | `bool` | 否 | `true` | 是否在桌面端启用「信息」空间（资源导航与动态资讯流）。 |
| `[template-options.<tpl>]` | `table` | 否 | `{}` | 工作区级默认模板参数，按模板 ID 命名空间隔离（被比赛/单题同名键覆写）。 |

### 最小示例

```toml
template = "olymp-classic"
groups = ["区域赛选拔", "热身赛"]
training = true
snippets = true
info = true

[template-options.olymp-classic]
body-size = "11pt"
```

---

## 2. `problem.toml`（题目元数据与构建规格）

位于 `problems/<slug>/problem.toml`。题目目录名 `<slug>` 即题目 ID，创建后不改名；训练状态不写入本文件（运行时由 `training/logs.jsonl` 与全局 `<dataDir>/oj_sync.db` 合并派生）。

### 核心字段

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `title` | `string` | 是 | 题目名称。 |
| `group` | `string` | 否 | 所属持久化分组名称。 |
| `difficulty` | `integer` | 否 | 自己评的难度：`1` 很简单、`2` 简单、`3` 中等、`4` 难、`5` 很难。从外部 OJ 收入题库时不写入此字段。 |
| `tags` | `string[]` | 否 | 算法/题型标签列表。 |
| `author` | `string` | 否 | 出题人信息。 |
| `[limits]` | `table` | 否 | 时空与文件限制：`time`（如 `"1s"`）、`memory`（如 `"256MB"`）、`input`、`output`（省略或为空表示标准输入输出）。 |
| `[[source]]` | `table[]` | 否 | 外部 OJ 身份标识：`platform`（必填）、`id`（必填）、`url`（可选）、`difficulty`（可选，平台原生难度字符串，如 `"1600"` 或 `"入门"`；收入题库时自动写入，只作参考，不参与筛选与统计）。 |
| `[template-options.<tpl>]` | `table` | 否 | 单题级模板参数覆写，按模板 ID 命名空间隔离。 |

### 题目构建与导出字段（可选）

| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `[package]` | `table` | `checker`（`wcmp`/`ncmp`/`fcmp`/`lcmp`/`rcmp4`/`rcmp6`/`rcmp9`/`yesno`/`nyesno` 或 `"checker.cpp"`，省略时优先使用 `checker.cpp` 否则 `wcmp`）；`runs`（多轮通信轮数，`>= 2` 启用）。 |
| `[[subtask]]` | `table[]` | OI 子任务：`id`（必填）、`score`（非负整数，必填）、`depends`（依赖子任务 ID 列表）、`scoring`（`"min"` 捆绑计分或 `"sum"` 均分，默认 `"min"`）。 |
| `[[test]]` | `table[]` | 测试点声明：手工文件 `file`（如 `"tests/hand-01.in"`）或生成器 `gen`（对应 `generators/<gen>.cpp`）+ `args`（支持 `{i}` 展开为 `1..=repeat`）、`repeat`、`tag`、`name`、`sample`（`true` 时写回 `samples/`）、`subtask`。 |
| `[solutions.<name>]` | `table` | 解法声明（对应 `solutions/<name>.cpp`）：`main`（是否为主标程）、`expect`（期望结论，如 `"AC"` 或 `["WA", "TLE"]`）、`tags`（仅在匹配标签的测试点上运行）、`score`（期望总分，整数或 `[min, max]`）、`subtasks`（按子任务 ID 映射期望结论）。 |

> **函数式交互题 `grader/` 目录约定**：在 `problems/<slug>/grader/` 下放置 `grader.cpp`（评测链接用交互库）与头文件 `*.h` / `*.hpp` 即自动启用函数式交互评测（可与 `interactor.cpp` 组合为双进程模式）；可选提供 `grader/sample_grader.cpp` 作为下发给选手的本地调试交互库，构建与验题时会自动校验其与主标程的编译链接兼容性。

### 最小示例

```toml
title = "树上信标"
group = "区域赛选拔"
difficulty = 3
tags = ["tree", "dp"]
author = "命题组"

[limits]
time = "1s"
memory = "256MB"

[[source]]
platform = "codeforces"
id = "1999A"
url = "https://codeforces.com/problemset/problem/1999/A"

[package]
checker = "wcmp"

[[test]]
gen = "gen_random"
args = "--n 100000 --seed {i}"
repeat = 5
tag = "max"

[solutions.std]
main = true
expect = "AC"

[solutions.brute]
expect = ["TLE", "WA"]
```

---

## 3. `contest.toml`（比赛组卷与覆写）

位于 `contests/<id>/contest.toml`。比赛采用**活引用**机制引用题库中的题目；`[[problem]]` 覆写仅允许修改元数据与单题模板选项，不覆写题面正文、样例或配图。

### 字段说明

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `name` | `string` | 是 | — | 比赛名称。 |
| `location` | `string` | 否 | — | 举办地点。 |
| `date` | `string` | 否 | — | 比赛日期文本。 |
| `author` | `string` | 否 | — | 命题/编排者。 |
| `language` | `string` | 否 | `"chinese"` | 出版语言：`"chinese"` 或 `"english"`。 |
| `show-metadata` | `bool` | 否 | `true` | 是否显示题目限制表（单题可覆写）。 |
| `cover` | `bool` | 否 | 题目数 `>= 2` 时为 `true` | 是否生成带试题列表的封面页。 |
| `blank-pages` | `bool` | 否 | `false` | 是否强制每道题从奇数页开始（双面打印留白页）。 |
| `template` | `string` | 否 | 继承工作区默认 | 本场比赛使用的题面模板名，支持工作区 `templates/<name>.typ` 或插件模板 `"plugin:<plugin-id>/<template-id>"`（若存在 `contests/<id>/template.typ` 则优先使用专属模板）。 |
| `editorial-template` | `string` | 否 | 继承工作区默认或题面模板 | 本场比赛独立使用的题解模板名，同样支持 `"plugin:<plugin-id>/<template-id>"`；显式设置后优先于 `contests/<id>/template.typ` 与题面 `template`。 |
| `[template-options.<tpl>]` | `table` | 否 | `{}` | 比赛级模板参数覆写。 |
| `frozen` | `bool` | 否 | `false` | 是否已定稿冻结；为 `true` 时只读并从 `snapshot/` 渲染。 |
| `archived` | `bool` | 否 | `false` | 是否已归档（与 `frozen` 正交；归档后只读并收入侧栏「已归档」区）。 |
| `[[problem]]` | `table[]` | 否 | `[]` | 按序排列的引用题目列表：`id`（题库 slug，必填）、`label`（题号如 `"A"`，必填）、可选覆写 `title`、`limits`、`show-metadata` 与 `options.<tpl>`。 |

### 最小示例

```toml
name = "2026 秋季选拔赛"
location = "北京"
date = "2026 年 11 月"
language = "chinese"
show-metadata = true
blank-pages = false
template = "olymp-classic"
frozen = false

[[problem]]
id = "tree-beacon"
label = "A"

[[problem]]
id = "crc-check"
label = "B"
title = "循环冗余校验（改编）"
limits = { time = "2s", memory = "512MB" }
```

---

## 4. `snippet.toml`（算法模板元数据与验证源）

位于 `snippets/<slug>/snippet.toml`。同目录包含 `code.hpp`（纯公式/结论卡可省略）、`notes.md` 与验证代码。模板间依赖关系不写入本文件，而是由 Core 从 `code.hpp` 中的 `#include "<slug>/code.hpp"`（支持 `./` 或 `../` 前缀）自动解析拓扑图。验证状态（`passed` / `stale` / `failed` / `unverified`）缓存于 `.xcpc/snippet-verify/<slug>.json`，不污染本文件。

### 字段说明

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `title` | `string` | 是 | 算法模板标题。 |
| `tags` | `string[]` | 否 | 分类标签列表。 |
| `time_complexity` | `string` | 否 | 时间复杂度说明（兼容别名 `time-complexity`）。 |
| `space_complexity` | `string` | 否 | 空间复杂度说明（兼容别名 `space-complexity`）。 |
| `description` | `string` | 否 | 简短用途说明。 |
| `source_problem` | `string` | 否 | 提取来源的工作区题目 ID（兼容别名 `source-problem`）。 |
| `[[verify]]` | `table[]` | 否 | 验证源声明，按 `kind` 分为三类：<br>- `kind = "self"`：`file`（目录内自测源文件路径，退出码 0 即通过）；<br>- `kind = "problem"`：`problem`（工作区题目 ID）+ `adapter`（适配代码路径）；<br>- `kind = "library_checker"`：`problem`（Library Checker 题目标识）+ `adapter`（适配代码路径）。 |

### 最小示例

```toml
title = "快速数论变换（NTT）"
tags = ["poly", "math"]
time_complexity = "O(n log n)"
space_complexity = "O(n)"
description = "998244353 模数下的多项式乘法"

[[verify]]
kind = "self"
file = "test.cpp"

[[verify]]
kind = "library_checker"
problem = "convolution_mod"
adapter = "verify_conv.cpp"
```

---

## 5. `trd.toml`（团队参考手册编排）

位于 `trds/<id>/trd.toml`。以活引用方式组织算法模板为章节；定稿冻结后，源文件、依赖闭包与导出 PDF 固化至 `trds/<id>/snapshot/` 并进入只读保护。

### 字段说明

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `name` | `string` | 是 | — | 手册名称。 |
| `author` | `string` | 否 | — | 队伍或作者名称。 |
| `date` | `string` | 否 | — | 日期文本。 |
| `template` | `string` | 否 | `"trd-compact"` | 排版模板名（内置预设种子 `trd-compact` / `trd-book`，或自定义 `templates/<name>.typ`）。 |
| `frozen` | `bool` | 否 | `false` | 是否已定稿冻结；为 `true` 时只读并从 `snapshot/` 渲染。 |
| `archived` | `bool` | 否 | `false` | 是否已归档（与 `frozen` 正交）。 |
| `[template-options.<tpl>]` | `table` | 否 | `{}` | 手册级模板参数覆写（如 `columns`、`hash-interval`、`strip-comments`）。 |
| `[[chapter]]` | `table[]` | 否 | `[]` | 有序章节列表：`title`（章节标题，必填）、`items`（算法模板 slug 列表）。 |

### 最小示例

```toml
name = "2026 ICPC 区域赛参考手册"
author = "队名"
date = "2026 年 11 月"
template = "trd-compact"
frozen = false
archived = false

[template-options.trd-compact]
columns = 3
hash-interval = 10
strip-comments = false

[[chapter]]
title = "数学与多项式"
items = ["modint", "ntt"]

[[chapter]]
title = "数据结构"
items = ["dsu", "segtree"]
```

---

## 6. `training/progression.toml`（技能树、题单与成就定制）

位于 `training/progression.toml`（可选）。用于切换激活的算法技能树预设（内置预设或 `training_pack` 插件提供的图谱）、禁用指定内置或插件题单，并在其上叠加自定义标签别名、领域、技能节点或声明式成就。完整字段规则与 26 种声明式成就指标详见 [训练内容包插件](../plugins/training-packs.md)。

### 字段说明

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `preset` | `string` | 否 | `"builtin:xcpc-default"` | 基底技能树预设 ID（如 `"builtin:xcpc-default"` 或插件预设 `"plugin:<plugin-id>/<tree-id>"`）。 |
| `disabled_sheets` | `string[]` | 否 | `[]` | 需隐藏并排除出熟练度/推荐/成就计算的题单 ID 列表（如 `["builtin:sfoi-luogu"]`）。 |
| `[tag_aliases]` | `table` | 否 | `{}` | 按节点 ID 追加的标签别名映射（`<node_id> = ["tag1", "tag2"]`），与预设原有标签合并生效。 |
| `[[domains]]` | `table[]` | 否 | `[]` | 新增或覆写算法领域：`id`（必填）、`name`（字符串或 `{ zh, en }`，必填）、`order`（排序权重，可选）。 |
| `[[nodes]]` | `table[]` | 否 | `[]` | 新增或覆写技能节点：`id`、`domain`、`name`（均为必填）、`prereqs`（前置节点 ID 列表；画布层次按前置关系自动分层）、`tags`（匹配标签列表）、`sheet_sections`（双向绑定的题单章节列表 `"<sheet_id>/<section_id>"`）、`thresholds`（可选 `{ familiar_proficiency, proficient_proficiency }` 熟练度阈值覆写，默认 `50` / `85`）。 |
| `[[achievements]]` | `table[]` | 否 | `[]` | 新增或覆写声明式成就：`id`、`title`、`icon`（宿主白名单图标名）、`rule`（含 `metric` 及可选过滤条件，含题单类 `sheet_id`/`include_optional`）为必填；可选 `description`、`kind`（`"tiered"` / `"highlight"` / `"hidden"`）、`tiers`、`display_tier`、`unit`、`hidden_hint`。 |

### 最小示例

```toml
preset = "builtin:xcpc-default"

[tag_aliases]
segtree = ["segment-tree", "zkw-segtree"]
dsu = ["union-find"]

[[domains]]
id = "icpc-special"
name = { zh = "校队专题", en = "Team Topics" }
order = 10

[[nodes]]
id = "slope-trick"
domain = "icpc-special"
name = { zh = "斜率维护（Slope Trick）", en = "Slope Trick" }
prereqs = ["dp-opt"]
tags = ["slope-trick"]

[[achievements]]
id = "team-dp-sprint"
title = { zh = "动态规划专项突破", en = "DP Specialist" }
description = { zh = "做出指定数量自评「难」及以上的 DP 题", en = "Solve DP problems you rated Hard or harder" }
icon = "flame"
kind = "tiered"
tiers = [5, 15, 30, 50]
unit = { zh = "题", en = "problems" }

[achievements.rule]
metric = "ac_count"
min_difficulty = 4
tags = ["dp"]
```

---

## 7. `training/skill-states.toml`（技能节点手动状态覆写）

位于 `training/skill-states.toml`（可选）。记录用户在桌面端技能树检查器（单节点或领域批量标记）、`xcpc training skill-set` 或 `xcpc training domain-set` 中设置的手动状态覆写，以原子写入持久化，绝不修改 `problem.toml`。仅保存非 `auto` 条目；将节点恢复为 `auto` 时会自动移除对应键与时间戳。

### 字段说明

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `[states]` | `table` | 否 | `<node_id> = "learning" \| "proficient"` 映射表。`"learning"` 将未接触节点标记为「学习中」；`"proficient"` 表示手动标记「熟练」（全局计入点亮、熟练计数与成就）。`auto` 状态不写入本文件。 |
| `[marked_at]` | `table` | 否 | `<node_id> = "<RFC 3339>"` 映射表，记录每个手动覆写的标记时间，供成就达成日期回溯使用（缺省旧条目回退取文件修改时间）。 |

### 最小示例

```toml
# Manual skill node overrides (learning | proficient). Auto nodes are omitted.
[states]
bbst = "learning"
dsu = "proficient"

[marked_at]
bbst = "2026-11-28T10:00:00Z"
dsu = "2026-11-28T10:05:00Z"
```

---

## 8. `training/logs.jsonl`（手动训练日志）

位于 `training/logs.jsonl`（可选）。采用只追加（append-only）的 JSON Lines 格式，每行是一条独立的 JSON 对象，记录工作区题目的手动状态变更或独立的外站/线下训练条目；运行时与全局 `<dataDir>/oj_sync.db` 合并派生每道题的最终训练状态。

### 字段说明

每条记录必须至少包含 `problem_id`、有效 `source`（非空 `platform` 与 `id`）或 `title` 之一。

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `at` | `string` | 是 | RFC 3339 格式的 UTC 时间戳（如 `"2026-11-20T14:30:00Z"`）。 |
| `status` | `string` | 是 | 训练状态：`"todo"`、`"attempted"`、`"ac"`、`"upsolved"` 或 `"clear"`（清除手动覆盖）。 |
| `problem_id` | `string` | 否 | 关联的工作区题目目录 slug ID。 |
| `source` | `object` | 否 | 外部 OJ 标识对象：`{ "platform": "...", "id": "...", "url": "..." }`（`url` 可选）。 |
| `title` | `string` | 否 | 题目标题（独立外站/线下记录使用）。 |
| `platform` | `string` | 否 | 平台标识（如 `"codeforces"`、`"luogu"`、`"local"`）。 |
| `url` | `string` | 否 | 外部题目链接。 |
| `difficulty` | `integer` | 否 | 自己评的难度（`1`–`5`）。 |
| `tags` | `string[]` | 否 | 算法标签列表（省略时默认为空数组）。 |
| `note` | `string` | 否 | 简短备注或复盘要点。 |

### 示例

```json
{"at":"2026-11-20T14:30:00Z","problem_id":"cf-1999a","status":"upsolved","note":"赛后补题完成"}
{"at":"2026-11-21T09:15:00Z","status":"ac","title":"P3805 manacher","platform":"luogu","difficulty":4,"tags":["string","manacher"],"url":"https://www.luogu.com.cn/problem/P3805","note":"注意哨兵边界"}
```

---

## 9. `training/difficulty.toml`（训练题目自评难度）

位于 `training/difficulty.toml`（可选，进 Git）。记录你给训练侧题目（做题、同步来的 OJ 题、VP 题）评的难度，由桌面端、`xcpc training difficulty` 或 MCP `set_training_difficulty` 原子写入，保留注释与其他条目。看板的难度分布、提交筛选与成就门槛都按它统计；没有自评的题沿用匹配到的题库题的 `difficulty`，再没有就是「未评定」。

### 字段说明

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `[problems]` | `table` | 否 | 键为训练键（与 `training/logs.jsonl` 一致，小写）：`<平台>:<题号>`，VP 题为 `board:<比赛>/<题号>`；值为 `1`–`5`。 |

### 示例

```toml
[problems]
"codeforces:1999a" = 2
"atcoder:abc350_g" = 5
"board:icpc-2025-shanghai/c" = 4
```

---

## 10. `training/sheets/<sheet-id>.toml`（工作区训练题单）

位于 `training/sheets/<sheet-id>.toml`（可选，进 Git）。用于定义工作区可编辑题单，与内置题单（`builtin:sfoi-luogu`）和 `training_pack` 插件题单共享同一 TOML Schema；ID 与内置或插件题单相同时覆写低优先级来源。由桌面端「新建题单 / 添加章节与题目」、`xcpc training sheets` 或 MCP `upsert_problem_sheet` 原子写入，绝不写入题目 AC 状态（AC 状态在运行时由 `oj_sync.db`、题库与 `training/logs.jsonl` 派生）。

### 字段说明

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `id` | `string` | 是 | 题单 ID，须匹配 `^[a-z0-9][a-z0-9:_-]{0,63}$` 并与文件名一致。 |
| `name` | `string \| { zh, en }` | 是 | 题单展示名称。 |
| `description` | `string \| { zh, en }` | 否 | 题单简介。 |
| `[attribution]` | `table` | 否 | 可选署名与许可信息：`author`（必填）、`license`、`source_url`、`homepage_url`、`notice`。 |
| `[[sections]]` | `table[]` | 否 | 章节列表（最多 256 节）：`id`、`name`、`description`、`skill_nodes`（关联技能节点 ID 列表）、`items`（条目列表，整份题单总计最多 2000 题）。 |
| `[[sections.items]]` | `table[]` | 否 | 题目条目：须至少提供 `(platform + problem_key)` 或 `problem_id` 之一；可选 `title`（只写题名，不要重复题号；以题号开头时会给出警告）、`url`（仅允许 `http://` / `https://`）、`rating`、`required`（默认 `true`）、`note`。 |

### 最小示例

```toml
id = "xcpc-dp-sprint"
name = { zh = "动态规划专项", en = "DP Sprint" }
description = { zh = "线性与区间 DP 核心题单。", en = "Core linear and interval DP problems." }

[[sections]]
id = "linear-dp"
name = { zh = "线性动态规划", en = "Linear DP" }
skill_nodes = ["dp-linear"]

  [[sections.items]]
  platform = "luogu"
  problem_key = "P1020"
  title = "导弹拦截"
  url = "https://www.luogu.com.cn/problem/P1020"
  required = true
  note = { zh = "Dilworth 定理 + 二分优化 LIS", en = "Dilworth theorem + binary-searched LIS" }
```

---

## 11. `<dataDir>/theme.toml`（全局外观主题配置）

位于用户全局数据目录 `<dataDir>/theme.toml`（可选，不写入工作区，不进 Git）。作为桌面客户端外观主题的单一配置源，保存配色预设、手工语义色覆写、编辑器排版与圆角设置。

在桌面端 **「设置 → 外观」** 中可一键切换内置预设，应用会自动原子更新顶层 `preset` 字段，同时完整保留文件注释以及用户已配置的 `[editor]`、`[radius]` 与 `[colors.*]` 手动微调项。颜色按「内置底座 → 所选 `preset` → `[colors.light]` / `[colors.dark]` 手动覆写」的顺序叠加生效。

### 字段说明

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `preset` | `string` | 否 | `"default"` | 内置配色预设 ID（缺省或未知值回退为 `"default"`）。合法取值：`default`、`sage-green`、`baby-blue`、`lavender-mist`、`mint-breeze`、`rose-blush`、`sage-meadow`、`indigo-dusk`、`amber-glow`。 |
| `[colors.light]` | `table` | 否 | `{}` | 浅色模式语义色覆写（十六进制颜色值，在 `preset` 之上叠加），支持 `background`、`foreground`、`card`、`muted`、`border`、`primary`、`accent`、`secondary`、`sidebar`、`ring`、`destructive` 等 22 个 Token。 |
| `[colors.dark]` | `table` | 否 | `{}` | 深色模式语义色覆写（同上）。 |
| `[editor]` | `table` | 否 | `{}` | 编辑器排版配置：`font_family`（字体族）、`font_size`（11–22）、`line_height`（16–36）。 |
| `[radius]` | `table` | 否 | `{}` | 全局圆角配置：`base`（0–20）。 |

### 最小示例

```toml
# 全局外观主题配置（所有字段均可选）
preset = "sage-green"

[editor]
font_family = "JetBrains Mono"
font_size = 14
line_height = 22

[radius]
base = 8
```

---

## 12. `notes/<id>.md`（笔记）

位于工作区 `notes/`，一条笔记一个 Markdown 文件，文件名（不含 `.md`）即笔记 ID；应用新建的笔记以创建时间命名（`YYYYMMDD-HHmmss.md`），粘贴的图片保存在 `notes/assets/`。

### 字段说明

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `created` | `string` | 否 | 创建时间（ISO-8601）。缺省时取文件名中的时间，再退回文件修改时间。 |
| `updated` | `string` | 否 | 最后编辑时间（ISO-8601），由应用在保存时更新。 |
| `links` | `table` | 否 | 关联对象，各项均为字符串数组且可省略：`problems`（`board:<比赛>/<题号>` 或 `<平台>:<题号>`）、`vps`（VP 会话 ID）、`wikis`（百科 `doc_uid`）、`skills`（技能节点 ID）、`snippets`（算法模板 slug）。 |

标签写在正文中（`#tag`，代码与公式除外）；frontmatter 中已有的 `tags` 会合并读取，应用不写入。其余未知字段在保存时原样保留。详见[笔记](../notes/index.md)。
