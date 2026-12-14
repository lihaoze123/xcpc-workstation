---
title: Plugin Development Guide
---

# Plugin Development Guide

For help with plugin development, [install the official Skill](../cli-mcp/skills.md) with `npx skills add lihaoze123/xcpc-workstation --skill xcpc-plugin-creator` in your project directory.

This page is the **workflow and CLI hub** for developing XCPC Workstation plugins with `@xcpc-workstation/plugin-sdk` and `xcpc plugin`. Jump directly to the per-type guide for complete examples and API reference tables:

| Topic Guide | Scope |
| :--- | :--- |
| [Tool Plugins](./tool-plugins.md) | Headless form tools, pure-Web `<WebView>` tools, `[[tools.inputs]]`, `ToolOutputBlock`, the `window.xcpc` bridge, and `--xcpc-*` theme variables. |
| [Typesetting Template Plugins](./template-plugins.md) | `template` capability, `[[templates]]` (statement / editorial / Team Reference Document (TRD)), bundled `font_dirs`, and `#let render(doc)` / `#let schema`. |
| [Training Packs](./training-packs.md) | Zero-JS declarative `training_pack` capability, `[[skill_trees]]` (`preset` / `overlay`), `[[problem_sheets]]`, and `[[achievement_packs]]`. |
| [OJ Sources & Extensions](./oj-and-extensions.md) | `oj_source` hooks and credential injection, `info_source` feeds and scoreboards, `knowledge_pack` offline wikis, `commands` / `importer` / `exporter` extension points, `host.workspace.*`, `host.render`, `host.archive`, and `host.crypto`. |
| [Security Boundaries & Trust Gate](./security.md) | `pending_trust` permission model, QuickJS sandbox limits, three-layer WebView isolation, and path-escape checks. |

> **Authoritative API contracts** (TypeScript definitions and JSON Schema in the repository are the single source of truth):
> - QuickJS host global `host` and plugin export contracts: [`packages/plugin-sdk/host.d.ts`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/host.d.ts)
> - WebView bridge `window.xcpc` and `getXcpc()`: [`packages/plugin-sdk/ui.d.ts`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/ui.d.ts)
> - Single-file Vite bundler plugin `xcpcPlugin(options?)`: [`packages/plugin-sdk/vite.d.ts`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/vite.d.ts)
> - `manifest.toml` JSON Schema: [`packages/plugin-sdk/manifest.schema.json`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/manifest.schema.json)

---

## 1. Installing `@xcpc-workstation/plugin-sdk`

`@xcpc-workstation/plugin-sdk` (current version `v0.5.0`) is published on npm and can be installed directly as a dev dependency:

```bash
npm install -D @xcpc-workstation/plugin-sdk
```

When scaffolding a project with `xcpc plugin init <dir> --vite`, this dependency is added to `package.json` automatically.

`@xcpc-workstation/plugin-sdk` provides four subpath exports:

| Subpath | Purpose |
| :--- | :--- |
| `@xcpc-workstation/plugin-sdk/host` | QuickJS sandbox `host` global types and capability module contracts (`OjSourcePlugin`, `ToolPlugin`, `CommandPlugin`, `ImporterPlugin`, `ExporterPlugin`, etc.). |
| `@xcpc-workstation/plugin-sdk/ui` | Typed `window.xcpc` bridge interface (`XcpcBridge`) and the `getXcpc()` helper. |
| `@xcpc-workstation/plugin-sdk/vite` | Zero-config `xcpcPlugin(options?)` Vite plugin: bundles the WebView UI into a self-contained single-file IIFE `dist/ui.html`, compiles `src/index.ts` to `dist/index.js` with compile-time guardrails against forbidden QuickJS APIs, and copies `manifest.toml`. |
| `@xcpc-workstation/plugin-sdk/manifest.schema.json` | JSON Schema for `manifest.toml` autocompletion and static validation in editors (such as Taplo or YAML Language Server). |

---

## 2. Scaffolding (`xcpc plugin init`)

`xcpc plugin init` covers all seven plugin modes across a **zero-build (no Node.js)** track and a **Vite + TypeScript** track (`--kind` accepts `tool`, `oj`, `template`, `training-pack`, `info-source`, and `knowledge-pack`; `tool` covers both headless form tools and pure-Web `<WebView>` tools):

```bash
# 1. Zero-build tool plugin (default --kind tool; generates manifest.toml + index.js + ui.html;
#    remove ui_entry and ui.html to build a headless form tool)
xcpc plugin init ./my-tool

# 2. Vite + TypeScript tool plugin (pre-configured with @xcpc-workstation/plugin-sdk/vite)
xcpc plugin init ./my-tool --kind tool --vite
cd ./my-tool && npm install && npm run build

# 3. OJ source plugin (zero-build: manifest.toml + index.js; add --vite for TypeScript)
xcpc plugin init ./my-oj --kind oj
xcpc plugin init ./my-oj-ts --kind oj --vite

# 4. Typesetting template plugin (declarative, zero JS; generates manifest.toml + templates/sample.typ + assets/badge.svg)
xcpc plugin init ./my-template --kind template

# 5. Training pack plugin (declarative, zero JS; generates manifest.toml + trees/starter.toml + achievements/starter.toml)
xcpc plugin init ./my-training-pack --kind training-pack

# 6. Info source plugin (generates declarative nav pack manifest.toml + nav/starter.toml; extensible with [[declarative_feeds]], QuickJS [[info_feeds]], or [[board_sources]])
xcpc plugin init ./my-info-source --kind info-source

# 7. Knowledge pack plugin (declarative, zero JS; generates manifest.toml + pack/pack.toml + pack/LICENSE + pack/docs/index.md)
xcpc plugin init ./my-knowledge-pack --kind knowledge-pack
```

> Keep `# yaml-language-server: $schema=./node_modules/@xcpc-workstation/plugin-sdk/manifest.schema.json` on the first line of `manifest.toml` (or configure Taplo) to enable editor autocompletion and static checks.

---

## 3. Local Development, Per-Plugin Hot Reload & Testing

The desktop app includes **per-plugin ID file watching**: editing or rebuilding a plugin reloads only that plugin without resetting other open tool views.

### Zero-Build Plugins

Link the source directory directly; saving `manifest.toml`, `index.js`, `ui.html`, `.typ`, or `.toml` takes effect immediately:

```bash
xcpc plugin link ./my-tool
```

### Vite Plugins

Run an initial build, link the `dist/` output directory, and start watch mode:

```bash
npm run build
xcpc plugin link ./dist
npm run dev   # equivalent to vite build --watch; updates dist/ on save and triggers desktop hot reload
```

### Approving Sensitive Permissions (`xcpc plugin trust`)

If a plugin declares `domains`, `credentials`, `workspace_read = true`, or `workspace_write = true`, it enters `pending_trust` after linking or installation and must be trusted once (declarative `template`, `training_pack`, `knowledge_pack`, and declarative-only `info_source` plugins using `[[nav_packs]]`/`[[declarative_feeds]]` require neither `index.js` nor a trust prompt; see [Security Boundaries & Trust Gate](./security.md)):

```bash
xcpc plugin trust my-tool
```

### Headless Quick Testing (`xcpc plugin test`)

Invoke plugin exports directly inside the QuickJS sandbox without installing the plugin or launching the desktop app:

```bash
# Tool plugins default to invoking runTool with arguments [toolId, inputs]
xcpc plugin test ./dist runTool --args '["hello", {"text":"XCPC"}]'

# OJ source plugins default to invoking verify
xcpc plugin test ./my-oj verify --args '{"handle":"tourist"}'

# Pass -w to expose a workspace when testing workspace_read / workspace_write hooks
xcpc -w ./my-workspace plugin test ./my-ext runCommand --args '["stats", {}]'
```

### Removing a Development Link

Unlink the plugin when finished (this does not delete your local source directory):

```bash
xcpc plugin unlink my-tool
```

---

## 4. Validation & Packaging (`check` / `pack`)

Before distribution, run `xcpc plugin check` and `xcpc plugin pack` to verify integrity and security rules:

```bash
# Validate manifest.toml, path sandbox, QuickJS export contracts, ui_entry, templates,
# and training packs (supports --json).
# Note: For Vite projects, check the built dist/ directory rather than the source root.
xcpc plugin check ./dist

# Validate and package into a clean distribution .zip (outputs <id>-<version>.zip in the parent
# directory by default to avoid triggering hot reload) and print its SHA-256 checksum
xcpc plugin pack ./dist

# Or specify an explicit output path
xcpc plugin pack ./dist -o ./release/my-tool-0.1.0.zip
```

---

## 5. Publishing to `xcpc-plugins`

1. Run `xcpc plugin pack ./dist` and record the generated `.zip` archive and the SHA-256 checksum printed to the terminal;
2. Upload the `.zip` archive to a GitHub Release (or any static host served over HTTPS);
3. Users can install it directly from the local archive or via `xcpc plugin install <path-or-id>`;
4. To list your plugin in the default official index, open a pull request to [lihaoze123/xcpc-plugins](https://github.com/lihaoze123/xcpc-plugins) adding your plugin's metadata, HTTPS `download_url`, and `sha256` to `registry.toml`. Repository CI automatically fetches the archive, verifies its SHA-256 checksum and security rules, and updates `index.json` upon merge. Index entries of info-source plugins carry `provides` (`nav` / `feed` / `board`, copied from what `xcpc plugin check --json` derives from the manifest, never written by hand), so each Info segment's Get More dialog lists only the plugins that fill it.
