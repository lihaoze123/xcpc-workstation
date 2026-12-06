# Phase 10.5：纯选手闭环修复与体验收敛

> 2026-12-06 Swarm 全维审计 + `/grill-me` 对齐定稿。
> 目标：在不新增重量级模块的前提下，修掉 Phase 10 落地后暴露的 P0 数据/状态硬伤，补齐纯选手在「正式赛补题、三人组队 VP、笔记编辑/全屏/召回/沉淀、首次上手」上的核心断链，彻底清理残留的出题人心智痕迹。

---

## 1. 确定性硬伤与数据一致性修复

### 1.1 `信息 → 赛程` 同步入口与空态闭环
- **问题**：`apps/desktop/src/ui/info/InfoView.tsx` 在 `infoSubTab() === "schedule"` 时隐藏了右上角工具栏，导致 `ContestsTab.tsx` 空态文案提示的「点击右上角『同步』」根本不存在，且首次进入不会触发同步。
- **方案**：
  - 为 `ScheduleView` 保留顶部「同步赛程」按钮（与赛程页状态一致）；
  - 首次进入 `信息 → 赛程` 且本地尚无缓存数据时，静默触发一次 `sync_contests`。

### 1.2 VP 赛中后台保活与题面直达
- **问题**：`apps/desktop/src/ui/TrainingView.tsx` 在点 `←` 返回「做题」时置空 `activeVpSessionId` 并卸载 `VpView`，导致赛中退回即停表（违背 `docs/specs/info/board-vp.md` §2.5「隐藏时不中断」）；且赛中 `VpView` 无法直达已绑定的 OJ 题面。
- **方案**：
  - 进行中的 VP 在切回「做题」或切换其他空间时保持后台计时（单调时钟持续推进并节流写回 `elapsed_seconds`），顶栏/做题顶部保留「进行中 VP · 剩余时间 · 继续 VP」入口；
  - `VpView` 榜单题号列头若存在 `training/bindings.json` 对应题目链接，点击直接用外部浏览器打开原题。

### 1.3 VP 绑定题双倍计数去重
- **问题**：`crates/xcpc-sync/src/analytics.rs` 在统计 `total_ac`、`today_ac`、`month_ac` 与年度热力图时仅按 `oj_solved_keys.contains(&rec.canonical_key)` 去重，未读取 `training/bindings.json`，导致绑定 CF Gym 等 OJ 后的 `board:<cid>/<label>` 与同步记录被重复计数。
- **方案**：
  - `analytics.rs` 聚合时接收当前工作区的 `bindings.json` 映射表；当某条 `board:` 记录绑定到了某个 `(platform, id)` 且该 key 已出现在 `oj_solved_keys` 中时，按同一题去重合并（保留最早 AC 时间戳）。

### 1.4 多平台比赛级 OJ 绑定与元数据回填
- **问题**：`crates/xcpc-app/src/practice.rs` 比赛级绑定硬编码拼接 `{url}/problem/{label}`，对 AtCoder（`/contests/<cid>/tasks/<cid>_<a>`）、牛客、QOJ 等平台全部静默失效且不告知匹配数量；`PracticeTab.tsx` 给 `BoardRow` 传 `title={null}`，即使 `oj_sync.db` 已有缓存也不显示题名和难度。
- **方案**：
  - 在 `oj_source` 插件协议（`xcpc-plugin` + `@xcpc-workstation/plugin-sdk`）新增可选方法 `buildContestProblemUrl(contestUrl, label)`（缺省回退 `{url}/problem/{label}`），同步升级内置 `codeforces` / `atcoder` 插件；
  - `training_bind_contest` 返回 `{ matched, total, unmatched_labels }`，桌面端绑定后以单槽 Toast 明确反馈「已自动关联 M / N 题」（未全匹配时提示可逐题改链接）；
  - `practice.rs` 组装 `PracticeBoardProblem` 时，若已绑定 `(platform, id)`，从 `oj_sync.db` 自动回填 `title` 与原生 `rating`/难度。

### 1.5 状态派生边界与题单防误伤
- **二刷 / 补队友题尊重手动状态**：修改 `crates/xcpc-domain/src/lib.rs::derive_training_status` 与 `practice.rs` 派生规则——当 `training/logs.jsonl` 中最新的手动事件为 `todo` 或 `attempted`，且其时间戳**晚于** `oj_sync.db` 中该题最近一次 AC 的时间戳时，尊重手动状态（不再瞬间弹回 `ac`）；后续再次同步到**更新的 AC 提交**时自动核销为 `upsolved` / `ac`。
- **题单取消勾选不误删待补队列**：修复 `crates/xcpc-sync/src/sheets.rs::toggle_sheet_item_ac`——若某题此前已显式在「做题」队列中处于 `todo` / `attempted`，在题单页取消 AC 勾选时恢复写回原状态（或 `todo`），不再无条件写 `Clear` 将其从「做题」静默移出。
- **加入做题去重反馈**：`SubmissionsTab.tsx` 与 `ProblemRow.tsx` 对已在「做题」队列中的题目显示「已在做题」态，避免重复点击仍弹「已加入做题」。

---

## 2. 训练与 VP 业务闭环补齐

### 2.1 三人组队 VP：展开「赛中已过 N 题」
- **需求**：XCPC 选手多为三人组队 VP，赛中全队 AC 的题自动记 `ac` 后会被隐藏，导致选手看不到「队友过了但我想自己补」的题，也无法给赛中 AC 题直接写笔记。
- **方案**：
  - 在未补完的 VP 场次组底部新增一行**默认折叠**的弱行「赛中已过 N 题」（`N == 0` 时不显示）；
  - 展开后列出该场所有赛中 `ac` 题（与未补题同款 40pt 行，不显示算法标签），支持：
    - 直接点击「笔记」入口记复盘；
    - 点状态胶囊改回「待补」（按 §1.5 规则生效，该题立刻回到上方待补列表并计入个人补题进度）。

### 2.2 正式赛（CF / AtCoder / 牛客等）一键补题归组
- **需求**：打完正式 OJ 比赛后，「做题 → 补题」里没有任何场次结构，只能去「提交」逐题加进「其他」组。
- **原则**：坚持 Phase 10「做题只收显式意图，不自动灌水」。
- **方案**：
  - 利用 `oj_submissions.contest_id` 聚合用户近期打过的正式赛场次（含平台、比赛名、日期、过题数 / 未过数）；
  - 在「做题 → + 添加」下拉菜单及「提交」工具栏提供「从近期正式赛导入补题」入口，弹出轻量选择器列出近期有未过题的正式赛；
  - 选中一场后，将该场未通过题一键写入 `training/logs.jsonl`（带场次归属元数据），在「做题 → 补题」生成独立的**正式赛补题组**（形态与 VP 组一致：显示进度、支持「移出剩余未补的题」「复盘笔记 N」，无「榜单」按钮），后续在 OJ 同步到 AC 自动核销。

### 2.3 总览「下一题」联动与加题减摩擦
- **总览「下一题」联动做题队列**：`OverviewTab.tsx` 进度带的「下一题」按优先级取：进行中 VP → 最近未补完 VP / 正式赛组的队头待补题 → 零散待补队列首题 → 若全部为空再回退至技能树 `recommended_problems[0]`；点击优先进入做题或打开题面。
- **粘贴 URL 实时解析预览**：
  - `ManualLogModal.tsx` 改为「顶部 URL 粘贴框 + 实时离线解析预览卡片（平台 / 题号 / 题名 / 难度）」，其余手工字段默认折叠；
  - `ProblemSheetsPane.tsx` 自定义题单添加题目同样接入 `resolve_problem_url_offline`，粘贴 URL 自动回填表单四项。

---

## 3. 笔记增强、召回与跨空间双向对称

### 3.1 笔记置顶（`pinned`）
- **落盘**：`notes/<YYYYMMDD-HHmmss>.md` frontmatter 新增可选布尔字段 `pinned: true`（为 `false` 或未置顶时不写入该键，保持 `.md` 干净）。
- **交互**：
  - 卡片 `⋯` 菜单新增「置顶 / 取消置顶」；
  - 置顶卡片带淡色图钉图标，固定排在时间流顶部（按时间倒序）；
  - 左栏仅当工作区存在置顶笔记时显示「已置顶 N」快捷筛选（0 条时不占位）。

### 3.2 笔记编辑增强与全屏阅读/分栏写作
- **保留 Memos 时间流**：短记体验不变，继续 720px 单栏流式记录与原地编辑。
- **编辑框增强**：
  - 接入现有 `/` 斜杠命令菜单（行间公式、代码块、表格、`cases`/矩阵等高频块）；
  - 编辑框左下角新增 `+` 按钮，支持插入本地图片或附件（自动落盘 `notes/assets/` 并插入相对路径引用）；
  - 编辑框右下角与笔记卡片右上/菜单新增「全屏」按钮。
- **全屏阅读与左右分栏编辑**：
  - 点击「全屏」后覆盖笔记空间（左上 `←` 返回时间流），阅读态提供舒适宽度的纯文档阅读（KaTeX + 代码高亮 + 关联胶囊）；
  - 全屏编辑态支持**左右分栏实时预览**（复用 `ResizablePanelGroup` + Core `TextView` 渲染，左编右看、支持 `/` 斜杠命令、`@` 关联与左下角 `+` 插图，与时间流共享自动原子保存）。

### 3.3 笔记召回、性能与知识沉淀
- **接入 `Cmd+K` 全局搜索**：`CommandPalette.tsx` 新增「笔记」检索分组，支持按正文摘要、`#tag` 与关联对象名瞬时召回并直达该条笔记（含全屏打开）。
- **性能与多词检索**：`NotesView.tsx` 搜索加 150ms 防抖；`crates/xcpc-storage/src/notes.rs` 为 `NotesIndex` 增加基于文件 mtime 的内存缓存，避免每次按键全盘扫描解析；检索支持空格分隔多词 AND 与按关联类型筛选。
- **沉淀为算法模板 / 公式卡**：笔记卡片 `⋯` 菜单新增「沉淀为算法模板 / 公式卡」，复用 `openNewSnippetModal` 的 seed 机制（自动提取代码块填 `code.hpp` 或正文填 `notes.md` / 公式卡），创建后自动把新 `snippets:<slug>` 回写进该条笔记的 `links`。
- **修复散题回跳**：点击笔记中的散题关联 chip 时，若该题仍在「做题」列表中则优先跳回「训练 → 做题」并定位高亮，找不到再回退外部浏览器打开。

### 3.4 算法库与打包器双向对称
- `SnippetsView.tsx` 与 `SnippetStudio.tsx` 补上 `<NotesEntry link={`snippets:${slug}`} />`，看自己板子时可直接查看与新增关联踩坑笔记；
- 将「复制单文件」提升为 `SnippetsView` 详情页头一级按钮（不再藏在 `⋯` 菜单），`SnippetDetailPane` 说明 Tab 改用 Core Markdown + KaTeX 渲染；
- `BundlerModal.tsx` 持久化 `-I` 目录、上次文件与 `compact` 选项，并在 `file` 模式提供「重新读取并打包」刷新按钮。

---

## 4. 纯选手首次上手与出题心智清理

### 4.1 首次上手零阻力
- **一键进入个人空间**：`NoWorkspaceView.tsx` 新增「快速开始（默认个人空间，如 `~/XCPC`）」主入口，免去纯选手首屏手动挑空目录的困惑；保留「选择文件夹 / 打开已有工作区」。
- **无工作区只读浏览 `信息`**：将 `info` 从 `WORKSPACE_SPACES` 强拦截中解耦，无工作区时允许直接只读浏览赛程、看榜、导航与已装离线百科；修复无工作区进入 `SettingsView` 时默认落到空 `WorkspacePane` 的问题。
- **工作区边界明示**：更新 `settings.workspace.desc` 与首次引导文案，明确说明「个人刷题建议长期使用单一工作区，多人出题单独建仓」，并简要标注哪些数据随工作区走、哪些全局共享。

### 4.2 清理残留的“出题人”心智
- `NewWorkspaceModal.tsx` 选择「刷题训练」时，自动将 `authoring` 加入全局 `navHidden`（并给出轻提示「可在设置 → 侧栏随时开启出题」），且底层初始化改为**惰性创建** `problems/`、`contests/` 目录；
- `CommandPalette.tsx`：`a:new-problem` / `a:new-contest` 增加 `spaceEnabled("authoring")` 门控并移出 `training` 的 `contextWhen`；空查询近期列表提升训练/笔记/百科权重；
- `ShortcutsModal.tsx`：当 `authoring` 被隐藏时自动折叠「题库与比赛」「出版编辑」「预览画布」分组；
- `SettingsView.tsx`：将「账号」「扩展」「外观」排在「工作区」「题面版式」「编译器」之前，「题面版式」随 `authoring` 隐藏而弱化或后置。

### 4.3 「选手推荐扩展包」一键装配与镜像回退
- 为官方插件源（`OFFICIAL_PLUGIN_REPO_URL`）增加可配置国内镜像与自动回退机制；
- 在首次引导与「获取更多」顶部提供「选手常用推荐包」一键批量装配（覆盖国内常用 OJ 插件 + XCPCIO 榜单源 + OI-wiki 知识包 + 图论画板），将多个插件的权限声明合并为**单次批量信任确认弹窗**，消除连续弹窗阻力。

---

## 5. 不做（Phase 10.5 边界）
- 不恢复百科代码块「存为板子草稿」（`snippets/drafts/`）；
- 不新增笔记归档、评论、memo 间互相引用；
- 不将 `logs.jsonl` / `bindings.json` / `notes/` 迁离工作区（坚持开放目录单一事实源）；
- 本阶段不引入 Competitive Companion 与本地做题测试（归属 Phase 11）。

---

## 6. 实施分批建议
1. **Batch A（Core 与状态硬伤）**：§1.3 双倍计数去重、§1.4 插件 `buildContestProblemUrl` 与回填、§1.5 状态派生与题单修复、§2.2 正式赛聚合与导入、§3.1/§3.3 `NotesIndex` 缓存与 `pinned`。
2. **Batch B（做题与 VP UI 闭环）**：§1.1 赛程同步、§1.2 VP 后台保活与题头直达、§2.1 赛中已过折叠行、§2.2 正式赛补题组 UI、§2.3 总览下一题与 URL 实时解析。
3. **Batch C（笔记全屏/编辑与算法库联动）**：§3.1 置顶 UI、§3.2 斜杠命令/`+` 附件/全屏阅读与左右分栏、§3.3 `Cmd+K` 接入与沉淀模板、§3.4 算法库 `<NotesEntry>` 与 `BundlerModal` 持久化。
4. **Batch D（纯选手上手与推荐包）**：§4.1–§4.3 默认个人空间、无工作区只读 `信息`、出题残留清理、镜像回退与批量装配；同步更新中英双语 `website/` 文档。
