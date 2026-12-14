# `@xcpc-workstation/plugin-sdk`

TypeScript SDK (QuickJS host contracts + pure-Web `<WebView>` bridge) and zero-config Vite single-file HTML build plugin for [XCPC Workstation](https://github.com/lihaoze123/xcpc-workstation) plugins.

For optional AI assistance, run `npx skills add lihaoze123/xcpc-workstation --skill xcpc-plugin-creator` from your project root. Install the SDK separately as described below.

## Installation

```bash
npm install -D @xcpc-workstation/plugin-sdk
```

If you scaffold a project with `xcpc plugin init <dir> --vite`, this dependency is added to `package.json` automatically.

## Subpath Exports

| Subpath | Purpose |
| :--- | :--- |
| `@xcpc-workstation/plugin-sdk/host` | QuickJS sandbox `host` global types (`http`, `credentials`, `html`, `kv`, unified `workspace` read/write, `render.{svgToPng,svgToRgba,renderTypst,renderMath}`, `archive.{listZip,readZip,createZip}`, `crypto.sha256`, `highlight`), plugin module contracts (`OjSourcePlugin`, `OjAccountSync`, `OjSubmission`, `OjProblemDetail`, `DifficultySpec`, `RatingSpec`, `OjMetaSpec`, `ToolPlugin`, `CommandPlugin`, `ImporterPlugin`, `ExporterPlugin`, `InfoSourcePlugin` including `fetchInfoFeed`, `fetchInfoNav`, `fetchBoardIndex`, `fetchBoardContest`, `InfoFeedItemInput`, `InfoFeedFetchContext`, `InfoFeedFetchResult`, `InfoNavColumnLabels`, `InfoNavCategoryInput`, `InfoNavEntryInput`, `InfoNavFetchResult`, `BoardIndexContext`, `BoardContestContext`, `BoardIndexEntry`, `BoardIndexResult`, `BoardContestMeta`, `BoardTeam`, `BoardRun`, `BoardContestData`), declarative `training_pack` schema types (`SkillTreeDef`, `ProblemSheetDef`, `ProblemSheetSpec`, `AchievementDef`, `MasteryLevel`, `AchievementMetric`), and declarative `knowledge_pack` types (`KnowledgePackSpec`, `KnowledgePackMeta`, `KnowledgePackTaslAttribution`, `KnowledgePackLayoutFlavor`). |
| `@xcpc-workstation/plugin-sdk/ui` | Typed `window.xcpc` WebView capability bridge (`XcpcBridge`, including `workspace` read/write, `render.{renderTypst,renderMath}`, `files.{saveBinary,pickFiles}`) and `getXcpc()` helper. |
| `@xcpc-workstation/plugin-sdk/vite` | Zero-config `xcpcPlugin(options?)` Vite plugin: bundles WebView UI into a single self-contained IIFE `dist/ui.html`, compiles `src/index.ts` to `dist/index.js` with QuickJS sandbox guardrails, and copies `manifest.toml`. |
| `@xcpc-workstation/plugin-sdk/manifest.schema.json` | JSON Schema for `manifest.toml` editor validation and completion (including `oj_source` declarative `[difficulty]`, `[rating]`, `[oj]`, `template` plugins, `training_pack` plugins, `info_source` plugins, `knowledge_pack` plugins, `[[templates]]`, `[[skill_trees]]`, `[[problem_sheets]]`, `[[achievement_packs]]`, `[[nav_packs]]`, `[[declarative_feeds]]`, `[[info_feeds]]`, `[[board_sources]]`, `[[knowledge_packs]]`, `nav_dynamic`, `font_dirs`, and `permissions.workspace_write`). |

## Breaking Changes (Unreleased)

- **Self-rated difficulty replaces cross-platform priorities (Phase 11E)**: `[difficulty]` tiers no longer take a `priority` (old manifests that still declare it keep loading; the field is ignored). Native difficulty is shown as a reference only.
- **Workspace problem `difficulty` is now `1 | 2 | 3 | 4 | 5`**: `WorkspaceProblemSummary` / `WorkspaceProblemDetail` / `CreateProblemInput` / `UpdateProblemPatch` drop `rating` and the string `difficulty` in favour of a 1–5 level (`null` in `updateProblem` clears it). `ProblemDraft` no longer carries `rating`, and template data and export metadata expose `difficulty` instead of `rating`.
- **Achievement rules**: `min_rating` becomes `min_difficulty` (1–5) and the `max_solved_rating` metric is removed.

## What's New in `v0.5.0`

- **Pure declarative `knowledge_pack` capability (`[[knowledge_packs]]`)**: Package offline algorithm knowledge bases as a pack directory with read-only `pack.toml` (including CC BY-SA 4.0 TASL attribution) or a `.kpack.tar.zst` archive (up to 64 MiB per pack). Pure declarative `knowledge_pack` plugins require zero JavaScript and are exempt from the `pending_trust` prompt. Scaffold with `xcpc plugin init <dir> --kind knowledge-pack`.
- **Info Hub & Standings (`info_source`)**: Full support for declarative `[[nav_packs]]` and `[[declarative_feeds]]`, dynamic `[[info_feeds]]` (`fetchInfoFeed`), `nav_dynamic` (`fetchInfoNav`), and standings `[[board_sources]]` (`fetchBoardIndex` / `fetchBoardContest`); `fetchBoardIndex` entries may carry a two-level browse path `group` (e.g. `["ICPC", "ICPC 2026 (51st)"]`) and a `short_title`, which the host uses as-is (no title keyword inference). The host derives which Info segments a plugin fills (`provides`: `nav` / `feed` / `board`) from these declarations; `xcpc plugin check --json` reports it and repository index builders copy it into `index.json`, so the desktop's Get More dialog lists the plugin only in the matching segments.

## Breaking Changes in `v0.4.0`

- **Removed `OjSourcePlugin.normalizeRating`**: Cross-platform difficulty conversion is replaced by declarative native scales in `manifest.toml` (`[difficulty]`, optional `[rating]`, and optional `[oj]`) shown by the host as a reference. `oj_source` plugins now report native `raw_rating` values in `OjSubmission` and `OjProblemDetail` without converting ratings.
- **Aligned `OjSourcePlugin` & OJ payload types with Core**: `OjSubmission`, `OjProblemDetail`, `OjAccountSync`, `OjContest`, `ParsedProblemUrl`, `syncSubmissions(ctx, cursor?)`, `fetchContests(ctx)`, `buildContestProblemUrl(contestUrl, label)`, and `fetchProblem(ctx, id)` match the Rust QuickJS runtime contract in `xcpc-plugin`.

## Minimal Vite Configuration

```ts
import { defineConfig } from "vite";
import { xcpcPlugin } from "@xcpc-workstation/plugin-sdk/vite";

export default defineConfig({
  plugins: [xcpcPlugin()],
});
```

## WebView Host Environment

When running a pure-Web `<WebView>` tool (`ui_entry = "ui.html"`), the desktop host automatically injects:

- **Theme tokens & fonts**: `--xcpc-*` CSS custom properties (`data-theme="light|dark"`), plus bundled `Inter` and `JetBrains Mono` `@font-face` declarations via `data:` URIs (for Canvas2D/SVG rendering, trigger a redraw on `document.fonts.ready`).
- **Low-specificity base CSS**: `:where(...)` rules for thin 6px scrollbars, light/dark-aware `<select>` arrows, and button font inheritance / `white-space: nowrap`, keeping Linux WebKitGTK and Windows WebView2 consistent while remaining effortless to override.
- **Cross-platform capabilities & lifecycle**: `xcpc.clipboard.writeImage` writes both native bitmap (`CF_DIB` on Windows) and `PNG`; idle `<WebView>` instances are unmounted ~15s after leaving the Tools view to reclaim memory, so persist user state with `xcpc.storage`.

## Full Documentation

See the complete plugin authoring guide (architecture, sandbox boundaries, CLI workflow, and runnable examples):

- In-repo: [`docs/plugin-development.md`](../../docs/plugin-development.md)
- GitHub: <https://github.com/lihaoze123/xcpc-workstation/blob/main/docs/plugin-development.md>
