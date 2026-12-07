---
title: 训练成长包插件指南
---

# 训练成长包插件指南

训练成长包（`training_pack`）插件以纯声明式 TOML 扩展 XCPC Workstation 的个人训练进度系统，无需编写任何 JavaScript，也无需构建工具链。

由于不包含可执行脚本、网络域、凭据或工作区读写权限，纯 `training_pack` 插件安装或链接后**免除信任确认弹窗**（`pending_trust = false`），直接由 Rust Core 确定性解析并基于全量历史训练数据计算进度。

---

## 1. 四种扩展方式与三层合并顺序

一个 `training_pack` 插件可以在同一份 `manifest.toml` 中任意组合以下四种扩展能力：

| 扩展方式 | 声明表项 | 行为说明 |
| :--- | :--- | :--- |
| **完整技能树预设** | `[[skill_trees]]`（`mode = "preset"`） | 提供一套完整的独立技能树预设，注册为 `plugin:<plugin_id>/<tree_id>`，用户可在桌面端预设选择器、`training/progression.toml` 或 CLI `--preset` 中切换启用。 |
| **增量技能树叠加** | `[[skill_trees]]`（`mode = "overlay"`） | 在当前生效的基础技能树之上追加或覆写领域（`domains`）、节点（`nodes`）以及标签别名（`tag_aliases`）；启用插件后自动生效。 |
| **精选训练题单** | `[[problem_sheets]]` | 声明式提供结构化题单与章节，可通过 `skill_nodes`（或技能节点的 `sheet_sections`）与技能树双向绑定，直接驱动 0–100 统一熟练度与题目级推荐。 |
| **里程碑成就包** | `[[achievement_packs]]` | 向成就系统追加新的声明式成就（或按 `id` 覆写既有成就），由 Rust Core 的 26 种内置指标原语确定性评估并按时间戳回溯解锁日期。 |

Rust Core 在每次计算训练进度时，严格按照以下**三层合并顺序**解析最终定义：

1. **基础预设层**：`builtin:xcpc-default`（内置 10 领域 110 节点默认技能树）与内置题单 `builtin:sfoi-luogu`（可在 `training/progression.toml` 的 `disabled_sheets` 中禁用），或用户选中的 `plugin:<plugin_id>/<tree_id>`；若所选预设不可用，自动安全回退至 `builtin:xcpc-default` 并给出提示。
2. **已启用插件层**：所有已启用且校验通过的 `training_pack` 插件的 `overlay` 技能树、`problem_sheets` 题单与 `achievement_packs`，按 `plugin_id` 字典序确定性叠加（同名题单 `id` 覆写内置题单）。
3. **工作区覆写层**：工作区内的 `training/progression.toml` 与 `training/sheets/*.toml`（最高优先级），可追加或覆写领域、节点、标签别名、题单与自定义成就。

合并完成后，Rust Core 会对最终技能树执行完整的有向无环图（DAG）拓扑校验、数量上限检查及成就图标与规则校验。

---

## 2. 目录结构与脚手架初始化

使用 `xcpc plugin init` 一键生成可运行的训练成长包脚手架：

```bash
xcpc plugin init ./my-training-pack --kind training-pack
```

默认生成的目录结构如下（可根据需要同时包含 `preset` 与 `overlay`）：

```text
my-training-pack/
├── manifest.toml            # 插件清单，声明 capabilities = ["training_pack"]
├── README.md                # 使用说明（打包时自动收录）
├── trees/
│   ├── preset.toml          # 完整技能树预设（mode = "preset"）
│   └── overlay.toml         # 增量节点与标签别名叠加（mode = "overlay"）
├── sheets/
│   └── sprint.toml          # 声明式训练题单（[[problem_sheets]]）
└── achievements/
    └── pack.toml            # 声明式里程碑成就包
```

> 纯 `training_pack` 插件无需 `index.js`、`package.json` 或 Node.js 环境。

---

## 3. 完整可运行示例

以下四份文件可直接复制保存并直接通过 `xcpc plugin check`。

### `manifest.toml`

```toml
id = "icpc-sprint-pack"
name = "ICPC Sprint Pack"
version = "0.1.0"
description = "面向区域赛备赛的技能树预设、标签补充叠加层与里程碑成就包。"
author = "Your Name"
capabilities = ["training_pack"]

[[skill_trees]]
id = "regional-core"
name = { zh = "区域赛核心技能树", en = "Regional Core Skill Tree" }
mode = "preset"
entry = "trees/preset.toml"

[[skill_trees]]
id = "extra-tags"
name = { zh = "竞赛常用标签补充", en = "Contest Tag Aliases Overlay" }
mode = "overlay"
entry = "trees/overlay.toml"

[[problem_sheets]]
id = "icpc-sprint-sheet"
name = { zh = "区域赛冲刺题单", en = "Regional Sprint Sheet" }
entry = "sheets/sprint.toml"

[[achievement_packs]]
id = "regional-milestones"
name = { zh = "区域赛备赛成就", en = "Regional Prep Milestones" }
entry = "achievements/pack.toml"
```

### `trees/preset.toml`

```toml
# 完整技能树预设（mode = "preset"）
# 切换方式：在工作区 training/progression.toml 中设置
#   preset = "plugin:icpc-sprint-pack/regional-core"

[[domains]]
id = "fundamentals"
name = { zh = "基础与思维", en = "Fundamentals" }
order = 0

[[domains]]
id = "ds"
name = { zh = "数据结构", en = "Data Structures" }
order = 1

[[domains]]
id = "graph"
name = "Graph Theory" # 也支持纯字符串 LocalizedText
order = 2

[[nodes]]
id = "greedy"
domain = "fundamentals"
name = { zh = "贪心", en = "Greedy" }
prereqs = []
tags = ["greedy", "贪心"]

[[nodes]]
id = "bsearch"
domain = "fundamentals"
name = { zh = "二分与三分", en = "Binary & Ternary Search" }
prereqs = ["greedy"]
tags = ["binary-search", "ternary-search", "二分"]

[[nodes]]
id = "segtree"
domain = "ds"
name = { zh = "线段树", en = "Segment Tree" }
prereqs = []
tags = ["segment-tree", "segtree", "data-structures", "线段树"]

# 可选：反向绑定题单章节（格式 "<sheet_id>/<section_id>"）
sheet_sections = ["icpc-sprint-sheet/segtree-core"]

# 可选：针对单个节点覆写 0–100 熟练度升级阈值（默认 familiar = 50, proficient = 85）
[nodes.thresholds]
familiar_proficiency = 55
proficient_proficiency = 90

[[nodes]]
id = "hld"
domain = "ds"
name = { zh = "重链剖分", en = "Heavy-Light Decomposition" }
prereqs = ["segtree"]
tags = ["hld", "heavy-light-decomposition", "树链剖分"]

[[nodes]]
id = "shortest-path"
domain = "graph"
name = { zh = "最短路", en = "Shortest Paths" }
prereqs = []
tags = ["shortest-paths", "dijkstra", "spfa", "最短路"]

[[nodes]]
id = "flow"
domain = "graph"
name = { zh = "网络流", en = "Network Flow" }
prereqs = ["shortest-path"]
tags = ["flows", "max-flow", "min-cost-flow", "网络流"]
```

### `trees/overlay.toml`

```toml
# 增量叠加层（mode = "overlay"）
# 在当前激活的基础技能树（例如 builtin:xcpc-default）之上追加节点与标签别名

[[nodes]]
id = "cdq-dnc"
domain = "ds"
name = { zh = "CDQ 分治", en = "CDQ Divide & Conquer" }
prereqs = ["segtree"]
tags = ["cdq", "cdq-divide-and-conquer", "cdq分治"]

[tag_aliases]
segtree = ["lazy-propagation", "懒标记线段树"]
bsearch = ["parametric-search", "二分答案"]
```

### `achievements/pack.toml`

```toml
# 声明式里程碑成就包
# 展示 tiered（分级）、highlight（高光单级）与 hidden（隐藏彩蛋）三种类型

[[achievements]]
id = "regional-hard-ac"
title = { zh = "高难攻坚", en = "Hard Problem Grinder" }
description = { zh = "累计做出自评「难」及以上的题", en = "Solve problems you rated Hard or harder" }
icon = "trophy"
kind = "tiered"
tiers = [5, 15, 35, 80]
unit = { zh = "题", en = "problems" }

[achievements.rule]
metric = "ac_count"
min_difficulty = 4

[[achievements]]
id = "quick-upsolve"
title = { zh = "赛后速补", en = "Rapid Upsolver" }
description = { zh = "在比赛结束后 3 天内补通赛中未过题目 5 次", en = "Upsolve 5 in-contest failed problems within 3 days" }
icon = "rotate-ccw"
kind = "highlight"
tiers = [5]
display_tier = 3
unit = { zh = "次", en = "upsolves" }

[achievements.rule]
metric = "post_contest_upsolve"
within_days = 3

[[achievements]]
id = "midnight-clutch"
title = { zh = "子夜绝杀", en = "Midnight Clutch" }
description = { zh = "在当地时间 00:00–05:00 之间做出一道自评「难」及以上的题", en = "Solve a problem you rated Hard or harder between 00:00 and 05:00 local time" }
icon = "moon"
kind = "hidden"
hidden_hint = { zh = "在深夜完成一次高难突破", en = "Break through a hard problem late at night" }
tiers = [1]
display_tier = 4
unit = { zh = "次", en = "solves" }

[achievements.rule]
metric = "local_hour_ac"
hour_start = 0
hour_end = 5
min_difficulty = 4
```

---

## 4. 完整字段参考

### 4.1 `manifest.toml` 字段

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :---: | :--- |
| `id` | `string` | 是 | 插件唯一标识，1–64 字符，须以小写 ASCII 字母或数字开头，仅允许 `a-z`、`0-9`、`-`、`_`。 |
| `name` | `string` | 是 | 插件显示名称，不可为空。 |
| `version` | `string` | 是 | 语义化版本号（如 `"0.1.0"`），不可为空。 |
| `description` | `string` | 否 | 插件简介。 |
| `author` | `string` | 否 | 作者信息。 |
| `homepage` | `string` | 否 | 主页或仓库链接。 |
| `capabilities` | `string[]` | 是 | 须包含 `"training_pack"`；纯训练成长包无需设置 `entry` 或 `permissions`。 |
| `[[skill_trees]]` | `table[]` | 否* | 技能树定义列表（`skill_trees`、`problem_sheets`、`achievement_packs` 至少声明其一）。 |
| `skill_trees[].id` | `string` | 是 | 技能树标识（同插件内唯一，遵循与插件 `id` 相同的字符规范）。 |
| `skill_trees[].name` | `LocalizedText` | 是 | 显示名称（纯字符串或 `{ zh = "...", en = "..." }`，不可为空）。 |
| `skill_trees[].mode` | `string` | 否 | `"preset"`（默认，完整替换预设）或 `"overlay"`（增量叠加）。 |
| `skill_trees[].entry` | `string` | 是 | 插件内相对路径，须以 `.toml` 结尾，不得包含 `..` 或符号链接。 |
| `[[problem_sheets]]` | `table[]` | 否* | 声明式题单列表（`skill_trees`、`problem_sheets`、`achievement_packs` 至少声明其一）。 |
| `problem_sheets[].id` | `string` | 是 | 题单唯一标识（匹配 `^[a-z0-9][a-z0-9:_-]{0,63}$`，须与题单 TOML 内的 `id` 一致）。 |
| `problem_sheets[].name` | `LocalizedText` | 否 | 可选显示名称覆写（缺省时读取题单 TOML 内的 `name`）。 |
| `problem_sheets[].entry` | `string` | 是 | 插件内相对路径（兼容别名 `file`），须以 `.toml` 结尾，不得包含 `..` 或符号链接。 |
| `[[achievement_packs]]` | `table[]` | 否* | 成就包定义列表（`skill_trees`、`problem_sheets`、`achievement_packs` 至少声明其一）。 |
| `achievement_packs[].id` | `string` | 是 | 成就包标识（同插件内唯一，遵循与插件 `id` 相同的字符规范）。 |
| `achievement_packs[].name` | `LocalizedText` | 是 | 显示名称（纯字符串或 `{ zh = "...", en = "..." }`，不可为空）。 |
| `achievement_packs[].entry` | `string` | 是 | 插件内相对路径，须以 `.toml` 结尾，不得包含 `..` 或符号链接。 |

### 4.2 `trees/*.toml` 字段

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :---: | :--- |
| `[[domains]]` | `table[]` | 预设必填 | 领域列表（上限 16 个）。 |
| `domains[].id` | `string` | 是 | 领域唯一标识，不可为空。 |
| `domains[].name` | `LocalizedText` | 是 | 领域名称（纯字符串或 `{ zh = "...", en = "..." }`）。 |
| `domains[].order` | `u32` | 否 | 排序权重；未指定时按声明顺序排列。 |
| `[[nodes]]` | `table[]` | 预设必填 | 技能节点列表（上限 256 个）。 |
| `nodes[].id` | `string` | 是 | 节点唯一标识，不可为空；同时会自动作为该节点的一条归一化匹配标签。 |
| `nodes[].domain` | `string` | 是 | 所属领域 `id`。`preset` 模式下须存在于同文件 `[[domains]]`；`overlay` 模式下可引用基础树的领域。 |
| `nodes[].name` | `LocalizedText` | 是 | 节点名称。 |
| `nodes[].prereqs` | `string[]` | 否 | 前置节点 `id` 列表。不得自引用或成环；画布层次按领域内前置关系自动分层，无需手动指定列号；`preset` 模式下所有前置节点须存在于本树中。 |
| `nodes[].tags` | `string[]` | 否 | 归因匹配标签列表。 |
| `nodes[].sheet_sections` | `string[]` | 否 | 反向绑定的题单章节列表，格式为 `"<sheet_id>/<section_id>"`；引擎会与题单章节的 `skill_nodes` 自动合并为双向索引。 |
| `[nodes.thresholds]` | `table` | 否 | 单节点 0–100 熟练度升级阈值覆写（见下表）。 |
| `[tag_aliases]` | `map<string, string[]>` | 否 | 按节点 `id` 增量追加匹配标签，例如 `segtree = ["lazy-tag"]`。 |

#### `[nodes.thresholds]` 统一 0–100 熟练度阈值与 5 级命名

每个节点并行计算**题单章节路径**（必做占 75%、选做占 25%，纯必做或纯选做按 100% 计）与**标签通用路径**（按无 Rating 15 分及分层分值累加），叠加已验证算法模板固定 `+15` 分（封顶 `100`）并取较高值，派生 5 级熟练度（`untouched` 未接触 / `learning` 学习中 / `novice` 入门 / `familiar` 熟悉 / `proficient` 熟练）：

| 字段 | 类型 | 默认值 | 说明 |
| :--- | :--- | :---: | :--- |
| `familiar_proficiency` | `u8` | `50` | 达到 `familiar`（熟悉）所需的最低 0–100 熟练度分值。 |
| `proficient_proficiency` | `u8` | `85` | 达到 `proficient`（熟练）所需的最低 0–100 熟练度分值（同时存在必做与选做题的题单路径还要求必做题全部完成）。 |

### 4.2.1 `sheets/*.toml` 题单 Schema 与双向绑定

```toml
id = "icpc-sprint-sheet"
name = { zh = "区域赛冲刺题单", en = "Regional Sprint Sheet" }
description = { zh = "面向数据结构专题的精选训练题单。", en = "Curated data-structure practice sheet." }

[attribution]
author = "Your Team"
license = "CC BY-SA 4.0"
source_url = "https://example.com/sheet"

[[sections]]
id = "segtree-core"
name = { zh = "线段树核心", en = "Segment Tree Core" }
skill_nodes = ["segtree"]   # 推荐声明方向：复用默认技能树零改动

  [[sections.items]]
  platform = "luogu"
  problem_key = "P3372"
  title = "线段树 1"
  url = "https://www.luogu.com.cn/problem/P3372"
  required = true           # 默认 true；false 表示选做题
  note = { zh = "区间加与区间求和基础模板", en = "Range add and range sum baseline" }

  [[sections.items]]
  problem_id = "my-custom-segtree"   # 或直接关联工作区题库题目 ID
  required = false
```

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :---: | :--- |
| `id` | `string` | 是 | 题单唯一标识（`^[a-z0-9][a-z0-9:_-]{0,63}$`），须与 `manifest.toml` 中声明的 `id` 一致。 |
| `name` | `LocalizedText` | 是 | 题单显示名称。 |
| `description` | `LocalizedText` | 否 | 题单简介。 |
| `[attribution]` | `table` | 否 | 来源署名与许可（`author`、`license`、`source_url`、`homepage_url`、`notice`），链接仅允许 `http://` 或 `https://`。 |
| `[[sections]]` | `table[]` | 否 | 章节列表（单份题单上限 `256` 章节，章节 `id` 须唯一）。 |
| `sections[].skill_nodes` | `string[]` | 否 | 绑定的技能节点 ID 列表；引用不存在的节点时仅输出 warning 不阻断加载。 |
| `[[sections.items]]` | `table[]` | 否 | 题目条目（单份题单总计上限 `2000` 条）；每条须至少提供 `(platform + problem_key)` 或 `problem_id` 之一，可选 `title`（只写题名，不要重复题号；以题号开头时 `xcpc plugin check` 会给出警告）、`url`、`rating`、`required`（默认 `true`）、`note`。 |

#### `LocalizedText`、标签归一化与 Codeforces 粗粒度标签隔离建议

- **`LocalizedText`**：所有文案字段既可写为纯字符串（`"Graph Theory"`），也可写为双语映射表（`{ zh = "图论", en = "Graph Theory" }`）。
- **标签归一化规则**：所有题目、`tags`、节点 `id` 和算法模板 `slug`/`tags` 在匹配前都会执行统一归一化——去除首尾空白、转小写、将空白字符与 `_` 替换为 `-`、合并连续的 `-` 并去除尾部 `-`（例如 `"Binary Search"`、`"binary_search"` 与 `"binary-search"` 等价）。
- **Codeforces 粗粒度标签隔离**：Codeforces 题目常带有极粗粒度的总标签（如 `dp`、`data structures`、`trees`、`graphs`、`math`、`strings`、`geometry`、`number theory`、`implementation`）。设计自定义 `preset` 或 `overlay` 时，**应将每个粗粒度标签仅绑定到对应的单个主干节点**，不要重复挂载到细分叶子节点（如同时把 `strings` 挂在 `kmp`、`manacher`、`sam` 上），否则一次 AC 会错误点亮整片子树。

### 4.3 `achievements/*.toml` 字段

顶层使用 `[[achievements]]` 数组声明（单个包及最终合并结果均不超过 128 项）：

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :---: | :--- |
| `id` | `string` | 是 | 成就唯一标识，不可为空。若与内置或其他低优先级包同 `id`，后加载者覆写前者。 |
| `title` | `LocalizedText` | 是 | 成就标题。 |
| `description` | `LocalizedText` | 否 | 成就描述文案，写「做到什么」（如「累计做出 {n} 道题」）；`{n}` 会替换为用户正在冲击的下一阶目标（满阶后为最高阶目标）。 |
| `icon` | `string` | 是 | 宿主线性图标名，必须位于下方 34 个白名单图标内。 |
| `kind` | `string` | 否 | `"tiered"`（默认，1–4 级阶梯成就）、`"highlight"`（单级高光成就）或 `"hidden"`（解锁前折叠详情的隐藏成就）。 |
| `hidden_hint` | `LocalizedText` | 否 | `kind = "hidden"` 在未解锁时展示的线索提示。 |
| `tiers` | `u64[]` | 分级必填 | `tiered` 须提供 1–4 个**严格递增的正整数**；`highlight` 与 `hidden` 最多提供 1 个正整数，省略时默认为 `[1]`。 |
| `display_tier` | `u8` | 否 | 仅对单级 `highlight` / `hidden` 生效，指定解锁后徽章视觉等级（`1..=4`）。 |
| `unit` | `LocalizedText` | 否 | 进度数值单位（如 `{ zh = "题", en = "problems" }`）。 |
| `[achievements.rule]` | `table` | 是 | 声明式评估规则，包含 `metric` 与对应指标支持的可选过滤字段。 |

### 4.4 全部 26 种 `AchievementMetric` 指标原语

Rust Core 按事件时间戳升序遍历全量历史记录，确定性评估以下 26 种原语（均使用 `snake_case`）：

| `metric` | 类别 | 计算含义 | 支持的 `[achievements.rule]` 过滤字段 |
| :--- | :--- | :--- | :--- |
| `ac_count` | 累计统计 | 去重后的 AC 题目总数。 | `min_difficulty`, `tags`, `platform`, `domain_id`, `upsolved_only` |
| `longest_streak_days` | 累计统计 | 最长连续有 AC 记录的本地自然日天数。 | 无 |
| `contest_count` | 累计统计 | 评分历史中的计分比赛场次。 | `platform` |
| `editorial_count` | 累计统计 | 工作区中已撰写题解（`editorial.md`）的题目数。 | 无 |
| `verified_snippet_count` | 累计统计 | 工作区中已通过验证的算法模板数量。 | 无 |
| `skill_lit_count` | 累计统计 | 当前技能树中已点亮（`novice` / `familiar` / `proficient`，含实绩、推断与自评）的节点数。 | `domain_id` |
| `skill_proficient_count` | 累计统计 | 技能树中达到熟练（`proficient`，含实绩、推断与手动自评）的节点数。 | 无 |
| `distinct_languages` | 累计统计 | AC 提交中覆盖的不同归一化编程语言家族数（如 `c++`、`python`、`rust`）。 | 无 |
| `distinct_platforms` | 累计统计 | 达到单平台最低 AC 题数的非本地 OJ 平台数。 | `min_ac_per_platform`（默认 `1`，须 `>= 1`） |
| `max_daily_ac` | 累计统计 | 单个本地自然日内通过的最多去重题数。 | 无 |
| `max_contest_rating` | 累计统计 | 比赛评分历史中的最高赛后 Rating（`rating_after > 0`）。 | `platform` |
| `max_rating_gain` | 累计统计 | 单场计分比赛的最大正 Rating 涨幅（`rating_after - rating_before`）。 | `platform` |
| `longest_rating_gain_streak` | 累计统计 | 同一平台内连续获得正 Rating 涨幅的最长场次。 | `platform` |
| `in_contest_ac` | 累计统计 | 比赛窗口期内赛中通过的去重题目数。 | `min_difficulty`, `platform` |
| `all_domains_lit` | 累计统计 | 技能树所有领域中，已点亮节点数（含实绩、推断与自评）的最小值（衡量均衡发展）。 | 无 |
| `longest_clean_ac_streak` | 累计统计 | 连续首次提交即 AC（无前置非 AC 提交）的 OJ 同步题目数。 | 无 |
| `max_monthly_active_days` | 累计统计 | 单个自然月（`YYYY-MM`）内有 AC 的最多不同本地天数。 | 无 |
| `sheet_items_solved` | 累计统计 | 跨题单（或指定题单内）去重已 AC 的题单条目总数。 | `sheet_id` |
| `sheet_sections_completed` | 累计统计 | 已完成的题单章节数（默认全部必做题 AC；`include_optional = true` 时要求全部题目 AC）。 | `sheet_id`, `include_optional` |
| `sheets_completed` | 累计统计 | 已完整通关的题单数（题单内所有章节均完成）。 | `sheet_id`, `include_optional` |
| `one_shot_ac` | 事件匹配 | 零失误一次通过（首交即 AC）的事件次数。 | `min_difficulty` |
| `comeback_ac` | 事件匹配 | 在经历多次非 AC 尝试后首次通过的逆转事件次数。 | `min_failed_attempts`（默认 `1`，须 `>= 1`）, `min_difficulty` |
| `post_contest_upsolve` | 事件匹配 | 赛中提交未过、赛后成功补题的事件次数。 | `within_days`（须 `>= 1`） |
| `local_hour_ac` | 事件匹配 | 本地小时落在 `[hour_start, hour_end)` 窗口内的 AC 提交次数（支持跨午夜，如 `22..4`）。 | `hour_start`（`0..=23`）, `hour_end`（`0..=24`，且 `!= hour_start`）, `min_difficulty` |
| `domain_fully_lit` | 事件匹配 | 整域所有节点均已点亮（含实绩、推断与自评）的非空领域数量。 | `domain_id` |
| `domain_fully_proficient` | 事件匹配 | 整域所有节点均已熟练（含实绩、推断与自评）的非空领域数量。 | `domain_id` |

### 4.5 全部 34 个白名单图标（`icon`）

`achievements[].icon` 必须严格取自以下宿主内置线性图标白名单：

`activity` · `award` · `book-open` · `calendar` · `check-circle` · `clock` · `code` · `compass` · `cpu` · `crown` · `flag` · `flame` · `gem` · `git-branch` · `globe` · `hexagon` · `layers` · `map` · `medal` · `moon` · `mountain` · `pen-tool` · `rocket` · `rotate-ccw` · `shield` · `shield-check` · `sparkles` · `star` · `swords` · `target` · `terminal` · `trending-up` · `trophy` · `zap`

---

## 5. 本地联调、校验打包与排错

### 5.1 校验、链接与启用预设

```bash
# 1. 静态校验清单、TOML 语法、大小上限、DAG 无环性、图标白名单与指标规则
xcpc plugin check ./my-training-pack

# 2. 注册开发符号链接（保存 TOML 即刻生效，纯 training_pack 无需 trust）
xcpc plugin link ./my-training-pack

# 3. 使用 CLI 无头验证指定预设的评估输出（无需修改工作区配置）
xcpc -w /path/to/workspace training progression \
  --preset plugin:icpc-sprint-pack/regional-core \
  --json

# 4. 打包为可分发的 .zip（自动先执行 check，并输出 SHA-256）
xcpc plugin pack ./my-training-pack
```

若要将预设设为工作区默认，可在桌面端「训练 → 技能树」顶部的预设选择器中直接切换，或在工作区根目录的 `training/progression.toml` 中写入：

```toml
preset = "plugin:icpc-sprint-pack/regional-core"
```

### 5.2 校验上限与常见问题排查

| 限制 / 错误场景 | 具体规则与排查建议 |
| :--- | :--- |
| **总体积上限（2 MiB）** | 纯 `training_pack` 插件解压后总大小及所有声明的 TOML 资源总字节数不得超过 `2 MiB`（`2,097,152` 字节）。 |
| **领域与节点上限** | 单棵技能树最多 `16` 个 `domains`、`256` 个 `nodes`（含合并后的最终技能树）。 |
| **题单上限与告警** | 单份题单最多 `256` 章节、总计 `2000` 条目，URL 仅允许 `http://`/`https://`；`skill_nodes` 引用不存在的节点时仅在校验报告中输出 `warning` 而不阻断加载。 |
| **成就数量上限** | 单个成就包以及插件合并/最终解析后的成就总数不得超过 `128` 项。 |
| **DAG 成环或自引用** | `prereqs` 不能包含节点自身，也不能形成环路；`preset` 模式下 `domain` 与 `prereqs` 引用的 ID 必须存在于同一文件中。 |
| **符号链接与路径穿越** | `entry` 须为插件目录内的相对 `.toml` 路径，禁止 `..`、绝对路径、反斜杠 `\` 以及目录/文件级符号链接。 |
| **非法图标或指标规则** | `icon` 不在 34 个白名单内、`metric` 拼写错误、`tiers` 未严格递增或超过 4 级、`display_tier` 不在 `1..=4`、`local_hour_ac` 的 `hour_start == hour_end` 或越界、`within_days` / `min_failed_attempts` / `min_ac_per_platform` 为 `0` 均会导致校验失败。 |
| **运行时跳过保护** | 某个 `training_pack` 插件校验失败时，宿主会跳过该插件并记录结构化错误，不会影响其他插件或内置默认技能树的正常运行。 |
