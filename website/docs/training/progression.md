---
title: 成长：技能树、题单与成就
---

# 成长：技能树、题单与成就

在桌面端「训练」空间顶部，一级标签平铺为**「总览 / 做题 / 技能树 / 成就」**，**题单**则并入「做题」左侧分组栏，选中题单后可直接复用做题详情栏与悬浮小窗。整套成长体系基于**全量历史训练数据**（外部 OJ 同步记录、手动训练日志与已验证算法模板）统一派生，不受总览页时间窗口影响，且核心能力同样完整开放给 `xcpc training` CLI 与 MCP 工具。

![XCPC Workstation 技能树蓝图画布：4px 进度条节点、克制灰度熟练度、主色推荐高亮与左侧领域推荐栏](../assets/images/progression.png)

---

## 算法技能树（Skill Tree）

应用内置基于 StudyingFather 洛谷综合题单体系重构的 `builtin:xcpc-default` 横向 DAG 算法图谱，系统覆盖从入门基础、数据结构、动态规划、图论、数学到字符串与计算几何的完整竞赛知识脉络。

### 蓝图画布与视觉层级

- **清晰克制的蓝图表达**：节点卡以名称配合简洁的 `4px` 进度条呈现熟练度，各档位采用克制的灰度层级（未接触 / 学习中 / 入门 / 熟悉 / 熟练），避免高饱和色块堆砌；仅对**当前选中节点**与**下一个推荐点亮节点**施加主品牌色高亮描边，让视线立刻聚焦在当前目标与下一步路径上。
- **统一 0–100 熟练度与单一口径**：
  - 熟练度不依赖平台 Rating，而是结合**关联题单章节完成度**与**跨平台同标签过题累积**取较高值，并叠加关联的已验证[算法模板](../templates-trd/snippets.md)加分；
  - 实绩达标、由下游知识点（达到「熟悉」及以上）自动反推得到的「熟练」，以及你手动标记的「熟练」，在技能树画布、领域导航栏、总览进度带与成就系统中采用**同一套统计口径**。
  - 来源说明（「做过 N 题」「由「X」推断」「手动标记」）收敛在右侧节点检查器中，画布保持干净清爽。

### 左侧领域推荐与手动覆写

- **领域推荐即点即刷**：左侧领域列表下方固定展示当前领域的推荐练习题（最多 3 道）。点击题目直接加入「训练 → 做题」队列并跳转选中，悬停行末浮出 **`↗`** 图标可在浏览器直达原 OJ 题面；选中任意节点后，右侧检查器同步展示前置依赖、关联题单章节、关联的已验证算法模板、离线百科词条与针对性推荐题目。
- **单节点与整领域手动标记**：已掌握但未在同步平台留痕的基础模块，可通过节点或领域检查器的 `⋯` 菜单标记为「学习中 / 熟练」，或使用**「把本领域标为熟练」**批量标记，亦随时可**「恢复自动」**。手动覆写原子保存在当前工作区的 `training/skill-states.toml` 中，随工作区版本化管理。

---

## 题单（Problem Sheets）

题单在「训练 → 做题」左侧分组栏中统一浏览与刷题，支持三层来源按优先级自低向高合并：

1. **内置综合题单 `builtin:sfoi-luogu`**：改编自 **StudyingFather** 整理维护的 [SFOI-Team/luogu-problem-list](https://github.com/SFOI-Team/luogu-problem-list) v2.0，遵循 [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/deed.zh) 与 [SATA](https://github.com/zTrix/sata-license) 协议共享；页面底部与 CLI 均完整展示原作者署名、来源链接与许可声明。
2. **插件题单（`training_pack`）**：由已安装的纯声明式 `training_pack` 扩展提供的专题题单。
3. **工作区自定义题单（`training/sheets/*.toml`）**：存放在当前工作区并纳入 Git 管理的个人或队内题单；同名 ID 自动覆写低优先级来源。

### 计数与刷题联动

- **纯实绩计数**：题单侧栏、章节头与总进度严格按**「已过题数 / 总题数」**统计（不受技能树下游反推影响），过题状态在运行时自动合并外部 OJ 同步与本地日志，绝不将个人进度写回题单定义文件。
- **一站式练习闭环**：悬停未通过的题目点击「＋」即可加入「做题」队列（自动归入以该题单命名的分组）并用悬浮小窗开写；同时支持快捷标记 AC / 撤销 AC，以及在题单章节与技能树节点之间双向跳转。

---

## 里程碑成就（Achievements）

成就页基于全量历史训练数据自动计算，涵盖多维度成长记录：

- **多阶实绩勋章**（铜 I / 银 II / 金 III / 满阶 IV 双圈）：覆盖刷题总量、连续活跃天数、高难题目突破、多平台涉猎、单域精通、题单完成度与算法模板沉淀；
- **高光里程碑与隐藏彩蛋**：记录训练过程中的关键节点与趣味彩蛋；
- **确定性日期回溯**：依据全量提交记录、题单完成记录、技能标记时间与工作区产物时间，准确回溯每项成就的真实达成日期与触发题目；
- **难度门槛以自评为准**：涉及「中等」「难」「很难」等难度门槛的成就仅统计你自己评定的难度（见[给题目评难度](./index.md#rating-difficulty)），未评定题目不计入，平台原生难度不参与判定。

---

## 工作区自定义（`training/progression.toml`）

无需编写插件，在工作区新建 `training/progression.toml` 即可切换至插件提供的技能树预设、隐藏内置或插件题单、补充个人常用标签别名，或在基底图谱上叠加自定义节点与成就：

```toml
# 切换至已安装 training_pack 插件提供的预设（省略时默认 "builtin:xcpc-default"）
preset = "plugin:my-training-pack/icpc-sprint"

# 可选：禁用内置或插件题单（隐藏且不参与熟练度/推荐/成就计算）
disabled_sheets = ["builtin:sfoi-luogu"]

# 为已有节点追加自定义标签别名，匹配题库或外部 OJ 的细粒度标签
[tag_aliases]
segtree = ["segment-tree", "zkw-segtree"]

# 在基底图谱上叠加自定义节点
[[nodes]]
id = "slope-trick"
domain = "dp"
name = { zh = "斜率维护（Slope Trick）", en = "Slope Trick" }
prereqs = ["dp-cht"]
tags = ["slope-trick"]
```

完整配置字段与声明式成就指标说明，请参阅[训练成长包插件](../plugins/training-packs.md)与[配置文件速查](../reference/workspace-files.md)。

---

## 成长相关 CLI 命令

以下子命令均隶属 `xcpc training`，支持全局 `--json` 输出；写操作受 `--read-only` 门禁保护。

```bash
# 查看当前工作区技能树熟练度、推荐题目、题单进度与成就达成日期
xcpc training progression
xcpc training progression --preset builtin:xcpc-default --json

# 手动设置或恢复单个技能节点状态（learning / proficient / auto）
xcpc training skill-set dsu proficient
xcpc training skill-set bbst auto

# 批量设置或恢复整个算法领域的节点状态
xcpc training domain-set intro proficient
xcpc training domain-set intro auto

# 列出与查看训练题单，或新建并追加工作区自定义题单
xcpc training sheets list
xcpc training sheets show builtin:sfoi-luogu
xcpc training sheets create my-dp-sprint --name "动态规划专项" --name-en "DP Sprint"
xcpc training sheets add-item my-dp-sprint linear-dp \
  --platform luogu \
  --problem-key P1020 \
  --title "导弹拦截" \
  --url "https://www.luogu.com.cn/problem/P1020"
```

---

## 下一步

- 查看训练总览仪表盘、多平台同步与自评难度：[总览与多平台同步](./index.md)
- 从题单与推荐题目一键进入本地刷题：[做题队列与悬浮小窗](./practice-workbench.md)
- 打包分发自定义技能树预设、题单与成就包：[训练成长包插件](../plugins/training-packs.md)
