---
title: 信息中心概览
---

# 信息中心概览

**「信息」**空间（默认快捷键 `Ctrl+2`，macOS 为 `⌘+2`，随侧栏顺序变化）为算法竞赛选手提供统一的信息聚合、本地模拟赛与离线参考书工作台，顶部分段为**「赛程 / 榜单 / 百科 / 动态 / 导航」**（默认进入**「赛程」**，并记住上次停留的分段）：

- **赛程**：聚合已启用 OJ 插件同步到的近期比赛，按本地时间分为「今天」「本周」「以后」（打开「显示已结束」后追加「已结束」）；左侧等宽列展示开赛时间，平台以带色点的短称展示，进行中的比赛以实色状态胶囊标出，未开始的在右侧显示倒计时（少于 24 小时显示「还有 N 小时」）。悬停赛程行可打开比赛页或订阅**开赛前系统通知提醒**（仅在应用运行时触发，提前时间在「设置 → 做题」统一配置）。CLI 见 `xcpc training contests`。
- **[离线看榜与本地 VP](./boards-and-vp.md)**：原生解析 RankLand、XCPCIO 与 CLICS 开放榜单协议，按类型与赛季分层浏览，提供防剧透比赛页、5 小时封榜本地虚拟参赛（VP）与赛后复盘联动。
- **[离线算法百科](./wiki.md)**：通过扩展一键安装知识包，或零拷贝直挂本地 OI-wiki / CP-Algorithms / 个人笔记目录，提供纯 Rust 离线公式排版、毫秒级中英文全文检索以及与技能树、算法模板的双向联动。
- **[资源导航与动态阅读](./nav-and-feed.md)**：集中检索评测平台、榜单、赛程官网、赛事交流群与个人常用条目；按需订阅选手博客与社区动态（内置官方公告与更新日志源），原生排版公式与代码。

索引与个人记录保存在用户全局数据库 `<dataDir>/info.db`（跨工作区共享，与题库目录隔离），赛站完整提交数据按需压缩缓存于 `<dataDir>/board_cache/`，离线百科全文索引独立存放于可随时重建的 `<dataDir>/wiki_index.db`，均由桌面端、`xcpc info` CLI 与只读 MCP 工具共用。左侧导航栏不显示未读红点或数字角标，保持日常零打扰。

---

## 三层开放信息源

应用核心不硬编码任何第三方站点清单（仅内置 `xcpc-official` 插件提供官方公告与版本更新日志）。用户可通过各分段的 **「获取更多」** 弹窗、**「管理源」** 弹窗、`xcpc info` CLI 或 **「设置 → 扩展」** 按需组合三类信息源：

### 1. 原生标准订阅源（免插件）

- **标准动态 Feed**：直接订阅 **RSS 2.0**、**Atom 1.0** 与 **JSON Feed 1.1**（自动探测 UTF-8 / GBK / GB18030 编码并绝对化相对链接）。
- **OPML 2.0 导入与导出**：支持从其他阅读器批量导入标准订阅列表（自动去重并校验 HTTPS），或将原生 `feed_url` 源导出为标准 `.opml` 文件。
- **远程 / 本地导航清单（TOML / JSON）**：直接订阅托管在 HTTPS 上的静态导航文件或读取本地清单文件（单文件上限 2 MiB，最多 64 个分类、1000 条记录），支持网格（`grid`）与表格（`table`）两种分类布局以及可复制/可展开条目字段：

```toml
schema_version = 1
name = { zh = "XCPC 常用资源", en = "XCPC Resource Directory" }

[[categories]]
id = "oj"
name = { zh = "评测平台", en = "Online Judges" }
order = 10
layout = "grid" # 默认 "grid"，可选 "table"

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
copy_value = "123456789"                                    # url 与 copy_value 至少提供其一（copy_value <= 256 字符）
copy_label = { zh = "复制群号", en = "Copy ID" }            # 可选
meta = "QQ"                                                 # 可选
note = { zh = "需备注学校与姓名", en = "Include school & name" } # 可选
detail = { zh = "入群规则与管理员说明……", en = "Group rules..." } # 可选（<= 4096 字符），表格行内可展开
tags = ["icpc", "qq"]
```

### 2. 纯声明式提取描述符（免信任弹窗）

针对无标准 RSS 但页面结构规整的官方公告页或公开 JSON 接口，可通过纯 TOML / JSON 描述符将单次只读 HTTPS GET 响应映射为标准动态条目。描述符非图灵完备、不包含任何可执行脚本，在插件中以 `[[declarative_feeds]]` 声明时**不触发信任弹窗**：

```toml
schema_version = 1
id = "example-announcements"
name = { zh = "赛事公告", en = "Contest Announcements" }
url = "https://example.org/news"
mode = "html"                  # "html" 或 "json"
ttl_seconds = 3600

[extract]
item_selector = "table.news tbody tr"   # HTML CSS 选择器，或 JSON 点分路径
title = "td:nth-child(1) a"             # 可使用 @attr 提取属性
url = "td:nth-child(1) a@href"
published_at = "td:nth-child(2)"        # 可选，支持 ISO-8601 / YYYY-MM-DD / Unix 秒
summary = "td:nth-child(3)"             # 可选
```

安全护栏：仅允许单次 `https://`（回环地址豁免）只读 GET 请求、描述符文件上限 `256 KiB`、响应体上限 `2 MiB`、单次最多提取 `100` 条记录。

### 3. 信息源插件（`info_source` 能力）与知识包插件（`knowledge_pack` 能力）

- **纯声明式插件**（仅含 `[[nav_packs]]`、`[[declarative_feeds]]` 或 `[[knowledge_packs]]` 且无敏感权限）：无需 `index.js`，安装即可启用，免信任弹窗。
- **QuickJS 动态信息源**（`[[info_feeds]]` / `nav_dynamic = true` / `[[board_sources]]`）：需声明 `[permissions].domains` 并经用户信任放行，在无文件系统与 DOM 访问的 QuickJS 沙箱中执行 `fetchInfoFeed`、`fetchInfoNav`、`fetchBoardIndex` 与 `fetchBoardContest`。

完整清单规范与开发示例参见 [OJ 数据源、信息源与扩展点](../plugins/oj-and-extensions.md)。

---

## 隐藏信息空间

不需要「信息」入口时，可在「设置 → 侧栏」关闭它，或右键侧栏图标选择「在侧栏隐藏」；后续空间的快捷键自动顺移。隐藏不会删除用户全局 `<dataDir>/info.db` 中的订阅与收藏数据。

---

## 下一步

- [资源导航与动态阅读](./nav-and-feed.md)
- [离线看榜与本地 VP](./boards-and-vp.md)
- [离线算法百科](./wiki.md)
- 查看 `xcpc info` 命令行用法：[命令行手册（CLI）](../cli-mcp/cli.md)
- 查看供 AI Agent 只读查询缓存与离线百科的 MCP 工具：[MCP 服务接入](../cli-mcp/mcp.md)
