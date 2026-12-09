# 规格：信息中心（Info Hub）

2026-12-02 基于产品对齐与现状架构审计（`crates/xcpc-plugin`、`crates/xcpc-sync`、`crates/xcpc-app`、`crates/xcpc-mcp`、`apps/desktop`）整理。

本规格为 XCPC Workstation 新增独立一级空间 **「信息」（Info）**，以「精选资源导航 + 动态资讯流」双视图（默认进入「导航」）汇聚 XCPC 选手日常所需的榜单/OJ/资料/交流群入口以及自主订阅的博客与社区动态，并通过「原生订阅源 + Tier-2 纯声明式提取 + 插件 `info_source` 能力」三层机制实现开放可扩展（三期统一需求见 [info-prd.md](./prd.md)，Phase 2「榜单 + 本地 VP」见 [info-board-vp.md](./board-vp.md)，Phase 3「离线百科」见 [info-wiki.md](./wiki.md)，生态调研见 [info-hub-ecosystem-research.md](../../../research/info-hub-ecosystem-research.md)）。落地后同步更新 [design-system.md](../../../design-system.md)、[plugin-development.md](../../../plugin-development.md)、`packages/plugin-sdk/` 以及中英双语文档站（`website/docs/`、`website/docs-en/`）。

---

## 1. 背景、定位与边界

### 1.1 目标

1. **双视图互补**：在「训练 → 比赛日历」之外，提供一个面向 XCPC 生态的信息入口（默认进入 **`导航`**，**`动态`** 为用户按需订阅的 Opt-in 视图）：
   - **`导航`**：结构化资源目录（OJ、榜单、赛程官网、算法资料/Wiki、工具与赛事交流群等），支持网格卡片与结构化表格双布局、分类检索、一键复制、行内详情展开、高频置顶与个人常用链接。
   - **`动态`**：时间线文章流（选手博客、技术专栏、社区 RSS/Atom/JSON Feed 与插件抓取流），内置纯净阅读器。
2. **三层开放扩展**：
   - **Tier-1 原生标准订阅源（免插件）**：直接支持标准 RSS 2.0 / Atom 1.0 / JSON Feed 1.1、OPML 2.0 导入导出，以及远程/本地导航清单（JSON / TOML）。
   - **Tier-2 纯声明式提取描述符（非图灵完备、免信任弹窗）**：针对无标准 RSS 但页面结构规整的官方公告源或公开 JSON 接口，支持仅含单次 HTTPS 只读 GET + 受限 CSS 选择器或 JSON 路径映射的纯 TOML/JSON 描述符，零代码执行、免 `pending_trust` 信任弹窗。
   - **Tier-3 QuickJS 插件扩展（`info_source` 能力）**：复用现有 `xcpc-plugin` 体系，支持纯声明式导航包（免信任弹窗）与 QuickJS 动态抓取源（复用域名白名单、沙箱、信任门与插件仓库），用于需要 API 聚合或复杂解析的场景。
3. **Phase 1-Lite 极简收口与零 Core 硬编码**：Phase 1 主动保持轻量化（聚焦高信噪比底座，避免与专业 RSS 阅读器拼功能广度而拖慢 Phase 2 榜单/本地 VP 落地）；Core 与桌面端**不内置**任何硬编码的第三方导航精选集或默认 RSS 列表，官方配套插件以纯声明式资源导航包 `official-xcpc-starter-pack`（仅含 `[[nav_packs]]`，零动态源、零 JS、免信任弹窗）独立分发，动态流完全由用户按需添加 RSS/OPML 或社区插件。
4. **全端单一 Core**：桌面端、CLI（`xcpc info`）与只读 MCP 工具共用同一套 Rust Core（`crates/xcpc-info`），存储为跨工作区共享的用户全局数据（`<dataDir>/info.db`）。

### 1.2 明确不做

- **不在 Core 中硬编码第三方站点清单或推荐订阅列表**（避免随主程序发版维护失效链接）。
- **不做内置通用浏览器或外链网页 iframe**：保持 `apps/desktop/nsh.json` 中 `capabilities.webview.hosts = []` 的安全隔离底线。
- **不做原网页正文抓取（Readability）**：阅读器仅渲染订阅源或插件明确返回的摘要/全文，无全文时展示摘要并提供「在浏览器中打开」。
- **不做自动拉取文章内远程图片**：避免隐私追踪像素与防盗链失效，远程图片统一渲染为可点击外链占位块。
- **不做独立于插件体系的网页爬虫规则 DSL**（如 Legado 正则/CSS 规则脚本）：复杂无 RSS 站点的抓取统一交由 QuickJS `info_source` 插件实现，避免维护两套抓取运行时。
- **不在左侧导航栏显示未读红点或数字角标**：遵循「日常零打扰」原则。
- **不做重型书签管理器**（不支持多级嵌套文件夹、跨来源拖拽改写或覆盖上游分类）。

---

## 2. 信息架构与导航集成

### 2.1 左侧导航槽位

在左侧导航栏的「训练」与「工具」之间插入 **「信息」** 槽位（共 7 个槽位，后续快捷键顺延）：

| 顺序 | 空间 | 英文 | 图标（Lucide） | 默认快捷键 | 顶部分段 | 可隐藏开关 |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| 1 | 题库 | Library | `library-big` | `Cmd+1` | — | — |
| 2 | 比赛 | Contests | `trophy` | `Cmd+2` | — | — |
| 3 | 算法库 | Snippets | `code-xml` | `Cmd+3` | `算法库 \| 模板册` | `workspace.toml`: `snippets = false` |
| 4 | 训练 | Training | `activity` | `Cmd+4` | `总览 \| 成长 \| 比赛日历 \| 提交 \| 题解` | `workspace.toml`: `training = false` |
| 5 | **信息** | **Info** | **`compass`** | **`Cmd+5`** | **`导航 \| 动态`**（默认 `导航`） | **`workspace.toml`: `info = false`** |
| 6 | 工具 | Tools | `wrench` | `Cmd+6` | — | — |
| 7 | 设置 | Settings | `settings` | `Cmd+7` | — | — |

- 图标选用 `compass`（一义一形，与现有 6 个图标不重复，同时覆盖「资源导航」与「动态探索」语义）。
- `workspace.toml` 的 `[workspace]` 或顶层特性开关新增可选字段 `info: Option<bool>`（默认 `true`）；设为 `false` 时隐藏左侧「信息」槽位，后续槽位快捷键顺延。
- 全局命令面板（`Cmd+K`）同步注册跳转项：「切换到信息 / 导航」、「切换到信息 / 动态」、「刷新信息源」、「管理信息源」、「管理知识库」。上下文操作按当前分段显示：导航 / 动态 / 榜单显示「刷新信息源」「管理信息源」，百科显示「管理知识库」；输入查询时全部可搜，执行时自动切到对应分段（Phase 9D §4.5）。

---

## 3. 架构分层与 Crate 划分

沿用「单一 Rust Core」原则，新增独立 crate `crates/xcpc-info`（与 `xcpc-sync`、`xcpc-plugin` 平级），职责边界如下：

| 层级 | 位置 | 职责 |
| :--- | :--- | :--- |
| **Core 引擎** | `crates/xcpc-info`（新增） | 领域模型、`<dataDir>/info.db` SQLite + FTS5 存储、RSS/Atom/JSON Feed 解析、OPML 2.0 读写、远程/本地导航清单（JSON/TOML）解析、HTML 安全清洗 → Markdown 转换、TTL 缓存与条件请求（`ETag` / `If-Modified-Since`）、聚合查询与淘汰策略 |
| **插件扩展** | `crates/xcpc-plugin` | 新增 `PluginCapability::InfoSource`（`info_source`），解析 `[[nav_packs]]` 与 `[[info_feeds]]`，执行纯声明式导航包静态校验与 QuickJS `fetchInfoFeed` / `fetchInfoNav` 调用；脚手架 `xcpc plugin init --kind info-source` |
| **应用外观** | `crates/xcpc-app` | 在 `AppState` 聚合 `xcpc-info` 与已启用 `info_source` 插件，提供给桌面端与测试的统一服务接口（不泄露 SQLite 或网络细节） |
| **CLI / MCP** | `crates/xcpc-mcp` | 新增 `xcpc info` 子命令族与只读 MCP 工具（`info_list_sources`、`info_list_items`、`info_get_item`、`info_list_nav`） |
| **桌面端 UI** | `apps/desktop` | `apps/desktop/src/ui/info/`（`InfoView.tsx`、`FeedView.tsx`、`NavView.tsx`、`SourceManagerModal.tsx` 等）与 `apps/desktop/src/lib.rs` 桥接 |
| **SDK 与文档** | `packages/plugin-sdk/`、`docs/`、`website/` | 同步更新 `manifest.schema.json`、`host.d.ts`、`docs/plugin-development.md`、`docs/design-system.md`、`website/docs/`、`website/docs-en/` |

依赖选型（尽量复用现有 workspace 依赖，避免膨胀）：
- HTTP 客户端：复用 `ureq`（同步、无 async 运行时膨胀，与 `xcpc-plugin` / `xcpc-sync` 一致）。
- HTML 解析与清洗：复用 `scraper`（已在 `Cargo.toml` 中）。
- XML（RSS / Atom / OPML）解析：引入轻量纯 Rust 解析器（如 `quick-xml` 或 `feed-rs`；优先评估依赖树体积，满足 RSS 2.0 / Atom 1.0 / OPML 2.0 即可）。
- 本地持久化：复用 `rusqlite`（`bundled`，开启 FTS5 与 WAL 模式，与 `oj_sync.db` 一致）。

---

## 4. 数据模型与存储设计

所有数据存储在用户全局目录 **`<dataDir>/info.db`**（与 `<dataDir>/oj_sync.db` 同级，跨工作区共享），通过原子事务与版本化 migration（`PRAGMA user_version`）维护。

### 4.1 来源类型（`SourceKind`）

| `kind` | 归属 | 产出视图 | 说明 |
| :--- | :--- | :--- | :--- |
| `feed_url` | 用户原生订阅 | 动态 | 标准 RSS 2.0 / Atom 1.0 / JSON Feed 1.1 URL |
| `nav_url` | 用户原生订阅 | 导航 | 远程 HTTPS（或本地文件）导航清单（JSON / TOML） |
| `declarative_feed` | 用户原生导入或插件声明（`[[declarative_feeds]]`） | 动态 | Tier-2 非图灵完备声明式提取描述符（单次 HTTPS GET + CSS/JSON 路径，免信任弹窗） |
| `plugin_feed` | 插件声明（`[[info_feeds]]`） | 动态 | Tier-3 QuickJS 插件通过 `fetchInfoFeed` 返回条目 |
| `plugin_nav` | 插件声明（`[[nav_packs]]` 或动态导航） | 导航 | 纯声明式导航包或 QuickJS 插件 `fetchInfoNav` 返回条目 |

### 4.2 核心表结构（SQLite）

```sql
-- 1. 原生订阅源与插件源的统一运行态/配置表
CREATE TABLE info_sources (
    id              TEXT PRIMARY KEY,        -- 原生源: "feed:<sha256前12位>" / "nav:<sha256前12位>"
                                             -- 插件源: "plugin:<plugin_id>/<source_id>"
    kind            TEXT NOT NULL,           -- feed_url | nav_url | plugin_feed | plugin_nav
    name            TEXT NOT NULL,           -- 展示名（原生源支持用户重命名）
    url             TEXT,                    -- 原生源 URL / 本地路径；插件源为 NULL
    plugin_id       TEXT,                    -- 插件源关联的 plugin_id
    enabled         INTEGER NOT NULL DEFAULT 1,
    ttl_seconds     INTEGER NOT NULL DEFAULT 1800, -- 默认 30 分钟
    etag            TEXT,                    -- HTTP ETag
    last_modified   TEXT,                    -- HTTP Last-Modified
    last_synced_at  INTEGER,                 -- Unix 秒
    last_error      TEXT,                    -- 最近一次同步错误（成功时清空）
    created_at      INTEGER NOT NULL
);

-- 2. 动态流条目缓存
CREATE TABLE info_items (
    id              TEXT PRIMARY KEY,        -- "<source_id>::<stable_item_key>"
    source_id       TEXT NOT NULL REFERENCES info_sources(id) ON DELETE CASCADE,
    external_id     TEXT NOT NULL,           -- Feed guid/id 或插件返回的 item.id（缺失时按 url+title 哈希）
    title           TEXT NOT NULL,
    url             TEXT NOT NULL,           -- 仅允许 http:// 或 https://
    author          TEXT,
    published_at    INTEGER,                 -- Unix 秒（缺失时回退 fetched_at）
    fetched_at      INTEGER NOT NULL,
    summary_md      TEXT NOT NULL DEFAULT '',-- 纯文本/短摘要（列表副标题）
    content_md      TEXT NOT NULL DEFAULT '',-- 清洗后的安全 Markdown 正文
    tags_json       TEXT NOT NULL DEFAULT '[]', -- JSON 字符串数组
    is_read         INTEGER NOT NULL DEFAULT 0,
    is_starred      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_info_items_feed ON info_items(source_id, published_at DESC);
CREATE INDEX idx_info_items_state ON info_items(is_read, is_starred, published_at DESC);

-- 3. 动态流全文检索（FTS5，External Content）
CREATE VIRTUAL TABLE info_items_fts USING fts5(
    title, summary_md, content_md, tags_json,
    content='info_items', content_rowid='rowid'
);

-- 4. 导航条目缓存（由远程清单或插件源同步写入）
CREATE TABLE info_nav_entries (
    id              TEXT PRIMARY KEY,        -- "<source_id>::<entry_key>"
    source_id       TEXT NOT NULL REFERENCES info_sources(id) ON DELETE CASCADE,
    category        TEXT NOT NULL,           -- 分类键或展示名
    category_label  TEXT NOT NULL,           -- 本地化分类标题（按当前 locale 渲染或存 JSON LocalizedText）
    title           TEXT NOT NULL,
    url             TEXT NOT NULL,           -- 仅允许 http:// 或 https://
    description     TEXT NOT NULL DEFAULT '',
    tags_json       TEXT NOT NULL DEFAULT '[]',
    sort_order      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX idx_info_nav_cat ON info_nav_entries(category, sort_order);

-- 5. 导航置顶表（跨来源，包含个人自定义链接）
CREATE TABLE info_nav_pins (
    entry_id        TEXT PRIMARY KEY,        -- 指向 info_nav_entries.id 或 "custom::<id>"
    pinned_at       INTEGER NOT NULL,
    sort_order      INTEGER NOT NULL DEFAULT 0
);

-- 6. 个人手动添加的导航链接
CREATE TABLE info_custom_nav (
    id              TEXT PRIMARY KEY,        -- "custom::<uuid/slug>"
    category        TEXT NOT NULL DEFAULT 'custom',
    title           TEXT NOT NULL,
    url             TEXT NOT NULL,
    description     TEXT NOT NULL DEFAULT '',
    tags_json       TEXT NOT NULL DEFAULT '[]',
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);
```

### 4.3 缓存刷新、增量校验与淘汰策略

- **三层增量刷新与指数退避**：进入「信息 → 动态」或「信息 → 导航」时，Core 检查所有 `enabled = 1` 且已过冷却期的源并发静默刷新（默认并发度上限 `4`），刷新期间界面立即可读本地缓存、零阻塞零闪白：
  1. **HTTP 304 条件请求**：原生 HTTP 源自动携带 `If-None-Match` / `If-Modified-Since` 且**不发送 `Referer`**；收到 `304 Not Modified` 仅更新 `last_synced_at` 并清空 `last_error`；
  2. **SHA-256 响应体哈希比对**：响应内容哈希未变时跳过 XML/HTML 全量解析；
  3. **失败指数退避**：连续失败时按指数退避拉长下次静默刷新间隔（手动刷新可立即重试），单源错误仅写入 `last_error` 不弹侵入式提示。
- **三级兜底去重键与保留策略**：条目稳定键按 **`guid/id` → 规范化 `link`（剥离 `utm_*` 等常见追踪参数）→ `sha256(title + published_at/summary)`** 三级兜底生成；按 `id` upsert 时**绝不覆盖**已存在的 `is_read` 与 `is_starred` 状态；单源未收藏条目默认上限 **200 条**（按 `published_at DESC` 裁剪旧条目），**已收藏条目（`is_starred = 1`）永不自动淘汰**。
- **编码探测与宽容解析**：解析层前置 UTF-8 / GBK / GB18030 编码探测与宽容 XML 处理，避免单个国内高校旧站或畸形字符拖垮整个源。
- **HTML 相对路径绝对化**：HTML 清洗转为 Markdown 前，统一以条目 `<link>`（缺失时回退频道 `<link>`）为 Base URL 将相对链接与相对图片路径绝对化，再执行 `http://`/`https://` 协议白名单校验。
- **插件生命周期联动**：禁用插件时其 `info_sources` 记录自动同步为 `enabled = 0`（不丢失已收藏条目的本地缓存）；卸载插件时清理对应 `plugin_nav` 缓存与未收藏 `plugin_feed` 条目。

---

## 5. 信息源双轨协议规范

### 5.1 原生订阅源

#### A. 标准动态 Feed
- 支持格式：**RSS 2.0**、**Atom 1.0**、**JSON Feed 1.1**（根据响应 `Content-Type` 与根节点自动嗅探）。
- 导出字段映射：`title`、`link`（校验 `http://`/`https://`）、`guid`/`id`、`author`、`pubDate`/`updated`/`date_published`、`categories`/`tags`、`content:encoded`/`content`/`summary`/`description`。
- 支持 **OPML 2.0** 导入（提取 `<outline type="rss" xmlUrl="..." text="..."/>`，自动去重与 HTTPS 校验）与导出（仅导出原生 `feed_url` 源）。

#### B. 远程 / 本地导航清单（JSON / TOML）

面向社区维护的轻量静态导航文件（如 GitHub Pages / Raw 托管的 TOML 或 JSON，类似 `xcpc.link` 数据源），支持**网格卡片（`grid`，默认）**与**结构化表格（`table`，适合赛事交流群、比赛账号/口令等高密度对照条目）**两种分类布局：

```toml
schema_version = 1
name = "XCPC Resource Directory"
# name、description、column_labels.*、copy_label、meta、note、detail 均支持 string 或 { zh = "...", en = "..." }

[[categories]]
id = "oj"
name = { zh = "评测平台", en = "Online Judges" }
order = 10
layout = "grid" # 可选："grid"（默认）| "table"

[[categories]]
id = "groups"
name = { zh = "赛事与交流群", en = "Contest & Community Groups" }
order = 20
layout = "table"
column_labels = { copy = { zh = "群号", en = "Group ID" }, meta = { zh = "平台", en = "Platform" }, note = { zh = "备注", en = "Note" } }

[[entries]]
id = "codeforces"
category = "oj"
title = "Codeforces"
url = "https://codeforces.com"
description = { zh = "高频算法竞赛与题库平台", en = "Competitive programming contests and problemset" }
tags = ["contest", "rating"]

[[entries]]
id = "icpc-east-asia-qq"
category = "groups"
title = { zh = "ICPC 东亚交流群", en = "ICPC East Asia Group" }
copy_value = "123456789"                                    # 无需外链时可省略 url，但 url 与 copy_value 至少须提供一个
copy_label = { zh = "复制群号", en = "Copy ID" }            # 可选：自定义复制按钮提示
meta = "QQ"                                                 # 可选：结构化元信息列（如平台/赛区）
note = { zh = "需备注学校与姓名", en = "Include school & name" } # 可选：短备注列
detail = { zh = "入群规则与管理员说明……", en = "Group rules..." } # 可选：展开查看的长说明（<= 4096 字符）
tags = ["icpc", "qq"]
```

- **字段约束与校验**：
  - `[[categories]]` 可选 `layout`（仅允许 `"grid"` 或 `"table"`，省略默认 `"grid"`）与 `column_labels`（`{ copy?, meta?, note? }`，表格表头标签）。
  - `[[entries]]` 的 `url`（`http://` / `https://`）与 `copy_value`（非空，上限 **256 字符**）均为可选，但**至少须提供其一**；可选 `copy_label`、`meta`、`note` 与 `detail`（单语言上限 **4096 字符**）。
- 同构 JSON 格式字段名完全一致，通过扩展名与内容嗅探自动解析。
- 静态护栏：单文件上限 **2 MiB**，最多 **64 个分类**、**1000 条导航项**；重复 `id` 拒绝；非法 URL 跳过并记录结构化 warning。

#### C. Tier-2 纯声明式提取描述符（TOML / JSON，免信任弹窗）

用于将无标准 RSS 的静态 HTML 公告页或公开 JSON 数组直接映射为标准动态条目，**非图灵完备、禁止任何内嵌脚本或复杂正则**：

```toml
schema_version = 1
id = "qoj-announcements"
name = { zh = "QOJ 首页公告", en = "QOJ Announcements" }
url = "https://qoj.ac/"
mode = "html"                  # "html" | "json"
ttl_seconds = 3600

[extract]
item_selector = "table.table tbody tr"   # mode = "html" 时的列表 CSS 选择器；mode = "json" 时为点分路径如 "items"
title = "td:nth-child(1) a"              # HTML CSS 选择器（可加 @attr 取属性，如 "a@href"）；JSON 时为字段路径
url = "td:nth-child(1) a@href"
published_at = "td:nth-child(2)"         # 可选，支持 ISO-8601 / YYYY-MM-DD / Unix 秒
summary = "td:nth-child(3)"              # 可选
```

- 在插件中可通过 `[[declarative_feeds]]`（`id`、`name`、`entry`）声明，与 `[[nav_packs]]` 同属纯声明式能力，无敏感权限时**免 `pending_trust` 信任弹窗**。
- 安全护栏：仅允许单次 `https://`（回环豁免）只读 GET 请求、单文件 `≤ 256 KiB`、响应体 `≤ 2 MiB`、单次最多提取 `100` 条记录。

### 5.2 插件扩展（`info_source` 能力）

在 `crates/xcpc-plugin/src/manifest.rs` 的 `PluginCapability` 中新增 `InfoSource`（序列化为 `"info_source"`），支持两种形态（可同时声明）：

#### 形态 1：纯声明式导航包（免 `index.js`、免信任弹窗）

与 `training_pack` 一致，仅在 `manifest.toml` 中声明本地只读清单文件，无需 `index.js` 且无敏感权限时**不触发 `pending_trust`**：

```toml
id = "xcpc-official-nav"
name = "XCPC 官方精选导航"
version = "1.0.0"
capabilities = ["info_source"]

[[nav_packs]]
id = "starter"
name = { zh = "XCPC 常用入口", en = "XCPC Essentials" }
entry = "nav/starter.toml"   # 支持 .toml 或 .json，遵循 §5.1 B 清单格式
```

安全护栏（在加载与 `xcpc plugin check` 阶段强制执行）：
- 仅读取插件目录内 UTF-8 `.toml` / `.json` 文件（拒绝 `..` 路径穿越与任何符号链接）；
- 单插件所有导航包总大小 `≤ 2 MiB`，条目链接仅允许 `http://` / `https://`。

#### 形态 2：QuickJS 动态信息源（`index.js`）

在 `manifest.toml` 中声明 `[[info_feeds]]`（和/或动态 `nav_dynamic = true`）及 `[permissions].domains`：

```toml
id = "icpc-news"
name = "ICPC / CCPC 赛事资讯"
version = "1.0.0"
entry = "index.js"
capabilities = ["info_source"]

[permissions]
domains = ["icpc.global", "ccpc.io"]

[[info_feeds]]
id = "announcements"
name = { zh = "赛事公告", en = "Contest Announcements" }
ttl_seconds = 3600
```

在 `packages/plugin-sdk/host.d.ts` 中新增导出契约：

```ts
export interface InfoFeedItemInput {
  id: string;
  title: string;
  url: string;
  author?: string;
  published_at?: number; // Unix 秒
  summary?: string;
  /** 原始 HTML 或 Markdown，由 Core 统一清洗 */
  content?: string;
  content_format?: "markdown" | "html" | "text";
  tags?: string[];
}

export interface InfoFeedFetchContext {
  feedId: string;
  since?: number; // 上次同步的 Unix 秒，便于插件增量拉取
}

export interface InfoFeedFetchResult {
  items: InfoFeedItemInput[];
}

export interface InfoNavColumnLabels {
  copy?: string | { zh?: string; en?: string };
  meta?: string | { zh?: string; en?: string };
  note?: string | { zh?: string; en?: string };
}

export interface InfoNavCategoryInput {
  id: string;
  name: string | { zh?: string; en?: string };
  order?: number;
  layout?: "grid" | "table";
  column_labels?: InfoNavColumnLabels;
}

export interface InfoNavEntryInput {
  id: string;
  category: string;
  title: string;
  /** 可选，但 url 与 copy_value 至少须提供一个 */
  url?: string;
  description?: string | { zh?: string; en?: string };
  copy_value?: string;
  copy_label?: string | { zh?: string; en?: string };
  meta?: string | { zh?: string; en?: string };
  note?: string | { zh?: string; en?: string };
  detail?: string | { zh?: string; en?: string };
  tags?: string[];
}

export interface InfoNavFetchResult {
  categories?: InfoNavCategoryInput[];
  entries: InfoNavEntryInput[];
}

export interface InfoSourcePlugin {
  fetchInfoFeed?(ctx: InfoFeedFetchContext): InfoFeedFetchResult | Promise<InfoFeedFetchResult>;
  fetchInfoNav?(): InfoNavFetchResult | Promise<InfoNavFetchResult>;
}
```

- 声明 `[permissions].domains` 或 `[[credentials]]` 的插件一律进入 `pending_trust = true` 信任门，未经用户放行 Core 拒绝执行。
- 复用现有内置插件注册机制（`crates/xcpc-plugin/src/builtin/`），官方开箱导航包或资讯插件按需随包注册，并可被用户在「工具」或「信息 → 管理源」中独立禁用或由插件仓库升级覆盖。

---

## 6. HTML 安全清洗与阅读器渲染规范

订阅源与插件返回的 `content` 统一在 Rust Core 中经过安全清洗管线，输出规范化 Markdown 存入 `info_items.content_md`：

1. **输入分流**：
   - `content_format = "text"`：转义 Markdown 特殊字符后作为段落保存；
   - `content_format = "markdown"`：先经 HTML 片段剥离（移除内联 `<script>`/`<style>`/`<iframe>`/`<object>`/`<form>` 及 `javascript:` 链接）；
   - `content_format = "html"`（RSS/Atom 默认）：使用 `scraper` 解析 DOM 树并按白名单递归转为干净 Markdown。
2. **白名单转换规则**：
   - 保留语义元素：`h1`–`h6`、`p`、`br`、`strong`/`b`、`em`/`i`、`code`、`pre`（保留 `language-*` 标注）、`blockquote`、`ul`/`ol`/`li`、`hr`、`table`/`thead`/`tbody`/`tr`/`th`/`td`、`a`（仅保留 `http://`/`https://` 协议）。
   - 数学公式兼容：保留常见 `$...$`、`$$...$$` 文本；页面已排版的公式取回 TeX 源码：MathJax（`<script type="math/tex">`）、KaTeX 与 MathML（`<annotation encoding="application/x-tex">`，丢弃 `katex-html` 字形层）、知乎（`data-tex`，或 `eeimg` 公式图片的 `alt` / `tex` 参数，以 `\\` 结尾的为行间公式）。
   - **图片处理**：遇到 `<img src="..." alt="...">` 时**不发起任何网络请求**，保留为指向绝对地址的 Markdown 图片；阅读器把所有图片渲染成「外部图片未加载」占位卡，点击由系统浏览器打开原图。
   - 丢弃元素：`script`、`style`、`noscript`、`iframe`、`object`、`embed`、`svg`、`form`、`input`、`button` 以及所有 `on*` 事件属性与 `data:` 脚本链接。
3. **摘要生成**：当源未提供独立 `summary` 时，从清洗后的纯文本截取前 180 字符作为列表副标题（剥离代码块与 Markdown 符号）。

---

## 7. 安全边界与防滥用护栏

| 维度 | 强制约束（Core 层执行） |
| :--- | :--- |
| **源地址协议** | 原生订阅源与远程导航清单 URL 强制 `https://`（仅豁免回环地址 `127.0.0.1`、`localhost`、`::1`）；HTTP 重定向逐跳校验协议，最多 5 跳 |
| **外链协议** | 文章跳转链接、正文内嵌链接与导航条目的 `url` 仅允许 `http://` 与 `https://`，拒绝 `file://`、`javascript:`、`data:`、`shell:` 等任意其他 scheme |
| **体积与超时** | 单次网络拉取连接超时 10s、读取超时 20s；Feed 响应体上限 `4 MiB`，远程导航清单上限 `2 MiB`，OPML 导入上限 `2 MiB` |
| **插件隔离** | 纯声明式导航包免信任弹窗；含 `domains` / `credentials` / `workspace_*` 权限的插件强制 `pending_trust = true`；QuickJS 沙箱无文件系统与 DOM 访问 |
| **MCP 边界** | MCP 仅暴露**只读查询工具**（读取本地 `<dataDir>/info.db` 缓存），不开放 MCP 添加/删除订阅源或触发非授权外网请求；严格遵守 `--read-only` |

---

## 8. 桌面端 UI 与交互规格

严格遵循 [design-system.md](../../../design-system.md)（内嵌浮层面板、面板内无嵌套卡片、留白优先、克制细线、空态单口径、`tabular-nums`）。

### 8.1 顶栏结构

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ [ 导航 | 动态 ]                                    (刷新)  [添加]  [管理源]  │
└──────────────────────────────────────────────────────────────────────────────┘
```

- 左侧为顶部分段控件 **`导航 | 动态`**（默认进入 **`导航`**）；右侧是两个视图共用的固定槽位（切换分段时不增减、不移位，见 [9a-polish.md](./9a-polish.md) P-2）：
  - `刷新`：图标按钮，放在最左，有订阅源或导航清单时才出现；刷新中原位转圈（不足 150ms 不显示）；用户主动刷新若有失败，用一条白话 Toast 汇总并可跳到管理源。
  - `添加`：在「导航」添加网站，在「动态」打开管理源的订阅表单。
  - `管理源`：打开源管理弹窗，初始表单跟随当前视图。
- 插件被信任或启用后，进入「信息」时自动静默同步一次。

### 8.2 「动态」视图（用户按需订阅）

- **布局**：与「题库」一致的「列表-详情」共享内嵌面板（中间 `1px --border-subtle` 竖线分隔，详情区不套卡片）。
- **左侧列表栏**：
  - 顶部紧凑筛选行：搜索框（FTS5 即时检索）+ 来源下拉筛选 + 状态切换（`全部` / `未读` / `已收藏`）+ 批量「全部标为已读」。
  - 列表项（高密度扫描行，行间 `1px --border-subtle`）：未读以 `6pt` 品牌色圆点标识（已读无点且标题略降对比）、标题（最多 2 行）、来源名 + 相对时间（`tabular-nums`）+ 收藏星标。
- **右侧阅读区**：
  - 固定阅读头：文章标题、来源 / 作者 / 发布时间（间距分隔，不用 `·` / `|`）、操作按钮（`标为未读/已读`、`收藏`、`在浏览器中打开`）。
  - 正文滚动区：居中舒适行宽（`max-width: 720px`）。Core 的 `render_feed_markdown` 把清洗后的 Markdown 转成 `TextView` 文档（与百科共用块映射；保留正文开头的标题、链接以文章 URL 为基准解析、不按 H2/H3 分节、图片一律为占位卡），由 NSH `TextView` 原生排版：段落、嵌套列表、表格、代码高亮（悬停复制）、KaTeX 公式、脚注。渲染在后台线程进行，新文章就绪前保留上一篇，`j` / `k` 切换零闪白。
- **键盘导航**：`j` / `k`（或上下方向键）切换条目、`m` 切换已读/未读、`s` 切换收藏、`o` 在系统浏览器打开原文、`r` 刷新。
- **空态**：动态视图默认面向用户自主订阅选手博客、技术专栏与社区 RSS/Atom/JSON Feed；当尚无任何已启用动态源时，隐藏空白侧栏与筛选条，在主内容区光学居中展示唯一 `EmptyState`（主 CTA「添加订阅」，次要操作「获取订阅源」；「导入 OPML」收进管理源弹窗的「更多」，Phase 9D §4.6）。

### 8.3 「导航」视图（默认视图）

- **布局**：左侧分类栏（共享 `Sidebar`，`wide` 宽度）+ 右侧内容区。右侧一次只显示一个视图（置顶或某个分类），不再把全部分类连成一条长列表。
- **分类栏**：顶部是即时搜索框（跨标题、描述、URL、`copy_value`、`meta`、`note`、`detail` 与标签过滤，范围是全部条目）；下面依次是常驻的「置顶」行和各来源的分类。多个来源时按来源分组，来源标题可折叠，默认只展开当前视图所在的来源；只有一个分类的来源（如个人条目）直接显示为一行。只有一个来源时不显示来源标题。分类名由来源提供，不需要再带来源前缀。
- **默认视图**：有置顶条目时打开「置顶」，否则打开第一个分类。选中的分类消失后回到默认视图。
- **搜索**：输入后右侧显示全部来源的命中结果，按置顶与分类分区并显示区段标题；点分类栏任一行会清空搜索并切到该视图。在搜索结果里置顶或取消置顶时补偿滚动位置，指针下的条目不移动。
- **置顶视图**：没有置顶条目时显示一句说明（悬停条目后点图钉即可置顶）。
- **分类展示（双布局）**：
  - **网格布局（`layout = "grid"`，默认）**：每组标题（小号弱色加条目数）+ 按容器宽度计算列数的等宽等高网格（末行不拉伸），无边框、Hover 显底色；每项展示站点图标（32pt 槽位，见 [9a-polish.md](./9a-polish.md) S-1）、名称与单行简介，全文与来源（多来源时）放在 tooltip；支持外链点击与可选一键复制胶囊，Hover 显现 `置顶` 按钮（个人条目额外显现 `编辑/删除`），按钮槽位常驻不重排。分类先按来源（添加顺序）分组，再按各自 `order` 排序。
  - **表格布局（`layout = "table"`）**：适合赛事交流群、比赛口令等结构化对照列表；采用无外框表格（行间 `1px --border-subtle`，只有带 `detail` 或标签的行可展开，展开内容与名称列对齐、限制行宽，不重复行内已有字段），自动根据该分类数据隐藏全空列（`copy_value` / `meta` / `note`）；右侧宽度放不下全部列时，先收起「备注」、再收起「描述」，收起的内容移到该行的展开详情里，表格不横向溢出；提供一键复制胶囊（原位瞬态确认反馈）与可选外链跳转；带有 `detail` 的行支持点击展开/收起行内详情区，不弹窗打断浏览。
- **空态**：当尚无任何导航源且无个人链接时，全幅光学居中呈现 `EmptyState`（主 CTA「获取导航包」，次要操作「添加网站」，Phase 9D §4.6）。

### 8.4 源管理弹窗（`SourceManagerModal`）

- 扁平单页（见 [9a-polish.md](./9a-polish.md) P-3）：顶部一行「订阅 | 导航清单 | 榜单」加地址输入框与「添加」，这个切换同时决定下方列表显示哪类源（打开时预选当前所在段，Phase 9D §4.5）；下方是固定高度的单一列表（底部渐隐，不露半行），用户自己的源在前、插件的源在后，每行显示站点图标、名称、实时同步状态或白话失败原因、同步按钮、重命名/删除菜单（仅用户的源）与启停开关，不再标注「来自插件」；底部左侧「更多」菜单收纳导入/导出 OPML 与清理榜单缓存，右侧「获取更多」打开只显示信息源插件的扩展目录。不提供刷新间隔设置；未命名的源在首次同步后改用订阅源或清单自带的标题。
- 遵循 `design-system.md` §4：弹窗内部不套带边框子卡片，表单行用 `12–16px` 留白。

---

## 9. CLI 与只读 MCP 接口

### 9.1 CLI（`xcpc info`，均支持 `--json`）

```bash
# 源管理
xcpc info sources list
xcpc info sources add-feed <url> [--name <name>] [--ttl <seconds>]
xcpc info sources add-nav <url-or-path> [--name <name>] [--ttl <seconds>]
xcpc info sources enable <source-id>
xcpc info sources disable <source-id>
xcpc info sources remove <source-id>

# 同步
xcpc info sync [--source <source-id>] [--force]

# 动态流
xcpc info feed list [--source <id>] [--unread] [--starred] [--query <q>] [--limit <n>]
xcpc info feed read <item-id>
xcpc info feed mark-read <item-id> | --all [--source <id>]
xcpc info feed star <item-id> [--off]

# 导航
xcpc info nav list [--category <cat>] [--query <q>] [--pinned]
xcpc info nav add --title <title> [--url <url>] [--copy <value>] [--copy-label <label>] [--meta <meta>] [--note <note>] [--detail <detail>] [--category <cat>] [--desc <desc>] [--tag <tag>]
xcpc info nav remove <custom-id>
xcpc info nav pin <entry-id>
xcpc info nav unpin <entry-id>

# OPML
xcpc info opml import <file>
xcpc info opml export <file>
```

### 9.2 只读 MCP 工具（`xcpc mcp`）

全部标记为只读安全操作，严格读取 `<dataDir>/info.db` 本地缓存，不触发非授权网络写入：

| 工具名 | 参数 | 返回 |
| :--- | :--- | :--- |
| `info_list_sources` | `kind?`、`enabled_only?` | 已配置的原生源与插件源列表（含名称、类型、启用状态、上次同步时间） |
| `info_list_items` | `source_id?`、`unread_only?`、`starred_only?`、`query?`、`limit?`（默认 20，上限 100） | 动态条目摘要列表（不含完整正文，控制上下文体积） |
| `info_get_item` | `id` | 单条动态完整元数据与清洗后的 `content_md` |
| `info_list_nav` | `category?`、`query?`、`pinned_only?` | 聚合后的导航分类与条目列表（含置顶标记） |

---

## 10. 分阶段实施与验收计划

1. **阶段 A：Core 引擎（`crates/xcpc-info`）**
   - 建立 `info.db` schema（含 FTS5）与 migration；
   - 实现 RSS 2.0 / Atom 1.0 / JSON Feed 1.1 解析、OPML 2.0 读写、远程/本地导航清单（TOML/JSON）解析；
   - 实现 `scraper` HTML 安全清洗 → Markdown（含图片外链降级、XSS 剥离、URL 协议校验）；
   - 补全单测（覆盖各类 Feed 样例、条件请求、淘汰不删已收藏、安全拦截）。
2. **阶段 B：插件系统扩展（`crates/xcpc-plugin` + `packages/plugin-sdk`）**
   - 新增 `PluginCapability::InfoSource`、`[[nav_packs]]`、`[[info_feeds]]` 及安全护栏；
   - 扩展 QuickJS 宿主调用 `fetchInfoFeed` / `fetchInfoNav`；
   - 更新 `xcpc plugin init --kind info-source`、`xcpc plugin check`、`manifest.schema.json`、`host.d.ts` 与 `docs/plugin-development.md`（通过 `python3 scripts/check-plugin-docs.py`）。
3. **阶段 C：App 外观、CLI 与只读 MCP（`crates/xcpc-app`、`crates/xcpc-mcp`）**
   - `AppState` 聚合原生源与插件源、支持后台并发刷新；
   - 落地 `xcpc info` 全套子命令与 4 个只读 MCP 工具及集成测试。
4. **阶段 D：桌面端 UI 与文档站（`apps/desktop`、`docs/`、`website/`）**
   - 左侧导航新增「信息」槽位（`compass`，支持 `workspace.toml` `info = false`）及双语 i18n；
   - 实现 `FeedView`、`NavView`、`SourceManagerModal` 与键盘快捷键，补全 `nsh test` 前端单测；
   - 同步更新 `docs/design-system.md`、`website/docs/` 与 `website/docs-en/`，运行全量 lint / clippy / test / `nsh check && nsh test` 验收。
