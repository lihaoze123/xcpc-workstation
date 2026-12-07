# 更新日志

所有值得注意的变更都会记录在本文件中。格式遵循 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循 [语义化版本](https://semver.org/lang/zh-CN/)。

## [0.11.0-beta.2] - 2026-12-07

本预览版补齐赛后复盘与训练规划的 MCP 工具与官方复盘 Skill，重做全应用题目难度为五档自评体系，收敛「训练 → 做题 → 题目」列表并完善做题伴侣的目录模板与代码预览体验。

### 新增

- **赛后复盘与训练规划 MCP 工具与指南**：新增 7 个选手侧 MCP 工具——`get_practice_view`、`bind_practice`、`info_get_vp_detail`、`list_training_submissions`、`list_upcoming_contests`、`add_problem_sheet_item`、`set_domain_skill_status`（3 个写工具均遵循 `--read-only` 与工作区路径沙箱），并新增内置 MCP 指南资源 `xcpc://guides/training-and-vp`（仅聚焦赛后复盘与训练规划，不介入做题时调试）。
- **官方赛后复盘 Skill（`xcpc-training-review`）**：提供赛后 VP 复盘、短板诊断与周计划、赛后知识沉淀三条工作流；`xcpc init --with-skills` 现一并安装出题与训练复盘两套 Skill。
- **自己评的五档难度**：难度改为由你自己评价，分五档「很简单 / 简单 / 中等 / 难 / 很难」。做题小窗的状态菜单里顺手评，「题目」页右键或多选批量「设难度」；评过的写入工作区 `training/difficulty.toml`（随刷题仓库进 Git）。命令行 `xcpc training difficulty <1-5> <key>...`，MCP 工具 `set_training_difficulty`。
- **展开代码复制前预览**：做题小窗复制展开后的代码前支持先预览实际内联展开的结果，确认无误再复制提交。
- **做题目录模板增强**：支持日期/时间占位符、自定义源文件名、常用目录预设与平台别名映射。

### 变更

- **训练 → 做题 → 题目收敛**：默认不再自动分组，所有题按最近活动（加入、状态变化、同步到新提交）排成一张列表；「分组方式」与题库一致（无 / 分组 / 来源 / 比赛 / 难度），按比赛时同平台同比赛编号的题合为一节。去掉左侧分组栏，状态筛选、分组方式、搜索与「添加」合到子页一行，接收开关并入「添加」菜单。行去掉平台列与状态胶囊，改为带平台的编号与行尾 ✓ / ✗ 标记，悬停只留「在编辑器里打开」「打开题目网页」，其余操作进右键菜单；不再显示比赛级补题进度。小窗题号行按 `meta.toml` 的平台与比赛认定同场题，不再要求同一父目录。
- **全应用只有一套难度**：题库 `problem.toml` 的 `rating = 1600` 改为同一尺度的 `difficulty = 1..5`（`xcpc problem difficulty`、`xcpc search --difficulty-min/--difficulty-max`、MCP `difficulty_min/max` 与 `difficulty`）；题库、比赛、做题页的难度显示、筛选、分组与比赛难度分布都按它，显示为档位色点加文字（灰、绿、蓝、紫、红），难度菜单与按难度分组的组标题也带色点。训练侧没自评的题沿用匹配到的题库题难度。
- **原生难度只作参考**：平台原生难度（Codeforces 数值、洛谷档位等）只在提交列表、题单题目等处作参考显示，不再参与任何分组、筛选、统计或成就判定；收入题库时只写入 `[[source]].difficulty`。
- **训练总览与成就**：「难度」改为已做出题目的 5 档自评分布（含未评定），去掉按平台切换与难度趋势；热力图读数的「最难」按自评挑选；提交页的难度筛选改为按自评、任何平台都可用；成就难度门槛改为按自评档位，删除「破壁者」。

### 修复

- **算法模板聚合头（`snippets.h`）**：自动跳过无法独立作为头文件编译的片段以及存在命名冲突的模板，并在文件末尾注释注明，避免个别片段导致整份预编译头编译失败。

### 移除

- 跨平台难度优先级换算：`oj_sync.db` 的逐题覆盖、`sync_config.json` 的 `difficulty_priorities`、插件 `[difficulty]` 档位上的 `priority`、`xcpc training priority` 与 MCP `list_difficulty_priorities` / `set_platform_difficulty_priority` / `reset_platform_difficulty_priority` / `set_problem_priority_override` / `reset_problem_priority_override`；`xcpc training submissions --sort-by` 一并删除。
- 插件 SDK（未发布）：工作区题目接口与模板数据的 `rating` 改为 `difficulty`（1–5），导入草稿不再带 `rating`，成就规则 `min_rating` 改为 `min_difficulty`，指标 `max_solved_rating` 删除。

## [0.11.0-beta.1] - 2026-12-07

预览版开始 Phase 11「选手环境辅助与 CPH 级做题伴侣」，完成前三批：11A 环境辅助、11B 一题一目录与独立选手命令行、11C 做题小窗与浏览器接题。只支持 C++。

### 新增

- **环境辅助（`xcpc env`）**：`xcpc env doctor` 与「设置 → 工具链与环境」统一体检编译器、`<bits/stdc++.h>`、预编译头、ASan/UBSan、栈大小、`gdb`、`clangd`、编辑器配置与接收端口，缺什么给出对应平台的安装命令；`bits/stdc++.h` 预编译头按编译器与编译标志自动构建、缓存与清理；`xcpc env setup` 一键生成 VS Code 与 `clangd` 配置（固定本机编译器，推荐 C/C++ 扩展，`Ctrl+Shift+B` 跑样例）。
- **一题一目录与独立选手命令行**：每道题一个文件夹（`meta.toml`、`main.cpp`、`samples/`、`stress/`），默认放在工作区 `practice/`，可指向工作区外的已有目录，路径模板在「设置 → 做题」实时预览修改；全局可用的 `xcpc run`（预编译头、`-DLOCAL`、`stderr` 调试输出分离、ASan/UBSan、`--bundle --copy`）、`xcpc stress`（对拍、反例写入样例）与 `xcpc practice open|new|list|listen`。
- **浏览器接题（Competitive Companion）**：默认关闭，只接收本机 `127.0.0.1` 的数据（默认端口 `10043`，可填多个）；单题按设置提示、打开小窗或在编辑器里打开；整场接收自动成为一个比赛分组并用小窗打开第一题。
- **做题小窗**：唯一的做题界面，贴在外部编辑器旁。圆形结果标志动效、评测（`Ctrl+Enter`）、保存 `main.cpp` 后自动评测；样例展开查看输入、期望与实际输出，原地增删改；停表、点时空限制原地修改、状态下拉与笔记跳转；同场多题时标题栏下的题号行切题（`Ctrl+Tab`）；没有编译器等无法评测时原位给出原因与「打开工具链设置」。
- **训练 → 做题 → 题目**：原「补题」改为题目状态管理（待做 / 已完成 / 全部）；自动按比赛、平台与题单分组；左侧自定义分组；多选批量改状态、移入分组或移出做题；「添加 → 添加题目」粘贴链接或写题名即建好文件夹并打开小窗。
- **算法模板聚合头**：工作区自动维护 `snippets/snippets.h`（标准库加全部模板），以它开头的源文件整体预编译；内置 `main.cpp` 模板改为 `#include "snippets.h"`；复制代码（`Ctrl+Shift+C` 或 `xcpc run --bundle`）只展开实际用到的模板并在本地编译确认，认不全时退回展开全部并提示。

### 变更

- 「训练 → 做题」的子页由「补题 | 提交」改为「题目 | 提交」；「提交」只保留按时间排列的提交流水。
- 设置新增「做题」导航项（接收器、做题目录与路径模板、外部编辑器、`main.cpp` 模板），「工具链与环境」收敛为体检、预编译头与编辑器配置。

## [0.10.0] - 2026-12-07

正式版完成 Phase 10「训练、做题、笔记与出题职责收敛」、Phase 10.5 纯选手闭环修复与 Phase 10.6 全站富文本编辑器升级。代码与 `0.10.0-rc.0` 相同；各项改动的明细见 CHANGELOG 中 `0.10.0-beta.1` 至 `0.10.0-rc.0` 的条目。插件 SDK `@xcpc-workstation/plugin-sdk` 保持 `v0.5.0`（`oj_source` 新增的 `buildContestProblemUrl` 为可选字段）。

### 要点

- **空间分工**：「设置 → 侧栏」自定义一级空间的顺序与显示；「题库」与「比赛」合并为「出题」，近期赛程移到「信息」。
- **训练 → 做题**：VP 与补题统一管理，VP 结束自动入账、关联 OJ 比赛后同步核销；正式赛一键导入未过题成组；组队 VP 可展开「赛中已过」补写复盘。
- **笔记空间**：Memos 式时间流，一条笔记一个 `notes/*.md`，`@` 关联题目、VP、百科词条、技能点与算法模板，支持置顶、`/` 命令、附件、全屏分栏与 `Cmd+K` 召回。
- **全站富文本编辑器**：笔记、出题工作室与算法模板说明统一为富文本 / 源码双模式，公式与 `#标签` 原地交互；桌面框架升级到 NSH 0.8.1，输入延迟明显下降。
- **上手与更新**：「快速开始」一键进入默认个人空间、关闭与移除最近工作区；新增预览版更新通道与启动静默检查。

## [0.10.0-rc.0] - 2026-12-06

候选发布版将全站 Markdown 写作体验升级为统一的富文本与纯净源码双模式编辑器，同步升级底层桌面框架以显著降低输入延迟并优化长文档响应，同时打磨笔记折叠展现与跨空间联动体验。

### 新增

- **全站统一富文本编辑器**：笔记时间流、全屏笔记、出题工作室与算法模板说明全面启用所见即所得富文本编辑，支持段落、标题、列表、任务复选框（含勾选对勾）、引用、代码块语法高亮、全宽表格与行列句柄菜单（上方/下方插行、左/右侧插列、切换表头、删行/删列/删表），以及节点选中框。
- **数学公式与 `#标签` 原地交互**：行内 `$…$` 点击或选中按 Enter 浮出紧凑公式气泡，块级 `$$…$$` 原地展开编辑并实时渲染预览；方向键可停在行内公式节点上；输入 `#标签` 按空格或回车自动转为克制的行内标签徽章；收紧 `$…$` 识别边界，避免金额写法误判为公式。
- **纯净源码模式与全局切换开关**：新增简洁的 Markdown 源码编辑器（保留行号、自动软换行与 `Ctrl+F` 查找替换，墨色正文配合淡灰结构标记与代码块着色）；笔记、出题工作室与算法模板说明共用一个持久化「源码 / 富文本」开关；磁盘始终保持标准 `.md` 单一事实源，仅在内容发生实质修改后写回，撤销回原样可还原原字节。
- **`+` 块插入与跟随滚动的浮层菜单**：块编辑模式左侧悬停 `+` 可在下方新建块并直接打开 `/` 命令菜单；`/` 命令菜单、选区格式条与 `@` 关联选择器统一锚定在文档滚动流内，滚动正文时同步跟随不错位，中文标点后可直接触发 `/` 与 `@`。

### 优化与修复

- **底层桌面框架升级与性能提升**：升级原生运行时，Linux 输入响应延迟明显下降，长文档增量编辑与渲染更顺畅，中英文混排软换行正确避开行首标点，并减少闲置内存占用与安装包体积。
- **笔记卡片折叠与跨空间联动统一**：长笔记折叠底部新增平滑渐隐过渡与居中胶囊「展开 / 收起」按钮；算法百科页的笔记入口从文末移至标题下方的顶部联动栏，与技能树节点、算法模板并列展示；技能树节点检查器顶部同步聚合关联知识点快捷入口与笔记入口。
- **快捷键与交互收口**：聚焦编辑器时优先响应 `Ctrl+B`、`Ctrl+I`、`Ctrl+E` 等格式快捷键；移除未再使用的源码行号联动接口与旧版编辑器实现。

## [0.10.0-beta.4] - 2026-12-06

预览版聚焦纯选手高频闭环与数据一致性修复：补齐正式赛一键补题、三人组队 VP 赛中已过展开、VP 后台保活与笔记全屏分栏写作，同时简化首次上手与工作区管理体验。

### 新增

- **正式赛一键补题归组**：基于已同步的 OJ 提交聚合近期存在未过题的正式赛场次，可在「做题 → + 添加」与「提交」工具栏一键导入未过题，生成独立的正式赛补题组，后续同步到 AC 自动核销。
- **三人组队 VP「赛中已过」展开**：未补完的 VP 场次底部新增默认折叠行「赛中已过 N 题」，展开后可直接为赛中已过题写复盘笔记，或改回「待补」加入个人补题队列。
- **笔记置顶、斜杠命令、附件与全屏分栏写作**：支持 `pinned: true` 置顶（卡片菜单切换、左栏快捷筛选）；编辑框接入 `/` 斜杠命令菜单与左下角 `+` 本地图片/附件插入（自动落盘 `notes/assets/`）；新增全屏纯阅读与左右分栏实时预览编辑模式；支持 `Cmd+K` 全局召回笔记、一键「沉淀为算法模板 / 公式卡」并自动回写关联，以及多词 AND 与按关联类型筛选。
- **算法模板与打包器双向联动**：算法模板详情页与编辑工作室接入关联笔记入口；「复制单文件」提升至详情页头一级按钮；说明页升级为原生 Markdown 与 KaTeX 渲染；打包器持久化 `-I` 目录、上次文件路径与精简选项，并在文件模式下支持一键重新读取并打包。
- **首次上手与工作区管理**：品牌页精简为「快速开始（默认个人空间 `~/XCPC`）」主入口与「选择文件夹」「打开已有」次级入口；支持「关闭工作区」（顶栏下拉菜单、设置与 `Cmd+K`）与「从最近工作区列表移除（保留本地文件）」；刷题训练工作区初始化改为按需惰性创建 `problems/`、`contests/` 与 `templates/`；无工作区时允许只读浏览「信息」。
- **扩展源镜像回退与推荐包一键装配**：官方插件源支持可配置国内镜像与自动回退；在「获取更多」顶部提供选手常用推荐包一键批量装配，将多插件权限声明合并为单次信任确认。

### 优化与修复

- **赛程同步与空态闭环**：恢复「信息 → 赛程」顶部「同步赛程」按钮，首次进入且本地无缓存时静默拉取一次赛程。
- **VP 赛中后台保活与题面直达**：进行中的 VP 切回「做题」或切换其他空间时保持后台计时并在做题顶部显示继续入口；VP 榜单题号列头已关联 OJ 题目时点击可直达外部原题。
- **统计去重与多平台比赛绑定**：训练看板与热力图统计结合 `training/bindings.json` 消除 VP 绑定题与 OJ 同步记录的双倍计数；`oj_source` 插件协议新增可选 `buildContestProblemUrl`（内置升级 Codeforces 与 AtCoder 插件），绑定后提示自动匹配题数并从本地缓存回填题名与原生难度。
- **状态派生边界与防误伤**：二刷或补队友题时，晚于 OJ 最近 AC 的手动「待补 / 尝试中」状态不再被瞬间覆盖，后续同步到更新的 AC 提交时自动核销；题单取消勾选 AC 时恢复原做题队列状态，不再误删；提交流水与题单行对已在队列中的题目显示「已在做题」态。
- **总览联动与粘贴 URL 解析**：总览「下一题」按「进行中 VP → 近期 VP/正式赛待补 → 散题队列 → 技能树推荐」联动；添加题目与自定义题单支持粘贴 URL 实时离线解析预览并自动回填。
- **设置与快捷键收敛**：新建「刷题训练」工作区自动隐藏「出题」侧栏；隐藏出题时收敛 `Cmd+K` 动作、自动折叠快捷键速查中的出题分组，并将「账号 / 扩展 / 外观」前置至「工作区 / 编译器 / 题面版式」之前；优化笔记编辑框顶部留白与检索性能（150ms 防抖 + `NotesIndex` mtime 缓存）。

## [0.10.0-beta.3] - 2026-12-06

预览版完成 Phase 10 的其余三批：VP 与补题统一为「训练 → 做题」，新增 Memos 式「笔记」空间并落盘到工作区 `notes/`。

### 新增

- **训练 → 做题**：训练顶栏改为 `总览 | 做题 | 成长`，做题内分 `补题 | 提交`。补题按来源平级分组（每场 VP、每个题单、「其他」），进行中的 VP 置顶，其余按最近活动排序；VP 组只列未补的题，全部补完后折叠为一行「已补完」，零散题补完后进入底部「最近补完」。行上状态胶囊四态加「移出」，悬停「标为已补」「改链接」；组头 `⋯` 可关联 OJ 比赛、移出剩余未补的题、显示已移出的题并恢复。
- **VP 自动入账与核销**：VP 结束时赛中 AC 的题静默记为已过（VP 题以 `board:<比赛>/<题号>` 稳定标识）；VP 组可关联 CF Gym / QOJ 等比赛，OJ 同步拉到绑定题的 AC 后自动标为已补，绑定存于工作区 `training/bindings.json`。
- **加入做题**：提交 tab 未通过的题、题单与技能树行可一键「加入做题」；手工记录改为「添加题目」（默认待补，可选已过）。提交 tab 新增「只看未通过的题」。
- **笔记空间**：一条笔记一个 `notes/<时间戳>.md`，正文行内 `#标签`，输入 `@` 关联题目、VP、百科词条、技能点或算法模板；顶部输入框 `Ctrl+Enter` 发布，支持公式、粘贴图片与 Vim 模式，卡片原地编辑并自动保存；左栏搜索与标签筛选。frontmatter 只维护 `created` / `updated` / `links`，其他工具写入的字段原样保留。
- **笔记入口**：做题 VP 组头与 VP 复盘页「复盘笔记 N」、做题行的笔记数与悬停「笔记」、百科词条末尾与技能树检查器的「记一笔 / 笔记 N」，均跳到只显示相关笔记的时间流，在此发布的笔记自动挂上该关联。
- **CLI / MCP**：`xcpc notes list|show`；MCP 新增 `list_notes`、`read_note` 与 `write_note`（`--read-only` 下禁用，不提供删除）。`set_training_status` / `log_training_record` 支持 `board:` 题目标识。

### 变更

- 默认侧栏顺序改为「训练 / 笔记 / 信息 / 算法库 / 出题 / 工具 / 设置」；已自定义顺序的用户，「笔记」追加在末尾。
- VP 详情页覆盖在「训练 → 做题」上打开（隐藏训练时仍由看榜承载），看榜的 VP 记录跳到做题中对应场次；VP 复盘的建议补题角标由组内排序取代。
- 提交 tab 与题单 / 技能树原「加入题库」入口改为「加入做题」，匹配到题库题时显示「在出题中打开」。

### 移除

- VP 结束后的「同步到训练」按钮、`xcpc info vp sync-training` 及对应 Core 接口。
- 百科页尾的就地笔记区、VP 复盘页笔记抽屉、MCP `wiki_get_notes` 与命令面板 `note:` 前缀；`wiki_search` 去掉 `include_notes` / `has_personal_note`。
- `info.db` 升至 Schema v11：删除 `wiki_notes` 表与 `vp_sessions` 的 `notes_md`、`oj_bindings_json`、`synced_workspace` 列，原有百科与 VP 笔记不迁移。

## [0.10.0-beta.2] - 2026-12-04

预览版新增预览版更新通道与静默启动检查，并集中修复侧栏收放动效、拖拽排序手感、多页面视觉对齐、信息动态时间与排版以及工具插件 WebView 加载闪黑等问题。

### 新增

- **预览版更新通道**：支持在设置中切换预览版更新通道，并在应用启动时静默检查更新。

### 优化与修复

- **侧栏收放动效**：非浮层侧栏改用原生布局弹簧同步过渡，收起与展开时主区域、居中空态与右上角按钮一起平滑移动，消除首尾跳动。
- **拖拽排序手感**：设置侧栏排序、比赛题序、大纲与样例列表改为实时让位弹簧排序，拖动经过目标行时兄弟行即时平滑让位；修复连续多次拖动后行索引错位与重叠问题。
- **全局视觉对齐与截断修复**：统一各业务空间的搜索框样式、聚焦环与清除按钮；修复比赛详情页侧栏折叠图标被左侧裁切的问题，统一各空间工具栏与分隔线基线，清理外层提示框内嵌截断提示与窄宽挤压。
- **信息动态与官方源**：无发布时间的动态源（如 XCPC.link）不再在每次刷新后显示为「刚刚」，排序稳定保留首次抓取顺序，同时修复未来时间戳展示与中文单换行正文粘连；内置官方动态源切换至主站域名。
- **工具插件防黑屏**：纯 Web 工具（如 CodeSnap、选手名片）在加载时等待内层页面首帧绘制完成后再平滑淡入，消除切换与初次打开时的黑底闪烁。

## [0.10.0-beta.1] - 2026-12-04

预览版开始 Phase 10「训练、做题、笔记与出题职责收敛」的第一批：侧栏顺序与显示交给用户决定，「题库」与「比赛」合并为「出题」，近期赛程移到「信息」，并移除几项低价值或与新分工冲突的功能。

### 新增

- **设置 → 侧栏**：拖动调整一级空间顺序，用开关显示或隐藏；也可右键侧栏图标「在侧栏隐藏」。「工具」与「设置」常驻，至少保留一个空间；`Ctrl+1…N` 按显示顺序分配。偏好跟随用户，不写入工作区。
- **出题空间**：「题库」与「比赛」合并为一级空间「出题」，顶部 `题库 | 比赛` 两个子页，切换时保留筛选、选中与滚动位置。
- **信息 → 赛程**：原「训练 → 比赛日历」移到信息空间；训练总览头部下方新增一行「下一场」，点击打开赛程。

### 变更

- **默认侧栏顺序**改为「训练 / 信息 / 算法库 / 出题 / 工具 / 设置」，训练顶栏收敛为 `总览 | 提交 | 成长`。
- **`workspace.toml` 不再读取 `training` / `snippets` / `info` 开关**，改由「设置 → 侧栏」控制。

### 移除

- 题库中的训练状态（筛选、右键与详情菜单中的标记）。
- 「训练 → 题解」聚合页、`xcpc training editorials` 与 MCP 工具 `list_training_editorials`；出版题解只在「出题 → 题库」管理。
- 手动记录的「同时建题库题」：桌面端「保存并写题解」、`xcpc training log --create-in-library` 与 MCP 参数 `create_in_library`。
- 百科代码块的「存为板子草稿」与 `snippets/drafts/` 扫描，代码块只保留「复制」。

## [0.9.0] - 2026-12-04

正式版完成 Phase 9：新增一级空间「信息」，提供资源导航与动态阅读、按类型与赛季分层浏览的离线榜单与本地 VP、离线算法百科，并完成全局 UI/UX 收敛与「设置 → 扩展」统一插件管理。代码与 `0.9.0-rc.1` 相同；各项改动的明细见 CHANGELOG 中 `0.9.0-beta.0` 至 `0.9.0-rc.1` 的条目。插件 SDK `@xcpc-workstation/plugin-sdk` 同步为 `v0.5.0`。

### 要点

- **信息空间**：「导航 | 动态 | 榜单 | 百科」四段；导航与动态支持原生订阅源、声明式提取描述符与 `info_source` 插件，动态阅读器原生排版公式与代码。
- **离线看榜与本地 VP**：原生解析 RankLand、XCPCIO 与 CLICS 榜单，防剧透比赛页、封榜本地虚拟参赛与赛后复盘，榜表虚拟化连续滚动。
- **离线算法百科**：一键安装知识包或零拷贝直挂本地 OI-wiki / CP-Algorithms 目录，纯 Rust 离线公式排版与中英文全文检索，与技能树、算法模板双向联动。
- **全局 UI/UX 收敛**：一级空间子页面统一为 `SpaceTabs`，空态锚点、侧栏收放与列表细节统一；插件统一在「设置 → 扩展」管理，各空间通过「获取更多」就地安装。

## [0.9.0-rc.1] - 2026-12-04

候选发布版新增内置「XCPC Workstation 官方动态」订阅源，将终榜与本地 VP 榜表改为虚拟化列表连续滚动，并同步更新 README、中英双语文档站与最新界面截图。

### 新增

- **内置官方动态订阅源（`xcpc-official`）**：默认内置于「信息 → 动态」，包含「官方公告」与「更新日志」两个独立频道；静态托管、按需刷新，支持在「信息 → 管理源」中单独停用或在「设置 → 扩展」中关闭。

### 优化与修复

- **榜单连续滚动**：终榜与本地 VP 榜表移除手动分页，改为虚拟化列表连续滚动渲染，保留置顶本队行、奖牌线与窄窗横向滚动时的左侧固定列。
- **文档与截图刷新**：更新中英文 README、双语文档站与「信息 / 扩展 / 工具 / 题库 / 算法库」最新界面截图，并拆分完善「信息」空间各功能分节说明。

## [0.9.0-rc.0] - 2026-12-03

候选发布版完成扩展管理与就地安装收敛：全部插件统一收口至「设置 → 扩展」，「工具」空间只负责运行工具，各空间通过共用的「获取更多」弹窗就地安装对应类型的扩展。

### 变更

- **设置 → 扩展**：全部插件（含 OJ 数据源、信息源、知识库、题面版式与工具）统一在「设置 → 扩展」中管理，提供「全部 / 工具 / 信息源 / 知识库 / OJ / 题面版式 / 其他」分类筛选与行内类型标签，仓库源固定为底部独立分节；OJ 账号与凭据仍只在「设置 → 账号」填写。
- **各空间就地安装**：信息四段空态与管理源弹窗、百科知识库管理、训练「添加 OJ…」、题面版式 / 模板册工作室与工具空间统一通过共用「获取更多」弹窗就地安装对应扩展，安装、信任与目录状态与「设置 → 扩展」实时同步。
- **工具空间瘦身**：「工具」空间不再承载扩展目录与插件管理，仅用于运行已安装的工具插件；未安装工具时显示「获取工具」空态。
- **信息源分段标识（`provides`）**：Core 根据插件清单自动推导信息源插件覆盖的分段（`nav` / `feed` / `board`），由 `xcpc plugin check --json` 输出并写入仓库索引，使信息各段的「获取更多」弹窗仅展示匹配当前分段的插件。

## [0.9.0-beta.4] - 2026-12-03

预览版完成「信息」空间的专项收敛：榜单改为按类型、赛季与省份分层浏览的全宽页面，比赛页不含剧透；动态阅读器改为原生排版，正确显示 KaTeX、MathJax 与知乎文章中的公式；导航表格、百科首页与管理源弹窗同步精修。

### 变更

- **榜单改版**：「榜单」改为全宽的「浏览 → 比赛页 → 终榜 / VP」三层。浏览页按榜单源给出的「类型 → 赛季 / 省份 → 比赛」分层（类型为标签行，赛季或省份为分节，比赛按窗口宽度排 1–3 列并显示短名），不再按标题猜测类别；搜索跨所有类型。比赛页只显示不含结果的信息，「开始 VP」与「查看终榜」并列。深层页只保留左上角「←」，并隐藏信息顶栏的源管理按钮；切到其他分段再回来时回到原页面与滚动位置，VP 计时不中断。
- **终榜单元格**：只用文字颜色表示通过 / 未通过 / 封榜待定，一血保留实色底；打星队排名显示 `*`，「仅正式队」默认打开；窄窗横向滚动时「排名 + 队伍」固定在左侧。
- **信息空间精修**：导航表格名称列最多两行、其余列单行截断，时间列改用正文字体等宽数字，外链列保留固定槽位；动态列表只在有发布时间时显示时间，图标改用订阅源自己的图标，未读只用小圆点标示；「管理源」弹窗顶部的类型切换同时筛选下方列表；`Ctrl+K` 的上下文操作按当前分段显示；百科未打开文章时隐藏只与文章相关的按钮；四个分段的空态文案与按钮统一。
- **动态阅读器**：正文改由 Core 渲染、NSH `TextView` 原生排版（公式、嵌套列表、表格、代码高亮与脚注），与百科共用渲染管线；新文章渲染好之前保留上一篇，`j` / `k` 切换不闪白。文章内的图片统一显示为「外部图片未加载」占位卡，可在浏览器中打开。
- **插件契约**：榜单索引条目新增可选的 `group`（至多两级浏览路径）与 `short_title`，移除 `category`；重新拉取索引时，源里已删除且未被 VP 引用的比赛会被清理。CLI `xcpc info board list` 与 MCP `info_list_boards` 的 `category` 过滤改为 `group`。

### 修复

- 动态正文识别 KaTeX、MathML 与知乎（`data-tex` 与公式图片）中的公式，此前显示为等宽原文或乱码字形。
- 动态正文中的嵌套列表不再被拍平；摘要不再丢掉词中的下划线（如 `max_flow`）；正文里的 `vector<int>` 这类尖括号文字不再被当作标签吞掉。
- 兼容 XCPCIO 2026 年起 `team.json` 中以对象数组给出的队员名单，此前这类比赛的终榜无法加载。

## [0.9.0-beta.3] - 2026-12-03

预览版新增无损的 **XCPC 标准包**（`.xcpc.zip`）导出与导入，`xcpc mcp` 内建题面与出题工作流指南，并开始 `v0.9.0` 正式版前的全局界面收敛：统一各空间的子页面切换、空态位置、圆角与侧栏开合手感。

### 新增

- **XCPC 标准包（`.xcpc.zip`）**：无损、只含源文件的题目 / 比赛包，用于跨工作区分享、交接与归档。支持单题、整场比赛（含比赛模板、素材与定稿快照）与批量导出；导入自动识别单题或比赛，拒绝已存在的题目 ID 或比赛 ID，不留半写入状态。新增 `xcpc export xcpc`、`xcpc import xcpc` 与 MCP 工具 `export_xcpc_package`、`import_xcpc_package`；桌面端「导入包」自动识别 XCPC 与 Polygon 包。
- **MCP 内置指南**：`xcpc mcp` 在握手说明中内建题面格式与工具调用顺序约定，并通过 MCP Resources 提供 4 份指南（题面格式、`problem.toml`、出题工作流、组卷与模板），无需另装 Skill。
- **题面误用检查**：`write_problem` 写入题面、元数据或样例时附带轻量 lint 警告（如误用一级标题、样例写进题面）；`init_package` 要求先存在 `problem.toml`。

### 变更

- **子页面切换统一**：信息、算法库、训练的子页面切换统一为同一种下划线标签栏，高度与分割线对齐。
- **空态位置固定**：各空间空态的图标固定在面板同一高度，切换空间或子页时不再上下跳动；说明文字收为一行，按钮统一为一个主按钮加至多一个次按钮。训练引导与提交页空态改用同一锚点。
- **侧栏开合**：收起与展开都在开始时一次提交宽度，只有侧栏滑动，主区与右侧操作按钮全程不动；百科窄窗浮动侧栏同样滑入滑出。窄窗自动收起侧栏时不再播放多余动画。
- **细节统一**：分段控件指示块与外框同心、列表行圆角统一；刷新图标统一；日期、时间与计时改用正文字体等宽数字；比赛列表定稿锁不再溢出；空题库与空比赛页提供「导入」分裂按钮。

## [0.9.0-beta.2] - 2026-12-03

预览版在「信息（Info）」空间新增**离线算法百科**阅读与检索能力，支持通过扩展市场安装声明式知识包插件或直挂本地知识库目录，提供原生数学公式与代码排版、中英文全文检索、个人词条笔记以及算法技能树双向联动。

### 新增

- **离线算法百科（桌面端「信息 → 百科」）**：
  - **两栏原生阅读器**：基于 NSH `TextView` 原生渲染 Markdown、数学公式（KaTeX）、语法高亮代码块、折叠提示块（Admonitions）、联动选项卡与脚注；内置本地配图沙箱与外链图片保护；支持多标签页、窄窗自动折叠目录栏、页内文本查找与自定义字号。
  - **扩展市场与本地知识库接入**：优先支持在「扩展」中一键安装纯声明式 `knowledge_pack` 知识包插件（零 JavaScript、免信任授权，启用即索引、禁用/卸载自动移出且保留个人笔记）；同时支持在「管理知识库」中直挂本地 MkDocs / Zensical / Literate-Nav 知识库目录，或导入离线 `.kpack.tar.zst` 知识包及伴生媒体包（`*-media.kpack.tar.zst`）。
  - **中英文全文检索与命令面板**：内置本地全文搜索与算法别名直达，按文档聚合并优先匹配标题；`Cmd+K` 命令面板支持 `oi:`、`cp:`、`note:`、`skill:` 前缀直达。
  - **个人笔记、算法模板草稿与技能树双向联动**：正文末尾支持自动保存个人词条笔记（基于文档逻辑 ID，上游重命名或重排后笔记不丢失）；代码块支持一键「存为算法模板草稿」并附带来源回链与署名；阅读器与算法技能树支持双向跳转、声明式 `skill_map_file` 映射以及手工关联/取消关联词条。
- **插件协议、CLI 与只读 MCP 扩展**：
  - 新增纯声明式 `knowledge_pack` 插件能力（`[[knowledge_packs]]`）、`xcpc plugin init --kind knowledge-pack` 脚手架与 `@xcpc-workstation/plugin-sdk` `v0.5.0` 类型定义，校验单包 `64 MiB` 体积上限、`pack.toml` 只读元数据及 CC BY-SA / 非商用知识包的 TASL 四要素署名。
  - 新增 `xcpc info wiki` CLI 子命令族（`mount`、`import-pack`、`list-packs`、`remove`、`sync`、`search`、`toc`、`section`、`pack-build`、`link`、`unlink`，均支持 `--json`），以及 5 个只读 MCP 工具：`wiki_search`、`wiki_get_toc`、`wiki_get_section`、`wiki_get_notes`、`wiki_resolve_skill`。

## [0.9.0-beta.1] - 2026-12-03

预览版在「信息（Info）」空间新增**离线看榜与本地模拟赛（VP）**能力，支持多种开放榜单协议、防剧透实时封榜与赛后复盘联动，并修复了大规模算法模板库下的列表与团队参考手册（TRD）加载卡顿问题。

### 新增

- **离线看榜与本地模拟赛（桌面端「信息 → 榜单」）**：
  - **统一赛站选择器**：支持按年份分组与吸顶标题浏览、热身赛自动折叠、按分类与「我的 VP」筛选及即时搜索；详情区可直接发起本地 VP（支持行内配置队伍名、赛制与封榜选项）、查看终榜或回看历史 VP 记录。
  - **多协议原生解析与本地缓存**：原生支持 RankLand（`.srk.json`）、XCPCIO 静态榜单与 CLICS Contest API（DOMjudge `/api/v4` 及本地 Contest Package），支持在「管理源 → 榜单」中导入本地榜单文件与管理远程榜单源，赛站数据压缩缓存于本地并支持一键清理。
  - **防剧透本地 VP 专注态**：内置实时榜单重算引擎，支持跟随原比赛 / ICPC / CCPC 2026 赛制、可选 1 小时封榜与封榜进度条、暂停与 `-5m / +5m` 时间调节；置顶本队行支持格子浮层与快捷键（字母题号 / `Enter` / `W`）一键记录 `+AC` / `+WA`、修改时间或删除提交。
  - **赛后揭榜与复盘**：支持时间线抽屉、`1× / 2× / 5× / 10×` 倍速回放、建议补题顺序标注与自动保存的复盘笔记，并可一键同步至当前工作区训练日志（`training/logs.jsonl`）。
  - **共享榜表**：终榜、VP 专注态与赛后复盘共用统一榜表，展示单列排名（总榜 / 正式 / 校排切换）、非正式队标识与奖牌线。
- **插件协议、CLI 与只读 MCP 扩展**：
  - `info_source` 插件新增 `[[board_sources]]` 能力声明与 `fetchBoardIndex` / `fetchBoardContest` 宿主接口，同步更新 `@xcpc-workstation/plugin-sdk` 类型定义、Schema 与中英双语文档站。
  - 新增 `xcpc info board` 与 `xcpc info vp` CLI 子命令（支持 `--json`），以及 3 个只读 MCP 工具：`info_list_boards`、`info_get_board_summary`、`info_list_vp_sessions`。

### 修复与性能

- **大规模算法模板库加载性能（#5）**：消除 `snippet list` 与 `trd show` 在构建依赖图及派生验证状态时的重复目录扫描与 $O(N^2)$ 计算，改为单次扫描复用内存索引与哈希结果，解决百余个算法模板场景下桌面端与 CLI 卡顿的问题。
- **本地 VP 计时器**：修复编辑或删除提交记录后 VP 时钟发生回跳的问题。

## [0.9.0-beta.0] - 2026-12-02

预览版上线全新一级空间「信息（Info）」，提供本地缓存的资源导航、赛程/群组目录与零打扰动态阅读器，并扩展 `info_source` 插件能力与对应 CLI / 只读 MCP 接口。

### 新增

- **全新「信息」一级空间（桌面端）**：
  - 左侧导航栏在「训练」与「工具」之间新增「信息」槽位（`Cmd+5`，可在 `workspace.toml` 中通过 `info = false` 隐藏并顺延后续快捷键），左侧导航不显示未读红点或数字角标。
  - **导航视图（默认进入）**：左侧按来源分组展示分类栏，右侧单分类呈现；支持网格与紧凑表格（`layout = "table"`）两种布局，表格支持自定义列标题、自动隐藏空列、`tabular-nums` 一键复制胶囊与行内展开详情；支持站点本地 favicon 自动缓存、高频置顶、即时搜索与个人自定义条目（支持网址与/或可复制内容，详细说明支持多行输入）。
  - **动态视图**：共享列表-详情纯净阅读器，支持中文全文检索、按来源与已读/未读/收藏筛选、`j`/`k`/`m`/`s`/`o`/`r` 键盘导航、代码块复制与数学公式渲染；外链图片降级为可点击占位块且不发起远程图片请求；已收藏条目永不自动淘汰。
  - **统一「管理源」弹窗与内容过滤**：支持添加原生 RSS 2.0 / Atom 1.0 / JSON Feed 1.1、远程或本地导航清单（TOML/JSON）、OPML 2.0 导入导出与插件源启停；为所有动态源提供统一的内联关键词过滤（「排除关键词」与「仅保留关键词」），查询层实时生效且豁免已收藏条目，修改或清空无需重新联网。
- **三层信息源引擎与插件扩展（`xcpc-info`、`xcpc-plugin`）**：
  - 新增 `crates/xcpc-info` 引擎与用户全局 `<dataDir>/info.db`（SQLite + FTS5 + WAL），内置 HTTP 304 条件请求、SHA-256 响应去重、失败指数退避、编码探测与单源失败隔离。
  - 支持标准订阅源 / 导航清单、非图灵完备纯声明式提取描述符（`[[declarative_feeds]]`，免信任授权）与 `info_source` 插件能力（`[[nav_packs]]`、`[[info_feeds]]`、`nav_dynamic`、QuickJS `fetchInfoFeed` / `fetchInfoNav`、`default_exclude_keywords` 初始排除词，以及 `xcpc plugin init --kind info-source` 脚手架）。
- **CLI 与只读 MCP（`xcpc-mcp`）**：
  - 新增 `xcpc info` 子命令族（`sources`、`sync`、`feed`、`nav`、`opml`，均支持 `--json`），包含 `xcpc info sources set-filter` 过滤配置。
  - 新增 4 个只读 MCP 工具：`info_list_sources`、`info_list_items`、`info_get_item`、`info_list_nav`（严格读取本地缓存，兼容 `--read-only`）。
- **文档与交互修复**：
  - 同步更新插件开发文档、设计系统与中英双语产品文档站。
  - 修复多行悬停提示气泡溢出与导航卡片截断文本嵌套提示冲突，修复赛程复制胶囊与来源筛选下拉按钮的固定高度折行裁切问题。

## [0.8.0] - 2026-12-02

正式发布个人训练成长体系、三层题单、多 OJ 原生难度与内置配色预设，同步升级 `@xcpc-workstation/plugin-sdk` 至 `v0.4.0`。

### 核心亮点

- **算法技能树、三层题单与成就系统**：
  - 内置面向算法竞赛的默认知识图谱与自动分层蓝图画布，基于全量历史提交与已验证算法模板推导熟练度，支持跨领域前置跳转、手工标定状态与整域一键标记（仅写入工作区 `training/skill-states.toml`，不修改题目文件）。
  - 引入内置精选题单、声明式插件题单与工作区自定义题单（`training/sheets/*.toml`）三层来源，支持统一熟练度推导与下一步做题推荐；新增声明式成就体系（含阶梯成就、高光成就与隐藏彩蛋）及首次静默初始化。
  - 新增纯声明式 `training_pack` 插件能力（无需 JS 与敏感权限确认），支持自定义技能树预设、叠加扩展与题单包，并同步提供对应 CLI 与 MCP 工具。
- **多 OJ 原生难度体系与插件生态升级**：
  - `oj_source` 插件支持声明各平台原生难度档位、账号段位色标、简称、题面/样例拉取与桌面端 WebView 网页登录代理；洛谷、牛客竞赛与 QOJ 均已作为独立插件收录至默认插件索引，可在「设置 → 账号 / 插件」一键添加。
  - `@xcpc-workstation/plugin-sdk` 升级至 `v0.4.0`，并全面同步中英双语产品与插件开发文档站。
- **训练总览重构与全站体验收敛**：
  - 重构训练总览为「跨平台核心指标 → 成长进度带 → 自适应过去一年热力图 → 平台原生难度分布、近 6 个月滚动中位数/四分位区间趋势与标签表 → 各平台 Rating 曲线」，并统一全站难度分档与 OKLCH 色彩校准。
  - 全站改为无嵌套平铺布局与统一可收起侧栏；主导航「模板」更名为「算法库」，扩展目录收编至「工具」空间，设置页拆分为独立「账号」与「编辑器」页；新建工作区提供「刷题训练 / 出题与排版」快捷分流，出版工作室新增自定义 Checker 自测用例入口与属性抽屉自动让位。
- **9 套内置浅/深双模式配色预设**：
  - 新增 9 套浅/深双模式柔和染底配色预设（全部通过 WCAG AA 对比度校验），在「设置 → 外观」提供 3×3 胶囊选择器并保留 `theme.toml` 单一配置源与手动微调兼容；训练热力图、技能树强调色、满阶成就徽记与插件 WebView 主题变量随当前主题自动联动。
- **稳定性与打包修复**：
  - 过滤无确切时间戳的历史过题回填记录，避免污染趋势图横轴、热力图与时间相关成就；优化档位制趋势图左侧留白与多年跨度坐标轴刻度抽稀。
  - 修复 Linux WebKitGTK 网页登录 TLS 请求失败与深色模式输入控件对比度问题；为 macOS DMG 打包 `hdiutil create` 增加偶发 `Resource busy` 自动重试。

## [0.8.0-rc.3] - 2026-12-02

### 修复

- **macOS 窗口关闭与程序坞恢复（`apps/desktop`）**：
  - 在 macOS 上点击主窗口关闭按钮时先落盘待保存修改并隐藏主窗口至程序坞，而非销毁隐式主窗口。
  - 监听 `Application.on("reopen")`，点击程序坞图标时正确恢复并聚焦主窗口；若退出因未解决保存冲突被取消，同步唤回主窗口以便查看提示。

## [0.8.0-rc.2] - 2026-12-02

### 修复与改进

- **未知时间戳回填记录处理（`xcpc-sync`）**：
  - 对 `submitted_at <= 0` 的 OJ 过题回填记录（如洛谷 `passedProblems`）保留总量与全历史难度/标签分布统计，但不再写入难度趋势、热力图、可用年份与连续打卡集合，避免趋势图从 `1970` 年起拉宽。
  - 成长体系回溯排序将有时间戳的记录置于未知时间戳之前，强时间/提交历史依赖的成就跳过无时间戳回填记录，无确切解锁日期时隐藏日期而非显示 `1970-01-01`。
- **训练图表坐标轴布局（`apps/desktop`）**：
  - 难度趋势图（`DifficultyTrendCard`）针对档位制平台按标签宽度动态预留左侧空间并移除截断，完整显示洛谷等原生档位名。
  - 难度趋势图与 Rating 曲线（`RatingChartCard`）X 轴年份刻度按画布宽度自动抽稀，防止多年跨度下年份标签重叠。

## [0.8.0-rc.1] - 2026-12-01

### 修复与改进

- **Studio 属性抽屉自动让位（`apps/desktop`）**：
  - 在**出题模式**（保持顶部 38px 检查栏通栏，下方对象树与详情区让位）与**题面隐藏预览模式**（含顶部插入工具栏与编辑/样例区）下，展开右侧属性抽屉时单次提交 `332px` 右侧让位，收起时待抽屉滑出结束后单次恢复宽度，避免遮挡批次配置栏与编辑工具按钮且全程零逐帧重排；题面双栏模式维持现状（预览画布已有避让、不挤压编辑器）。
  - 窄窗口下当扣除抽屉后剩余内容区不足 `420px` 时自动降级为浮层覆盖，并同步更新 `docs/design-system.md` 与单元测试。

## [0.8.0-rc.0] - 2026-12-01

Phase 8 首个候选发布版（RC）：新增 **9 套内置浅/深双模式配色预设（Phase 8G）**，采用极克制的微色温外壳、纯中性灰 PDF 预览舞台与低饱和莫兰迪强调色，实现全站品牌色 OKLCH 动态联动与 `theme.toml` 单一配置源保注释原子持久化。

### 新增功能

- **内置配色预设与全站品牌色联动（`xcpc-app`、`apps/desktop`）**：
  - **9 套浅/深双模式莫兰迪配色预设**：内置 `default`（默认）、`sage-green`（鼠尾草绿）、`baby-blue`（晴空蓝）、`lavender-mist`（薰衣草雾）、`mint-breeze`（薄荷微风）、`rose-blush`（玫瑰绯红）、`sage-meadow`（草甸浅绿）、`indigo-dusk`（靛蓝暮色）、`amber-glow`（琥珀暖光）。主工作面板与 PDF 预览舞台保持绝对干净（纯白/纯中性灰），外壳与边框仅带极微弱冷暖倾向，选中态为极淡薄雾微染，全部 18 组浅/深色表固化自动化 WCAG AA 对比度护栏。
  - **`theme.toml` 单一配置源与保注释原子写入**：`xcpc-app` 新增顶层 `preset` 解析、白名单校验与 `set_theme_preset` 保注释原子落盘，无损保留 `[editor]`、`[radius]`、`[colors.*]` 手动微调层与原有注释；桌面端「设置 → 外观」新增 3×3 紧凑色块胶囊网格（双色预览环 + 即时切换 + 自定义覆盖提示），并保留「自定义配色…」高级入口。
  - **全站品牌色 OKLCH 动态派生**：训练热力图 5 阶色板、技能树蓝图强调色、成就满阶 IV 徽记色相与插件 WebView 宿主 `--xcpc-*` CSS 变量均随当前生效主题自动联动。
- **文档同步**：
  - 同步更新 `docs/design-system.md` 与中英双语文档站（`publishing/templates.md`、`reference/workspace-files.md`）中的 `theme.toml` `preset` 配置说明。

## [0.8.0-beta.4] - 2026-12-01

Phase 8 第四个测试版：完成**全站 UI/UX 精致度收敛（Phase 8E-Craft）**与**训练总览重构（Phase 8F-Refine）**，统一全站侧栏、OKLCH 色彩校准与难度分档口径，并全面同步中英双语文档站、README 与最新界面截图。

### 新增功能

- **训练总览重构与全站体验收敛（`xcpc-domain`、`xcpc-sync`、`xcpc-app`、`apps/desktop`）**：
  - **训练总览全景仪表盘**：重构为「头部跨平台三列核心 KPI（固定口径、零值正常显示）→ 三段式平铺成长进度带 → 过去一年自适应热力图（周一为首日、P25/P50/P75 自适应分档、默认显示今日读数）→ 难度与标签（时间窗仅作用于分布柱与标签表、近 6 个月滚动中位数与 P25–P75 趋势、等高内滚标签表）→ OJ 区（有 Rating 平台的指标标签页 + 真实时间横轴与段位刻度 Rating 曲线）」。
  - **统一难度分档与 OKLCH 色彩校准**：新增 `xcpc-domain::RatingBand`（`<1200 / 1200–1599 / 1600–1999 / 2000–2399 / 2400–2799 / 2800+`）统一总览、比赛与提交页分档；OJ 原生颜色改用 OKLCH 感知亮度夹取，文字一律保持中性色、原生色仅用于圆点/刻度等非文字图形。
  - **全站无嵌套平铺与共享基础架构**：取消面板内卡片嵌套与冗余分隔条，主导航「模板」更名「算法库」，扩展目录统一收编至「工具」空间，设置重组为 8 页（拆分独立「账号」与「编辑器」页）；抽出全站统一的完全可收起 `Sidebar` 与二级标签行，命令面板改为标题栏原位展开，新建工作区改为单页紧凑弹窗，启动页新增「最近打开」列表。
  - **各工作区细节打磨**：出版工作室模式改名「编写 / 数据」并合并检查按钮；比赛详情新增整本 PDF 阅读器与迷你难度柱状图；提交页重构为单行等高表格与平台缩写题号列；算法库将校验哈希移入代码区并统一 `StatusMark` 验证状态展示；修复插件 WebView 切换首帧黑屏闪烁。
- **文档站与 README 全面同步**：
  - 中英双语文档站将「成长：技能树、题单与成就」拆分为「训练看板」下的独立章节（`training/progression.md`），同步迁移工作区配置与相关 CLI 文档。
  - 全面更新 `README.md` / `README_EN.md` 至 Phase 8 并统一正式手册术语，重拍并同步 7 组中英双语桌面端界面截图（含全新「成长」技能树截图）。

## [0.8.0-beta.3] - 2026-11-30

Phase 8 第三个测试版：落地**多 OJ 原生难度体系、桌面端 WebView 网页登录代理与题面/样例拉取**，完成**训练成长语义与交互收敛（Phase 8E-UI）**，并将第三方 OJ 数据源插件（洛谷 / 牛客 / QOJ）拆分为独立仓库接入默认插件索引。

### 新增功能

- **多 OJ 原生难度、WebView 网页登录与题面拉取（`xcpc-domain`、`xcpc-plugin`、`xcpc-sync`、`apps/desktop`）**：
  - `oj_source` 插件支持声明原生难度档位与色标（`[difficulty]` / `[rating]`）、`[oj.web_login]` 桌面端 WebView 网页登录代理、`[oj].short_name` 与题面/样例拉取；`[[source]]` 新增原生 `difficulty` 字段，导入外部题面时自动改写相对链接且不再覆写顶层 `rating`。
  - 洛谷（`xcpc-plugin-luogu`）、牛客竞赛（`xcpc-plugin-nowcoder`）、QOJ（`xcpc-plugin-qoj`）拆分为独立仓库并收录至 `xcpc-plugins/registry.toml`，支持在「设置 → 插件 → 添加 OJ…」一键安装。
- **训练成长模型与引导收敛（Phase 8E-UI）**：
  - 统一技能树点亮/熟练口径（推理与自评全局一致），`training/skill-states.toml` 记录 `[marked_at]` 时间戳；新增整域标为熟练（`xcpc training domain-set` 及桌面端域菜单「把本领域标为熟练」）；成长成就 `min_rating` 改按 `effective_priority` 跨平台判定。
  - 桌面端收敛训练总览（合并「难度」卡片、单模式「过去一年」热力图、无数据 KPI 显示 `—`）、单行提交筛选栏（移除手动改权弹窗）、新建工作区双入口（「刷题训练」/「出题与排版」）、共享 OJ 账号绑定卡片与自动同步 Toast（登录失效附「登录」快捷操作）。
  - 同步更新中英双语产品与插件开发文档。

### 修复

- **Linux WebView 网页登录白屏（`flake.nix`、`apps/desktop`）**：
  - 补齐 `glib-networking`（`GIO_EXTRA_MODULES`）修复 WebKitGTK TLS 请求失败，用 `injectJavaScript()` + `window.nsh.postMessage()` 替代 Linux 不支持的 `WebViewRef.evaluate()`，放行 `challenges.cloudflare.com` 并提供加载失败内联重试。
- **窄屏布局与图表细节（`apps/desktop`）**：
  - 修复 960px 窄屏技能树抽屉覆盖缩放栏、Rating 曲线左侧色条溢出，以及 macOS aarch64 更新归档命名对齐 `nsh/updater`。

## [0.8.0-beta.2] - 2026-11-30

Phase 8 第二个测试版：引入**三层题单体系**与**统一 0–100 熟练度模型**，完成「成长」工作区与技能树自动布局打磨（Phase 8C / 8D），新增自定义 Checker 自测用例菜单入口，并全面修复桌面端深色模式与多处交互细节。

### 新增功能

- **三层题单体系与统一 0–100 熟练度模型（Phase 8C）**：
  - 支持内置 SFOI 洛谷精选题单、`training_pack` 插件题单与工作区 `training/sheets/*.toml` 三层来源，配套题单维度成就与题级推荐。
  - 统一 0–100 熟练度计算模型与下游技能反推熟练度（仅用于展示与推荐），同步补齐 CLI / MCP / `@xcpc-workstation/plugin-sdk` 类型定义与中英双语文档。
- **「成长」工作区与技能树自动布局打磨（Phase 8D）**：
  - 技能树移除 `SkillNodeDef.col`，改由 Core 自动推导层级，画布按重心法排布行并为长跨度连线保留专用通道；节点卡片精简为名称与熟练度条，手动状态收进菜单。
  - 统一收敛推荐入口（检查器按域最多 3 题、每域 1 个下一步节点、总览 1 道全局推荐题）；题单支持按算法域分组与标题重复键提示；成就改写为含 `{n}` 目标的达成文案并收敛为单未读红点。
  - 新增结构化 `ConfigFileIssue` 校验：损坏的 `skill-states.toml` 降级为告警提示，其余配置错误展示可恢复错误态。
- **自定义 Checker 自测用例（`xcpc-judge`、`apps/desktop`）**：
  - 评测核心与桌面端构建面板菜单新增自定义 Checker 自测用例创建入口。
- **插件与参考文档**：
  - 中英双语文档站新增按插件类型拆分的开发指南与完整的模板/配置参考文档。

### 修复

- **桌面端深色模式与主题体验（`apps/desktop`）**：
  - 为全部输入控件（`Input`）显式补齐 `text-foreground`，修复深色模式下的文字回退色、浮层悬停态、实心焦点环、插件下拉选择、冷启动主题闪烁与 Linux 窗口控件对比度问题。
- **多视图交互细节**：
  - 优化插件 WebView、开发者诊断窗口、算法模板视图、题面编辑器与构建面板的样式与交互细节。

## [0.8.0-beta.1] - 2026-11-30

Phase 8（个人训练成长系统）首个测试版：推出本地优先的**算法技能树（9 域 109 节点）**、**声明式里程碑成就体系（40 项内置成就、24 个声明式指标原语）**、纯声明式 **`training_pack` 插件能力**，同步升级 `@xcpc-workstation/plugin-sdk` 至 `v0.3.1`。

### 新增功能

- **算法技能树与 5 级熟练度引擎（`xcpc-domain`、`xcpc-sync`）**：
  - 内置 `builtin:xcpc-default` 技能树，覆盖 **9 个算法域、109 个知识点**（入门与基础、基础算法与搜索、数据结构、图论、树论、动态规划、数学、字符串、计算几何），支持跨领域前置依赖、全量历史数据派生、已验证算法模板加权、3 档分级熟练度门槛（入门 / 主力 / 高阶）与 Codeforces 粗标签严格隔离。
  - 手动节点状态覆写原子写入 `training/skill-states.toml`（不修改任何 `problem.toml`），工作区支持通过 `training/progression.toml` 覆写预设、补充标签别名与扩展节点。
- **声明式里程碑成就体系（`xcpc-domain`、`xcpc-sync`）**：
  - 提供 **24 个声明式指标原语**与 **40 项内置成就**（18 项 4 阶梯成就 + 14 项高光成就 + 8 项隐藏彩蛋），覆盖刷题量、难度突破、赛场 Rating 表现、零失误连胜、全领域涉猎、单域精通、月度全勤与算法专题，按时间升序精确回溯解锁日期与触发记录；首次初始化静默写入已读游标，杜绝历史成就弹窗轰炸。
- **桌面端「成长」工作区（`apps/desktop`）**：
  - 训练看板新增「总览」48px 成长摘要条与独立「成长」标签页（支持「技能树 / 成就」分段切换与单槽合并 Toast 解锁提示）。
  - 技能树采用零抖动三栏 Blueprint DAG 画布（188px 9 域导航栏、GPU 合成器平移缩放点阵画布、三次贝塞尔连线、双向悬停高亮、296px 固定检查器与跨领域前置一键跳转）；成就墙采用 42×42px 六边形徽章卡片、4 段阶梯进度条与状态筛选。
- **CLI、MCP 与声明式 `training_pack` 插件（`xcpc-app`、`xcpc-mcp`、`xcpc-plugin`）**：
  - 新增 `xcpc training progression [--preset <id>] [--json]`、`xcpc training skill-set <node_id> <auto|learning|mastered>` 与 `xcpc plugin init <dir> --kind training-pack`；新增 MCP 工具 `get_training_progression`（只读）与 `set_skill_status`（受 `--read-only` 门禁保护）。
  - 新增 `PluginCapability::TrainingPack`，支持纯声明式无 JS 的技能树预设/叠加层与成就包插件，并在 Core 层强制校验路径越界、体积、数量、DAG 环、图标与指标白名单；同步升级 `@xcpc-workstation/plugin-sdk` 至 `v0.3.1` 并更新中英双语文档站。

## [0.7.1] - 2026-11-29

功能增量版：原生支持**函数式交互题（单进程 `grader` 与双进程分离式 `grader + interactor`）**，零新增 `problem.toml` 必填字段，打通本地编译缓存、严格检查、对拍、内存检查、验题人试跑、Hydro / DOMjudge 导出、桌面端出题面板、CLI 与 MCP 全链路。

### 新增功能

- **正交函数式联编与评测管线（`xcpc-judge`、`xcpc-lint`）**：
  - 按目录约定识别 `grader/grader.{cpp,20.cpp,23.cpp,17.cpp}`、`grader/sample_grader.*` 与 `grader/*.{h,hpp}`，与 `interactor.cpp`、`runs`、`[[subtask]]` / `quitp` 完全正交，同时覆盖单进程与双进程函数式交互/通信题。
  - 新增多源文件普通与 ASan/UBSan 联编缓存（仅传入 `-I <problem>/grader` 隔离题目根目录与 `testlib.h`，C++ 标准按 `max(grader_std, solution_std)` 协商，头文件或交互库改动即时失效缓存与 `package_hash`）；存在 `grader/` 时默认跳过 `samples/` 自动纳入。
  - 全链路打通对拍、内存检查与外部验题人代码试跑；`--strict` 新增 `sample_grader_compile` 硬门禁，强制校验 `grader/sample_grader.cpp` 与主标程 `std` 联合编译通过并支持诊断跳转；`xcpc-lint` 补充缺失实现细节/交互说明章节与缺失头文件非阻断提示。
- **生态数据包导出（`xcpc-packages`）**：
  - Hydro ZIP 导出自动写入 `testdata/grader.cpp`、头文件（`user_extra_files`）及选手下载附件 `additional_file/`，并附 `hydro_functional_grader_compile_hint` 提示；DOMjudge ZIP 导出附 `domjudge_functional_grader_unsupported` 结构化提示。
- **CLI、MCP 与桌面端出题界面（`xcpc-app`、`xcpc-mcp`、`apps/desktop`）**：
  - `xcpc package init` 与 MCP `init_package` 新增 `--grader` / `--sample-grader` 脚手架参数，`inspect` / `build` / `stress` 输出补齐 `grader`、`sample_grader`、`grader_headers` 字段；`write_problem` 扩展 `grader/` 安全白名单校验。
  - 桌面端「题型」页新增正交控件「提交方式（完整程序 / 函数实现）」与摘要扩展，启用后侧栏展示「交互库」入口及轻量文件标签页（支持头文件新建/重命名/删除与样例交互库创建/删除），切换回完整程序需二次确认；状态浮层与编译失败诊断支持「前往」直达对应源文件。
  - 同步更新出题 Skill（`skills/xcpc-problem-creator/`）与中英双语文档站。

## [0.7.0] - 2026-11-29

Phase 7（Plugin API v2）正式版：落地**声明式排版模板插件**、**独立题解排版模板与离线内置 Touying 0.8 演示引擎**、统一且受控的**工作区读写能力**与**纯内存 Typst / LaTeX 数学渲染、内存 ZIP 与 SHA-256** 等宿主底层能力，同步发布 `@xcpc-workstation/plugin-sdk` `v0.3.0`。

### 核心亮点

- **声明式排版模板插件与独立题解模板（Phase 7A）**：
  - 支持纯声明式 Typst 模板插件（`capabilities = ["template"]`、`[[templates]]`、`font_dirs`），覆盖题面、题解（`kind = "editorial"`）与团队参考手册（TRD）三类模板；`xcpc-engine` 提供 `/plugins/<plugin-id>/...` 只读沙箱虚拟挂载、零拷贝 `LayeredFontStore` 按需字体加载，并离线内嵌 `@preview/touying:0.8.0` 与 `World::today`。
  - 工作区（`workspace.toml`）与比赛（`contest.toml`）支持独立配置 `editorial-template`，桌面端「设置」与比赛「版式」检查器同步提供模板分组选择、参数编辑、一键「复制到工作区」（Eject）及冻结完整归档（`snapshot/template/` 与 `snapshot/editorial-template/`）。
- **统一工作区读投影与受控领域级写权限（Phase 7B）**：
  - QuickJS 与 WebView 共享 `StorageWorkspaceBridge`，拉齐 8 个只读投影接口且不暴露宿主机绝对路径；新增触发 Core 信任门的 `[permissions].workspace_write = true` 领域级写权限，仅开放 `createProblem`、`updateProblem`、`setSamples` 与 `upsertSnippet`。
- **宿主底层能力与 SDK `v0.3.0`（Phase 7C）**：
  - 提供独立无磁盘纯内存 `renderTypst` / `renderMath`（QuickJS 与 WebView 双向可用）、QuickJS 内存 ZIP 归档（`host.archive.*`）与 `host.crypto.sha256`，以及 WebView `window.xcpc.files.{saveBinary, pickFiles}`；同步升级 `@xcpc-workstation/plugin-sdk` 至 `v0.3.0`。
- **平台稳定性**：
  - 为 macOS 交互评测空闲与墙钟超时增加冷启动余量，消除 CI 偶发超时波动。

## [0.7.0-beta.2] - 2026-11-28

Phase 7 第二个测试版：支持**独立题解排版模板**与**离线内置 Touying 0.8 演示引擎**，配套官方 `editorial-slides` 题解演示模板插件，并补齐 macOS 交互评测冷启动超时余量。

### 新增功能

- **独立题解模板（`TemplateKind::Editorial`）**：
  - 插件模板清单与 `#let schema` 新增 `kind = "editorial"`，工作区（`workspace.toml`）与比赛（`contest.toml`）支持独立配置 `editorial-template`，试题册保持 A4 出版版式的同时题解可独立选用演示文稿等专属模板。
  - 冻结比赛时独立归档题解插件模板及配套资源/字体至 `snapshot/editorial-template/`，确保离线完全可复现。
  - 桌面端「设置」与比赛「版式」检查器新增独立的题解模板选择、参数编辑与「复制到工作区」能力；CLI 与 MCP 同步支持 `editorial_template`。
- **离线内置 Touying 0.8 与 `World::today`**：
  - `xcpc-engine` 离线内嵌 `@preview/touying:0.8.0`（含 `uniwarn:0.1.1`、`meander:0.4.4`），支持断网环境零延迟编译题解演示文稿。
  - 实现 `World::today`（含纯内存片段世界），修复模板内 `datetime.today()` 编译报错。

### 修复

- **评测器（macOS）**：为交互评测空闲与墙钟超时增加 macOS 冷启动余量，消除 CI 偶发超时波动。

## [0.7.0-beta.1] - 2026-11-28

Phase 7（Plugin API v2）首个测试版：推出**声明式排版模板插件**、统一且受控的**工作区读写能力**与**纯内存 Typst / LaTeX 数学渲染、内存 ZIP 与 SHA-256** 等宿主底层扩展，同步升级 `@xcpc-workstation/plugin-sdk` 至 `v0.3.0`。

### 新增功能

- **排版模板插件（Phase 7A）**：
  - 支持纯声明式 Typst 模板插件（`capabilities = ["template"]`、`[[templates]]`、`font_dirs`），复用标准 `#let render(doc)` 与 `#let schema` 契约，纯模板插件免 `index.js` 且免敏感权限信任弹窗，同时支持题面与团队参考手册（TRD）模板。
  - `xcpc-engine` 新增 `/plugins/<plugin-id>/...` 只读沙箱虚拟挂载与零拷贝 `LayeredFontStore` 按需字体加载（单字体上限 25 MiB、解压总包上限 64 MiB）。
  - 支持 `plugin:<plugin-id>/<template-id>` 活引用、桌面端模板选择器按工作区/插件分组、缺失插件引导（`PLUGIN_TEMPLATE_NOT_FOUND`）、一键「复制到工作区」（Eject）以及冻结比赛/TRD 时将插件模板与配套资源/字体完整归档进 `snapshot/template/`。
  - 新增 CLI `xcpc plugin init --kind template`、`xcpc template eject`、`xcpc template schema plugin:<id>/<tpl>` 及 `xcpc build|render --template` 覆盖参数。
- **统一工作区读投影与受控领域级写权限（Phase 7B）**：
  - QuickJS 与 WebView 共享同一套 `StorageWorkspaceBridge`，拉齐 8 个只读投影接口（`listProblems` / `getProblem` / `listContests` / `getContest` / `listSnippets` / `getSnippet` / `listTrds` / `getTrd`），绝不暴露宿主机绝对路径。
  - 新增触发 Core 信任门的 `[permissions].workspace_write = true` 领域级写权限，仅开放 `createProblem`、`updateProblem`、`setSamples` 与 `upsertSnippet`（严格禁止删除题目/模板与比赛解冻，遵守 `--read-only`、`toml_edit` 保留未知字段、单题 ≤ 64 样例与单文件 ≤ 2 MiB 限制）；权限升级自动重置 `pending_trust = true`，桌面端信任弹窗清晰警示写权限边界。
- **宿主底层能力与 SDK `v0.3.0`（Phase 7C）**：
  - 新增独立无磁盘纯内存 `xcpc-engine` + MiTeX 驱动的 `renderTypst` / `renderMath`（QuickJS 与 WebView 双向可用，64 KiB 源码上限、2000ms 超时、4096×4096 像素上限，支持 `svg`/`png` 与 `light`/`dark`）。
  - QuickJS 新增内存 ZIP 归档（`host.archive.{listZip, readZip, createZip}`，防 Zip Slip、拒绝软链、20 MiB 输入 / 50 MiB 解压 / 1000 条目防炸弹护栏）与 `host.crypto.sha256`。
  - WebView 新增 `window.xcpc.files.saveBinary`（≤ 50 MiB，原子写入）与 `window.xcpc.files.pickFiles`（默认单文件 10 MiB / 总计 30 MiB），继续封闭剪贴板读取与 `openExternal`。
  - 升级 `@xcpc-workstation/plugin-sdk` 至 `v0.3.0`，同步更新 `host.d.ts`、`ui.d.ts`、`manifest.schema.json`、内部开发指南与中英双语文档站。

## [0.6.0] - 2026-11-28

Phase 6 正式版：升级至 **NSH 0.7.1** 与多窗口 **`nsh-o11y` 开发者诊断面板**，完成桌面端设计系统、排版字体、状态完备性与物理弹簧动效的体系化打磨，并补齐 **Linux / Windows / macOS（Apple Silicon）** 三平台完整体验、极致内存优化与中英双语文档站。

### 核心亮点

- **框架升级与独立诊断窗口（Phase 6A–6C）**：
  - 升级宿主至 NSH 0.7.1，接入 `nsh-icon` / `nsh-icon-lucide` / `nsh-o11y` 与原生 `quitRequest` 未保存退出保护；下沉 `crates/xcpc-app` 解耦 Core 与桌面端外壳。
  - 新增 `Ctrl+Shift+D` 独立多窗口开发者诊断面板（实时帧率/排版/IPC 曲线、跨线程 Span 瀑布图与基线对比、结构化日志与 Perfetto JSON 导出），常态零 `rAF` 零落盘。
- **设计系统、排版与物理弹簧动效（Phase 6D–6G）**：
  - 建立集中式设计 Token 与静态护栏门禁，内嵌 Inter 与 JetBrains Mono 字体并在挂载前注册，补齐三档空态/加载/错误态与焦点环，并落地三档弹簧 + `prefers-reduced-motion` 降级动效体系。
- **跨平台完整体验与极致内存优化**：
  - **Windows**：统一剥离 `\\?\` 路径前缀、静默无弹窗评测与 Job Object 真实峰值内存/MLE 判定、原生双格式（`CF_DIB` + `PNG`）图片剪贴板、WebView2 插件桥接与字体样式统一，并通过定向 CJK 字体加载与分级缓存回收将常规常驻内存压低 70%–90%。
  - **macOS (`arm64`)**：正式提供 `.dmg` / `.tar.gz`、应用内自动更新与独立 CLI 包，适配 Finder 语言检测、Homebrew GCC 优先发现、沙箱 `ru_maxrss` MLE 判定与中文字体回退链。
- **中英双语文档站与生态**：
  - 上线中英双语产品与开发者文档站（含三平台安装与插件开发指南），插件 SDK 包名统一为 `@xcpc-workstation/plugin-sdk`。

### 变更（自 `0.6.0-beta.3` 起）

- 收口 Phase 6 路线图，将 Vello 预览引擎演进（原 6H）延后至远期，正式排期 Phase 7（插件 API v2）与 Phase 8（极简领域化 Git 与离线盲验流转）。

## [0.6.0-beta.3] - 2026-11-28

macOS（Apple Silicon `arm64`）端正式发布支持与字体回退增强版本：新增 macOS 桌面端 `.dmg` / `.tar.gz` 与独立 CLI 打包、应用内自动更新及 CI 覆盖，并修复 macOS 下的语言检测、Homebrew GCC 发现、沙箱内存限制与中文字体回退问题。

### macOS 平台支持与运行时适配

- **Apple Silicon (`arm64`) 完整构建与分发**：新增 `packaging/macos/build-dmg.sh` 拖拽安装镜像脚本，扩展 `scripts/package.sh --target macos` 与 GitHub Actions `ci.yml` / `release.yml`，同步产出 `.dmg` 安装镜像、`.tar.gz`（接入 `nsh/updater` 自动更新）及独立 `xcpc` CLI 包（`.app/Contents/MacOS/xcpc` 内同时附带 CLI），并预留可选 Apple Developer ID 签名与 `notarytool` 公证钩子。
- **Finder 启动语言检测与字体目录发现**：macOS 从 Finder/Dock 启动缺少 `LANG`/`LC_ALL` 时通过 `defaults read -g AppleLanguages` 读取系统语言；兼容 `.app/Contents/Resources/fonts` 字体目录扫描。
- **Homebrew GCC 优先发现与沙箱适配**：`xcpc-judge` 在 macOS 上自动补充扫描 `/opt/homebrew/bin` 与 `/usr/local/bin` 下的版本化 `g++-*`（按主版本号降序）并优先于 Apple Clang 选用，以完整支持 `<bits/stdc++.h>`；评测运行器在 macOS 上跳过与 `dyld` 共享缓存冲突的 `RLIMIT_AS`，由 `ru_maxrss` 精确判定 MLE。
- **工作区路径去重**：规范化历史工作区记录中的符号链接路径，避免 macOS `/var` 与 `/private/var` 映射导致最近工作区重复。

### 排版引擎与跨平台字体修复

- **macOS 中文字体回退链补全**：为 `cjk-hei`、`cjk-kai`、`cjk-fangsong` 补充 `Hiragino Sans GB`、`Heiti SC`、`STHeiti`、`Songti SC` 与 `STSong` 回退项，消除未安装按需下载字体时的 `unknown font family` 警告。
- **Latin Modern 10pt 字族名自适应与缓存刷新**：`/xcpc/fonts.typ` 按实际加载字库动态解析 Latin Modern 2.004 与 2.006 的 10pt 字族名；刷新 CI/Release 字体缓存并移除字族名不匹配的备用镜像。

### 文档与生态

- **中英双语文档站与 macOS 安装指南**：新增英文文档站与语言切换入口，同步更新双语安装文档中的 macOS `.dmg`/`.tar.gz`、Gatekeeper `xattr -cr`、CLI 软链与 `brew install gcc` 说明；将插件 SDK 包名统一为 `@xcpc-workstation/plugin-sdk`。

## [0.6.0-beta.2] - 2026-11-27

Windows 平台体验深度修复与极致内存优化版本：解决 Windows 路径前缀越界、出题包评测终端弹窗与校验失败、WebView2 插件桥接与图片剪贴板失效、分段控件与诊断标题栏对齐问题，并将桌面端常规常驻内存压低 70%–90%。

### Windows 平台与出题评测修复

- **统一路径规范化**：新增 `xcpc_storage::canonicalize_clean` 剥离 Windows `\\?\` verbatim 前缀，彻底修复打开/保存出题包文件（如 `validator.cpp`）、文件监听、插件打包与历史工作区记录中的 `path_escape` 误报与重复路径。
- **零弹窗静默评测与真实内存限制**：Windows 编译器与评测子进程统一附加 `CREATE_NO_WINDOW`，彻底消除检查题目包与 CLI 运行时的控制台弹窗；为 `testlib.h` 启用 `-DFOR_LINUX` 并自动规范化 Windows CRT `\r\n` 输出；将输出临时文件改为 `TempPath` 消除校验器文件共享冲突 `PE`；通过 Job Object + `K32GetProcessMemoryInfo` 补齐真实峰值内存统计与 MLE 判定。
- **原生双格式图片剪贴板**：新增 Windows 原生 `CF_DIB` + `"PNG"` 双格式原子剪贴板写入（透明通道在 `CF_DIB` 自动白底合成，同时保留无损透明 `"PNG"`），修复 CodeSnap / 图论画板在微信、QQ、画图、Word 等应用粘贴无效果的问题。

### 插件宿主与界面一致性

- **WebView2 插件桥接修复**：放行 WebView2 加载 `<WebView html>` 使用的 `data:text/html` URL（继续由外层 CSP、`sandbox="allow-scripts"` 与每挂载 128-bit token 隔离），修复图论与几何画板空白与插件 RPC 断链。
- **插件信任确认闭环**：新增独立 `PluginTrustModal` 并在仓库浏览器中正确分层，需要网络权限的插件（如选手名片）安装后即时弹出权限确认并展示「待确认信任」入口。
- **WebView 插件视觉统一**：向插件 iframe 懒加载注入宿主内嵌的 `Inter` 与 `JetBrains Mono` WOFF2 `@font-face` 与低优先级原生基础样式（6px 细滚动条、自定义 `<select>` 箭头、按钮防换行）；移除纯 Web 插件上方冗余 52pt 顶栏并支持折叠左侧工具栏。
- **控件与诊断标题栏对齐**：修复 `Segmented` 分段控件（「题面 / 出题」「信息 / 版式」等）垂直居中；绕开 NSH 副窗口右安全区偏差并将诊断窗口标签页移至左侧，高 DPI 下默认窗口与最大化均零重叠。

### 性能与极致内存优化

- **定向 Windows CJK 字体加载 + 跨实例共享**：`compiler.engine` 与 `math_engine` 共享 `Arc<FontStore>` 与 `Arc<LazyHash<Library>>`；内嵌 24 字体改为按需解码；Windows 独立版启动时仅定向扫描 4 个必需 CJK 字体（不再全扫 544 个系统字体），自定义模板引用其他系统字体时自动兜底回退。
- **缓存预算与离场回收**：像素缓存预算收紧至 48 MiB，Typst `comemo` 驱逐收紧至 2 轮并在切题时立即释放旧目标缓存；非 Studio 空闲、离开 Studio、离开「工具」空间（15 秒自动卸载空闲 WebView2）与关闭诊断窗口时分级回收缓存与堆内存，桌面端常驻内存从 ~1,260 MB 降至 ~76–162 MB，诊断窗口保持 11ms / 0 掉帧。

## [0.6.0-beta.1] - 2026-11-26

Phase 6（6A–6G）首个预览版：升级宿主框架至 **NSH 0.7.1**，解耦 `xcpc-app` Core 层，推出独立多窗口 **`nsh-o11y` 开发者诊断面板**，并完成桌面端全套**设计系统、排版字体、状态完备性与物理弹簧动效**的体系化焕新。

### 架构与底座（Phase 6A–6C）

- **NSH 0.7.1 与 `nshm` 生态模块**：升级至 NSH 0.7.1，接入 `nsh-icon` / `nsh-icon-lucide` / `nsh-o11y`，移除 Linux GStreamer 冗余依赖与多项自造轮子（手维护 SVG、Vim 桥接、手写折线图、手写更新弹窗等），接入原生 `quitRequest` 未保存退出保护。
- **Core 解耦与构建加速（`xcpc-app`）**：将与 GUI 无关的业务编排与单元测试下沉至 `crates/xcpc-app`，斩断 `xcpc-storage → xcpc-engine` 依赖倒挂；接入 `sccache` 与 `thin` LTO。
- **独立多窗口 `nsh-o11y` 开发者诊断面板**：支持通过 `Ctrl+Shift+D` / `Ctrl+K` 独立唤起，提供实时帧率/排版/IPC 指标曲线、跨线程 Span 瀑布图与基线对比、结构化日志与 Perfetto JSON 导出；常态下零 `rAF` / 零落盘，主窗口保持零技术噪音。
- **全链路性能与平台修复**：消除重复编译、异步化训练/工具链面板加载、修复 `TrainingView` 异步刷新循环与偏好设置字段覆盖问题、修复 Windows MinGW `\\?\` 路径前缀问题。

### 设计系统与交互焕新（Phase 6D–6G）

- **集中式设计 Token 与双层悬浮面板（Phase 6D）**：落地 `apps/desktop/src/ui/tokens/` 统一色彩、圆角、间距与图标尺度（含静态门禁 `static_ui_design_token_guardrail`），重构内嵌双层悬浮圆角面板、原型化页面顶栏，精细打磨题库、比赛、出版工作室与训练看板（统一总览 KPI 带、滚动 12 月热力图）。
- **字体排版收敛（Phase 6E）**：内嵌 Inter 与 JetBrains Mono WOFF2 字体（挂载前注册），统一 `TYPE` 字阶与字距追踪，将等宽字体收敛至代码、路径/命令与日志，并在「关于」中展示字体许可声明。
- **状态完备性与可访问性（Phase 6F）**：补齐三档空态 / 加载态 / 错误态与筛选空态、`TruncText` 截断悬浮提示、窗口失活时 Tab 指示条柔化，以及覆盖全部可交互控件的 `FOCUS_RING` 焦点环。
- **物理弹簧动效体系（Phase 6G）**：在 `tokens/motion.ts` 集中管理三档 `SPRING` + 两档 `DURATION` 与三档 `prefers-reduced-motion` 降级策略（含静态门禁 `static_ui_motion_guardrail` 与调试期 `XCPC_MOTION_SLOW` 慢放开关）；实现对称可打断的 Studio 进出动画、锚点起源弹出层缩放与快速淡出、保留释放初速度的拖拽排序弹簧落位，以及基于 `ViewRef.animateLayout` 的局部折叠与列表增删平滑过渡。

### 文档

- 刷新全部 12 张中英文双语 README 界面截图（新增活体板子书 `trd.png` / `trd-en.png`），同步更新 `docs/design-system.md` 与路线图。

## [0.5.0] - 2026-11-26

Phase 5 正式版：完整交付**活体板子书（Living TRD）与可验证算法模板库**，并完成全栈性能优化与 IPC 追踪回归门禁。

### 核心亮点

- **活体板子书（Living TRD）与可验证算法模板库（`snippets/` 与 `trds/`）**：
  - 同源管理代码、数学说明与验板脚本，支持 `#include "xcpc/<slug>.hpp"` 依赖 DAG、单文件 C++ 展开器（`xcpc snippet bundle`）、KACTL++ 逐行累积短哈希，以及自测 / 工作区题库 / Library Checker 三源自动验板。
  - 提供 `trd-compact`（A4 横向三栏紧凑风）与 `trd-book`（A4 纵向单栏书册风）声明式 Typst 模板、可逆定稿归档、桌面端「模板」空间（算法库 + 板子书 + SnippetStudio / TrdStudio），以及全套 CLI / MCP 工具与 `xcpc-trd-curator` Skill。
- **全栈性能优化与回归门禁**：
  - 消除桌面端主线程同步阻塞与隐藏空间响应式雪崩，引入模板 schema 缓存、流式数据包哈希、`Workspace::resolve` 轻量校验与 SQLite 表达式索引，补齐前端/Rust IPC 性能追踪与自动化性能门禁。

### 修复（自 `0.5.0-beta.2` 起）

- 修复 `xcpc-mcp` 中 `LintOptions` 初始化字段与 Rust clippy `as_chunks` 警告。

## [0.5.0-beta.2] - 2026-11-26

全栈性能优化版本：彻底修复切换版式选项（如题目类型）及日常操作出现 6–11 秒主线程卡死的问题，并补齐 IPC 性能追踪与自动化性能回归门禁。

### 性能优化

- **消除 UI 主线程同步阻塞（`apps/desktop`）**：
  - `State::info()` 改为直接读取内存索引 `WorkspaceIndex`，不再在每次刷新时全盘重读工作区所有题目与比赛。
  - `inspect_package` 与 `export_status` 迁移至后台线程异步执行（带目标与序号防竞态保护），题库菜单改用 O(1) `has_package` 查询；`search_problems` 与 `contest_detail` 不再持 `core` 锁或在 UI 线程逐题全量 SHA-256 哈希 `tests/`。
  - 为题面模板、板子书（TRD）模板与比赛/板子书专属模板增加基于 `(len, mtime)` 指纹的 schema 缓存，修改题目属性时不再重复编译所有 Typst 模板。
  - 后台工作区重扫与批量构建索引刷新移出 `core` 锁，消除偶发 UI 停顿；补齐题目包变更后的内存索引刷新。
- **消除隐藏视图响应式雪崩与命令面板卡顿（`apps/desktop/src/ui`）**：
  - 新增 `activeRevision(active)`，未激活的隐藏空间不再随全局 `revision()` 同步重算或触发隐藏预览编译。
  - `CommandPalette` 缓存模板/板子书列表与插件命令并提供 O(1) 查找，消除逐键与逐行同步 IPC。
- **核心 I/O、哈希与数据库查询优化（`crates/*`）**：
  - `Workspace::resolve()` 改为逐段 `symlink_metadata` 校验，仅在遇到符号链接时才回退 `canonicalize()`，大幅降低 Windows / 同步盘环境下的磁盘系统调用开销。
  - `compute_package_hash` 与 `check_dirty_inputs` 改为 64KB 流式读取并引入有界 `(path, len, mtime)` stat 缓存；实时预览跳过无用的数据包全量哈希（`xcpc check` 与定稿检查保持不变）。
  - `xcpc-sync` 为 `(LOWER(platform), LOWER(problem_key))` 新增表达式索引，避免 SQLite 全表扫描；优化训练日志派生为 $O(L + P)$；为 `mitex::convert_math`、引擎 `canonical_root` 与反查字形 `Span` 补充缓存。
- **可观测性与回归门禁**：
  - 前端 `preview` 单例接入零开销录制期 `Proxy` 自动追踪全部同步/异步 IPC，Rust 侧补齐核心路径追踪 span，`scripts/trace-analyze.py` 新增未归因卡顿分析。
  - 新增多项确定性 Rust/UI 性能回归测试与静态同步重型 IPC 禁用门禁。

## [0.5.0-beta.1] - 2026-11-26

Phase 5（5A–5C）首个预览版：围绕赛前准备与赛时翻阅，推出**活体板子书（Living TRD）与可验证算法模板库**——代码、数学说明、自动化验板与印刷级 PDF 排版同源联动。

### 新增

- **可验证算法模板库与活体板子书模型（`xcpc-domain` / `xcpc-storage`）**：
  - 开放目录单一事实源：`snippets/<slug>/`（`snippet.toml`、`code.cpp`、`notes.md`、`verify/`）与 `trds/<slug>/`（`trd.toml`、`snapshot/`）；支持模块依赖解析（`#include "xcpc/<slug>.hpp"`）、拓扑排序与循环依赖检测。
  - **KACTL++ 风格逐行累积短哈希**（`code_hash`）：去空白与注释后的 3 位十六进制短哈希（仅标示实质代码变化行与末行终值），赛时手敲代码后可逐段核对零抄错。
  - **本地头文件展开器（Bundler）**：支持将含 `#include "xcpc/<slug>.hpp"` 或本地相对头文件的 C++ 源码按依赖拓扑展开为可直接提交 OJ 的单文件代码，并自动收敛公共 `#include` 与宏；提供 CLI `xcpc snippet bundle` 与桌面端一键展开复制弹窗。
  - **可逆板子书定稿（Finalize / Unfinalize）**：定稿前运行印刷前预检（缺失模板、未通过/过期验板项、超页预算等），错误项阻断定稿，定稿后固化源文件、依赖代码与 PDF 至 `snapshot/` 并进入只读保护。
- **内置模板验板引擎（`xcpc-judge`）**：
  - 原生支持三类验板来源：**自包含测试**（`self`）、**工作区题库对拍/标程适配**（`problem`）与 **Library Checker**（`library-checker`，按需拉取与本地缓存用例，支持自定义镜像与离线降级提示）。
  - 验板结果写入 `.xcpc/verify-cache.json`（不污染工作区内容文件），按源码 + 依赖闭包 + 测试脚本内容哈希自动判定「已通过 / 已过期 / 未通过」。
- **印刷级 TRD Typst 排版模板（`xcpc-engine` / `xcpc-convert`）**：
  - 新增 `trd-compact`（A4 横向三栏 KACTL 紧凑风，极简灰度层次、双位章节号与细横线分隔、行号与短哈希双槽、依赖标题映射）与 `trd-book`（A4 纵向单栏书册风），均遵循开放模板体系与声明式 `#let schema`，单模板预览自动适配单栏视图。
  - 示例工作区内置 6 份经典可验证算法模板与示例板子书（ModInt、NTT、线段树、Dinic、SAM、计算几何），开箱即可体验验板、依赖展开与板子书出版。
- **桌面端「模板」空间（`apps/desktop`）**：
  - 左侧导航新增「模板」空间，内分 **模板库**（搜索、标签/验板状态筛选、依赖/被依赖芯片、单栏实时排版预览、一键验板与展开）与 **板子书**（章节编排、拖拽/排序、印刷前预检、实时多栏预览与定稿归档）。
  - 新增 **SnippetStudio**（代码 / 笔记 / 验板三栏编辑 + `Cmd/Ctrl+I` 可折叠信息抽屉）与 **TrdStudio**（大纲、章节管理、版式参数与定稿弹窗），并支持从题库代码一键「收入模板库」。
- **CLI、MCP 与 AI Skill（`xcpc-mcp` / `skills/xcpc-trd-curator`）**：
  - 新增 `xcpc snippet`（`list` / `new` / `show` / `verify` / `bundle` / `delete`）与 `xcpc trd`（`list` / `new` / `compose` / `build` / `preflight` / `finalize` / `unfinalize`）全套子命令与对应 MCP 工具。
  - 新增面向 AI Agent 的 `xcpc-trd-curator` Skill，用于辅助维护、验板与编排算法模板库和板子书。

## [0.4.0] - 2026-11-26

Phase 4 正式版：在题库、出版与本地 Polygon 之外，完整交付**混合沙箱插件引擎、个人训练看板、纯 Web `<WebView>` 插件生态与插件开发工具链**。

### 核心亮点

- **混合沙箱插件底座与安全模型（`xcpc-plugin`）**：
  - 内嵌 `rquickjs` 沙箱（64 MiB 内存上限、2 秒超时、域名白名单逐跳重定向校验、系统 `keyring` 凭据托管、插件作用域 KV 存储），支持 `oj_source`、`tool`、`commands`、`importer`、`exporter` 与 `credentials` 扩展点；`host.http.fetch` 支持 `responseType: "text" | "base64"` 二进制安全拉取。
  - Core 层强制信任门（`pending_trust`）、来源仓库持久化与 HTTPS/SHA-256/Zip Slip 校验；纯 Web `<WebView>` 沙箱插件界面（`<iframe sandbox="allow-scripts" srcdoc>` + 随机桥接令牌 + 严格 CSP）提供 `window.xcpc` 桥接（`runTool`、`storage`、`workspace`、`toast`、`clipboard.{writeText,writeImage}`、`oj.listAccounts`、`files`、`openTool` 与实时主题变量）。
- **个人训练看板与 OJ 同步（`xcpc-sync`）**：
  - 内置 **Codeforces** 与 **AtCoder** 官方 OJ 插件，全局 `<dataDir>/oj_sync.db` 跨工作区共享，`training/logs.jsonl` 仅记录状态变更（不污染 `problem.toml`）。
  - 「训练」空间四视图（总览、比赛日历、提交、题解）及对应 CLI / MCP 工具（`get_training_dashboard`、`set_training_status`、`ingest_problem`）。
- **纯净「工具」Tab 与插件开发生态（`@xcpc/plugin-sdk`）**：
  - 官方离线工具迁出至独立插件仓库 [`xcpc-plugins`](https://github.com/lihaoze123/xcpc-plugins)，支持一键安装、按插件 ID 粒度免重启热重载与完整 `xcpc plugin` CLI（`init` / `install` / `uninstall` / `trust` / `link` / `check` / `pack` / `test` / `repo`），附 `docs/plugin-development.md` 与 `xcpc-plugin-creator` Skill。

### 修复（自 `0.4.0-beta.4` 起）

- 修复出版工作室右侧属性面板（`Inspector`）在折叠/展开切换时未显式声明纵向布局导致内容横向分栏错位的问题。

## [0.4.0-beta.4] - 2026-11-25

### 新增

- **QuickJS `host.http.fetch` 二进制 Base64 响应**：新增可选 `responseType: "text" | "base64"` 参数与响应字段 `body_base64`（受域名白名单、逐跳重定向校验与 5 MiB 体积上限约束），支持插件在沙箱内安全拉取远程头像等图片资源。
- **WebView 已绑定 OJ 账号只读桥接**：`window.xcpc.oj` 新增 `listAccounts()`，供纯 Web 插件一键读取工作站已绑定的 OJ 账号（平台、Handle 与缓存 Rating/Rank），不暴露凭据与提交记录；同步更新 `@xcpc/plugin-sdk/{host,ui}` 类型定义与 `docs/plugin-development.md`。

## [0.4.0-beta.3] - 2026-11-25

### 新增

- **WebView 插件图片剪贴板桥接**：`window.xcpc.clipboard` 新增 `writeImage(pngBase64)`（同步更新 `@xcpc/plugin-sdk/ui` 类型与 `docs/plugin-development.md`），支持纯 PNG Base64 与 `data:image/...;base64,...` 数据 URL，严格拦截非图片协议且继续禁止读取剪贴板。

### 修复

- 修复在「工具」空间切换两个不同的纯 Web `<WebView>` 插件（如 `CodeSnap`、`图论与几何画板`、`数论与位运算工作台`）时，因缺少按 `plugin_id` 键控重挂载导致 WebView 停留在前一个插件页面的问题。
- 修复 `<PluginWebView>` 内部未直接订阅 `pluginRevisionFor(pluginId)` 导致单个 WebView 插件热重载不触发刷新的问题。

## [0.4.0-beta.2] - 2026-11-25

### 修复

- 恢复 `.cargo/config.toml` 中 `[profile.dev.package."*"]` 的 `opt-level = 2`（保留 `debug = 0`），修复 `nsh dev` 模式下因 `nsh-*`、`taffy`、`ropey`、`rustybuzz`、`pulldown-cmark`、`kurbo` 等依赖退化为无优化构建导致的编辑器输入卡顿与 Typst/CeTZ 预览缓慢问题。

### 文档

- 补齐中英双语 README 的 Phase 4 功能介绍与「训练 / 工具」界面截图，新增完整插件开发指南（`docs/plugin-development.md`）、SDK 文档与防漂移校验脚本（`scripts/check-plugin-docs.py`），以及面向 AI Agent 的插件开发 Skill（`skills/xcpc-plugin-creator/SKILL.md`）。

## [0.4.0-beta.1] - 2026-11-25

Phase 4（4A–4D）首个预览版：在题库、出版与本地 Polygon 之外补齐**混合沙箱插件引擎、个人训练看板、纯净 WebView 插件化工具箱与插件开发生态**。

### 新增

- **混合沙箱插件底座与安全模型**（`xcpc-plugin`）：
  - Rust Core 内嵌 `rquickjs` 沙箱（64 MiB 内存上限、2 秒单次超时、域名白名单逐跳重定向校验、系统 `keyring` 凭据托管、插件作用域 KV 存储），支持 `oj_source`、`tool`、`commands`、`importer`、`exporter` 与 `credentials` 扩展点。
  - **Core 层强制信任门（`pending_trust`）**：声明了外网域名、凭据或 `workspace_read` 权限的外部插件在所有安装路径（目录/ZIP、仓库、CLI、开发链接）安装后默认处于「待信任」并拒绝执行，需经 GUI 确认弹窗或 `xcpc plugin trust <id>` 放行；持久化来源仓库（`source_repo`），跨仓库覆写或权限扩大自动重置信任。
  - **纯 Web `<WebView>` 沙箱插件界面（`ui_entry = "ui.html"`）**：采用宿主受控外层壳 + `<iframe sandbox="allow-scripts" srcdoc>` + 每次挂载随机桥接令牌 + 严格 CSP（`default-src 'none'; connect-src 'none'; form-action 'none'; base-uri 'none'`）+ NSH 原生 `capabilities.webview.hosts = []` 禁导航，通过 `window.xcpc` 提供 `runTool`、`storage`、`workspace`、`toast`、`clipboard.writeText`、`files`、`openTool` 与实时主题 CSS 变量（`--xcpc-*`），彻底隔绝外联泄露与主线程卡顿。
  - 仓库订阅强制 HTTPS（仅豁免本地回环地址），下载校验 SHA-256 与 Zip Slip / 软链越界防护，自动跟随 GitHub Release 302 重定向并逐跳校验 HTTPS。
- **个人训练看板与 OJ 同步**（`xcpc-sync`）：
  - 内置 **Codeforces** 与 **AtCoder**（Algorithm Rating）官方 OJ 插件，全局 `<dataDir>/oj_sync.db` 跨工作区共享，工作区 `training/logs.jsonl` 仅记录状态变更（不污染 `problem.toml`）；支持 `workspace.toml` 配置 `training = false`。
  - 「训练」空间四视图：**总览**（多平台 Rating、双模式年度热力图、段位色带 Rating 曲线、有效难度 P75/P90 突破趋势、难度分桶与高难标签短板）、**比赛日历**、**提交**（按提交/按题去重 + 一键收入题库 + 居中防跳动「手动记一题」弹窗）与**题解**（聚合工作区全部非空 `editorial.md` 与实时排版预览）。
  - 新增 `get_training_dashboard`、`set_training_status`、`ingest_problem` MCP 工具与对应 CLI 命令。
- **纯净「工具」Tab 与独立官方插件仓库（`xcpc-plugins`）**：
  - 主仓库仅内置 2 个核心 OJ 插件（构建零 Node 依赖）；4 个官方离线工具（图论与几何画板、数论与位运算工作台、复杂度与内存估算、字符串算法调试器）迁出至独立官方仓库 [`xcpc-plugins`](https://github.com/lihaoze123/xcpc-plugins)，默认预置订阅并在「工具」空态与仓库浏览器中一键安装。
  - `math-bitwise` 与 `graph-editor` 升级为纯 Web 单文件 `ui.html`（毫秒级位格翻转、原生 60fps Canvas2D、改边表保留既有节点坐标）。
- **Plugin SDK 与开发工具链**（`@xcpc/plugin-sdk` v0.2.0）：
  - 新增 `packages/plugin-sdk`（导出 `/host`、`/ui`、`/vite` 与 `manifest.schema.json`），`@xcpc/plugin-sdk/vite` 支持单文件 IIFE `dist/ui.html` + `dist/index.js` 双入口打包与 QuickJS 禁用 API 编译期护栏。
  - 升级 `xcpc plugin` CLI：`init [--kind tool|oj] [--vite]`、`install <path-or-id>`、`uninstall`、`trust`、`link` / `unlink`、`check`、`pack`、`test` 与 `repo list|add|remove|catalog`；桌面端按插件 ID 粒度监听文件变更实现免重启热重载（兼容 Linux 与 Windows）。

### 变更

- 左侧导航升级为 5 项：`题库`、`比赛`、`训练`、`工具`、`设置`；「设置 → 插件」统一管理 OJ 账号、凭据、插件安装/卸载/恢复内置版本与仓库源。
- `xcpc-engine` 支持 `XCPC_SKIP_EMBED_FONTS=1` 便于独立 CI 构建 CLI；`xcpc-plugins` CI 自动构建并原子发布 `official-latest` Release（含全部插件 zip、`index.json` 与 `xcpc-plugin-sdk.tgz`）。

### 修复

- 修复插件文件监听器误响应 `Access` / `Metadata` 事件导致的自激热重载循环与输入回弹。
- 修复仓库拉取失败时的中文 locale / JSON 解析错误提示与重复渲染，以及无头测试对系统 locale / 全局 `<dataDir>` 的依赖。

## [0.3.0-beta.1] - 2026-11-24

Phase 3「本地 Polygon」首个预览版：在出版工作台之上补齐出题、验题与 OJ 数据包流转，并完成一轮以 release 实测为准的流畅性优化。

### 新增

- **本地题目包与检查引擎**（`xcpc-judge`）：
  - 原生题目包：`solutions/`、`generators/`、`tests/`、`validator.cpp`、`checker.cpp`、`interactor.cpp` 与 `problem.toml` 声明式 `[[test]]`（生成器 + 参数、`repeat`、标签）和 `[solutions.*]`（标程与预期结论）。
  - 一键检查：编译 → 校验器自测 → 生成数据 → 校验 → 标程出答案 → 全解法评测，结论按预期核对（AC / WA / TLE / MLE / RE），附安全边际摘要与单步复现命令；支持逐格流式进度、按测试点 / 解法子集局部运行与严格验收（`--strict`）。
  - 交互题与多轮通信、OI 子任务计分与子任务自测；对拍（`xcpc package stress`）自动保存反例；ASan/UBSan 未定义行为体检（`--sanitize`）。
  - 整场就绪审计（`xcpc contest audit`）与外部验题者提交试跑（`verify-external`，不改动工作区），以及按比赛覆写的时限检查（`--contest`）。
- **Polygon 导入与 OJ 数据包导出**（`xcpc-packages`）：
  - Polygon ZIP 单题与整场导入（`contest.xml` 展开子题并自动归组），题面一次性转为 Markdown，样例、配图、校验器、检查器、生成器与解法全量导入；含 Zip Slip 防护与原子暂存。
  - DOMjudge / Hydro 单题与整场批量导出，严格剔除解法、生成器与题解，并以最新严格检查通过作为导出门禁。
- **桌面端出题工作室**：
  - 「题面 / 出题」并列模式：左侧对象树（解法、生成器、测试数据、校验与评测），右侧测试点 × 解法结果矩阵，可用键盘浏览用例并查看输入、答案与实际输出；支持轻量单文件快编与数据增删。
  - 比赛工作室内就地出题与检查，大纲同步显示每题状态；统一状态标记，出错时原位说明，并提前告知缺少编译器。
- **题库升级**：持久化分组、多选与批量操作（归组、标签、难度、加入比赛、删除、构建、导出），表格重构与 `Ctrl+K` 命令面板配额。
- **CLI 与 MCP**：新增 `xcpc package`（`init` / `inspect` / `build` / `stress` / `verify-external` / `adopt`）、`xcpc import` / `xcpc export`、`xcpc group`、`xcpc search` / `show` 与批量子命令，对应 MCP 工具同步补齐；内建出题工作流 Skill `xcpc-problem-creator`；CLI 输出与检查报告统一中文词表。
- **离线性能 Trace**：「设置 → 关于 → 性能 Trace」或 `XCPC_TRACE=1` 录制 Rust + 界面统一时间轴并导出 Chrome Trace（可拖入 Perfetto），配套 `scripts/trace-analyze.py`、`scripts/nsh-perf.sh` 卡顿归因与 `scripts/perf-gate.sh` 渲染性能门禁。

### 变更

- **流畅性（release 实测，15 题比赛）**：
  - 大纲切题拆成两次提交，点击到高亮 < 1ms；编辑器按文件保留最近 8 个实例，切回已打开的题约 2ms，并保留各自的撤销、光标与滚动。
  - 预览改为视口页优先 + 相邻页后台预热，并在输入期间按节奏合并编译、取消过期结果。
  - 检查结束时结果先上屏，包刷新合批并延后一帧（结果帧 48ms → 16ms）。
- **反馈规范**：后台行为成功静默；用户主动触发的短动作原位瞬态确认，长耗时的检查与导出改为单槽右下角提示。

### 修复

- 单题预览与导出不再出现题号前缀与「题面预览」页眉。
- 修复大数据单行预览、错解校验过滤与 MLE 归类；Linux 上子进程内存按进程隔离计量。
- 按 URL 解析 Polygon 比赛子题；Hydro 导出改为内嵌 PDF 题面。

## [0.2.0] - 2026-11-23

首个正式版本，整合完整 Phase 2（组卷、出版工作室、题库中心、校验与 MCP 工具集）与 Phase 2.5（产品化打磨、开放模板体系、国际化与多人协同工作区）。

### 核心亮点

- **出版工作室与实时排版**：
  - 内嵌 Typst 引擎 + 120Hz HiDPI 零闪白分块渲染、冷启动快照即时恢复与 `Ctrl+点击` 预览定位源码。
  - **题面 / 样例 / 题解**三栏编辑、`/` 斜杠命令菜单、居中素材库 Gallery、```` ```typst ```` 原始块透传、编辑器内悬浮公式预览、专注写作模式与实用子集 Vim 模式。
  - 原生支持 Typst `@preview` / `@local` 外部库生态（内置 CeTZ、Pinit、Mannot、Oxifmt、Tiptoe 离线回退包）与中英双语内置 3 题精品示例工作区（桌面端自动跟随界面语言，CLI 支持 `xcpc init --example --lang en|zh`）。
- **开放模板体系与声明式版式定制**：
  - 去预设特权，所有模板统一为工作区可自由编辑的 `.typ` 文件，预设种子涵盖 `olymp-classic`（XCPC 经典）、`cnoi-classic`（CCF CSP/NOI 风格）与 `minimal`。
  - 单入口 `#let render(doc)` 契约与多语声明式 `#let schema`（9 种参数控件），支持三级版式参数继承、单场比赛专属模板（`contests/<id>/template.typ`）与工作区公共宏 `templates/preamble.typ`。
- **题库中心、活引用组卷与定稿归档**：
  - 开放目录单一事实源（天然适配个人题库与多人 Git 协同出题）、内存索引 + `notify` 热刷新与外部编辑冲突保护。
  - 语义级 `toml_edit` 组卷（保留注释与未知字段）、批量挑题弹窗、复制题目、元数据与版式覆写、可逆比赛归档，以及将源题面、生效模板与 PDF 一并固化的定稿快照（`snapshot/`）。
- **国际化、Agent 原生支持与跨平台分发**：
  - 桌面端全面支持 **简体中文 / English** 自动识别与实时热切换，附中英双语 README；全局用户外观主题定制归口 `<dataDir>/theme.toml`。
  - 提供完整 `xcpc` CLI（`--json`）、stdio MCP 服务（支持 `--read-only`）与 `xcpc-lint` 印刷前预检；支持 Windows x86_64（安装器 / 便携 `.zip`）与 Linux x86_64（`.deb` / Arch `.pkg.tar.zst` / `AppImage` / `.tar.gz`）多平台分发及应用内更新引导。

## [0.2.0-beta.4] - 2026-11-23

### 新增

- **桌面端与声明式模板体系国际化（i18n）**：
  - 桌面端 GUI 全面支持 **简体中文** 与 **English**，启动时自动识别操作系统语言（Linux `LC_ALL`/`LC_MESSAGES`/`LANG`/`LANGUAGE`，Windows `GetUserDefaultLocaleName`），可在 **「设置 → 外观」** 实时热切换并持久化至全局 `prefs.json`，无需重启、零闪白、不丢失编辑器状态。
  - 原生文件/目录选择对话框标题、按钮与过滤器标签随界面语言本地化；`Cmd+K` 命令面板与 `/` 斜杠命令在展示当前界面语言的同时保留中英双语与拼音检索；`/` 斜杠插入片段（提示、交互、表格、子任务表）自动跟随当前题面/比赛的出版语言。
  - 声明式模板 `#let schema` 新增多态 `LocalizedText`（同时兼容单语纯字符串与 BCP 47 多语字典及完整 6 步回退链），`olymp-classic`、`cnoi-classic`、`minimal` 三大预设模板均补齐中英双语参数声明。
- **工作区定位与多人 Git 协同出题**：
  - 明确工作区为自包含开放项目目录（支持个人题库与多人 Git 协同比赛仓库并存），个人偏好/主题与项目内容彻底解耦。
  - 工作区级 `preamble.typ` 从 `.xcpc/preamble.typ` 迁移至 `templates/preamble.typ` 以天然纳入 Git 版本管理，同时将 `preamble` 保留为非可选模板名（`list_templates` 排除、`fork`/`install` 拒绝），文件监听与定稿快照同步适配。
  - 移除工作区级 `.xcpc/theme.toml` 覆写，界面主题定制统一归口至用户全局 `<dataDir>/theme.toml`，保持 `.xcpc/` 100% 本地化。
- **英文版 README 与英文界面截图**：
  - 新增 [`README_EN.md`](./README_EN.md) 及英文版出版工作室与题库中心截图（`docs/images/studio-en.png`、`docs/images/library-en.png`）。

### 修复

- 修复英文界面下题库右侧预览区 `Statement` / `Editorial` 标签页因固定宽度过窄导致文字换行的问题。

## [0.2.0-beta.3] - 2026-11-22

### 新增

- **去预设特权、单入口模板契约与比赛级版式定制**：
  - 模板统一为工作区可自由编辑的 `.typ` 文件，预设种子（`olymp-classic`、`cnoi-classic`、`minimal`）按需落盘，无运行时内置回退特权；缺失模板时明确提示并支持一键安装。
  - 引入单入口 `#let render(doc)` 模板契约与 `/xcpc/defaults.typ` 默认钩子，支持声明式 `#let schema`（新增 `image` 选图导入控件，共 9 种参数类型）及三级版式参数继承（模板默认 → 工作区默认 → 比赛/单题覆写）。
  - 支持单场比赛专属模板（`contests/<id>/template.typ`）：一键「独立为本场模板」自动迁移已有版式参数，编辑时用系统默认关联程序打开并在保存后实时热刷新，定稿快照完整归档模板与图片资产。
  - 桌面端属性面板拆分为「信息 / 版式」双 Tab，「设置 → 排版」支持从预设添加模板、编辑与调整工作区默认版式；CLI 与 MCP 同步新增 `xcpc template add`、`add_template` 等能力。
- **复制题目、比赛批量挑题弹窗与比赛归档**：
  - 支持在题库右键菜单、属性菜单、CLI（`xcpc problem duplicate`）与 MCP（`duplicate_problem`）中原子复制整道题目（含题面、样例、配图与题解，拒绝符号链接逃逸，保留 `problem.toml` 注释与未知字段）。
  - 新增比赛「从题库挑题」批量追加弹窗（支持关键词/标签/难度/来源筛选、跨筛选保留勾选顺序、已加入置灰、26 题上限提示及 `↑`/`↓`/`Enter`/`Space`/`Cmd+Enter` 键盘操作），覆盖比赛空态、详情页、右键菜单与大纲底部 4 处入口。
  - 新增可逆的比赛归档与取消归档（与定稿正交，归档后只读保护）；左侧比赛列表底部常驻可折叠「已归档」区块，CLI（`xcpc contest archive/unarchive`）与 MCP（`archive_contest`/`unarchive_contest`）全面对齐。
- **只读安装发布页引导与更新日志展示**：
  - Linux `.deb` / Arch `.pkg.tar.zst` / `AppImage` 等只读安装检测到新版本后，主按钮显示「前往发布页」并直达对应版本的 GitHub Release 页面，不再误触发 `.tar.gz` 下载。
  - 发布流水线自动从 `CHANGELOG.md` 提取当前版本段落签入 `latest.json` 并同步至 GitHub Release 正文，桌面端「设置 → 关于」支持轻量 Markdown 更新日志滚动展示。

### 改进

- 完成全链路易用性打磨：移除「信息」Tab 残留的旧版限值开关、挑题弹窗固定高度消除搜索跳动、复制新题自动清筛选并滚动定位、只读/已归档比赛在顶栏与样例页均清晰标示原因、模板弹窗就地校验并区分重名冲突错误。

### 修复

- 修复题库长名称归属比赛标签截断后胶囊右侧出现大片留白的问题，并统一加固 `Chip` 与来源标签截断约束。
- 修复比赛编辑页左侧大纲底部统计区（`ContestStats` `compact` 模式）异常空白与多行标签溢出窗口底边的问题。
- 修复 Linux GTK4 运行时隐藏标题栏左上角残留默认 menu 图标的问题。
- 修复 `minimal` 预设模板在仅加载内置/开发字体环境下编译中文与数学公式报错 `no font could be found` 的问题。

## [0.2.0-beta.2] - 2026-11-22

### 新增

- **Typst 外部库生态支持（`@preview` / `@local`）**：
  - 集成 `typst-kit` 标准包解析与自动下载能力，复用系统 Typst 缓存目录，支持 `TYPST_PACKAGE_PATH`、`TYPST_PACKAGE_CACHE_PATH` 与 `XCPC_OFFLINE=1` 离线开关，并进程级缓存不可变 `@preview` 源码保持毫秒级预览。
  - 内嵌 `@preview/cetz:0.5.3`、`@preview/oxifmt:1.0.0`、`@preview/pinit:0.2.2`、`@preview/mannot:0.4.0` 与 `@preview/tiptoe:0.4.0` 离线回退包，开箱离线零延迟编译。
  - 外部包编译诊断自动补全 `@{namespace}/{name}:{version}` 路径并优先沿调用栈回溯至用户源码位置。
- **新建工作区多模板选择**：
  - 桌面端「新建工作区」弹窗支持选择默认模板（`XCPC 经典 olymp-classic` / `OI 风格 cnoi-classic`），并说明支持按比赛切换或自定义 `templates/*.typ`。
- **全新 3 题精品示例工作区**：
  - `crc-check`（循环冗余校验）：模块化 `figures.typ` 编译期执行模 2 除法动态生成传输对比图、异或竖式与彩色长除法竖式，配合 `mannot` 公式下划线注解与 `pinit` 字段标注。
  - `tree-beacon`（树上信标）：CeTZ 有根树矢量图（重链高亮、子树区域与点权标注）+ 题解 Pinit 树形 DP 转移拆解。
  - `typst-showcase`（Typst 排版与绘图能力展示）：一屏呈现 CeTZ 最短路图/凸包坐标系、Pinit 斜率优化公式标注、Typst 脚本编程（杨辉三角与复杂度表）及 `.xcpc/preamble.typ` 自定义宏。
  - 附 `welcome-round`（`olymp-classic`）与 `oi-mock`（`cnoi-classic`）两场比赛，直观演示活引用多模板出版。

### 改进

- **CCF CSP/NOI 风格 `cnoi-classic` 模板大幅升级**：
  - 对齐 CSP-S 2024 官方试题版式，新增纵向转置题目汇总表、提交源程序文件名与编译选项表、注意事项、每页页眉与蓝色总页数页脚、汉字着重号（限定仅试题正文）、`#0000ff` 蓝框带行号样例盒，以及专属「参考题解」封面与目录表。
- **正文表格与代码块排版**：
  - `olymp-classic` 正文 Markdown 表格升级为居中纯正学术三线表；两套模板代码块默认关闭 JetBrains Mono 编程连字以避免与数学符号混淆。
- **Linux 顶栏与文档**：
  - 移除 Linux 打包时的 `--icon` 参数，消除 NSH 隐藏标题栏左上角未对齐小图标（应用图标仍由 `.desktop` 与全套 hicolor 图标提供）。
  - 更新 `README.md` 展示截图（XCPC `olymp-classic` 工作室与 3 题题库中心）并修正快速开始 CLI 示例。

### 修复

- 修复 Arch Linux `.pkg.tar.zst` 包因 CI artifact 丢失可执行权限导致启动报错 `/opt/xcpc-workstation/: 是一个目录` 的问题。
- 修复无方正字体环境下 CI 字体回退测试失败问题。

## [0.2.0-beta.1] - 2026-11-22

首次公开发布（Public Beta），涵盖完整 Phase 2（组卷、出版工作室、题库中心、校验与 MCP 工具集）与 Phase 2.5（产品化打磨、开放定制、实用子集 Vim 与高频写作工具）。

### 新增

- **组卷与冻结（Core / CLI / MCP）**：
  - 基于 `toml_edit` 实现保留注释与未知字段的语义级组卷操作（增删题、排序自动重排 `A–Z`、元数据覆写与还原、`xcpc contest compose|override|freeze|unfreeze`）。
  - 比赛冻结时将源题面与试题册/题解册 PDF 原子写入 `snapshot/` 并转为只读；解冻仅向 GUI/CLI 开放（不向 MCP 开放）并展示题库差异。
  - 新增 `xcpc-lint`（缺失题目/配图/编译错误阻止冻结；版心溢出、样例异常、缺章节/缺题解给出警告）与 `xcpc init [--example]`。
  - 完整 9 个 stdio MCP 工具（搜索、读写题面、组卷、覆写、冻结、编译诊断、页面渲染与 PDF 导出），支持 `--read-only`。
- **题库中心与出版工作室（Desktop）**：
  - 内存索引 + `notify` 文件监听实时联动，支持多维筛选、题解与代码预览、外部编辑无闪白原地刷新与未保存冲突二选一提示。
  - 出版工作室支持自绘顶栏、大纲页码跳转、可调分栏、**题面 / 样例 / 题解**三栏编辑、上下文右侧属性面板、预览 HUD 与 `Ctrl+点击` 预览定位源码。
  - `Cmd+K` 命令面板（Frecency 排序跳转 + 上下文动作）、按 PDF 新鲜度切换的分体导出按钮、冷启动预览快照即时恢复与 120Hz HiDPI 零闪白分块渲染。
- **产品化打磨与写作增强（Phase 2.5A）**：
  - 全新极简品牌 Icon（全尺寸 hicolor PNG/SVG、symbolic SVG、Windows `.ico`）与首启品牌引导页、内置示例工作区（「打开示例」/ `xcpc init --example`）。
  - 温润物理弹簧动效（`Animated.spring`）、分组式设置页（工作区 / 外观 / 快捷键 / 关于）、全局 `Ctrl+/` 快捷键速查与原生 `nsh/updater` 应用内更新。
  - `/` 斜杠命令菜单（公式、表格、图片、代码块及 XCPC 高频块）、居中轻量素材库 Gallery、```` ```typst ```` 原始块透传与专注写作模式。
  - PDF 写入完整元数据、默认导出文件名改为中文/标题名，并集中维护三段式中文错误文案。
- **开放定制、Vim 模式与高频工具（Phase 2.5B）**：
  - 开放定制三件套：`.xcpc/preamble.typ` 自定义 Typst 宏、`templates/*.typ` 自定义模板（附预置 `cnoi-classic` CNOI/OI 风格模板）、全局/工作区 `theme.toml` 外观与字体覆写。
  - 实用子集 Vim 模式（默认关闭，设置页一键开启；支持 `NORMAL / INSERT / VISUAL / V-LINE` 徽标、全角/半角自适应块状光标、`Esc` 与 `Ctrl+[`、常用移动/编辑与 `vi/ci/di/yi` 文本对象）。
  - 编辑器内悬浮迷你公式预览（复用 `xcpc-engine` 渲染，零打扰智能触发）与一键复制「带样例的完整 Markdown」。
- **多平台分发与 CI/CD**：
  - 新增 `packaging/` 打包工程与 GitHub Actions 发布流水线：支持 Windows x86_64（Inno Setup 每用户安装器 + 便携 `.zip`）与 Linux x86_64（`.deb`、Arch `.pkg.tar.zst`、`AppImage`、`.tar.gz`），桌面包均附带 `xcpc` CLI，并自动生成签名 `latest.json` 与 `SHA256SUMS.txt`。

### 变更

- 公开发布产物默认关闭 UPX 压缩，改由各封装格式自身压缩以消除 Windows 杀软误报并降低冷启动开销。
- 编辑器等宽字体栈补全跨平台等宽中文字体回退链（`Noto Sans Mono CJK SC` / `Source Han Sans HW SC` / `Sarasa Mono SC` / `NSimSun`）。

## [0.1.0] - 2026-11-20

### 新增

- **领域模型与存储层**（`xcpc-domain`、`xcpc-storage`）：
  - 定义 `Problem`、`Contest`（活引用与仅元数据覆写）、`Limits`、`SourceRef` 与工作区配置模型。
  - 实现基于 `workspace.toml` 的工作区发现、临时文件 + rename 原子写入、符号链接逃逸检测路径沙箱，以及冻结比赛只读守卫与快照读取。
- **格式转换与出版管线**（`xcpc-convert`）：
  - 基于 `pulldown-cmark`（GFM + Math）与 `mitex` 实现 Markdown + LaTeX 公式到 Typst 的胶水转换，支持按二级标题自动识别章节、从 `samples/` 组装样例表、映射题目 `assets/` 图片，以及中文关系符（`\le`/`\ge` → `⩽`/`⩾`）间距保留。
  - 实现 `publish` 管线与 `SourceMap`，将编译错误和版心溢出警告准确映射回工作区源文件行列。
- **排版引擎与 `olymp-classic` 模板**（`xcpc-engine`）：
  - 实现基于 `typst` + `comemo` 增量编译的原生 `Engine`，提供无 span 页面/区域指纹与分层局部光栅化支持。
  - 实现对齐 `polygon-chinese-template@10f9959` 的 `olymp-classic` 题面册模板（封面、试题列表、限制表、留白页、跨页重复表头超长样例表）及 A4 题解册模板（扉页、可跳转目录、书签、单色语法高亮代码块，中文粗斜体按 ctex founder 映射方正黑体/楷体）。
  - 在 release（及 `bundled-fonts` feature）构建中直接内嵌 Latin Modern 与 JetBrains Mono（24 个 OTF 文件），运行时按 `XCPC_FONT_DIRS` → 可执行文件旁 `fonts/`（未设 `XCPC_FONT_DIRS` 时）→ 内嵌字体 → 系统字体（含中文字体回退链）加载；其中 JetBrains Mono 专用于代码块，正常题面等宽字体保持与基准一致的 `Latin Modern Mono 12`。
- **构建与发布打包**：
  - 在 `.cargo/config.toml` 中集中配置 release 体积优化（`opt-level = "z"`、`lto = "fat"`、`codegen-units = 1`、`strip = true`、`panic = "abort"`）及 Windows 静态 CRT（`+crt-static`）。
  - 在 `flake.nix` 中接入 `cargo-xwin`、`lld`、`llvm`、`upx` 与 `x86_64-pc-windows-msvc` 目标标准库；新增 `scripts/package.sh` 统一打包 Linux/Windows 桌面端与 `xcpc` CLI 并用 UPX 压缩至 `target/dist/`。
- **CLI 与 MCP 服务**（`xcpc-mcp`）：
  - 提供 `xcpc build|check|render|list|fonts` 命令，支持 `--json` 机器可读输出、`--read-only` 与 `--system-fonts`。
  - 提供 `xcpc mcp` stdio JSON-RPC 服务，暴露 `compile_and_diagnose`、`render_page_png` 与 `export_pdf` 工具。
- **Linux 桌面端**（`apps/desktop`）：
  - 基于 NSH 0.6 构建题面/题解双栏编辑与实时预览应用，支持工作区选择器、记住上次打开工作区、比赛内按题号跳转、500ms 原子保存、编辑器诊断标记、PDF 导出、可见页分块光栅化与两阶段 GPU 合成器平滑缩放。
- **回归基准与文档**：
  - 建立 `contest-en`、`contest-zh`、`contest-zh-mixed` 三套 `tectonic` 基准回归用例及 `scripts/olymp-regress.sh` 自动化比对脚本，并补齐 `examples/workspace` 示例工作区与 `docs/` 全套规格文档。
