---
title: 总览与多平台同步
---

# 总览与多平台同步

「训练」空间面向个人长期刷题与备赛复盘，顶部平铺**「总览 / 做题 / 技能树 / 成就」**四个一级视图与「同步」操作。自动聚合 Codeforces、AtCoder 以及按需扩展的国内外 OJ 平台记录，同时支持手动补录线下与校内 OJ 刷题，所有核心指标与记录能力也通过 `xcpc training` CLI 与 MCP 工具完整开放。

![XCPC Workstation 训练总览：跨平台核心指标、年度热力图、自评难度分布、标签统计与多平台 Rating 曲线](../assets/images/training.png)

---

## 总览仪表盘（Overview）

总览按「跨平台统一数据 → 各 OJ 平台数据」与「近期 → 长期」的顺序自上而下排布，各分区之间仅以留白分隔：

- **下一场**：存在近期比赛时，最上方显示一行「下一场　比赛名　还有 N 小时」，点击直达「信息 → 赛程」；暂无近期比赛时不显示。
- **核心指标（KPI）**：居中三列展示**过题**（累计总量与近 30 天新增）、**连续**（当前连续活跃天数与历史最长连续天数）与**今日**（今日过题数与提交次数）。三项口径固定，不受下方时间窗口影响。
- **进度带**：
  - **技能**：展示已点亮技能进度条，点击直达[技能树](./progression.md)并定位下一个待点亮节点；
  - **下一题**：优先推荐做题队列中的题目（点击跳入「做题」定位该题），或推荐题单中的下一道题（点击打开原题页面）；
  - **成就**：展示已解锁进度与最近解锁项，点击打开[成就页](./progression.md)。
- **过去一年热力图**：截至今日的近 52–53 周网格（每周从周一开始），色阶按本人过去一年活跃日题量的分位数自适应分档。读数行默认显示今日统计，悬停或点击某天可查看该日过题数与按自评难度挑出的最难题。
- **自评难度分布与标签统计**：右侧时间窗口（**近 90 天 `90d`** / **近一年 `year`** / **全部 `all`**，默认全部）仅作用于本区块。
  - **5 档自评难度分布**：统计已过题目在你自己评定的五档（很简单 / 简单 / 中等 / 难 / 很难）与「未评定」上的数量分布；分布柱采用单一品牌色，只统计自评难度，不混入平台原生难度。
  - **跨平台标签分布**：汇总各平台已过题目的算法标签（优先显示中文名与技能树别名），与左侧难度区等高并支持内部滚动。
  - 点击任意难度柱或标签行，即可查看或定位对应的题目记录。
- **多平台 Rating 曲线**：每个拥有 Rating 历史的平台独立一个标签页，展示段位色点、当前 Rating 与最高 Rating（按当前 Rating 降序排列）。下方以真实时间为横轴绘制 Rating 曲线，纵轴刻度对齐平台段位分数线，悬停或点击节点可查看单场比赛的名称、排名与分数变化。尚无 Rating 数据的平台不占用版面。

### 给题目评难度 { #rating-difficulty }

难度完全由你自己评定，分为五档：**很简单 / 简单 / 中等 / 难 / 很难**（列表色点依次对应灰、绿、蓝、紫、红）：

- 在[做题小窗](./practice-workbench.md)底栏的状态菜单中可顺手评定（再次点击已勾选档位即清除）；
- 在「做题」右侧详情栏、题目行右键菜单或多选后的底部浮动栏中可单题或批量设置；
- 评定结果保存在当前工作区的 `training/difficulty.toml` 中，随刷题仓库纳入版本控制，统一驱动看板难度分布、筛选与成就门槛。平台原生难度（如 Codeforces 分数或洛谷评级）仅作参考展示，不参与统计。

---

## 多平台 OJ 账号同步

应用内置 **Codeforces** 与 **AtCoder** 两个官方数据源插件，同步账号概况、比赛 Rating 历史、提交记录与赛程日历。如需接入更多平台（如洛谷、牛客竞赛、QOJ 等），可在训练空状态或「设置 → 账号」底部点击**「添加 OJ…」**直接安装官方或社区 `oj_source` 扩展（或参考[插件开发指南](../plugins/index.md)自行扩展）。

### 内置网页登录与手动 Cookie

部分平台（如洛谷、牛客竞赛、QOJ）同步完整提交记录时需要登录态或浏览器会话 Cookie。桌面端与命令行提供两种互补方式：

- **桌面端内置网页登录（推荐）**：支持网页登录的 OJ 在未登录时会在账号框下方提示「未登录，只能同步公开信息」。点击**「网页登录」**弹出独立内置登录窗口，完成登录（含验证码或安全校验）后自动识别登录态（也可点击顶部**「我已登录，完成验证」**），并在未填 Handle 时自动识别账号/UID。后续同步由桌面端透明代理同源请求，完整保留 `HttpOnly` 与会话 Cookie，无需手动复制请求头；同步时若因未登录无法拉取提交，右下角提示条会直接提供**「登录」**按钮。
- **手动 Cookie（CLI / 高级回退）**：在桌面端收起于对应 OJ 行的 `⋯` 菜单中，保存后写入操作系统密钥链，供桌面端与无头 CLI 共用；当同时存在手动 Cookie 与网页登录态时，手动 Cookie 优先。

### 账号管理与增量同步

每个平台维护一个主账号 Handle。在桌面端「训练」空状态引导或「设置 → 账号」中填写并验证通过后，输入框旁会显示解析出的账号身份并**立即自动触发首次同步**；在训练顶栏点「同步」可随时手动拉取最新记录。应用默认在启动时后台自动增量同步，各平台错误相互隔离，单个平台限流或超时不会影响其他平台；即使尚未配置某平台 Handle，只要对应扩展处于启用状态，仍会自动拉取其近期赛程。

也可以通过命令行管理账号与触发同步：

```bash
# 查看、设置或清空平台 Handle
xcpc sync handle codeforces
xcpc sync handle codeforces tourist
xcpc sync handle atcoder tourist
xcpc sync handle codeforces --clear

# 增量同步全部已配置平台（同时更新赛程）
xcpc sync

# 仅同步指定平台，或忽略增量进度执行全量重拉
xcpc sync --platform codeforces
xcpc sync --full
xcpc sync --platform atcoder --full
```

!!! info "切换或清空 Handle 时的自动清理"
    切换或清空某平台的 Handle 时，同步引擎会自动清理该平台本地缓存中的旧账号概况、Rating 历史与提交记录并重置增量进度，避免不同账号的数据混杂；公共赛程与题目元数据会予以保留。

---

## 手动记录离线与外站题目

对于校内 OJ、线下模拟赛或纸面推导等未接入自动同步的题目，有两种便捷方式记入训练记录：

- **从「做题」添加（推荐）**：在「训练 → 做题」顶栏点击**「＋」**，粘贴外部链接（自动识别平台与题号）或直接写题名，回车即可建立做题文件夹并打开小窗，完成后在右键菜单或详情栏标记为「已过」（详见[做题队列与悬浮小窗](./practice-workbench.md)）。
- **空状态引导或 CLI 补录**：尚无训练数据时，「总览」引导页提供手动记录弹窗（支持粘贴外站链接或自由填写标题、自评难度、标签、日期与备注），也可随时用 `xcpc training log` 追加记录。

---

## `xcpc training` 命令行用法

`xcpc training` 的全部子命令均支持 `--json` 输出结构化数据，便于脚本分析或外部工具调用。以下列出总览、提交检索、手动记录与自评难度相关命令；技能树、题单与成就相关命令见[成长：技能树、题单与成就](./progression.md)。

### 查看总览指标与赛程

```bash
# 查看全量时间窗的总览指标（KPI、热力图、Rating 曲线、自评难度与标签分布）
xcpc training dashboard

# 查看近 90 天指标，且标签分布仅统计自评「难」及以上的题目
xcpc training dashboard --window 90d --min-difficulty 4 --json

# 指定热力图统计年份
xcpc training dashboard --year 2026

# 查询近期与进行中的比赛赛程（桌面端见「信息 → 赛程」）
xcpc training contests
xcpc training contests --platform atcoder --all
```

### 检索提交与手动记录

```bash
# 按题去重，列出未通过且自评「中等」到「很难」的 Codeforces 题目
xcpc training submissions \
  --by-problem \
  --unsolved \
  --platform codeforces \
  --min-difficulty 3 \
  --max-difficulty 5

# 按标签、结果与关键词检索提交
xcpc training submissions --tag dp --verdict AC --search "tree" --limit 50 --json

# 手动记录一条离线或外站刷题条目
xcpc training log \
  --title "P3805 manacher" \
  --platform luogu \
  --difficulty 4 \
  --tags string,manacher \
  --status ac \
  --note "注意边界哨兵字符"

# 通过外部链接记录（已启用插件可识别时自动补全元信息）
xcpc training log \
  --url "https://codeforces.com/problemset/problem/1999/A" \
  --status ac

# 批量设置或清除自评难度（1 很简单 … 5 很难）
xcpc training difficulty 4 codeforces:1999D atcoder:abc350_g
xcpc training difficulty --clear codeforces:1999D

# 更新工作区已有题目的手动状态（todo / attempted / ac / clear）
xcpc training status cf-1999a ac
```

---

## 数据存放与隐藏空间

- **跨工作区共享的外部缓存**：各平台账号配置与外部 OJ 同步缓存保存在用户全局应用数据目录（`<dataDir>`，桌面端与 CLI 共用），在任意工作区打开都能直接看到你的同步进度，不会把大体积缓存写入工作区仓库。
- **随工作区版本化的个人训练记录**：手动补录与状态变更追加在当前工作区的 `training/logs.jsonl`，自评难度保存在 `training/difficulty.toml`，VP 与 OJ 比赛绑定保存在 `training/bindings.json`，均可按需随工作区纳入 Git。详细路径与字段说明见[配置文件速查](../reference/workspace-files.md)。
- **隐藏训练空间**：如果当前不需要训练看板，可在**「设置 → 外观」**的侧栏导航分节中关闭「训练」，或右键左侧栏图标选择「在侧栏隐藏」。隐藏设置跟随用户而非工作区，不会删除任何本地记录或同步缓存。

---

## 下一步

- 管理日常刷题、浏览器接题与悬浮做题小窗：[做题队列与悬浮小窗](./practice-workbench.md)
- 查看算法技能树、题单与里程碑成就：[成长：技能树、题单与成就](./progression.md)
- 查看 `xcpc sync` 与 `xcpc training` 完整命令参数：[命令行手册（CLI）](../cli-mcp/cli.md)
