# Spec：选手完整链路收敛与跨机零重配

> **状态**：待实施（2026-12-13 `/grill-me` 深度评估与逐项拍板定稿）
> **基线版本**：`v0.12.0`
> **关联文档**：[product.md](../product.md)、[architecture.md](../architecture.md)、[design-system.md](../design-system.md)、[roadmap.md](../roadmap.md)、[phase-10.5-competitor-loop-polish.md](../archive/specs/phase-10.5-competitor-loop-polish.md)、[phase-11-practice-companion-and-ai-coach.md](../archive/specs/phase-11-practice-companion-and-ai-coach.md)、[v0.12-convergence.md](../archive/specs/v0.12-convergence.md)

---

## 1. 背景、评估基准与核心边界

### 1.1 评估基准

以**现役高校 XCPC 选手主力**作为第一评估标尺：日常单刷 Codeforces / AtCoder / 洛谷 / 牛客 / QOJ、周末进行 5h 区域赛本地 VP、赛前维护可验证算法库与团队参考手册（TRD），目标是在不引入重型 IDE 与在线协同的前提下，**无痛替代零散工具链**并支持多机（如实验室机房 / 宿舍笔记本）长期主力使用。

截至 `v0.12.0`，选手六段主干链路已全部闭环，但实查代码暴露出 **5 处高杠杆接缝**：

| 优先级 | 收口主题 | 现状断层 | 目标体验 |
| :---: | :--- | :--- | :--- |
| **P0** | **工作区个人资产可迁移化（跨机零重配）** | VP 场次与提交记录锁在本机 `<dataDir>/info.db`，代码模板、路径模板、自定义信息源/导航与扩展清单也全在本机 `<dataDir>`；换机 `git clone` 工作区后 VP 历史与做题习惯丢失 | 领域事实按目录落盘（`training/vp/`、`practice/template.cpp`），可同步个人配置收口 `.xcpc/`，仅 `.xcpc/cache/` 默认忽略，凭据与重缓存留本机，换机 clone 即恢复全套工作台 |
| **P1** | **「快速开始」3 步可跳过新手清单** | 新手点「快速开始」只看到 OJ 账号绑定，推荐扩展、浏览器接题开关（默认关）、外部编辑器与编译器检测散落在 4 处 | 空白个人空间首访提供可跳过的 3 步一体化清单（装扩展与绑 OJ → 选编辑器与开接题 → 检编译器并开第一题），5 分钟完成切换 |
| **P1** | **做题详情代码回看与模板沉淀** | `PracticeDetailPane` 看不到本地 `main.cpp` 源码，也无法像笔记和出题题库那样一键沉淀为算法模板 | 做题详情内联折叠只读预览本地源码，并提供一键「沉淀为算法模板」入口 |
| **P2** | **5h VP 选赛筛选与就地绑题面** | 榜单页缺「仅看未打过」筛选；「关联 OJ 比赛」藏在「做题」右栏 `⋯`，开 VP 前与赛中均无法就地绑定 | 榜单页支持「仅看未打过」筛选；比赛详情页与赛中 `VpView` 顶栏菜单就地支持关联 OJ 比赛 |
| **P2** | **修正内置 AI Skill 过期描述** | `skills/xcpc-training-review/SKILL.md` 与工作区模板 `AGENTS.md` 仍写着「MCP 有意不暴露本地跑样与对拍工具」，与 Phase 12A 已落地的 `run_practice` / `stress_practice` 事实矛盾 | 修正两处文档与实际工具核对齐 |

### 1.2 明确不做（本轮严格收敛边界）

遵循 `AGENTS.md`「做减法与最小心智模型」原则，以下内容经评估确认当前已够用或会增加心智负担，**明确不做**：

- **做题小窗不做加法**：不新增桌面对拍 UI（继续保留 `xcpc stress` CLI）、不新增自定义编译参数/警告展示区、不新增做题态自定义 SPJ / 交互题调试与非 C++ 多语言运行时；
- **OJ 同步保持纯手动**：不做启动自动同步或切前台后台静默拉取，零风控限流风险、行为完全可控；
- **不新增「待复习 / 二刷」状态与间隔复习系统**：由现有自定义分组与笔记 `#tag` 承载，不增加新的题目状态枚举；
- **VP 保持个人工作站心智**：不做三人组队分工标记或团队战报；赛中 VP 记分保持独立手动点格子，不与做题小窗状态自动联动，避免本地试跑误污染模拟赛榜单；
- **不新增「防剧透刷题教练」AI Skill**：日常刷题继续靠选手自由提问，AI 仅驻留主窗口不侵入做题小窗。

---

## 2. P0：工作区个人资产可迁移化（跨机零重配）

### 2.1 存储分层模型：事实按领域放、配置收口 `.xcpc/`、缓存与凭据留本机

采用类似 `.vscode/` / `.idea/` 的工作区配置心智：**全局 `<dataDir>` 始终作为默认底座，工作区存在对应文件时优先覆盖**；工作区只存放**可跨机迁移、无敏感凭据、无机器绝对路径**的数据，用户若不希望把个人配置上传远端，可自行将 `.xcpc/` 写入 `.gitignore`。

```text
<workspace>/
├── workspace.toml                  # 工作区根标识与排版配置（已有）
├── .gitignore                      # 新建默认仅忽略 build/ 与 .xcpc/cache/
├── training/
│   ├── logs.jsonl                  # 状态变更流水（已有）
│   ├── bindings.json               # VP → OJ 比赛绑定（已有）
│   ├── difficulty.toml             # 5 档自评难度（已有）
│   ├── skill-states.toml           # 技能树手动熟练度（已有）
│   ├── practice-groups.json        # 做题自定义分组（已有）
│   ├── sheets/*.toml               # 自定义题单（已有）
│   └── vp/                         # 【新增】VP 场次与逐题提交记录（每场一文件，进 Git）
│       └── <session_id>.json
├── practice/
│   ├── template.cpp                # 【新增，可选】工作区个人 C++ 代码骨架（覆盖全局）
│   └── ...                         # 做题目录（已有）
├── notes/                          # 笔记与配图（已有）
├── snippets/                       # 算法库（已有）
├── trds/                           # 模板册（已有）
└── .xcpc/                          # 【重新定位】工作区级可同步个人配置（可选进 Git）
    ├── profile.toml                # 做题布局偏好、外观/侧栏、公开 OJ handle、扩展清单
    ├── info.toml                   # 用户自定义信息源与自定义导航条目
    ├── theme.toml                  # 可选：自定义配色/字号覆写（仅用户自定义时生成）
    └── cache/                      # 纯本地派生缓存（固定写入 .gitignore，绝不进 Git）
        ├── thumbs/                 # 原 .xcpc/thumbs/ 迁入此处
        └── vp-migrated.json        # 本地已迁移记录标记（幂等防重复）
```

下表明确每一类数据的落盘归属与同步边界：

| 数据类别 | 存储位置 | 是否随 Git 迁移 | 说明 |
| :--- | :--- | :---: | :--- |
| **VP 场次与提交时间线** | `<workspace>/training/vp/<session_id>.json` | 是 | 与 `logs.jsonl` / `bindings.json` / `notes/` 同源，按场次拆文件避免合并冲突 |
| **C++ 代码骨架模板** | `<workspace>/practice/template.cpp`（可选） | 是 | 覆盖 `<dataDir>/practice/template.cpp` 与内置默认骨架 |
| **做题布局偏好、外观/侧栏、公开 OJ handle、已装扩展与仓库清单** | `<workspace>/.xcpc/profile.toml` | 可选（默认不忽略） | 严格剔除绝对路径、窗口几何、凭据；多人出题仓默认不自动写入 |
| **自定义信息源（RSS/NavUrl/Board 等）与自定义导航** | `<workspace>/.xcpc/info.toml` | 可选（默认不忽略） | 仅保存声明配置，不含 ETag/失败次数/抓取正文缓存 |
| **自定义主题覆写** | `<workspace>/.xcpc/theme.toml`（可选） | 可选（默认不忽略） | 叠加在 `<dataDir>/theme.toml` 之上 |
| **工作区本地缩略图等派生缓存** | `<workspace>/.xcpc/cache/` | **否**（固定 `.gitignore`） | 原 `.xcpc/thumbs/` 迁至 `.xcpc/cache/thumbs/` |
| **凭据与本机绝对路径** | 系统 `keyring` / `<dataDir>/ai/credentials.json` / `<dataDir>/prefs.json` | **否** | API Key、OJ Cookie、`cxx_override`、外部 `root_dir`、`editor_command`、`recent_workspaces`、窗口坐标、Frecency 绝不写入工作区 |
| **可重建重缓存数据库** | `<dataDir>/{oj_sync.db, info.db, wiki_index.db, board_cache/, plugins/}` | **否** | 删后可按扩展清单重新安装与重新同步 |

---

### 2.2 VP 历史迁入工作区：`training/vp/<session_id>.json`

#### 文件 Schema

每场 VP 独立保存为 `training/vp/<session_id>.json`（UTF-8 pretty JSON，经 `xcpc_storage::write_atomic` 原子写盘），结构与现有 `xcpc_info::VpSession` / `VpRun` 100% 对齐并保留前向扩展空间：

```json
{
  "schema_version": 1,
  "id": "vp-20261205-143012-a1b2c3",
  "contest_id": "srk:icpc-2025-shanghai",
  "contest_title": "The 2025 ICPC Asia Shanghai Regional Contest",
  "team_name": "MyTeam",
  "started_at": 1764916212,
  "ended_at": 1764934212,
  "elapsed_seconds": 18000,
  "apply_freeze": true,
  "rule_set": "original",
  "final_rank": 42,
  "final_medal": "gold",
  "solved_count": 7,
  "penalty_minutes": 815,
  "runs": [
    {
      "id": "run-01",
      "problem_index": 0,
      "timestamp_seconds": 420,
      "status": "AC",
      "source": "manual"
    }
  ]
}
```

- **ID 安全校验**：`session_id` 必须通过与 `check_id` 同级的安全字符校验（仅 ASCII 字母/数字/`-`/`_`，拒绝 `/`/`\`/`..`），禁止路径穿越；
- **排序稳定**：`runs` 落盘前按 `(timestamp_seconds, id)` 升序排列，保证 Git diff 干净可读；
- **未知字段兜底**：反序列化忽略未知字段或保留扩展 map，兼容未来字段增量。

#### 读写路由与无工作区降级

1. **打开工作区时（主路径）**：
   - `xcpc-app`（`info.rs` 与 `practice.rs`）中所有 VP 读写操作统一走工作区 `training/vp/`：
     - 读：`info_list_vp_sessions`、`info_get_vp_session`、`info_list_vp_runs`、`info_compute_vp_standings*`、`practice_view`（以及 CLI `xcpc info vp`、MCP `info_list_vp_sessions` / `info_get_vp_detail`）；
     - 写：`info_start_vp`、`info_add_vp_run`、`info_update_vp_run`、`info_delete_vp_run`、`info_update_vp_settings`、`info_update_vp_elapsed`、`info_finish_vp`、`info_delete_vp_session`；
   - 严格遵守工作区 `--read-only` 守卫（只读工作区拒绝写操作并返回 `read_only`）；
   - `WorkspaceWatcher` 新增监听 `training/vp/`，外部 `git pull` 或 CLI/MCP 修改后桌面端自动热刷新「做题」与「榜单」视图。
2. **无工作区只读浏览态**：
   - 若用户未打开工作区在「信息 → 榜单」浏览历史终榜，读取仍安全回退至 `<dataDir>/info.db` 既有记录；发起「开始 VP」若无工作区则维持原有体验写 `info.db`（或提示先打开个人工作区以便保存至训练记录）。
3. **重算榜单解耦**：
   - `InfoService::compute_vp_standings_from_session(session: &VpSession, runs: &[VpRun], ...)` 抽离为接受内存 `VpSession` + `&[VpRun]` 的纯计算接口（榜单本体仍从 `<dataDir>/info.db` + `board_cache/` 读取），使榜单引擎不再强绑定 `info.db` 的 `vp_sessions` / `vp_runs` 表。

#### 存量数据一次性无缝迁移

针对从 `v0.12.0` 升级的老用户，避免升级后已有 VP 突然「看不见」：

- **触发时机**：打开可写工作区时，若 `<dataDir>/info.db` 的 `vp_sessions` 表非空，且 `<workspace>/.xcpc/cache/vp-migrated.json` 中未记录已对当前 `info.db` 执行过迁移：
  - **归属筛选**：
    1. 若某场 `session.contest_id` 出现在该工作区 `training/bindings.json` 或 `training/logs.jsonl`（存在 `board:<contest_id>/...`）中，必迁入该工作区；
    2. 若该工作区为个人刷题仓（存在 `training/` 目录或未隐藏「训练」空间且尚未有其他工作区认领），且 `training/vp/` 目录尚为空，则将 `info.db` 中未归属其他工作区的存量 `vp_sessions` 一并导出写入 `training/vp/<session_id>.json`；
  - **非破坏与幂等**：仅按 `session_id` 不存在时写入文件（绝不覆盖工作区已有同名文件），**不删除** `info.db` 旧表数据（防止多工作区误伤），迁移完成后将已迁 `session_id` 列表记入 `.xcpc/cache/vp-migrated.json`。

---

### 2.3 代码骨架模板：`practice/template.cpp`

- **解析优先级**（从高到低）：
  1. `<effective_practice_root>/template.cpp`（默认即 `<workspace>/practice/template.cpp`；若用户配置了外部 `root_dir` 则为 `<root_dir>/template.cpp`）；
  2. `<dataDir>/practice/template.cpp`（全局默认底座）；
  3. 内置常量 `xcpc_storage::DEFAULT_PRACTICE_SKELETON`。
- **桌面端「设置 → 做题 → 代码模板」行为**：
  - 打开了可写工作区时，点击「编辑」优先创建（若不存在则按当前生效模板内容初始化）并打开 `<effective_practice_root>/template.cpp`，行副标题明示当前生效路径（如 `practice/template.cpp`）；
  - 点击「恢复默认」删除工作区级 `template.cpp`（若仅存在全局模板则删除全局模板）并即时刷新状态。
- **CLI 对称**：`xcpc practice new/open/listen` 与桌面端共享同一套模板解析函数（下沉至 `xcpc-storage` / `xcpc-app`）。

---

### 2.4 工作区可同步配置：`.xcpc/profile.toml`、`.xcpc/info.toml`、`.xcpc/theme.toml`

#### `.xcpc/profile.toml` 结构规范

使用 `toml_edit` 局部保注释写回，保留未知字段；所有节与字段均可选（缺省字段自动回退 `<dataDir>` 全局底座）：

```toml
# XCPC Workstation 工作区个人配置（可纳入 Git 跨机同步；不含任何凭据或本机绝对路径）
schema_version = 1

[practice]
path_template_contest = "{platform}/{contest}/{index}"
path_template_single = "{platform}/{id}"
path_template_vp = "vp/{contest}/{index}"
source_file_template = "main.cpp"
companion_enabled = true
companion_ports = [10043]
companion_action = "open"           # "notify" | "open" | "editor"
editor_preset = "vscode"            # "vscode" | "cursor" | "nvim" | "clion" | "custom"

[practice.platform_aliases]
codeforces = "cf"
atcoder = "atc"
luogu = "luogu"
nowcoder = "nc"
qoj = "qoj"

[appearance]
theme_preset = "default"            # 9 套内置预设之一
language = "system"                 # "system" | "zh-CN" | "en"
nav_order = ["training", "notes", "info", "snippets", "tools", "authoring"]
nav_hidden = ["authoring"]
practice_group_by = "none"
library_group_by = "none"
ai_enabled = true
ai_mode = "agent"                   # "ask" | "agent"

[accounts]
# 仅保存各 OJ 公开 handle，Cookie / API Key 严格存本机系统钥匙串
codeforces = "tourist"
atcoder = "tourist"

[extensions]
# 换机打开工作区时据此检测并引导一键补装缺失扩展（不自动静默安装）
[[extensions.repos]]
name = "XCPC Official"
url = "https://github.com/lihaoze123/xcpc-plugins/releases/download/official-latest/index.json"

[[extensions.plugins]]
id = "luogu"
enabled = true

[[extensions.plugins]]
id = "nowcoder"
enabled = true

[[extensions.plugins]]
id = "qoj"
enabled = true

[[extensions.plugins]]
id = "rankland-index"
enabled = true

[[extensions.plugins]]
id = "oi-wiki"
enabled = true
```

**明确排除字段（绝不写入 `.xcpc/profile.toml`）**：
- 本机路径：`practice.root_dir`、`practice.editor_command`（可能含本机可执行路径）、`cxx_override`、`library_checker_local_repo_path`、`recent_workspaces`；
- 瞬态几何与会话：`window_state`、`split_ratio`、`last_space/target/id/label/book`、`props_open`、`collapsed_sidebars`、`wiki_recent`、`frecency`、`ai_panel_width`；
- 敏感凭据与 AI 服务商密钥：所有 OJ Cookie、`ai.toml` 服务商 API Key。

#### `.xcpc/info.toml` 结构规范

保存用户手工维护的自定义信息源与个人导航条目（不含插件内置源、不含同步 ETag/错误计数/文章正文缓存）：

```toml
schema_version = 1

[[sources]]
id = "feed:cp-blog"
kind = "feed_url"                   # feed_url | nav_url | declarative_feed | xcpcio_board | clics_board | srk_board
name = "个人关注博客"
url = "https://example.com/rss.xml"
enabled = true
ttl_seconds = 1800
# 可选：filter = { exclude_keywords = ["广告"] }
# 可选：config_json（仅限非本地路径的 declarative_feed 描述符）

[[custom_nav]]
id = "nav-01"
category = "常用工具"
title = "QOJ"
url = "https://qoj.ac"
description = "区域赛题库与重现赛"
tags = ["oj", "regional"]
```

- **同步策略**：打开启用工作区配置的工作区时，将 `.xcpc/info.toml` 中的自定义源与导航条目按稳定 `id` 幂等同步进 `<dataDir>/info.db` 供现有检索/阅读/抓取引擎直接消费（工作区新增条目自动补入，用户在该工作区增删改自定义源或导航时同步原子写回 `.xcpc/info.toml`）；`local_board` 因指向本机绝对路径，不写入 `.xcpc/info.toml`。

#### `.xcpc/theme.toml` 与合并优先级

- 主题配置覆盖顺序：内置底座 → `theme_preset`（`profile.toml` 优先于 `<dataDir>/theme.toml`）→ `<dataDir>/theme.toml` 的 `[colors.*]` / `[editor]` / `[radius]` → `<workspace>/.xcpc/theme.toml`（若存在）。
- 仅当用户主动编辑自定义主题或工作区已有 `.xcpc/theme.toml` 时读取/编辑，保持轻量。

#### 多人出题仓洁净边界与启用开关

为防止多人协作命题仓（`problems/` + `contests/`）被个人外观/账号配置污染，引入**清晰、零弹窗的激活规则**：

1. **何时向工作区 `.xcpc/` 写入配置（`workspace_profile_active`）**：
   - 工作区已存在 `.xcpc/profile.toml` 或 `.xcpc/info.toml` → **自动激活**（换机 `git clone` 打开即生效）；
   - 通过「快速开始（默认个人空间）」或「新建工作区 → 刷题训练」新建工作区 → **自动创建 `.xcpc/profile.toml` 并激活**；
   - 通过「新建工作区 → 命题出题」或 `xcpc init`（默认命题仓）创建的目录 → **默认不创建 `.xcpc/profile.toml`**，保持命题仓零个人配置污染；
   - 「设置 → 工作区」提供一行开关「在当前工作区保存个人配置（`.xcpc/`）」，开启时将当前本机非敏感配置快照写入 `.xcpc/`，关闭时仅停止向工作区写回（不擅自删除已有文件，给用户自主权）。
2. **`.gitignore` 约定更新**：
   - `init_workspace_with_options`（`crates/xcpc-storage/src/lib.rs`）：
     - 新建工作区写入 `build/` 与 `.xcpc/cache/`（不再默认写入整目录 `.xcpc/`）；
     - 已有 `.gitignore` 若已含 `.xcpc/`，绝不强行改写用户文件；在「设置 → 工作区」开启工作区配置时若检测到 `.gitignore` 忽略了整个 `.xcpc/`，展示一行中性次级提示（「当前 `.gitignore` 忽略了整个 `.xcpc/`，如需随 Git 同步配置请改为 `.xcpc/cache/`」）。
   - `crates/xcpc-storage/src/assets.rs` 缩略图目录从 `<workspace>/.xcpc/thumbs/` 迁移至 `<workspace>/.xcpc/cache/thumbs/`（读时可忽略旧目录，不再向旧路径写入）。

#### 换机缺失扩展检测与一键补装（严守信任门禁）

- 打开激活 `.xcpc/profile.toml` 的工作区时，Core 对比 `[extensions].plugins` 与本机 `PluginManager::list_plugins()`：
  - 找出本机**未安装**的外部插件 ID（自动忽略内置 `codeforces` / `atcoder` / `xcpc-official`）以及未订阅的自定义 `repos`；
  - 若存在缺失项：
    1. **绝不后台静默下载安装**可执行插件；
    2. 通过单槽右下角 Toast（带「补装扩展」按钮）与「设置 → 扩展」顶部轻量横条提示「当前工作区配置了 N 个本机尚未安装的扩展」；
    3. 点击「补装扩展」打开复用 `GetMoreModal` 批量安装机制的确认弹窗：展示待添加的仓库源与待装插件清单、拉取索引后合并展示全部权限声明，**经单次人工信任确认后批量安装并按 `enabled` 状态启用**；
    4. 若 `.xcpc/profile.toml` 的 `[accounts]` 写入了需要登录凭据（如 `cookie`）的 OJ handle 而本机 `keyring` 为空，延续现有「设置 → 账号」行内「需要登录」温和状态，不弹窗打断。

---

## 3. P1：「快速开始」后 3 步可跳过一体化新手清单

### 3.1 触发条件与零打扰纪律

- **触发范围**：仅在以下两种新建空白个人空间路径完成后激活：
  1. 品牌页（`apps/desktop/src/ui/NoWorkspaceView.tsx`）点击「快速开始」；
  2. 「新建工作区」弹窗选择「刷题训练」模式。
- **不触发条件**：打开已有工作区、打开示例工作区、新建命题仓、已有任意训练记录/OJ 账号/做题条目，或本机 `prefs.json` 已标记 `competitor_onboarding_done = true`。
- **退出与重进**：任何一步右上角均可点击「跳过」立即结束并进入正常「训练 → 总览」；已跳过/完成后永不再次自动弹出（不做重型全屏轮播或阻断式模态框）。

### 3.2 界面形态与 3 步交互设计

嵌入「训练 → 总览」空白态主容器（居中最大宽度 `640pt`，遵循 `docs/design-system.md` §3.4 色彩预算与 `38%` 视觉重心平衡，无卡片套卡片边框噪音，不使用 `·` 或 `|` 拼接）：

- **顶部进度行**：三段轻步进指示（`1 扩展与账号`、`2 编辑器与接题`、`3 环境与首题`，当前步主文本半粗、已完成带判题绿 `✓`、未完成次级文本；右侧「跳过」幽灵按钮）。
- **Step 1｜扩展与 OJ 账号**
  - **推荐扩展行**：一行紧凑清单展示 `COMPETITOR_RECOMMENDED_IDS`（洛谷 / 牛客 / QOJ / 榜单 / OI-wiki / 图论画板）与「一键安装推荐包」按钮（点击复用现有批量安装 + 单次信任确认弹窗，支持镜像回退；全部已装时变为安静的「已安装」完成态）；
  - **OJ 账号区**：直接复用 `<OjAccountsCard mode="onboarding" />`（填 handle 回车验证并同步，安装完洛谷/牛客/QOJ 后列表即时热更新）；
  - **底栏**：右侧主按钮「下一步」（即使未装扩展或未绑账号也可直接前进）。
- **Step 2｜外部编辑器与浏览器接题**
  - **外部编辑器**：一行预设选择器（VS Code / Cursor / Neovim / CLion / 自定义命令），选择即时落盘（同时写入 `.xcpc/profile.toml`）；选「自定义命令」时就地展开命令输入框；
  - **浏览器一键接题**：一行开关（默认关闭，用户可在此一键开启 `127.0.0.1:10043` 监听），开启后下方原位显示监听状态（绿色 `接收中` 或端口冲突提示）与 Competitive Companion 浏览器扩展获取外链；
  - **底栏**：左侧「上一步」，右侧主按钮「下一步」。
- **Step 3｜编译器体检与打开第一道题**
  - **编译器检测**：进入本步自动异步触发 `toolchain_status_async`（低于 `150ms` 不闪 loading），展示本机 `g++`/`clang++` 探测结果：
    - 已就绪：显示编译器名称与版本，并附低调可选按钮「生成编辑器配置」（执行 `xcpc env setup` 注入 `-I snippets` / `-DLOCAL` / 默认构建任务）；
    - 缺失：显示当前操作系统的精简安装命令（附一键复制，原位 `✓` 确认）+「重新检测」按钮，不阻断继续。
  - **开第一题（即时正反馈）**：一个极简输入框（支持粘贴任意 OJ 题目链接或输入题名，回车或点击主按钮「打开第一道题」即建目录、标为待做、唤起做题小窗并标记引导完成）；同时提供弱色文字按钮「先进入总览」直接结束引导。

---

## 4. P1：做题详情内联只读代码预览与一键沉淀为算法模板

### 4.1 Core 读取接口

在 `crates/xcpc-app/src/practice_bench.rs`（及 `apps/desktop/src/lib.rs` 桥接）提供轻量只读接口 `practice_read_source(dir: String)`：

- **路径安全**：经 `self.practice_dir(&dir)` 校验目标目录必须位于当前做题根目录内且含 `meta.toml`，读取 `meta.effective_source_file()`（默认 `main.cpp`）；
- **体量护栏**：上限读取 `128 KiB`（超出截断并置 `truncated: true` 与总行数 `total_lines`，防止误放巨大打表源码阻塞 UI 线程）；
- **返回结构**：`{ exists: bool, file_name: String, code: String, total_lines: usize, truncated: bool }`。

### 4.2 做题详情内联只读代码预览（`PracticeDetailPane.tsx`）

- **位置**：位于 `apps/desktop/src/ui/training/PracticeDetailPane.tsx` 滚动区内「提交记录」下方、「关联笔记」上方。
- **空态克制**：仅当本题存在本地目录且源码文件存在且非空时渲染整个区块；尚未创建本地代码的题目不渲染该区块（不占白空）。
- **头部行**：左「本地代码」+ 弱色等宽文件名（如 `main.cpp`）；右侧两个紧凑图标按钮（固定尺寸无抖动）：
  - `copy`：复制源码（原位 `1.2s` 绿勾确认，不弹 Toast）；
  - `codeXml`（或 `bookmarkPlus`）：「沉淀为算法模板」（仅「算法库」空间可见且工作区非只读时显示）。
- **正文折叠展示**：
  - 浅灰无外框代码块（`bg-muted`，圆角 `RADIUS.sm`，`MONO` 字体 + 等宽行号或复用 `CodeLines` / `TextView` 语法高亮）；
  - 默认折叠显示前 `18` 行（约 `280pt` 限高），超长时底部显示弱色操作行「展开全部（共 N 行）」与「在编辑器中打开」（切换题目时自动恢复折叠态）。

### 4.3 一键「沉淀为算法模板」闭环

- **双入口**：
  1. 「本地代码」区块标题行右侧图标按钮；
  2. `PracticeDetailPane` 顶部 `⋯` 菜单中新增「沉淀为算法模板」项（位于「在文件夹中显示」下方，与是否展开代码区无关）。
- **提取与种子预处理**（抽离为纯函数 `apps/desktop/src/ui/training/promotePracticeSnippet.ts`，配单测）：
  - 自动剥离默认代码骨架头部连续的 `// ...` 题目元信息注释行与开头的 `#include "snippets.h"` 行（若用户自定义模板无此头则原样保留）；
  - 组装 `newSnippetSeed` 传递给现有 `openNewSnippetModal(...)`（`apps/desktop/src/ui/store.ts`）：
    - `code`：清洗后的源码；
    - `title`：题名（空时留空由用户输入算法名）；
    - `sourceProblem`：本题规范标识（如 `codeforces:1999a` 或 `board:<cid>/A`）；
  - 创建完成后沿用现有 `NewSnippetModal` 流程自动写入 `snippets/<slug>/` 并切入 `SnippetStudio` 供用户提炼 `code.hpp` 与验板。

---

## 5. P2：5h VP 选赛筛选与就地关联 OJ 比赛

### 5.1 榜单浏览页「仅看未打过」筛选

- **位置**：`apps/desktop/src/ui/info/BoardView.tsx` 顶栏 `Toolbar`，紧邻右侧 `SearchInput` 左侧放置紧凑两态分段控件（`全部 | 未打过`，复用 `Segmented size="sm"`）。
- **条件显隐**：当 `sessions().length === 0`（用户尚无任何 VP 记录）时隐藏该控件，避免无意义占位。
- **筛选口径**：
  - 按 `entrySessions(entry).length === 0` 判定「未打过」（含配对热身赛，任意进行中或已结束的 VP 记录均视为已打过）；
  - 与当前赛事类型 Tab、跨类型搜索关键词完全正交组合；
  - 筛选无结果时渲染 `<FilterEmpty>` 并支持一键重置查询与筛选状态。

### 5.2 共享 `BindUrlModal` 与双处就地绑定入口

- **组件复用**：将 `apps/desktop/src/ui/training/PracticeTab.tsx` 内的 `BindUrlModal` 抽离至 `apps/desktop/src/ui/training/BindUrlModal.tsx`，统一处理 `preview.trainingBindContest`、`M / N` 匹配结果 Toast（全匹配 / 部分匹配 / 解除绑定）以及 `refresh()` + `bumpInfoRevision()` 双刷新。
- **入口 1：比赛详情页（`apps/desktop/src/ui/info/BoardView.tsx`）**
  - 在「题目」区块标题行右侧（或在操作按钮行末尾）增加克制的描边/幽灵入口「关联 OJ 比赛」（仅当打开了可写工作区时显示；已有绑定时文案为「修改 OJ 关联」并在 tooltip 展示已绑定比赛 URL）；
  - 提交绑定后立即重新加载 `boundProblems`，下方防剧透题目列表原地刷新出题名与外部原题跳转图标，开 VP 前即可一键备好题面链接。
- **入口 2：VP 赛中顶栏菜单（`apps/desktop/src/ui/info/VpView.tsx`）**
  - 在进行中 VP 的顶栏 `⋯` 菜单（倍速与 `-5m / +5m` 之下）新增分割线与「关联 OJ 比赛…」项（打开可写工作区时可用）；
  - 绑定成功后原地刷新 `problemUrls`，赛中点击榜单题号列头立即支持直达 Gym / QOJ 原题。
- **保持解耦**：VP 赛中榜单记分仍完全独立手动操作，不引入与做题小窗的自动双向同步。

---

## 6. P2：修正内置 AI Skill 与工作区 `AGENTS.md` 过期描述

同步修正两处仍停留在 Phase 11 旧边界的描述，使其与 Phase 12A 实际共享工具核保持一致：

1. **`skills/xcpc-training-review/SKILL.md`**：
   - 删去「MCP 有意不暴露本地跑样例与对拍工具」的不实表述；
   - 明确写清：本 Skill 的工作流聚焦赛后复盘、短板诊断、周计划与知识沉淀，不主动介入做题代写或剧透；若用户在日常练习中明确要求跑样例或对拍，底层共享工具核已提供 `run_practice` / `stress_practice` 供按需调用。
2. **`crates/xcpc-storage/src/lib.rs`**（`WORKSPACE_AGENTS_MD`）：
   - 同步更新 `Post-Contest Review & Training Planning` 与 `MCP Server` 工具清单，准确反映共享工具核能力与「靠选手自觉」原则；
   - 更新目录布局说明中的 `training/vp/`、`practice/template.cpp`、`.xcpc/` 与 `.xcpc/cache/`。

---

## 7. CLI / MCP 与文档站同步约定

- **CLI / MCP 对称**：
  - `xcpc info vp list|show|start|run|finish|delete` 与 MCP `info_list_vp_sessions` / `info_get_vp_detail` 在存在工作区时自动读写 `training/vp/*.json`；
  - `xcpc practice` 与 `xcpc run` 读取工作区 `practice/template.cpp` 与 `.xcpc/profile.toml` 中的布局配置；
  - 同步补充 `xcpc plugin sync-workspace`（或 `xcpc workspace sync-extensions`）CLI 子命令，便于无头环境按 `.xcpc/profile.toml` 补装工作区声明的扩展（需要信任的扩展仍要求显式 `--trust`）。
- **文档同步**：
  - 本规格全部落地验收后，归档至 `docs/archive/specs/competitor-workflow-convergence.md`；
  - 同步更新 [docs/architecture.md](../architecture.md) §5 本地存储树与 `.xcpc/` 说明、[docs/product.md](../product.md)、以及双语文档站 `website/docs/` 与 `website/docs-en/`（`getting-started/quickstart.md`、`training/practice-workbench.md`、`info/boards-and-vp.md`、`reference/workspace-files.md`），对外文案严格遵循正式技术手册风。

---

## 8. 分批实施计划与验收门禁

按依赖关系分 **4 批** 独立闭环交付，每批完成独立提交并通过受影响 crate / 前端测试，全部完成后过全量 CI 门禁：

1. **Batch 1（P0 Core：工作区 VP、模板与 `.xcpc/` 配置双层引擎）**
   - `xcpc-storage`：新增 `training/vp/<id>.json` 安全读写、`.xcpc/profile.toml` / `.xcpc/info.toml` 序列化与 `toml_edit` 写回、缩略图迁至 `.xcpc/cache/thumbs/`、新工作区 `.gitignore` 改为 `build/` + `.xcpc/cache/`、`WorkspaceWatcher` 监听 `training/vp/` 与 `.xcpc/`；
   - `xcpc-info`：抽离不依赖 `info.db` 表的榜单重算纯接口；
   - `xcpc-app` / `xcpc-mcp`：接通工作区优先的 VP 读写与一次性幂等迁移、`practice/template.cpp` 三级解析、全局 ← 工作区 `.xcpc/` 合并加载与写回、缺失扩展比对接口；补齐 Rust 单元测试与集成测试。
2. **Batch 2（P0 Desktop UI：工作区配置开关与新机补装闭环）**
   - `apps/desktop`：工作区切换时热刷新外观/侧栏/做题设置/自定义信息源/OJ handle；「设置 → 工作区」新增「在当前工作区保存个人配置」开关与旧 `.gitignore` 温和提示；落地缺失扩展通知与复用 `GetMoreModal` 信任门的批量补装弹窗；补齐前端测试。
3. **Batch 3（P1：3 步新手清单 + 做题详情代码预览与沉淀模板）**
   - `apps/desktop` + `xcpc-app`：落地「快速开始」3 步可跳过一体化新手清单；落地 `practice_read_source` 桥接、`PracticeDetailPane` 折叠只读代码预览与「沉淀为算法模板」种子提取；补齐前后端单测。
4. **Batch 4（P2 + 文档收口 + 实机验收）**
   - `apps/desktop`：`BoardView`「仅看未打过」筛选、抽离共享 `BindUrlModal` 并接入 `BoardView` 比赛详情页与 `VpView` 赛中 `⋯` 菜单；
   - 修正 `skills/xcpc-training-review/SKILL.md` 与 `WORKSPACE_AGENTS_MD`；
   - 同步更新 `docs/` 与双语 `website/`，跑通双机模拟 `git clone` 验收、空白新用户 3 步走查与全量本地门禁（`cargo fmt --all -- --check`、`cargo clippy --workspace --exclude xcpc-desktop --all-targets -- -D warnings`、`cargo test --workspace --exclude xcpc-desktop`、`cd apps/desktop && nsh check && nsh test`、`cd website && uvx zensical build --clean && uvx zensical build -f zensical.en.toml`、`python3 scripts/check-docs-links.py`、`python3 scripts/check-plugin-docs.py`）。
