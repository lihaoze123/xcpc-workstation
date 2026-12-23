---
title: 工具插件开发
---

# 工具插件开发

工具插件（`capabilities = ["tool"]`）用于在「工具」空间（默认 `Ctrl+6`，隐藏「出题」时为 `Ctrl+5`）或终端（`xcpc tool`）中提供离线计算、调试与可视化辅助能力。按界面形态分为两种模式：

| 模式 | `manifest.toml` 声明 | 渲染与执行方式 | 适用场景 |
| :--- | :--- | :--- | :--- |
| **无头表单工具** | `capabilities = ["tool"]` + `[[tools]]`（不设 `ui_entry`） | 桌面端 `HeadlessToolRunner` 按 `[[tools.inputs]]` 自动生成表单；CLI `xcpc tool run` 直接调用 `runTool`。 | 参数计算、复杂度估算、字符串算法调试、批量文本转换。 |
| **纯 Web `<WebView>` 工具** | `capabilities = ["tool"]` + `ui_entry = "ui.html"`（仍需 `entry = "index.js"` 与 `runTool` 导出） | 桌面端在三层隔离的纯 Web `<WebView>` 中全高渲染自包含 HTML，通过 `window.xcpc` 桥接宿主能力与 `index.js` 后端。 | 图论/几何画板、Canvas2D/SVG 交互、高频位运算面板、富可视化工作台。 |

工作流与 CLI（`init`、`link`、`check`、`pack`）见 [插件开发指南](./development.md)。

---

## 1. 无头表单工具（免构建端到端示例）

目录结构：`my-calc/{manifest.toml, index.js}`。

### `manifest.toml`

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
description = "使用二进制快速幂计算 (a^b) mod m"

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

### `index.js`

免构建插件由 QuickJS 沙箱以 CommonJS 方式加载，通过 `module.exports` 导出 `runTool(toolId, inputs, ctx?)`：

```js
function runTool(toolId, inputs) {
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

module.exports = { runTool };
```

### 校验、单测与 CLI 调用

```bash
# 1. 静态校验 manifest.toml 与 QuickJS 导出契约
xcpc plugin check ./my-calc

# 2. 直接在 QuickJS 沙箱中单测 runTool（无需安装）
xcpc plugin test ./my-calc runTool --args '["powmod", {"a":2,"b":10,"m":998244353}]'

# 3. 链接到本地插件目录后，通过 xcpc tool 直接调用（支持 --json）
xcpc plugin link ./my-calc
xcpc tool run my-calc:powmod --input a=2 --input b=10 --input m=998244353 --json
```

---

## 2. 表单输入与结构化输出速查

### `[[tools.inputs]]` 字段与类型

`[[tools]]` 支持 `id`（必填）、`name`（必填）、`description`（可选）与 `inputs` 数组。每个 `[[tools.inputs]]` 项包含以下属性：

| 属性 | 类型 | 必填 | 说明 |
| :--- | :--- | :--- | :--- |
| `name` | `string` | 是 | 传递给 `runTool(toolId, inputs)` 的键名。 |
| `label` | `string` | 是 | 桌面端表单控件标签文案。 |
| `kind` | `enum` | 是 | 控件类型，见下表。 |
| `default` | 任意值 | 否 | 控件默认值（与 `kind` 对应）。 |
| `options` | `string[]` | 否 | `kind = "select"` 时的候选项列表。 |
| `required` | `boolean` | 否 | 是否必填，默认 `false`。 |

支持的 `kind` 取值（依据 `manifest.schema.json`）：

| `kind` | 桌面端控件 | `inputs[name]` 值类型 |
| :--- | :--- | :--- |
| `"string"` | 单行文本输入框 | `string` |
| `"text"` | 文本输入框 | `string` |
| `"multiline"` | 多行文本域（适合输入样例、边表或代码） | `string` |
| `"number"` | 数值输入框 | `number` |
| `"boolean"` | 开关 / 复选框 | `boolean` |
| `"select"` | 下拉选择框（配合 `options` 使用） | `string` |

### `ToolExecutionResult` 与 `blocks` 类型

`runTool(toolId, inputs, ctx?)` 返回 `ToolExecutionResult`（其中 `ctx` 为 `{ plugin_id: string; tool_id: string }`）：

```ts
interface ToolExecutionResult {
  blocks: ToolOutputBlock[];
  summary?: string;
}
```

`blocks` 数组支持 6 种结构化输出块（依据 `packages/plugin-sdk/host.d.ts`）：

| `type` | 必填字段 | 可选字段 | 用途 |
| :--- | :--- | :--- | :--- |
| `"text"` | `content: string` | `title?: string`, `monospace?: boolean` | 纯文本或等宽结果块。 |
| `"markdown"` | `content: string` | `title?: string` | Markdown 富文本说明与公式块。 |
| `"table"` | `headers: string[]`, `rows: string[][]` | `title?: string`, `align?: string[]` | 表格展示（如数组下标表、复杂度对比表）。 |
| `"graph"` | `nodes: GraphNode[]`, `edges: GraphEdge[]` | `title?: string`, `directed?: boolean`, `weighted?: boolean`, `one_indexed?: boolean`, `layout?: string` | 图结构可视化；`GraphNode = { id, label?, x?, y?, color? }`，`GraphEdge = { from, to, weight?, label?, directed? }`。 |
| `"svg"` | `svg: string` | `title?: string`, `width?: number`, `height?: number` | 矢量图输出。 |
| `"image"` | `png_base64: string` | `title?: string`, `width?: number`, `height?: number` | Base64 PNG 位图输出（可由 `host.render.svgToPng` 或 `host.render.renderTypst` 生成）。 |

---

## 3. 纯 Web `<WebView>` 工具（Vite + SDK 端到端示例）

推荐使用 `xcpc plugin init ./scratchpad --kind tool --vite` 初始化工程。`@xcpc-workstation/plugin-sdk/vite` 会自动将前端页面打包为单文件自包含 IIFE `dist/ui.html`，将 `src/index.ts` 编译为 `dist/index.js` 并启用 QuickJS 禁用 API 编译期护栏，同时复制 `manifest.toml`。

### `vite.config.ts`

```ts
import { defineConfig } from "vite";
import { xcpcPlugin } from "@xcpc-workstation/plugin-sdk/vite";

export default defineConfig({
  plugins: [xcpcPlugin()],
});
```

### `manifest.toml`

```toml
id = "scratchpad"
name = "草稿本"
version = "0.1.0"
description = "支持主题同步、持久化草稿与文件导出的纯 Web 工具"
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

### `src/index.ts`

声明 `capabilities = ["tool"]` 时必须导出 `runTool`（WebView 侧可通过 `xcpc.runTool("stats", { text })` 调用，也可供 CLI `xcpc tool run` 直接运行）：

```ts
import type { ToolExecutionResult } from "@xcpc-workstation/plugin-sdk/host";

export function runTool(
  toolId: string,
  inputs: Record<string, unknown>,
): ToolExecutionResult {
  if (toolId !== "stats") {
    throw new Error(`Unknown tool: ${toolId}`);
  }
  const text = String(inputs?.text ?? "");
  return {
    summary: `共 ${text.length} 个字符`,
    blocks: [{ type: "text", content: `字符数：${text.length}` }],
  };
}
```

### `index.html`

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

### `src/main.ts`

```ts
import { getXcpc } from "@xcpc-workstation/plugin-sdk/ui";

const xcpc = getXcpc();
const root = document.getElementById("app")!;

root.innerHTML = `
  <main style="padding:16px;font-family:var(--xcpc-font-sans);color:var(--xcpc-fg);background:var(--xcpc-bg);min-height:100vh;">
    <textarea id="note" rows="8" style="width:100%;background:var(--xcpc-card);color:var(--xcpc-card-fg);border:1px solid var(--xcpc-border);border-radius:8px;padding:8px;"></textarea>
    <div style="margin-top:8px;display:flex;gap:8px;align-items:center;">
      <button id="count">统计字数</button>
      <button id="export">导出文本</button>
      <span id="status"></span>
    </div>
  </main>
`;

const textarea = document.getElementById("note") as HTMLTextAreaElement;
const status = document.getElementById("status")!;

// 1. 读取与保存插件作用域持久化草稿
void xcpc.storage.get<string>("draft").then((saved) => {
  if (saved) textarea.value = saved;
});
textarea.addEventListener("input", () => {
  void xcpc.storage.set("draft", textarea.value);
});

// 2. 响应宿主浅色/深色主题切换（--xcpc-* CSS 变量自动同步）
const renderTheme = (scheme: string) => {
  status.textContent = `当前主题：${scheme}`;
};
renderTheme(xcpc.theme.scheme);
xcpc.onThemeChange((next) => renderTheme(next.scheme));

// 3. 调用 QuickJS 后端 runTool
document.getElementById("count")!.addEventListener("click", async () => {
  const res = await xcpc.runTool("stats", { text: textarea.value });
  if (res.summary) status.textContent = res.summary;
});

// 4. 通过宿主文件对话框导出文本并弹出提示
document.getElementById("export")!.addEventListener("click", async () => {
  const savedPath = await xcpc.files.saveText("note.txt", textarea.value);
  if (savedPath) {
    xcpc.toast("已导出草稿", "success");
  }
});
```

> **免构建纯 Web 工具**：若无需 TypeScript 或第三方前端依赖，可直接手写单文件 `ui.html`，在 `<script>` 中访问全局 `window.xcpc`，然后用 `xcpc plugin link ./my-tool` 直接联调。

---

## 4. `window.xcpc`（`getXcpc()`）能力桥接速查

以下成员均定义于 `packages/plugin-sdk/ui.d.ts`（`XcpcBridge`）：

| 属性 / 方法 | 签名 | 说明 |
| :--- | :--- | :--- |
| `runTool` | `runTool<T = ToolExecutionResult>(toolId, inputs?) => Promise<T>` | 调用本插件 QuickJS 沙箱中导出的 `runTool(toolId, inputs)`。 |
| `theme` | `readonly theme: { scheme: "light" \| "dark"; tokens?: Record<string, string> }` | 当前宿主主题模式与注入的 `--xcpc-*` 令牌表。 |
| `onThemeChange` | `onThemeChange(cb: (theme: XcpcTheme) => void) => () => void` | 订阅宿主浅色/深色切换，返回取消订阅函数。 |
| `storage` | `get<T>(key)` / `set(key, value)` / `remove(key)` | 插件作用域持久化键值存储（均返回 `Promise`）。 |
| `clipboard` | `writeText(text)` / `writeImage(pngBase64)` | 写入系统剪贴板；`writeImage` 接受原始 PNG Base64 或 `data:image/...;base64,...` Data URL。 |
| `files` | `saveText(defaultName, content)` / `savePng(defaultName, pngBase64)` / `saveBinary(defaultName, base64, opts?)` / `pickFile(opts?)` / `pickFiles(opts?)` | 触发原生保存/打开文件对话框；`pickFile` 返回 `{ name, content, base64? } \| null`，`pickFiles` 支持 `{ title?, extensions?, multiple?, maxBytes? }`（单文件默认上限 10 MiB，总上限 30 MiB）。 |
| `toast` | `toast(message, kind?: "info" \| "success" \| "error") => void` | 触发桌面端右下角单槽 Toast 提示。 |
| `workspace` | `listProblems()` / `getProblem(id)` / `listContests()` / `getContest(id)` / `listSnippets()` / `getSnippet(id)` / `listTrds()` / `getTrd(id)` / `createProblem(input)` / `updateProblem(id, patch)` / `setSamples(problemId, samples)` / `upsertSnippet(input)` | 访问当前工作区（均返回 `Promise`）。读方法需 `[permissions].workspace_read = true`，写方法需 `workspace_write = true`。详见 [OJ 数据源与扩展点](./oj-and-extensions.md)。 |
| `render` | `renderTypst(source, opts?)` / `renderMath(latex, opts?)` | 调用内置 Typst / LaTeX 数学引擎返回 `{ svg?, pngBase64?, width, height }`。 |
| `oj` | `listAccounts() => Promise<XcpcOjAccount[]>` | 只读列出已绑定的 OJ 账号（`platform`, `handle`, `rating?`, `max_rating?`, `rank?`），不暴露凭据或私有提交。 |
| `openTool` | `openTool(pluginId, toolId?, payload?) => void` | 跳转到另一个工具插件并传递初始负载。 |
| `initialPayload` | `readonly initialPayload?: unknown` | 当本工具由 `openTool` 或命令动作 `open_tool` 唤起时接收的初始数据。 |

---

## 5. `--xcpc-*` 主题变量与 WebView 宿主约定

### 宿主注入的 CSS 变量

宿主在 `<WebView>` 根元素同步 `data-theme="light|dark"` 并自动注入以下 17 个 `--xcpc-*` CSS 变量（以下为默认浅色/深色回退值）：

| CSS 变量 | 浅色默认值 | 深色默认值 | 用途 |
| :--- | :--- | :--- | :--- |
| `--xcpc-bg` | `#FAFAFA` | `#09090B` | 页面主背景色 |
| `--xcpc-fg` | `#09090B` | `#FAFAFA` | 主正文前景色 |
| `--xcpc-card` | `#FFFFFF` | `#111113` | 卡片 / 面板表面色 |
| `--xcpc-card-fg` | `#09090B` | `#FAFAFA` | 卡片正文前景色 |
| `--xcpc-muted` | `#F4F4F5` | `#18181B` | 弱化容器 / 悬停背景色 |
| `--xcpc-muted-fg` | `#A1A1AA` | `#71717A` | 弱化辅助文字色 |
| `--xcpc-secondary-fg` | `#52525B` | `#A1A1AA` | 次级标签与说明文字色 |
| `--xcpc-border` | `#E4E4E7` | `#27272A` | 分割线与边框色 |
| `--xcpc-input` | `#D4D4D8` | `#3F3F46` | 输入框边框色 |
| `--xcpc-primary` | `#0B6989` | `#0E7FA6` | 主强调色 / 主按钮背景 |
| `--xcpc-primary-fg` | `#FFFFFF` | `#FFFFFF` | 主按钮前景色 |
| `--xcpc-accent` | `#EBEBED` | `#232327` | 交互强调背景色 |
| `--xcpc-destructive` | `#B91C1C` | `#F87171` | 危险 / 错误状态色 |
| `--xcpc-success` | `#15803D` | `#4ADE80` | 成功 / 通过状态色 |
| `--xcpc-warning` | `#B45309` | `#FBBF24` | 警告状态色 |
| `--xcpc-font-sans` | `Inter` 字体栈 | `Inter` 字体栈 | 界面无衬线字体 |
| `--xcpc-font-mono` | `JetBrains Mono` 字体栈 | `JetBrains Mono` 字体栈 | 代码与数值等宽字体 |

### 纯 Web `<WebView>` 宿主环境保障

运行 `ui_entry = "ui.html"` 工具时，桌面宿主自动提供以下跨平台保障（覆盖 Linux WebKitGTK 与 Windows WebView2）：

- **内嵌字体与主题变量**：自动注入上述 `--xcpc-*` 变量以及 `Inter` 与 `JetBrains Mono` 的内联 `@font-face`（`font-src data:`）。若插件在 Canvas2D / SVG 中使用宿主字体，建议在 `document.fonts.ready` 后触发一次重绘。
- **零优先级基础样式（`:where(...)`）**：宿主以零优先级（`:where(...)`）注入 `6px` 细滚动条、适配浅色/深色主题的 `<select>` 下拉箭头，以及按钮的字体继承与 `white-space: nowrap`，避免 Windows WebView2 原生控件突兀，同时插件任意自定义 CSS 选择器均可无阻覆盖。
- **全高画布布局**：纯 Web 插件上方不叠放重复的宿主顶栏，插件自带工具栏直接作为主顶栏展示；用户可通过左侧栏底部按钮折叠插件列表以获得更宽画布。
- **跨平台剪贴板与空闲回收**：`xcpc.clipboard.writeImage(pngBase64)` 在 Windows 上自动写入 `CF_DIB` 位图与 `"PNG"` 双格式，确保直接粘贴到常见编辑器、聊天软件与绘图工具均生效。为控制常驻内存，用户离开「工具」空间约 15 秒后宿主会自动卸载空闲 `<WebView>` 实例，因此请始终使用 `xcpc.storage` 持久化需要保留的编辑状态。

---

## 延伸阅读

- [插件开发指南](./development.md)：安装 SDK、脚手架初始化、热重载联调、校验打包与上架。
- [OJ 数据源与扩展点](./oj-and-extensions.md)：在插件中使用工作区读写、`host.render`、`host.archive` 与 `commands`。
- [安全边界与信任门控](./security.md)：三层 WebView 隔离、CSP 策略与 `pending_trust` 权限说明。
