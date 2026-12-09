---
title: 概览与赛程
---

# 概览与赛程

「信息」空间将竞赛日常需要查赛程、看榜单、打 5 小时模拟赛、翻离线百科以及追博客动态五件事收进同一个无打扰工作台。顶部按高频顺序排布**「赛程 / 榜单 / 百科 / 动态 / 导航」**五个分段（默认打开**「赛程」**并记住上次停留的分段），左侧导航栏始终不显示未读红点或数字角标。

---

## 近期赛程（Schedule）

打开「信息」默认进入**赛程**视图，自动聚合所有已启用 OJ 扩展同步到的近期比赛（即使尚未填写某平台账号也会尽力拉取）：

- **按本地时间分组**：清晰划分为「今天」「本周」「以后」（勾选「显示已结束」后追加「已结束」）；
- **高可读等宽排布**：左侧等宽列对齐开赛时间，平台以统一短称展示，右侧次级灰右对齐显示时长与倒计时（不足 24 小时显示「还有 N 小时」）；
- **直达与开赛提醒**：悬停任意赛程行即可在浏览器打开比赛页，或一键订阅**开赛前系统桌面通知提醒**（应用运行时触发，提前分钟数可在「设置 → 做题」统一配置）。终端可通过 `xcpc training contests` 查询。

---

## 四大核心场景

- **[离线看榜与本地 VP](./boards-and-vp.md)**：按赛事类型与赛季浏览 ICPC / CCPC / 省赛 / 校赛 / UCup 等赛站，提供**防剧透比赛页**、**5 小时封榜实时重算本地 VP**、置顶本队行手动记分与赛后复盘同步。
- **[离线算法百科](./wiki.md)**：一键安装离线知识包，或零拷贝直挂本地 OI-wiki / CP-Algorithms / 个人笔记目录；离线 KaTeX 公式排版、毫秒级中英文全文检索，并与技能树、笔记及算法模板联动。
- **[动态阅读](./nav-and-feed.md#feed)**：内置官方公告与更新日志，按需订阅选手博客与社区 RSS / Atom / JSON Feed；纯净原生公式与代码排版、支持关键词过滤与全键盘浏览，默认不加载外链图片保护隐私。
- **[资源导航](./nav-and-feed.md#directory)**：集中检索常用评测平台、榜单镜像、赛事交流群与个人常用条目，支持网格与表格双布局、高频置顶与一键复制群号/口令。

---

## 扩展与隐藏信息空间

应用默认保持轻量克制，不硬编码第三方站点清单（仅内置官方公告与更新日志源）。你可以在各分段的**「获取更多」**或**「管理源」**弹窗中按需安装社区扩展、导入 OPML 订阅或挂载本地目录与榜单文件；所有信息源与缓存跨工作区共享，不会污染你的题库或刷题 Git 仓库。

如果当前不需要「信息」空间，可在**「设置 → 外观」**的侧栏导航分节中关闭它（或右键侧栏图标选择「在侧栏隐藏」），后续空间的快捷键自动顺移，已订阅的内容与历史 VP 记录均会保留。

---

## 进阶：自定义导航清单与声明式订阅

除直接订阅标准 RSS 2.0 / Atom 1.0 / JSON Feed 1.1 与安装信息源扩展外，你也可以直接加载自定义 TOML / JSON 导航清单，或用纯声明式描述符把结构规整的官方公告页映射为动态流（不含任何可执行脚本，免信任弹窗）。

??? note "查看自定义导航清单（TOML）与声明式提取描述符示例"

    **1. 自定义导航清单（支持 `grid` 网格与 `table` 表格双布局）**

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
    copy_value = "123456789"                                    # url 与 copy_value 至少提供其一
    copy_label = { zh = "复制群号", en = "Copy ID" }            # 可选
    meta = "QQ"                                                 # 可选
    note = { zh = "需备注学校与姓名", en = "Include school & name" } # 可选
    detail = { zh = "入群规则与管理员说明……", en = "Group rules..." } # 可选，表格行内可展开
    tags = ["icpc", "qq"]
    ```

    **2. 纯声明式动态提取描述符（HTML CSS 选择器或 JSON 路径）**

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

    完整插件清单规范、动态信息源与安全边界请参阅 [OJ 数据源与扩展点](../plugins/oj-and-extensions.md)。

---

## 下一步

- [离线看榜与本地 VP](./boards-and-vp.md)
- [离线算法百科](./wiki.md)
- [资源导航与动态阅读](./nav-and-feed.md)
- 在终端管理信息源、榜单、本地 VP 与离线百科：[命令行手册（CLI）](../cli-mcp/cli.md)
- 通过 MCP 只读查询缓存动态与离线百科：[MCP 服务接入](../cli-mcp/mcp.md)
