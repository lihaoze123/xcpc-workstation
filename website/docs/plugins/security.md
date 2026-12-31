---
title: 安全边界与信任门控
---

# 安全边界与信任门控

XCPC Workstation 的所有插件安全边界均在 Rust Core（`xcpc-plugin`）与桌面宿主层强制执行，插件代码无法在运行时绕过。

---

## 1. Core 强制信任门

任何来自外部来源的插件——包括本地目录、`.zip` 归档、订阅仓库、CLI 或 `xcpc plugin link` 开发链接——只要在 `manifest.toml` 中声明了以下任一敏感权限，安装后一律进入 `pending_trust = true` 状态：

- `[permissions].domains` 非空：声明外网请求域名白名单，**禁止**通配符 `"*"`。
- `[permissions].workspace_read = true`：只读访问当前工作区的题目、比赛、算法模板与 TRD 投影，不暴露宿主机绝对路径。
- `[permissions].workspace_write = true`：受控领域级写入，仅允许 `createProblem`、`updateProblem`、`setSamples` 与 `upsertSnippet`，禁止删除与比赛解冻，严格遵守 `--read-only`、原子写入与冻结保护。
- `[[credentials]]` 非空：通过系统 `keyring` 读取托管凭据。

在用户显式放行之前，Core 会拒绝该插件的所有调用并返回错误码 `PLUGIN_UNTRUSTED`。放行方式有两种：

1. 在桌面端安装后自动弹出、或在 **「设置 → 扩展」** 与触发调用时弹出的权限确认框中核对并点击信任；
2. 在终端执行：
   ```bash
   xcpc plugin trust <plugin-id>
   ```

### 权限扩大与跨仓库覆写自动重置

Core 会持久化记录每个已安装插件的来源仓库 `source_repo` 与已授权权限快照。升级或重新安装时，只要出现以下任一情况，信任状态都会自动重置为 `pending_trust = true`，需要重新确认：

- 新版本请求的权限范围扩大，例如新增域名、新增凭据或新开启 `workspace_read` / `workspace_write`；
- 来自不同仓库源的跨仓库覆写。

---

## 2. QuickJS 沙箱隔离

插件的 `index.js` 运行在 Core 内嵌的 `rquickjs` 沙箱中，与宿主机文件系统和网络栈隔离：

- **资源配额**：
  - 内存硬上限为 **64 MiB**，超限即终止并返回 `MEMORY_LIMIT`；
  - Core 默认中断上限为 **30 秒**，可按无头工具或单测场景进一步收紧，超限即终止并返回 `TIMEOUT`；
  - `host.http.fetch` 仅放行 `[permissions].domains` 白名单中的域名，且**对重定向逐跳校验域名白名单**，最多 5 跳并在跨源重定向时自动剥离认证头；默认单次请求超时 15 秒、最大 60 秒，支持 `responseType: "text" | "base64"`，其中 `"base64"` 二进制响应体上限为 **5 MiB**。
- **禁用 API**：
  - 不提供任何 Node.js 内置模块，包括 `fs`、`path`、`http`、`https`、`child_process`、`net`、`os`、`process` 等；
  - 不提供浏览器 DOM 或网络全局对象，包括 `window`、`document`、`localStorage`、`XMLHttpRequest` 等；
  - 使用 `@xcpc-workstation/plugin-sdk/vite` 打包时，上述禁用导入与全局引用会在编译期直接报错拦截。
- **托管能力边界**：
  - 凭据通过系统 `keyring` 按插件 ID 隔离托管，插件仅可按 key 读取自身作用域的凭据，无法访问或枚举其他插件的凭据；
  - 持久化状态通过插件独立作用域的 `host.kv` 存储，不同插件间完全隔离；
  - 工作区访问受双层权限严格约束：`workspace_read = true` 仅开放只读领域投影，`workspace_write = true` 仅开放新增与更新题目、样例与算法模板，禁止删除文件、禁止解冻比赛并遵守 `--read-only`；
  - `renderTypst` 与 `renderMath` 运行于无磁盘权限的独立内存世界，源码上限 `64 KiB`、超时 `2000ms`、像素上限 `4096×4096`；内存 ZIP 归档 `host.archive.*` 强制校验 Zip Slip、拒绝软链，并实施 `20 MiB` 输入、`50 MiB` 解压与 `1000` 条目防炸弹护栏。

---

## 3. 三层纯 Web `<WebView>` 隔离

声明了 `ui_entry = "ui.html"` 的工具插件运行在桌面端独立 `<WebView>` 中，宿主通过三层纵深防御隔绝外联泄露与越权调用：

### 第一层：原生能力封锁

桌面端配置文件 [`apps/desktop/nsh.json`](https://github.com/lihaoze123/xcpc-workstation/blob/main/apps/desktop/nsh.json) 显式声明：

```json
"capabilities": {
  "webview": {
    "hosts": []
  }
}
```

在底层 WebKitGTK / WebView2 策略层硬性禁止 WebView 发起任何直接网络请求或外部导航，仅放行宿主受控的本地壳文档 `about:blank` 与 WebView2 `data:text/html`，不授予任何 `http:` 或 `https:` 域名权限。

### 第二层：受控外层壳 + Sandboxed Iframe + 严格 CSP

宿主为每个插件视图动态生成受控外层 HTML 壳，并在字节 0 注入严格 Content-Security-Policy：

```text
default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; connect-src 'none'; form-action 'none'; base-uri 'none';
```

插件的 `ui.html` 被放入 `<iframe sandbox="allow-scripts" srcdoc="...">`，**不含** `allow-same-origin` 与 `allow-top-navigation`，从而杜绝外链脚本与样式加载、Cookie/Storage 越权以及通过注释或前置脚本绕过 CSP。

### 第三层：每次挂载独立 `bridgeToken` 与只写剪贴板

外层壳在每次挂载时生成不暴露给 iframe 的随机 `bridgeToken`，仅将同时满足 `ev.source === frame.contentWindow && ev.origin === "null"` 的消息中继至宿主校验。宿主通过 `window.xcpc` 暴露最小化受控桥接，涵盖 `runTool`、`storage`、`workspace`、`oj.listAccounts`、`toast`、`clipboard.{writeText,writeImage}`、`files`、`openTool` 与 `--xcpc-*` 主题变量。

桥接层**明确不暴露**剪贴板读取（`clipboard.readText` / `clipboard.readImage`）与外部链接直跳（`openExternal`）；`oj.listAccounts()` 仅返回已绑定账号的平台、Handle 与缓存 Rating/Rank，不暴露凭据与提交明细。

---

## 4. 仓库协议、完整性校验与防路径逃逸

插件仓库 `index.json` 与插件包下载地址强制要求 **HTTPS**，仅豁免本地回环地址 `127.0.0.1`、`localhost` 与 `::1` 用于本地调试，并在自动跟随 HTTP 重定向时逐跳校验 HTTPS。从仓库下载 `.zip` 安装包时，Core 会严格比对索引声明的 SHA-256 校验和，不匹配即中止安装。

解压插件 `.zip` 时，Core 会校验每个条目的规范化相对路径，拒绝任何 `..` 路径穿越或绝对路径，同时拒绝压缩包内 Unix mode 为 `0o120000` 的符号链接条目。执行 `xcpc plugin link <dir>` 开发链接时，Core 仅放行登记在 `plugin_links.json` 中的顶层插件目录；插件目录内部任何指向插件根目录之外的符号链接均会被拒绝并报错 `SYMLINK_ESCAPE`。

仅声明 `knowledge_pack` 且无敏感权限的纯声明式知识包插件无需 `index.js` 且免信任弹窗。加载与校验阶段强制执行单包 `64 MiB` 体积门禁、对 `pack.toml` 做只读元数据校验以拒绝可执行脚本、模板覆写与远端拉取键，并检查 CC BY-SA 或非商用包的 TASL 四要素署名与 `LICENSE` 文件。
