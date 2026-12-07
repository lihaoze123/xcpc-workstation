# 规格：离线算法百科引擎（Offline Wiki & Knowledge Packs，Info Hub Phase 3）

> 状态：设计已对齐，排期在 [info-hub.md](./hub.md)（Phase 1：`动态 | 导航`）与 [info-board-vp.md](./board-vp.md)（Phase 2：`榜单`）之后的第三阶段。  
> 关联文档：统一需求文档 [info-prd.md](./prd.md)、深度调研 [info-wiki-ecosystem-research.md](../../research/info-wiki-ecosystem-research.md)。

本规格在「信息」空间中扩展第四个顶部分段 **`百科`**（`动态 | 导航 | 榜单 | 百科`），在不引入 Python / MkDocs / Node 运行时且不原创维护正文的前提下，将 OI-wiki、CP-Algorithms 与个人算法笔记仓库转化为离线毫秒级可检索、可批注、并与技能树、算法库、只读 MCP 全链路联动的本地参考书。

---

## 1. 定位与边界

### 1.1 目标

1. **双轨内容接入（本地直挂为一等公民）**：
   - **本地 Markdown / `mkdocs.yml` 目录直挂（一等公民）**：直接挂载用户本地 `git clone --depth=1` 的 OI-wiki、CP-Algorithms 或个人笔记目录，零拷贝、零文件侵入、`git pull` 后增量秒级同步。
   - **纯声明式 `knowledge_pack` 插件**：零 JS、免 `pending_trust` 信任弹窗，采用 `.tar.zst` 固实压缩与 `64 MiB` 门禁（超限自动拆分媒体伴生包），附带 CC BY-SA 4.0 TASL 署名元数据与可选 `skill_nodes` 映射表。
2. **纯 Rust 零外部运行时解析**：基于现有 `pulldown-cmark` + `mitex` + `rusqlite`（FTS5）完成 `mkdocs.yml` / `literate-nav` 解析、OI-wiki 高频静态语法子集渲染与本地数学公式渲染，离线毫秒级首屏。
3. **中文算法场景三层混合检索**：规避 SQLite FTS5 `unicode61` 中文零召回与 `trigram` 最短 3 字符盲区，以「竞赛别名/标题直达 + 外部内容 `trigram` + 纯 Rust 预切分 CJK Bigram/ASCII 无内容辅助表」实现 1 字符到长句全覆盖。
4. **抗重构三方联动**（个人笔记自 Phase 10 起统一在「笔记」空间，落盘工作区 `notes/`，词条页尾只留「记一笔 / 笔记 N」入口，见 [phase-10-training-notes-authoring.md](../../archive/specs/phase-10-training-notes-authoring.md) §4）：通过逻辑 `doc_uid` + `pack_redirects` 传递闭包抵御上游目录重构；双向打通「训练 → 成长」技能树、`snippets/drafts/` 一键存板子草稿（含署名）与 4 个渐进式只读 MCP 工具。

### 1.2 明确不做（Non-Goals）

- **不在 Core 原创或硬编码任何第三方百科正文**；
- **不内置完整 MDX / React / JSX 编译器**（USACO Guide 受 CC BY-NC-SA 4.0 限制，严禁官方打包或与 CC BY-SA 混编，仅对本地直挂提供 Frontmatter 提取与纯文本降级可读）；
- **不本地动态编译 TikZ / LaTeX / Graphviz / PlantUML**（渲染仓库预置 SVG/PNG，`.tex` 源码按代码块展示）；
- **不引入向量数据库或本地 Embedding 模型**；
- **不做上游所见即所得编辑器或内置 Git PR 工作流**（绝不回写上游目录）；
- **不做全书 PDF 排版导出、不把百科正文塞进 TRD PDF、不接入 Giscus 在线评论区、不自建中心化包服务器**；
- **不自动拉取正文外链图片**（严格拦截 `http://`/`https://` 图片并替换为离线占位卡）。

---

## 2. 信息架构与交互体验

- **顶部分段**：`动态 | 导航 | 榜单 | 百科`（仍归属左侧「信息」槽位，不新增一级导航）。
- **主界面骨架**：左侧树状目录（可折叠；阅读栏不足 560pt 时收起，展开后浮在正文上方）+ 正文阅读区（共享内嵌面板，1px `--border-subtle` 分隔，无嵌套卡片）。不设右侧面板：关联技能与算法库入口在标题下方一行，正文末尾是「记一笔 / 笔记 N」入口（Phase 10），署名页脚之后是上一篇 / 下一篇（见 [9c-polish.md](./9c-polish.md) S-2、P-3、P-13）。
- **高效键盘流（对标 Zeal / Dash / DevDocs）**：
  - 全局命令栏（`Cmd+K`）支持包前缀直达语法：`oi:线段树`、`cp:dinic`、`note:模逆元`、`skill:graph.flow`；
  - 支持多标签页（`Cmd+T` / `Cmd+W`，两个以上标签才显示标签栏）、页内查找（`Cmd+F` / `/`，浮层，`Enter` / `Shift+Enter` 跳转）、上一篇 / 下一篇（`[` / `]`）、面包屑（祖先）跳转与深浅色统一排版。
- **空态单口径**：尚未安装或挂载任何知识库时，全幅光学居中展示单一 `EmptyState`（主操作「获取知识包」直达 `knowledge_pack` 筛选目录，次操作「挂载本地目录」，Phase 9D §4.6）。知识库的同步、重新定位、移除与离线知识包导入在空间工具栏的「管理知识库」中完成；来自插件的知识库标注「扩展」来源并在扩展页管理启停/卸载。

---

## 3. 内容源规范与版权合规

### 3.1 `mkdocs.yml` / `literate-nav` 容错解析

- 放弃对整份 `mkdocs.yml` 的强类型反序列化，在 YAML 事件流层拦截并忽略 `!!python/name:...`、`!ENV` 等 Python 专有标签，仅保留 `!relative` 路径标记并提取 6 项声明式字段：`site_name`、`docs_dir`、`nav`、`copyright`、`repo_url`、`pymdownx.snippets.base_path`（同步兼容未来 `zensical.toml`）。
- 当 `mkdocs.yml` 不含 `nav:` 且文档根目录存在 `navigation.md`（或 `SUMMARY.md`）时，自动回退至 Markdown 无序列表导航解析（原生适配 CP-Algorithms `literate-nav`）。

### 3.2 纯声明式 `knowledge_pack` 清单与分发规范

- 归档格式统一采用 **`.tar.zst`**（充分利用跨文件冗余，放弃 `.zip`）；打包 CI 强制执行 **`64 MiB` 单包体积门禁**，超限时自动将大体积位图拆分为可选伴生包（如 `oi-wiki-media.kpack.tar.zst`），保持相对路径映射不变。
- `pack.toml` 仅允许声明只读元数据：`pack_id`、`name`、`version`、`upstream_repo`、`license`、可选 `attribution`（CC BY-SA 4.0 强制要求 TASL 四要素：`title`、`author`、`source`、`license_url`；MIT 等非 CC BY-SA 协议可省略）、`layout_flavor`（`mkdocs | literate_nav | flat_dir`）、`docs_dir`、`snippets_base_paths`、`redirects_file`、可选 `skill_map_file`、文件 SHA-256 校验表 `files`（兼容 `files_sha256`）与伴生媒体包 `companion_media_pack` / `companion_media_sha256`（兼容 `media_companion`）；**禁止任何脚本、模板覆写或远端拉取指令**，免 `pending_trust` 弹窗。超 64 MiB 拆出的 `*-media.kpack.tar.zst` 内置 `media.toml`（`pack_id`、`version`、`files`），支持同目录自动叠加或事后单独导入叠加（`plugin_pack` 落盘至独立 `<dataDir>/wiki_media/<pack_id>`，插件升级与临时禁用均不丢图）。
- **合规硬红线**：
  - 所有公开分发的 CC BY-SA 4.0 知识包必须在 `pack.toml`、包内 `LICENSE` 与词条页脚固定展示 TASL 署名，保留第三方配图单独署名行，且不施加任何 TPM/DRM；
  - 对附带 SATA 条款的 OI-wiki，优先引导本地 `git clone --depth=1` 直挂；若以知识包分发，在包详情与页脚显式致谢全体作者并提供 GitHub Star 跳转入口；
  - 严禁将 CC BY-NC-SA 4.0 的 USACO Guide 与 CC BY-SA 4.0 知识库混编或官方托管分发。

---

## 4. 纯 Rust 五阶段解析管线

在 `pulldown-cmark`（0.13.x，`ENABLE_TABLES | ENABLE_FOOTNOTES | ENABLE_STRIKETHROUGH | ENABLE_TASKLISTS | ENABLE_MATH | ENABLE_GFM`）外围构建确定性五阶段管线：

1. **Frontmatter 严格剥离**：仅在字节偏移 0 处匹配成对 `---` YAML 头部，抽取 `title`、`tags`、`redirects`、`prerequisites`，防止误吞正文分割线。
2. **`--8<--` 预处理安全展开**：在块级与围栏代码块解析**之前**逐行扫描（兼容 OI-wiki 将 `--8<--` 写在 ```` ``` ```` 内部的习惯）；支持单行、多文件块（`;` 注释行）、行号区间（`file.cpp:1:5,8:9`）与命名区间（`--8<-- [start:name]` / `[end:name]`），正确剥离 `;--8<--` 字面转义；维护 `visited_stack` 与最大递归深度 `8`；**无条件禁用 URL 拉取**，所有路径经 `canonicalize()` 严格断言落在 `pack_root`（或白名单 `base_path`）子树内。
3. **Admonition 与 Tabbed 递归缩进状态机**：严禁正则；在非围栏代码块状态下匹配 `!!!` / `???` / `???+`（兼容 OI-wiki `???+note` 无空格写法）与 `=== "标签"`，收集空行与缩进 ≥4 空格（或 1 Tab）的行，剥离一层缩进后递归解析；相邻 `===` 自动聚合为单一选项卡组，仅叶子普通 Markdown 交由 `pulldown-cmark`。
4. **数学公式定界符归一化与 `mitex` 容错隔离**：
   - 在非代码块区间将 `\(...\)` / `\[...\]` 规范化为 `$...$` / `$$...$$`，忽略 `\$` 并防范跨空行未闭合 `$`；
   - 跨行的 `$$ … $$` 合并为一行（防止公式中只有 `=` / `-` 的行被当作 setext 标题或列表）；
   - 阅读器的排版由 NSH `TextView` 内置的 KaTeX 引擎（ratex，`nsh-base` 的 `math` feature）同步完成，零外网、零 JS 数学引擎；`mitex` 转换只用于索引期的诊断（`math_diagnostics`）；
   - **逐公式独立降级**：单条公式无法排版时原地显示源码，绝不阻断整篇词条（见 [9c-polish.md](./9c-polish.md) S-1）。
5. **事件流重写与禁外网沙箱**：
   - 捕获 H1/H2/H3 标题并按兼容 `uslugify` 规则生成中文锚点，同时产出目录树与 MCP 章节切片；
   - 站内相对 `.md` 链接重写为 `xcpc-wiki://<pack_id>/<canonical_doc>#<anchor>` 并透明跟踪 `pack_redirects`；
   - 包内静态图片经路径防穿越验证后映射为 `xcpc-asset://<pack_id>/<rel_path>`；**拦截全部 `http://`/`https://` 外链图片**，改写为 `xcpc-blocked:<url>` 占位（阅读器显示「外部图片未加载」，可在浏览器中打开）；
   - 阅读器文档由 `wiki_render` 在取文档时从处理后的 Markdown 生成：`TextViewDocument` 块按 H2/H3 分节，提示块映射为原生 alert / disclosure，选项卡组为自定义节点。
   - 原始 HTML 仅白名单放行安全表格、`<br>`、`<details>`/`<summary>`、`<sup>`/`<sub>`，剥离 `<script>` 与历史 MathJax 2 标签。

---

## 5. 双层存储、三层混合 FTS5 检索与增量索引

### 5.1 双层 SQLite 存储隔离

- **只读包索引库**（`<dataDir>/wiki_index.db`，可随时从上游重建）：存 `pack_files`、`wiki_chunks`（按 H2/H3 切块，附带 `heading_path`、`parent_intro_chunk_id`、`est_tokens`、`code_languages_json`）、`snippet_deps`（`--8<--` 反向依赖表）与两张 FTS5 索引表。
- **用户私有数据**（`<dataDir>/info.db`，永不回写上游目录）：

```sql
-- 1. 逻辑词条身份注册表（抗上游目录重构）
CREATE TABLE wiki_doc_registry (
    doc_uid             TEXT PRIMARY KEY,
    pack_id             TEXT NOT NULL,
    current_rel_path    TEXT NOT NULL,
    title_norm          TEXT NOT NULL,
    first_h1            TEXT NOT NULL DEFAULT '',
    content_fingerprint TEXT NOT NULL,
    status              TEXT NOT NULL DEFAULT 'active' -- active | orphaned
);

-- 2. 上游重定向传递闭包表
CREATE TABLE pack_redirects (
    pack_id       TEXT NOT NULL,
    old_rel_path  TEXT NOT NULL,
    new_rel_path  TEXT NOT NULL,
    source        TEXT NOT NULL, -- oiwiki_file | cp_stub | frontmatter
    PRIMARY KEY (pack_id, old_rel_path)
);

-- 3. 技能树 N:M 双向映射表
CREATE TABLE skill_wiki_links (
    skill_node_id   TEXT NOT NULL,
    pack_id         TEXT NOT NULL,
    target_doc_uid  TEXT NOT NULL REFERENCES wiki_doc_registry(doc_uid),
    fallback_path   TEXT,
    anchor_hint     TEXT,
    link_kind       TEXT NOT NULL DEFAULT 'primary', -- primary | reference
    origin          TEXT NOT NULL DEFAULT 'builtin', -- builtin | user
    PRIMARY KEY (skill_node_id, target_doc_uid)
);

-- （原 4. wiki_notes 个人批注表已于 Phase 10 删除，笔记改存工作区 notes/）
```

### 5.2 三层混合中文全文检索（零 FFI、零词典依赖）

1. **第一层（`< 1 ms` 标题/标签/别名直达）**：B-Tree 标题索引 + 内置可扩展 `algo_aliases` 竞赛同义词表（如 `DP` → 动态规划、`AC` → AC 自动机、`BIT` → 树状数组、`SAM` → 后缀自动机、`主席树` → 可持久化线段树）。
2. **第二层（外部内容 FTS5 `trigram` 主正文索引）**：`chunks_fts_trigram USING fts5(heading, body, code, content='wiki_chunks', content_rowid='id', tokenize='trigram')`，配合 BM25 列权重（`5.0, 1.0, 0.5`）精准覆盖所有 `≥ 3` 字符中英文与代码子串。
3. **第三层（纯 Rust 预切分无内容 FTS5 辅助表）**：Rust 扫描器在入库前切出小写 ASCII 词元（保留 `dp`/`ac`/`sa`）+ 连续汉字 2-gram（`二分`/`数论`/`割点`）+ 标题 1-gram（`树`/`图`/`流`），写入 `chunks_fts_short USING fts5(tokens, content='', tokenize='unicode61')`，覆盖 `1–2` 字符全文召回，与第一层通过加权 RRF 融合排序。

> **索引一致性硬规范**：禁用外部内容 FTS5 表的隐式 SQL 触发器（防自更新失步），全部由 Rust Core 在单个 WAL 事务（`BEGIN IMMEDIATE`）内显式执行 FTS5 `'delete'` + 数据替换 + 新行写入。

### 5.3 四步秒级无感增量同步

1. **三层短路（`Stat → Hash → Parse`）**：并发扫描目录（跳过 `.git`/`node_modules`），`(rel_path, mtime_ns, byte_size)` 未变直接跳过；变动文件校验内容哈希（SHA-256），仅内容真变才进入解析；
2. **`--8<--` 反向依赖失效**：维护 `snippet_deps(pack_id, target_rel_path, consumer_doc_path)`，任意被引用源码变动自动标脏所有关联 `.md`；
3. **逻辑身份继承**：检测到删+增时，依次查询 `pack_redirects` 与 `(title_norm, content_fingerprint)` 自动继承原 `doc_uid`，彻底删页时将其注册项标为 `orphaned` 保留身份（技能映射不失联）；
4. **空闲温和合并**：单事务原子提交后，空闲窗口异步执行 `INSERT INTO chunks_fts_trigram(chunks_fts_trigram) VALUES('merge', 16)`。

---

## 6. 三方联动与只读 MCP 协议

### 6.1 技能树与算法库双向联动

- **技能树联动**：百科页头展示关联 `skill_node_id` 及其当前工作区 0–100 熟练度，并支持内联「+ 关联技能」与解除 `origin = "user"` 绑定；「训练 → 成长」技能节点右侧面板点击一键跳转对应离线词条，并支持在「百科」区块直接「+ 关联词条」与解除 `origin = "user"` 绑定，实现双向闭环。
- **算法库 `snippets/` 联动**：
  - 百科 → 算法库：自动识别 `--8<--` 外联源码、CP-Algorithms `{.cpp file=...}` 与 `=== "C++"` 代码块，提供「存为板子草稿」操作，写入当前工作区 `snippets/drafts/` 并在文件头自动附带 `skill_node_id`、`xcpc-wiki://` 回链、上游 URL 与 CC BY-SA 4.0 署名声明；
  - 算法库 → 百科：查看 `snippets/` 模板时按 `wiki_ref` 或 `skill_node_id` 一键分屏唤起对应离线百科与个人批注。

### 6.2 渐进式只读 MCP 工具（5 个）

全部严格只读，按 H2/H3 切块并附带祖先面包屑与 H1 符号定义引言块，控制 Agent 上下文窗口：

| 工具名 | 核心参数 | 返回与上下文控制策略 |
| :--- | :--- | :--- |
| `wiki_search` | `query`、`pack_id?`、`skill_node_id?`、`limit`（默认 8） | 仅返回轻量元数据与 ≤180 字摘录（`doc_uid`、`title`、`heading_path`、`section_id`、`est_tokens`），**严禁返回全文** |
| `wiki_get_toc` | `doc_uid` | 返回标题、许可署名、关联 `skill_nodes` 及完整 H2/H3 大纲（含每节 `est_tokens` 与 `code_languages`） |
| `wiki_get_section` | `doc_uid`、`section_id`、`include_intro?`（默认 `true`）、`code_lang?`（如 `"cpp"` / `"none"`）、`max_chars?` | 按需返回单节正文；支持按语言过滤多语言选项卡或仅拉数学推导，严控 Token 上限 |
| `wiki_resolve_skill` | `skill_node_id` | 从技能节点一站式返回关联百科章节大纲与本地 `snippets/` 模板路径 |

---

## 7. CLI 与分阶段里程碑

### 7.1 CLI 扩展（`xcpc info wiki`）

```bash
xcpc info wiki mount <local-dir> [--name <name>]
xcpc info wiki import-pack <file.kpack.tar.zst>
xcpc info wiki list-packs [--json]
xcpc info wiki sync [<pack-id>]
xcpc info wiki search <query> [--pack <id>] [--json]
xcpc info wiki toc <doc-uid> [--json]
xcpc info wiki section <doc-uid> <section-id> [--lang cpp] [--json]
xcpc info wiki pack-build <source-dir> --out <dir>   # 纯声明式 kpack 打包与 64 MiB/TASL 门禁校验
xcpc info wiki link <skill> <doc-uid> [--anchor <id>] [--kind primary|reference]
xcpc info wiki unlink <skill> <doc-uid>              # 移除用户手工绑定的技能关联（origin = "user"）
```

### 7.2 实施里程碑

- **M1（解析器内核与本地直挂闭环）**：完成容错 `mkdocs.yml` + `literate-nav` 解析、五阶段纯 Rust Markdown 管线（`--8<--`、`!!!`/`???`/`???+`/`===`、`mitex` Preamble 与逐公式降级、防穿越与外链图拦截），并在本地 `git clone --depth=1` 的 OI-wiki 与 CP-Algorithms 全量仓库通过零 Panic 回归测试。
- **M2（三层 FTS5 增量检索与 `info.db` 联动）**：落地外部内容 FTS5 `trigram` + 预切分 CJK Bigram/ASCII 辅助表 + `algo_aliases`，完成 `Stat → Hash → snippet_deps` 增量同步、`doc_uid`/`pack_redirects` 抗重构映射、个人笔记及 `snippets/drafts/` 带署名一键存草稿。
- **M3（只读 MCP 切片服务与 `.tar.zst` 打包门禁）**：上线 5 个渐进式只读 MCP 工具与 `kpack` 打包/校验 CLI（实测去 `.git` 精确体积、强制执行 `64 MiB` 拆分门禁与 CC BY-SA 4.0 TASL 署名校验）。
