# 路线图

**原则：出版优先，每个阶段都要先打通一条可用的端到端链路。** 平台只考虑 Linux。

## Phase 0：技术验证（PoC）

1. **初始化 workspace**：Cargo workspace 加 `nsh init --template mixed` 生成的 `apps/desktop`，按 [architecture.md](./architecture.md#3-workspace-划分) 划好 crate 边界。
2. **NSH + Typst Canvas 闭环**：用 Rust 编译一个最小的 `olymp-classic` 页面，通过 `typst-render` 生成 HiDPI 位图，在 `nsh/base` 的 `Canvas` 中流畅缩放和平移；同时验证 `comemo` 增量编译的耗时。
3. **编辑器**：验证 `nsh/base` 的 `Editor`（或 `RichEditor`）在中文 IME、撤销/重做、长文档下的表现。
4. **基准 PDF 流水线**：用 `tectonic` 和固定 commit 的参考模板生成第一批 `tests/fixtures/olymp-ref/`，并跑通 PNG 比对。

**Phase 0 结论**（2026-11-20，Linux，开发构建）：

- 预览性能（后续实测修正了最初「编译约 25ms、光栅化 170–340ms」的结论）：
  - 最初的数字来自**未优化**的 Typst。`nsh` 为桌面宿主另外生成了一个 Cargo workspace（`apps/desktop/.nsh/rust`），根 `Cargo.toml` 里的 profile 对它不生效。现在依赖的 `opt-level = 2` 写在 `.cargo/config.toml`，两边都能读到。
  - 优化后，5 页样例每次编辑的增量编译约 2ms（应用内 4–6ms），单页光栅化（2.5 px/pt）约 2ms，单页 PNG 编码约 15ms。**真正的瓶颈是 PNG 编码和写文件，不是光栅化**。所以不需要「局部重排快路径 + 全局编译慢路径」的双轨方案：完整的增量编译本来就在一帧之内。
  - 页面指纹改为不含 span 的内容哈希（`xcpc-engine` 的 `page_fingerprint`），编辑一处只有所在页需要重新光栅化。
  - 页面以像素缓冲（`ImageSrc::rgba`）交给 Rust 组件 `PageImage` 显示，不再编码 PNG、写文件、再解码；平移和缩放是容器的 `transform`，由 GSK 合成，缩放时先拉伸旧图，再换成新图。应用内改一个字到出图的往返：PNG + `Canvas` 约 60ms，像素缓冲约 14ms；平移时每帧不再有 `Canvas` 的 Cairo 重放（原来每帧 4–7ms）。
  - SVG 和 `Painter` 两条矢量通路在 Linux 上都由 Cairo 在 UI 线程上按显示缩放重放成位图，不随 `transform` 缩放（读 `nsh-platform-linux` 的 `canvas.rs` 得出，未实测），比在后台线程光栅化更差，暂不采用。
  - 只光栅化可见页（前后各多一页）：`Preview.compile` 带上可见范围，范围外的页沿用已有的、倍数最接近的图，没有就先留白。实测（120Hz 屏）平移满帧 120fps，每帧约 2ms；编辑可见页外的内容时不重画任何页。
  - 分块光栅化：倍数不超过 1.5 时每页一张整页图；超过 1.5 时，底下是一张倍数 1.5 的整页图，上面盖 512px 的分块，只画视口内的部分和周围半块（`Compiled::render_region` 把页面帧平移后交给 `typst-render`，和整页光栅化逐像素一致）。分块按「其中绘制内容的指纹」缓存（`Compiled::region_fingerprints`：与分块相交的文字、形状、图片的哈希，包围盒取字形轮廓再放宽）。编辑一处只重画它碰到的分块，有「指纹相同则像素相同」的性质测试。只有需要的分块不在上次请求的范围里时才再请求。缩放时最慢一帧从约 80ms 降到约 21ms。
  - 编辑不再防抖：同一时间只有一个请求，期间的修改合并成下一个。改字到出图约 12ms，原来要先等 120ms 的防抖。
  - 长文档（release，样例的题目重复多遍）：5 页每次编辑增量编译 2ms，17 页 4–5ms，50 页 16–18ms，122 页 45–50ms，大致随页数线性增长（comemo 缓存了每段的排版，但分页和计数器仍要走一遍全文）。50 页以内在一两帧之内；更长的文档靠「同一时间一个请求」合并按键，暂不需要专用线程。编辑单题时预览的是单题，只有几页。
  - 闪烁的原因有两个：每次拿到结果都重建所有页面元素，新图片异步加载的那几帧是白页；换图时旧图先被丢掉。现在页面按序号保持（`<Each key="index">`），`PageImage` 在新图层全部加载完之前保留旧图层。
  - 平移的迟滞感：原来用 `onWheel` 在 JS 里改 `transform`，每次至少晚一帧，也没有惯性。现在竖向交给原生 `<Scroll>`（惯性和位移都在 UI 线程上），缩放改为按倍数布局。NSH 0.6 的 Linux 后端没有实现 `<Scroll>` 的缩放，所以 Ctrl + 滚轮和捏合仍由 JS 处理，横向平移（放大到比面板宽时）也还在 JS 里，没有惯性。
  - 复现：`cargo run --release -p xcpc-engine --example preview_bench`；应用内看日志里的 `[preview]` 行，帧开销用 `NSH_FPS=1`。
- 滚轮平移、Ctrl+滚轮 / 捏合缩放、中文输入法、撤销/重做和长文档均已人工验收通过（缩放采用手势期纯合成器 transform + 结束时单次提交，避免逐帧重排与滚动抖动）。
- 基准管线：3 套用例共 13 页，页数与基准一致，并排图看起来一样（`scripts/olymp-regress.sh`）。

## Phase 1：最短出版链路

- 工作区目录的读写，包括 `problem.toml`（含 `[[source]]`）、`statement.md`、`samples/`、`editorial.md`、`contest.toml`；原子写入、路径沙箱、冻结只读守卫。
- Markdown + Math → Typst（`pulldown-cmark` + `mitex`），包括按二级标题识别章节和生成样例表。
- `olymp-classic` 模板：题面页、封面和试题列表、A4 题解册，并与基准 PDF 做视觉回归。
- 导出单题、整本、题解册三种 PDF。
- 二进制 `xcpc`：`build` / `render` 等子命令（支持 `--json`），MCP 工具 `compile_and_diagnose`、`render_page_png`、`export_pdf`。
- 最小桌面窗口：打开一道题或一场比赛，左边是编辑器，右边是页面预览。

**进度**（2026-11-20）：以上各项都已有可用实现。

- Core：`xcpc-domain`、`xcpc-storage`（路径沙箱含符号链接、原子写入、冻结与只读守卫）、`xcpc-convert`（Markdown 转换和 `publish` 管线，诊断映射回 Markdown 行列，版心溢出检查）。冻结和解冻操作本身属于 Phase 2，这里只实现了守卫和从快照渲染。
- 视觉回归改为从用例的工作区走完整链路（`scripts/fixture-to-workspace.py`），3 套用例页数一致；与 Phase 0 手写 Typst 的输出逐像素相同。修正了中文模式 `⩽` 替换后丢失关系符间距的问题。
- 题解册、留白页、单题没有基准 PDF，只有单元测试和人工看图。
- 桌面端：选择题目或比赛，比赛内按题号切换编辑的文件并跳到对应页，题面 / 题解切换，编辑后 500ms 原子保存，诊断标在编辑器里，导出 PDF 到 `build/`。启动时打开 `XCPC_WORKSPACE` 或启动目录所在的工作区，都没有时显示「打开工作区」，用系统的文件夹选择器（nsh-core 的 `pick_paths`，只开放给 Rust）挑一个文件夹，它或它上方最近的带 `workspace.toml` 的目录就是工作区；顶栏的列表里也能换工作区。打开过的工作区会记在应用数据目录里，下次启动时（没有 `XCPC_WORKSPACE`、启动目录也不在工作区里）直接打开。

**明确推迟**：SQLite FTS5、`notify` 监听、LaTeX 输入、JSON Schema 和工作区 `AGENTS.md` 生成、`search_problems` / `upsert_problem`。

## Phase 2：组卷 + 出版工作室 + 题库中心

**原则：做减法。** 意义不明确的功能直接不做；尚未正式发布，不考虑迁移和兼容。以下是 2026-11-20 讨论确认的范围和顺序。

1. **修复现有桌面端隐患**（先做，后面的功能会放大它们）：
   1. 切题/切题解闪白：`apps/desktop/App.tsx` `choose()` 提前清空 `pages` 和 `zoom`，需改为 SWR 保留旧页直至新首帧到达，并按 `(target, id, book)` 记忆 `{ zoom, scrollY, panX }`。
   2. 滚动/缩放重复读盘与编译：`apps/desktop/src/lib.rs` `State::run` 在仅 `scale`/`view` 变化触发 `due()` 时未复用上次 `Compiled`，需缓存 `Compiled` 直进 `rasterize()`。
   3. 全文档指纹开销：`apps/desktop/src/lib.rs` 每次请求遍历全部页算 `page_fingerprint(i)`（122 页约 3ms），需改为仅对视口附近页按需懒计算。
   4. 像素缓存过小且无任务取消：`apps/desktop/src/lib.rs` `PIXELS` 仅保留最近 2 次结果，翻页或反复缩放易驱逐重画，需升级为字节预算 LRU（64–128MB，优先保 `BASE_SCALE` 整页层）+ `AtomicU64` 代数计数器取消过期瓦片任务。
   5. 缩放提交边角核验：核对 `apps/desktop/App.tsx` `commitZoom()` 在文档末尾附近放大时 `zoom.set` 与 `scrollTo` 是否稳定同帧提交。
2. **组卷与冻结**（Core + CLI + MCP）：
   - TOML 写回一律用 `toml_edit` 局部修改，保留注释、顺序和未知字段。Core 提供语义操作（增删题、移动、设置/删除覆写、比赛元数据、冻结），GUI 只走这些操作。
   - 题号由顺序决定，增删和移动后由 Core 重排为 A、B、C……；超过 26 题报错。
   - 组题统计：每题起止页取真实编译结果；难度分布（按 rating 段位着色的横条，无 rating 记为未定）和标签计数。**不做按条件抽题**，交给 Agent 组合 `search_problems` + `compose_contest`。
   - 冻结、解冻和删题规则见 [product.md](./product.md#3-比赛contest)。
3. **出版工作室**：
   - 自绘顶栏（`TitleBarStyle::Hidden` + `.window_drag(true)`）；大纲（含每题起始页码，`scrollTo({ animated: true })` 跳页）；编辑器与预览之间用 `<ResizablePanelGroup>`，比例记到应用数据目录。
   - 编辑区三个 Tab：**题面 | 样例 | 题解**。样例面板左右两栏编辑 `.in` / `.ans`，增删、拖拽排序（原子批量重命名 `01..NN`），粘贴时清理 BOM 和 `\r`。不做结构化分区编辑。
   - 右侧面板按上下文写入：比赛上下文里改标题、限制、`show-metadata` 一律写成覆写（细竖条标出，可还原，改回题库值时自动删除覆写）；单题上下文里改的是 `problem.toml`。冻结的比赛面板只读，只留解冻入口。
   - 预览 HUD：缩放组、页码组、Preflight 徽章（无问题时不显示）。`Ctrl+点击` 预览跳到源码对应行（只做预览 → 源码这一个方向）。
   - `Cmd+K`：跳转（题目、比赛、本比赛题号，Frecency 排序）和当前上下文可执行的动作（导出、冻结/解冻、新建题目/比赛、加入比赛、切 Tab、切换工作区）。新建题目时生成 `statement.md` 骨架和空 `samples/`。
4. **题库中心与实时联动**：
   - Core 内存索引（启动扫描 + `notify` 增量更新；CLI/MCP 每次启动现扫），结构化过滤 + 规范化子串匹配，`Cmd+K` 用模糊匹配。**不引入 SQLite / FTS5。**
   - 列表（ID、标题、rating、标签、来源、有无题解/代码）、多维筛选、详情（题面与题解预览、`solutions/` 只读查看）、在出版工作室打开、加入比赛。**不显示训练状态**（Phase 4 与同步一起做），不显示「题单」分段。
   - 外部修改只靠 `notify`（不做 IPC）。保存时比对内容哈希，磁盘已变则拒绝写入；编辑器无未保存改动时经 `EditorRef` 原地更新并保留光标和滚动，有未保存改动时显示一条冲突提示，二选一（载入外部版本 / 保留我的版本），不做合并。
   - 导航只有 3 个空间：`Cmd+1` 题库、`Cmd+2` 比赛（只有本地组卷，不显示分段）、`Cmd+3` 设置（工作区、最近打开的工作区、MCP 接入配置片段）。启动时回到上次所在的空间和对象。
5. **`xcpc-lint`、`xcpc init` 与 MCP**：
   - lint 只收会让题册出错的规则。error（阻止冻结）：引用的题目不存在、编译错误、配图不存在。warning：溢出版心、样例不成对或编号不连续、缺输入/输出章节（有交互章节除外）、导出题解册或冻结时有题缺题解。不做风格检查、规则开关和忽略注释。lint 结果并进 `xcpc check` 和 `compile_and_diagnose`，不单设命令和工具。
   - `xcpc init [dir]`：创建 `workspace.toml`、`problems/`、`contests/`、`.gitignore`（`build/`、`.xcpc/`）和一份内嵌的静态 `AGENTS.md`，之后不再覆盖。GUI 打开非工作区目录时可以在此新建。**不做 JSON Schema。**
   - MCP 工具见 [architecture.md](./architecture.md#72-mcp-tools)；CLI 对应 `xcpc search`、`xcpc show`、`xcpc contest compose|override|freeze|unfreeze`。
6. 全面落地 [design-system.md §8](./design-system.md#8-动效与流畅感fluidity) 的零抖动微交互规范。
7. **衔接 Phase 2.5 的 5 项既有控件细节与 3 处接缝**（2026-11-20 确认，避免 `desktop-ui` 返工，细则见 [design-system.md](./design-system.md)）：
   - 导出按钮直接做成按 PDF 新鲜度切换的分体按钮（与当前指纹一致时显示「在文件夹中显示」，过期时显示「导出 PDF」，重启按 `mtime` 恢复；`▾` 菜单固定 3 项；耗时 `> 150ms` 按钮内显示进度）；
   - 窗口创建即设背景色 `bg-background`（防 GTK 白底闪屏）、窗口标题显示当前对象（无工作区显示 `XCPC Workstation`）、记住窗口位置/大小/最大化与分栏比例（多屏断开时主屏居中）；
   - 被动层隐形引导：tooltip（悬停 `600ms`）与 `Cmd+K` 右侧显示快捷键、占位符淡色 `Ctrl K`、空态入口标快捷键；
   - 冻结态在比赛名旁显示锁形图标（锁扣约 `160ms` 合上，解冻反向打开淡出），面板淡为只读语气、只留解冻入口；
   - 新写的 GUI 错误提示按三段式与克制语气编写（规则拒绝用次级色陈述事实 + 入口）。
   - **为 Phase 2.5 预留 3 处接缝**：无工作区时显示的页面做成独立组件；应用数据目录预留快照与窗口状态存放位置；错误展示组件预留「复制详情」。

**不做**：结构化分区编辑、纸张反色、双页对开、HUD 自动淡出、嵌套横向 `<Scroll>` 惯性平移、编辑器 → 预览的行级跟随、按条件抽题、专门的 fork 功能、JSON Schema、SQLite 索引、本地 IPC。

**验收**：release 构建下人工走完以下剧本；Core 语义操作（`toml_edit` 往返保留注释、题号重排、冻结/解冻、冲突检测、lint 规则）有单元测试，9 个 MCP 工具有集成测试，GUI 的 `*.test.tsx` 只覆盖关键状态逻辑。

1. `xcpc init` 新建工作区；GUI 里用 `Cmd+K` 新建 4 道题，写题面、在样例面板加样例并拖拽排序、写题解。
2. 题库中心按标签和 rating 筛选，加入新建的比赛。
3. 出版工作室里拖拽调题序（题号重排）、给 B 题覆写时限再还原、用大纲和 HUD 跳页、`Ctrl+点击` 预览定位源码。
4. Agent 通过 MCP 搜索、`write_problem` 改题面、`compose_contest` 加题；GUI 无闪白、不丢光标地刷新；有未保存输入时出现冲突提示。
5. 删一张配图：HUD 徽章出现，冻结被拒绝；修复后冻结，面板只读，快照和两本 PDF 生成。
6. 改题库里某道题后解冻，差异列表正确。
7. 全程满足 §8 的流畅度铁律。

## Phase 2.5：打磨

2026-11-21 讨论确认，排在 Phase 2 之后、Phase 3 之前，拆分为 **2.5A**（核心产品化、温润动效与写作体验）与 **2.5B**（开放定制、受约束的纸面直接操纵与高频小工具）。界面与品牌规格见 [design-system.md](./design-system.md)，Core 工艺规格见 [architecture.md](./architecture.md)。

### Phase 2.5A（核心产品化 + 温润感）

1. **Icon 最终交付（v3 极简版）与品牌页（1.53s）**：
   - 沿用 `/tmp/icon/` 的极简方向：Apple 风格哑光白到冷银连续超椭圆底板 + 向左大角度扇开的三张纯白/冷灰空白草稿纸（`-20° / -10° / 0°`）+ 扁平几何黄色铅笔（彻底去掉红气球、鸭青蓝元素与文字横线），微调构图与明暗对比后定稿纳入 `assets/brand/`（SVG 1.1 滤镜、禁用 `feDropShadow`、分尺寸像素对齐 `512/256/128/64/48/32/24/16` + Linux hicolor + `-symbolic.svg` + Windows `.ico` + 动效分层 SVG）。
   - 品牌页采用 **`1.53s`（0.75x 舒缓节奏）**：底板与纸叠淡入并扇开 → 铅笔滑入落定 → 字标、三个 `240×36` 纵向入口（「新建工作区 / 打开已有文件夹 / 打开示例」）与页脚依次错峰上浮（完全透明时不响应点击，可见后立即可点、任意输入快进、`prefers-reduced-motion` 直达终态）。
2. **温润物理动效 & 流畅度排查**：
   - 采用温润物理弹簧手感，用 NSH 原生平台线程 **`Animated.spring` / `Motion` / `spring(...)`**（阻尼比 `ζ = 0.86–0.90`，过冲 `≤ 1%`，自计时且全程可打断、保速度）替代干硬的线性 transition：Tab 指示条与同组相邻导航滑块平滑滑移（NavRail 进出「设置」改为 `120ms` 原地淡出/目标处淡入）、弹窗/菜单/补全浮层 `scale(0.94→1)` 温润浮出、页面/设置子页/进出工作室淡入微移、Inspector 抽屉阻尼、**仅纯色主按钮**按压 `scale(0.97)` 微回弹（描边/幽灵/图标按钮、导航项、菜单与列表行保持底色反馈）；同时排查高刷屏掉帧源头，高频操作在零滞后前提下补齐轻手感。
3. **分组式设置页、原生更新器与快捷键速查**：
   - 左侧分组（`工作区 / 外观 / 快捷键 / 关于`，选中滑块滑移）+ 右侧卡片区（切页淡入微移）：
     - **外观**：浅色 / 深色 / 跟随系统、编辑器字号/行高/连字；
     - **快捷键**：分组卡片 + 顶部搜索过滤 + 全局 `Ctrl+/` 浮层 + `Cmd+K` 可搜（只读，不做改键）；
     - **关于**：新 Icon（点击重播「扇开 → 铅笔落定」动效）、版本副标题（开发态 `v<版本>-dev (<7位commit>)`，发布态 `v<版本>`）、独立诊断信息卡片（「复制诊断信息」描边按钮）、许可证（`Apache-2.0 License`）、开源致谢（`olymp.sty`、Typst、NSH、MiTeX）与字体许可（Latin Modern、JetBrains Mono）、末行献词「献给每一个和 WA 较劲到深夜的人」、**基于 NSH 原生 `nsh/updater` 的检查更新与自动更新**（`checkForUpdate` / `downloadUpdate` / `installAndRestart` / `installOnQuit`，开发态体面提示）、重播首次引导入口。
4. **编辑器增强（第一批）**：
   - **`/` 斜杠命令菜单**（基于 `Editor` 原生 `caretBounds` / 补全浮层，模糊过滤 + 方向键回车）：行间公式、表格、插入图片、代码块，以及 XCPC 高频块（`cases` 分段函数、矩阵、子任务评分表、`## 提示`、`## 交互方式`、原始 Typst 块）。
   - **素材库（居中轻量 Gallery 弹窗）**：网格 ⇄ 放大两态（无右侧详情栏与工具条），入口位于属性抽屉「素材 N 个」、Slash「插入图片」与 `Cmd+K`；业务逻辑下沉至 Core（含缩略图缓存、基于 Markdown span 的精确引用定位与原子重命名改写），支持一键插入、重命名同步更新源码引用、批量清理未引用图片、放大态点击引用位置跳编辑器对应行及图片宽度预设（50/75/100%，供 2.5B 纸面手柄复用）。
   - **```` ```typst ```` 原始块透传**：直进 `olymp-classic` 作用域，支持 CeTZ/Fletcher 绘图与复杂版式，并保留源码映射。
   - **专注写作模式**：快捷键一键切换「专注模式」（折叠预览与大纲、编辑器居中列宽、开启打字机滚动），同时保留独立的「预览折叠」按钮。
5. **内置示例工作区**：
   - 示例工作区打包进二进制，由 Core 提供释放到指定目录接口；CLI 新增 `xcpc init --example`，GUI 品牌页「打开示例」释放后直达出版工作室。引导融入示例内容本身（含原始 Typst 块示例与做题人视角写作），删除示例后引导随之消失。
6. **冷启动快照即时恢复**：
   - 预览稳定后节流写入「视口内 1–2 页像素 + `{target, id, book, zoom, scrollY}`」到应用数据目录；冷启动首帧即绘出快照，编辑器立即可打字，新首帧到达后原地替换并接管交互（仅在内容哈希一致时有效）。
7. **Core 工艺升级**：
   - **PDF 元数据**：写入 `Title`、`Author`、`Creator`（`XCPC Workstation <版本>`）、`Producer`（保留 Typst 默认），复用 `olymp-classic.typ` 已有书签。
   - **导出默认文件名改为标题**：在 Core（`crates/xcpc-convert/src/publish.rs`）统一改为 `春季训练赛-试题册.pdf` / `春季训练赛-题解.pdf`（非法字符自动替换），GUI / CLI / MCP 一致，`-o`/`--output` 仍可覆盖。
   - **Core 错误文案集中化**：三段式中文人类可读错误文案集中维护在 Core，供 GUI 与 CLI 共用；`--json` 与 MCP 保留结构化错误码。

### Phase 2.5B（开放定制、Vim 模式、悬浮公式预览与导出复制）

**进度**（2026-11-22）：Phase 2.5A 与 2.5B 已全部完成并验收，进入 `v0.2.0-beta.1` 公开发布。

1. **开放定制三件套（文件驱动 + 极简入口）**：
   - **`templates/preamble.typ`**：工作区级自定义 Typst 宏与样式微调（随工作区进 Git），编译时自动注入模板作用域；
   - **自定义模板 `templates/*.typ`**：在 `workspace.toml` / `contest.toml` 指定 `template`，预置 `olymp-classic`，并参考 `Wallbreaker5th/fuzzy-cnoi-statement` 提供一个 CNOI/OI 风格示例模板与清晰接口；
   - **`theme.toml`**：支持用户全局 `<dataDir>/theme.toml` 覆写配色、字体与圆角（不设工作区级主题文件），在「设置 → 外观」提供「打开 `theme.toml`」入口。
2. **Vim 实用子集模式**：
   - 默认关闭，设置页一键开启；基于 NSH 0.6 原生 `captureKeys` 实现（无 `readOnly` hack）；
   - 编辑器顶部 38pt 栏右侧低调显示 `NORMAL / INSERT / VISUAL` 小徽标；`Insert` 下 `Esc` 回 `Normal`，`Normal` 下 `Esc` 走原有逐层关闭；
   - 支持 `hjkl / w / b / e / 0 / $ / gg / G`、`i / a / I / A / o / O`、`x / dd / yy / p / P / u / Ctrl+r`、`v / V`、`ci / di / yi` 配 `$ / ( / ) / " / ' / \``。
3. **编辑器内悬浮迷你公式预览**：
   - 智能零打扰触发：专注模式或预览折叠时，光标进入任意公式即就近浮出；双栏预览展开时，仅在块级公式 `$$...$$` 或含 LaTeX 命令的复杂行内公式停留 `250ms` 后浮出，复用 `xcpc-engine` 渲染（与 PDF 完全一致）。
4. **一键复制「带样例的完整 Markdown」**：
   - 走 `Cmd+K` 与右键菜单（零常驻按钮），在 Core 中将 `samples/` 组装为标准样例区块自动插入 `## 提示` / `## Note` 之前并复制到剪贴板，不修改源文件。

### Phase 2.5C（去预设特权、单入口模板契约与可视化版式定制）

2026-11-22 讨论确认，彻底去除了内置模板的「只读特权」与 Core/UI 写死的版式假设，让所有模板平等可编辑、可按工作区或单场比赛定制。规格见 [statement-style.md §2](./statement-style.md#2-模板与声明式定制)、[architecture.md](./architecture.md) 与 [design-system.md §9.1](./design-system.md#91-图标页面结构与组件规则2026-11-20-打磨)。

1. **预设降级为种子 + 比赛专属模板**：引擎只认磁盘上的 `.typ` 文件（`contests/<id>/template.typ` > `templates/<name>.typ`，无内置回退）；`olymp-classic`、`cnoi-classic`、`minimal` 作为预设种子在新建工作区或「从预设添加模板」时落盘到 `templates/`，全部可直接编辑。
2. **单入口 `#let render(doc)` 与全平权 `#let schema`**：模板统一导出 `#let render(doc)`（`section / samples / subsection / runin` 可选覆写、缺省走 `/xcpc/defaults.typ`）；`cover / blank-pages / show-metadata` 从 Core/UI 硬编码下沉到各模板 `#let schema`；schema 支持 9 种实用控件（新增 `image` 选图导入 `assets/`）。
3. **三级作用域与按模板名隔离持久化**：`workspace.toml` → `contest.toml` → `problem.toml` / `[[problem]]`（`[template-options.<template>]` 与 `[problem.options.<template>]`，比赛专属模板用 `local` 命名空间），统一走 `toml_edit` 局部写回；`notify` 监听 `workspace.toml`、`templates/*.typ`（含 `templates/preamble.typ`）与 `contests/*/template.typ`。
4. **「属性」抽屉双 Tab（`信息` | `版式`）与「设置 → 排版」**：「信息」只留纯内容元数据与语言；「版式」完全由当前模板 `schema` 动态渲染，支持一键「独立为本场专属模板」、直接打开任何模板文件编辑与从预设库添加模板。
5. **定稿完整归档与 CLI / MCP 同步**：`freeze_contest` 将生效的 `template.typ`、`templates/preamble.typ` 与合并参数固化进 `snapshot/`；CLI 新增 `xcpc template list|schema|add|fork`，MCP 新增 `list_templates`、`set_template_options` 并扩展 `set_override`。

**不做**：轮播引导、每次启动的启动页、slogan、常驻版本底栏、toast、行为触发的主动提示、改键、特定日期彩蛋、里程碑动效、icon 上的字母、ICPC 官方三色块组合、应用内 Typst IDE。

## Phase 3：本地 Polygon（原生题目包、严格验收与 Agent 协同）

详细规格见 [specs/local-polygon.md](./archive/specs/local-polygon.md) 与 [product.md §7](./product.md#7-本地-polygon原生题目包与严格验收phase-3)（2026-11-23 调整确认，放弃 `wasi-sdk` / `wasmtime` fuel，改用本机原生 `g++` / `clang++` + 轻量进程监控）。

### Phase 3A：本地传统题（XCPC）完整闭环

1. **工具链与原生运行器（`crates/xcpc-judge`）**：
   - 自动探测本机 `g++` / `clang++`（支持 `XCPC_CXX` 与设置页路径覆写），固定 `-O2` 与后缀标准（默认 C++20），内置最新版 `testlib.h`（工作区自带优先），预留 `Language` 抽象层（多语言留待后续讨论）；
   - 轻量原生进程监控（Linux `rlimit` + `wait4 rusage` + wall-clock 强杀；Windows Job Object）；阶段差异化并发（编译/生成/Validator/Checker 多核并行，解法运行默认串行 `-j 1` 防计时失真）；
   - 编译 / 生成 / 运行三级内容哈希缓存（`~/.cache/xcpc/` 跨工作区共享），产物落盘 `build/problems/<slug>/`。
2. **完整传统题链路与双档门禁**：
   - `problem.toml` 支持 `[package].checker`（内置标准 Checker 家族 `wcmp`/`ncmp`/`fcmp`/`lcmp`/`rcmp4`/`rcmp6`/`rcmp9`/`yesno`/`nyesno` + 自定义 `checker.cpp`）、声明式 `[[test]]`（含 `repeat = N`、`tag`、`name`、`sample = true`）与 `[solutions.<name>]`（`main`、`expect`、`tags` 过滤）；
   - `samples/` 自动纳入前序测试点且不静默覆盖手工 `.ans`（天然兼容构造题）；自动检测手写数据 CRLF / UTF-8 BOM / 缺尾换行；
   - 目录约定自测：`tests/validator/{valid,invalid}/*.in` 与 `tests/checker/{ok,wa,pe}-*/{in,out,ans}`；
   - **双档门禁 + 动静分离**：默认开发态支持子集局部运行（Invocation），绝不签发 `verified`；`--strict` / MCP `verify` / 冻结 / 导出强制 Validator 自测（≥1 valid + ≥1 invalid）、自定义 Checker 自测（≥1 OK + ≥1 WA）、全量过检与标程 `≤ 50%` 时限（缺独立参考解/错解报 warning）；`xcpc check` 与冻结仅核对验收报告哈希，不暗中跑数据；
   - 报告含安全边际摘要与单步复现命令；CLI 提供 `xcpc package init|build|stress`。
3. **Agent / MCP 与官方出题 Skill**：
   - 5 个 MCP 工具：`inspect_package`、`inspect_test_case`（只读，`--read-only` 可用）、`init_package`、`build_package`（`verify`/`debug` 双模式）、`stress_package`；
   - 升级 `xcpc init` 内嵌的 `AGENTS.md`，并在仓库内建 `skills/xcpc-problem-creator/`（主 Skill + 3 个子 Skill + `mistake-taxonomy.md`，围绕 5 个 MCP 工具编写），`xcpc init --with-skills` 可一键装入工作区。
4. **桌面端轻量出题控制台与工具链设置**：
   - 出版工作室单题第 4 个 Tab「构建」（构建 / 严格验收 / 局部运行 / 测试×解法矩阵 / 点击单元格看诊断 / 一键脚手架 / 跳转外部编辑器；失败汇入 Preflight 徽章）；
   - 「设置 → 工具链」（检测编译器、路径覆写与缺失平台安装指引）。

### Phase 3B：生态数据包（`crates/xcpc-packages`）

2026-11-23 讨论确认，聚焦 Polygon ZIP 导入与 DOMjudge / Hydro 最小集合 ZIP 导出，提供 CLI、MCP 与桌面端轻量入口；stdio 交互题（`interactor.cpp`）与 OI 子任务 / 部分分延后至后续阶段。

1. **Polygon ZIP 导入**：
   - 同时支持单题（`problem.xml`）与整场比赛（`contest.xml`，展开全部子题并生成 `contest.toml`）。
   - **题面转换**：将 Polygon LaTeX 一次性转换为 `statement(.zh/.en).md`（Markdown + 原生 `$LaTeX$` 公式；复杂 LaTeX 环境经 `tylax` 转为 ```` ```typst ```` 原始块；配图迁入 `assets/`），保持 `.md` 为工作区单一事实源。
   - **题目包全量导入**：`samples/`、声明式 `[[test]]` 生成器（手写 / `from-file` 多测 / 缺源码时回退为静态 `tests/*.in`）、`validator.cpp`、`checker.cpp`（标准 `std::*` 映射到 `[package].checker`）、`solutions/*`（`main` / `expect`）以及 validator / checker 自测。
   - **冲突、兼容与安全**：目标 slug 冲突时直接拒绝（支持显式指定目标 `id`）；遇到交互题 / 非 C++ / 子任务时保留原始文件并输出结构化 `warnings`，不中止导入；内建 Zip Slip 路径穿越防护与原子暂存。
2. **DOMjudge / Hydro 最小集合 ZIP 导出**：
   - 支持单题 ZIP 与整场比赛批量导出（`A-<slug>.zip`、`B-<slug>.zip`……）。
   - **最小集合**：严格剔除 `validator.cpp`、`solutions/`、`generators/`、`editorial.md` 与 `tests/` 自测等内部文件。
   - **DOMjudge**（对齐 `cn-xcpc-tools/Polygon2DOMjudge`）：`domjudge-problem.ini`（比赛导出带 `short-name`，无气球颜色）、`problem.yaml`、`data/sample/`、`data/secret/`、`problem.pdf`（由 `xcpc-engine` 编译）、标准 Checker 映射至 `validation: default` + `validator_flags`、自定义 `checker.cpp` 打包进 `output_validators/`（附内置 `testlib.h` 与 Kattis 42/43 适配层）。
   - **Hydro**：`problem.yaml`、`additional_file/problem.pdf`（`xcpc-engine` 编译）与 `problem_zh.md` / `problem_en.md`（`@[pdf](file://problem.pdf?noDisposition=1)` 嵌入）、`testdata/config.yaml`、`testdata/*.in/.out`、自定义 `checker.cpp`（`checker_type: testlib`）。
   - **门禁（「动静分离」）**：核对最近一次严格构建报告（`verified == true` 且当前内容哈希未过期），直接打包 `build/problems/<slug>/` 已有数据，不暗中编译或跑数；未验收或已过期时拒绝导出，CLI `--force` 仅跳过门禁（仍要求已构建测试数据）。
3. **CLI、MCP 与轻量 GUI 入口**：
   - CLI：`xcpc import polygon <zip> [--id <slug>] [--json]`、`xcpc export <domjudge|hydro> <problem|contest> <id> [-o <path>] [--force] [--json]`；
   - MCP：`import_polygon`（`--read-only` 下禁止；明确允许只读打开任意本地绝对 `.zip` 路径，经 `.zip` 扩展名检查与 Zip Slip 防护，所有写入严格留在工作区内）与 `export_oj_package`（`format`、`target`、`id`，写入工作区 `build/`，遵守 `--read-only` 与路径沙箱）；
   - GUI：`Cmd+K` 新增导入/导出动作；题库与比赛顶栏新增「导入 Polygon」（调起原生文件选择器）；出版工作室导出分体按钮 `▾` 菜单在分割线下方追加「导出 DOMjudge 包」与「导出 Hydro 包」。

### Phase 3B+（Phase 3C 前置）：题库界面全面升级与命令面板优化

2026-11-23 讨论确认，排在 Phase 3B 之后、Phase 3C 之前，详细规格见 [specs/library-upgrade-and-command-palette.md](./archive/specs/library-upgrade-and-command-palette.md)。围绕大规模题库（几十至数百题）的组织、批量运维、视觉密排与快捷检索做一次集中升级：

1. **持久化单层分组 + 动态视图分组（两者结合）**：
   - **数据模型**：`problem.toml` 新增可选字段 `group = "<名称>"`（不移动 `problems/<slug>/` 目录，不破坏比赛活引用，多人 Git 协同零冲突）；`workspace.toml` 新增可选 `groups = [...]` 维护分组顺序与空分组。Core 提供分组的创建、重命名、删除、排序与批量归组原子写回。
   - **Polygon 导入联动**：Polygon 整场导入（`contest.xml`）默认以比赛名自动创建并归入同名分组。
   - **UI 布局**：题库表格左侧新增可折叠「分组侧栏」（约 `180pt`，窄窗可收起），顶置「全部题目」「未分组」，下接自定义分组与题数，支持右键重命名/删除与新建分组；表格工具栏同时支持「按维度临时分组折叠」（无 / 分组 / 难度 / 来源 / 比赛 / 数据状态）。
2. **多选与四类批量操作**：
   - **多选交互**：表格最左侧增加勾选框列（表头全选当前筛选结果），支持 `Shift+点击` 连续区间选、`Ctrl+点击` 逐项增减、`Ctrl+A` 全选、`Esc` 退出多选；多选态右键任意选中行直接弹出批量菜单。
   - **操作入口与右侧面板联动**：选中 ≥2 题时，表格底部浮出紧凑操作条（已选 N 题 + 高频动作 + 取消），右侧面板同步切换为「批量摘要 / 任务面板」（选中概览、全量批量动作，以及批量构建/导出时的实时逐题进度与结果汇总，零弹窗打断）。
   - **批量操作范围**（全部下沉 Core，遵循原子写入与只读/引用守卫）：
     - 组织与元数据：批量加入比赛（遵守 26 题上限与非冻结/非归档守卫）、批量移入/移出分组、批量增删标签、批量设置难度；
     - 批量删除题目：二次确认，被未冻结比赛引用的题由 Core 拦截并逐题列出拒绝/跳过原因；
     - 批量构建 / 严格验收题目包：顺序执行并在右侧任务面板实时汇总通过/失败/耗时；
     - 批量导出：批量导出 DOMjudge / Hydro 包（遵循「动静分离」验收门禁）或合并导出为 PDF。
3. **题库表格视觉与排版重构**：
   - 修复 ID 列与来源列超长文本硬截断无省略号的问题（补齐 `flexShrink: 1, minWidth: 0`）；
   - 将「数据未验 / 数据过期 / 验收失败」从标题文字末尾彻底拆离，与「题解」「代码」合并为紧凑的「状态」图标列（悬停显示详情，减少视觉噪音并释放宽度）；
   - 精简高信息密度列结构（勾选框 | 标题 / 紧凑 ID | 难度 | 标签 | 状态 | 宽屏来源），优化表头排序指示器对齐与加侧栏后的响应式降级。
4. **`Ctrl+K` 命令面板配额与排序优化**：
   - 取消空查询下最多 30 条对象铺顶导致动作需长距离滚动的问题；
   - **空查询**：只展示「最近访问」最多 5 条对象（比赛工作室内保留本场题号），紧接着展示常用上下文操作；
   - **有输入查询**：按分组设上限（题目最多 8 条、比赛最多 4 条、操作不截断）；
   - 支持 **`>` 前缀**仅过滤并检索操作。
5. **CLI / MCP 最小闭环**：
   - `search_problems` / `write_problem` 支持 `group` 字段筛选与写入；
   - 补齐 `xcpc group` 与批量元数据/删除/导出操作的 Core 语义接口、CLI 与 MCP 入口。

### Phase 3C：交互题、stdio 多轮通信题与 OI 子任务 / 部分分

2026-11-24 讨论确认，详细规格见 [specs/phase-3c-interactive-communication-subtasks.md](./archive/specs/phase-3c-interactive-communication-subtasks.md)。补齐竞赛出题核心高阶题型并打通本地构建、门禁、对拍、生态数据包与 GUI/MCP/Skill 全链路：

1. **stdio 交互题（`interactor.cpp`）**：
   - 对齐 Polygon 标准：默认由 `interactor.cpp` 直接判定；若显式配置 `[package].checker` 或存在 `checker.cpp`，则将 `interactor` 写出的 `tout` 再交给 `checker` 复判；
   - 双管道代理录制截断交互日志（失败时展示 `→`/`←` 对话），区分 CPU `TLE` 与死锁 `ILE`（wall-clock 超限但 CPU 未满）；`stress` 对拍同步支持交互题；
   - 交互题默认不把 `samples/*.in` 自动纳入评测（需测样例在 `[[test]]` 显式声明）；`--strict` / `verify` 仍强制 `validator` 自测，`interactor` 通过标程 + 错解验证（缺错解报 warning，不强制单独 `tests/interactor/` 目录）。
2. **stdio 多轮通信题（`runs = N`）**：
   - 对齐 Polygon `run-twice`（`<judging run-count="N">`），在 `[package]` 增加 `runs = N`（默认 `1`）；第 $k$ 轮 `tout` 作为第 $k+1$ 轮输入，支持「有 `interactor.cpp`」与「无 `interactor.cpp`（纯多轮串联 + `checker`）」两种形态，总 CPU 时间按各轮累计计入时限。
3. **OI 子任务 / 部分分（`[[subtask]]`）**：
   - 顶层 `[[subtask]]`（`id` / `score` / `depends` / `scoring`）+ 现有 `[[test]]` 新增可选单归属字段 `subtask = "<id>"`（数据复用靠 `depends`）；
   - 支持 `min`（默认捆绑）、`sum`（按点均分）与 testlib `quitp` 部分分比例；`[solutions.<name>]` 支持 `score`（整数或 `[min, max]` 区间）与 `subtasks = { "<id>" = ExpectVerdict }`；
   - 归属子任务的测试自动向 `validator` 传 `--group <id>`（向后兼容），自测支持可选 `tests/validator/{valid,invalid}/<subtask_id>/` 子目录；严格门禁对环依赖/悬空引用/空子任务/无归属非样例测试/标程未满分报 error，总分 ≠ 100 报 warning。
4. **生态包、题面 Lint、GUI 与 MCP / Skill 联动**：
   - Polygon 导入完整解析 `<interactor>`、`run-count` 与 `<groups>`/`<group>`；Hydro 导出原生支持 `interactive` 与 `subtasks` `config.yaml`；DOMjudge 导出原生支持 `custom interactive`（Kattis 适配），遇 OI 子任务平铺测试点并附 warning；
   - 保持 `statement.md` 单一事实源（`xcpc-lint` 补充缺 `## 交互方式` / `## 子任务` 的非阻断 warning）；桌面端「构建」Tab 补齐交互日志、子任务分组折叠矩阵与配置控件；同步升级 `xcpc package init --interactive --runs --subtasks`、MCP 工具与 `skills/xcpc-problem-creator/`。

### Phase 3D：整场验题与质量体检（Contest Readiness）

2026-11-24 讨论确认，详细规格见 [specs/phase-3d-contest-readiness.md](./archive/specs/phase-3d-contest-readiness.md)。将单题验收升维至整场比赛定稿前的质量巡检与外部验题协作：

1. **Sanitizer（ASan / UBSan）UB 体检模式**：显式触发（`--sanitize` / MCP `mode: "sanitize"` / GUI 按钮），覆盖 `generator`、`validator`、`checker`、`interactor` 与所有预期 AC 解法；独立缓存零污染、自动放宽时限（如 `5× TL`），报告标出 UB / 越界诊断，不强制阻断 `--strict`。
2. **验题人外部提交试跑（零污染）**：支持单题单文件、整场单目录（按题号或 slug 自动匹配）与多验题人二级目录；临时目录编译运行不改写工作区文件，支持导出 Markdown 验题报告，并对满意解法提供一键「收编进 `solutions/`」。
3. **比赛级「验题体检」闭环**：比赛内新增「验题体检」视图 + `xcpc contest audit` CLI + `audit_contest` MCP 工具，聚合每题验收状态、标程耗时占比、AC/TLE 安全余量、数据体积与评测总耗时预警、错解覆盖、lint 与 Sanitizer 状态；支持一键验收过期题、整场 UB 体检、验题人目录试跑与导出整场 Markdown 报告。

### Phase 3 界面收敛：出题与比赛检查

2026-11-24 实机评审后讨论确认，排在 Phase 3D 之后、候选 Phase 3E 之前，详细规格见 [authoring-ui-refactor.md](./archive/specs/authoring-ui-refactor.md)（原实机评审截图已完结归档于历史提交）。**不新增功能**，只重组结构、统一用词、补齐出错反馈：

1. **统一词表**：「检查」取代验证 / 验收 / 构建；题目状态只有「未检查 / 有问题 / 已通过」；「内存检查」「验题人代码」「加入解法」「可以定稿」；CLI 中文输出同步，命令名、MCP 与错误码不变。
2. **出错与环境缺失**：错误文案取自 Core `human_message`，执行类操作不再落到「操作没有完成」；没有编译器时在状态位提前说明并直达「设置 → 工具链」；失败原因写具体原因而不是检查项标题。
3. **出题面板（单题与比赛共用）**：标题栏管对象、面板工具行管题目动作；侧栏「题型」条目统一配置交互 / 轮数 / 计分并按题型显隐；矩阵颜色只表达「不符合预期」；诊断面板合并重复输出、交互日志按轮分组。
4. **比赛工作室**：取消独立的「验题体检」页；大纲显示每题状态，选中题目后就地「出题」与检查；「检查 ▾」收纳内存检查、试跑验题人代码、导出检查报告；批量进度原位显示；验题人代码结果拆回各题；比赛内检查使用比赛覆写后的时限与内存。
5. **视觉工艺**：颜色走 Token，字号收敛为 12 / 13 / 14，代码编辑器默认关闭连字，状态只用一种编码。

**不做**：新增检查维度、界面上的「验题人 × 题目」矩阵、改 CLI 命令名与 MCP 接口。

**不做**（Phase 3 整体）：`wasi-sdk` / `wasmtime` / `xcpc.lock` / wasm64、Nix / Hull 互通、CPLib 专门支持、提交答案题 / 自定义 judger、应用内 C++ IDE。（注：原 Phase 3 划在范围外的函数式 `grader.cpp` 交互与通信题已另见 [specs/functional-grader-interactive.md](./archive/specs/functional-grader-interactive.md) 独立规格化并落地。）

## Phase 4：插件体系、个人训练看板与选手工具箱（已完成，v0.4.0-beta.1）

2026-11-24 对齐启动、2026-11-25 全部收尾（4A → 4B → 4C → 4D），按「**混合沙箱插件 + 纯 Web `<WebView>` 工具界面 + 数据看板驱动 + 只记状态与题解**」落地，详细规格见 [specs/phase-4-training-and-ecosystem.md](./archive/specs/phase-4-training-and-ecosystem.md) 与 [specs/phase-4d-plugin-sdk-and-ecosystem.md](./archive/specs/phase-4d-plugin-sdk-and-ecosystem.md)：

### Phase 4A：插件底座、官方 OJ 插件、训练状态与题库联动

1. **混合式沙箱插件引擎（`crates/xcpc-plugin`）**：
   - Rust Core 内嵌 QuickJS 沙箱运行目录包 `manifest.toml` + `index.js`（零构建步骤，GUI / CLI / MCP 共用），宿主提供域名白名单 HTTP、HTML 选择器、`keyring` 凭据托管（手动粘贴 + `verify()` 验证，不做登录 WebView）、可选 `workspace_read` 受控只读权限与声明式 UI Schema 渲染；协议开放 `oj_source`、`tool`、`commands`、`importer`/`exporter` 与 `credentials` 五类扩展点（4A 先落 `oj_source` 与 `credentials`）；
   - 官方 `codeforces` 与 `atcoder` 两个 `oj_source` 插件采用「内置默认 + `<dataDir>/plugins/<id>/` 本地同名覆盖」（每平台单个主 handle，AtCoder 仅同步 Algorithm Rating，含跨平台难度统一换算、提交/Rating 增量同步、近期比赛日程与 URL 解析）；支持本地目录/`.zip` 安装、去中心化 `index.json` 仓库订阅（SHA-256 校验）、`xcpc plugin init/test`（含 `xcpc-plugin.d.ts`）与桌面端热重载。
2. **全局同步与工作区隔离（`crates/xcpc-sync`）**：
   - 插件目录（`<dataDir>/plugins/`）、账号配置、凭据与同步缓存 `<dataDir>/oj_sync.db` 放用户全局目录，多工作区共享；
   - `training/logs.jsonl` 留在工作区进 Git，**只记状态变更**（`todo` / `attempted` / `ac` / `upsolved` / `clear`），思路与总结直接写进题目自己的 `editorial.md`；`workspace.toml` 支持 `training = false` 供多人出题仓隐藏训练入口与题库状态列。
3. **题库联动、应用内收题与导航**：
   - 运行时合并 `logs.jsonl` 与 `<dataDir>/oj_sync.db` 派生题目状态（不写进 `problem.toml`），题库支持筛选与右键/详情一键切换状态；支持按 URL 快速新建题目（走插件解析与本地缓存补全）；
   - 左侧导航升级为 **5 项**：`题库 (Cmd+1)` / `比赛 (Cmd+2)` / `训练 (Cmd+3)` / `工具 (Cmd+4)` / `设置 (Cmd+5)`；「设置 → 插件」统一管理插件安装/启停、OJ handle、凭据与同步；CLI 提供 `xcpc plugin`、`xcpc sync`、`xcpc training status`、`xcpc problem from-url`。

### Phase 4B：高密度训练看板、比赛日历、提交检索与训练 MCP

1. **「训练」空间三视图（`总览` | `比赛日历` | `提交`）**：
   - **总览**：顶部指标（各平台 Rating、周期过题/提交、Streak）+ 全局时间窗口（近 30 天 / 90 天 / 今年 / 全部）+ **双模式年度热力图**（每日题数 / 每日最高难度，跨年）+ 带段位色带的 Rating 曲线 + **有效难度突破趋势**（每周/月 AC 难度 P75 / P90）+ 难度分桶与支持按最低难度过滤的高难标签短板（点击钻取）；
   - **比赛日历**：聚合已启用 `oj_source` 插件的近期比赛，本地时间排期与倒计时，一键打开赛页；
   - **提交**：支持「按提交 / 按题目去重」切换（便于筛出 WA/TLE 未过题），点击「收入题库」静默入库（带 `title / rating / tags / [[source]]` 与空 `statement.md`）+ 右下角 Toast 提供「打开」。
2. **MCP 与 CLI**：精简 3 工具 `get_training_dashboard`、`set_training_status`、`ingest_problem` 及对应 CLI `--json`。

### Phase 4C：独立「工具」Tab（纯净插件容器 + 4 个官方预装工具插件 + `commands` & `importer`/`exporter`）

1. **纯净插件容器与双层运行时**（左侧导航 `工具 (Cmd+4)`，多人出题仓亦常驻可用，宿主零硬编码业务小工具）：
   - 无头 `index.js` 插件复用宿主文本/Markdown/表格/只读图视图/`svg`&`image`（`resvg` 直出预览与导出 PNG，支持 CodeSnap 类插件）与 CLI `xcpc tool list|run`；
   - 桌面 UI `ui.js` 插件采用 Obsidian / VS Code 信任模型直跑 NSH 渲染层（安装前显式提示非沙箱边界，自由度拉满）；
   - `commands` 挂载至 `Cmd+K`；`importer`/`exporter` 接入导入导出入口并由 Core 统一执行沙箱与门禁落盘。
2. **4 个官方内置默认工具插件**（4C 阶段先内置验证双层 Plugin SDK，4D 迁出至独立官方收录仓库并以新 SDK + Vite 重构）：
   - `graph-editor`（`ui.js` 标杆，对标 `another_graph_editor`：文本边表 ↔ 画布双向联动、拖拽与树/力导向/坐标系布局、着色/重标号/导出图片）；
   - `math-bitwise`（64 位按位翻转、进制转换、质因数分解、`gcd/exgcd`、模逆元/快速幂、CRT、常用模数速查）；
   - `complexity-mem`（运算量安全边界与数组精确 MB 估算）；
   - `string-lab`（KMP 前缀函数、Z 函数、Manacher、SA / LCP 表格对齐展示）。

### Phase 4D：Plugin SDK、纯 Web `<WebView>` 沙箱与官方收录仓库

2026-11-25 完成并验收，详细规格见 [specs/phase-4d-plugin-sdk-and-ecosystem.md](./archive/specs/phase-4d-plugin-sdk-and-ecosystem.md)：

1. **纯 Web `<WebView>` 沙箱插件界面（`ui_entry = "ui.html"`）**：
   - 自定义界面插件由 NSH `<WebView incognito>` + 宿主受控外层壳 + `<iframe sandbox="allow-scripts" srcdoc>` 渲染，叠加 `capabilities.webview.hosts = []` 禁导航与严格 CSP（`default-src 'none'; connect-src 'none'`），通过随机令牌鉴权的 `window.xcpc` 仅提供受控宿主能力与可选 `--xcpc-*` 主题变量，不限制插件前端框架与样式；无界面表单工具保留原生 `HeadlessToolRunner`。
   - Core 层统一强制 `pending_trust` 信任门与 `source_repo` 来源隔离，仓库订阅强制 HTTPS（豁免本地回环地址）。
2. **仓内单一 SDK 包 `packages/plugin-sdk`（`@xcpc-workstation/plugin-sdk` v0.2.0）**：
   - 多入口导出 `/host`（QuickJS 沙箱契约）、`/ui`（`window.xcpc` 桥接类型）、`/vite`（单文件 IIFE `dist/ui.html` + `dist/index.js` 打包、QuickJS 禁用模块编译期护栏、`--watch` 联动）与 `manifest.schema.json`。
3. **按插件粒度热重载与 `xcpc plugin` 工具链**：
   - 完善 `xcpc plugin init [--kind tool|oj] [--vite]`、`install <path-or-id>`、`uninstall`、`trust`、`link` / `unlink`、`check`、`pack`、`test` 与 `repo list|add|remove|catalog`；桌面端按 `changedPluginIds` 粒度免重启热重载（兼容 Linux / Windows）。
4. **官方插件边界收敛与独立官方收录仓库（`xcpc-plugins`）**：
   - 主仓库仅保留 `codeforces`、`atcoder`（Rust 构建零 Node 依赖）；4 个官方工具迁出至独立官方仓库 `xcpc-plugins`（`math-bitwise` 与 `graph-editor` 为纯 Web `ui.html`），CI 使用 `XCPC_SKIP_EMBED_FONTS=1` 自动构建并原子发布 `official-latest` Release（含全部插件 zip、`index.json`、`registry.toml` 社区条目与 `xcpc-plugin-sdk.tgz`）。

**不做**（Phase 4 整体）：比赛复盘页（`training/reviews/*.md`）、独立待补队列页、耗时/VP/错因标签录入表单、单平台多账号合并、Competitive Companion 端口监听、题单（`sheets/*.toml`）、能力雷达图/平台环形图、盲盒抽题、间隔复习提醒、年度总结幻灯片、编译期响应式语法糖与独立 HMR 守护进程。

## Phase 5：Living TRD（活模板册）与可验证算法库（已完成，v0.5.0）

2026-11-26 深度对齐确认，按 **5A / 5B / 5C** 三步推进，详细规格见 [specs/phase-5-living-trd.md](./archive/specs/phase-5-living-trd.md)：

### Phase 5A：算法库底座、通用单文件展开器与本地验板

1. **双层活引用底层（`snippets/<slug>/`）**：每条算法独立目录（`snippet.toml`、可选 `code.hpp`、`notes.md`、`test.cpp` 等），支持无代码的**纯公式/结论卡片**；通过扫描 `code.hpp` 中的 `#include "<slug>/code.hpp"` 自动构建依赖 DAG（外部编辑器 `-I snippets` 直接可用，无需 TOML 重复声明）。
2. **通用单文件展开器（C++ Bundler）**：支持展开任意本地 `.cpp` 赛时代码（同时解析工作区 `snippets/` 与相对路径 / `-I` 本地自定义头文件）或单个算法条目，自动拓扑内联、去重 `#pragma once` 与标准库头文件，提供 `xcpc bundle` CLI（支持 `--copy`）供编辑器一键绑定提交。
3. **考场累计分块校验哈希（KACTL++）**：印刷前自动隐藏 `#pragma once` 与本地 `#include`（改以依赖徽标标注），严格基于最终印出代码计算逐块 / 每隔 $N$ 行的去注释去空白 6 位累计 MD5 哈希，与考场零依赖 Linux 命令（`cpp -dD -P -fpreprocessed | tr -d '[:space:]' | md5sum | cut -c-6`）逐字节对齐。
4. **本地验板与依赖级联**：支持独立 `test.cpp` 自测与关联工作区 `problems/<slug>/` 验板；改底层板子自动标脏全部下游依赖并支持一键级联复验。

### Phase 5B：Library Checker 全局直验与 TRD 出版引擎

1. **Library Checker 全局按需缓存直验**：支持在 `snippet.toml` 中声明 `yosupo06/library-checker-problems` 题名，首次验板按需拉取几十 KB 轻量生成器与 `testlib` checker 至 `~/.cache/xcpc/library-checker/`（支持镜像/本地克隆路径配置，缓存后离线复用），直接由 `xcpc-judge` 原生造数跑测，零污染工作区 Git。
2. **模板册活引用组册与冻结（`trds/<id>/`）**：按章节活引用算法条目，支持多本册子、缺失上游依赖 Preflight 检查、柔性冻结门禁（默认对未验/过期/失败报 warning，提供可选 `--strict` 严格阻断）与快照归档。
3. **平权 Typst 模板种子**：复用 Phase 2.5C 的 `#let render(doc)` + `#let schema` 契约，提供 `trd-compact`（横版 A4 三栏、灰度印刷 + 「行号 哈希」边栏）与 `trd-book`（竖版 A4 单/双栏讲义风格）；内置示例工作区预置 3–5 条示范条目与 1 本示例模板册。

### Phase 5C：桌面端「模板」空间、题解双向联动与 MCP / Skill

1. **桌面端「模板」一级导航**：左侧导航升级为 `题库 / 比赛 / 模板 / 训练 / 工具 / 设置`（多人纯出题仓可通过 `workspace.toml` 隐藏），顶栏切换 `算法库 | 模板册`，复用出版工作室实时预览底座，并提供「展开提交代码」弹窗/抽屉入口。
2. **题解双向联动与 Agent 赋能**：支持从题库代码与 `editorial.md` 代码块一键「沉淀为板子」，板子详情页展示反向关联题目；补齐 CLI、MCP 工具集与工作区 Skill。

**不做**（Phase 5 整体）：25 页页数红线预算仪表盘、强制冻结硬门禁（仅作可选严格开关）、应用内 C++ IDE、离线盲打练习小游戏。

## Phase 6：增强 o11y 与全面整体打磨（已完成，v0.6.0）

2026-11-26 对齐确认，**6A / 6A.5 / 6B / 6C**（规格见 [specs/phase-6-o11y-and-polish.md](./archive/specs/phase-6-o11y-and-polish.md)）与 **6D–6G** 均已在 `v0.6.0-beta.1` 完成落地，`v0.6.0-beta.2`–`beta.3` 补齐了 Windows 全量体验对齐（路径规范化、静默 Job Object 评测、原生剪贴板、内存极致优化至 ~76 MB、WebView2 插件字体与样式一致性）与发布打磨。原计划的 **6H（Vello 预览渲染引擎与 `nsh-gpu` 零拷贝演进）** 已于 2026-11-28 确认**整体延后至「待定与远期」**，待上游 `longbridge/nsh` 与 `wgpu`/Vello 稳定对齐后再重启，Phase 6 至此收口。

### Phase 6A：升级 NSH v0.7.1、清理自造轮子与原生 `<Editor>` 复测

1. **宿主框架升级**：`flake.nix` 与打包链路从 NSH `v0.6.0` 升级至 `v0.7.1`，启用 `nshm` / `nsh.lock` 依赖管理，精简 Linux 打包中不再需要的 GStreamer 强依赖。
2. **清理 6 项自造轮子**：用 `nsh-icon` + `nsh-icon-lucide` 替代手维护的 60+ SVG 与静态图标表；用 `keymap.bind({ overFocused: true })` 删除 `vim_bridge.rs`；用 `nsh/base` `TitleBar` 简化自绘顶栏并复测是否可删除 `linux_chrome.rs`；用 `nsh-o11y` `TimeSeriesChart` 替换训练看板手写折线图（保留年度日历热力图）；用原生 `promptForUpdate({ quiet })` 替换「设置 → 关于」手写更新下载 UI。
3. **原生 `<Editor>` 复测**：先留在 NSH 0.7.1 原生 `<Editor>`，实测粗体标题度量、中文 IME 跟随、长文档滚动与去掉 `vim_bridge.rs` 后的 Vim 键位；仅在存在无法绕过的根因问题时再评估引入 `huacnlee/nsvim` 的 `editor-core`。

### Phase 6A.5：构建体验与 Core 边界优化

1. **Core 依赖解耦与 `apps/desktop` 瘦身**：将 `xcpc-storage` 引用的静态模板文本下沉至 `xcpc-domain` 以斩断 `xcpc-storage → xcpc-engine`（及 `typst-*`）依赖倒挂；将 `apps/desktop/src/` 中与 NSH 无关的纯业务编排与单元测试下沉为 `crates/xcpc-app`，使 `apps/desktop` 回归薄壳且 `cargo test -p xcpc-app` 可秒跑。
2. **本地与 Release 构建加速**：在 `flake.nix` 中接入 `sccache` 跨 workspace 共享第三方重依赖缓存；`.cargo/config.toml` 的 `[profile.release]` 切换为 `lto = "thin"`；CI/Release 工作流缓存 `~/.nsh/nshms`；业务代码保持普通 Cargo crate（不自建本地 `--path` `nshm`）。

### Phase 6B：基于 `nsh-o11y` 的独立诊断窗口与分层采集底座

1. **独立开发者诊断窗口**：基于 NSH 0.7 多窗口能力独立唤起（`Cmd+K` / 快捷键 / `XCPC_O11Y=1`），零侵入主界面，保留 Perfetto JSON 导出。
2. **三大核心信号视图**：`TimeSeriesChart` 联动实时指标（帧耗时/掉帧、编译与光栅化耗时、IPC 延迟、缓存占用）、`TraceWaterfall` + `TraceComparison`（消费 `xcpc-trace` / `trace.ts` 并支持基线前后对比）与 `LogView`（结构化日志柱状图与模块/级别筛选）。
3. **分层采集生命周期**：常态下不跑 `rAF`、不写盘，仅将结构化日志与慢事件/错误写入轻量内存环形缓冲以便回溯；打开诊断窗口或设 `XCPC_TRACE=1` 后激活高频实时帧监控与全量 Span 采集。

### Phase 6C：数据驱动的全面整体打磨

1. **核心链路量化优化**：以真实 Perfetto Trace 与 `TraceComparison` 基线对比驱动，消除重复并发 `preview.compile`、将训练看板与工具链探测异步化（`training_dashboard_async` / `toolchain_status_async` + SWR 缓存）、为冷启动快照与偏好落盘增加指纹去重防抖、缓存命令面板插件/模板索引并常驻挂载 `CommandPalette`、在诊断窗口非 Metrics 页暂停图表重绘；60Hz 实机最慢帧由 `355.5ms` 降至 `97.7ms`（-72.5%），连续打字端到端预览 `9–24ms`。
2. **NSH 0.7 体验红利**：接入 `quitRequest` 未保存改动退出保护（统一刷盘注册表 `flushAllBeforeQuit`）、启用 `smoothWheel` 滚动手感、利用 `DataTable` `grow` 与单图标状态列优化题库表格列宽并完善主/诊断窗口生命周期联动。

### Phase 6D：底层设计系统收敛与重点界面精修（已完成）

2026-11-26 对齐确认，详细规格见 [specs/phase-6d-ui-polish.md](./archive/specs/phase-6d-ui-polish.md)：

1. **底层系统先行**：字号收敛为 6 档 Token（字重只用 400/600）、间距/圆角/控件高度（`24/28/32`，工具行降到 28）刻度化、图标 3 档尺寸加恒定 1.5px 线宽，并以 `tokens.test.tsx` 护栏防止回退；表面层次改为「外壳 + 内嵌浮层面板」（出版工作室同样套用）；页面收敛为列表-详情 / 单页 / 工作室三种原型，页头只能用 `Toolbar` / `DetailHeader`；下划线 Tab 只用于导航级、胶囊只用于参数级；空值不画、整列空则隐藏、复选框按需显露；语义色只做小面积标记。
2. **重点界面精修**：题库从表格改为列表（筛选合并、「导入 Polygon」收进「+」分体菜单、详情预览改为适合宽度的连续滚动阅读器）；比赛详情去掉区块标题与卡片外框，「挑题」改为列表末行；出版工作室标题栏改为面包屑 + 两个图标开关 + 导出主按钮，去掉「专注」按钮（保留快捷键）；训练总览合并为一条概览带，热力图固定为最近 12 个月。其余界面只做 Token 迁移与原型套用。

### Phase 6E：界面排版（已完成）

2026-11-26 对齐确认，详细规格见 [specs/phase-6e-typography.md](./archive/specs/phase-6e-typography.md)：内嵌 Inter 作为西文与数字字体，中文显式列出各平台系统字体（不内嵌）；界面另带 JetBrains Mono，等宽只用于代码、路径与命令、日志，slug / 题号 / 数值改用 Inter + `tabular-nums`；按 Inter Dynamic Metrics 公式只给 title（−0.25）与 display（−0.5）设字距；字体在首帧前注册完成，杜绝启动时字体替换闪烁。

### Phase 6F：状态完整性（已完成）

2026-11-26 对齐确认，详细规格见 [specs/phase-6f-state-completeness.md](./archive/specs/phase-6f-state-completeness.md)：文字只在确实被截断时挂 Tooltip（`onTextLayout` 检测，不可靠则不做）；窗口失焦时只把指示条变灰；空 / 加载 / 出错按页级、区块级、行级三级各用一种表现，「筛选后无结果」与「还没有内容」分开，不做骨架屏；按固定清单手动验收超长文本、单条、大量数据与空工作区；聚焦环样式不变，补齐覆盖。

### Phase 6G：动效即空间模型（已完成）

2026-11-26 对齐确认，详细规格见 [specs/phase-6g-motion.md](./archive/specs/phase-6g-motion.md)：动效只说明来去与关联，同级切换保持瞬间；工作室进出严格对称、下层不做视差；非虚拟列表增删与折叠区块经 `ViewRef.animateLayout` 弹簧过渡（前置验证不过则不做）；有锚点的浮层从触发元素的角长出，关闭只快速淡出；动效收成 3 档弹簧 + 2 档时长 Token，减少动态效果集中降级；拖拽松手续接指针速度、零跳动；用开发专用慢放开关逐项录屏验收。

**不做**（Phase 6 整体）：`ServiceMap` / `FlameGraph` / `LatencyHeatmap`、滚动磁盘日志文件、独立 1,000 题 CI 自动化压测基建、未经实测直接用 `editor-core` 重写编辑器、NSH `CanvasOp` 路径回放方案（A1）、`reflexo` 跨进程矢量 IR、替换 CLI/PDF 渲染器、设置页渲染后端开关。

## Phase 7：插件 API v2（排版模板扩展、工作区读写与宿主底层能力）（已完成，v0.7.0-beta.1）

2026-11-28 `/grill-me` 对齐确认并正式排期，详细规格见 [specs/plugin-api-v2-templates-and-capabilities.md](./archive/specs/plugin-api-v2-templates-and-capabilities.md)。在 Phase 4D 基础上按 **7A → 7B → 7C** 三步连续落地，收口统一发布 `@xcpc-workstation/plugin-sdk` `v0.3.0` 与 `v0.7.0`：

### Phase 7A：排版模板扩展（最高优先级）

- 纯声明式 Typst 资源包（`capabilities = ["template"]`、`[[templates]]`、`font_dirs`，复用 `#let schema`，免信任弹窗，同时支持题面与 TRD 模板）；
- `xcpc-engine` 只读虚拟挂载 `/plugins/<plugin-id>/...` 并按需加载配套字体（单字体 `25 MiB` / 总包 `64 MiB` 上限）；
- 以 `plugin:<plugin-id>/<tpl-id>` 活引用，缺失时返回 `PLUGIN_TEMPLATE_NOT_FOUND` 并提供引导，支持一键「复制到工作区」（Eject）脱离插件依赖，冻结比赛时将插件模板与资源一并快照进 `snapshot/`；
- 同步补齐桌面端模板选择器分组与 `xcpc plugin init --kind template` / `check` / `pack`。

### Phase 7B：工作区与内容扩展

- 统一拉齐 QuickJS 与 WebView 两侧 `workspace_read` 只读投影（题目完整元数据与样例、比赛、算法模板、TRD，不暴露宿主机绝对路径）；
- 新增触发信任门的受控领域级写权限 `workspace_write`（仅开放 `createProblem` / `updateProblem` / `setSamples` / `upsertSnippet`，禁止删除与比赛解冻，严格遵守 `--read-only`、原子写入与冻结保护）。

### Phase 7C：宿主底层能力补齐

- 独立无磁盘纯内存 `xcpc-engine` + MiTeX 驱动的 `renderTypst` / `renderMath`（带长度、超时与像素护栏）；
- QuickJS 内存 ZIP 归档读写（`host.archive.*`，防 Zip Slip / ZIP Bomb）与 `host.crypto.sha256`；
- WebView `files.saveBinary` / `files.pickFiles`（维持不开放剪贴板读取与 `openExternal` 的安全边界）；
- 同步更新 `packages/plugin-sdk`（`v0.3.0`）、`docs/plugin-development.md` 与 `website/docs*/plugins/`。

**不做**（Phase 7 整体）：模板插件 QuickJS 编译期钩子或 AST 改写器、原始文件系统路径暴露、删除题目/比赛或比赛解冻写接口、剪贴板读取、`openExternal`、新增侵入式主界面 UI 插槽。

> 发布衔接：先以当前代码（`v0.7.0-beta.2`）稳定切出 **`v0.7.0` 正式版**，随后依次推进下述 `v0.7.1` 与 Phase 8。

## v0.7.1 增量更新：函数式交互题（Grader / Stub）（已完成，v0.7.1）

2026-11-29 `/grill-me` 对齐确认并正式排期，作为 Phase 3C 出题/评测链路的垂直能力补齐（不单独占用新 Phase 编号），详细规格见 [specs/functional-grader-interactive.md](./archive/specs/functional-grader-interactive.md)。在零新增 `problem.toml` 必填字段的前提下，按 5 步连续闭环交付：

1. **Core 编译与构建链路（`xcpc-judge`、`xcpc-lint`）**：以 `grader/grader.cpp` 为约定的正交函数式联编模式（支持单进程 `Batch + grader` 与双进程 `grader + interactor.cpp` / 多轮通信 / 子任务叠加）；`-I <problem>/grader` 头文件隔离、多源文件普通与 Sanitizer 联编缓存及 C++ 标准协商、包哈希与 `samples/` 默认跳过；打通对拍、内存检查与外部验题人代码试跑；`--strict` 校验 `grader/sample_grader.cpp` 与标程 `std` 联合编译；补齐 `xcpc-lint` 章节与头文件非阻断 warning。
2. **生态数据包导出（`xcpc-packages`）**：Hydro ZIP 导出写入 `testdata/`（含 `user_extra_files`）与 `additional_file/`（头文件 + 可选 `sample_grader.cpp`）并附编译提示 warning；DOMjudge ZIP 导出附带 `domjudge_functional_grader_unsupported` 结构化 warning。
3. **CLI、MCP 与 App 外壳（`xcpc-app`、`xcpc-mcp`）**：补齐 `xcpc package init --grader [--sample-grader]`、JSON 输出字段扩展，以及 `grader/` 源码安全读写/删除接口。
4. **桌面端出题 UI（`apps/desktop`）**：遵循 `authoring-ui-refactor.md`，在「题型」页增加正交控件「提交方式（完整程序 / 函数实现）」与摘要扩展，启用后在侧栏展示「交互库」入口与轻量文件标签页，联动状态浮层跳转与中英双语 i18n。
5. **文档与 Skill 收尾**：更新 `skills/xcpc-problem-creator/`、中英双语 `website/` 文档，并同步修订本文件 Phase 3 与 [specs/phase-3c-interactive-communication-subtasks.md](./archive/specs/phase-3c-interactive-communication-subtasks.md) 中原「不做函数式 `grader.cpp`」的范围说明。

**不做**：CMS / IOI TPS 等新外部 OJ 导出格式、CMS 专用命名管道 / FIFO `argv` 协议、C++ 以外语言的函数式 ABI 联编、自动将 `grader/*.h` 签名注入 `statement.md`、提交答案题与自定义 Judger。

## Phase 8：个人训练成长体系、三层题单与插件原生难度（已完成，v0.8.0）

2026-11-29 `/grill-me` 对齐确认并正式排期（在 `v0.7.1` 函数式交互题完全闭环后集中推进），详细规格见 [specs/training-progression-skill-tree-and-achievements.md](./archive/specs/training-progression-skill-tree-and-achievements.md)、[specs/phase-8c-problem-sheets-and-proficiency.md](./archive/specs/phase-8c-problem-sheets-and-proficiency.md)、[specs/phase-8d-progression-ui-polish.md](./archive/specs/phase-8d-progression-ui-polish.md)、[specs/oj-native-difficulty-and-luogu-nowcoder.md](./archive/specs/oj-native-difficulty-and-luogu-nowcoder.md)、[specs/phase-8e-ui-convergence.md](./archive/specs/phase-8e-ui-convergence.md)、[specs/phase-8f-ui-refinement.md](./archive/specs/phase-8f-ui-refinement.md) 与 [specs/theme-presets.md](./archive/specs/theme-presets.md)。**8A–8G** 已全部完成并随 **`v0.8.0`** 正式收口：

### Phase 8A：Core 引擎、默认图谱与 CLI / MCP（已完成，v0.8.0-beta.1）

- `xcpc-domain` 落地三级统一声明式 TOML Schema、DAG 环检测、内置 `builtin:xcpc-default` 9 域 109 节点图谱与 40 项内置成就（18 项阶梯成就 + 14 项显式高光彩蛋 + 8 项隐藏彩蛋）；
- `xcpc-sync` 实现全量历史归因（严守 CF 粗标签不污染细子节点、单向汇总不变量）、已验证 `snippets/` 加分联动、5 档熟练度推导（区分实绩与自评）、软前置「推荐下一步」、声明式成就求值器与真实达成日期回溯，以及 `oj_sync.db` 本地 `training_achievement_seen` 游标表（首次静默零轰炸）；
- 支持工作区可选 `training/progression.toml` 与原子写入 `training/skill-states.toml`（永不写入 `problem.toml`）；
- `xcpc-app` / `xcpc-mcp` 落地 `xcpc training progression` / `skill-set` 与 MCP `get_training_progression` / `set_skill_status`（遵守 `--read-only`）。

### Phase 8B：桌面端「成长」界面与总览联动（已完成，v0.8.0-beta.1）

- 训练 52pt 顶栏新增「成长」Tab（含 `5pt` 未阅红点）与 `[ 技能树 | 成就 ]` 分段及条件预设下拉框；
- 实现零抖动三栏精密分栏「技能树」（左 `188px` 领域轨 + 中点阵蓝图横向 DAG 画布，全包围阶梯描边节点、纯 GPU `transform` 平移缩放、悬浮 HUD 与 `140ms` 悬停脉络高亮 + 右 `296px` 固定检查器与手动状态切换/提交钻取）；
- 实现「成就」精密六边形线性徽记与一卡多阶网格（含筛选、隐藏彩蛋与一次性低幅度描边微光）；
- 在「总览」页插入 `48px` 极薄「成长摘要条」，接入主动同步 / 记一题 / 模板验收后的单槽右下角合并 Toast 与中英双语 i18n。

### Phase 8C：纯声明式 `TrainingPack` 插件生态、三层题单与统一熟练度模型（已完成，v0.8.0-beta.1 / beta.2）

- `xcpc-plugin` 新增 `PluginCapability::TrainingPack`（复用 Phase 7A 纯声明式无 JS、免 `pending_trust` 信任门模式，内置体量/路径/无环护栏），打通 `preset` 切换、`overlay` 叠加与插件禁用安全回退，扩展 `xcpc plugin init --kind training-pack` / `check` / `pack`；
- 落地内置 `builtin:sfoi-luogu` 精选题单、`training_pack` 插件题单与工作区 `training/sheets/*.toml` 三层题单体系及统一 0–100 熟练度模型（含下游技能反推熟练度）；
- `@xcpc-workstation/plugin-sdk` 增量升级至 `v0.3.1`，同步更新 `docs/plugin-development.md` 与中英双语 `website/` 文档。

### Phase 8D：成长视图 UI/UX 收敛（已完成，v0.8.0-beta.2）

2026-11-30 linux-cua 实机走查 + `/grill-me` 对齐，规格见 [specs/phase-8d-progression-ui-polish.md](./archive/specs/phase-8d-progression-ui-polish.md)：推荐单一归属（删除顶部推荐条）、删除 `col` 改为自动分层布局、节点卡只留名字与熟练度细条、检查器重排、题单统一题目行与去线、由后续技能推断熟练、加载失败结构化降级、成就文案与铜阶配色收敛。

### Phase 8E：插件原生难度与优先级体系（含 Luogu / NowCoder 外部插件）（已完成，v0.8.0-beta.3 / v0.8.0）

2026-11-30 `/grill-me` 规格与排期双对齐，详细规格见 [specs/oj-native-difficulty-and-luogu-nowcoder.md](./archive/specs/oj-native-difficulty-and-luogu-nowcoder.md)。在 `v0.8.0` 正式版前完成 `oj_source` 跨平台难度模型收敛（移除 `normalizeRating` 破坏性变更），并打通 `builtin:sfoi-luogu` 题单与牛客竞赛同步。按 **8E-1 → 8E-2 → 8E-3** 三步推进：

1. **8E-1：Core / CLI / MCP 底座与内置插件迁移（主仓库）**：
   - `xcpc-plugin` 新增 `manifest.toml` `[difficulty]` / `[rating]` / `[oj]` 解析与校验，移除 `normalizeRating` 契约与调用，迁移内置 `codeforces` / `atcoder` 插件并更新 `xcpc plugin init/check`；
   - `xcpc-sync` 落地三层 `effective_priority`（单题 `oj_sync.db` `problem_priority_overrides` > 平台 `<dataDir>/sync_config.json` `difficulty_priorities` > 插件 `[difficulty]` 默认），改造 `scheduler` / `ingest` / `analytics` / `progression`（原生难度展示 + `effective_priority` 排序与热力图 z-index 叠放 + 按平台独立难度趋势/档位分布）；
   - `xcpc-app` / `xcpc-mcp` 暴露平台默认优先级与单题优先级覆写的 Core API、CLI 与 MCP 工具，通过全量 Rust 单测与集成测试。
2. **8E-2：桌面端 UI、SDK `v0.4.0` 与文档收口（完成后切 `v0.8.0-beta.3`）**：
   - 桌面端 `RatingBadge`、提交列表、总览热力图/趋势图、题库/题单/成长检查器接入原生 `[difficulty]` 与 `[rating]` 色阶及按平台切换的筛选器；
   - `OnboardingEmptyState` 与 `PluginsPane` 接入 `[oj].handle_placeholder`、`verifyRes.handle` 规范化回填与平台默认优先级编辑区；提交列表与题目详情支持单题优先级覆写与一键重置；
   - `@xcpc-workstation/plugin-sdk` 升级至 **`v0.4.0`**（`manifest.schema.json`、`host.d.ts`、`README.md`），同步更新 `docs/plugin-development.md` 与中英双语 `website/`，通过全量本地门禁后切出 `v0.8.0-beta.3`。
3. **8E-3：外部插件 `luogu` / `nowcoder` 落地与实机联调（同步转正 `v0.8.0`）**：
   - 在独立仓库 `../xcpc-plugins` 按「**先 `luogu`**（验证 `tiers` 模式与 `builtin:sfoi-luogu` 题单自动点亮）→ **后 `nowcoder`**（验证 `tiers` 难度 + `[rating]` 账号色阶双段）」顺序实现完整 `oj_source` 插件（均配离线 Fixture 单测与可选 `cookie` 凭据）；
   - 登记至 `registry.toml`，同步更新 `xcpc-plugins/README.md` 与 `xcpc-plugin-sdk.tgz`（`v0.4.0`），两款插件均完成端到端安装、同步与 UI 实机验收后，同步发布 `xcpc-plugins` 与主仓库 **`v0.8.0` 正式版**。

### Phase 8E-UI：训练区口径统一、难度按平台展示与首次上手收敛（已完成，v0.8.0-beta.3）

2026-11-30 linux-cua 双环境实机走查（`tourist` 数据副本 + 空数据目录首次上手）+ `/grill-me` 对齐，规格见 [specs/phase-8e-ui-convergence.md](./archive/specs/phase-8e-ui-convergence.md)：修复洛谷网页登录窗口白屏（P0）；点亮 / 熟练度单一口径（推断与自评全局计入，档位文案改为入门 / 熟悉 / 熟练，领域栏只留「点亮 x / 110」，题单只数题，领域一键标为熟练）；界面去除「优先级」，难度按平台原生展示（「难度」卡合并、删除热力图最高难度模式、时间范围除热力图外全部跟随、KPI 段位色数字、提交列表一行工具栏、`[[source]].difficulty`）；首次上手收敛（OJ 账号区块「添加 OJ」、单卡空状态、验证即同步与单槽 Toast、未登录如实提示、新建工作区「刷题 / 出题」分流）。完成后与 8E-2 一并切 `v0.8.0-beta.3`；`xcpc-plugins` 发布前须重新生成 `index.json` 哈希并加校验。

### Phase 8F-Refine：训练总览重构与全站精致度收敛（已完成，v0.8.0-beta.4）

2026-12-01 linux-cua 独立实机走查 + `/grill-me` 对齐，规格见 [specs/phase-8f-ui-refinement.md](./archive/specs/phase-8f-ui-refinement.md)。按 **全局规则 → 训练总览 → 各页修正** 三层推进：

1. **全局规则**：OJ 原生色只用于非文字图形，调色改为 OKLCH（修复洛谷黄 / 成就金被压成芥末褐）；rating 型难度统一一套 400 分档；共享 `Sidebar`（收起按钮固定在内容区工具栏左端、完全收起、宽度两档）；无搜索列表栏改为底部操作行；二级导航统一为次级标签行；验证状态只显示有结论的状态；画布字体统一 `SANS`；插件 WebView 设置不透明主题底色，消除首帧黑屏。
2. **训练总览**：头部只放统一数据（过题 / 连续 / 今日，固定口径，不再跟随时间窗口——推翻 8E-UI 对应条目）；恢复「点亮 · 下一题 · 成就」进度带；热力图周一开始、自适应分档；难度按平台原生口径（维持 8E-UI），趋势改为中位数 + P25–P75 色带，标签表去掉「均难」与阈值筛选；OJ 指标标签页 + 真实时间轴 Rating 曲线 + 段位色带；去掉横线，统一节标题。
3. **各页修正**：提交单行表格 + 标签别名映射；成就阶位色 OKLCH 重校准；比赛迷你难度柱 + 侧栏底部操作行；算法库校验哈希移入代码区；设置拆出「编辑器」页、「跟随系统」统一排第一。

### Phase 8G：内置主题配色预设（已完成，v0.8.0-rc.0）

2026-12-01 `/grill-me` 规格与排期对齐，详细规格见 [specs/theme-presets.md](./archive/specs/theme-presets.md)。在保持 `<dataDir>/theme.toml` 为单一配置源的前提下，提供 9 套成套浅/深双模式柔和染底预设与全站品牌色联动。按 **8G-1 → 8G-2 → 8G-3** 三步推进：

1. **8G-1：Core 单一配置源与桌面端桥接**：
   - `xcpc-app`（`theme_config.rs`）支持顶层 `preset` 解析、9 套白名单校验与保注释原子写入 `set_theme_preset`（无损保留 `[editor]`、`[radius]` 与手动 `[colors.*]` 覆盖）；
   - `apps/desktop` 暴露 `set_theme_preset` 原生桥接并透传 `preset` 字段，补齐 Rust 单元测试。
2. **8G-2：9 套预设色表、全站品牌色联动与对比度护栏**：
   - `theme.ts` 定义 9 套浅/深柔和染底 + 强调色预设与响应式 `activeThemePalette`（覆盖顺序：底座默认 → 预设 → `theme.toml` `[colors.*]`）；
   - 训练热力图 5 阶、技能树蓝图强调色、成就满阶 IV 徽记与插件 WebView `--xcpc-primary` 改为基于当前主题主色在 OKLCH 中动态派生；
   - 在 `tokens.test.tsx` 固化全部 18 组浅/深色表的 WCAG AA 对比度断言与联动单测。
3. **8G-3：「设置 → 外观」3×3 选择器、双语文档同步与实机验收**：
   - `SettingsView` 外观页落地 3×3 紧凑色块胶囊网格（双色预览环 + 本地化名称 + 点击即时切换 + 自定义覆盖提示），保留「自定义配色…」高级入口；补齐 `zh-CN` / `en` 文案与前端测试；
   - 同步更新 `docs/design-system.md` 与中英双语文档站（`website/docs/`、`website/docs-en/`），跑通全量本地门禁与 Linux 浅/深实机抽检。

**不做**（Phase 8G）：应用内可视化调色盘 / 取色器、工作区级主题覆写、修改 PDF 排版配色。

**不做**（Phase 8 整体）：全局 RPG 经验值/人物等级数值体系、桌面端可视化拖拽式技能树编辑器、技能树/成就插件 QuickJS 脚本钩子、社交排行榜/好友对比/年度海报、混入出题/验题/定稿等创作者指标、初次或后台静默同步弹窗轰炸及礼花粒子动画、将 `luogu`/`nowcoder` 内置进主仓库、跨平台官方难度换算公式、把优先级写入工作区内容文件（`problem.toml` 等）。

## Phase 9：「信息」空间（动态导航、榜单与本地 VP、离线算法百科，已完成，`v0.9.0`）

2026-12-02 `/grill-me` 对齐确认并正式排期，聚焦「信息（Info）」模块完整三期，详细规格见 [specs/info/prd.md](./archive/specs/info/prd.md)、[specs/info/hub.md](./archive/specs/info/hub.md)、[specs/info/board-vp.md](./archive/specs/info/board-vp.md)、[specs/info/wiki.md](./archive/specs/info/wiki.md) 与 [specs/9d-convergence.md](./archive/specs/9d-convergence.md)。9A–9C 已完成并依次发布 `v0.9.0-beta.0`–`beta.2`，2026-12-03 增设 **Phase 9D（全局 UI/UX 收敛）** 统一全部一级空间的共享组件、改版榜单与插件市场入口并收口 9A/9B/9C 遗留，验收通过后统一发布 **`v0.9.0`** 正式版与 `@xcpc-workstation/plugin-sdk` **`v0.5.0`**。

### Phase 9A：资源导航与动态资讯流（已完成，`v0.9.0-beta.0`）

1. **Core 引擎与三层信息源（`crates/xcpc-info`、`crates/xcpc-plugin`）**：
   - 建立用户全局 `<dataDir>/info.db`（SQLite + FTS5 + `PRAGMA user_version` 迁移），实现三层增量刷新（HTTP 304 → SHA-256 → 全量解析 + 指数退避）、单源失败隔离、三级兜底去重、本地站点 favicon 缓存、HTML 安全清洗 → Markdown（外链图片降级占位、XSS 剥离、不发 `Referer`、GBK/GB18030 探测）、单源查询层关键词过滤（已收藏豁免）与收藏永不淘汰策略；
   - 首发完整落地**三层信息源**：Tier-1 原生标准 RSS 2.0 / Atom 1.0 / JSON Feed 1.1、OPML 2.0 导入导出与远程/本地导航清单（TOML/JSON，支持 `grid` / `table` 双布局、站点 `icon` 与可复制/可展开条目字段）；Tier-2 非图灵完备纯声明式 CSS/JSON 提取描述符（`[[declarative_feeds]]`，单次 HTTPS GET、零脚本免信任弹窗）；Tier-3 `PluginCapability::InfoSource`（`[[nav_packs]]` / `[[info_feeds]]` 含可选 `default_exclude_keywords`、QuickJS `fetchInfoFeed` / `fetchInfoNav` 与 `xcpc plugin init --kind info-source`）。
2. **App / CLI / 只读 MCP（`crates/xcpc-app`、`crates/xcpc-mcp`）**：
   - `AppState` 聚合原生源与插件源并支持后台并发刷新；落地 `xcpc info` 源管理（含 `set-filter`）、同步、动态流、导航与 OPML 全套子命令（`--json`）及 4 个只读 MCP 工具（`info_list_sources`、`info_list_items`、`info_get_item`、`info_list_nav`）。
3. **桌面端 UI（`apps/desktop`）**：
   - 左侧导航升级为 7 槽位（新增「信息」`compass` / `Cmd+5`，支持 `workspace.toml` `info = false` 隐藏并顺延后续快捷键）；落地 **`导航 | 动态`** 双视图（默认进入「导航」，左侧按来源分组分类栏、右侧单分类支持网格与表格布局、一键复制与行内详情展开；「动态」为纯净阅读器，支持 `j/k/m/s/o/r` 键盘流）与带内联过滤编辑的 `SourceManagerModal`，遵循全站空态单口径与零导航红点原则。
4. **外部独立插件联调与验收**：
   - 以独立外部第三方插件仓库完成真实生态数据源联调（`xcpc-plugin-xcpc-link`、`xcpc-plugin-acmer-info`、`xcpc-plugin-official-notices`、`xcpc-plugin-junjie-updates`）；完成 9A 的 linux-cua 实机走查、UI 精修（见 [specs/info/9a-polish.md](./archive/specs/info/9a-polish.md)）、文档与双语 `website/` 同步，通过全量本地门禁后切出 **`v0.9.0-beta.0`**。

### Phase 9B：离线看榜与本地 VP 模拟赛（已完成，`v0.9.0-beta.1`）

1. **三大开放协议与榜单缓存（`crates/xcpc-info`、`crates/xcpc-plugin`）**：
   - Core 原生内置 **RankLand（`.srk.json` v0.3.14）**、**XCPCIO 静态协议**（宽容反序列化，编码前直接审计 `board-data` 真实样例）与 **CLICS Contest API**（DOMjudge `/api/v4` 及本地 Contest Package），大体积赛站数据压缩缓存于 `<dataDir>/board_cache/`（支持一键清理）；
   - `info_source` 插件增量扩展 `[[board_sources]]`（`fetchBoardIndex` / `fetchBoardContest`）。
2. **防剧透 5h 本地 VP 与训练联动**：
   - 毫秒级内存榜单重算引擎（支持跟随原比赛 / ICPC / CCPC 2026 赛制、可选 1h 封榜、暂停、`-5m / +5m` 偏移与 `1× / 2× / 5× / 10×` 复盘倍速回放）；
   - 按「做减法」原则移除外部 OJ 自动同步，聚焦零依赖手动记分（置顶本队行格子浮层一键 `+AC` / `+WA`，可改时间/删除）与经典封榜窗口进度条；赛后自动揭榜、生成建议补题顺序与复盘笔记，支持一键原子同步写入当前工作区 `training/logs.jsonl`。
3. **CLI / MCP / UI**：
   - 扩展 `xcpc info board` / `xcpc info vp` 子命令与 3 个只读 MCP 工具（`info_list_boards`、`info_get_board_summary`、`info_list_vp_sessions`）；「信息」顶部分段扩展为 `导航 | 动态 | 榜单`，「榜单」为统一赛站选择器（按年分组、热身赛折叠；详情区「开始 VP」/「查看终榜」），终榜、VP 专注态与赛后复盘共用单列 `#` 排名的同一张表。
4. **验收与发布**：
   - 完成 9B 统一选赛、VP 记分与共享榜表精修及文档站同步，同步修复大规模算法模板列表与 TRD 视图 $O(N^2)$ 扫描性能问题（#5），通过全量本地门禁后切出 **`v0.9.0-beta.1`**。

### Phase 9C：离线算法百科引擎与 `v0.9.0` 正式收口（已完成，`v0.9.0-beta.2`）

1. **纯 Rust 五阶段解析管线与 `TextView` 原生渲染**：
   - 实现容错 `mkdocs.yml` + `zensical.toml` + `literate-nav` 解析与五阶段纯 Rust 管线（Frontmatter 剥离、`--8<--` 防穿越展开、`!!!`/`???`/`???+`/`===` 递归缩进状态机、多行公式规范化、本地配图沙箱与外链图拦截），按 H2/H3 分节输出 NSH `TextViewDocument`（原生 KaTeX 排版、syntect 代码高亮、`alert`/`details`、脚注与联动选项卡）；在本地 `git clone --depth=1` 的 OI-wiki 与 CP-Algorithms 全量仓库通过零 Panic 回归测试。
2. **双层存储、三层混合中文 FTS5 与无感增量同步**：
   - `<dataDir>/wiki_index.db` 落地外部内容 FTS5 `trigram` + 纯 Rust 预切分 CJK Bigram/ASCII 辅助表 + `algo_aliases` 别名直达（按文档聚合与分层排序，禁用 SQL 触发器，由 Rust WAL 事务显式维护），配合 `Stat → Hash → Parse` 与 `snippet_deps` 反向依赖失效追踪；
   - `<dataDir>/info.db`（Schema v7）维护 `doc_uid` + `pack_redirects` 传递闭包，支撑抗重构个人批注（`wiki_notes`）、声明式 `skill_map_file` / `xcpc-skills.toml` 与用户手工技能映射（`user > pack > builtin`）、技能树双向跳转与代码块一键「存为板子草稿」落 `snippets/drafts/`（附回链与 CC BY-SA 4.0 署名）。
3. **`.kpack.tar.zst` 知识包引擎、`knowledge_pack` 插件、渐进式只读 MCP 与桌面端 UI**：
   - `xcpc-plugin` 新增纯声明式 `PluginCapability::KnowledgePack`（`[[knowledge_packs]]`，零 JS、免 `pending_trust`、`64 MiB` 门禁、CC BY-SA / 非商用包 TASL 署名校验）与 `xcpc plugin init --kind knowledge-pack`；落地 `.kpack.tar.zst` 及伴生媒体包 `*-media.kpack.tar.zst` 叠加导入与 `xcpc info wiki` 全套子命令（`mount`、`import-pack`、`list-packs`、`remove`、`sync`、`search`、`toc`、`section`、`pack-build`、`link`、`unlink`）；
   - 上线 5 个渐进式只读 MCP 工具（`wiki_search`、`wiki_get_toc`、`wiki_get_section`、`wiki_get_notes`、`wiki_resolve_skill`）；「信息」顶部分段扩展为 `导航 | 动态 | 榜单 | 百科`（2 栏自适应阅读布局、扩展市场优先入口、管理知识库模态框、正文末尾个人笔记、多标签页、页内查找、`Cmd+K` 单一「百科」分组与 `oi:`/`cp:`/`note:`/`skill:` 前缀直达）。
4. **验收与发布**：
   - 完成 9C 的 linux-cua 实机走查与 UI 精修、首批 3 个官方知识包独立仓库发布（`oi-wiki`、`cp-algorithms`、`xcpc-beginner-guide`），同步收口 `@xcpc-workstation/plugin-sdk` **`v0.5.0`**、`docs/` 与中英双语 `website/` 文档站，通过全量本地门禁后切出 **`v0.9.0-beta.2`**。

### Phase 9D：全局 UI/UX 收敛（已完成，9D-1 `v0.9.0-beta.3`，9D-2 `v0.9.0-beta.4`，9D-3 `v0.9.0-rc.0`，正式版 `v0.9.0`）

2026-12-03 linux-cua 双 profile 实机走查 + 独立审阅 + `/grill-me` 28 项对齐，详细规格见 [specs/9d-convergence.md](./archive/specs/9d-convergence.md)。范围从「信息」空间扩大为全部一级空间，`v0.9.0` 正式版前不新增与收敛无关的业务功能。分三个子阶段、七个本地验收点，只在子阶段末发版：

1. **9D-1 共享骨架（`v0.9.0-beta.3`）**：1a 静态部分，包括一级空间子页面切换统一为 `SpaceTabs`、空态以内嵌面板约 `38%` 处为固定锚点、空态与引导用锚点而有内容页面顶部对齐、`Segmented` 同心圆角与列表行圆角、刷新图标 / 日期字体 / 页头 / 侧栏宽度收敛与 token 扫描，并应用到全部空间；1b 侧栏收起和展开在开始时一次提交宽度、只有侧栏滑动而主区不动（新增 `WithSidebar`，迁移全部列表-详情视图与百科侧栏）。
2. **9D-2 信息专项（`v0.9.0-beta.4`）**：2a 导航表格、百科首页、管理源弹窗、`Cmd+K` 分段过滤与动态列表精修；2b 榜单改为全宽「类型 → 赛季 / 省份 → 比赛」分层浏览，层级与短名由插件契约 `group` / `short_title` 提供（删除标题关键字推断），比赛页不含结果、「开始 VP」与「查看终榜」并列，终榜去掉单元格小卡片、打星显示 `*`、深层页隐藏顶栏源管理并保活；官方榜单源插件同步改为直连 `algoux/srk-collection`；2c 动态阅读器改用 Core 渲染的 `TextView` 并补 KaTeX / 知乎公式识别。
3. **9D-3 插件市场（`v0.9.0-rc.0`）**：3a 新增「设置 → 扩展」统一管理（按 6 类筛选），「工具」空间只负责运行工具；3b 各空间通过共用「获取更多」弹窗就地安装，仓库索引新增 `provides`（`nav` / `feed` / `board`）。`rc.0` 完整做双 profile 实机复测与双语文档站同步，通过全量本地门禁后发布 **`v0.9.0`** 与 SDK **`v0.5.0`**（插件契约变化一次随 SDK 发布）。

**不做**（Phase 9 整体）：在 Core 硬编码第三方站点清单/RSS/榜单 CDN/百科正文、内置通用浏览器或外链网页 iframe、自动拉取正文外链图片、Legado 式 JSON 内嵌任意 JS 规则、原网页正文抓取（Readability）、赛前战力预测 / Elo 排行、重型现场滚榜演出器（Resolver）、代选手向外部 OJ 提交代码、内置 MDX/JSX 编译器、本地编译 TikZ/Graphviz、向量数据库/本地 Embedding、上游百科编辑器或 Git PR、将百科正文塞进 TRD PDF。

## Phase 10：训练、做题、笔记与出题职责收敛（已完成，`v0.10.0-beta.1`–`beta.3`，正式版 `v0.10.0`）

2026-12-04 `/grill-me` 二次对齐确认，规格归档见 [archive/specs/phase-10-training-notes-authoring.md](./archive/specs/phase-10-training-notes-authoring.md)。按「我的 / 外部 / 生产」重划空间职责：

1. **一级导航**：默认 `训练 / 笔记 / 信息 / 算法库 / 出题 / 工具` + 底部 `设置`，用户可在设置「侧栏」小节拖拽排序与开关（各模块分散开关收口于此）；「题库 + 比赛」合并为「出题」（`题库 | 比赛`），题库去掉全部训练状态；「训练 → 比赛日历」移至「信息 → 赛程」；删除「训练 → 题解」。
2. **训练 → 做题**：训练顶栏 `总览 | 做题 | 成长`，做题内 `补题 | 提交`。「补题」按来源平级分组（每场 VP、每个题单、其他）并按最近活动排序，统一 VP 与补题（VP 全部题自动入组、AC 静默入账、未过即待补，「移出」即从该场排除），不显示算法标签；VP 详情页从看榜迁入；VP 题用 `board:<contest>/<题号>` 稳定标识；比赛级 OJ 绑定（`training/bindings.json`）自动核销；状态收敛为 `todo / attempted / ac / upsolved`。
3. **提交**：只读流水 +「只看未通过」+「加入做题」。
4. **笔记（Memos 式）**：一条 memo 一个 `notes/<时间戳>.md`，frontmatter 仅 `created / updated / links`，正文行内 `#tag`；单栏时间流 + 顶部输入框 + 原地编辑，`@` 添加关联；从做题、百科、技能树带上下文筛选跳入；删除 `info.db` 的 `wiki_notes` 与 `notes_md`（不迁移）；`xcpc notes list|show --json` 与 `list_notes / read_note / write_note`。
5. **做减法**：移除「百科代码块存为算法库草稿」与 `snippets/drafts/` 遗留。

## Phase 10.5：纯选手闭环修复与体验收敛（已完成，`v0.10.0-beta.4`，正式版 `v0.10.0`）

2026-12-06 Swarm 全维审计 + `/grill-me` 对齐定稿，规格见 [specs/phase-10.5-competitor-loop-polish.md](./archive/specs/phase-10.5-competitor-loop-polish.md)。在不新增重量级模块的前提下，修掉 Phase 10 暴露的数据/状态硬伤，补齐纯选手高频断链并清理残留的出题人心智：

1. **硬伤与数据一致性修复**：补回 `信息 → 赛程` 顶部同步按钮与首次静默拉取；修复 VP 赛中点 `←` 返回即卸载停表并支持题头直达已绑定 OJ 题面；`analytics.rs` 读取 `training/bindings.json` 消除 VP 绑定题双倍计数；`oj_source` 插件新增可选 `buildContestProblemUrl` 并提示 `M/N` 匹配结果、回填题名与难度；二刷/补队友题尊重晚于 OJ AC 的手动 `todo`/`attempted`；修复题单取消勾选误删做题队列。
2. **训练与 VP 业务闭环**：未补完 VP 组底部新增默认折叠行「赛中已过 N 题」（展开可直接记笔记或改回待补，解决三人组队队友题补题）；保持显式意图不自动灌水，新增「从近期正式赛导入补题」一键建场次组；总览「下一题」优先联动做题队列；`ManualLogModal` 与自定义题单加题支持粘贴 URL 实时离线解析预览。
3. **笔记增强、召回与跨空间对称**：frontmatter 新增可选 `pinned: true` 置顶；保留 Memos 时间流，编辑器补齐 `/` 斜杠命令、左下角 `+`（图片/附件）与右下角「全屏」按钮（全屏支持纯阅读及左右分栏实时预览）；笔记接入 `Cmd+K` 全局搜索并支持卡片 `⋯`「沉淀为算法模板 / 公式卡」；补齐搜索防抖与 `NotesIndex` mtime 缓存、修复散题回跳；算法库补 `<NotesEntry>`、「复制单文件」提至一级按钮、`BundlerModal` 持久化配置。
4. **纯选手上手与心智清理**：新增一键进入默认个人空间（如 `~/XCPC`）；无工作区允许只读浏览 `信息`；新建「刷题训练」工作区自动隐藏「出题」侧栏并惰性创建 `problems/`/`contests/`；`Cmd+K` 与快捷键速查随隐藏「出题」收敛；调整设置项顺序并明示工作区/全局数据边界；提供「选手常用推荐包」一键批量装配（单次权限确认）与官方插件源镜像回退。

## Phase 10.6：全站原生 RichEditor 与 Block Editor 升级（已完成，`v0.10.0-rc.0`，正式版 `v0.10.0`）

2026-12-06 落地验收，规格归档见 [archive/specs/phase-10.6-rich-markdown-editor.md](./archive/specs/phase-10.6-rich-markdown-editor.md)。将全站 Markdown 编辑升级为原生 `<RichEditor>`（ProseMirror / Tiptap）底座并配套升级至 NSH 0.8.1：

1. **按场景分流形态（基于 NSH 官方 Gallery Block editor 示例复用）**：笔记短输入与算法库说明采用**流式 RichEditor**（Typora 风，零左侧边缘噪音）；全屏笔记长复盘与出题题面/题解采用精简 **Block Editor**（基于 `contentLayer` 仅保留左侧 `+` 块插入按钮，去掉 `⋮⋮` 拖拽手柄）。全屏笔记富文本态为居中单栏专注纸面，源码态按需左右分栏预览。
2. **数学公式与 XCPC 专用节点**：行内 `$…$` 点击浮出紧凑 TeX 气泡编辑（零横向跳动），块级 `$$…$$` 原地展开为「TeX + 实时预览」双层块（NSH 原生 KaTeX 零延迟渲染）；完整支持 ```` ```typst ```` 原始块、图片 `{width=NN%}` 快捷调宽、原生表格、`bubbleMenu` 与原生 `suggestion`（`/` 与 `@`）。
3. **一键「富文本 ⇄ 源码」与 `.md` 无损往返**：磁盘坚持 `.md` 单一事实源，工具栏一键切回现有 `<Editor>` 源码态（承接精确行列诊断与 Vim 模式），并建立全量基准题面 Markdown 往返保真测试。

## Phase 11：选手环境辅助、CPH 级做题伴侣、独立 CLI 与赛后复盘 AI（已完成，11A–11E 已发布 `v0.11.0`）

2026-12-06 `/grill-me` 深度对齐定稿，规格见 [archive/specs/phase-11-practice-companion-and-ai-coach.md](./archive/specs/phase-11-practice-companion-and-ai-coach.md)。全链路纯 C++，按 **11A → 11E** 五批打通「编辑器配置与 PCH → 本地做题闭环 → 赛后复盘规划」：

1. **11A 选手环境辅助（`xcpc env`，已完成）**：全局可用（不强依赖工作区），不托管下载编译器，聚焦零维护负担的实用能力——一键生成/刷新 VS Code（`c_cpp_properties`/`launch`/`tasks`/`settings`）与 `clangd`（`compile_flags.txt`/`.clangd`，自动注入本机编译器/`gdb` 路径、`-I snippets` 与 `-DLOCAL`）；基于本机编译器自动管理 `bits/stdc++.h.gch` 预编译头缓存；提供 `xcpc env doctor` 与设置页体检面板（缺工具时给出对应平台安装命令）。
2. **11B 目录分组、通用运行核与独立选手 CLI（已完成）**：一题一目录自包含（`meta.toml`、`main.cpp`、`samples/`、`stress/`），默认落在工作区 `practice/` 下并支持可配置路径模板与平台短名映射（如 `cf/1999/A/`、`atc/abc350/A/`、`luogu/P1001/`、`vp/<场次>/A/`），可选指向外部已有刷题根目录（如 `~/cp`）；从 `xcpc-judge` 抽离无 `problem.toml` 依赖的纯 C++ 运行/对拍核（含 PCH、`stderr` 调试输出分离、`-DLOCAL`、Windows 大栈），落地全局可用的 `xcpc run`、`xcpc stress` 与 `xcpc practice`。
3. **11C CPH 级做题伴侣（做题状态管理 + 小窗，2026-12-07 二次对齐，已完成）**：默认关闭的 Competitive Companion 本地接收器（仅 `127.0.0.1`，默认 `10043`，可配多端口，整场静默批量接题）；「训练 → 做题」的「补题」改为「题目」状态管理（待做 / 已完成 / 全部筛选，本地文件夹只是题目属性），点题打开唯一的做题小窗（元数据、停表、圆形结果标志动效、评测与复制展开后的代码、样例增删改、状态下拉与笔记跳转）；VS Code 以做题根目录打开并提供「跑样例」默认构建任务；设置拆出「做题」导航项、工具链页收敛。对拍界面与代码框不做（对拍推迟远期，CLI 保留）。
4. **11D 赛后复盘与训练规划 MCP + Skill（已完成）**：明确聚焦赛后复盘与规划（不介入做题 Debug），补齐 7 个 MCP 工具（`get_practice_view`、`bind_practice`、`info_get_vp_detail`、`list_training_submissions`、`list_upcoming_contests`、`add_problem_sheet_item`、`set_domain_skill_status`），新增 `xcpc://guides/training-and-vp` 与 `skills/xcpc-training-review/`（并纳入 `xcpc init --with-skills`），同步更新中英双语文档站。
5. **11E 题目难度模型重做（已完成）**：不再替用户决定题目难度，完全由用户自己评价（做完顺手评、批量设难度）。2026-12-07 对齐：5 档命名尺度、训练侧存 `training/difficulty.toml`、题库 `problem.toml` 改为同一尺度、删除跨平台优先级换算，详见 [Phase 11 规格](./archive/specs/phase-11-practice-companion-and-ai-coach.md) §9。

**不做（Phase 11）**：托管下载/安装编译器、GDB 或 `clangd` 及 `PATH` shim、自研 C++ IDE、代选手向外部 OJ 提交代码、多语言运行时/非 C++ 语言支持、做题伴侣本地交互题调试 / 复杂编译档位矩阵 / 题面预览、MCP 本地跑样/对拍工具（注：Phase 12A 按「靠选手自觉、内外工具对称」原则补齐共享 `run_practice` / `stress_practice`）、在主仓库硬编码 `QOJ`/`VJudge` 插件、防剧透主动挑题器、多人 Handle VP 自动同步。

## Phase 12：内置 AI 助手（极简原子工具核、双协议多服务商与全局伴随面板）（已完成 12A–12C 与 UX 审查修复，已发布 `v0.12.0-beta.1`）

2026-12-08 `/grill-me` 深度对齐定稿，详细规格见 [specs/phase-12-builtin-ai-agent.md](./archive/specs/phase-12-builtin-ai-agent.md)。参考 `pi` 的极简低上下文工具心智与 `t8y2/dbx`、`t8y2/motty` 的右侧伴随式交互面板，在不打扰纯手工或外部 MCP/CLI 用户的前提下，按 **12A → 12B → 12C** 三步推进：

1. **12A Core `crates/xcpc-agent`（工具核下沉、双协议流式与会话/Skills 引擎）**：
   - 将原 `xcpc-mcp` 工具分发核与 `guides` 下沉至 `crates/xcpc-agent` 供桌面内置 Agent 与 `xcpc mcp` 100% 对称共用，并补齐本地做题跑样/对拍工具（`run_practice`、`stress_practice`）；
   - 固定 **6 个常驻工具**（`read`、`write`、`edit`、`list`、`load_skill`、`xcpc` 统一网关，全程静态 Schema 保 KV Prompt Cache，基础开销 `~1k tokens`，不开放任意 `bash`），内置 4 套官方 Skills 与 5 篇 Guides 并支持全局 `<dataDir>/skills/`、工作区 `skills/`（含 `.agents/skills/`）同名覆盖及 `AGENTS.md` 自动注入；
   - 基于 `tokio` + `reqwest`（`rustls-tls` + `stream` + `socks`，对齐 `t8y2/dbx` 并通过 `client` feature 与 `xcpc` CLI 隔离）实现 **OpenAI Chat Completions** 与 **OpenAI Responses API（`store: false` 本地无状态维护历史）** SSE 流式客户端，完整支持 0ms 流式硬中断、视觉多模态（用户附图与 `render_page_png` 排版自检回传看图）、思考流（Reasoning）解析、`<dataDir>/ai/ai.toml` + 系统 `keyring`（含环境变量与无钥匙串桌面 `0600` 文件回退）凭据、按工作区分桶的 JSONL 会话存储、早期消息编辑截断重发与 `/compact` 上下文压缩。
2. **12B「设置 → AI」与全局零痕迹总开关**：
   - 落地全局 `aiEnabled` 总开关（支持在「设置 → AI」或右键顶栏 AI 图标随时彻底关闭：关闭后彻底隐藏顶栏入口、快捷键与 `Cmd+K` 词条，零后台开销、零干扰外部 MCP/CLI 用户）；
   - 落地「设置 → AI」页：常用预设服务商种子（OpenAI / DeepSeek / OpenRouter / SiliconFlow / Ollama / 自定义）、协议切换、`keyring` API Key 托管与连通性探测、`/models` 拉取勾选与手动填模型 ID 双通路、模型视觉与思考档位标记及打开 `ai.toml` 入口。
3. **12C 全局右侧伴随 Agent 面板、多模态闭环与文档收口**：
   - 跨全部普通空间（含无工作区浏览态）与沉浸式出版/算法库/TRD 工作室挂载可拖拽调宽的全局右侧并排侧栏（顶栏 `bot` 图标 + `Cmd+J`，不占左侧 `NavRail` 一级槽位，低耦合通过磁盘工作区原子读写与 `notify` 热刷新联动）；
   - 对标 `motty` / `dbx` 落地用户消息气泡、可折叠思考过程、透明工具调用卡片（常驻显示工具参数、状态、耗时与限高可展开输出，内联预览 `render_page_png` 缩略图）、原生 `TextView` 回复正文（KaTeX 公式 + 代码高亮 + 本轮 Token/耗时统计）与底部组合输入盒（`Ask` 只读 / `Agent` 读写零确认切换、模型/思考档位选择、粘贴/选图、`/` Skills 与 `/compact` 菜单、随时硬中断停止）；同步更新中英双语 `website/` 文档。

**不做（Phase 12）**：任意本机 `bash` / Shell 工具、侵入左侧编辑器的 Ghost Text 补全 / `Cmd+I` 行内改写浮窗 / 内联 Diff 审批、通用外部 MCP Client、第三方插件注入自定义 AI Tool、子 Agent 并行编排、内嵌本地 GGUF 推理引擎、第三方订阅 OAuth 登录、原生 Anthropic/Gemini 私有协议、CLI 终端交互式聊天 TUI、独立浮动 AI 窗口或左侧一级导航空间。

## Phase 12.5：`v0.12.0` 全站收敛、跨空间减法与选手主线门面重构（已完成并随 `v0.12.0-rc.0` 发布）

2026-12-08 `/grill-me` 对齐定稿，详细规格见 [archive/specs/v0.12-convergence.md](./archive/specs/v0.12-convergence.md)（五轮实机走查记录见 [archive/specs/v0.12-walkthrough-ux-review.md](./archive/specs/v0.12-walkthrough-ux-review.md)）。以 `v0.12.0` 收口 Phase 10–12 连续演进后的全站体验与对外门面（不做新大模块，保留 `0.x` 做减法自由度），按三步推进：

1. **跨空间减法、AI 视图感知与遗留清理**：「设置」左栏将「侧栏」与「编辑器」并入「外观」分节，并在隐藏「出题」时彻底隐藏「排版」（刷题用户由 12 项减至 9 项）；内置 AI 伴随面板在回合请求层静默注入左侧当前视图定位（零 UI 胶囊、不破系统提示词 KV Cache，直接支持「这道题 / 这个板子 / 这场 VP」指代）；清理已移除的 Vim 模式残留词条与死角。
2. **双画像 × 深浅色 `linux-cua` 全站实机走查**：覆盖「纯刷题选手」与「命题人」双画像、浅/深双主题及 AI 面板并排窄宽压测（`320pt` / `560pt`）；明确缺陷与规范违例直接修复，功能裁剪与交互取舍项列清单拍板。
3. **选手主线优先的 `README` / 双语文档站重构与全套截图换新**：按刷题选手第一受众重排 `README` 与 `website/`（文档站顶栏将「题库与出版 + 题目构建与导出」合并为单一「命题与出版」，前置放大「训练与做题 / 笔记 / 信息中心 / 算法模板与 TRD / 内置 AI」并彻底清除过期特性描述）；定型后用 `linux-cua` 统一重拍全套中英双语截图，并新增「做题与小窗」「笔记复盘」「内置 AI 面板」三组独立双语图，全量过检后发布 `v0.12.0`。

## Phase 13：选手完整链路收敛与跨机零重配（已完成）

2026-12-13 `/grill-me` 评估与逐项对齐定稿并完成全部 4 批落地，详细规格归档见 [archive/specs/competitor-workflow-convergence.md](./archive/specs/competitor-workflow-convergence.md)。以现役高校 XCPC 选手主力为基准，在保持做题小窗极简、OJ 手动同步与个人工作站最小心智的前提下，按 4 批补齐 5 处高杠杆接缝：

1. **P0 工作区个人资产可迁移化（跨机零重配）**：VP 场次与提交记录迁入工作区 `training/vp/<session_id>.json`（含从 `info.db` 一次性非破坏幂等迁移）；个人代码模板支持 `practice/template.cpp` 覆盖全局；路径模板、外观/侧栏偏好、公开 OJ handle、自定义信息源/导航与已装扩展清单收口至工作区 `.xcpc/`（全局 `<dataDir>` 作默认底座，原 `.xcpc/thumbs/` 迁入 `.xcpc/cache/thumbs/`，默认 `.gitignore` 仅忽略 `build/` 与 `.xcpc/cache/`，凭据与重缓存留本机）；新机打开工作区检测缺失扩展并经人工信任门一键补装（CLI 对称提供 `xcpc plugin sync-workspace [--trust]`）。
2. **P1 「快速开始」3 步可跳过一体化新手清单**：空白个人空间首访提供可跳过 3 步清单（1. 推荐扩展包与 OJ 账号 → 2. 外部编辑器与浏览器接题 → 3. 编译器检测与打开第一题）。
3. **P1 做题详情代码回看与模板沉淀**：在做题右栏详情增加折叠只读本地 `main.cpp` 预览与一键「沉淀为算法模板」入口。
4. **P2 5h VP 选赛筛选与就地绑题面**：榜单浏览页新增「仅看未打过」筛选；比赛详情页与赛中 `VpView` 菜单就地支持「关联 OJ 比赛」（赛中记分维持独立手动）。
5. **P2 清理过期 AI Skill 描述**：修正 `skills/xcpc-training-review/SKILL.md` 与工作区模板 `AGENTS.md` 中关于 `run_practice` / `stress_practice` 的过期边界表述。

**不做**：做题小窗加法（桌面对拍 UI、自定义编译参数/警告栏、本地 SPJ/交互题调试、多语言）、后台自动同步 OJ、独立「待复习 / 二刷」状态、三人组队 VP 分工记录、新增「刷题教练」AI Skill。

## 待定与远期（尚未排期）

- **通过 Polygon API 单向推送至 Codeforces Polygon**（设计已对齐，暂不排期，规格见 [specs/backlog/polygon-api-export.md](./specs/backlog/polygon-api-export.md)）：本地单一事实源单向推送与 `[polygon]` 绑定复推（题面受限 TeX 映射、生成器脚本与子任务原生映射、Working Copy 优先与 `--dry-run` 预检）。

- **极简领域化 Git 与离线盲验流转（原 Phase 8，2026-11-29 确认延后至远期）**（规格见 [specs/workspace-vcs-and-handoff.md](./specs/backlog/workspace-vcs-and-handoff.md)）：当前需求边界与交互形态仍不够明确，暂移出近期排期。保留两步方案供后续重评——极薄离线流转（`crates/xcpc-packages` 白名单脱敏盲验包 ZIP 导出与 `xcpc import dir` 单题目录安全合入）与极简领域化 Git 主干闭环（系统 `git` CLI 轻量 wrapper `crates/xcpc-vcs`、顶栏版本状态胶囊与按题归组提交、工作室历史源码 `DiffView` 与安全恢复、只读 MCP 查询），坚持零新增主导航、零新增配置字段，不做 `libgit2`/`gix`、分支管理 UI、三方冲突合并编辑器、历史 PDF 视觉 Diff 与 Git 托管平台 PR API。
- **Vello 预览渲染引擎与 `nsh-gpu` 零拷贝演进（原 Phase 6H，2026-11-28 确认整体延后）**（规格见 [specs/phase-6h-vello-preview.md](./archive/specs/phase-6h-vello-preview.md)）：保留两阶段设计（`xcpc-engine` 可选 feature `vello-preview` 解耦 Sparse Strips 转换器与按页矢量场景缓存 → 接入 `nsh-gpu` `<GpuPageView>` 零拷贝直连，撤掉 512px 分块瓦片与 48 MiB `PIXELS` 缓存）。**重启前置条件**：上游 `longbridge/nsh` 合入 Windows D3D12 `GpuView` 后端且 `nsh-gpu` 与 Vello 对齐同一 `wgpu` 主版本后再统一评估重启。
- **远期（原候选 Phase 3E）：Lemon-like 本地比赛求解器与 XCPC 反作弊审计**（概念 Spec 见 [specs/local-contest-solver-concept.md](./specs/backlog/local-contest-solver-concept.md)，2026-11-24 确认排到远期）：定义开放提交归档协议（`submissions.jsonl` + `codes/`，兼容传统 Lemon 选手目录），Linux 原生轻量沙箱（`bwrap` / namespace + 断网 + 只读工作目录，fail-closed）运行不可信选手代码，支持 ICPC / OI / IOI 赛制与断点续测；引入三道防线反作弊与分层审计模型，产出离线 HTML 成绩单与审计报告、CSV 及 XCPCIO / Resolver 滚榜 JSON。
- **更多社区 OJ 插件**（QOJ / LeetCode / VJudge 等，基于 `oj_source` + `[difficulty]`/`[rating]`/`[oj]` + `credentials` 插件协议按需扩展，无需宿主硬编码）。
- DOMjudge / Hydro 包的导入，以及 FPS / QOJ 包的导入导出。
- 双语并排校对与语义级 Diff。
- 自定义可视化调色器与社区主题分享（9 套内置配色预设已排入 Phase 8G）。
- 打包发布与 1,000+ 题规模的压测。
- Web 版。
- 题目包的更多语言（Python 等，经 `Language` 层加入）。
- 预览性能的遗留项（2026-11-20 的优化之后，延迟已经感知不到；矢量 GPU 预览已延后至本节等待上游稳定）：
  - 100 页以上的文档每次编辑的增量编译要 45ms 以上：看 Typst 能否只从改动的那页往后重新分页，或者整本预览时只编译当前题（单题聚焦预览）。

## 备选路线：真 TeX + rtex（已验证，暂不采用）

[realtime-tex（rtex）](https://github.com/HenryXiaoYang/realtime-tex) 在常驻的 LuaLaTeX 进程里只重排正在编辑的段落，输出与 LuaLaTeX 逐点一致。2026-11-20 用 `contest-zh` 用例和 rtex v0.0.7 做了验证：

- 参考模板（ctexart + `fontset=founder` + olymp.sty）可以用 LuaLaTeX 编译，页数与基准一致。但 **LuaLaTeX 和 XeTeX 基准之间也差 1–6bp**，与 Typst 版的差距同一量级。采用这条路线时，基准要改为同一模板的 LuaLaTeX 输出。
- rtex 接管后，5 页的页面显示列表都与 PDF 一致。但 olymp 的 `problem` 环境把整道题包成一个未知环境，**可实时更新的段落为 0**。把正文移出 `problem` 后，中文段落、行内公式和列表都能实时更新：一次编辑约 1.4ms，字形与完整编译一致。`\InputFile` 这类章节宏仍然要等后台编译。
- 换页或行数变化要等后台完整编译，5 页约 2.1s；冷启动约 0.9s。依赖 TeX Live（这次试验的环境有 5 GiB，可以裁剪）。宿主要自己绘制字形坐标列表，其中 CM Type1 数学字体没有字形索引，需要额外处理。

暂不采用的原因：

- Typst 版已经达到「看起来一样」，对 10–30 页的比赛，整份增量编译约 25ms，速度已经够用。
- 切换要推翻三项已确认的决定：只用 Typst 生成 PDF、Markdown → Typst 的转换方式、引擎设计。题面结构也要改，不能再整道题包在 `problem` 里。
- rtex 还很早期，API 不稳定。

如果 Typst 逼近模板的维护成本明显上升（比如题解册、复杂版式），按以上数据重新评估。
