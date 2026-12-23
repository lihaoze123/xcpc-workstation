---
title: Plugin Ecosystem Overview
---

# Plugin Ecosystem Overview

XCPC Workstation uses a **hybrid sandbox plugin architecture**: core logic runs inside an embedded QuickJS sandbox in the Rust Core (shared by the desktop app, CLI, and MCP), while tools requiring rich interactive interfaces run inside a three-layer isolated pure-Web `<WebView>` sandbox in the desktop app.

![XCPC Workstation Settings → Extensions: unified management for OJ, info sources, knowledge packs, layouts, and tools](../assets/images/extensions.png)

---

## Seven Plugin Modes

Whether authored as zero-build plain files or built with Vite, the host recognizes a single self-contained plugin directory layout (`manifest.toml` + optional `index.js` / `ui.html` / `templates/*.typ` / `trees/*.toml` / `achievements/*.toml` / `nav/*.toml` / `feeds/*.toml` / `pack/pack.toml` or `.kpack.tar.zst`). Based on declared capabilities, plugins fall into seven primary modes:

| Mode | Key Declarations | Runtime Environment | Use Cases & Developer Guides |
| :--- | :--- | :--- | :--- |
| **OJ Source Plugin** (`oj_source`) | `capabilities = ["oj_source"]` + `[permissions].domains` | Core QuickJS sandbox | Sync OJ accounts, submissions, rating history, and contest schedules. Built-in to the main repo: `codeforces`, `atcoder`. See [OJ Sources & Extensions](./oj-and-extensions.md). |
| **Headless Form Tool** (Headless `tool`) | `capabilities = ["tool"]` + `[[tools]]` (no `ui_entry`) | Core QuickJS sandbox | Input forms are automatically rendered by the desktop `HeadlessToolRunner` and can also be invoked via CLI (`xcpc tool`). Official examples: `complexity-mem`, `string-lab`. See [Tool Plugins](./tool-plugins.md). |
| **Pure-Web Custom UI Tool** (`<WebView>` `tool`) | `capabilities = ["tool"]` + `ui_entry = "ui.html"` | Isolated desktop `<WebView>` (optionally backed by `index.js`) | Interactive canvases (Canvas2D, SVG) or high-frequency UI tools bridging host capabilities and theme tokens via `window.xcpc`. Official examples: `graph-editor`, `math-bitwise`. See [Tool Plugins](./tool-plugins.md). |
| **Typesetting Template Plugin** (`template`) | `capabilities = ["template"]` + `[[templates]]` (optional `font_dirs`) | Read-only virtual mount `/plugins/<id>/...` | Distribute statement, editorial (`kind = "editorial"`), or Team Reference Document (TRD) Typst templates and bundled fonts with `plugin:<id>/<tpl>` live references, one-click eject to workspace, and offline frozen snapshots. See [Typesetting Template Plugins](./template-plugins.md). |
| **Training Pack Plugin** (`training_pack`) | `capabilities = ["training_pack"]` + `[[skill_trees]]` / `[[problem_sheets]]` / `[[achievement_packs]]` | Core declarative validation & evaluation (zero JS, no trust gate) | Distribute custom algorithm skill tree presets (`preset`), additive overlays (`overlay`), curated problem sheets, and declarative milestone achievement packs. See [Training Packs](./training-packs.md). |
| **Info Source Plugin** (`info_source`) | `capabilities = ["info_source"]` + `[[nav_packs]]` / `[[declarative_feeds]]` / `[[info_feeds]]` / `[[board_sources]]` / `nav_dynamic` | Core declarative parsing (zero JS, no trust gate) or Core QuickJS sandbox | Provide curated resource directory packs, pure declarative feed descriptors, dynamic QuickJS feeds (`fetchInfoFeed` / `fetchInfoNav`), or contest standings indices and custom board adapters (`fetchBoardIndex` / `fetchBoardContest`) for the Info Hub. See [OJ Sources & Extensions](./oj-and-extensions.md#info-source). |
| **Knowledge Pack Plugin** (`knowledge_pack`) | `capabilities = ["knowledge_pack"]` + `[[knowledge_packs]]` | Core declarative indexing (zero JS, no trust gate) | Distribute offline algorithm wiki directories or `.kpack.tar.zst` archives for **Info → Wiki** (up to 64 MiB per pack, with CC BY-SA 4.0 TASL attribution). See [OJ Sources & Extensions](./oj-and-extensions.md#knowledge-pack). |

In addition to these seven primary modes, `manifest.toml` supports `commands` (Command Palette entries), `importer` (custom importers), `exporter` (custom exporters), and `credentials` (OS-managed credentials). See [`manifest.schema.json`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/manifest.schema.json) and [`host.d.ts`](https://github.com/lihaoze123/xcpc-workstation/blob/main/packages/plugin-sdk/host.d.ts) in the repository for the complete schema.

---

## Built-in Plugins & Official Plugin Repository

To keep the main repository build free of Node.js dependencies, XCPC Workstation maintains a clear boundary between built-in plugins and external tools:

- **Built-in plugins**: Bundles two core `oj_source` plugins (`codeforces` and `atcoder`) for out-of-the-box sync in **Training**, plus `xcpc-official` (`info_source`) for Official Announcements and Release Notes. To customize a built-in plugin locally, run `xcpc plugin export <id>` to export it to `<dataDir>/plugins/<id>/` as a local override (uninstalling the override restores the built-in version).
- **Official plugin repository (`xcpc-plugins`)**: Official offline tools are maintained in a separate repository at [lihaoze123/xcpc-plugins](https://github.com/lihaoze123/xcpc-plugins). Both the desktop app and CLI subscribe to its index URL by default:
  ```text
  https://github.com/lihaoze123/xcpc-plugins/releases/download/official-latest/index.json
  ```
  To use a mirror, enable and configure **Official Plugin Repository Mirror** under **Settings → Extensions → Repositories** (automatically falls back between the mirror and GitHub origin while preserving SHA-256 verification), or override the default URL via `XCPC_OFFICIAL_PLUGIN_REPO` / `XCPC_OFFICIAL_PLUGIN_REPO_MIRROR`.

Core tool plugins available in the official repository:

| Plugin ID | Mode | Summary |
| :--- | :--- | :--- |
| `graph-editor` | `<WebView>` tool | Graph and geometry canvas with 60 fps Canvas2D interaction, coordinate preservation when editing edge lists, and publication-grade image export. |
| `math-bitwise` | `<WebView>` tool | Number theory and bitwise workbench with instant bit toggling, modular arithmetic, and base conversion. |
| `codesnap` | `<WebView>` tool | High-DPI code screenshot tool with multiple color themes, gradient or transparent backgrounds, and one-click PNG copy. |
| `profile-card` | `<WebView>` tool | Competitive-programmer profile card generator with rank-colored Codeforces / AtCoder share cards. |
| `complexity-mem` | Headless form tool | Fast time-complexity and static array memory footprint estimator. |
| `string-lab` | Headless form tool | String algorithm inspector (prefix function, Z-function, hashing, SAM/SA, and related utilities). |

---

## Installing & Managing Plugins

### Desktop Management

- **Extension management (`Settings → Extensions`)**: **Settings → Extensions** manages every plugin in one place: browse the extensions in your subscribed repositories, install, update, uninstall, enable or disable them, review trust permissions, restore built-in versions, fill in plugin credentials, and manage repository sources. Filter by **Tools / Info Sources / Knowledge / OJ / Layouts / Other** at the top; a plugin that declares several capabilities appears under each matching type, with inline tags listing all of them. Installing a plugin that declares sensitive permissions opens a permission confirmation dialog and completes directly upon approval.
- **Get in place (the Get More dialog & Competitor Recommended Pack)**: Browse and install the right kind of extension where you need it, without leaving the page: the Info Directory, Feed and Boards segments and the source manager (listing only info-source plugins that provide directories, feeds or boards, matching the segment), the Wiki and its library manager (knowledge packs), **Add OJ…** in **Settings → Accounts** (OJ plugins), **Settings → Statement Layout** and the missing-layout notices (layouts), and the Tools space (tools). The top of the dialog also offers the **Competitor Recommended Pack** to install popular OJ sync plugins, open scoreboard sources, the OI-wiki pack, and Graph Editor together with a single combined trust confirmation dialog. The current page refreshes once installed; already-installed disabled plugins can be enabled directly. **Manage Extensions** at its bottom opens **Settings → Extensions**.
- **Tools space (default `Ctrl+6`, shifts to `Ctrl+5` when Authoring is hidden)**: Only runs installed tools. The sidebar lists them, and **Get Tools** at its bottom opens the Get More dialog listing only tools; with no tools installed the space shows an empty state offering the same **Get Tools** action. Pure-Web tools render full-height with their own toolbar and canvas without stacking a redundant host header bar.
- **OJ accounts & sync (`Settings → Accounts`)**: Open **Settings → Accounts** to manage OJ handles, built-in web sign-in, manual cookies (tucked in each row's `⋯` menu), and sync toggles, or click **Add OJ…** at the bottom to open the Get More dialog listing only OJ plugins.

### CLI Management (`xcpc plugin`)

`xcpc plugin` shares the exact same plugin manager and `<dataDir>/plugins/` directory as the desktop app:

```bash
# List installed built-in and external plugins
xcpc plugin list

# List subscribed repositories and browse installable catalogs (optional keyword filter)
xcpc plugin repo list
xcpc plugin repo catalog
xcpc plugin repo catalog graph

# Install by ID from a subscribed repository, or from a local directory / .zip archive
xcpc plugin install graph-editor
xcpc plugin install ./my-tool-0.1.0.zip
xcpc plugin install ./my-tool-dir

# Enable, disable, or uninstall a plugin
xcpc plugin enable graph-editor
xcpc plugin disable graph-editor
xcpc plugin uninstall graph-editor

# Add or remove a custom HTTPS plugin repository
xcpc plugin repo add https://example.org/xcpc-plugins/index.json --name "Team Plugins"
xcpc plugin repo remove https://example.org/xcpc-plugins/index.json
```

> If an external plugin declares network domains, credentials, or read-only workspace access, it enters the `pending_trust` state upon installation and cannot run until explicitly approved via the desktop confirmation dialog or `xcpc plugin trust <id>`. See [Security Boundaries & Trust Gate](./security.md).

---

## Running Headless Tools via CLI (`xcpc tool`)

Any enabled `tool` plugin that exposes headless logic can be invoked directly from the terminal with `xcpc tool`, with `--json` output for scripting or agent orchestration:

```bash
# List all enabled tools and their input schemas
xcpc tool list

# Run a tool with --input key=value (numbers and booleans are parsed as JSON)
xcpc tool run complexity-mem:estimate --input n=200000 --input log=true

# Or pass a full JSON object via --input-json (merged with --input, where --input takes precedence)
xcpc tool run my-calc:powmod --input-json '{"a":2,"b":10,"m":998244353}' --json
```

---

## Further Reading

- [Security Boundaries & Trust Gate](./security.md): Details on `pending_trust`, the QuickJS sandbox, three-layer WebView isolation, and path-escape protection.
- [Plugin Development Guide](./development.md): SDK installation, `xcpc plugin init` scaffolding, per-plugin hot reload, validation, packaging, and publishing workflow.
- [Tool Plugins](./tool-plugins.md): End-to-end headless form tools and pure-Web `<WebView>` tools, input/output schemas, `window.xcpc` bridge methods, and `--xcpc-*` theme variables.
- [Typesetting Template Plugins](./template-plugins.md): Distributing custom statement, editorial, and Team Reference Document (TRD) Typst templates and font bundles.
- [Training Packs](./training-packs.md): Authoring zero-JS declarative skill tree presets, additive overlays, and milestone achievement packs.
- [OJ Sources & Extensions](./oj-and-extensions.md): Integrating custom OJ platforms, Command Palette actions, importers/exporters, and workspace read/write utilities.
