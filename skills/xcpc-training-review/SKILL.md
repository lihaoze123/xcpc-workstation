---
name: xcpc-training-review
description: 在 XCPC Workstation 中开展赛后 VP 复盘、训练短板诊断与周计划制定，以及将赛后笔记沉淀为可验证算法模板与公式卡的标准工作流（仅限赛后复盘与训练规划，不介入赛中做题与代码调试）。
---

# XCPC 赛后复盘与训练规划 Skill

本 Skill 指导 Agent 在 **XCPC Workstation** 工作区中，完成**赛后 VP 复盘**、**训练短板诊断与周计划制定**，以及**赛后知识沉淀**的标准闭环（配合内置 MCP 指南 `xcpc://guides/training-and-vp` 使用）。

## 1. 核心边界与纪律（不可违反）

1. **聚焦赛后复盘与训练规划**：本 Skill 的工作流聚焦赛后 VP 复盘、训练短板诊断、周计划制定与知识沉淀，不主动介入正式赛、VP 进行中或日常刷题的代码代写、思路剧透或 Bug 调试。若用户在日常练习中明确要求跑样例或对拍，底层共享工具核已提供 `run_practice` / `stress_practice` 供按需调用，用户也可通过桌面做题窗口或 `xcpc run` / `xcpc stress` 独立完成。
2. **数据分层与不污染题目正文**：训练状态、5 档自评难度、技能树覆盖、自定义题单与复盘笔记分别写入 `training/logs.jsonl`、`training/difficulty.toml`、`training/skill-states.toml`、`training/sheets/*.toml` 与 `notes/*.md`，绝不写入 `problems/<slug>/problem.toml`。
3. **增量追加题单，避免误覆盖**：向已有 `training/sheets/*.toml` 追加题目时优先使用 `add_problem_sheet_item`，不要用 `upsert_problem_sheet` 覆盖已有题单内容。
4. **5 档自评难度口径**：全工作站统一使用用户 5 档自评难度（`1` 很简单、`2` 简单、`3` 中等、`4` 难、`5` 很难，`null` 清除）。仅在用户明确要求时调用 `set_training_difficulty`，不得根据平台原生 Rating 擅自换算或代填。
5. **遵守 `--read-only` 与路径沙箱**：只读模式下仅执行分析与计划建议，不调用写工具；所有写入均由 Core 原子落盘并受工作区路径沙箱约束。

---

## 2. MCP 工具全景

### 2.1 VP 复盘与做题队列

| 工具名 | 权限 | 关键参数与用途 |
| :--- | :---: | :--- |
| `info_list_vp_sessions` | 只读 | 列出历史/进行中的 VP 场次，获取 `session_id` |
| `info_get_vp_detail` | 只读 | `session_id`（必填）、`group_filter`（可选，如 `official` / `unofficial` / `girl`）；聚合逐次提交、WA 罚时、卡题间隔（`stuck_intervals` / `longest_stuck_seconds`）、全场过题率（`problem_stats`）、奖牌线差距（`medal_lines` / `medal_gaps` / `virtual_next_medal`）与推荐补题（`upsolve_recommendations`） |
| `get_practice_view` | 只读 | 无参数 `{}`；查看当前做题/补题视图（`vp_groups`、`contest_groups`、`loose`、`done`、`derived_contests`、`custom_groups`） |
| `bind_practice` | 写入 | `contest_id`（必填）、`contest_url`（可选，`""` 解绑）、`problems`（可选，`[{ label, url }]`，`url: ""` 解绑；与 `contest_url` 至少提供其一）；绑定 VP 场次或单题对应的 OJ 链接以支持自动核销 |

### 2.2 训练看板、提交、赛程与规划

| 工具名 | 权限 | 关键参数与用途 |
| :--- | :---: | :--- |
| `get_training_dashboard` | 只读 | `window`（`30d` / `90d` / `year` / `all`）、`heatmap_year`、`tag_min_difficulty`（`1..=5`）；查看活跃度、连击、5 档自评难度分布、标签分布与待补积压 |
| `get_training_progression` | 只读 | `preset`（可选）；查看全历史算法技能树各领域熟练度、活跃题单进度与里程碑 |
| `list_training_submissions` | 只读 | `by_problem`、`unsolved_only`、`platform`、`verdict`、`min_difficulty` / `max_difficulty`（`1..=5`）、`tag`、`search`、`limit`（`1..=200`）、`offset`；查询近期 OJ 提交与长期未过轨迹 |
| `list_upcoming_contests` | 只读 | `platform`（可选）、`include_finished`（可选，默认 `false`）；获取近期多平台正式赛排期 |
| `list_problem_sheets` / `get_problem_sheet` | 只读 | 列出活跃题单或按 `sheet_id` 查看章节与题目完成状态 |
| `upsert_problem_sheet` | 写入 | `id`、`name`、`description`、`sections`；创建新的工作区自定义题单 `training/sheets/<id>.toml` |
| `add_problem_sheet_item` | 写入 | `sheet_id`、`section_id`、`section_name`（可选，缺失时建节）、`section_skill_nodes`（可选）、`items`（非空数组，每项含 `platform`+`problem_key` 或 `problem_id`，可选 `title` / `url` / `required` / `note`）；增量向已有题单追加题目 |
| `set_domain_skill_status` | 写入 | `domain_id`（如 `intro` / `basic` / `ds` / `graph`）、`status`（`auto` / `learning` / `proficient`）；批量标记某算法领域的手动熟练度覆盖（单节点用 `set_skill_status`） |
| `set_training_difficulty` | 写入 | `keys`（训练键数组，如 `["codeforces:1999a", "board:<cid>/F"]`）、`difficulty`（`1..=5` 或 `null` 清除）；写入 `training/difficulty.toml` |

### 2.3 笔记与算法模板沉淀

| 工具名 | 权限 | 关键参数与用途 |
| :--- | :---: | :--- |
| `list_notes` | 只读 | `query`、`tag`（不含 `#`）、`link`（如 `problems:<key>` 或 `contest:<cid>`）、`limit`；检索 `notes/*.md` |
| `read_note` | 只读 | `id`；读取单篇复盘笔记正文与关联对象 |
| `write_note` | 写入 | `id`（省略新建，传入则覆写）、`body`（Markdown 正文，内联 `#tag`）、`links`（`{ problems, vps, wikis, skills, snippets }`）；原子写入复盘笔记 |
| `search_snippets` / `write_snippet` / `verify_snippet` | 只读 / 写入 / 执行 | 查重、沉淀通用算法模板或纯公式卡片至 `snippets/<slug>/`，并运行验板与级联回归 |

> 对应 CLI 命令：`xcpc training dashboard|progression|submissions|contests|domain-set|difficulty|sheets`、`xcpc snippet list|new|verify`。

---

## 3. 标准工作流

### 3.1 赛后 VP 复盘

1. **定位场次与拉取明细**：调用 `info_list_vp_sessions` 找到目标场次的 `session_id`，再调用 `info_get_vp_detail(session_id: <id>, group_filter: "official")` 获取完整提交、罚时、卡题区间、全场过题率与奖牌线数据。
2. **核对做题队列与补齐 OJ 绑定**：调用 `get_practice_view()` 查看该场 VP 在补题队列中的状态；若场次或未过题目尚未绑定 OJ 原题 URL，与用户确认后调用 `bind_practice(contest_id: <cid>, contest_url: ..., problems: [{ label, url }, ...])` 补齐映射，方便后续同步自动核销补题。
3. **四维定量分析**：
   - **开题顺序**：对比 `problem_stats`（全场过题率）与 `per_problem`（实际首次提交/通过时间），找出早开难题或漏看签到/中档题的失误；
   - **罚时损耗**：结合 `total_wrong_attempts` 与 `total_wa_penalty_minutes`，梳理高 WA 题的典型失误（边界、溢出、读题偏差、缺对拍）；
   - **卡题间隔**：依据 `stuck_intervals` 与 `longest_stuck_seconds`，复盘长时间无进展时的策略（换题时机、重构 vs 硬调）；
   - **奖牌线差距与补题优先级**：结合 `virtual_row`、`medal_lines`、`medal_gaps`、`virtual_next_medal` 与 `upsolve_recommendations`，排出赛后最优先补的 1–3 道题。
4. **写入结构化复盘笔记**：调用 `write_note` 落盘到 `notes/`，正文使用内联标签（如 `#vp` `#复盘`），并通过 `links` 关联 `vps: [<session_id>]` 与重点题目的 `problems: ["board:<contest_id>/<label>", ...]`。

### 3.2 短板诊断与周计划制定

1. **拉取训练全景**：调用 `get_training_dashboard(window: "30d")`（需要更长周期时用 `"90d"`）与 `get_training_progression()`，结合活跃度、5 档自评难度分布、标签分布与技能树薄弱领域定位短板。
2. **排查未过遗留题**：调用 `list_training_submissions(by_problem: true, unsolved_only: true)`（按需配合 `tag`、`platform`、`min_difficulty` / `max_difficulty`、`verdict` 筛选），列出反复尝试仍未通过的题目。
3. **结合近期赛程排期**：调用 `list_upcoming_contests()` 获取近期多平台正式赛时间表，将「正式赛 / VP 场次 + 专题补题 + 遗留错题消化」排入本周计划。
4. **按用户确认写入工作区**：
   - 新建周计划题单用 `upsert_problem_sheet`；向已有 `training/sheets/*.toml` 追加专题题或补题清单用 `add_problem_sheet_item`；
   - 批量校准技能树领域状态用 `set_domain_skill_status(domain_id: <id>, status: "auto" | "learning" | "proficient")`；
   - 若用户要求补标或修正题目自评难度，调用 `set_training_difficulty(keys: [...], difficulty: <1..5|null>)`。

### 3.3 赛后知识沉淀（笔记 → 算法模板 / 公式卡）

1. **回溯复盘笔记**：调用 `list_notes`（按 `tag` 或 `link` 过滤）与 `read_note` 提取已补题中的通用技巧、模板代码或高频结论。
2. **先查重再沉淀**：调用 `search_snippets` 检查 `snippets/` 是否已有同功能条目，避免重复维护。
3. **写入模板或公式卡**：调用 `write_snippet` 创建或更新 `snippets/<slug>/`（通用实现写 `code.hpp` + 自测；纯结论/数论表/易错清单可省略 `code.hpp` 仅写 `notes.md`）。
4. **验板回归**：凡包含 `code.hpp` 的改动必须调用 `verify_snippet(slug)`（修改被其他模板依赖的基础板子时传 `cascade: true`），确保编译与自测通过；完整组册与校验规范参见 `xcpc-trd-curator` Skill。

---

## 4. 复盘笔记建议结构

通过 `write_note` 写入 `notes/` 时可参考以下精简模板：

```markdown
# <场次名> VP 复盘 #vp #复盘

## 1. 成绩与奖牌线差距
- 通过题数与罚时 / 虚拟排名 / 距离下一奖牌线差距

## 2. 策略与卡题分析
- 开题顺序问题（对照全场过题率）
- 罚时损耗来源（高 WA 题与错因）
- 最长卡题区间与改进动作

## 3. 补题清单（按优先级）
- [ ] `board:<contest_id>/<label>`：卡点与待补思路

## 4. 可沉淀模板 / 结论
- 需提炼到 `snippets/` 的算法模板或易错清单
```
