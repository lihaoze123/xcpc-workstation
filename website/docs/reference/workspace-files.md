---
title: 配置文件速查
---

# 配置文件速查

XCPC Workstation 采用**开放目录作为单一事实源**，所有做题元数据、笔记、训练配置、算法模板、团队参考手册（TRD）与命题文件均以人类可读的纯文本 TOML / JSON / Markdown 存储，天然适合 Git 版本管理与人工审阅。本页将**选手日常与通用配置前置**，命题与出版配置置于后半部分。

> **未知字段与注释保留策略**：Core 对 `workspace.toml`、`problem.toml`、`contest.toml`、`snippet.toml`、`trd.toml`、`ai.toml`、`theme.toml`、`.xcpc/profile.toml`、`.xcpc/info.toml` 与 `practice/**/meta.toml` 的写操作均采用原子落盘（临时文件 + rename）并保留注释与未知字段。

---

## 工作区目录结构与多机 Git 同步

采用**全局底座 + 工作区覆盖**的分层存储模型：本机 `<dataDir>` 始终作为默认底座，工作区中存在对应文件时优先覆盖。工作区仅保存可跨机迁移、不含凭据与本机绝对路径的数据；敏感凭据（系统钥匙串）、本机绝对路径及可重建缓存严格留在本机。

```text
<workspace>/
├── workspace.toml                  # 工作区根标识与共享排版配置
├── .gitignore                      # 新建默认仅忽略 build/ 与 .xcpc/cache/
├── .xcpc/                          # 工作区级可同步个人配置（可选进 Git）
│   ├── profile.toml                # 做题布局偏好、外观/侧栏、公开 OJ Handle、扩展清单
│   ├── info.toml                   # 自定义信息源（RSS/导航/远程榜单）与自定义导航条目
│   ├── theme.toml                  # 可选：自定义配色/字号覆写（叠加在全局 theme.toml 之上）
│   └── cache/                      # 纯本地派生缓存（固定写入 .gitignore，绝不进 Git）
│       └── thumbs/                 # 素材缩略图缓存
├── practice/
│   ├── template.cpp                # 可选：工作区个人 C++ 代码骨架（覆盖全局模板）
│   └── ...                         # 做题目录（meta.toml、main.cpp、samples/、stress/）
├── training/
│   ├── logs.jsonl                  # 手动训练状态流水
│   ├── bindings.json               # 本地 VP → OJ 比赛绑定
│   ├── difficulty.toml             # 5 档自评难度
│   ├── progression.toml            # 技能树、题单与成就定制
│   ├── skill-states.toml           # 技能节点手动状态覆写
│   ├── practice-groups.json        # 做题自定义分组
│   ├── sheets/*.toml               # 自定义题单
│   └── vp/                         # 本地 VP 场次与提交时间线（每场一文件，进 Git）
│       └── <session_id>.json
├── notes/                          # 时间流富文本笔记（<id>.md 与 notes/assets/）
├── snippets/                       # 算法模板库（snippets/<slug>/）
├── trds/                           # 团队参考手册（trds/<id>/）
├── templates/                      # 工作区 Typst 排版模板与 preamble.typ
├── problems/                       # 题库（problems/<slug>/）
└── contests/                       # 比赛组卷与定稿快照（contests/<id>/）
```

### 多机 Git 同步指南

1. **自动激活与多人出题仓隔离**：
   - 通过「快速开始」或「新建工作区 → 刷题训练」创建的个人空间会自动生成并激活 `.xcpc/profile.toml`；通过「出题与排版」或 `xcpc init` 新建的多人命题仓默认不创建 `.xcpc/` 个人配置，避免污染协作仓库。
   - 可随时在 **「设置 → 工作区」** 开启或关闭「在当前工作区保存个人配置（`.xcpc/`）」。若既有 `.gitignore` 忽略了整个 `.xcpc/`，可将其改为 `.xcpc/cache/` 以随 Git 同步个人配置。
2. **换机 `git clone` 即刻恢复**：
   - 在新机器克隆仓库并打开工作区后，VP 历史（`training/vp/*.json`）、代码骨架（`practice/template.cpp`）、做题布局、外观/侧栏偏好、公开 OJ Handle 与自定义信息源自动生效。
   - 若 `.xcpc/profile.toml` 声明了本机尚未安装的外部扩展或插件仓库，应用**绝不静默下载执行**，而是提示「补装扩展」并在单次权限信任确认后批量安装；终端环境可运行 `xcpc plugin sync-workspace`（涉及可执行权限的扩展附 `--trust`）完成同步。
3. **严格排除在本机的项目**：
   - OJ 登录 Cookie、AI 服务商 API Key（系统钥匙串 / `<dataDir>/ai/credentials.json`）、外部做题根目录 `root_dir`、自定义编辑器命令 `editor_command`、编译器路径覆写、窗口几何以及可重建重缓存数据库（`<dataDir>/{oj_sync.db, info.db, wiki_index.db, board_cache/, plugins/}`）绝不写入工作区。

### `.xcpc/profile.toml`、`.xcpc/info.toml` 与 `training/vp/<session_id>.json`

- **`.xcpc/profile.toml`**：按节保存可迁移个人偏好，所有字段均可选（缺省自动回退本机 `<dataDir>` 底座）：
  - `[practice]`：`path_template_contest`、`path_template_single`、`path_template_vp`、`source_file_template`、`companion_enabled`、`companion_ports`、`companion_action`、`editor_preset` 与 `[practice.platform_aliases]`；
  - `[appearance]`：`theme_preset`、`language`、`nav_order`、`nav_hidden`、`practice_group_by`、`library_group_by`、`ai_enabled`、`ai_mode`；
  - `[accounts]`：各 OJ 公开 Handle（不含 Cookie）；
  - `[extensions]`：`[[extensions.repos]]`（自定义插件源）与 `[[extensions.plugins]]`（已装扩展 ID 与启用状态）。
- **`.xcpc/info.toml`**：保存用户手工添加的远程信息源（`[[sources]]`，不含本机绝对路径的 `local_board` 与抓取缓存）与自定义导航条目（`[[custom_nav]]`），打开工作区时按稳定 `id` 同步至本地检索索引。导出至 `.xcpc/info.toml` 时会自动将 URL 中的认证凭据、敏感查询参数以及 `config_json` 中的密钥字段替换为 `[REDACTED]`。
- **`training/vp/<session_id>.json`**：每场本地 VP 独立存为一个 JSON 文件，记录 `id`、`contest_id`、`contest_title`、`team_name`、`started_at`、`ended_at`、`elapsed_seconds`、`apply_freeze`、`rule_set`、终榜汇总及按 `(timestamp_seconds, id)` 升序排列的 `runs` 数组，避免多机合并冲突。

---

## 1. `<dataDir>/practice.toml`（本机做题环境与接题底座）

位于用户全局数据目录 `<dataDir>/practice.toml`（可选，不写入工作区，不进 Git），作为本机默认底座；当工作区激活 `.xcpc/profile.toml` 或存在 `practice/template.cpp` 时，可迁移字段与代码骨架优先取工作区配置（本机路径项 `root_dir` 与 `editor_command` 始终仅存本机）。由桌面端 **「设置 → 做题」** 读写，也供 `xcpc practice` / `xcpc run` / `xcpc stress` CLI 共享。

### 字段说明

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `root_dir` | `string` | 否 | `<workspace>/practice` | 可选的外部做题根目录（支持前导 `~`，如 `"~/cp"`）；留空时使用当前工作区下的 `practice/`。 |
| `path_template_contest` | `string` | 否 | `"{platform}/{contest}/{index}"` | 比赛场次题目的子目录路径模板。 |
| `path_template_single` | `string` | 否 | `"{platform}/{id}"` | 单题的子目录路径模板。 |
| `path_template_vp` | `string` | 否 | `"vp/{contest}/{index}"` | 本地 VP 题目的子目录路径模板。 |
| `source_file_template` | `string` | 否 | `"main.cpp"` | 每个做题目录内生成的 C++ 源文件名模板（支持 `{index}.cpp`、`{id}.cpp` 等占位符）。 |
| `[platform_aliases]` | `table` | 否 | 内置常用简称 | 平台标准名到目录简称的映射（如 `codeforces = "cf"`、`atcoder = "atc"`）。 |
| `skeleton_default` | `string` | 否 | 内置模板 | 全局默认 C++ 代码骨架，支持 `{{title}}`、`{{url}}`、`{{platform}}`、`{{id}}`、`{{date}}` 占位符。 |
| `[skeleton_by_platform]` | `table` | 否 | `{}` | 按平台名或简称覆写的 C++ 代码骨架。 |
| `companion_enabled` | `bool` | 否 | `false` | 是否启用桌面端 Competitive Companion 浏览器接题监听。 |
| `companion_ports` | `u16[]` | 否 | `[10043]` | 接收器监听端口列表（仅绑定 `127.0.0.1`）。 |
| `companion_action` | `string` | 否 | `"notify"` | 收到单题后的默认动作：`"notify"`（仅提示）、`"open"`（切至做题小窗）或 `"editor"`（用外部编辑器打开源文件）。 |
| `editor_preset` | `string` | 否 | `"vscode"` | 外部编辑器预设：`"vscode"`、`"cursor"`、`"nvim"`、`"clion"` 或 `"custom"`。 |
| `editor_command` | `string` | 否 | `""` | 自定义外部编辑器命令模板（`editor_preset = "custom"` 时生效，支持 `{file}` 与 `{dir}` 占位符）。 |

### 最小示例

```toml
root_dir = "~/cp"
source_file_template = "main.cpp"
companion_enabled = true
companion_ports = [10043]
companion_action = "open"
editor_preset = "vscode"
```

---

## 2. `practice/**/meta.toml`（单题做题元数据）

位于每个本地做题目录内（如 `practice/codeforces/1999/A/meta.toml`），由 Competitive Companion 接题、`xcpc practice new` / `xcpc practice open` 或桌面端做题小窗自动生成并维护，未知字段在读写往返时原样保留。

### 字段说明

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `title` | `string` | 否 | `""` | 题目标题。 |
| `url` | `string` | 否 | — | 题目链接。 |
| `platform` | `string` | 否 | `""` | 所属平台标识（如 `"codeforces"`、`"atcoder"`、`"luogu"`）。 |
| `contest` | `string` | 否 | — | 所属比赛标识（同场多题供做题小窗 `Ctrl+Tab` 切换）。 |
| `index` | `string` | 否 | — | 比赛内题号（如 `"A"`、`"B"`）。 |
| `problem_key` | `string` | 否 | `""` | 规范化题目键（如 `"codeforces:1999a"`），用于与训练看板和笔记联动。 |
| `time_limit_ms` | `u32` | 否 | `2000` | 时间限制（毫秒）。 |
| `memory_limit_mb` | `u32` | 否 | `256` | 内存限制（MiB）。 |
| `checker` | `string` | 否 | `"wcmp"` | 样例比对器：支持 9 种内置 `testlib.h` 评测器（`wcmp`、`ncmp`、`fcmp`、`lcmp`、`rcmp4`、`rcmp6`、`rcmp9`、`yesno`、`nyesno`），也支持填写自定义 `testlib.h` 评测器源文件路径（相对题目目录或绝对路径）。 |
| `source_file` | `string` | 否 | `"main.cpp"` | 目录内的有效源码文件名。 |
| `cpp_std` | `string` | 否 | 继承全局默认 | 单题 C++ 标准覆写，可选 `"c++17"`、`"c++20"` 或 `"c++23"`。 |
| `define_local` | `bool` | 否 | 继承全局默认 | 单题是否定义 `-DLOCAL` 宏。 |
| `extra_flags` | `array<string>` | 否 | 继承全局默认 | 单题附加编译参数列表，每个参数项均会校验并拒绝 Shell 元字符与控制字符。 |
| `use_pch` | `bool` | 否 | `true` | 单题是否启用 `bits/stdc++.h.gch` 预编译头缓存。 |
| `elapsed_seconds` | `u64` | 否 | `0` | 做题小窗停表累计用时（秒）。 |
| `created_at` / `updated_at` | `string` | 否 | `""` | 创建与最后更新时间（RFC 3339）。 |

省略 `cpp_std`、`define_local`、`extra_flags` 或 `use_pch` 时，系统依次继承 `<dataDir>/prefs.json` 中的全局默认编译参数与出厂默认值，即 `c++20`、开启 `-DLOCAL`、附加参数为空以及 `use_pch = true`。`extra_flags` 中的每个参数项均不允许包含空白、Shell 元字符或控制字符。

---

## 3. `notes/<id>.md`（笔记）

位于工作区 `notes/`，一条笔记一个 Markdown 文件，文件名（不含 `.md`）即笔记 ID；应用新建的笔记以创建时间命名（`YYYYMMDD-HHmmss.md`），粘贴的图片保存在 `notes/assets/`。

### Frontmatter 字段说明

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `created` | `string` | 否 | 创建时间（ISO-8601）。缺省时取文件名中的时间，再退回文件修改时间。 |
| `updated` | `string` | 否 | 最后编辑时间（ISO-8601），由应用在保存时更新。 |
| `links` | `table` | 否 | 关联对象，各项均为字符串数组且可省略：`problems`（`board:<比赛>/<题号>` 或 `<平台>:<题号>`）、`vps`（VP 会话 ID）、`wikis`（百科 `doc_uid`）、`skills`（技能节点 ID）、`snippets`（算法模板 slug）。 |

标签写在正文中（`#tag`，代码与公式除外）；frontmatter 中已有的 `tags` 会合并读取，应用不写入。其余未知字段在保存时原样保留。详见 [笔记](../notes/index.md)。

---

## 4. `training/difficulty.toml`（训练题目自评难度）

位于 `training/difficulty.toml`（可选，进 Git）。记录你给训练侧题目（做题、同步来的 OJ 题、VP 题）评的难度，由桌面端、`xcpc training difficulty` 或 MCP `set_training_difficulty` 原子写入，保留注释与其他条目。看板的难度分布、提交筛选与成就门槛都按它统计；没有自评的题沿用匹配到的题库题的 `difficulty`，再没有就是「未评定」。

### 字段说明

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `[problems]` | `table` | 否 | 键为训练键（小写）：`<平台>:<题号>`，VP 题为 `board:<比赛>/<题号>`；值为 `1`–`5`（`1` 很简单 … `5` 很难）。 |

### 示例

```toml
[problems]
"codeforces:1999a" = 2
"atcoder:abc350_g" = 5
"board:icpc-2025-shanghai/c" = 4
```

---

## 5. `training/bindings.json`（本地 VP 与 OJ 比赛关联）

位于 `training/bindings.json`（可选，进 Git）。将本地 VP 的榜单比赛与对应 OJ 比赛（如 Codeforces Gym、QOJ）建立映射，使 OJ 同步记录能够自动核销 VP 赛后补题状态。

### 字段说明

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `contests` | `object` | 否 | 以榜单比赛 ID 为键的映射表。 |
| `contests.<board_id>.url` | `string` | 是 | 绑定的 OJ 比赛链接。 |
| `contests.<board_id>.problems` | `object` | 否 | 以榜单题号（如 `"A"`）为键的题目绑定表，每项包含 `url`、可选 `platform`、`id` 与 `manual`（手动绑定标记，重绑整场时保留）。 |

### 示例

```json
{
  "contests": {
    "icpc-2025-shanghai": {
      "url": "https://qoj.ac/contest/1817",
      "problems": {
        "A": { "url": "https://qoj.ac/problem/9601", "platform": "qoj", "id": "9601" }
      }
    }
  }
}
```

---

## 6. `training/logs.jsonl`（手动训练日志）

位于 `training/logs.jsonl`（可选，进 Git）。采用只追加（append-only）的 JSON Lines 格式，每行是一条独立的 JSON 对象，记录手动标记的训练状态变更或外站/线下训练条目；运行时与全局 `<dataDir>/oj_sync.db` 合并统计。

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

## 7. `training/progression.toml`（技能树、题单与成就定制）

位于 `training/progression.toml`（可选）。用于切换激活的算法技能树预设（内置预设或 `training_pack` 插件提供的图谱）、禁用指定内置或插件题单，并在其上叠加自定义标签别名、领域、技能节点或声明式成就。完整字段规则详见 [训练内容包插件](../plugins/training-packs.md)。

### 字段说明

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `preset` | `string` | 否 | `"builtin:xcpc-default"` | 基底技能树预设 ID（如 `"builtin:xcpc-default"` 或插件预设 `"plugin:<plugin-id>/<tree-id>"`）。 |
| `disabled_sheets` | `string[]` | 否 | `[]` | 需隐藏并排除出熟练度/推荐/成就计算的题单 ID 列表（如 `["builtin:sfoi-luogu"]`）。 |
| `[tag_aliases]` | `table` | 否 | `{}` | 按节点 ID 追加的标签别名映射（`<node_id> = ["tag1", "tag2"]`），与预设原有标签合并生效。 |
| `[[domains]]` | `table[]` | 否 | `[]` | 新增或覆写算法领域：`id`（必填）、`name`（字符串或 `{ zh, en }`，必填）、`order`（排序权重，可选）。 |
| `[[nodes]]` | `table[]` | 否 | `[]` | 新增或覆写技能节点：`id`、`domain`、`name`（均为必填）、`prereqs`（前置节点 ID 列表）、`tags`（匹配标签列表）、`sheet_sections`（双向绑定的题单章节列表 `"<sheet_id>/<section_id>"`）、`thresholds`（可选 `{ familiar_proficiency, proficient_proficiency }`，默认 `50` / `85`）。 |
| `[[achievements]]` | `table[]` | 否 | `[]` | 新增或覆写声明式成就：`id`、`title`、`icon`（宿主白名单图标名）、`rule`（含 `metric` 及可选过滤条件）为必填；可选 `description`、`kind`（`"tiered"` / `"highlight"` / `"hidden"`）、`tiers`、`display_tier`、`unit`、`hidden_hint`。 |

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
```

---

## 8. `training/skill-states.toml`（技能节点手动状态覆写）

位于 `training/skill-states.toml`（可选）。记录用户在桌面端技能树检查器（单节点或领域批量标记）、`xcpc training skill-set` 或 `xcpc training domain-set` 中设置的手动状态覆写，以原子写入持久化，绝不修改 `problem.toml`。仅保存非 `auto` 条目；恢复为 `auto` 时会自动移除对应键与时间戳。

### 字段说明

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `[states]` | `table` | 否 | `<node_id> = "learning" \| "proficient"` 映射表。`auto` 状态不写入本文件。 |
| `[marked_at]` | `table` | 否 | `<node_id> = "<RFC 3339>"` 映射表，记录每个手动覆写的标记时间，供成就达成日期回溯使用。 |

### 最小示例

```toml
[states]
bbst = "learning"
dsu = "proficient"

[marked_at]
bbst = "2026-11-28T10:00:00Z"
dsu = "2026-11-28T10:05:00Z"
```

---

## 9. `training/sheets/<sheet-id>.toml`（工作区训练题单）

位于 `training/sheets/<sheet-id>.toml`（可选，进 Git）。用于定义工作区可编辑题单，与内置题单和 `training_pack` 插件题单共享同一 TOML Schema；ID 相同时覆写低优先级来源。AC 状态绝不写入题单文件，在运行时实时派生。

### 字段说明

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `id` | `string` | 是 | 题单 ID，须匹配 `^[a-z0-9][a-z0-9:_-]{0,63}$` 并与文件名一致。 |
| `name` | `string \| { zh, en }` | 是 | 题单展示名称。 |
| `description` | `string \| { zh, en }` | 否 | 题单简介。 |
| `[attribution]` | `table` | 否 | 可选署名与许可信息：`author`（必填）、`license`、`source_url`、`homepage_url`、`notice`。 |
| `[[sections]]` | `table[]` | 否 | 章节列表：`id`、`name`、`description`、`skill_nodes`（关联技能节点 ID 列表）、`items`。 |
| `[[sections.items]]` | `table[]` | 否 | 题目条目：须至少提供 `(platform + problem_key)` 或 `problem_id` 之一；可选 `title`、`url`（仅允许 `http://` / `https://`）、`rating`、`required`（默认 `true`）、`note`。 |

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

## 10. `<dataDir>/ai/ai.toml`（内置 AI 助手配置）

位于用户全局数据目录 `<dataDir>/ai/ai.toml`（可选，不写入工作区，不进 Git）。由桌面端 **「设置 → AI」** 管理，使用 `toml_edit` 原位修改并保留注释。**API Key 绝不写入本文件**，默认托管于操作系统钥匙串，也可通过 `api_key_env` 从环境变量读取。

### 字段说明

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `default_provider` | `string` | 否 | — | 默认选中的服务商 `id`。 |
| `default_model` | `string` | 否 | — | 默认选中的模型 `id`。 |
| `max_tool_steps` | `usize` | 否 | `25` | 单回合最大连续工具调用步数。 |
| `proxy` | `string` | 否 | 遵循系统代理 | 可选显式 HTTP / HTTPS / SOCKS5 代理地址（如 `"http://127.0.0.1:7890"`）。 |
| `[[providers]]` | `table[]` | 否 | `[]` | 服务商列表：`id`、`name`、`base_url`、可选 `api_key_env`（环境变量名）、`headers`（额外请求头）、`temperature`、`models`。 |
| `[[providers.models]]` | `table[]` | 否 | `[]` | 模型列表：`id`（必填）、`name`、`vision`（是否支持多模态图片输入）。 |

### 最小示例

```toml
default_provider = "openai"
default_model = "gpt-4o"
# proxy = "http://127.0.0.1:7890"

[[providers]]
id = "openai"
name = "OpenAI"
base_url = "https://api.openai.com/v1"
api_key_env = "OPENAI_API_KEY"

  [[providers.models]]
  id = "gpt-4o"
  name = "GPT-4o"
  vision = true
```

---

## 11. `<dataDir>/theme.toml` 与 `.xcpc/theme.toml`（外观主题配置）

用户全局数据目录 `<dataDir>/theme.toml`（可选，不进 Git）作为外观底座；当工作区存在可选的 `<workspace>/.xcpc/theme.toml` 时，其 `[colors.*]`、`[editor]` 与 `[radius]` 字段会叠加在全局配置之上（配色预设 ID 优先取 `.xcpc/profile.toml` 的 `appearance.theme_preset`）。在桌面端 **「设置 → 外观」** 中切换预设时会自动原子更新配置，并完整保留注释与手动微调项。

### 字段说明

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `preset` | `string` | 否 | `"default"` | 内置配色预设 ID：`default`、`sage-green`、`baby-blue`、`lavender-mist`、`mint-breeze`、`rose-blush`、`sage-meadow`、`indigo-dusk`、`amber-glow`。 |
| `[colors.light]` | `table` | 否 | `{}` | 浅色模式语义色覆写（十六进制颜色值，在 `preset` 之上叠加）。 |
| `[colors.dark]` | `table` | 否 | `{}` | 深色模式语义色覆写（同上）。 |
| `[editor]` | `table` | 否 | `{}` | 编辑器排版配置：`font_family`（字体族）、`font_size`（11–22）、`line_height`（16–36）。 |
| `[radius]` | `table` | 否 | `{}` | 全局圆角配置：`base`（0–20）。 |

### 最小示例

```toml
preset = "sage-green"

[editor]
font_family = "JetBrains Mono"
font_size = 14
line_height = 22

[radius]
base = 8
```

---

## 12. `snippet.toml`（算法模板元数据与验证源）

位于 `snippets/<slug>/snippet.toml`。同目录包含 `code.hpp`（纯公式/结论卡可省略）、`notes.md` 与验证代码。模板间依赖关系由 Core 从 `code.hpp` 中的 `#include "<slug>/code.hpp"` 自动解析；验证状态缓存于 `.xcpc/snippet-verify/<slug>.json`，不污染本文件。

### 字段说明

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `title` | `string` | 是 | 算法模板标题。 |
| `tags` | `string[]` | 否 | 分类标签列表。 |
| `time_complexity` | `string` | 否 | 时间复杂度说明（兼容别名 `time-complexity`）。 |
| `space_complexity` | `string` | 否 | 空间复杂度说明（兼容别名 `space-complexity`）。 |
| `description` | `string` | 否 | 简短用途说明。 |
| `source_problem` | `string` | 否 | 提取来源的工作区题目 ID（兼容别名 `source-problem`）。 |
| `[[verify]]` | `table[]` | 否 | 验证源声明，按 `kind` 分为三类：`self`（`file`）、`problem`（`problem` + `adapter`）、`library_checker`（`problem` + `adapter`）。 |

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

## 13. `trd.toml`（团队参考手册编排）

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

## 14. `workspace.toml`（工作区根配置）

位于工作区根目录，标识工作区边界并存放工作区级共享设置（侧栏导航的显隐与排序、界面主题等个人偏好保存在用户全局配置中，不写入 `workspace.toml`）。

### 字段说明

| 字段 | 类型 | 必填 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- | :--- |
| `template` | `string` | 否 | — | 工作区默认题面模板名（如 `"olymp-classic"`、`"cnoi-classic"`、自定义 `templates/<name>.typ`，或插件模板 `"plugin:<plugin-id>/<template-id>"`）。 |
| `editorial-template` | `string` | 否 | — | 工作区默认独立题解模板名（支持 `templates/<name>.typ` 或 `"plugin:<plugin-id>/<template-id>"`）；省略时题解沿用题面模板。 |
| `groups` | `string[]` | 否 | `[]` | 声明的持久化题目分组列表（按声明顺序展示）。 |
| `[template-options.<tpl>]` | `table` | 否 | `{}` | 工作区级默认模板参数，按模板 ID 命名空间隔离（被比赛/单题同名键覆写）。 |
| `[audit]` | `table` | 否 | `{}` | 工作区级默认验题体检策略与阈值，按 `workspace.toml` → `contest.toml` → CLI/MCP `--fail-on`/`--strict` 逐层覆写。支持 5 个短横线键（亦兼容下划线别名）：`fail-on`（`"none"` / `"error"` / `"warning"`，默认 `"none"`）、`max-single-file-bytes`（单测试文件体积预警上限，默认 20 MiB）、`max-cumulative-std-ms`（标程累计运行耗时预警上限，默认 `30000` ms）、`max-std-time-ratio`（标程最慢用时与时限比值上限，默认 `0.50`）、`min-ac-tle-margin-ratio`（最快 TLE 与最慢 AC 耗时比值下限，默认 `1.5`）。 |

### 最小示例

```toml
template = "olymp-classic"
groups = ["区域赛选拔", "热身赛"]

[template-options.olymp-classic]
body-size = "11pt"

[audit]
fail-on = "error"
max-single-file-bytes = 20971520
max-cumulative-std-ms = 30000
max-std-time-ratio = 0.50
min-ac-tle-margin-ratio = 1.5
```

---

## 15. `problem.toml`（题目元数据与构建规格）

位于 `problems/<slug>/problem.toml`。题目目录名 `<slug>` 即题目 ID，创建后不改名；个人训练记录绝不写入本文件。

### 核心字段

| 字段 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `title` | `string` | 是 | 题目名称。 |
| `group` | `string` | 否 | 所属持久化分组名称。 |
| `difficulty` | `integer` | 否 | 自己评的难度：`1` 很简单、`2` 简单、`3` 中等、`4` 难、`5` 很难。 |
| `tags` | `string[]` | 否 | 算法/题型标签列表。 |
| `author` | `string` | 否 | 出题人信息。 |
| `[limits]` | `table` | 否 | 时空与文件限制：`time`（如 `"1s"`）、`memory`（如 `"256MB"`）、`input`、`output`（省略或为空表示标准输入输出）。 |
| `[[source]]` | `table[]` | 否 | 外部 OJ 身份标识：`platform`（必填）、`id`（必填）、`url`（可选）、`difficulty`（可选，平台原生难度字符串，如 `"1600"` 或 `"入门"`，只作参考，不参与筛选与统计）。 |
| `[template-options.<tpl>]` | `table` | 否 | 单题级模板参数覆写，按模板 ID 命名空间隔离。 |

### 题目构建与导出字段（可选）

| 字段 | 类型 | 说明 |
| :--- | :--- | :--- |
| `[package]` | `table` | `checker`（`wcmp`/`ncmp`/`fcmp`/`lcmp`/`rcmp4`/`rcmp6`/`rcmp9`/`yesno`/`nyesno` 或 `"checker.cpp"`，省略时优先使用 `checker.cpp` 否则 `wcmp`）；`runs`（多轮通信轮数，`>= 2` 启用）。 |
| `[[subtask]]` | `table[]` | OI 子任务：`id`（必填）、`score`（非负整数，必填）、`depends`（依赖子任务 ID 列表）、`scoring`（`"min"` 捆绑计分或 `"sum"` 均分，默认 `"min"`）。 |
| `[[test]]` | `table[]` | 测试点声明：手工文件 `file`（如 `"tests/hand-01.in"`）或生成器 `gen`（对应 `generators/<gen>.cpp`）+ `args`（支持 `{i}` 展开为 `1..=repeat`）、`repeat`、`tag`、`name`、`sample`（`true` 时写回 `samples/`）、`subtask`。 |
| `[solutions.<name>]` | `table` | 解法声明（对应 `solutions/<name>.cpp`）：`main`（是否为主标程）、`expect`（期望结论，如 `"AC"` 或 `["WA", "TLE"]`）、`tags`（仅在匹配标签的测试点上运行）、`score`（期望总分，整数或 `[min, max]`）、`subtasks`（按子任务 ID 映射期望结论）。 |
| `[[attachment]]` | `table[]` | 题目附件声明：`file`（必填，相对于题目目录的文件路径）、`name`（可选，导出 Hydro 数据包时写入 `additional_file/` 的自定义文件名，省略时使用原文件名）。 |

> **函数式交互题 `grader/` 目录约定**：在 `problems/<slug>/grader/` 下放置 `grader.cpp`（评测链接用交互库）与头文件 `*.h` / `*.hpp` 即自动启用函数式交互评测（可与 `interactor.cpp` 组合为双进程模式）；可选提供 `grader/sample_grader.cpp` 作为下发给选手的本地调试交互库。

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

## 16. `contest.toml`（比赛组卷与覆写）

位于 `contests/<id>/contest.toml`。比赛通过**活引用**关联题库中的题目；`[[problem]]` 覆写仅允许修改元数据与单题模板选项，不覆写题面正文、样例或配图。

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
| `[audit]` | `table` | 否 | 继承 `workspace.toml` | 比赛级验题体检策略与阈值覆写，支持与 `workspace.toml` 相同的 5 个键：`fail-on`、`max-single-file-bytes`、`max-cumulative-std-ms`、`max-std-time-ratio`、`min-ac-tle-margin-ratio`（兼容下划线别名）；其中 `fail-on` 会被 CLI `--fail-on`/`--strict` 或 MCP `fail_on`/`strict` 参数覆写。 |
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
