---
title: OJ 数据源与扩展点
---

# OJ 数据源与扩展点

除工具、排版模板与训练成长包外，XCPC Workstation 还支持在 QuickJS 沙箱中编写 **OJ 数据源插件**（`oj_source`）以及**工作流扩展点**（`commands`、`importer`、`exporter`），并可按需申请工作区读写权限与通用宿主能力（`host.render`、`host.archive`、`host.crypto` 等）。

脚手架、热重载、打包与上架流程见 [插件开发指南](./development.md)。

---

## 1. OJ 数据源插件（`oj_source`）

使用 `xcpc plugin init ./my-oj --kind oj`（或加 `--vite` 使用 TypeScript）初始化最小目录结构：`my-oj/{manifest.toml, index.js}`。

### 完整可运行示例

#### `manifest.toml`

`oj_source` 插件必须通过 `[permissions].domains` 显式声明允许访问的 HTTPS 域名白名单（禁止使用 `*`）；若平台接口需要 API Token，可同时声明 `credentials` 能力与 `[[credentials]]` 表单项，由操作系统安全凭据库托管：

```toml
id = "example-oj"
name = "Example OJ"
version = "0.1.0"
description = "接入 Example OJ 账号、提交记录、Rating 历史与赛程"
entry = "index.js"
capabilities = ["oj_source", "credentials"]

[permissions]
domains = ["api.example-oj.org", "example-oj.org"]
workspace_read = false

[oj]
short_name = "ExOJ"
handle_placeholder = "输入用户名或个人主页链接"
handle_placeholder_en = "Enter handle or profile URL"
slug_prefix = "ex"

# 可选：为需要浏览器 Cookie / 安全校验的平台启用桌面端内置网页登录
[oj.web_login]
login_url = "https://example-oj.org/login"
origin = "https://example-oj.org"
check_js = "Boolean(document.querySelector('a[href^=\"/user/\"]') && !location.pathname.startsWith('/login'))"
extract_handle_js = "(document.querySelector('a[href^=\"/user/\"]')?.getAttribute('href')?.match(/^\\/user\\/([^/?#]+)/)?.[1] ?? null)"

[difficulty]
kind = "rating"

[[difficulty.tiers]]
min = 0
label = "灰"
label_en = "Gray"
color = "#808080"

[[difficulty.tiers]]
min = 1200
label = "绿"
label_en = "Green"
color = "#008000"

[[difficulty.tiers]]
min = 1600
label = "蓝"
label_en = "Blue"
color = "#0000ff"

[[credentials]]
key = "api_token"
label = "API Token"
description = "可选：用于读取私有提交或提升接口限额"
secret = true
required = false
placeholder = "输入平台个人设置中的 Token"
```

> 若平台使用离散分档难度（如 1–7 档或 1–5 星），将 `[difficulty].kind` 设为 `"tiers"`，为每个档位声明 `value`（匹配插件上报的整数 `raw_rating`）、`label`、`label_en`、`color`；若平台同时具备独立的连续账号 Rating 色阶，可另行声明 `[rating]`（未声明 `[rating]` 且 `[difficulty].kind == "rating"` 时，宿主自动复用 `[difficulty]`）。

#### `index.js`

以下示例实现全部核心 `oj_source` 钩子，演示 `host.http.fetch`（通过 `credentialHeader` 自动注入凭据请求头）与 `host.credentials.get` 的用法：

```js
function apiGet(path) {
  const hasToken = Boolean(host.credentials.get("api_token"));
  const res = host.http.fetch({
    url: "https://api.example-oj.org" + path,
    method: "GET",
    headers: { Accept: "application/json" },
    ...(hasToken
      ? { credentialHeader: { header: "Authorization", key: "api_token", prefix: "Bearer " } }
      : {}),
  });
  if (res.status < 200 || res.status >= 300) {
    throw new Error(`Example OJ HTTP ${res.status} for ${path}`);
  }
  return JSON.parse(res.body);
}

function verify(ctx) {
  const handle = String((ctx && ctx.handle) || "").trim();
  if (!handle) {
    return { ok: false, message: "handle 不能为空" };
  }
  try {
    const user = apiGet("/users/" + encodeURIComponent(handle));
    return { ok: true, handle: user.handle || handle };
  } catch (e) {
    return { ok: false, message: String(e && e.message ? e.message : e) };
  }
}

function syncAccount(ctx) {
  const handle = String((ctx && ctx.handle) || "").trim();
  const user = apiGet("/users/" + encodeURIComponent(handle));
  const ratings = apiGet("/users/" + encodeURIComponent(handle) + "/ratings");

  return {
    handle: user.handle || handle,
    rating: user.rating != null ? Number(user.rating) : null,
    max_rating: user.maxRating != null ? Number(user.maxRating) : null,
    rank: user.rank ? String(user.rank) : null,
    rating_history: ratings.map((row) => ({
      contest_id: String(row.contestId),
      contest_name: String(row.contestName || ""),
      rating_before: Number(row.oldRating || 0),
      rating_after: Number(row.newRating || 0),
      rank: row.rank != null ? Number(row.rank) : null,
      at: Number(row.updatedAtSec || 0),
    })),
  };
}

function syncSummary(ctx) {
  const handle = String((ctx && ctx.handle) || "").trim();
  const user = apiGet("/users/" + encodeURIComponent(handle));
  return {
    handle: user.handle || handle,
    solved_count: Number(user.solvedCount || 0),
    submission_count: user.submissionCount != null ? Number(user.submissionCount) : null,
    rating: user.rating != null ? Number(user.rating) : null,
    max_rating: user.maxRating != null ? Number(user.maxRating) : null,
    rank: user.rank ? String(user.rank) : null,
    solved_problem_keys: Array.isArray(user.solvedKeys) ? user.solvedKeys.map(String) : [],
  };
}

function syncSubmissions(ctx, cursor) {
  const handle = String((ctx && ctx.handle) || "").trim();
  const query = cursor ? "?after=" + encodeURIComponent(cursor) : "";
  const page = apiGet("/users/" + encodeURIComponent(handle) + "/submissions" + query);

  const submissions = (page.items || []).map((row) => {
    const rawRating = row.rating != null ? Number(row.rating) : null;
    return {
      submission_id: String(row.id),
      handle,
      contest_id: row.contestId != null ? String(row.contestId) : null,
      problem_index: row.problemIndex ? String(row.problemIndex) : null,
      problem_key: String(row.problemKey),
      problem_title: String(row.problemTitle || row.problemKey),
      problem_url: row.problemUrl ? String(row.problemUrl) : null,
      raw_rating: rawRating,
      tags: Array.isArray(row.tags) ? row.tags.map(String) : [],
      verdict: row.verdict === "OK" ? "AC" : String(row.verdict || "OTHER"),
      language: row.language ? String(row.language) : null,
      submitted_at: Number(row.submittedAtSec || 0),
    };
  });

  return {
    submissions,
    next_cursor: page.nextCursor != null ? String(page.nextCursor) : cursor || null,
  };
}

function fetchContests(_ctx) {
  const rows = apiGet("/contests?upcoming=1");
  return rows.map((row) => ({
    contest_id: String(row.id),
    name: String(row.name || ""),
    start_time: Number(row.startTimeSec || 0),
    duration_sec: Number(row.durationSec || 0),
    format: row.format ? String(row.format) : null,
    url: "https://example-oj.org/contests/" + row.id,
  }));
}

function parseProblemUrl(rawUrl) {
  if (typeof rawUrl !== "string") return null;
  const trimmed = rawUrl.trim();
  const m = trimmed.match(/^https?:\/\/example-oj\.org\/problems\/([A-Za-z0-9_-]+)(?:[/?#].*)?$/i);
  if (!m) return null;
  return {
    platform: "example-oj",
    problem_id: m[1],
    url: trimmed,
  };
}

module.exports = {
  verify,
  syncAccount,
  syncSummary,
  syncSubmissions,
  fetchContests,
  parseProblemUrl,
};
```

> 参考仓库内置的 `crates/xcpc-plugin/plugins/codeforces/index.js` 与 `atcoder/index.js` 可查看生产级分页重试、评测中（`TESTING`）游标保护与 HTML 解析范例。

### 原生难度、Rating 色阶与平台信息（`[difficulty]` / `[rating]` / `[oj]`）

自 `@xcpc-workstation/plugin-sdk` `v0.4.0` 起，宿主不再做跨平台难度换算（`normalizeRating`）；原生难度只作参考显示，题目难度由用户自己评（1–5 五档）：

- **`[difficulty]`（题目难度体系）**：支持 `kind = "rating"`（连续数值分档，按严格递增 `min` 匹配，字段 `{ min, label, label_en?, color }`）与 `kind = "tiers"`（离散整数档位，按 `value == raw_rating` 匹配，字段 `{ value, label, label_en?, color }`）。宿主只用它在提交、题单题目等处显示原生难度标签与颜色。
- **`[rating]`（账号 / 比赛 Rating 色阶，可选）**：结构为 `tiers = [{ min, label, label_en?, color }]`；未声明且 `[difficulty].kind == "rating"` 时自动复用 `[difficulty]`。
- **`[oj]`（OJ 通用元信息，可选）**：
  - `handle_placeholder` / `handle_placeholder_en`：账号输入框占位提示；
  - `short_name`：可选平台短名称（如 `"QOJ"`），用于训练看板、筛选标签与图表 Tab；缺省时回退到插件 `name`。
  - `slug_prefix`：通过 URL 收录题目时生成建议 ID 的前缀（`1..=16` 位小写字母/数字/`-`，缺省回退插件 ID）。
  - `[oj.web_login]`（可选）：声明桌面端内置 WebView 网页登录配置（`login_url`、可选 `origin`、`check_js`、`extract_handle_js`）。用户通过网页登录后，`host.session.isLoggedIn()` 返回 `true`，未显式附带 `Cookie` 请求头的同源 `host.http.fetch` 将自动由桌面端隐藏 WebView 代理执行（完整保留 `HttpOnly` 与会话 Cookie）；手动 Cookie 仍作为 CLI/高级回退保留。
- **不参与统计**：分组、筛选、看板统计、技能树与成就门槛只用用户自评的难度（`training/difficulty.toml` 与 `problem.toml` 的 `difficulty`），原生难度不换算、不排序；旧清单档位上的 `priority` 字段会被忽略。

### `oj_source` 钩子契约速查

`xcpc plugin check` 强制要求 `oj_source` 插件至少导出 `syncSummary` 或 `syncAccount` 之一；其余钩子按需导出，宿主运行时通过反射检测是否支持：

| 导出函数 | 入参 | 返回结构 | 说明 |
| :--- | :--- | :--- | :--- |
| `verify` | `ctx: { handle: string }` | `{ ok: boolean, handle?: string, message?: string }` | 校验账号是否存在或凭据是否有效；返回 `ok: true` 且携带 `handle` 时，桌面端会自动回填保存规范化后的 Handle（例如从主页 URL 提取的 UID）。 |
| `syncAccount` | `ctx: { handle: string }` | `{ handle, rating?, max_rating?, rank?, rating_history: OjRatingChange[] }` | 同步账号段位与完整 Rating 历史；`OjRatingChange = { contest_id, contest_name, rating_before, rating_after, rank?, at }`（`at` 为 Unix 秒级时间戳）。 |
| `syncSummary` | `ctx: { handle: string }` | `{ handle, solved_count, submission_count?, rating?, max_rating?, rank?, solved_problem_keys? }` | 轻量汇总同步（适合无分页提交 API 的平台）。 |
| `syncSubmissions` | `ctx: { handle: string }, cursor: string \| null` | `{ submissions: OjSubmission[], next_cursor?: string \| null }` | 增量拉取提交记录；`OjSubmission` 包含 `submission_id`、`handle`、`contest_id?`、`problem_index?`、`problem_key`、`problem_title`、`problem_url?`、`raw_rating?`（平台原生数值或分档整数）、`tags?`、`verdict`（归一化为 `"AC" \| "WA" \| "TLE" \| "MLE" \| "RE" \| "CE" \| "PE" \| "OTHER"`）、`language?`、`submitted_at`（Unix 秒）。 |
| `fetchContests` | `ctx: { handle: string }` | `OjContest[]` | 返回即将开始或进行中的比赛列表；`OjContest = { contest_id, name, start_time, duration_sec, format?, url? }`（时间戳单位为秒）。 |
| `parseProblemUrl` | `url: string` | `{ platform, problem_id, contest_id?, problem_index?, url } \| null` | 从剪贴板或题目来源链接中识别平台与题号。 |
| `buildContestProblemUrl` | `contestUrl: string, label: string` | `string \| null` | 可选（纯离线）：将比赛级链接与题号标签（如 `"A"`）拼装为该平台对应的题目链接（例如 AtCoder 的 `/contests/<cid>/tasks/<cid>_<a>`）；未导出或返回 `null` 时宿主回退至 `{contestUrl}/problem/{label}`。 |
| `fetchProblem` | `ctx: { handle: string }, id: string` | `{ problem_id, title, url?, raw_rating?, tags?, statement_md?, samples? } \| null` | 可选：按题号抓取题面元数据与样例（`raw_rating` 原样返回平台原生难度值）。 |

### 联调与信任授权

```bash
# 1. 静态检查导出契约与域名白名单
xcpc plugin check ./my-oj

# 2. 直接在沙箱中单测各钩子（无需安装）
xcpc plugin test ./my-oj verify --args '{"handle":"alice"}'
xcpc plugin test ./my-oj syncSubmissions --args '[{"handle":"alice"}, null]'
xcpc plugin test ./my-oj parseProblemUrl --args '"https://example-oj.org/problems/P1001"'

# 3. 链接到本地插件目录并执行一次信任授权（因声明了 domains / credentials）
xcpc plugin link ./my-oj
xcpc plugin trust example-oj
```

---

## 2. 扩展点：`commands`、`importer`、`exporter`

单个插件可在 `capabilities` 中同时声明多种扩展点，并在同一份 `index.js` 中导出对应处理函数。

### 命令面板（`commands`）

在 `manifest.toml` 中声明 `capabilities = ["commands"]` 与 `[[commands]]`（`context` 支持 `"global"`、`"problem"`、`"contest"`，默认 `"global"`）：

```toml
capabilities = ["commands"]

[[commands]]
id = "count-problems"
title = "统计当前工作区题量"
context = "global"
```

在 `index.js` 中导出 `runCommand(commandId, ctx?)`，返回 `PluginCommandAction`：

```js
function runCommand(commandId, _ctx) {
  if (commandId === "count-problems") {
    const problems = host.workspace.listProblems();
    return {
      type: "message",
      text: `当前工作区共有 ${problems.length} 道题目`,
    };
  }
  return { type: "none" };
}

module.exports = { runCommand };
```

`PluginCommandAction` 支持四种返回动作：

| `type` | 附加字段 | 行为 |
| :--- | :--- | :--- |
| `"message"` | `text: string` | 在桌面端弹出确认提示消息。 |
| `"open_tool"` | `plugin_id: string`, `tool_id?: string`, `initial_inputs?: unknown` | 打开指定工具插件并传入初始参数。 |
| `"tool_result"` | `result: ToolExecutionResult` | 直接以结构化输出块展示执行结果。 |
| `"none"` | — | 静默结束。 |

### 自定义导入器（`importer`）

在 `manifest.toml` 中声明 `capabilities = ["importer"]` 与 `[[importers]]`（必填 `id`、`name`，可选 `extensions: string[]` 扩展名数组）：

```toml
capabilities = ["importer"]

[[importers]]
id = "simple-json"
name = "Simple JSON Problem"
extensions = ["json"]
```

导出 `importPackage(files, importerId?)`，其中每个 `files[i]` 为 `{ name: string, content_base64: string, text?: string }`，返回 `ImportDraft`（`kind: "problem"` 或 `kind: "contest"`）：

```js
function importPackage(files) {
  const first = files[0];
  if (!first || !first.text) {
    throw new Error("缺少 UTF-8 JSON 文件");
  }
  const data = JSON.parse(first.text);
  return {
    kind: "problem",
    id: data.id,
    title: data.title,
    statement_md: data.statement_md,
    editorial_md: data.editorial_md,
    tags: data.tags || [],
    time_limit: data.time_limit || "1000ms",
    memory_limit: data.memory_limit || "256MiB",
    samples: data.samples || [],
  };
}

module.exports = { importPackage };
```

### 自定义导出器（`exporter`）

在 `manifest.toml` 中声明 `capabilities = ["exporter"]` 与 `[[exporters]]`（必填 `id`、`name`、`extension`）：

```toml
capabilities = ["exporter"]

[[exporters]]
id = "markdown-bundle"
name = "Markdown 归档包"
extension = "zip"
```

导出 `exportPackage(ctx, exporterId?)`（`ctx: ExportContext` 包含 `kind: "problem" | "contest"`、`id`、`title`、`metadata`、`statement_md?`、`editorial_md?`、`samples?`、`pdf_base64?`、`problems?`），返回 `ExportOutput`（`{ files: [{ path, text?, content_base64? }], summary? }`）：

当导出对象为比赛（`kind: "contest"`）时，`ExportContext` 按以下规则组装：

- **顶层字段**：`title` 取自 `contest.meta.name`，`metadata` 为序列化后的 `contest.meta`，`problems` 为按赛题顺序排列的子 `ExportContext` 数组；顶层的 `statement_md`、`editorial_md` 与 `samples` 均省略。
- **冻结快照与覆写合并**：已冻结比赛从 `contests/<id>/snapshot/` 读取隔离快照，不受题库后续修改影响。每道子题的 `metadata` 与 `title` 均已合并比赛级覆写（`title`、`limits` 与按模板分命名空间的 `template_options`），`statement_md` 优先选取与比赛语言 `contest.meta.language` 匹配的题面，缺失时依次回退到无语言标记的 `statement.md` 及首个可用题面。
- **`pdf_base64` 填充规则**：子题条目中的 `pdf_base64` 始终不设置；顶层 `pdf_base64` 在桌面端导出时读取缓存 PDF——已冻结比赛仅读取 `contests/<id>/snapshot/<id>.pdf`（缺失时不回退到 `build/<id>.pdf`），未冻结比赛读取 `build/<id>.pdf`；在 CLI 中执行 `xcpc export <plugin>:<exporter>` 时，仅在传入 `--with-pdf` 时现场编译并附带 `pdf_base64`，否则省略。

```js
function exportPackage(ctx) {
  const zipBase64 = host.archive.createZip([
    { path: `${ctx.id}/statement.md`, text: ctx.statement_md || "" },
    { path: `${ctx.id}/meta.json`, text: JSON.stringify(ctx.metadata, null, 2) },
  ]);
  return {
    summary: `已打包 ${ctx.id}.zip`,
    files: [{ path: `${ctx.id}.zip`, content_base64: zipBase64 }],
  };
}

module.exports = { exportPackage };
```

---

## 3. 工作区读写与通用宿主 API

### 工作区访问（`workspace_read` / `workspace_write`）

在 `manifest.toml` 中按最小权限原则声明：

```toml
[permissions]
workspace_read = true
workspace_write = false
```

声明任一工作区权限都会触发 `pending_trust` 信任确认。**安全边界**：插件永远无法删除题目/比赛/算法模板，也无法解冻已冻结的比赛；对已冻结比赛的写入会被 Core 层直接拒绝。

| 权限要求 | `host.workspace.*`（QuickJS 同步） / `xcpc.workspace.*`（WebView 异步） | 说明 |
| :--- | :--- | :--- |
| `workspace_read` | `listProblems()` / `getProblem(id)` | 列出题目摘要或读取完整题面、题解与样例。 |
| `workspace_read` | `listContests()` / `getContest(id)` | 列出比赛摘要或读取赛题列表与冻结状态。 |
| `workspace_read` | `listSnippets()` / `getSnippet(id)` | 列出或读取算法模板库条目。 |
| `workspace_read` | `listTrds()` / `getTrd(id)` | 列出或读取团队参考手册（TRD）配置与章节。 |
| `workspace_write` | `createProblem(input)` | 创建新题目（支持 `id`、`title`、`tags?`、`difficulty?`（1–5）、`time_limit?`、`memory_limit?`、`statement_md?`、`editorial_md?`、`samples?`）。 |
| `workspace_write` | `updateProblem(id, patch)` | 局部更新题目元数据（传 `difficulty: null` 可清除难度）、题面或题解。 |
| `workspace_write` | `setSamples(problemId, samples)` | 替换题目样例列表，返回 `{ count }`。 |
| `workspace_write` | `upsertSnippet(input)` | 新增或更新算法模板条目（`id`、`title`、`category?`、`tags?`、`language?`、`code?`、`notes?`、`time_complexity?`、`space_complexity?`、`description?`）。 |

### 内置 Typst / 数学渲染（`host.render`）

QuickJS 沙箱通过 `host.render`、WebView 侧通过 `xcpc.render` 复用内置 Typst 与 LaTeX 数学引擎（沙箱化执行，禁止读取本地文件）：

```js
// 1. 渲染 Typst 源码为 SVG 或 PNG Base64
const typstOut = host.render.renderTypst("= 推导\n$a^2 + b^2 = c^2$", {
  format: "svg",   // "svg" | "png"
  scale: 2,        // PNG 缩放倍率
  widthPt: 360,    // 可选版心宽度（pt）
  theme: "light",  // "light" | "dark"
});
// 返回：{ svg?, pngBase64?, width, height }

// 2. 渲染 LaTeX 数学公式
const mathOut = host.render.renderMath("\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}", {
  display: true,
  format: "png",
  scale: 2,
  theme: "dark",
});

// 3. 将 SVG 字符串栅格化为 PNG Base64 或 RGBA 像素缓冲（仅 QuickJS）
const pngBase64 = host.render.svgToPng("<svg .../>", 2);
const rgba = host.render.svgToRgba("<svg .../>", 2); // { width, height, rgba_base64 }
```

### ZIP 归档与哈希（`host.archive` / `host.crypto`）

适用于导入导出器与题包校验，内建 Zip Slip 路径逃逸拦截（包含 `..` 或绝对路径的条目会被拒绝）：

```js
// 创建内存 ZIP 并返回 Base64
const zipB64 = host.archive.createZip([
  { path: "problem.toml", text: 'title = "A + B"\n' },
  { path: "assets/fig.png", content_base64: pngBase64 },
]);

// 列出与读取 ZIP 条目
const entries = host.archive.listZip(zipB64); // [{ path, size, is_dir }]
const files = host.archive.readZip(zipB64, { paths: ["problem.toml"], asText: true });

// 计算 SHA-256（支持 "utf8" 默认或 "base64"）
const digestUtf8 = host.crypto.sha256("hello");
const digestBin = host.crypto.sha256(zipB64, "base64");
```

### 其他 QuickJS 宿主工具

- `host.html.select(html, cssSelector)`：使用 CSS 选择器解析 HTML 页面，返回 `[{ text, html, attrs }]`。
- `host.kv.get<T>(key)` / `host.kv.set(key, value)` / `host.kv.delete(key)`：插件作用域轻量键值缓存。
- `host.highlight(code, lang?)`：调用内置词法高亮器，返回 `{ language, lines: [{ tokens: [{ kind, text }] }] }`。
- `host.log(level, msg)`：按 `"debug" | "info" | "warn" | "error"` 输出沙箱诊断日志。

---

## 4. 信息源插件（`info_source`） {#info-source}

在 `manifest.toml` 中声明 `capabilities = ["info_source"]`，可向「信息」空间提供资源导航包、纯声明式公告提取规则、QuickJS 动态抓取源或赛站榜单数据源（上述形态可自由组合，且至少声明 `[[nav_packs]]`、`[[declarative_feeds]]`、`[[info_feeds]]`、`[[board_sources]]` 或 `nav_dynamic = true` 之一）。

### 形态 A：纯声明式导航包与声明式提取（零 JS、免信任弹窗）

仅声明本地只读 `.toml` / `.json` 清单且无敏感权限时，无需提供 `index.js`，安装即可启用且不触发 `pending_trust` 信任弹窗：

```toml
id = "my-info-pack"
name = "My XCPC Info Pack"
version = "0.1.0"
capabilities = ["info_source"]

[[nav_packs]]
id = "starter"
name = { zh = "常用入口", en = "Essentials" }
entry = "nav/starter.toml"

[[declarative_feeds]]
id = "announcements"
name = { zh = "赛事公告", en = "Announcements" }
entry = "feeds/announcements.toml"
```

- 路径安全：`entry` 仅允许插件目录内的相对 `.toml` / `.json` 路径，拒绝 `..` 路径穿越与符号链接。
- 导航包布局与字段：导航包分类支持 `layout = "grid"`（默认）与 `layout = "table"`（可配 `column_labels = { copy?, meta?, note? }`）；条目支持可选 `url` 与 `copy_value`（至少提供其一，`copy_value` 上限 256 字符），以及 `copy_label`、`meta`、`note`、可展开的 `detail`（单语言上限 4096 字符）与 `icon`（导航包内相对路径的图片文件，不超过 256 KiB，或 `https://` 图标地址；动态 `fetchInfoNav()` 只接受 `https://`）。省略 `icon` 时，桌面端直接从条目所在站点获取图标，取不到则显示首字母徽标。
- 清单格式：导航包（`nav/*.toml`）与声明式提取描述符（`feeds/*.toml`）的完整示例与大小护栏详见[信息中心](../info/index.md)。

### 形态 B：QuickJS 动态信息源（`[[info_feeds]]` / `nav_dynamic`）

需要聚合 JSON API 或执行自定义 HTML 解析时，可声明 `entry = "index.js"` 与 `[permissions].domains`（触发 `pending_trust`，需执行 `xcpc plugin trust <id>`）：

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
```

在 `index.js` 中按需导出 `fetchInfoFeed(ctx)` 与/或 `fetchInfoNav()`（完整类型定义见 `packages/plugin-sdk/host.d.ts` 中的 `InfoSourcePlugin`）：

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

> 插件返回的 `content`（`content_format` 支持 `"markdown"`、`"html"`、`"text"`）与链接均由 Rust Core 统一清洗与协议校验（仅允许 `http://`/`https://`，远程图片不自动拉取）。

### 形态 C：QuickJS 榜单数据源（`[[board_sources]]`）

如需为「信息 → 榜单」提供在线赛站目录索引（例如指向公开 RankLand `.srk.json` / XCPCIO / CLICS 镜像）或接入非标准外榜，可在 `manifest.toml` 中声明 `[[board_sources]]` 与 `[permissions].domains`（触发 `pending_trust`，需执行 `xcpc plugin trust <id>`）：

```toml
id = "my-board-source"
name = "Regional Board Index"
version = "0.1.0"
entry = "index.js"
capabilities = ["info_source"]

[permissions]
domains = ["boards.example.org"]

[[board_sources]]
id = "regional"
name = { zh = "区域赛榜单", en = "Regional Standings" }
```

在 `index.js` 中必须导出 `fetchBoardIndex(ctx)`（`xcpc plugin check` 会强制校验），并可按需导出 `fetchBoardContest(ctx)`（完整类型定义见 `packages/plugin-sdk/host.d.ts` 中的 `InfoSourcePlugin`、`BoardIndexResult` 与 `BoardContestData`）：

```js
// 1. 必需：返回赛站目录索引（ctx = { boardSourceId }）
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
      data_url: row.data_url,             // 可选：直连 HTTPS 数据地址（由 Core 原生解析）
      url: row.url,
      tags: row.tags || [],
    })),
  };
}

// 2. 可选：当 protocol === "plugin" 时返回归一化榜单数据（ctx = { boardSourceId, contestId }）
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
      medals: raw.medals,
      groups: raw.groups,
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

> 索引条目中的 `data_url` 仅允许 `https://`（本地回环豁免）；若 `protocol` 为 `"srk"`、`"xcpcio"` 或 `"clics"` 且提供了 `data_url`，Core 会直接调用原生解析器按需下载并压缩缓存，无需在插件内实现 `fetchBoardContest`。

---

## 5. 知识包插件（`knowledge_pack`） {#knowledge-pack}

在 `manifest.toml` 中声明 `capabilities = ["knowledge_pack"]` 与 `[[knowledge_packs]]`，即可向「信息 → 百科」分发离线算法知识库（目录或 `.kpack.tar.zst` 归档）。纯声明式 `knowledge_pack` 插件**无需 `index.js`**，未声明敏感权限时**不触发** `pending_trust` 信任弹窗。

使用 CLI 一键初始化脚手架（生成 `manifest.toml`、`pack/pack.toml`、`pack/LICENSE` 与 `pack/docs/index.md`）：

```bash
xcpc plugin init ./my-knowledge-pack --kind knowledge-pack
```

### `manifest.toml`

```toml
id = "my-knowledge-pack"
name = "My Algorithm Notes"
version = "0.1.0"
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "my-notes"
name = { zh = "个人算法笔记", en = "My Algorithm Notes" }
path = "pack" # 插件目录内的知识包目录，或单个 .kpack.tar.zst 归档路径
license = "CC-BY-SA-4.0"
upstream_repo = "https://github.com/example/my-algorithm-notes"
```

### `pack/pack.toml`

`pack.toml` 仅允许声明只读知识包元数据：

```toml
pack_id = "my-notes"
name = { zh = "个人算法笔记", en = "My Algorithm Notes" }
version = "0.1.0"
upstream_repo = "https://github.com/example/my-algorithm-notes"
license = "CC-BY-SA-4.0"
layout_flavor = "flat_dir" # "mkdocs" | "literate_nav" | "flat_dir"
docs_dir = "docs"

[attribution]
title = "My Algorithm Notes"
author = "Example Author"
source = "https://github.com/example/my-algorithm-notes"
license_url = "https://creativecommons.org/licenses/by-sa/4.0/"
```

### 校验门禁与版权规范

- **体积门禁与媒体拆分**：单个知识包目录或 `.kpack.tar.zst` 归档上限为 **`64 MiB`**（`pack.toml` 上限 `2 MiB`）。使用 `xcpc info wiki pack-build <source-dir> --out <dir>` 打包时，超限会自动将大体积位图拆分为伴生媒体包 `*-media.kpack.tar.zst` 并生成文件 SHA-256 校验表。
- **只读与路径隔离**：禁止在 `pack.toml` 中出现任何脚本、模板覆写、网络权限或远端拉取键；所有相对路径拒绝 `..` 穿越与符号链接逃逸。
- **CC BY-SA 4.0 TASL 署名**：CC BY-SA 4.0 知识包必须填写完整 `[attribution]`（`title`、`author`、`source`、`license_url`）并附带 `LICENSE` 文件。
- **署名与许可要求**：CC BY-SA 4.0 与非商用（NonCommercial / CC BY-NC-SA 等）知识包必须在 `pack.toml` 提供完整 TASL 四要素署名并附带 `LICENSE` 文件。

---

## 延伸阅读

- [插件开发指南](./development.md)：安装 SDK、脚手架初始化、热重载联调、校验打包与上架。
- [工具插件开发](./tool-plugins.md)：无头表单工具与纯 Web `<WebView>` 工具开发指南。
- [安全边界与信任门控](./security.md)：域名白名单、凭据托管、`pending_trust` 与沙箱资源配额。
