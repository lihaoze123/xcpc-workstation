---
title: OJ Sources & Extensions
---

# OJ Sources & Extensions

Beyond tools, typesetting templates, and training packs, XCPC Workstation lets you author **OJ source plugins** (`oj_source`) and **workflow extension points** (`commands`, `importer`, `exporter`) inside the QuickJS sandbox, with opt-in workspace read/write access and built-in host utilities (`host.render`, `host.archive`, `host.crypto`).

For scaffolding, hot reload, validation, and packaging commands, see the [Plugin Development Guide](./development.md).

---

## 1. OJ Source Plugins (`oj_source`)

Scaffold a minimal directory with `xcpc plugin init ./my-oj --kind oj` (or add `--vite` for TypeScript): `my-oj/{manifest.toml, index.js}`.

### Complete Runnable Example

#### `manifest.toml`

An `oj_source` plugin must explicitly whitelist allowed HTTPS hosts under `[permissions].domains` (`*` is forbidden). If the platform API requires an API token, also declare the `credentials` capability and `[[credentials]]` fields so secrets are stored in the OS credential store:

```toml
id = "example-oj"
name = "Example OJ"
version = "0.1.0"
description = "Sync Example OJ accounts, submissions, rating history, and upcoming contests"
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

# Optional: enable built-in desktop WebView sign-in for platforms requiring HttpOnly / anti-bot cookies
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
description = "Optional: required for private submissions or higher rate limits"
secret = true
required = false
placeholder = "Paste token from platform account settings"
```

> For platforms with discrete difficulty tiers (such as 1–7 tiers or 1–5 stars), set `[difficulty].kind = "tiers"` and specify `value` (matching the integer `raw_rating` reported by the plugin), `label`, `label_en`, and `color` for each tier. If a platform also has a separate continuous account rating scale, declare `[rating]` alongside `[difficulty]` (when `[rating]` is omitted and `[difficulty].kind == "rating"`, the host automatically reuses `[difficulty]`).

#### `index.js`

This example implements the core `oj_source` hooks using `host.http.fetch` (with `credentialHeader` injection) and `host.credentials.get`:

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
    return { ok: false, message: "handle is required" };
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

> See the built-in `crates/xcpc-plugin/plugins/codeforces/index.js` and `atcoder/index.js` for production examples of paginated retry, `TESTING`-verdict cursor protection, and HTML parsing.

### Native Difficulty, Rating Scales & Platform Metadata (`[difficulty]` / `[rating]` / `[oj]`)

Starting with `@xcpc-workstation/plugin-sdk` `v0.4.0`, the host no longer converts difficulty across platforms (`normalizeRating`); native difficulty is shown as a reference only, and users rate problem difficulty themselves (five levels, 1–5):

- **`[difficulty]` (problem difficulty scale)**: Supports `kind = "rating"` (continuous numeric thresholds with strictly ascending `min`, fields `{ min, label, label_en?, color }`) and `kind = "tiers"` (discrete integer tiers matched by `value == raw_rating`, fields `{ value, label, label_en?, color }`). The host uses it only to show native difficulty labels and colors on submissions, sheet items, and similar places.
- **`[rating]` (account/contest rating scale, optional)**: Uses `tiers = [{ min, label, label_en?, color }]`. When omitted and `[difficulty].kind == "rating"`, the host automatically reuses `[difficulty]`.
- **`[oj]` (platform UX metadata, optional)**:
  - `handle_placeholder` / `handle_placeholder_en`: Placeholder text for the account handle input field;
  - `short_name`: Optional short platform label (e.g. `"QOJ"`) used in training dashboards, filter pills, and chart tabs (falls back to manifest `name`).
  - `slug_prefix`: Short slug prefix (`1..=16` lowercase ASCII letters, digits, or `-`) used when generating suggested problem IDs from URLs (falls back to plugin ID when omitted).
  - `[oj.web_login]` (optional): Declares desktop WebView sign-in (`login_url`, optional `origin`, `check_js`, `extract_handle_js`). Once signed in, `host.session.isLoggedIn()` returns `true` and same-origin `host.http.fetch` requests without an explicit `Cookie` header are transparently proxied through the desktop WebView (preserving `HttpOnly` and session cookies); manual Cookie remains available as a CLI/advanced fallback.
- **Never counted**: Grouping, filters, dashboard statistics, the skill tree, and achievement thresholds use only the difficulty users rate themselves (`training/difficulty.toml` and `problem.toml` `difficulty`); native difficulty is never converted or sorted on. A `priority` field left on old manifest tiers is ignored.

### `oj_source` Hook Contract Reference

`xcpc plugin check` requires every `oj_source` plugin to export at least one of `syncSummary` or `syncAccount`. All other hooks are optional and detected dynamically by the host:

| Exported Function | Arguments | Return Shape | Purpose |
| :--- | :--- | :--- | :--- |
| `verify` | `ctx: { handle: string }` | `{ ok: boolean, handle?: string, message?: string }` | Verify that a handle exists and credentials are valid. When `ok: true` includes a normalized `handle` (e.g. a UID extracted from a profile URL), the desktop app persists it automatically. |
| `syncAccount` | `ctx: { handle: string }` | `{ handle, rating?, max_rating?, rank?, rating_history: OjRatingChange[] }` | Sync account rank and full rating history; `OjRatingChange = { contest_id, contest_name, rating_before, rating_after, rank?, at }` (`at` in Unix seconds). |
| `syncSummary` | `ctx: { handle: string }` | `{ handle, solved_count, submission_count?, rating?, max_rating?, rank?, solved_problem_keys? }` | Lightweight summary sync (useful for platforms without paginated submission APIs). |
| `syncSubmissions` | `ctx: { handle: string }, cursor: string \| null` | `{ submissions: OjSubmission[], next_cursor?: string \| null }` | Incremental submission sync; `OjSubmission` fields: `submission_id`, `handle`, `contest_id?`, `problem_index?`, `problem_key`, `problem_title`, `problem_url?`, `raw_rating?` (platform-native rating or discrete tier integer), `tags?`, `verdict` (`"AC" \| "WA" \| "TLE" \| "MLE" \| "RE" \| "CE" \| "PE" \| "OTHER"`), `language?`, `submitted_at` (Unix seconds). |
| `fetchContests` | `ctx: { handle: string }` | `OjContest[]` | Return upcoming or active contests; `OjContest = { contest_id, name, start_time, duration_sec, format?, url? }` (timestamps in seconds). |
| `parseProblemUrl` | `url: string` | `{ platform, problem_id, contest_id?, problem_index?, url } \| null` | Extract platform and problem ID from a URL. |
| `buildContestProblemUrl` | `contestUrl: string, label: string` | `string \| null` | Optional offline hook: derive the per-problem URL from a bound contest URL and problem label (used when binding a VP contest; falls back to `{contestUrl}/problem/{label}` if omitted or returning `null`). |
| `fetchProblem` | `ctx: { handle: string }, id: string` | `{ problem_id, title, url?, raw_rating?, tags?, statement_md?, samples? } \| null` | Optional: fetch problem metadata and samples by ID (`raw_rating` reports the platform-native difficulty value). |

### Testing & Trusting Locally

```bash
# 1. Validate export contracts and domain whitelist
xcpc plugin check ./my-oj

# 2. Invoke hooks directly inside the QuickJS sandbox
xcpc plugin test ./my-oj verify --args '{"handle":"alice"}'
xcpc plugin test ./my-oj syncSubmissions --args '[{"handle":"alice"}, null]'
xcpc plugin test ./my-oj parseProblemUrl --args '"https://example-oj.org/problems/P1001"'

# 3. Link locally and approve network/credential permissions
xcpc plugin link ./my-oj
xcpc plugin trust example-oj
```

---

## 2. Extension Points: `commands`, `importer`, `exporter`

A single plugin may declare multiple capabilities in `manifest.toml` and export the corresponding handlers from `index.js`.

### Command Palette (`commands`)

Declare `capabilities = ["commands"]` and `[[commands]]` (`context` accepts `"global"`, `"problem"`, or `"contest"`; default `"global"`):

```toml
capabilities = ["commands"]

[[commands]]
id = "count-problems"
title = "Count Workspace Problems"
context = "global"
```

Export `runCommand(commandId, ctx?)` returning a `PluginCommandAction`:

```js
function runCommand(commandId, _ctx) {
  if (commandId === "count-problems") {
    const problems = host.workspace.listProblems();
    return {
      type: "message",
      text: `Active workspace contains ${problems.length} problems`,
    };
  }
  return { type: "none" };
}

module.exports = { runCommand };
```

Supported `PluginCommandAction` variants:

| `type` | Additional Fields | Behavior |
| :--- | :--- | :--- |
| `"message"` | `text: string` | Shows a notification message in the desktop app. |
| `"open_tool"` | `plugin_id: string`, `tool_id?: string`, `initial_inputs?: unknown` | Opens the target tool plugin with an optional initial payload. |
| `"tool_result"` | `result: ToolExecutionResult` | Renders structured output blocks directly. |
| `"none"` | — | Completes silently. |

### Custom Importer (`importer`)

Declare `capabilities = ["importer"]` and `[[importers]]` (required: `id`, `name`; optional: `extensions: string[]`):

```toml
capabilities = ["importer"]

[[importers]]
id = "simple-json"
name = "Simple JSON Problem"
extensions = ["json"]
```

Export `importPackage(files, importerId?)`, where each `files[i]` is `{ name: string, content_base64: string, text?: string }`, returning an `ImportDraft` (`kind: "problem"` or `kind: "contest"`):

```js
function importPackage(files) {
  const first = files[0];
  if (!first || !first.text) {
    throw new Error("Expected a UTF-8 JSON file");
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

### Custom Exporter (`exporter`)

Declare `capabilities = ["exporter"]` and `[[exporters]]` (required: `id`, `name`, `extension`):

```toml
capabilities = ["exporter"]

[[exporters]]
id = "markdown-bundle"
name = "Markdown Archive"
extension = "zip"
```

Export `exportPackage(ctx, exporterId?)` (`ctx: ExportContext` includes `kind: "problem" | "contest"`, `id`, `title`, `metadata`, `statement_md?`, `editorial_md?`, `samples?`, `pdf_base64?`, `problems?`), returning an `ExportOutput` (`{ files: [{ path, text?, content_base64? }], summary? }`):

When exporting a contest (`kind: "contest"`), `ExportContext` is assembled with these rules:

- **Top-level fields**: `title` is set to `contest.meta.name`, `metadata` holds the serialized `contest.meta`, and `problems` contains the ordered child `ExportContext` entries. Top-level `statement_md`, `editorial_md`, and `samples` are omitted.
- **Frozen snapshot isolation and overrides**: Frozen contests load child problems from `contests/<id>/snapshot/`, isolated from later library edits. Each child entry's `metadata` and `title` already have contest-level overrides applied (`title`, `limits`, and per-template `template_options`), and `statement_md` selects the statement matching `contest.meta.language`, falling back to untagged `statement.md` and then the first available statement.
- **`pdf_base64` population**: Child problem entries leave `pdf_base64` unset. For desktop exports, top-level `pdf_base64` reads the cached PDF at `contests/<id>/snapshot/<id>.pdf` for frozen contests (without falling back to `build/<id>.pdf`) or `build/<id>.pdf` otherwise. For CLI exports (`xcpc export <plugin>:<exporter>`), `pdf_base64` is live-compiled only when `--with-pdf` is passed and omitted otherwise.

```js
function exportPackage(ctx) {
  const zipBase64 = host.archive.createZip([
    { path: `${ctx.id}/statement.md`, text: ctx.statement_md || "" },
    { path: `${ctx.id}/meta.json`, text: JSON.stringify(ctx.metadata, null, 2) },
  ]);
  return {
    summary: `Packaged ${ctx.id}.zip`,
    files: [{ path: `${ctx.id}.zip`, content_base64: zipBase64 }],
  };
}

module.exports = { exportPackage };
```

---

## 3. Workspace Access & Host Utility APIs

### Workspace Read/Write (`workspace_read` / `workspace_write`)

Request only the minimum permissions needed in `manifest.toml`:

```toml
[permissions]
workspace_read = true
workspace_write = false
```

Declaring either permission triggers the `pending_trust` gate. **Security boundary**: plugins can never delete problems, contests, or algorithm snippets, nor unfreeze frozen contests; writes targeting a frozen contest are rejected by the Core.

| Permission | `host.workspace.*` (QuickJS sync) / `xcpc.workspace.*` (WebView async) | Purpose |
| :--- | :--- | :--- |
| `workspace_read` | `listProblems()` / `getProblem(id)` | List problem summaries or read full statement, editorial, and samples. |
| `workspace_read` | `listContests()` / `getContest(id)` | List contest summaries or read problem order and frozen status. |
| `workspace_read` | `listSnippets()` / `getSnippet(id)` | List or read Algorithm Snippets entries. |
| `workspace_read` | `listTrds()` / `getTrd(id)` | List or read Team Reference Document (TRD) configurations and sections. |
| `workspace_write` | `createProblem(input)` | Create a new problem (`id`, `title`, `tags?`, `difficulty?` (1–5), `time_limit?`, `memory_limit?`, `statement_md?`, `editorial_md?`, `samples?`). |
| `workspace_write` | `updateProblem(id, patch)` | Partially update problem metadata (pass `difficulty: null` to clear it), statement, or editorial. |
| `workspace_write` | `setSamples(problemId, samples)` | Replace problem samples; returns `{ count }`. |
| `workspace_write` | `upsertSnippet(input)` | Create or update an Algorithm Snippet (`id`, `title`, `category?`, `tags?`, `language?`, `code?`, `notes?`, `time_complexity?`, `space_complexity?`, `description?`). |

### Built-in Typst & Math Rendering (`host.render`)

Available synchronously via `host.render` in QuickJS and asynchronously via `xcpc.render` in WebView tools (sandboxed; arbitrary filesystem reads are blocked):

```js
// 1. Render Typst source to SVG or PNG Base64
const typstOut = host.render.renderTypst("= Proof\n$a^2 + b^2 = c^2$", {
  format: "svg",   // "svg" | "png"
  scale: 2,        // PNG scale factor
  widthPt: 360,    // Optional content width in pt
  theme: "light",  // "light" | "dark"
});
// Returns: { svg?, pngBase64?, width, height }

// 2. Render LaTeX math
const mathOut = host.render.renderMath("\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}", {
  display: true,
  format: "png",
  scale: 2,
  theme: "dark",
});

// 3. Rasterize an SVG string to PNG Base64 or RGBA pixels (QuickJS only)
const pngBase64 = host.render.svgToPng("<svg .../>", 2);
const rgba = host.render.svgToRgba("<svg .../>", 2); // { width, height, rgba_base64 }
```

### ZIP Archives & Hashing (`host.archive` / `host.crypto`)

Designed for importers, exporters, and package verification; enforces Zip Slip path-traversal protection (rejects `..` or absolute entry paths):

```js
// Create an in-memory ZIP archive as Base64
const zipB64 = host.archive.createZip([
  { path: "problem.toml", text: 'title = "A + B"\n' },
  { path: "assets/fig.png", content_base64: pngBase64 },
]);

// Inspect and read ZIP entries
const entries = host.archive.listZip(zipB64); // [{ path, size, is_dir }]
const files = host.archive.readZip(zipB64, { paths: ["problem.toml"], asText: true });

// Compute SHA-256 hex digest ("utf8" default, or "base64")
const digestUtf8 = host.crypto.sha256("hello");
const digestBin = host.crypto.sha256(zipB64, "base64");
```

### Additional QuickJS Host Utilities

- `host.html.select(html, cssSelector)`: Parse HTML with CSS selectors; returns `[{ text, html, attrs }]`.
- `host.kv.get<T>(key)` / `host.kv.set(key, value)` / `host.kv.delete(key)`: Plugin-scoped key-value cache.
- `host.highlight(code, lang?)`: Built-in syntax tokenizer returning `{ language, lines: [{ tokens: [{ kind, text }] }] }`.
- `host.log(level, msg)`: Emit sandbox diagnostic logs (`"debug" | "info" | "warn" | "error"`).

---

## 4. Info Source Plugins (`info_source`) {#info-source}

Declare `capabilities = ["info_source"]` in `manifest.toml` to contribute curated navigation packs, pure declarative feed descriptors, QuickJS dynamic feeds, or contest standings sources to the **Info** space. At least one of `[[nav_packs]]`, `[[declarative_feeds]]`, `[[info_feeds]]`, `[[board_sources]]`, or `nav_dynamic = true` must be declared, and these modes can be freely combined.

### Mode A: Declarative Nav Packs & Declarative Feeds (Zero JS, No Trust Prompt)

When a plugin only declares local read-only `.toml` / `.json` manifests and requests no sensitive permissions, no `index.js` is needed and it activates immediately without triggering `pending_trust`:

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

- Path guardrails: `entry` must be a relative `.toml` or `.json` file inside the plugin directory; `..` traversal and symlinks are rejected.
- Navigation pack layouts & fields: Categories support `layout = "grid"` (default) and `layout = "table"` (with optional `column_labels = { copy?, meta?, note? }`). Entries accept optional `url` and `copy_value` (at least one required; `copy_value ≤ 256` chars), plus optional `copy_label`, `meta`, `note`, expandable `detail` (`≤ 4096` chars per locale), and `icon` (an image file inside the pack, at most 256 KiB, or an `https://` image URL; dynamic `fetchInfoNav()` accepts `https://` only). Without `icon`, the desktop app fetches the site's own favicon directly and falls back to a monogram.
- Manifest schemas and size limits for navigation packs (`nav/*.toml`) and declarative feed descriptors (`feeds/*.toml`) are documented in [Info Hub](../info/index.md).

### Mode B: QuickJS Dynamic Info Sources (`[[info_feeds]]` / `nav_dynamic`)

When aggregating JSON APIs or custom HTML structures, declare `entry = "index.js"` and `[permissions].domains` (enters `pending_trust` until approved via `xcpc plugin trust <id>`):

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

Export `fetchInfoFeed(ctx)` and/or `fetchInfoNav()` from `index.js` (see `InfoSourcePlugin` in `packages/plugin-sdk/host.d.ts` for exact TypeScript types):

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

> All returned `content` (`content_format`: `"markdown"`, `"html"`, or `"text"`) and URLs are sanitized and scheme-validated (`http://`/`https://` only) in the Rust Core; remote images are never fetched automatically.

### Mode C: QuickJS Board Sources (`[[board_sources]]`)

To provide an online contest directory index (e.g., pointing to public RankLand `.srk.json`, XCPCIO, or CLICS mirrors) or normalize non-standard external scoreboards for **Info → Standings**, declare `[[board_sources]]` and `[permissions].domains` in `manifest.toml` (enters `pending_trust` until approved via `xcpc plugin trust <id>`):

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

Export `fetchBoardIndex(ctx)` (required and checked by `xcpc plugin check`) and optionally `fetchBoardContest(ctx)` from `index.js` (see `InfoSourcePlugin`, `BoardIndexResult`, and `BoardContestData` in `packages/plugin-sdk/host.d.ts` for exact TypeScript contracts):

```js
// 1. Required: return contest directory index (ctx = { boardSourceId })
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
      group: row.group,             // optional two-level browse path, e.g. ["ICPC", "ICPC 2026 (51st)"]; absent: "Other › start year"
      short_title: row.short_title, // optional short name inside its group, e.g. "Xi'an"; absent: the full title
      start_time: row.start_time,
      duration_seconds: row.duration_seconds ?? 18000,
      frozen_seconds: row.frozen_seconds ?? 3600,
      problem_count: row.problem_count,
      protocol: row.protocol ?? "plugin", // "srk" | "xcpcio" | "clics" | "plugin"
      data_url: row.data_url,             // Optional: direct HTTPS data URL parsed natively by Core
      url: row.url,
      tags: row.tags || [],
    })),
  };
}

// 2. Optional: return normalized contest standings data when protocol === "plugin"
//    (ctx = { boardSourceId, contestId })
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

> Every `data_url` in `contests` must use `https://` (loopback exempt). When `protocol` is `"srk"`, `"xcpcio"`, or `"clics"` and `data_url` is supplied, the Rust Core downloads, parses, and caches the contest natively on demand without requiring `fetchBoardContest`.

---

## 5. Knowledge Pack Plugins (`knowledge_pack`) {#knowledge-pack}

Declare `capabilities = ["knowledge_pack"]` and `[[knowledge_packs]]` in `manifest.toml` to distribute offline algorithm knowledge bases (as a directory or `.kpack.tar.zst` archive) for **Info → Wiki**. Pure declarative `knowledge_pack` plugins require **no `index.js`** and are **exempt from `pending_trust`** when no sensitive permissions are declared.

Scaffold a new knowledge pack plugin with the CLI (generates `manifest.toml`, `pack/pack.toml`, `pack/LICENSE`, and `pack/docs/index.md`):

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
path = "pack" # relative pack directory or .kpack.tar.zst archive inside the plugin
license = "CC-BY-SA-4.0"
upstream_repo = "https://github.com/example/my-algorithm-notes"
```

### `pack/pack.toml`

`pack.toml` permits read-only declarative metadata only:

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

### Validation Guardrails & Licensing

- **64 MiB Size Cap & Media Split**: Each pack directory or `.kpack.tar.zst` archive is capped at **64 MiB** (`pack.toml` is capped at 2 MiB). Running `xcpc info wiki pack-build <source-dir> --out <dir>` automatically splits large bitmaps into a companion `*-media.kpack.tar.zst` pack when over limit and generates SHA-256 checksums.
- **Read-Only Metadata & Path Isolation**: Forbidden script, template override, network permission, or remote fetch keys in `pack.toml` are rejected; all paths enforce traversal and symlink isolation.
- **CC BY-SA 4.0 TASL Attribution**: CC BY-SA 4.0 packs must include all four `[attribution]` fields (`title`, `author`, `source`, `license_url`) and a `LICENSE` file.
- **Attribution & License Checks**: CC BY-SA 4.0 and NonCommercial (`CC-BY-NC-SA-4.0`, etc.) packs must provide complete TASL attribution in `pack.toml` and include a `LICENSE` file.

---

## Further Reading

- [Plugin Development Guide](./development.md): SDK installation, scaffolding, hot reload, validation, packaging, and publishing.
- [Tool Plugins](./tool-plugins.md): Headless form tools and pure-Web `<WebView>` tools.
- [Security Boundaries & Trust Gate](./security.md): Domain whitelists, OS credential storage, `pending_trust`, and sandbox limits.
