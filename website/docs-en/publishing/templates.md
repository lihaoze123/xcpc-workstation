# Templates & Theme Customization

All publishing templates in XCPC Workstation are plain, directly editable `.typ` files inside your workspace, contest, or TRD directory, optionally paired with a same-stem companion directory (`<stem>.typ` entry file plus `<stem>/`, such as `templates/<name>/`, `contests/<id>/template/`, or `trds/<id>/template/`). Built-in templates act only as preset seeds copied into `templates/<name>.typ` when initializing a workspace or running `xcpc template add`; there are no hidden, unmodifiable privileged templates at runtime.

Multi-file template bundles keep helper modules and static assets inside `templates/<name>/`, `contests/<id>/template/`, or `trds/<id>/template/`, imported from the entry file via relative `#import "<stem>/..."` paths. Forking a workspace template or detaching a contest template copies the companion directory and rewrites `<source>/` import prefixes automatically. `templates/preamble` is reserved and cannot be used as a template bundle name, and symlinks or Windows reparse points inside a companion directory fail with `Error::PathEscape`.

## Comparison of the Three Built-in Statement Templates

| Template ID | Style & Positioning | Key Layout Characteristics | Typical Template Options (`#let schema`) |
| :--- | :--- | :--- | :--- |
| **`olymp-classic`** | XCPC / ICPC Classic (Default) | Closely aligned with `lihaoze123/polygon-chinese-template` (`olymp.sty` + `ctexart` 12pt): A4 portrait, left-aligned problem header and two-column limits table, ruled header and `Page X of Y` footer, two-column sample tables (repeating header on page breaks), cover page and problem list page, clean A4 editorial booklet. | `cover`, `logo`, `show-metadata`, `blank-pages`, `body-size`, `margin-x`, `margin-y`, `cjk-body-font`, `cjk-heading-font`; per-problem `show-metadata`, `sample-layout` (two-column / wide). |
| **`cnoi-classic`** | CCF CSP-J/S & NOI Official Style | 2.4cm margins, official cover with source-file table / compiler-options table / notices, `【Section】` headings, Chinese dotted emphasis, line-numbered blue-bordered sample boxes, three-line constraint tables, `第 N 页 共 M 页` footer. | `cover`, `logo`, `compile-opts`, `show-submit-table`, `show-compile-table`, `notices`, `sample-border-color`, `sample-line-numbers`, `dotted-emphasis`, `blank-pages`; per-problem `prob-type`, `source-file`. |
| **`minimal`** | Minimal Blank Starter | ~90 lines of concise source preserving only the minimal page setup, fonts, and problem loop—ideal for building a custom university or organization layout from scratch. | `body-size`, `margin`, `show-cover`. |

!!! note "Template Resolution Precedence & Independent Editorial Templates"
    - **Statement builds**:
      1. **Contest-specific template**: `contests/<id>/template.typ` and its optional companion directory `contests/<id>/template/` (when present and no CLI `--template` override is passed, takes immediate precedence under the `local` namespace).
      2. **Configured template**: Resolves `contest.toml`'s `template` → `workspace.toml`'s `template` → default `"olymp-classic"`.
    - **Independent editorial template (`editorial-template`)**: When compiling editorials (`--editorial`), the engine checks `contest.toml`'s `editorial-template`, falling back to `workspace.toml`'s `editorial-template`. Whenever an `editorial-template` is configured, it takes precedence over `contests/<id>/template.typ` and the contest's statement `template` (for example, pairing `olymp-classic` statements with a plugin-provided editorial slide template). If neither is set, editorial builds inherit the contest's effective statement template.
    - **Target resolution**: Template identifiers prefixed with `plugin:<plugin-id>/<template-id>` are loaded from enabled `template` plugins (mounted at `/plugins/<plugin-id>/<entry>`); all other names resolve to workspace files at `templates/<name>.typ` and optional companion directory `templates/<name>/`. If the target file is missing or the plugin is disabled, compilation fails explicitly rather than silently falling back to an embedded copy.

    To bundle a template together with custom fonts and static assets for distribution, see [Template Plugins](../plugins/template-plugins.md).

## Declarative `#let schema` & Single-Entry Contract

A template file only needs to export `#let render(doc)` to take full control over cover pages, headers, footers, columns, and section layout. An optional `#let schema` dictionary declares configurable options for the desktop **Properties → Layout** panel, CLI, and MCP:

```typst
#let schema = (
  name: (zh: "我的校赛模板", en: "My Contest Template"),
  description: "Custom contest layout based on olymp-classic",
  groups: (
    (id: "cover", label: (zh: "封面设置", en: "Cover")),
  ),
  fields: (
    (
      key: "cover",
      label: (zh: "显示封面", en: "Show Cover"),
      type: "enum",
      scope: "book",           // book (whole booklet) or problem (per-problem)
      group: "cover",
      default: "auto",
      choices: (
        (value: "auto", label: "Auto"),
        (value: "on", label: "On"),
        (value: "off", label: "Off"),
      ),
    ),
    (
      key: "logo",
      label: "Cover Logo",
      type: "image",
      scope: "book",
      group: "cover",
      default: "",
      when: (cover: "on"),     // Simple equality visibility condition
    ),
  ),
)
```

`schema` supports 9 field types: `bool`, `enum`, `string`, `lines`, `number`, `length`, `color`, `font`, and `image`. User-facing labels accept either a plain string or a bilingual `(zh: "...", en: "...")` dictionary.

### Three-Level Parameter Scopes & Namespace Isolation

Template options are stored **namespaced by template ID** (contest-specific `contests/<id>/template.typ` uses the `local` namespace), so switching templates never erases previously configured options:

1. **Workspace defaults**: `[template-options.<template>]` in `workspace.toml`
2. **Contest overrides**: `[template-options.<template>]` in `contest.toml` (`scope: "book"`)
3. **Per-problem options**: `[template-options.<template>]` in `problem.toml`, and `[problem.options.<template>]` under `[[problem]]` in `contest.toml` (`scope: "problem"`)

## `#let render(doc)` Data Structure Reference

Before invoking a template, the engine imports `/xcpc/defaults.typ` (which provides default implementations of `section`, `samples`, `subsection`, and `runin` that templates may override by exporting same-named functions) and `templates/preamble.typ`, then calls `#let render(doc)` with the structured `doc` dictionary.

### Statements & Editorials (`kind: "statement"` / `"editorial"`)

| Top-level Field | Typst Type | Description |
| :--- | :--- | :--- |
| `name` | `str` | Contest name or document title. |
| `location` / `date` / `author` | `str \| none` | Venue, date, and author metadata. |
| `language` | `str` | `"chinese"` or `"english"`. |
| `book` | `str` | `"statements"` (statement booklet) or `"editorial"` (editorial booklet). |
| `single` | `bool` | `true` for single-problem preview/export; `false` for a contest or merged booklet. |
| `pdf-title` / `pdf-author` | `str \| none` | Pre-formatted PDF metadata title and author. |
| `options` | `dictionary` | Merged book-scoped template options (`workspace.toml` + `contest.toml`). |
| `problems` | `array` | Ordered array of problem dictionaries, each structured as below. |

Fields on each item in `doc.problems`:

| Field | Typst Type | Description |
| :--- | :--- | :--- |
| `id` | `str` | Problem directory slug ID. |
| `label` | `str \| none` | Contest problem letter (e.g. `"A"`); defaults to `"A"` in single-problem statement mode and is `none` only in single-problem editorial mode. |
| `title` | `str` | Effective problem title (after contest overrides). |
| `author` | `str \| none` | Problem author. |
| `difficulty` | `int \| none` | Problem difficulty, `1` very easy … `5` very hard. |
| `tags` | `array<str>` | List of algorithm tags. |
| `sources` | `array<dictionary>` | External OJ sources, each `(platform: str, id: str, url: str \| none)`. |
| `input` / `output` | `str \| none` | Input/output file names (`none` means standard I/O). |
| `time-limit` / `memory-limit` | `str \| none` | Localized limit text (e.g. `"1 second"`, `"256 megabytes"`). |
| `samples` | `array<(str, str)>` | Array of `(input, output)` sample pairs. |
| `options` | `dictionary` | Merged problem-scoped template options (`problem.toml` + `contest.toml` overrides). |
| `meta` | `array<str>` | Pre-built summary lines (author, tags, external sources; excludes difficulty) for editorial metadata bars. |
| `body` | `content` | Converted Typst body of the statement or editorial. |

### Team Reference Document (`kind: "trd"`)

| Top-level Field | Typst Type | Description |
| :--- | :--- | :--- |
| `name` | `str` | Handbook title. |
| `author` / `date` | `str \| none` | Team/author name and date text. |
| `language` | `str` | `"chinese"` or `"english"`. |
| `single` | `bool` | `true` for single-snippet preview; `false` for a full TRD handbook. |
| `pdf-title` / `pdf-author` | `str \| none` | PDF metadata title and author. |
| `verify-cmd` | `str` | On-site shell command snippet for verifying printed code hashes. |
| `options` | `dictionary` | Merged handbook-level template options (`[template-options.<tpl>]`). |
| `snippet-titles` | `dictionary` | `slug -> title` map for rendering dependency cross-references. |
| `chapters` | `array` | Ordered array of chapters, each `(title: str, items: array)`. |

Fields on each snippet in `chapter.items`: `slug` (`str`), `title` (`str`), `tags` (`array<str>`), `time-complexity` (`str | none`), `space-complexity` (`str | none`), `description` (`str | none`), `deps` (`array<str>`), `has-code` (`bool`), `code-lang` (`str`, `"cpp"`), `code` (`str`, preprocessed source after optional comment stripping), `hash-blocks` (`array<(line: int, hash: str, is-final: bool)>`), `total-hash` (`str`), and `notes` (`content | none`).

### Minimal Custom Template Skeleton

Save the following ~25-line template as `templates/my-simple.typ` to use it immediately in your workspace:

```typst
#import "/xcpc/fonts.typ": cjk-hei, cjk-song
#let with-cjk(latin, cjk) = ((name: latin, covers: "latin-in-cjk"), cjk)

#let render(doc) = {
  let editorial = doc.at("book", default: "statements") == "editorial"
  set document(title: if doc.pdf-title != none { doc.pdf-title } else { doc.name })
  set page(paper: "a4", margin: 2cm, numbering: "1 / 1")
  set text(
    font: with-cjk("Latin Modern Roman 12", cjk-song),
    size: 11pt,
    lang: if doc.language == "english" { "en" } else { "zh" },
  )
  show strong: set text(font: with-cjk("Latin Modern Roman 12", cjk-hei))
  show math.equation: set text(font: "Latin Modern Math")

  for (idx, p) in doc.problems.enumerate() {
    if idx > 0 { pagebreak(weak: true) }
    let lbl = if doc.single { none } else { p.label }
    let heading = if lbl == none { p.title } else { [#lbl. #p.title] }
    if editorial { [#metadata((label: lbl, title: p.title)) <xcpc-tutorial>] }
    else { [#metadata((label: lbl, title: p.title)) <xcpc-problem>] }
    block(sticky: true, below: 0.6em, text(size: 16pt, weight: "bold", heading))
    p.body
  }
}
```

## `templates/preamble.typ` & Offline Built-in Typst Packages

### Shared Custom Macros (`templates/preamble.typ`)

Create `templates/preamble.typ` in your workspace (a reserved filename that is not listed as a standalone contest template). Its definitions are injected automatically into scope before compiling any template or statement—ideal for workspace-wide math macros, color constants, or shared package imports:

```typst
// templates/preamble.typ
#import "@preview/cetz:0.5.3"
#let mod(m) = $space (op("mod") m)$
```

The desktop app watches `templates/preamble.typ` and hot-reloads previews on save. When finalizing a contest, `preamble.typ` is also copied into `snapshot/`.

### Offline Built-in Packages & Typst Universe

The engine embeds offline mirrors of 8 frequently used `@preview` drawing, annotation, and presentation packages for zero-latency compilation in air-gapped contest venues or intranets:

- `@preview/cetz:0.5.3` (vector drawing)
- `@preview/oxifmt:1.0.0` (string formatting, dependency of `cetz`)
- `@preview/pinit:0.2.2` (relative-position annotations)
- `@preview/mannot:0.4.0` (math formula highlighting and annotations)
- `@preview/tiptoe:0.4.0` (arrow tips)
- `@preview/touying:0.8.0` (slide decks, commonly used by plugin editorial templates)
- `@preview/uniwarn:0.1.1` (diagnostic warnings, dependency of `touying`)
- `@preview/meander:0.4.4` (text wrapping around figures, dependency of `touying`)

Other `@preview` packages are resolved via standard Typst paths (`TYPST_PACKAGE_PATH`, `TYPST_PACKAGE_CACHE_PATH`) and downloaded on demand when online. Set `XCPC_OFFLINE=1` to disable all network package downloads.

## Managing Templates with `xcpc template`

```bash
# List workspace templates and installable built-in presets
xcpc template list

# Inspect parsed #let schema fields and defaults for a template
xcpc template schema olymp-classic

# Copy a built-in preset into templates/<name>.typ
xcpc template add cnoi-classic
xcpc template add minimal my-school

# Fork an existing workspace template (including its companion directory) and rewrite relative import prefixes
xcpc template fork olymp-classic icpc-regional-2026

# Eject a plugin template into the workspace (multi-file plugins write templates/<target>/ plus wrapper templates/<target>.typ)
xcpc template eject <plugin-id>/<template-id> [target-name]
```

## App Appearance Theme Customization (`theme.toml`)

Publishing templates control **PDF layout**, whereas desktop UI color presets, corner radius, and editor typography use `<dataDir>/theme.toml` as the global baseline with optional Git-tracked workspace overrides in `<workspace>/.xcpc/theme.toml`.

In the desktop app under **Settings → Appearance**, you can switch between **9 built-in light/dark color presets** with one click. Switching a preset atomically updates the top-level `preset` field in `<dataDir>/theme.toml` while preserving existing `[editor]`, `[radius]`, manual `[colors.*]` overrides, and comments. Click **Customize Colors…** below the preset grid to open and fine-tune the file directly; changes apply automatically on save without restarting:

```toml
# <dataDir>/theme.toml (all fields are optional)
preset = "default"

[colors.light]
primary = "#0B6989"
background = "#FAFAFA"
card = "#FFFFFF"
sidebar = "#E4E4E7"

[colors.dark]
primary = "#0E7FA6"
background = "#09090B"
card = "#111113"
sidebar = "#141417"

[editor]
font_family = "JetBrains Mono"
font_size = 14
line_height = 22

[radius]
base = 8
```

- `preset`: Built-in color preset ID (omitted or unrecognized values fall back to `"default"`). Valid IDs: `default` (Default), `sage-green` (Sage Green), `baby-blue` (Baby Blue), `lavender-mist` (Lavender Mist), `mint-breeze` (Mint Breeze), `rose-blush` (Rose Blush), `sage-meadow` (Sage Meadow), `indigo-dusk` (Indigo Dusk), and `amber-glow` (Amber Glow).
- `[colors.light]` / `[colors.dark]`: Layered on top of the active `preset`, allowing manual overrides for 22 semantic color tokens (hex values), including `background`, `foreground`, `card`, `muted`, `border`, `primary`, `accent`, `secondary`, `sidebar`, `ring`, `destructive`, and more.
- `[editor]`: Configures `font_family`, `font_size` (11–22), and `line_height` (16–36).
- `[radius]`: `base` sets the global base corner radius (0–20).
