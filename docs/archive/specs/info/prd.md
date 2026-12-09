# 产品需求文档（PRD）：「信息」空间（Info Hub Phase 1–3）

> 版本：v1.0（2026-12-02，融合两轮独立生态调研与边界对齐结论）  
> 关联规格：
> - Phase 1-Lite（动态与导航）：[info-hub.md](./hub.md)
> - Phase 2（榜单与本地 VP）：[info-board-vp.md](./board-vp.md)
> - Phase 3（离线算法百科）：[info-wiki.md](./wiki.md)  
> 关联调研：
> - 资讯、导航、看榜与 VP 调研：[info-hub-ecosystem-research.md](../../../research/info-hub-ecosystem-research.md)
> - 离线算法百科与知识包调研：[info-wiki-ecosystem-research.md](../../../research/info-wiki-ecosystem-research.md)

---

## 1. 背景与产品定位

XCPC 选手在日常刷题、组队模拟赛与区域赛备赛中，高频依赖分散在十余个外部网站的信息与工具（赛事公告、选手博客、OJ/榜单/群组导航、历年赛站榜单、5h 模拟赛 VP、OI-wiki / CP-Algorithms 算法百科）。浏览器书签与多标签页存在**入口碎片化、无离线可用性、阅读受噪音干扰、以及与本地训练/技能树/算法库/AI 助手完全割裂**四大痛点。

**「信息（Info）」空间**作为 XCPC Workstation 新增的独立一级导航槽位（位于「训练」与「工具」之间，图标 `compass`，快捷键 `Cmd+5`，支持 `workspace.toml` 中 `info = false` 隐藏），以**用户全局资产（`<dataDir>/info.db`）**为底座，分三期演进为 **`动态 | 导航 | 榜单 | 百科`** 四段式本地优先信息中枢。

---

## 2. 核心设计原则与明确不做

### 2.1 核心原则
1. **本地优先、离线可用**：已同步的动态正文、导航目录、赛站榜单与挂载的算法百科全部本地缓存/索引，断网、高铁或封闭集训机房均可毫秒级使用。
2. **零 Core 硬编码第三方内容**：主程序不内置硬编码精选导航集、默认 RSS 列表、榜单 CDN 域名或百科词条正文；官方开箱内容统一以可启停、可独立热更的官方插件或本地挂载形态提供。
3. **日常零打扰**：左侧导航不放未读红点与数字角标；后台按缓存 TTL 静默刷新，单源报错静默落库不弹窗打断写作与做题。
4. **安全与合规默认收紧**：WebView 保持 `hosts = []` 禁外网；阅读器不自动拉取外链图片；源地址强制 `https://`；纯声明式包零脚本免弹窗，脚本插件强制 `pending_trust` 与 `domains` 白名单；严格遵守 CC BY-SA 4.0 / AGPL-3.0 / CC BY-NC-SA 4.0 许可边界；MCP 全程严格只读。

### 2.2 明确不做（Non-Goals）
- 不内置通用浏览器或外链网页 iframe；
- 不做 Legado 式「JSON 内嵌任意 JS」高危抓取规则；
- Phase 1 不做原网页正文抽取（Readability）、云同步或高频轮询；
- 不重做 `xcpc-sight` 类强人工治理的赛前战力预测与名额盘点（止步于导航外链）；
- 不内置完整 MDX/JSX 编译器、本地 TikZ/Graphviz 编译、向量数据库/本地 Embedding、上游百科编辑器/Git PR、全书 PDF 导出或在线评论区同步；
- 不把百科正文直接塞进 TRD PDF 出版物。

---

## 3. 优先级与三期路线图

| 期次 | 顶部分段增量 | 核心价值与战略定位 | 首批官方配套 |
| :--- | :--- | :--- | :--- |
| **Phase 1-Lite** | `动态 \| 导航` | 快速搭建「信息」槽位、SQLite 缓存、三层源扩展机制与零打扰阅读底座，主动做减法不恋战 | ① `official-xcpc-starter-pack`（纯声明式免弹窗启航包）<br>② `official-xcpc-core-feeds`（窄白名单 QuickJS 动态源） |
| **Phase 2（P0 护城河）** | `+ 榜单` | 打造相对网页工具不可替代的桌面端护城河：三大开放协议离线看榜 + 防剧透 5h 本地 VP（统一赛站选择器 + 置顶行记分浮层 + 封榜进度条）+ `training/logs.jsonl` 复盘闭环 | ③ `rankland-index`（目录发现插件，不打包 AGPL-3.0 数据） |
| **Phase 3** | `+ 百科` | 本地 Git 直挂 + `.tar.zst` 纯声明式知识包，纯 Rust 解析 + 三层中文 FTS5 + 技能树/算法库/渐进式只读 MCP 全链路闭环 | 本地直挂 OI-wiki / CP-Algorithms + 纯声明式 `kpack` 打包器 |

---

## 4. 分期功能需求清单

### 4.1 Phase 1-Lite：动态资讯流与资源导航

- **FR-101 列表-详情纯净阅读器**：左侧条目列表（未读 `6pt` 品牌色圆点、标题、来源、相对时间、收藏星标），右侧原生渲染清洗后的 Markdown（标题、列表、表格、代码块带复制按钮、数学公式）；外链图片降级为可点击占位块不自动拉取；支持 `j`/`k`/`m`/`s`/`o`/`r` 键盘流。
- **FR-102 三层源扩展与工程防坑**：
  - Tier-1 原生标准 RSS 2.0 / Atom 1.0 / JSON Feed 1.1 + OPML 2.0 导入导出 + 远程/本地导航清单（TOML/JSON）；
  - Tier-2 非图灵完备纯声明式提取描述符（单次 HTTPS GET + `html`/`json` CSS/路径映射，免信任弹窗）；
  - Tier-3 QuickJS `info_source` 插件（`[[nav_packs]]` / `[[declarative_feeds]]` / `[[info_feeds]]`）；
  - 三层增量刷新（HTTP 304 → SHA-256 哈希 → 全量解析 + 指数退避）、三级兜底去重键（`guid` → 去追踪参数规范化 `link` → 标题/内容哈希）、不发 `Referer`、HTML 相对路径按 Base URL 绝对化、GBK/GB18030 编码探测；已收藏条目永不自动淘汰。
- **FR-103 资源导航与轻量定制**：多源聚合目录、即时搜索与分类过滤、高频入口置顶、个人常用链接增删改；无源时遵循全站统一空态单口径。
- **FR-104 CLI 与只读 MCP**：`xcpc info` 全套子命令（`--json`）+ 4 个只读 MCP 工具（`info_list_sources`、`info_list_items`、`info_get_item`、`info_list_nav`）。

### 4.2 Phase 2：离线看榜与本地 VP 模拟赛

- **FR-201 三大开放协议离线看榜**：Core 原生内置 **RankLand（`.srk.json` v0.3.14）**、**XCPCIO 静态协议**（宽容反序列化兼容历史方言）与 **CLICS Contest API**（DOMjudge `/api/v4` 及本地包）；`rank.iccpc.cn`/CSGOJ、CF Gym、QOJ、牛客统一隔离在 QuickJS `info_source` 插件层；毫秒级过滤学校/队伍/分组、查一血与金银铜奖牌线。
- **FR-202 统一选赛与防剧透 5h 本地 VP**：「榜单」只有一个赛站选择器（按年分组、热身赛折叠），详情区提供「开始 VP」与「查看终榜」两个动作，终榜仅在主动查看时加载；终榜/VP/复盘共用一张表（单列 `#`，「仅正式队」切换为正式队排名）；VP 按经过时间实时重算排名与过题率，配备封榜窗口进度条，「选项」菜单可切换赛制（跟随原比赛 / ICPC / CCPC 2026）与 1h 封榜（`usesFreeze`），`⋯` 菜单提供倍速与 ±5 分钟校正。
- **FR-203 零依赖手动记分**：点置顶本队行的题目格子（或按题号键）弹出浮层一键 `+AC` / `+WA`，浮层内可改时间与删除误触，彻底脱离外部 OJ 自动同步，保持轻量离线闭环。
- **FR-204 复盘与「训练」可控联动**：结束后自动揭榜、按真实过题率生成建议补题顺序（复盘笔记自 Phase 10 起在「笔记」空间）；永久保存在用户全局历史中，支持一键同步写入当前工作区 `training/logs.jsonl`（不污染无关工作区）。
- **FR-205 CLI 与只读 MCP 扩展**：`xcpc info board` / `xcpc info vp` 子命令 + `info_list_boards`、`info_get_board_summary`、`info_list_vp_sessions` 三个只读 MCP 工具。

### 4.3 Phase 3：离线算法百科引擎

- **FR-301 本地直挂一等公民 + `.tar.zst` 知识包**：直接挂载本地 `git clone --depth=1` 的 OI-wiki / CP-Algorithms / 个人笔记仓库；支持导入纯声明式 `.kpack.tar.zst`（`64 MiB` 门禁超限自动拆媒体包、CC BY-SA 4.0 TASL 四要素署名、严禁混编 CC BY-NC-SA 4.0 的 USACO Guide）。
- **FR-302 纯 Rust 五阶段零运行时解析**：容错 `mkdocs.yml`（丢弃 `!!python/...`、`!ENV`，支持 `literate-nav`）+ `--8<--` 安全展开（防穿越、禁 URL 拉取）+ 递归缩进状态机处理 `!!!`/`???`/`???+`/`===` + `mitex` 兼容 Preamble 与逐公式独立降级 + 本地配图沙箱与外链图拦截。
- **FR-303 三层混合中文全文检索与无感增量同步**：`algo_aliases` 别名/标题瞬时路由 + 外部内容 FTS5 `trigram`（禁用 SQL 触发器，Rust WAL 显式事务维护）+ 纯 Rust 预切分 CJK Bigram/ASCII 辅助表；增量同步执行 `Stat → Hash → Parse` 与 `snippet_deps` 反向依赖失效追踪；支持 Zeal/Dash 风格 `Cmd+K` 前缀直达（`oi:`、`cp:`、`note:`、`skill:`）。
- **FR-304 抗重构三方联动**：`<dataDir>/info.db` 维护逻辑 `doc_uid` + `pack_redirects` 传递闭包，确保上游搬迁时 `skill_wiki_links` 不失联（个人笔记 Phase 10 起改存工作区 `notes/`）；代码块支持「一键存为板子草稿」落 `snippets/drafts/` 并自动附带回链与 CC BY-SA 署名；提供 5 个渐进式只读 MCP 工具（`wiki_search`、`wiki_get_toc`、`wiki_get_section`、`wiki_resolve_skill`）按 H2/H3 切片治理上下文窗口。

---

## 5. 非功能与质量门禁

- **性能**：界面切换零闪白；百科与动态检索 `< 30 ms`；500 队 × 5000 发提交榜单全量重算 `< 5 ms`；耗时 `< 150 ms` 操作不展示 loading。
- **存储隔离**：动态/导航/VP 历史/个人批注/技能映射存 `<dataDir>/info.db`；大体积赛站榜单压缩缓存存 `<dataDir>/board_cache/`（支持一键清理）；百科只读索引存 `<dataDir>/wiki_index.db`（可随时从上游重建），物理杜绝对上游目录的任何回写。
- **双语与设计系统**：完整支持 `zh-CN` / `en` 双语，严格遵守 [design-system.md](../../../design-system.md)（内嵌面板无嵌套卡片、数字 `tabular-nums`、空态单口径、克制细线）。
