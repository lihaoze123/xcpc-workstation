---
title: 数据视图与手动记录
---

# 数据视图与手动记录

在桌面端切换至「训练」空间后，顶部工具栏提供**总览**、**做题**、**成长**三个子视图与「同步」操作；「做题」内分为「题目」与「提交」两段，「题目」另有接收开关、搜索与「+ 添加」；所有核心指标与记录能力也均通过 `xcpc training` CLI 和 MCP 工具完整暴露。

![XCPC Workstation 训练看板总览界面](../assets/images/training.png)

---

## 子视图

### 1. 总览（Overview）

总览是一张全景仪表盘，自上而下依次为：**头部 → 下一场 → 进度带 → 热力图 → 难度与标签 → OJ 区**（先跨平台统一数据、后各 OJ 数据；从近期到长期）。各分区之间只用留白分隔。

- **头部**：居中排列的三列「**过题**（累计，副行「近 30 天 +N」）/ **连续**（N 天，副行「最长 N 天」）/ **今日**（过题数，副行「N 次提交」）」。口径固定，不受时间窗口影响；数值为 0 时与其他数字同样显示。
- **下一场**：有近期比赛时，头部下方显示一行「下一场　比赛名　还有 N 小时」，点击打开「信息 → 赛程」；没有近期比赛时不显示。
- **进度带**：「**点亮** x / y + 进度条」打开技能树（定位到下一个待点亮节点）；「**下一题** 题号 题名 知识点」直接打开该题的 OJ 页面；「**成就** x / y + 最近解锁」打开成就页。
- **过去一年热力图**：截至今日的近 52–53 周网格，每周从周一开始；颜色按本人过去一年活跃日题量的 P25 / P50 / P75 自适应分档，图例为「少 → 多」。读数行默认显示今天，悬停或点击某天时切换为该天（`过题 N，最难：<平台> <原生难度>`）。
- **难度与标签**：节标题右侧的时间窗口「**近 90 天 `90d`** / **近一年 `year`** / **全部 `all`**」（默认全部）**只作用于难度分布柱与标签表**。
  - **难度**：子标题右侧切换平台（只列出有难度数据的平台），按平台原生口径展示。`rating` 型平台（Codeforces、AtCoder 等）统一按 `<1200 / 1200–1599 / 1600–1999 / 2000–2399 / 2400–2799 / 2800+` 分档，`tiers` 型平台（如洛谷）按插件声明的原生等级分档；分布柱为单一品牌色，长度只表示数量。下方趋势图按月取点，每个点统计**近 6 个月**内过题的**中位数与 P25–P75 色带**，曲线连续平滑，固定展示全部历史，悬停时显示读数。
  - **标签**：跨平台统计各标签的过题数，标签名优先使用内置中文名，其次使用技能树别名；列表与左侧难度区等高，在内部滚动查看全部标签。
  - **点击任意难度柱或标签行**，都会带着对应筛选条件跳转到「做题 → 提交」。
- **OJ 区**：每个有 Rating 的平台一个指标标签页（段位色点 + 平台名 / 当前 Rating / 最高 Rating，按当前 Rating 降序）；下方为所选平台的 Rating 曲线，横轴为真实时间，纵轴刻度标在插件 `[rating]` 声明的段位分数线上，悬停或点击可查看单场比赛的名称、排名与涨跌。没有任何平台有 Rating 时整个区域不显示。

### 2. 做题（Practice）

「做题」统一承载 VP 场次与补题，是「眼下要补什么」的唯一入口，分为「题目」与「提交」两段。「题目」是做题状态管理：顶部可在「待做」（默认，待补与尝试中）、「已完成」（已过与已补）、「全部」之间切换；做题小窗与接题见[做题小窗与接题](practice-workbench.md)。列表是单栏全宽，按来源平级分组：每场 VP 一组、每个题单一组，其余（手动添加、从「提交」或「技能树」加入的题）归入「其他」。进行中的 VP 置顶，其余组按最近活动排序，正在推进的组浮在上面。

- **进行中的 VP**：切回「做题」或其他空间时后台单调计时持续运行，顶部保留「进行中 VP / 剩余时间 / 继续 VP」入口；赛中榜单题号列头若已绑定原题链接，点击即可直接打开题面。
- **VP 场次组**：组头为赛站名、日期、排名或奖牌与补题进度（如「补题 5/7」），右侧是「榜单」（打开该场 VP 的榜单页，左上「←」返回）与 `⋯` 菜单（关联 OJ 比赛、移出剩余未补的题、显示已移出的题）。组内默认列未补的题，按现场过题人数降序；未补完场次底部提供默认折叠的「赛中已过 N 题」，展开后可直接记复盘笔记或将队友赛中通过的题改回「待补」加入个人补题进度。不打算补的题点「移出」即从该场排除，进度分母随之减一；全部补完的场次折叠为一行「已补完」并下沉，点击可展开。
- **正式赛补题组**：在「做题 → + 添加」或「提交」工具栏点击 **「从近期正式赛导入补题」**，可从近期有未过题的 Codeforces / AtCoder / 牛客等正式赛中一键导入未过题并独立成组，后续同步到 AC 自动核销。
- **题单组 / 其他**：按加入时间倒序。
- **最近补完**：题单组与其他组中已过 / 已补的题移入底部折叠组。

每行显示题号、标题、平台、难度与状态胶囊，**不显示算法标签**（防剧透）。点击行打开[做题小窗](practice-workbench.md)（首次打开时按目录规则建好题目文件夹）；悬停出现「在编辑器里打开」「打开题目网页」「标为已补」（VP 题还有「改链接」）；状态胶囊可在「待补 / 尝试中 / 已过 / 已补」间切换，或「移出」（若对已过题目手动改回「待补 / 尝试中」，会尊重你的手动状态，直至同步到更新的 AC 提交后自动核销）。若题目通过 `[[source]]` 匹配到工作区题库题，悬停时还会出现「在出题中打开」，直接在工作室中打开该题，左上「←」回到做题。顶部工具栏只有搜索与「+ 添加」。

**关联 OJ 比赛与自动核销**：在 VP 组头的 `⋯` 中选择「关联 OJ 比赛」，粘贴一次 CF Gym、AtCoder、QOJ 等平台的比赛链接，由已启用 OJ 插件按平台规则离线匹配题号并提示匹配数量（如「已自动关联 M / N 题」），同时自动回填题名与原生难度；个别对不上的题可在行上「改链接」。关联保存在工作区 `training/bindings.json`；OJ 同步拉到已关联题的 AC 后自动记为已补，且在统计过题数与热力图时自动去重合并。

#### 提交

「做题」的第二段，只读的 OJ 提交流水；总览中点击难度柱或标签会带着筛选条件来到这里。集中检索 `oj_sync.db` 中的外部提交与本地记录，工具栏收拢为单行，默认按提交时间倒序展示。每条记录占一行：灰色题号列（如 `CF 165D`、`AT agc079_d`、`LG P5594`）、题名、同行标签（按技能树别名显示，匹配不上时显示 OJ 原文）、原生难度（色点 + 数字）、结果与时间（同一年内省略年份）：

- **只按提交**：一条提交一行，按时间倒序；「我要做哪些题」在「题目」里管理，这里只回答「最近交了什么」。
- **单行筛选工具栏**：提供自由文本搜索（题号、标题、比赛 ID）、平台下拉、结果下拉（全部 / 通过 / 未通过）以及从总览页下钻带入的标签筛选；「未通过」只列始终没有通过的题的提交。仅当选定单一平台时出现难度筛选（`rating` 型平台使用上述统一分档，`tiers` 型平台使用原生档位）（桌面端不暴露优先级排序或单题覆写入口，如需按 `effective_priority` 排序可使用下方 `xcpc training submissions` CLI）。
- **加入做题**：悬停未通过的题即可点击「加入做题」，以「待补」进入「题目」的「其他」组；已在做题中的题保持原状态。已在题库中的题显示「在出题中打开」。

### 3. 成长（Progression）

基于全量历史训练数据（不受总览页时间窗口影响）派生，提供**算法技能树**（10 领域 110 节点、统一 0–100 熟练度与单一口径）、**三层题单**（内置 SFOI 洛谷综合题单 + 插件题单 + 工作区题单）与 **43 项里程碑成就**。

完整说明、工作区自定义（`training/progression.toml`）与相关 CLI 用法，请参阅独立章节：[成长：技能树、题单与成就](./progression.md)。

---

## 手动记录与 `training/logs.jsonl`

对于非同步平台（如校内 OJ、洛谷、线下模拟赛、纸面推导）或需要手动标注补题状态的场景，可以在「做题 → 题目」右上角「添加 → 添加题目」粘贴链接或写题名（建好做题文件夹并打开小窗，见[做题小窗与接题](./practice-workbench.md)），之后在行尾状态里改为「已过」或「已补」；也可以用 CLI 追加记录到工作区的 `training/logs.jsonl` 中。还没有任何训练数据时，「总览」的引导里有一个手动记录弹窗，默认状态为「待补」，线下已经过了的题可选「已过」补记。

手动记录弹窗支持三种录入方式：

1. **关联已有题库题目**：输入关键词实时检索当前工作区题目并标记状态；
2. **粘贴外部题目链接**：自动调用已启用插件离线解析平台与题号，并从 `oj_sync.db` 补全元信息；
3. **自由填写独立记录**：直接填写标题、可选难度 Rating、标签、日期与简短备注，无需先在题库建题。

---

## `xcpc training` 命令行用法

`xcpc training` 提供 10 个子命令，均支持全局 `--json` 参数输出结构化 JSON，便于脚本统计或外部集成。本页列出数据视图、手动记录与优先级管理相关的 6 个子命令；技能树、题单与成就相关的 4 个子命令（`progression` / `skill-set` / `domain-set` / `sheets`）见 [成长：技能树、题单与成就](./progression.md)。

### `xcpc training status` — 修改工作区题目的训练状态

为当前工作区已有题目追加一条状态变更记录到 `training/logs.jsonl`，并输出合并外部同步后的最新派生状态。

```bash
# 标记题库中的题目为已补题 / 待做 / 已尝试 / 通过
xcpc training status cf-1999a upsolved
xcpc training status tree-dp todo

# 清除该题目的手动状态覆盖（恢复为纯外部同步状态或 none）
xcpc training status cf-1999a clear
```

可选状态值：`todo`、`attempted`、`ac`、`upsolved`、`clear`。

### `xcpc training log` — 记录手动训练条目

支持为工作区题目标记状态，或记录一条独立的外站/线下训练条目。

```bash
# 记录一条独立的外站/线下刷题条目
xcpc training log \
  --title "P3805 manacher" \
  --platform luogu \
  --rating 1800 \
  --tags string,manacher \
  --status ac \
  --note "注意边界哨兵字符"

# 通过外站链接记录（已启用插件可识别时自动补全题名与难度）
xcpc training log \
  --url "https://codeforces.com/problemset/problem/1999/A" \
  --status upsolved

# 为工作区已有题目指定历史时间记录状态（RFC 3339）
xcpc training log --problem cf-1999a --status ac --at "2026-11-20T14:30:00Z"
```

常用选项：

| 选项 | 说明 |
| :--- | :--- |
| `--problem <ID>` | 关联工作区已有题目 ID（独立记录时省略） |
| `--title <TITLE>` | 题目标题（独立记录必填，除非可从 `--url` 或 `--problem` 解析） |
| `--status <STATUS>` | 训练状态：`ac`（默认）、`upsolved`、`attempted`、`todo`、`clear` |
| `--rating <INT>` | 统一难度 Rating |
| `--tags <T1,T2>` | 逗号分隔的标签列表 |
| `--platform <NAME>` | 平台标识（如 `codeforces`、`luogu`、`local`） |
| `--url <URL>` | 外部题目链接（已启用插件可识别时自动离线解析） |
| `--at <RFC3339>` | 记录时间戳（默认当前 UTC 时间） |
| `--note <TEXT>` | 简短备注 |

### `xcpc training dashboard` — 查看训练看板指标

输出各平台账号概况、KPI、连续活跃天数、热力图数据、Rating 曲线（全部历史）、按月难度趋势（每月取近 6 个月滚动窗口的中位数与 P25–P75，全部历史）、统一难度分档与标签分布。

```bash
# 默认查看全量时间窗
xcpc training dashboard

# 查看近 90 天指标，并仅统计 Rating >= 1900 的标签分布（JSON 输出）
xcpc training dashboard --window 90d --min-rating 1900 --json

# 指定热力图统计年份
xcpc training dashboard --year 2026
```

- `--window <30d|90d|year|all>`：统计时间窗（默认 `all`；`year` 为近 365 天），作用于窗口内过题统计、难度分档与标签分布。
- `--year <YYYY>`：热力图自然年（默认当年）。
- `--min-rating <INT>`：标签分布的最低统一 Rating 过滤阈值。

### `xcpc training contests` — 查询近期赛程（桌面端见「信息 → 赛程」）

```bash
# 查看近期与进行中的全部平台比赛
xcpc training contests

# 仅查看 AtCoder 比赛并包含已结束赛程
xcpc training contests --platform atcoder --all
```

### `xcpc training submissions` — 检索提交记录

```bash
# 按题去重，仅列出未通过的 Codeforces 1600–2100 分题目
xcpc training submissions \
  --by-problem \
  --unsolved \
  --platform codeforces \
  --min-rating 1600 \
  --max-rating 2100

# 按标签、结果与关键词检索，并按跨平台优先级降序排序
xcpc training submissions --tag dp --verdict AC --search "tree" --sort-by priority_desc --limit 50 --offset 0 --json
```

常用选项：`--by-problem`、`--unsolved`、`--platform <ID>`、`--verdict <V>`、`--min-rating <INT>`、`--max-rating <INT>`、`--tag <TAG>`、`--search <TEXT>`、`--sort-by <submitted_at|priority_desc|priority_asc>`、`--limit <N>`（默认 `100`）、`--offset <N>`（默认 `0`）。

### `xcpc training priority` — 管理平台默认优先级与单题优先级覆写

查看各 `oj_source` 平台的原生 `[difficulty]` / `[rating]` / `[oj]` 声明，调整平台级默认优先级（写入 `<dataDir>/sync_config.json`）或设置单题优先级覆写（写入 `<dataDir>/oj_sync.db`，绝不写入工作区内容文件；写操作受 `--read-only` 拦截）。该能力面向 Core / CLI / MCP 的跨平台排序键与成就难度阈值判定，桌面端不提供对应的优先级配置界面：

```bash
# 查看已发现 OJ 平台的原生难度声明与当前平台级覆写
xcpc training priority platforms
xcpc training priority platforms --json

# 调整离散分档平台的档位权重，或为连续评分平台设置整体偏移量
xcpc training priority set-platform luogu --tier 5=2100 --tier 6=2450
xcpc training priority set-platform atcoder --offset 200
xcpc training priority reset-platform atcoder

# 查看、设置与清除单题优先级覆写
xcpc training priority list --platform luogu
xcpc training priority set luogu P1001 900
xcpc training priority reset luogu P1001
```
