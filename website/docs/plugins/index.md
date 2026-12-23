---
title: 插件生态概览
---

# 插件生态概览

XCPC Workstation 采用**混合沙箱插件架构**：核心逻辑运行于 Rust Core 内嵌的 QuickJS 沙箱（桌面端、CLI 与 MCP 共用），需要复杂交互界面的工具则运行于桌面端三层隔离的纯 Web `<WebView>` 沙箱中。

![XCPC Workstation 设置 → 扩展：统一管理 OJ、信息源、知识库、题面版式与工具扩展](../assets/images/extensions.png)

---

## 七种插件模式

无论使用免构建手写文件还是 Vite 工程化构建，宿主只识别统一的自包含插件目录结构（`manifest.toml` + 可选 `index.js` / `ui.html` / `templates/*.typ` / `trees/*.toml` / `achievements/*.toml` / `nav/*.toml` / `feeds/*.toml` / `pack/pack.toml` 或 `.kpack.tar.zst`）。基于能力声明，插件分为七种主要模式：

| 模式 | 关键声明 | 运行环境 | 适用场景与开发文档 |
| :--- | :--- | :--- | :--- |
| **OJ 数据源插件** (`oj_source`) | `capabilities = ["oj_source"]` + `[permissions].domains` | Core QuickJS 沙箱 | 同步 OJ 账号、提交记录、Rating 历史与比赛列表。主仓库内置 `codeforces`、`atcoder`。详见 [OJ 数据源与扩展点](./oj-and-extensions.md)。 |
| **无头表单工具** (Headless `tool`) | `capabilities = ["tool"]` + `[[tools]]`（无 `ui_entry`） | Core QuickJS 沙箱 | 输入表单由桌面端 `HeadlessToolRunner` 自动渲染，同时支持 CLI（`xcpc tool`）调用。官方示例：`complexity-mem`、`string-lab`。详见 [工具插件开发](./tool-plugins.md)。 |
| **纯 Web 自定义界面工具** (`<WebView>` `tool`) | `capabilities = ["tool"]` + `ui_entry = "ui.html"` | 桌面端隔离 `<WebView>`（可搭配 `index.js` 后端） | 需要 Canvas2D、SVG 或高频交互的工具界面，通过 `window.xcpc` 桥接宿主能力与主题变量。官方示例：`graph-editor`、`math-bitwise`。详见 [工具插件开发](./tool-plugins.md)。 |
| **排版模板插件** (`template`) | `capabilities = ["template"]` + `[[templates]]`（可选 `font_dirs`） | 引擎只读虚拟挂载 `/plugins/<id>/...` | 分发题面、题解（`kind = "editorial"`）或团队参考手册（TRD）Typst 排版模板与配套字体，支持 `plugin:<id>/<tpl>` 活引用、一键复制到工作区与冻结快照归档。详见 [排版模板插件开发](./template-plugins.md)。 |
| **训练成长包插件** (`training_pack`) | `capabilities = ["training_pack"]` + `[[skill_trees]]` / `[[problem_sheets]]` / `[[achievement_packs]]` | Core 声明式校验与求值（零 JS、免信任弹窗） | 分发自定义算法技能树预设（`preset`）、叠加节点（`overlay`）、精选训练题单与声明式里程碑成就包。详见 [训练成长包开发](./training-packs.md)。 |
| **信息源插件** (`info_source`) | `capabilities = ["info_source"]` + `[[nav_packs]]` / `[[declarative_feeds]]` / `[[info_feeds]]` / `[[board_sources]]` / `nav_dynamic` | Core 声明式解析（零 JS、免信任弹窗）或 Core QuickJS 沙箱 | 为「信息」空间提供精选资源导航包、纯声明式公告提取规则、动态资讯流抓取（`fetchInfoFeed` / `fetchInfoNav`）或赛站榜单索引与外榜适配（`fetchBoardIndex` / `fetchBoardContest`）。详见 [OJ 数据源与扩展点](./oj-and-extensions.md#info-source)。 |
| **知识包插件** (`knowledge_pack`) | `capabilities = ["knowledge_pack"]` + `[[knowledge_packs]]` | Core 声明式索引（零 JS、免信任弹窗） | 为「信息 → 百科」分发离线算法知识包目录或 `.kpack.tar.zst` 归档（单包上限 64 MiB，附带 CC BY-SA 4.0 TASL 署名）。详见 [OJ 数据源与扩展点](./oj-and-extensions.md#knowledge-pack)。 |

除上述七种主形态外，`manifest.toml` 还支持 `commands`（命令面板入口）、`importer`（自定义导入器）、`exporter`（自定义导出器）与 `credentials`（系统凭据托管）扩展点。完整字段定义见仓库内的 [`manifest.schema.json`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/manifest.schema.json) 与 [`host.d.ts`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/host.d.ts)。

---

## 内置插件与官方插件仓库

为保持主仓库构建零 Node 依赖，XCPC Workstation 对内置插件与外置工具做了清晰边界划分：

- **主仓库内置插件**：内置 `codeforces` 与 `atcoder` 两个核心 `oj_source` 插件（开箱用于「训练」空间同步），以及 `xcpc-official` 信息源插件（提供官方公告与版本更新日志）。如需本地定制内置插件，可执行 `xcpc plugin export <id>` 将其导出到 `<dataDir>/plugins/<id>/` 覆写（卸载后自动恢复内置版本）。
- **官方插件仓库（`xcpc-plugins`）**：官方离线工具维护在独立仓库 [lihaoze123/xcpc-plugins](https://github.com/lihaoze123/xcpc-plugins)，桌面端与 CLI 默认预置订阅其索引地址：
  ```text
  https://github.com/lihaoze123/xcpc-plugins/releases/download/official-latest/index.json
  ```
  如需指向自建镜像，可在 **「设置 → 扩展 → 仓库源」** 开启并配置 **官方插件源国内镜像**（支持主源与镜像自动回退，仍执行 SHA-256 校验），或通过环境变量 `XCPC_OFFICIAL_PLUGIN_REPO` / `XCPC_OFFICIAL_PLUGIN_REPO_MIRROR` 覆盖默认地址。

官方仓库预置的核心工具插件包括：

| 插件 ID | 形态 | 能力简介 |
| :--- | :--- | :--- |
| `graph-editor` | `<WebView>` 工具 | 图论与几何画板，支持 60fps Canvas2D 交互、改边表保留节点坐标与出版级出图。 |
| `math-bitwise` | `<WebView>` 工具 | 数论与位运算工作台，支持毫秒级位格翻转、模运算与进制转换。 |
| `codesnap` | `<WebView>` 工具 | 高清代码截图工具，支持多配色主题、渐变/透明背景与一键复制 PNG。 |
| `profile-card` | `<WebView>` 工具 | 选手名片生成器，按段位色生成 Codeforces / AtCoder 分享卡片。 |
| `complexity-mem` | 无头表单工具 | 算法时间复杂度与静态数组内存占用快速估算。 |
| `string-lab` | 无头表单工具 | 字符串算法调试器（前缀函数、Z 函数、哈希、SAM/SA 等辅助分析）。 |

---

## 安装与管理插件

### 桌面端管理

- **扩展管理（设置 → 扩展）**：「设置 → 扩展」集中管理全部插件：浏览已订阅仓库中的扩展，安装、更新、卸载、启用/禁用、信任授权、恢复内置版本、填写插件凭据，并管理仓库源。顶部可按「工具 / 信息源 / 知识库 / OJ / 题面版式 / 其他」筛选，声明了多种能力的插件会出现在每个相关类型下，行内标签列出它的全部类型。安装声明了敏感权限的插件时会直接弹出权限确认框，确认后即完成安装流程。
- **就地获取（「获取更多」弹窗与选手推荐包）**：在用到扩展的地方直接浏览和安装对应类型，不必离开当前页面：信息的导航、动态、榜单三段与管理源弹窗（按所在段只列提供导航、订阅或榜单的信息源插件）、百科与知识库管理（知识包）、「设置 → 账号」的「添加 OJ…」（OJ 插件）、「设置 → 题面版式」与缺少版式时的提示（题面版式），以及工具空间（工具）。弹窗顶部提供 **「选手常用推荐包」**，可一次装配国内常用 OJ 同步、开放榜单源、OI-wiki 知识包与图论画板，并将多个插件的权限声明合并为单次确认弹窗。装好后当前页面自动刷新；已装但停用的插件可在弹窗里直接启用。弹窗底部「管理扩展」进入「设置 → 扩展」。
- **工具空间（默认 `Ctrl+6`，隐藏「出题」空间时顺移为 `Ctrl+5`）**：只负责运行已安装的工具。左栏列出工具，底部「获取工具」打开只列工具的「获取更多」弹窗；尚未安装工具时显示空态，同样提供「获取工具」。纯 Web 工具直接全高展示自身工具栏与画布，不叠放冗余宿主标题栏。
- **OJ 账号与同步设置（设置 → 账号）**：前往 **「设置 → 账号」** 管理各平台 OJ 账号 Handle、内置网页登录、手动 Cookie（收起于该行 `⋯` 菜单）与同步开关，并可在底部通过 **「添加 OJ…」** 打开只列 OJ 插件的「获取更多」弹窗按需安装。

### CLI 管理（`xcpc plugin`）

`xcpc plugin` 与桌面端共用同一套插件管理器与 `<dataDir>/plugins/` 目录：

```bash
# 查看已安装的内置插件与外部插件
xcpc plugin list

# 查看订阅仓库列表与可安装目录（支持按关键词搜索）
xcpc plugin repo list
xcpc plugin repo catalog
xcpc plugin repo catalog graph

# 从订阅仓库按 ID 安装，或从本地目录 / .zip 包安装
xcpc plugin install graph-editor
xcpc plugin install ./my-tool-0.1.0.zip
xcpc plugin install ./my-tool-dir

# 启用、禁用与卸载插件
xcpc plugin enable graph-editor
xcpc plugin disable graph-editor
xcpc plugin uninstall graph-editor

# 添加或移除自定义 HTTPS 插件仓库
xcpc plugin repo add https://example.org/xcpc-plugins/index.json --name "Team Plugins"
xcpc plugin repo remove https://example.org/xcpc-plugins/index.json
```

> 若安装的外部插件声明了外网域名、凭据或工作区只读权限，安装后默认处于 `pending_trust` 状态，需在桌面端弹窗确认或执行 `xcpc plugin trust <id>` 后方可运行。详见 [安全边界与信任门控](./security.md)。

---

## 通过 CLI 运行无头工具（`xcpc tool`）

所有已启用且提供无头逻辑的 `tool` 插件均可通过 `xcpc tool` 直接在终端调用，支持 `--json` 输出以便脚本或 Agent 编排：

```bash
# 列出全部已启用的工具及其输入 Schema
xcpc tool list

# 使用 --input key=value 运行工具（数字与布尔值按 JSON 解析）
xcpc tool run complexity-mem:estimate --input n=200000 --input log=true

# 或使用 --input-json 传入完整 JSON 对象（与 --input 合并，后者优先级更高）
xcpc tool run my-calc:powmod --input-json '{"a":2,"b":10,"m":998244353}' --json
```

---

## 延伸阅读

- [安全边界与信任门控](./security.md)：了解 `pending_trust` 信任门、QuickJS 沙箱、三层 WebView 隔离与防逃逸校验。
- [插件开发指南](./development.md)：`@xcpc-workstation/plugin-sdk` 安装、`xcpc plugin init` 脚手架、热重载联调、校验打包与社区上架流程。
- [工具插件开发](./tool-plugins.md)：无头表单工具与纯 Web `<WebView>` 工具完整示例、输入输出块、桥接 API 与主题变量。
- [排版模板插件开发](./template-plugins.md)：分发自定义题面、题解与团队参考手册（TRD）Typst 排版模板与字体包。
- [训练成长包开发](./training-packs.md)：编写零 JS 声明式算法技能树预设、叠加节点与里程碑成就包。
- [OJ 数据源与扩展点](./oj-and-extensions.md)：接入自定义 OJ 平台，以及编写命令面板、导入导出器与工作区读写插件。
