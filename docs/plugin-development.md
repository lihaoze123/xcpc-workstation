# 插件开发指南（Plugin Development Guide）

本文档是 **XCPC Workstation 插件开发者的唯一事实源**（对应当前版本 `v0.9.0` 周期与 `@xcpc-workstation/plugin-sdk` `v0.5.0`）。

外部 AI 助手可在项目根目录通过 `npx skills add lihaoze123/xcpc-workstation --skill xcpc-plugin-creator` 安装插件开发 Skill。安装指令与 `xcpc plugin` 工具链相互独立。

> **防漂移约定**：本文档只阐述架构模型、安全边界、开发工作流与最小可运行示例，**不复制**详尽的字段表与方法签名。所有权威 API 契约与清单字段以仓内类型定义和 Schema 为准：
> - QuickJS 宿主 API 与插件导出契约：[packages/plugin-sdk/host.d.ts](../packages/plugin-sdk/host.d.ts)
> - WebView `window.xcpc` 能力桥接：[packages/plugin-sdk/ui.d.ts](../packages/plugin-sdk/ui.d.ts)
> - Vite 单文件构建插件选项：[packages/plugin-sdk/vite.d.ts](../packages/plugin-sdk/vite.d.ts)
> - `manifest.toml` JSON Schema：[packages/plugin-sdk/manifest.schema.json](../packages/plugin-sdk/manifest.schema.json)

---

## 1. 插件架构与七种开发模式

无论使用免构建手写文件还是 Vite 工程化构建，宿主始终只识别单一、自包含的插件目录结构：

- `manifest.toml`（必需）：插件元数据、能力声明、权限与工具/命令/模板/成长包/信息源/知识包定义。
- `index.js`（默认入口；纯声明式 `template` / `training_pack` / 纯声明式 `info_source` / `knowledge_pack` 插件无需提供）：运行在 Core **QuickJS 沙箱** 中的无头逻辑，桌面端、CLI 与 MCP 共用。
- `ui.html`（可选，由 `ui_entry = "ui.html"` 声明）：运行在桌面端 **纯 Web `<WebView>` 沙箱** 中的自定义界面，必须是单文件自包含 HTML（JS/CSS/资源全部内联）。
- `templates/*.typ`、`assets/*` 与可选 `font_dirs`（排版模板插件声明）：纯声明式 Typst 模板与配套字体资源。
- `trees/*.toml`、`sheets/*.toml` 与 `achievements/*.toml`（训练成长包插件声明）：纯声明式算法技能树（预设或叠加）、精选训练题单与里程碑成就包。
- `nav/*.{toml,json}` 与 `feeds/*.{toml,json}`（信息源插件声明）：纯声明式资源导航包与 Tier-2 非图灵完备提取描述符。
- `pack/pack.toml`、`pack/LICENSE`、`pack/docs/*` 或 `.kpack.tar.zst`（知识包插件声明）：纯声明式离线算法百科内容包与 CC BY-SA 4.0 TASL 署名元数据。

基于上述产物，插件主要有七种形态：

### 模式 A：OJ 数据源插件（`oj_source`）

- 在 `manifest.toml` 中声明 `capabilities = ["oj_source"]` 与 `[permissions].domains`，并可声明原生题目难度体系 `[difficulty]`（`kind = "rating"` 或 `kind = "tiers"`）、可选账号/比赛 Rating 色阶 `[rating]`（未声明且 `[difficulty].kind == "rating"` 时自动复用 `[difficulty]`）、`[oj]`（`short_name` / `handle_placeholder` / `handle_placeholder_en` / `slug_prefix`）以及桌面端内置网页登录 `[oj.web_login]`（`login_url` / `origin` / `check_js` / `extract_handle_js`）。
- 运行在 Core QuickJS 沙箱内，通过 `host.http.fetch`（支持 `responseType: "text" | "base64"`；当插件启用 `[oj.web_login]` 且未显式设置 `Cookie` 请求头时，桌面端自动通过隐藏同源 WebView 代理以携带 `HttpOnly`/反爬 Cookie）、`host.html.select`、`host.credentials.get`、`host.session.isLoggedIn()`、`host.kv` 等宿主能力同步账号、提交记录、Rating 历史与比赛列表。插件直接上报平台原生 `raw_rating`（不再实现 `normalizeRating` 换算）；Core、CLI 与 MCP 中的跨平台排序、热力图当日最难题判定及成就难度阈值由宿主按**三层优先级链**解析：单题覆写（`oj_sync.db`）→ 平台级用户覆写（`sync_config.json`）→ 插件 `[difficulty]` 默认优先级（桌面端界面仅展示平台原生难度，不暴露优先级配置 UI）。
- 导出契约见 [`OjSourcePlugin`](../packages/plugin-sdk/host.d.ts)。主仓库内置的 `codeforces` 与 `atcoder` 即为此模式。

### 模式 B：无头表单工具（Headless `tool`）

- 声明 `capabilities = ["tool"]` 与 `[[tools]]`（含 `[[tools.inputs]]`），**不声明** `ui_entry`。
- 仅提供 `index.js` 并导出 `runTool(toolId, inputs, ctx)`，返回结构化 `ToolExecutionResult`（文本、Markdown、表格、图、SVG、PNG 等块）。
- 桌面端自动使用原生 `HeadlessToolRunner` 根据 `inputs` 渲染表单并展示结果；同时天然支持 `xcpc plugin test`、CLI 与 MCP 调用。官方插件 `complexity-mem`、`string-lab` 即为此模式。

### 模式 C：纯 Web 自定义界面工具（`<WebView>` `tool`）

- 在模式 B 基础上声明 `ui_entry = "ui.html"`（可同时保留 `index.js` 作为 QuickJS 计算/CLI/MCP 后端，并可搭配 `commands` 在命令面板中一键打开）。
- 桌面端将 `ui.html` 加载进隔离的 `<WebView>`，不叠放重复的宿主顶栏（插件自带工具栏直接贴顶占满主内容区，左侧插件栏支持用户折叠以扩大画布），并注入：
  - 类型化的 `window.xcpc` 能力桥接（含 `runTool`、`storage`、`workspace`、`oj.listAccounts`、`clipboard`、`files`；其中 `clipboard.writeImage` 在 Windows 上同时写入 `CF_DIB` 与 `"PNG"` 双格式，确保粘贴至编辑器、聊天软件与绘图工具均生效）；
  - 可选的宿主主题 CSS 变量（`--xcpc-*` 与 `data-theme="light|dark"`）、应用内嵌字体 `@font-face`（`Inter` 与 `JetBrains Mono`，经 `data:` 内联提供，Canvas/SVG 重绘建议监听 `document.fonts.ready`）以及低优先级 `:where(...)` 基础样式（`6px` 细滚动条、适配深浅主题的 `<select>` 下拉箭头、按钮字体继承与不折行），消除 Linux WebKitGTK 与 Windows WebView2 的控件观感差异且不影响插件自定义样式覆盖。
- 宿主只管能力不管样式：你可以使用原生 HTML/TS/CSS、Canvas2D、SVG，或通过 Vite 打包 Preact/React 等任意标准前端框架。为控制桌面端内存，离开「工具」空间超过 15 秒后宿主会自动卸载空闲 `<WebView>` 实例，请通过 `xcpc.storage` 持久化可恢复状态。官方插件 `graph-editor`、`math-bitwise`、`codesnap` 即为此模式。

### 模式 D：排版模板插件（`template`）

- 在 `manifest.toml` 中声明 `capabilities = ["template"]`、`[[templates]]`（`id` / `entry` / `kind = "statement" | "editorial" | "trd"`）及可选 `font_dirs = ["fonts"]`，**无需提供 `index.js`**，也**不触发**敏感权限信任弹窗。
- 引擎将插件目录以只读虚拟路径挂载至 `/plugins/<plugin-id>/...`，模板复用标准 `#let render(doc)` 与 `#let schema` 契约，可按需加载插件内嵌字体（单字体上限 `25 MiB`、解压总包上限 `64 MiB`）。
- 工作区通过 `plugin:<plugin-id>/<template-id>` 活引用插件模板，支持 CLI `--template plugin:<id>/<tpl>`、`xcpc template eject` 一键复制到工作区 `templates/` 脱离插件依赖，以及在冻结比赛/TRD 时自动完整快照进 `snapshot/template/`。

### 模式 E：训练成长包插件（`training_pack`）

- 在 `manifest.toml` 中声明 `capabilities = ["training_pack"]`，可任意组合声明 `[[skill_trees]]`（`id` / `name` / `mode = "preset" | "overlay"` / `entry`）、`[[problem_sheets]]`（`id` / 可选 `name` / `entry`，兼容别名 `file`）与 `[[achievement_packs]]`（`id` / `name` / `entry`），**无需提供 `index.js`**，未声明敏感权限时**不触发** `pending_trust` 信任弹窗。
- `mode = "preset"` 提供可独立切换的技能树预设（引用名 `plugin:<plugin-id>/<tree-id>`，可在工作区 `training/progression.toml` 中通过 `preset = "plugin:<plugin-id>/<tree-id>"` 或桌面端预设选择器启用）；`mode = "overlay"`、`[[problem_sheets]]` 与 `[[achievement_packs]]` 按插件 ID 字典序确定性加载叠加。题单章节可通过 `skill_nodes = ["..."]` 绑定技能节点，技能节点亦可通过 `sheet_sections = ["<sheet_id>/<section_id>"]` 反向绑定，由引擎合并为双向索引驱动 0–100 统一熟练度。
- Core 在加载与 `xcpc plugin check` 阶段强制执行安全护栏：仅读取插件目录内的 UTF-8 `.toml` 文件（拒绝 `..` 路径穿越与任何符号链接），单包总文件大小 `≤ 2 MiB`，单棵技能树 `≤ 16` 领域与 `≤ 256` 节点并执行 DAG 拓扑排序环检测，单份题单 `≤ 256` 章节与 `≤ 2000` 条目且链接仅允许 `http://`/`https://`（未知 `skill_nodes` 仅输出 warning 不阻断加载），单包成就 `≤ 128` 项并校验图标白名单与 26 种声明式 `metric` 原语合法性；校验失败的成长包会被记录结构化错误并安全跳过，不影响其他插件与内置图谱。

### 模式 F：信息源插件（`info_source`）

- 在 `manifest.toml` 中声明 `capabilities = ["info_source"]`，支持两种可组合形态：
  - **纯声明式（零 JS、免信任弹窗）**：声明 `[[nav_packs]]`（`.toml` 或 `.json` 精选资源导航清单）与/或 `[[declarative_feeds]]`（Tier-2 非图灵完备 HTML/JSON 提取描述符），**无需提供 `index.js`**，未声明敏感权限时**不触发** `pending_trust`。
  - **QuickJS 动态信息源**：声明 `[[info_feeds]]`（需导出 `fetchInfoFeed(ctx)`）、`nav_dynamic = true`（需导出 `fetchInfoNav()`）与/或 `[[board_sources]]`（需导出 `fetchBoardIndex(ctx)` 与可选 `fetchBoardContest(ctx)`），需要 `entry = "index.js"`；若声明 `[permissions].domains` / `[[credentials]]` / `workspace_*`，一律进入 `pending_trust = true` 信任门。
- Core 在加载与 `xcpc plugin check` 阶段强制执行安全护栏：仅读取插件目录内 UTF-8 `.toml` / `.json` 文件（拒绝 `..` 路径穿越与任何符号链接）；单插件所有 `nav_packs` 总大小 `≤ 2 MiB`，单包 `≤ 64` 分类、`≤ 1000` 条目、ID 唯一；分类 `layout` 仅允许 `"grid"`（默认）或 `"table"`（支持 `column_labels.{copy, meta, note}`）；每条导航项至少包含非空 `url`（仅允许 `http://`/`https://`）或 `copy_value`（`≤ 256` 字符），可选 `copy_label` / `meta` / `note` / `detail`（`≤ 4096` 字符）与 `icon`（导航包内相对路径的 `.png` / `.svg` / `.ico` / `.jpg` / `.webp` / `.gif` 文件，`≤ 256 KiB`，不得越出插件目录；或 `https://` 图标地址；QuickJS `fetchInfoNav()` 只接受 `https://`）。省略 `icon` 时，桌面端直接从条目网址所在站点获取 favicon（不经第三方服务、不带 `Referer`，缓存于 `<dataDir>/favicons/`），取不到时显示首字母徽标；单个 `declarative_feeds` 描述符 `≤ 256 KiB`、`schema_version = 1`、URL 强制 `https://`（本地回环豁免）、`mode` 仅限 `"html"` 或 `"json"`。
- 宿主按上述声明推导插件填充的信息分段（`provides`：`nav` / `feed` / `board`），用于「获取更多」弹窗的按段筛选，见 §3.5。
- 导出契约见 [`InfoSourcePlugin`](../packages/plugin-sdk/host.d.ts)。

### 模式 G：知识包插件（`knowledge_pack`）

- 在 `manifest.toml` 中声明 `capabilities = ["knowledge_pack"]` 与 `[[knowledge_packs]]`（`id` / 本地化 `name` / `path` / 可选 `license` / 可选 `upstream_repo`），指向插件目录内的知识包目录（含只读 `pack.toml`、`LICENSE` 与 `docs/`）或预编译的 `.kpack.tar.zst` 归档。**无需提供 `index.js`**，未声明敏感权限时**不触发** `pending_trust` 信任弹窗。
- Core 在加载与 `xcpc plugin check` 阶段强制执行安全与许可护栏：
  - **路径隔离与体积门禁**：拒绝 `..` 路径穿越与任何符号链接逃逸；单个知识包目录或 `.kpack.tar.zst` 归档上限 **`64 MiB`**（超限时通过 `xcpc info wiki pack-build` 自动拆分带 `media.toml` 与 SHA-256 校验的伴生媒体包 `*-media.kpack.tar.zst`，导入主包时同目录自动叠加，也可事后单独导入并持久化在独立 media overlay 目录，插件升级不丢图），`pack.toml` 上限 `2 MiB`；
  - **严格只读元数据**：`pack.toml` 仅允许声明只读知识包元数据，禁止任何脚本、模板覆写或远端拉取键（如 `script`/`entry`/`fetch`/`remote_url`/`permissions`/`domains` 等）；
  - **署名与许可校验**：CC BY-SA 4.0 与非商用（NonCommercial / CC BY-NC-SA 等）知识包必须在 `pack.toml` 提供完整 TASL 四要素（`[attribution]`：`title`、`author`、`source`、`license_url`）并附带 `LICENSE` 文件（MIT 等宽松协议可省略 `[attribution]`）。
- 完整 TypeScript 契约（`KnowledgePackSpec`、`KnowledgePackMeta`、`KnowledgePackTaslAttribution`、`KnowledgePackLayoutFlavor`）见 [`packages/plugin-sdk/host.d.ts`](../packages/plugin-sdk/host.d.ts)。

> 除上述七种主形态外，`manifest.toml` 还支持 `commands`、`importer`、`exporter`、`credentials` 扩展点。宿主侧同时为 QuickJS 与 WebView 统一提供完整的工作区只读投影（题目、比赛、算法模板、TRD）、受控工作区写接口（`workspace_write`）、纯内存无磁盘 `renderTypst` / `renderMath` 渲染，以及 QuickJS 内存 ZIP（`host.archive.*`）、`host.crypto.sha256` 与 WebView `files.{saveBinary, pickFiles}`，详见 [`manifest.schema.json`](../packages/plugin-sdk/manifest.schema.json)、[`host.d.ts`](../packages/plugin-sdk/host.d.ts) 与 [`ui.d.ts`](../packages/plugin-sdk/ui.d.ts)。

---

## 2. 安全边界与沙箱机制

所有安全边界均在 Core 与桌面宿主层强制执行，插件无法绕过：

### 2.1 Core 强制信任门（`pending_trust`）

- 任何外部来源（本地目录、`.zip`、订阅仓库、CLI、`xcpc plugin link`）安装的插件，只要在 `manifest.toml` 中声明了以下任一敏感权限，安装后一律进入 `pending_trust = true` 状态，调用会被 Core 拒绝（`PLUGIN_UNTRUSTED`）：
  - `[permissions].domains` 非空（网络请求白名单，禁止通配符 `"*"`）
  - `[permissions].workspace_read = true`（只读访问当前工作区题目、比赛、算法模板与 TRD，绝不暴露宿主机绝对路径）
  - `[permissions].workspace_write = true`（受控领域级写入：`createProblem` / `updateProblem` / `setSamples` / `upsertSnippet`；禁止删除题目/模板与比赛解冻，严格遵守 `--read-only`、原子写入与冻结保护）
  - `[[credentials]]` 非空（读取凭据）
- 纯声明式插件（仅声明 `template`、`training_pack`、`knowledge_pack` 与/或纯声明式 `info_source` 且无上述敏感权限）免信任弹窗，安装即可使用。
- 用户必须在桌面端确认弹窗中放行，或执行 `xcpc plugin trust <id>` 后方可执行。
- Core 记录每个已安装插件的 `source_repo`：发生跨仓库覆写或升级时权限范围扩大，都会自动重置为 `pending_trust = true`。

### 2.2 三层 WebView 隔离

1. **原生能力封锁**：桌面端 [`apps/desktop/nsh.json`](../apps/desktop/nsh.json) 声明 `capabilities.webview.hosts = []`，在 WebKitGTK / WebView2 策略层硬性禁止 WebView 发起任何直接网络请求或外部导航（仅放行本地宿主受控壳文档 `about:blank` / WebView2 `data:text/html`）。
2. **受控外层壳 + Sandboxed Iframe**：宿主生成受控外层 HTML 壳，在字节 0 注入严格 CSP：
   ```text
   default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; connect-src 'none'; form-action 'none'; base-uri 'none';
   ```
   插件的 `ui.html` 被放入 `<iframe sandbox="allow-scripts" srcdoc="...">`（无 `allow-same-origin`、无 `allow-top-navigation`），彻底杜绝外链资源、Cookie/Storage 越权或通过注释/前置脚本绕过 CSP。
3. **每次挂载独立 `bridgeToken`**：外层壳持有每次挂载随机生成的 `bridgeToken`（不暴露给 iframe），仅中继满足 `ev.source === frame.contentWindow && ev.origin === "null"` 的消息给宿主校验。宿主不向未授权插件暴露 `clipboard.readText`、`clipboard.readImage` 或 `openExternal`。

### 2.3 QuickJS 沙箱、仓库协议与软链防护

- **QuickJS 沙箱**：`index.js` 环境中没有 Node 内置模块（`fs`/`http`/`child_process` 等），也没有浏览器 DOM（`window`/`document`/`localStorage`/`XMLHttpRequest`）；使用 `@xcpc-workstation/plugin-sdk/vite` 时会在编译期拦截上述禁用导入与全局引用。
- **仓库源与下载校验**：插件仓库 URL 强制 **HTTPS**（仅豁免本地回环地址 `127.0.0.1` / `localhost` / `::1`），且重定向逐跳校验 HTTPS；安装包下载强制校验 SHA-256 与防 Zip Slip 路径穿越。
- **开发软链隔离**：`xcpc plugin link <dir>` 仅放行登记在 `plugin_links.json` 中的顶层插件目录，目录内部任何试图逃逸出插件根的符号链接均会被拒绝（`SYMLINK_ESCAPE`）。

---

## 3. 开发工作流

### 3.1 安装 `@xcpc-workstation/plugin-sdk`

`@xcpc-workstation/plugin-sdk` 已发布至 npm，直接安装为开发依赖即可：

```bash
npm install -D @xcpc-workstation/plugin-sdk
```

使用 `xcpc plugin init --vite` 创建项目时，上述依赖会自动写入 `package.json`。

### 3.2 初始化脚手架（`xcpc plugin init`）

CLI 同时支持 **免构建（零 Node 依赖）** 与 **Vite + TypeScript 工程化** 两条轨道：

```bash
# 1. 免构建轨道（默认 --kind tool，生成 manifest.toml + index.js + ui.html）
xcpc plugin init ./my-tool

# 免构建 OJ 插件（生成 manifest.toml + index.js）
xcpc plugin init ./my-oj --kind oj

# 免构建排版模板插件（生成 manifest.toml + templates/sample.typ + assets/badge.svg）
xcpc plugin init ./my-template --kind template

# 免构建训练成长包插件（生成 manifest.toml + trees/starter.toml + achievements/starter.toml）
xcpc plugin init ./my-training-pack --kind training-pack

# 免构建信息源插件（生成 manifest.toml + nav/starter.toml）
xcpc plugin init ./my-info-source --kind info-source

# 免构建知识包插件（生成 manifest.toml + pack/pack.toml + pack/LICENSE + pack/docs/index.md）
xcpc plugin init ./my-knowledge-pack --kind knowledge-pack

# 2. Vite + TypeScript 轨道（自动配置 @xcpc-workstation/plugin-sdk/vite 单文件打包）
xcpc plugin init ./my-tool --kind tool --vite
cd ./my-tool
npm install
npm run build
```

> 在编辑器中为 `manifest.toml` 首行保留 `# yaml-language-server: $schema=./node_modules/@xcpc-workstation/plugin-sdk/manifest.schema.json`（或配合 Taplo 配置），即可获得自动补全与静态校验。

### 3.3 本地联调与按插件热重载（`link` / `test` / `watch`）

桌面端内置按插件粒度的文件监听，仅重载发生变更的插件，编辑或重建不会重置其他已打开的工具页面。

- **免构建插件**：直接链接源码目录，保存 `manifest.toml` / `index.js` / `ui.html` 即刻生效：
  ```bash
  xcpc plugin link ./my-tool
  ```
- **Vite 工程化插件**：先构建一次，链接产物目录 `dist/`，再开启增量监听构建：
  ```bash
  npm run build
  xcpc plugin link ./dist
  npm run dev   # 等价于 vite build --watch，每次保存自动更新 dist/ 并触发桌面端热重载
  ```
- **信任敏感权限**（若声明了 `domains` / `credentials` / `workspace_read`）：
  ```bash
  xcpc plugin trust my-tool
  ```
- **无头快速单测**（无需安装，直接在 QuickJS 沙箱中执行导出函数）：
  ```bash
  # 工具插件默认调用 runTool，传入 [toolId, inputs]
  xcpc plugin test ./dist runTool --args '["hello", {"text":"XCPC"}]'

  # OJ 插件默认调用 verify
  xcpc plugin test ./my-oj verify --args '{"handle":"tourist"}'
  ```
- **开发完成后取消链接**（不删除源码目录）：
  ```bash
  xcpc plugin unlink my-tool
  ```

### 3.4 校验与打包（`check` / `pack`）

```bash
# 校验 manifest、路径沙箱、QuickJS 导出与 ui_entry（支持 --json）
# 注意：Vite 项目应校验产物目录 dist/，而不是源码根目录
xcpc plugin check ./dist

# 校验并打包为干净的分发 .zip（默认输出到父目录 <id>-<version>.zip，避免触发热重载），同时打印 SHA-256
xcpc plugin pack ./dist
# 或指定输出路径
xcpc plugin pack ./dist -o ./release/my-tool-0.1.0.zip
```

### 3.5 发布与社区收录

将 `xcpc plugin pack` 生成的 `.zip` 上传至你的 GitHub Release 后：
- 用户可直接通过本地路径或 `xcpc plugin install <path-or-id>` 安装；
- 若希望上架到默认内置的官方索引，向 [`lihaoze123/xcpc-plugins`](https://github.com/lihaoze123/xcpc-plugins) 提交 PR，在 `registry.toml` 中登记元数据、`download_url`（HTTPS）与 `sha256`，CI 会自动下载校验并合入 `index.json`。
- 索引条目（`RepoPluginEntry`）的 `provides` 字段（`nav` / `feed` / `board`）不手写：`xcpc plugin check --json` 按 manifest 推导并输出（`[[nav_packs]]` / `nav_dynamic` → `nav`，`[[info_feeds]]` / `[[declarative_feeds]]` → `feed`，`[[board_sources]]` → `board`，非 `info_source` 插件为空），索引生成脚本原样写入；已安装插件直接从 manifest 判断。桌面端信息各段的共用「获取更多」弹窗按它只列对应插件；缺少该字段的旧索引条目在信息的每一段都会列出。

---

## 4. 最小可运行示例

### 4.1 无头表单工具（免构建）

目录结构：`my-calc/{manifest.toml, index.js}`。

`manifest.toml`：

```toml
id = "my-calc"
name = "模运算小工具"
version = "0.1.0"
description = "快速计算 (a^b) mod m"
entry = "index.js"
capabilities = ["tool"]

[permissions]
domains = []
workspace_read = false

[[tools]]
id = "powmod"
name = "快速幂"

[[tools.inputs]]
name = "a"
label = "底数 a"
kind = "number"
default = 2
required = true

[[tools.inputs]]
name = "b"
label = "指数 b"
kind = "number"
default = 10
required = true

[[tools.inputs]]
name = "m"
label = "模数 m"
kind = "number"
default = 998244353
required = true
```

`index.js`：

```js
export function runTool(toolId, inputs) {
  if (toolId !== "powmod") {
    throw new Error(`Unknown tool: ${toolId}`);
  }
  let base = BigInt(inputs.a ?? 0);
  let exp = BigInt(inputs.b ?? 0);
  const mod = BigInt(inputs.m ?? 1);
  if (mod <= 0n || exp < 0n) {
    throw new Error("要求 m > 0 且 b >= 0");
  }
  let ans = 1n % mod;
  base = ((base % mod) + mod) % mod;
  while (exp > 0n) {
    if (exp & 1n) ans = (ans * base) % mod;
    base = (base * base) % mod;
    exp >>= 1n;
  }
  return {
    summary: `结果 = ${ans}`,
    blocks: [
      { type: "text", title: "快速幂结果", content: ans.toString(), monospace: true },
    ],
  };
}
```

### 4.2 纯 Web `<WebView>` 工具（Vite + `@xcpc-workstation/plugin-sdk`）

演示 `window.xcpc`（通过 `getXcpc()` 获取）的 `storage`、主题同步、`toast` 与文件导出，以及 `@xcpc-workstation/plugin-sdk/vite` 单文件打包配置。

`vite.config.ts`：

```ts
import { defineConfig } from "vite";
import { xcpcPlugin } from "@xcpc-workstation/plugin-sdk/vite";

export default defineConfig({
  plugins: [xcpcPlugin()],
});
```

`manifest.toml`（关键字段）：

```toml
id = "scratchpad"
name = "草稿本"
version = "0.1.0"
entry = "index.js"
ui_entry = "ui.html"
capabilities = ["tool"]

[permissions]
domains = []
workspace_read = false

[[tools]]
id = "stats"
name = "字数统计"
```

`index.html`：

```html
<!doctype html>
<html lang="zh-CN">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>草稿本</title>
  </head>
  <body>
    <div id="app"></div>
    <script type="module" src="/src/main.ts"></script>
  </body>
</html>
```

`src/main.ts`：

```ts
import { getXcpc } from "@xcpc-workstation/plugin-sdk/ui";

const xcpc = getXcpc();
const root = document.getElementById("app")!;

root.innerHTML = `
  <main style="padding:16px;font-family:var(--xcpc-font-sans);color:var(--xcpc-fg);background:var(--xcpc-bg);min-height:100vh;">
    <textarea id="note" rows="8" style="width:100%;background:var(--xcpc-card);color:var(--xcpc-card-fg);border:1px solid var(--xcpc-border);border-radius:8px;padding:8px;"></textarea>
    <div style="margin-top:8px;display:flex;gap:8px;align-items:center;">
      <button id="export">导出文本</button>
      <span id="theme-badge"></span>
    </div>
  </main>
`;

const textarea = document.getElementById("note") as HTMLTextAreaElement;
const badge = document.getElementById("theme-badge")!;

// 1. 读取持久化草稿（Core 独立作用域 KvStore）
void xcpc.storage.get<string>("draft").then((saved) => {
  if (saved) textarea.value = saved;
});
textarea.addEventListener("input", () => {
  void xcpc.storage.set("draft", textarea.value);
});

// 2. 响应宿主浅色/深色主题切换（--xcpc-* CSS 变量也会自动同步）
const renderTheme = (scheme: string) => {
  badge.textContent = `当前主题：${scheme}`;
};
renderTheme(xcpc.theme.scheme);
xcpc.onThemeChange((next) => renderTheme(next.scheme));

// 3. 通过宿主能力导出文件并给出反馈
document.getElementById("export")!.addEventListener("click", async () => {
  const savedPath = await xcpc.files.saveText("note.txt", textarea.value);
  if (savedPath) {
    xcpc.toast("已导出草稿", "success");
  }
});
```

> 若不需要 Vite 构建，也可以直接手写单文件 `ui.html`，在 `<script>` 中直接访问全局 `window.xcpc`。

### 4.3 排版模板插件（`template`，零 JS）

目录结构：`my-template/{manifest.toml, templates/sample.typ}`，无需 `index.js`，免信任弹窗。

`manifest.toml`：

```toml
id = "my-template"
name = "极简题面模板"
version = "0.1.0"
capabilities = ["template"]
# 如需携带自定义字体，创建 fonts/ 目录并取消下行注释：
# font_dirs = ["fonts"]

[[templates]]
id = "clean"
name = "极简风格"
entry = "templates/sample.typ"
kind = "statement"   # statement | editorial | trd
```

`templates/sample.typ`：

```typst
#let schema = (
  name: (zh: "极简风格", en: "Clean"),
  fields: (
    (key: "body-size", label: "正文字号", type: "length", scope: "book", default: "11pt"),
  ),
)

#let render(doc) = {
  set page(paper: "a4", margin: 2cm)
  set text(size: eval(doc.options.at("body-size", default: "11pt")))
  for p in doc.problems [
    = #p.label. #p.title
    #p.body
    #pagebreak(weak: true)
  ]
}
```

> 完整字段表（`doc` 结构、`#let schema` 全部 9 种类型、`/plugins/<id>/` 虚拟路径与字体限制）见 [`website/docs/plugins/template-plugins.md`](../website/docs/plugins/template-plugins.md)。

### 4.4 训练成长包插件（`training_pack`，零 JS）

目录结构：`my-training-pack/{manifest.toml, trees/starter.toml, achievements/starter.toml}`，无需 `index.js`，免信任弹窗。

`manifest.toml`：

```toml
id = "my-training-pack"
name = "入门训练成长包"
version = "0.1.0"
capabilities = ["training_pack"]

[[skill_trees]]
id = "starter"
name = { zh = "入门路线", en = "Starter Track" }
mode = "preset"       # preset（独立预设）或 overlay（叠加到当前预设）
entry = "trees/starter.toml"

[[achievement_packs]]
id = "milestones"
name = { zh = "入门里程碑", en = "Starter Milestones" }
entry = "achievements/starter.toml"
```

`trees/starter.toml`：

```toml
[[domains]]
id = "core"
name = { zh = "基础", en = "Core" }
order = 0

[[nodes]]
id = "prefix-sum"
domain = "core"
name = { zh = "前缀和与差分", en = "Prefix Sums & Difference" }
prereqs = []
tags = ["prefix-sum", "前缀和"]

[[nodes]]
id = "bsearch"
domain = "core"
name = { zh = "二分答案", en = "Binary Search" }
prereqs = ["prefix-sum"]
tags = ["binary-search", "二分"]
```

`achievements/starter.toml`：

```toml
[[achievements]]
id = "first-ten"
title = { zh = "初出茅庐", en = "First Ten" }
description = { zh = "累计去重 AC 题目数", en = "Deduplicated AC problems" }
icon = "trophy"
kind = "tiered"
tiers = [1, 5, 10, 25]
unit = { zh = "题", en = "solved" }

[achievements.rule]
metric = "ac_count"
```

> 完整 Schema（`overlay`、`[tag_aliases]`、`[[problem_sheets]]` 与双向绑定、`[nodes.thresholds]`、全部 **26 个 `metric` 原语**及支持的过滤字段、全部 **34 个白名单图标**）见 [`website/docs/plugins/training-packs.md`](../website/docs/plugins/training-packs.md)。

### 4.5 OJ 数据源插件（`oj_source`）

目录结构：`my-oj/{manifest.toml, index.js}`；声明了 `[permissions].domains` 后需执行 `xcpc plugin trust my-oj`。

`manifest.toml`：

```toml
id = "my-oj"
name = "Example OJ"
version = "0.1.0"
entry = "index.js"
capabilities = ["oj_source"]

[permissions]
domains = ["api.example.org"]
workspace_read = false

[oj]
handle_placeholder = "输入用户名或数字 UID"
handle_placeholder_en = "Enter handle or numeric UID"
slug_prefix = "ex"

[difficulty]
kind = "tiers"

[[difficulty.tiers]]
value = 1
label = "入门"
label_en = "Beginner"
color = "#fe4c61"

[[difficulty.tiers]]
value = 2
label = "进阶"
label_en = "Intermediate"
color = "#3498db"
```

`index.js`：

```js
function verify(ctx) {
  const res = host.http.fetch({
    url: `https://api.example.org/user/${encodeURIComponent(ctx.handle)}`,
  });
  if (res.status !== 200) throw new Error(`HTTP ${res.status}`);
  return { ok: true, handle: ctx.handle };
}

function syncSummary(ctx) {
  return { handle: ctx.handle, solved_count: 0, submission_count: 0, solved_problem_keys: [] };
}

module.exports = { verify, syncSummary };
```

> **原生难度只作参考**：自 SDK `v0.4.0` 起已移除 `normalizeRating`，插件只需在 `manifest.toml` 声明 `[difficulty]`（连续 `kind = "rating"` 或离散 `kind = "tiers"`，档位字段为 `min` / `value`、`label`、`label_en`、`color`）与可选 `[rating]`，并在 `OjSubmission` / `OjProblemDetail` 中原样上报 `raw_rating`。宿主只把原生难度（标签与颜色）作为参考显示在提交、题单题目等处；自 Phase 11E 起不再有跨平台优先级换算（档位上的 `priority` 已删除，旧清单里的该字段会被忽略），分组、筛选、统计与成就门槛只用用户自评的 1–5 难度（`training/difficulty.toml` / `problem.toml` 的 `difficulty`）。
>
> 完整 OJ 导出钩子（`verify` / `syncAccount` / `syncSummary` / `syncSubmissions` / `fetchContests` / `parseProblemUrl` / `buildContestProblemUrl` / `fetchProblem`）、`[difficulty]` / `[rating]` / `[oj]` 清单说明，以及 `commands`、`importer`、`exporter`、`workspace_read`/`workspace_write`、`host.render`、`host.archive` 参考见 [`website/docs/plugins/oj-and-extensions.md`](../website/docs/plugins/oj-and-extensions.md)。

### 4.6 信息源插件（`info_source`）

#### 形态 1：纯声明式导航包（零 JS、免信任弹窗）

目录结构：`my-info-nav/{manifest.toml, nav/starter.toml}`：

`manifest.toml`：

```toml
id = "my-info-nav"
name = "My XCPC Directory"
version = "0.1.0"
capabilities = ["info_source"]

[[nav_packs]]
id = "starter"
name = { zh = "常用入口", en = "Essentials" }
entry = "nav/starter.toml"
```

`nav/starter.toml`：

```toml
schema_version = 1
name = { zh = "常用入口", en = "Essentials" }

[[categories]]
id = "oj"
name = { zh = "评测平台", en = "Online Judges" }
order = 10
layout = "grid" # 可选："grid"（默认）或 "table"（支持 column_labels.{copy, meta, note}）

[[entries]]
id = "codeforces"
category = "oj"
title = "Codeforces"
url = "https://codeforces.com" # 与 copy_value 至少提供其一
description = { zh = "高频算法竞赛与题库平台", en = "Competitive programming contests and problemset" }
tags = ["contest", "rating"]

[[categories]]
id = "directory"
name = { zh = "赛事目录与群组", en = "Directory" }
order = 20
layout = "table"

[categories.column_labels]
copy = { zh = "编号", en = "ID" }
meta = { zh = "来源", en = "Source" }
note = { zh = "备注", en = "Note" }

[[entries]]
id = "example-entry"
category = "directory"
title = "Example Entry"
copy_value = "XCPC-2026"
copy_label = { zh = "复制编号", en = "Copy ID" }
meta = { zh = "官方维护", en = "Official" }
note = { zh = "示例纯复制条目", en = "Copy-only entry example" }
detail = { zh = "可选详细说明（最多 4096 字符）。", en = "Optional expanded details (up to 4096 chars)." }
icon = "icons/example.svg"   # 可选：插件包内相对路径或 https:// 地址；省略则使用站点 favicon
```

#### 形态 2：QuickJS 动态信息源（`[[info_feeds]]` / `nav_dynamic`）

目录结构：`my-info-feed/{manifest.toml, index.js}`；声明 `[permissions].domains` 后需执行 `xcpc plugin trust my-info-feed`：

`manifest.toml`：

```toml
id = "my-info-feed"
name = "Contest News"
version = "0.1.0"
entry = "index.js"
capabilities = ["info_source"]

[permissions]
domains = ["api.example.org"]

[[info_feeds]]
id = "announcements"
name = { zh = "赛事公告", en = "Announcements" }
ttl_seconds = 3600
# 可选：首次注册源时预填给 Core「管理源」的初始排除词，用户可随时修改或清空
default_exclude_keywords = ["赞助", "招生"]
```

`index.js`：

```js
function fetchInfoFeed(ctx) {
  const res = host.http.fetch({
    url: `https://api.example.org/feeds/${encodeURIComponent(ctx.feedId)}.json`,
  });
  if (res.status !== 200) throw new Error(`HTTP ${res.status}`);
  const data = JSON.parse(res.body);
  return {
    items: (data.items || []).map((item) => ({
      id: String(item.id),
      title: String(item.title),
      url: String(item.url),
      published_at: item.published_at,
      summary: item.summary,
      content: item.content,
      content_format: "markdown",
      tags: item.tags || [],
    })),
  };
}

module.exports = { fetchInfoFeed };
```

#### 形态 3：QuickJS 榜单数据源（`[[board_sources]]`）

目录结构：`my-board-source/{manifest.toml, index.js}`；声明 `[permissions].domains` 后需执行 `xcpc plugin trust my-board-source`。`xcpc plugin check` 会强制校验 `[[board_sources]]` 非空时 `index.js` 必须导出 `fetchBoardIndex`：

`manifest.toml`：

```toml
id = "my-board-source"
name = "My Board Index"
version = "0.1.0"
entry = "index.js"
capabilities = ["info_source"]

[permissions]
domains = ["boards.example.org"]

[[board_sources]]
id = "regional"
name = { zh = "区域赛榜单", en = "Regional Standings" }
```

`index.js`：

```js
// 1. 必需：返回赛站目录索引（BoardIndexResult）
//    ctx: { boardSourceId: string }
//    每条记录可提供开放协议 protocol ("srk" | "xcpcio" | "clics") + data_url（由 Core 原生拉取解析），
//    或设 protocol = "plugin" 由下方 fetchBoardContest 返回归一化榜单数据。
function fetchBoardIndex(ctx) {
  const res = host.http.fetch({
    url: `https://boards.example.org/index/${encodeURIComponent(ctx.boardSourceId)}.json`,
  });
  if (res.status !== 200) throw new Error(`HTTP ${res.status}`);
  const rows = JSON.parse(res.body);
  return {
    contests: rows.map((row) => ({
      id: String(row.id),
      title: String(row.title),
      year: row.year,
      group: row.group,             // 可选：两级浏览路径，如 ["ICPC", "ICPC 2026 (51st)"]、["省赛", "北京市赛"]；缺省归入「其他 › 开赛年份」
      short_title: row.short_title, // 可选：分节内的短名，如 "西安站"；缺省显示完整标题
      start_time: row.start_time,
      duration_seconds: row.duration_seconds ?? 18000,
      frozen_seconds: row.frozen_seconds ?? 3600,
      problem_count: row.problem_count,
      protocol: row.protocol ?? "plugin", // "srk" | "xcpcio" | "clics" | "plugin"
      data_url: row.data_url,             // 可选：直连 HTTPS 数据地址
      url: row.url,                       // 可选：人类可读网页地址
      tags: row.tags || [],
    })),
  };
}

// 2. 可选：当协议为 "plugin"（非标准外榜）时，返回归一化 BoardContestData
//    ctx: { boardSourceId: string, contestId: string }
function fetchBoardContest(ctx) {
  const res = host.http.fetch({
    url: `https://boards.example.org/contests/${encodeURIComponent(ctx.contestId)}.json`,
  });
  if (res.status !== 200) throw new Error(`HTTP ${res.status}`);
  const raw = JSON.parse(res.body);
  return {
    meta: {
      id: String(raw.id),
      title: String(raw.title),
      duration_seconds: raw.duration_seconds ?? 18000,
      frozen_seconds: raw.frozen_seconds ?? 3600,
      problem_labels: raw.problem_labels,
      penalty_minutes: raw.penalty_minutes ?? 20,
      medals: raw.medals, // { gold?, silver?, bronze?, gold_ratio?, silver_ratio?, bronze_ratio? }
      groups: raw.groups, // [{ id, name }]
    },
    teams: raw.teams.map((t) => ({
      team_id: String(t.id),
      name: String(t.name),
      organization: t.org,
      members: t.members || [],
      groups: t.groups || ["official"],
    })),
    runs: raw.runs.map((r) => ({
      run_id: String(r.id),
      team_id: String(r.team_id),
      problem_index: Number(r.problem_index),
      timestamp_seconds: Number(r.timestamp_seconds),
      status: r.status, // "AC" | "WA" | "TLE" | "MLE" | "RE" | "CE" | "PENDING" | "REJECTED"
    })),
  };
}

module.exports = { fetchBoardIndex, fetchBoardContest };
```

> 完整 TypeScript 契约（`BoardIndexContext`、`BoardContestContext`、`BoardIndexEntry`、`BoardIndexResult`、`BoardContestMeta`、`BoardTeam`、`BoardRun`、`BoardContestData`）见 [`packages/plugin-sdk/host.d.ts`](../packages/plugin-sdk/host.d.ts)，清单字段约束见 [`packages/plugin-sdk/manifest.schema.json`](../packages/plugin-sdk/manifest.schema.json)。

### 4.7 知识包插件（`knowledge_pack`，零 JS）

目录结构：`my-knowledge-pack/{manifest.toml, pack/pack.toml, pack/LICENSE, pack/docs/index.md}`（或将 `path` 指向单个预构建 `.kpack.tar.zst` 归档），无需 `index.js`，免信任弹窗。

`manifest.toml`：

```toml
id = "my-knowledge-pack"
name = "My Algorithm Notes"
version = "0.1.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "my-notes"
name = { zh = "个人算法笔记", en = "My Algorithm Notes" }
path = "pack" # 目录路径或 .kpack.tar.zst 相对路径（单包上限 64 MiB）
license = "CC-BY-SA-4.0"
upstream_repo = "https://github.com/example/my-algorithm-notes"
```

`pack/pack.toml`：

```toml
pack_id = "my-notes"
name = { zh = "个人算法笔记", en = "My Algorithm Notes" }
version = "0.1.0"
upstream_repo = "https://github.com/example/my-algorithm-notes"
license = "CC-BY-SA-4.0"
layout_flavor = "flat_dir" # mkdocs | literate_nav | flat_dir
docs_dir = "docs"

[attribution]
title = "My Algorithm Notes"
author = "Example Author"
source = "https://github.com/example/my-algorithm-notes"
license_url = "https://creativecommons.org/licenses/by-sa/4.0/"
```

> 使用 `xcpc info wiki pack-build <source-dir> --out <dir>` 可自动校验 CC BY-SA / 非商用包的 TASL 署名、生成 SHA-256 校验表，并在体积超过 `64 MiB` 时自动拆分媒体伴生包 `*-media.kpack.tar.zst`。
>
> 若知识包在 `pack.toml` 中声明了 `skill_map_file = "skills.toml"`（或在本地挂载目录根下放置 `xcpc-skills.toml`），同步时会自动解析其中的 `[[links]]`（`skill`、`path`、可选 `anchor` 与 `kind = "primary" | "reference"`）并以 `origin = "pack"` 写入技能树关联；优先级为 `user > pack > builtin`，不会覆盖用户手工绑定的关联。

---

## 5. 按类型专题指南与权威 API 参考

- **分类型专题指南（文档站源码，中英双语）**：
  - 开发工作流与 CLI：[`website/docs/plugins/development.md`](../website/docs/plugins/development.md)
  - 工具插件（无头与 WebView）：[`website/docs/plugins/tool-plugins.md`](../website/docs/plugins/tool-plugins.md)
  - 排版模板插件：[`website/docs/plugins/template-plugins.md`](../website/docs/plugins/template-plugins.md)
  - 训练成长包插件：[`website/docs/plugins/training-packs.md`](../website/docs/plugins/training-packs.md)
  - OJ 数据源与扩展点：[`website/docs/plugins/oj-and-extensions.md`](../website/docs/plugins/oj-and-extensions.md)
- QuickJS 宿主全局对象 `host` 与各能力模块导出契约：[`packages/plugin-sdk/host.d.ts`](../packages/plugin-sdk/host.d.ts)
- WebView 桥接对象 `window.xcpc` 与 `getXcpc()`：[`packages/plugin-sdk/ui.d.ts`](../packages/plugin-sdk/ui.d.ts)
- Vite 单文件打包插件 `xcpcPlugin(options?)`：[`packages/plugin-sdk/vite.d.ts`](../packages/plugin-sdk/vite.d.ts)
- 插件清单完整字段与约束：[`packages/plugin-sdk/manifest.schema.json`](../packages/plugin-sdk/manifest.schema.json)
- Phase 4D 架构规格与设计背景：[`docs/specs/phase-4d-plugin-sdk-and-ecosystem.md`](./archive/specs/phase-4d-plugin-sdk-and-ecosystem.md)
- 插件 API v2 规格（Phase 7 已落地：模板插件、工作区读写与宿主底层能力）：[`docs/specs/plugin-api-v2-templates-and-capabilities.md`](./archive/specs/plugin-api-v2-templates-and-capabilities.md)
