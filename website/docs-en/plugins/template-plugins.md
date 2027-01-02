---
title: Template Plugin Guide
---

# Template Plugin Guide

Template (`template`) plugins extend XCPC Workstation's PDF publishing pipeline with pure declarative Typst modules and bundled assets (logos, vector graphics, custom fonts)—no JavaScript, no bundler, and no Node.js required.

Because pure `template` plugins declare no network domains, credentials, or workspace read/write permissions, they **skip the trust confirmation prompt** (`pending_trust = false`) on install or link. At compile time, the engine mounts each enabled template plugin read-only at `/plugins/<plugin_id>/...` and strictly confines file reads to that plugin's canonical root.

A single template plugin can bundle any combination of three template kinds:

- `statement`: single-problem statements and contest statement booklets
- `editorial`: single-problem editorials and contest editorial booklets
- `trd`: Team Reference Document (TRD) booklets and single Algorithm Snippet previews

---

## 1. Directory Layout & Scaffolding

Scaffold a ready-to-validate template plugin with `xcpc plugin init`:

```bash
xcpc plugin init ./my-template --kind template
```

Generated layout:

```text
my-template/
├── manifest.toml            # Plugin manifest with capabilities = ["template"]
├── templates/
│   └── sample.typ           # Exports #let schema and #let render(doc)
├── assets/
│   └── badge.svg            # Referenced via relative path or /plugins/<id>/assets/...
└── fonts/                   # Optional: place .ttf / .otf / .ttc files and enable font_dirs
```

> Pure `template` plugins do not require `index.js`, `package.json`, or Node.js.

---

## 2. Complete Runnable Example

The two files below, paired with `assets/badge.svg`, pass `xcpc plugin check` and `xcpc build` directly.

### `manifest.toml`

```toml
id = "my-template"
name = "My Template Pack"
version = "0.1.0"
description = "Declarative Typst template pack for XCPC Workstation."
author = "Your Name"
capabilities = ["template"]
# Optional: uncomment after placing .ttf / .otf / .ttc files in fonts/
# font_dirs = ["fonts"]

[[templates]]
id = "sample"
entry = "templates/sample.typ"
kind = "statement"
name = "My Template"
description = "Starter statement template with declarative schema and bundled assets."
```

### `templates/sample.typ`

```typst
// Declarative Typst template plugin for XCPC Workstation.
// Built-in read-only modules: /xcpc/defaults.typ, /xcpc/fonts.typ, /xcpc/markdown.typ, /xcpc/mono.tmTheme
#import "/xcpc/defaults.typ": section, samples, subsection, runin
#import "/xcpc/fonts.typ": cjk-song, lm-roman-10

#let schema = (
  kind: "statement",
  name: (zh: "示例试题册模板", en: "Sample Statement Template"),
  description: (
    zh: "支持自定义强调色与页眉徽标的声明式排版模板",
    en: "Declarative statement template with accent color and header badge",
  ),
  groups: (
    (id: "layout", label: (zh: "版式", en: "Layout")),
  ),
  fields: (
    (
      key: "accent",
      label: (zh: "强调色", en: "Accent Color"),
      type: "color",
      scope: "book",
      group: "layout",
      default: "#0B6989",
    ),
    (
      key: "show-badge",
      label: (zh: "显示页眉徽标", en: "Show Header Badge"),
      type: "bool",
      scope: "book",
      group: "layout",
      default: true,
    ),
    (
      key: "badge-height",
      label: (zh: "徽标高度", en: "Badge Height"),
      type: "length",
      scope: "book",
      group: "layout",
      default: "12pt",
      when: (show-badge: true),
    ),
  ),
)

#let render(doc) = {
  let opts = doc.at("options", default: (:))
  let accent-hex = opts.at("accent", default: "#0B6989")
  let accent = if type(accent-hex) == str and accent-hex.starts-with("#") {
    rgb(accent-hex)
  } else {
    rgb("#0B6989")
  }
  let show-badge = opts.at("show-badge", default: true)

  set document(
    title: doc.at("pdf-title", default: doc.at("name", default: "")),
    author: if doc.at("pdf-author", default: none) != none { doc.pdf-author } else { () },
  )
  set page(
    paper: "a4",
    margin: (x: 20mm, y: 20mm),
    header: context {
      set text(size: 9pt, fill: luma(110))
      grid(
        columns: (auto, 1fr, auto),
        align: horizon,
        column-gutter: 6pt,
        // Relative path "../assets/badge.svg" is also supported
        if show-badge { image("/plugins/my-template/assets/badge.svg", height: 12pt) } else { none },
        doc.at("name", default: ""),
        counter(page).display(),
      )
      line(length: 100%, stroke: 0.5pt + accent)
    },
  )
  set text(font: (lm-roman-10, cjk-song), size: 10.5pt)
  show math.equation: set text(font: "Latin Modern Math")

  for (idx, prob) in doc.at("problems", default: ()).enumerate() {
    if idx > 0 { pagebreak(weak: true) }
    // Lets desktop preview and CLI locate the starting page of each problem
    [#metadata((label: prob.at("label", default: ""))) <xcpc-problem>]
    block(below: 8pt)[
      #text(size: 15pt, weight: "bold", fill: accent)[
        #prob.at("label", default: ""). #prob.at("title", default: "")
      ]
    ]
    prob.at("body", default: [])
  }
}
```

> Assets inside the plugin can be addressed either via the virtual mount `"/plugins/<plugin_id>/assets/..."` or relative to the `.typ` file (`"../assets/..."`). Prefer relative paths so archived copies inside frozen `snapshot/` directories work without rewriting.

---

## 3. Field Reference

This section documents `manifest.toml` fields, the `#let schema` option contract, and the `doc` dictionary passed to `#let render(doc)`.

### 3.1 `manifest.toml` Fields & Package Limits

| Field | Type | Required | Description |
| :--- | :--- | :---: | :--- |
| `id` | `string` | Yes | Unique plugin ID: 1–64 chars, starts with lowercase ASCII letter or digit, contains only `a-z`, `0-9`, `-`, `_`. |
| `name` | `string` | Yes | Display name (non-empty). |
| `version` | `string` | Yes | Semantic version string (e.g. `"0.1.0"`, non-empty). |
| `description` | `string` | No | Short description. |
| `capabilities` | `string[]` | Yes | Must include `"template"`. Pure template plugins omit `entry` and `permissions`. |
| `font_dirs` | `string[]` | No | Relative directories inside the plugin (e.g. `["fonts"]`) scanned on demand for `.ttf` / `.otf` / `.ttc` fonts whenever a template from this plugin is compiled, cached by `(plugin_id, version, mtime)`. |
| `[[templates]]` | `table[]` | Yes | At least one template entry is required. |
| `templates[].id` | `string` | Yes | Template ID (unique within the plugin; follows the same character rules as plugin `id`). Referenced as `plugin:<plugin_id>/<template_id>`. |
| `templates[].entry` | `string` | Yes | Relative path ending with `.typ` (no `..` or symlinks). |
| `templates[].kind` | `string` | No | `"statement"` (default), `"editorial"`, or `"trd"`. Keep consistent with `schema.kind`. |
| `templates[].name` | `string` | No | Template display name. |
| `templates[].description` | `string` | No | Template description. |

**Size & security limits**:

- Single font file (`.ttf` / `.otf` / `.ttc`): **<= 25 MiB**
- Total unpacked plugin directory size: **<= 64 MiB**
- No symlinks anywhere in the plugin directory or `font_dirs`; no path traversal (`..`, absolute paths, or backslashes `\`)

### 3.2 `#let schema` Declarative Options Contract

Exporting `#let schema = (...)` lets the desktop publishing inspector render typed controls automatically and persist user overrides under `[template-options.<tpl>]` in `workspace.toml`, `contest.toml`, or `trd.toml`.

#### Top-Level Keys

| Key | Type | Description |
| :--- | :--- | :--- |
| `kind` | `str` | `"statement"` (default), `"editorial"`, or `"trd"`. |
| `name` | `str` or `(zh: ..., en: ...)` | Template display name. |
| `description` | `str` or `(zh: ..., en: ...)` | Template summary. |
| `groups` | `array` | Section groups: `((id: "...", label: ...),)`. |
| `fields` | `array` | Option field definitions (properties below). |

#### Field Properties

| Property | Type | Description |
| :--- | :--- | :--- |
| `key` | `str` | Required. Option key exposed in `doc.options.<key>` or `prob.options.<key>`. |
| `label` | `str` or bilingual dict | Control label (falls back to `key` if omitted). |
| `description` | `str` or bilingual dict | Helper text. |
| `type` | `str` | One of the 9 supported field types below (defaults to `"string"`). |
| `scope` | `str` | `"book"` (default, document-wide) or `"problem"` (per-problem override). |
| `group` | `str` | Matching `groups[].id`. |
| `default` | typed value | Default value. |
| `choices` | `array` | For `enum`: `((value: "auto", label: (zh: "自动", en: "Auto")),)` or plain strings `("a", "b")`. |
| `presets` | `str[]` | Quick preset suggestions. |
| `min` / `max` / `step` | `number` | Numeric bounds and step for `number` fields. |
| `placeholder` | `str` or bilingual dict | Input placeholder text. |
| `when` | `dict` | Conditional visibility map (e.g. `when: (show-badge: true)`); field is shown when all specified keys match. |

#### All 9 Field `type` Values

| `type` | Typst Value Type | Fallback Default | Typical Usage |
| :--- | :--- | :--- | :--- |
| `"string"` | `str` | `""` | Single-line text (running-head subtitle, organizer name) |
| `"bool"` | `bool` | `false` | Toggles (cover page, blank pages, header badge) |
| `"enum"` | `str` | `""` | Fixed choices (paired with `choices`) |
| `"lines"` | `array<str>` | `()` | Multi-line text (cover notes, instructions) |
| `"number"` | `int` or `float` | `0.0` | Numeric input (column count, hash interval; supports `min`/`max`/`step`) |
| `"length"` | `str` | `""` | Typst length string (e.g. `"10.5pt"`, `"20mm"`) |
| `"color"` | `str` | `""` | Hex color string (e.g. `"#0B6989"`) |
| `"font"` | `str` | `""` | Font family selector |
| `"image"` | `str` | `""` | Image asset path selector |

### 3.3 `#let render(doc)` Dictionary Contract

Every template module **must** export `#let render(doc) = { ... }`. The exact `doc` dictionary fields passed by the engine are:

#### Statement & Editorial Mode (`kind = "statement"` / `"editorial"`)

| Top-Level Key | Type | Description |
| :--- | :--- | :--- |
| `name` | `str` | Contest name (empty string `""` in single-problem mode). |
| `location` | `str` or `none` | Contest location. |
| `date` | `str` or `none` | Contest date. |
| `author` | `str` or `none` | Contest author or committee. |
| `language` | `str` | `"chinese"` or `"english"`. |
| `book` | `str` | `"statements"` or `"editorial"`. |
| `single` | `bool` | `true` for standalone single-problem preview/export. |
| `pdf-title` | `str` or `none` | Recommended PDF metadata title. |
| `pdf-author` | `str` or `none` | Recommended PDF metadata author. |
| `options` | `dict` | Merged book-level options (workspace defaults + contest overrides + compatibility flags such as `cover`, `blank-pages`, `show-metadata`). |
| `problems` | `array<dict>` | Ordered problem entries (fields below). |

Each entry in `doc.problems`:

| Key | Type | Description |
| :--- | :--- | :--- |
| `id` | `str` | Problem directory slug ID. |
| `label` | `str` or `none` | Contest problem label (e.g. `"A"`; `none` in single-problem editorial mode). |
| `title` | `str` | Problem title (with contest overrides applied). |
| `author` | `str` or `none` | Problem author. |
| `difficulty` | `int` or `none` | Problem difficulty, `1` very easy … `5` very hard. |
| `tags` | `array<str>` | Problem tags. |
| `sources` | `array<dict>` | External sources: `((platform: ..., id: ..., url: ...),)`. |
| `input` / `output` | `str` or `none` | File I/O names (`none` for standard I/O). |
| `time-limit` / `memory-limit` | `str` or `none` | Localized time and memory limits (e.g. `"2 seconds"`, `"256 megabytes"`). |
| `samples` | `array<(str, str)>` | Sample `(input, output)` pairs. |
| `options` | `dict` | Per-problem template options (`problem.toml` options and `show-metadata`). |
| `meta` | `array<str>` | Summary badges for editorial headers (author, tags, external sources; excludes difficulty). |
| `body` | `content` | Converted Typst body content produced from Markdown + math. |

#### Team Reference Document (TRD) Mode (`kind = "trd"`)

| Top-Level Key | Type | Description |
| :--- | :--- | :--- |
| `name` | `str` | TRD title (or snippet title in single-snippet preview). |
| `author` | `str` or `none` | Team or author name. |
| `date` | `str` or `none` | Date string. |
| `language` | `str` | `"chinese"` or `"english"`. |
| `single` | `bool` | `true` for single Algorithm Snippet preview. |
| `pdf-title` / `pdf-author` | `str` or `none` | Recommended PDF metadata title and author. |
| `verify-cmd` | `str` | Contest-hall hash verification one-liner for cover pages. |
| `options` | `dict` | Merged book-level options (including `hash-interval` and `strip-comments`). |
| `snippet-titles` | `dict<str, str>` | Map of `slug -> title` for resolving dependency display titles. |
| `chapters` | `array<dict>` | Ordered chapters: `((title: str, items: array<dict>),)`. |

Each entry in `chapter.items`:

| Key | Type | Description |
| :--- | :--- | :--- |
| `slug` | `str` | Algorithm Snippet directory slug. |
| `title` | `str` | Snippet title. |
| `tags` | `array<str>` | Snippet tags. |
| `time-complexity` / `space-complexity` | `str` or `none` | Complexity annotations. |
| `description` | `str` or `none` | Short description. |
| `deps` | `array<str>` | Dependent snippet slugs. |
| `has-code` | `bool` | Whether source code is present. |
| `code-lang` | `str` | Code language identifier (currently `"cpp"`). |
| `code` | `str` | Preprocessed printable source code (after `strip-comments` if enabled). |
| `hash-blocks` | `array<dict>` | Cumulative hash blocks: `((line: int, hash: str, is-final: bool),)`. |
| `total-hash` | `str` | Final cumulative hash of the printed code. |
| `notes` | `content` or `none` | Converted Typst content from `notes.md`. |

---

## 4. Live References, Eject & Freeze Snapshots

Enabled plugin templates are referenced via `plugin:<plugin_id>/<template_id>`:

### 4.1 Workspace, Contest, TRD & CLI Configuration

- **`workspace.toml`** (workspace defaults):

```toml
template = "plugin:my-template/sample"
editorial-template = "plugin:my-template/my-editorial"

[template-options."plugin:my-template/sample"]
accent = "#0B6989"
show-badge = true
```

- **`contests/<id>/contest.toml`** (per-contest statement or editorial override):

```toml
template = "plugin:my-template/sample"
editorial-template = "plugin:my-template/my-editorial"
```

- **`trds/<id>/trd.toml`** (TRD template):

```toml
template = "plugin:my-template/my-trd"
```

- **CLI override**:

```bash
xcpc -w /path/to/workspace build contest regional-2026 --template plugin:my-template/sample
xcpc -w /path/to/workspace build contest regional-2026 --editorial --template plugin:my-template/my-editorial
```

### 4.2 Ejecting a Plugin Template (`xcpc template eject`)

Copy a plugin template into the workspace's `templates/` directory for local customization. Single-file plugins write `templates/<target>.typ`, while multi-file plugins copy the full bundle into `templates/<target>/` and generate a wrapper entry file `templates/<target>.typ` that imports `<target>/<entry>`:

```bash
xcpc -w /path/to/workspace template eject plugin:my-template/sample custom-sample
```

### 4.3 Self-Contained Freeze Snapshots

When a contest or TRD is frozen, Rust Core archives the plugin template bundle (including companion assets and fonts) into the snapshot directory:

- Contest statements: `contests/<id>/snapshot/template/` and `contests/<id>/snapshot/template.toml`
- Contest editorials: `contests/<id>/snapshot/editorial-template/` and `contests/<id>/snapshot/editorial-template.toml`
- TRD: `trds/<id>/snapshot/template/` and `trds/<id>/snapshot/template.toml`

Frozen contests and TRDs therefore remain 100% reproducible offline even if the original template plugin is later updated, disabled, or uninstalled.

---

## 5. Local Development, Verification & Common Errors

Before packaging a template plugin for distribution, validate, link, and build it against a real workspace, and use the error table below to diagnose compilation or limit failures.

### 5.1 Check, Link, Build & Pack

```bash
# 1. Validate manifest, size limits, font_dirs, and compile-check every .typ exports #let render(doc)
xcpc plugin check ./my-template

# 2. Register a dev symlink (no trust prompt for pure template plugins)
xcpc plugin link ./my-template

# 3. Build against a real workspace
xcpc -w /path/to/workspace build problem a-plus-b --template plugin:my-template/sample

# 4. Pack into a distributable .zip (bundles templates, assets, and font_dirs; skips dotfiles/build artifacts)
xcpc plugin pack ./my-template
```

### 5.2 Common Errors

| Error / Symptom | Cause & Resolution |
| :--- | :--- |
| `TEMPLATE_COMPILE_ERROR`: `must export #let render(doc) = ...` | The entry `.typ` file does not export a callable `render` function, or has a Typst syntax/import error. |
| `templates[].entry must end with '.typ'` | Every `[[templates]]` entry must be a relative path ending with `.typ`. |
| `font file ... exceeds 25 MiB limit` | A single `.ttf` / `.otf` / `.ttc` file exceeds 25 MiB; subset the font or split multi-weight collections. |
| `unpacked size ... exceeds 64 MiB limit` | Total unpacked plugin directory size exceeds 64 MiB; trim large images or unused fonts. |
| `symlink not permitted` / `AccessDenied` | Symlinks exist inside the plugin directory or `font_dirs`, or the template attempts to read outside `/plugins/<id>/`. |
| Bundled fonts not applied | Verify `font_dirs = ["fonts"]` is declared in `manifest.toml` and font files use `.ttf`, `.otf`, or `.ttc` extensions. |
