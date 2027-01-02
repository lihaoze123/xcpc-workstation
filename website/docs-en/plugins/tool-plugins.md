---
title: Tool Plugins
---

# Tool Plugins

Tool plugins (`capabilities = ["tool"]`) provide offline calculators, algorithm inspectors, and interactive visual workbenches inside the **Tools** space (default `Ctrl+6`, or `Ctrl+5` when **Authoring** is hidden) or from the terminal (`xcpc tool`). They come in two modes:

| Mode | `manifest.toml` Declaration | Rendering & Execution | Best For |
| :--- | :--- | :--- | :--- |
| **Headless Form Tool** | `capabilities = ["tool"]` + `[[tools]]` (no `ui_entry`) | Desktop `HeadlessToolRunner` renders the form from `[[tools.inputs]]`; CLI `xcpc tool run` invokes `runTool` directly. | Parameter calculators, complexity estimators, string inspectors, batch text transforms. |
| **Pure-Web `<WebView>` Tool** | `capabilities = ["tool"]` + `ui_entry = "ui.html"` (still requires `entry = "index.js"` exporting `runTool`) | Desktop renders a self-contained HTML bundle full-height inside a three-layer isolated `<WebView>`, bridging host capabilities and `index.js` via `window.xcpc`. | Graph/geometry canvases, Canvas2D/SVG editors, interactive bitwise workbenches, custom visualizers. |

For SDK installation, scaffolding, hot reload, and packaging commands, see the [Plugin Development Guide](./development.md).

---

## 1. Headless Form Tool (Zero-Build Example)

Directory layout: `my-calc/{manifest.toml, index.js}`.

### `manifest.toml`

```toml
id = "my-calc"
name = "Modular Arithmetic"
version = "0.1.0"
description = "Fast computation of (a^b) mod m"
entry = "index.js"
capabilities = ["tool"]

[permissions]
domains = []
workspace_read = false

[[tools]]
id = "powmod"
name = "Modular Exponentiation"
description = "Compute (a^b) mod m using binary exponentiation"

[[tools.inputs]]
name = "a"
label = "Base a"
kind = "number"
default = 2
required = true

[[tools.inputs]]
name = "b"
label = "Exponent b"
kind = "number"
default = 10
required = true

[[tools.inputs]]
name = "m"
label = "Modulus m"
kind = "number"
default = 998244353
required = true
```

### `index.js`

Zero-build plugins are loaded by the QuickJS sandbox as CommonJS modules via `module.exports`, exporting `runTool(toolId, inputs, ctx?)`:

```js
function runTool(toolId, inputs) {
  if (toolId !== "powmod") {
    throw new Error(`Unknown tool: ${toolId}`);
  }
  let base = BigInt(inputs.a ?? 0);
  let exp = BigInt(inputs.b ?? 0);
  const mod = BigInt(inputs.m ?? 1);
  if (mod <= 0n || exp < 0n) {
    throw new Error("Requires m > 0 and b >= 0");
  }
  let ans = 1n % mod;
  base = ((base % mod) + mod) % mod;
  while (exp > 0n) {
    if (exp & 1n) ans = (ans * base) % mod;
    base = (base * base) % mod;
    exp >>= 1n;
  }
  return {
    summary: `Result = ${ans}`,
    blocks: [
      { type: "text", title: "Modular Power", content: ans.toString(), monospace: true },
    ],
  };
}

module.exports = { runTool };
```

### Validate, Test, and Run via CLI

```bash
# 1. Validate manifest.toml and QuickJS export contracts
xcpc plugin check ./my-calc

# 2. Unit-test runTool directly inside QuickJS (no installation required)
xcpc plugin test ./my-calc runTool --args '["powmod", {"a":2,"b":10,"m":998244353}]'

# 3. Link locally and run through xcpc tool (supports --json)
xcpc plugin link ./my-calc
xcpc tool run my-calc:powmod --input a=2 --input b=10 --input m=998244353 --json
```

---

## 2. Form Input & Output Block Reference

Headless tools declare their input schema in `manifest.toml` and return structured output blocks from `runTool` for rendering in both the desktop app and CLI.

### `[[tools.inputs]]` Properties & Kinds

Each `[[tools]]` entry accepts `id` (required), `name` (required), `description` (optional), and an `inputs` array. Each `[[tools.inputs]]` item has the following properties:

| Property | Type | Required | Description |
| :--- | :--- | :--- | :--- |
| `name` | `string` | Yes | Key name passed in `inputs` to `runTool(toolId, inputs)`. |
| `label` | `string` | Yes | Form field label displayed in the desktop UI. |
| `kind` | `enum` | Yes | Input widget kind (see table below). |
| `default` | any | No | Default value matching `kind`. |
| `options` | `string[]` | No | Allowed choices when `kind = "select"`. |
| `required` | `boolean` | No | Whether the field is required (default `false`). |

Supported `kind` values (from `manifest.schema.json`):

| `kind` | Desktop Widget | Value Type in `inputs[name]` |
| :--- | :--- | :--- |
| `"string"` | Single-line text input | `string` |
| `"text"` | Text input | `string` |
| `"multiline"` | Multi-line textarea (samples, edge lists, source text) | `string` |
| `"number"` | Numeric input | `number` |
| `"boolean"` | Toggle / checkbox | `boolean` |
| `"select"` | Dropdown select (paired with `options`) | `string` |

### `ToolExecutionResult` & `blocks` Types

`runTool(toolId, inputs, ctx?)` returns a `ToolExecutionResult` (where `ctx` is `{ plugin_id: string; tool_id: string }`):

```ts
interface ToolExecutionResult {
  blocks: ToolOutputBlock[];
  summary?: string;
}
```

The `blocks` array supports six structured output block types (from `packages/plugin-sdk/host.d.ts`):

| `type` | Required Fields | Optional Fields | Purpose |
| :--- | :--- | :--- | :--- |
| `"text"` | `content: string` | `title?: string`, `monospace?: boolean` | Plain or monospace text output. |
| `"markdown"` | `content: string` | `title?: string` | Formatted Markdown and math block. |
| `"table"` | `headers: string[]`, `rows: string[][]` | `title?: string`, `align?: string[]` | Tabular output (e.g., prefix arrays, complexity comparisons). |
| `"graph"` | `nodes: GraphNode[]`, `edges: GraphEdge[]` | `title?: string`, `directed?: boolean`, `weighted?: boolean`, `one_indexed?: boolean`, `layout?: string` | Graph visualization; `GraphNode = { id, label?, x?, y?, color? }`, `GraphEdge = { from, to, weight?, label?, directed? }`. |
| `"svg"` | `svg: string` | `title?: string`, `width?: number`, `height?: number` | Inline SVG vector graphic. |
| `"image"` | `png_base64: string` | `title?: string`, `width?: number`, `height?: number` | Base64-encoded PNG image (e.g., from `host.render.svgToPng` or `host.render.renderTypst`). |

---

## 3. Pure-Web `<WebView>` Tool (Vite + SDK Example)

Scaffold with `xcpc plugin init ./scratchpad --kind tool --vite`. `@xcpc-workstation/plugin-sdk/vite` automatically bundles the UI into a self-contained single-file IIFE `dist/ui.html`, compiles `src/index.ts` to `dist/index.js` with QuickJS forbidden-API guardrails, and copies `manifest.toml`.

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
name = "Scratchpad"
version = "0.1.0"
description = "Pure-Web tool with theme sync, persistent drafts, and file export"
entry = "index.js"
ui_entry = "ui.html"
capabilities = ["tool"]

[permissions]
domains = []
workspace_read = false

[[tools]]
id = "stats"
name = "Character Count"
```

### `src/index.ts`

Declaring `capabilities = ["tool"]` requires exporting `runTool` (callable from the WebView via `xcpc.runTool("stats", { text })` as well as from `xcpc tool run`):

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
    summary: `${text.length} characters`,
    blocks: [{ type: "text", content: `Character count: ${text.length}` }],
  };
}
```

### `index.html`

```html
<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>Scratchpad</title>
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
      <button id="count">Count</button>
      <button id="export">Export Text</button>
      <span id="status"></span>
    </div>
  </main>
`;

const textarea = document.getElementById("note") as HTMLTextAreaElement;
const status = document.getElementById("status")!;

// 1. Load and save plugin-scoped persistent draft
void xcpc.storage.get<string>("draft").then((saved) => {
  if (saved) textarea.value = saved;
});
textarea.addEventListener("input", () => {
  void xcpc.storage.set("draft", textarea.value);
});

// 2. React to host light/dark theme changes (--xcpc-* CSS variables sync automatically)
const renderTheme = (scheme: string) => {
  status.textContent = `Theme: ${scheme}`;
};
renderTheme(xcpc.theme.scheme);
xcpc.onThemeChange((next) => renderTheme(next.scheme));

// 3. Call the QuickJS backend runTool export
document.getElementById("count")!.addEventListener("click", async () => {
  const res = await xcpc.runTool("stats", { text: textarea.value });
  if (res.summary) status.textContent = res.summary;
});

// 4. Export text via the host file dialog and show a toast notification
document.getElementById("export")!.addEventListener("click", async () => {
  const savedPath = await xcpc.files.saveText("note.txt", textarea.value);
  if (savedPath) {
    xcpc.toast("Draft exported", "success");
  }
});
```

> **Zero-build Pure-Web tools**: If you do not need TypeScript or npm packages, write a standalone `ui.html` directly, access the global `window.xcpc` bridge inside a `<script>` tag, and link the directory with `xcpc plugin link ./my-tool`.

---

## 4. `window.xcpc` (`getXcpc()`) Bridge Reference

All members are defined in `packages/plugin-sdk/ui.d.ts` (`XcpcBridge`):

| Member | Signature | Description |
| :--- | :--- | :--- |
| `runTool` | `runTool<T = ToolExecutionResult>(toolId, inputs?) => Promise<T>` | Invokes this plugin's QuickJS `runTool(toolId, inputs)` export. |
| `theme` | `readonly theme: { scheme: "light" \| "dark"; tokens?: Record<string, string> }` | Active host color scheme and injected `--xcpc-*` token map. |
| `onThemeChange` | `onThemeChange(cb: (theme: XcpcTheme) => void) => () => void` | Subscribes to host theme switches; returns an unsubscribe function. |
| `storage` | `get<T>(key)` / `set(key, value)` / `remove(key)` | Plugin-scoped persistent key-value store (all return `Promise`). |
| `clipboard` | `writeText(text)` / `writeImage(pngBase64)` | Writes text or PNG images to the OS clipboard (`writeImage` accepts raw PNG base64 or a `data:image/...;base64,...` data URL). |
| `files` | `saveText(defaultName, content)` / `savePng(defaultName, pngBase64)` / `saveBinary(defaultName, base64, opts?)` / `pickFile(opts?)` / `pickFiles(opts?)` | Opens native save/open file dialogs. `pickFile` returns `{ name, content, base64? } \| null`; `pickFiles` accepts `{ title?, extensions?, multiple?, maxBytes? }` (default 10 MiB per file, 30 MiB total). |
| `toast` | `toast(message, kind?: "info" \| "success" \| "error") => void` | Displays a single-slot bottom-right toast in the desktop app. |
| `workspace` | `listProblems()` / `getProblem(id)` / `listContests()` / `getContest(id)` / `listSnippets()` / `getSnippet(id)` / `listTrds()` / `getTrd(id)` / `createProblem(input)` / `updateProblem(id, patch)` / `setSamples(problemId, samples)` / `upsertSnippet(input)` | Async access to the active workspace. Read methods require `[permissions].workspace_read = true`; write methods require `workspace_write = true`. See [OJ Sources & Extensions](./oj-and-extensions.md). |
| `render` | `renderTypst(source, opts?)` / `renderMath(latex, opts?)` | Invokes the built-in Typst / LaTeX math renderer, returning `{ svg?, pngBase64?, width, height }`. |
| `oj` | `listAccounts() => Promise<XcpcOjAccount[]>` | Read-only list of bound OJ accounts (`platform`, `handle`, `rating?`, `max_rating?`, `rank?`); exposes no credentials or private submissions. |
| `openTool` | `openTool(pluginId, toolId?, payload?) => void` | Navigates to another tool plugin with an optional initial payload. |
| `initialPayload` | `readonly initialPayload?: unknown` | Initial payload received when opened via `openTool` or a command's `open_tool` action. |

---

## 5. `--xcpc-*` CSS Theme Variables & WebView Host Guarantees

When a pure-Web `<WebView>` plugin mounts, the host synchronizes theme tokens and provides cross-platform base styling and lifecycle management.

### Injected CSS Custom Properties

The host synchronizes `data-theme="light|dark"` on the `<WebView>` root and injects these 17 `--xcpc-*` custom properties (default light/dark fallbacks shown below):

| CSS Variable | Light Default | Dark Default | Role |
| :--- | :--- | :--- | :--- |
| `--xcpc-bg` | `#FAFAFA` | `#09090B` | Main canvas background |
| `--xcpc-fg` | `#09090B` | `#FAFAFA` | Primary foreground text |
| `--xcpc-card` | `#FFFFFF` | `#111113` | Card / panel surface |
| `--xcpc-card-fg` | `#09090B` | `#FAFAFA` | Card foreground text |
| `--xcpc-muted` | `#F4F4F5` | `#18181B` | Muted container / subtle hover fill |
| `--xcpc-muted-fg` | `#A1A1AA` | `#71717A` | Muted caption text |
| `--xcpc-secondary-fg` | `#52525B` | `#A1A1AA` | Secondary label text |
| `--xcpc-border` | `#E4E4E7` | `#27272A` | Divider and container border |
| `--xcpc-input` | `#D4D4D8` | `#3F3F46` | Input control border |
| `--xcpc-primary` | `#0B6989` | `#0E7FA6` | Primary accent / primary button fill |
| `--xcpc-primary-fg` | `#FFFFFF` | `#FFFFFF` | Primary button text |
| `--xcpc-accent` | `#EBEBED` | `#232327` | Interactive accent background |
| `--xcpc-destructive` | `#B91C1C` | `#F87171` | Destructive / error state |
| `--xcpc-success` | `#15803D` | `#4ADE80` | Success / accepted state |
| `--xcpc-warning` | `#B45309` | `#FBBF24` | Warning state |
| `--xcpc-font-sans` | `Inter` font stack | `Inter` font stack | UI sans-serif font family |
| `--xcpc-font-mono` | `JetBrains Mono` font stack | `JetBrains Mono` font stack | Code and numeric monospace font family |

### Pure-Web `<WebView>` Host Environment Guarantees

When running a `ui_entry = "ui.html"` tool on Linux (WebKitGTK) or Windows (WebView2), the desktop host injects the `--xcpc-*` theme variables (`data-theme="light|dark"`) together with inline `Inter` and `JetBrains Mono` `@font-face` declarations (`font-src data:`). If your plugin draws host fonts on Canvas2D or SVG, trigger a redraw after `document.fonts.ready`.

The host also injects zero-specificity `:where(...)` rules for thin `6px` scrollbars, light/dark-aware `<select>` dropdown arrows, and button font inheritance with `white-space: nowrap`, preventing jarring native controls on Windows WebView2 while letting any custom selector override them cleanly. No redundant host header bar is stacked above pure-Web plugins—the plugin's own toolbar acts directly as the primary top bar, and users can collapse the left plugin rail for a wider canvas.

For clipboard interoperability, `xcpc.clipboard.writeImage(pngBase64)` writes both native `CF_DIB` bitmap and `"PNG"` formats on Windows so pasting works across editors, chat apps, and drawing tools. To keep resident memory low, idle `<WebView>` instances are unmounted ~15 seconds after leaving the **Tools** space, so always persist state you want to keep via `xcpc.storage`.

---

## Further Reading

- [Plugin Development Guide](./development.md): SDK installation, scaffolding, hot reload, validation, packaging, and publishing.
- [OJ Sources & Extensions](./oj-and-extensions.md): Workspace read/write APIs, `host.render`, `host.archive`, and `commands`.
- [Security Boundaries & Trust Gate](./security.md): Three-layer WebView isolation, CSP policy, and `pending_trust`.
