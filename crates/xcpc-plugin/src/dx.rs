use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use xcpc_storage::write_atomic_ensuring_parent;

use crate::archive::{sha256_hex, validate_plugin_package_limits};
use crate::credentials::{CredentialStore, MemoryCredentialStore};
use crate::error::{PluginError, Result};
use crate::http::{HttpClient, MockHttpClient};
use crate::kv::KvStore;
use crate::manifest::{InfoProvides, PluginCapability, PluginManifest};
use crate::pack_loaders::load_training_pack_from_dir;
use crate::runtime::{HostContext, PluginLogEntry, PluginRuntime, SandboxLimits};
use crate::safe_fs::read_plugin_file_safe;
use crate::workspace::WorkspaceReader;

pub const OFFICIAL_PLUGIN_SDK_PACKAGE: &str = "@xcpc-workstation/plugin-sdk";
pub const OFFICIAL_PLUGIN_SDK_VERSION: &str = "^0.5.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScaffoldKind {
    Oj,
    Tool,
    Template,
    TrainingPack,
    InfoSource,
    KnowledgePack,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginTestReport {
    pub plugin_id: String,
    pub action: String,
    pub duration_ms: u64,
    pub result: serde_json::Value,
    pub logs: Vec<PluginLogEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginCheckIssue {
    pub severity: String,
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginCheckReport {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default)]
    pub exports: Vec<String>,
    #[serde(default)]
    pub has_ui: bool,
    /// Info segments the plugin fills (see [`PluginManifest::provides`]); index builders copy it
    /// into `index.json`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provides: Vec<InfoProvides>,
    #[serde(default)]
    pub issues: Vec<PluginCheckIssue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginPackReport {
    pub plugin_id: String,
    pub version: String,
    pub output_path: PathBuf,
    pub sha256: String,
    pub size_bytes: u64,
    pub files: Vec<String>,
}

// --- DX Helpers ---

/// Scaffolds a new plain-JS plugin directory (or pure declarative Typst template bundle when
/// `kind == ScaffoldKind::Template`, pure declarative training pack when
/// `kind == ScaffoldKind::TrainingPack`, or pure declarative knowledge pack when
/// `kind == ScaffoldKind::KnowledgePack`).
pub fn init_plugin_scaffold(dir: &Path, kind: ScaffoldKind) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let id = derive_scaffold_id(dir);
    let display_name = title_case_id(&id);

    if kind == ScaffoldKind::Template {
        return init_template_plugin_scaffold(dir, &id, &display_name);
    }
    if kind == ScaffoldKind::TrainingPack {
        return init_training_pack_scaffold(dir, &id, &display_name);
    }
    if kind == ScaffoldKind::InfoSource {
        return init_info_source_scaffold(dir, &id, &display_name);
    }
    if kind == ScaffoldKind::KnowledgePack {
        return init_knowledge_pack_scaffold(dir, &id, &display_name);
    }

    let (manifest, index_js, ui_html) = match kind {
        ScaffoldKind::Template
        | ScaffoldKind::TrainingPack
        | ScaffoldKind::InfoSource
        | ScaffoldKind::KnowledgePack => {
            unreachable!()
        }
        ScaffoldKind::Oj => (
            format!(
                r#"id = "{id}"
name = "{display_name}"
version = "0.1.0"
description = "Custom OJ data source plugin."
entry = "index.js"
capabilities = ["oj_source"]

[permissions]
domains = ["example.com"]
workspace_read = false
"#
            ),
            r#"function verify(ctx) {
  return { ok: true, handle: ctx.handle };
}

function syncSummary(ctx) {
  return {
    handle: ctx.handle,
    solved_count: 0,
    submission_count: 0,
    solved_problem_keys: [],
  };
}

function parseProblemUrl(_url) {
  return null;
}

module.exports = { verify, syncSummary, parseProblemUrl };
"#
            .to_string(),
            None,
        ),
        ScaffoldKind::Tool => (
            format!(
                r#"id = "{id}"
name = "{display_name}"
version = "0.1.0"
description = "本地离线工具插件"
entry = "index.js"
ui_entry = "ui.html"
capabilities = ["tool"]

[permissions]
domains = []
workspace_read = false

[[tools]]
id = "hello"
name = "Hello Tool"
description = "Example tool action."

[[tools.inputs]]
name = "text"
label = "Input Text"
kind = "string"
required = true
"#
            ),
            r#"function runTool(toolId, inputs) {
  if (toolId === "hello") {
    const text = String((inputs && inputs.text) || "");
    return {
      blocks: [
        { type: "text", content: "Hello, " + text + "!" },
      ],
    };
  }
  throw new Error("Unknown tool: " + toolId);
}

module.exports = { runTool };
"#
            .to_string(),
            Some(format!(
                r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{display_name}</title>
  <style>
    :root {{
      color-scheme: light dark;
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
    }}
    body {{
      margin: 0;
      padding: 16px;
      background: var(--xcpc-bg, transparent);
      color: var(--xcpc-fg, inherit);
    }}
    .card {{
      border: 1px solid var(--xcpc-border, rgba(128, 128, 128, 0.25));
      border-radius: 10px;
      padding: 14px;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }}
    input {{
      padding: 8px 10px;
      border-radius: 8px;
      border: 1px solid var(--xcpc-border, rgba(128, 128, 128, 0.35));
      background: var(--xcpc-card, transparent);
      color: inherit;
      font: inherit;
    }}
    pre {{
      margin: 0;
      padding: 10px;
      border-radius: 8px;
      background: var(--xcpc-card, rgba(128, 128, 128, 0.1));
      white-space: pre-wrap;
    }}
  </style>
</head>
<body>
  <div class="card">
    <strong>{display_name}</strong>
    <input id="text-input" type="text" placeholder="Type something..." />
    <pre id="output">Loading...</pre>
  </div>
  <script>
    (async function () {{
      const input = document.getElementById("text-input");
      const output = document.getElementById("output");
      const xcpc = window.xcpc;

      async function update(text) {{
        if (!xcpc) {{
          output.textContent = "Hello, " + (text || "world") + "!";
          return;
        }}
        try {{
          const res = await xcpc.runTool("hello", {{ text }});
          const first = res && res.blocks && res.blocks[0];
          output.textContent = first && first.content ? first.content : JSON.stringify(res, null, 2);
        }} catch (err) {{
          output.textContent = "Error: " + (err && err.message ? err.message : String(err));
        }}
      }}

      const saved = xcpc ? await xcpc.storage.get("name") : null;
      input.value = typeof saved === "string" ? saved : "XCPC";
      await update(input.value);

      input.addEventListener("input", () => {{
        const next = input.value;
        if (xcpc) xcpc.storage.set("name", next);
        update(next);
      }});
    }})();
  </script>
</body>
</html>
"#
            )),
        ),
    };

    write_atomic_ensuring_parent(&dir.join("manifest.toml"), manifest.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("index.js"), index_js.as_bytes())?;
    if let Some(html) = ui_html {
        write_atomic_ensuring_parent(&dir.join("ui.html"), html.as_bytes())?;
    }
    Ok(())
}

fn init_template_plugin_scaffold(dir: &Path, id: &str, display_name: &str) -> Result<()> {
    std::fs::create_dir_all(dir.join("templates"))?;
    std::fs::create_dir_all(dir.join("assets"))?;
    std::fs::create_dir_all(dir.join("fonts"))?;

    let manifest = format!(
        r#"id = "{id}"
name = "{display_name}"
version = "0.1.0"
description = "Declarative Typst template pack for XCPC Workstation."
capabilities = ["template"]
# Optional: uncomment after placing .ttf / .otf / .ttc files in fonts/
# font_dirs = ["fonts"]

[[templates]]
id = "sample"
entry = "templates/sample.typ"
kind = "statement"
name = "{display_name}"
description = "Starter statement template with declarative schema and bundled assets."
"#
    );

    let sample_typ = format!(
        r##"// Declarative Typst template plugin for XCPC Workstation.
#import "/xcpc/defaults.typ": section, samples, subsection, runin
#import "/xcpc/fonts.typ": cjk-song, lm-roman-10

#let schema = (
  kind: "statement",
  name: (zh: "{display_name}", en: "{display_name}"),
  description: (
    zh: "示例排版模板插件，支持声明式参数与配套资源",
    en: "Starter template plugin with declarative options and bundled assets",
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
  ),
)

#let render(doc) = {{
  let opts = doc.at("options", default: (:))
  let accent-hex = opts.at("accent", default: "#0B6989")
  let accent = if type(accent-hex) == str and accent-hex.starts-with("#") {{
    rgb(accent-hex)
  }} else {{
    rgb("#0B6989")
  }}
  let show-badge = opts.at("show-badge", default: true)

  set document(
    title: doc.at("pdf-title", default: doc.at("name", default: "")),
    author: if doc.at("pdf-author", default: none) != none {{ doc.pdf-author }} else {{ () }},
  )
  set page(
    paper: "a4",
    margin: (x: 20mm, y: 20mm),
    header: context {{
      set text(size: 9pt, fill: luma(110))
      grid(
        columns: (auto, 1fr, auto),
        align: horizon,
        column-gutter: 6pt,
        if show-badge {{ image("../assets/badge.svg", height: 12pt) }} else {{ none }},
        doc.at("name", default: ""),
        counter(page).display(),
      )
      line(length: 100%, stroke: 0.5pt + accent)
    }},
  )
  set text(font: (lm-roman-10, cjk-song), size: 10.5pt)
  show math.equation: set text(font: "Latin Modern Math")

  for (idx, prob) in doc.at("problems", default: ()).enumerate() {{
    if idx > 0 {{ pagebreak(weak: true) }}
    [#metadata((label: prob.at("label", default: ""))) <xcpc-problem>]
    block(below: 8pt)[
      #text(size: 15pt, weight: "bold", fill: accent)[
        #prob.at("label", default: ""). #prob.at("title", default: "")
      ]
    ]
    prob.at("body", default: [])
  }}
}}
"##
    );

    let badge_svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <rect x="2" y="2" width="20" height="20" rx="5" fill="#0B6989"/>
  <path d="M7 16L12 7L17 16H7Z" fill="#FFFFFF"/>
</svg>
"##;

    write_atomic_ensuring_parent(&dir.join("manifest.toml"), manifest.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("templates/sample.typ"), sample_typ.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("assets/badge.svg"), badge_svg.as_bytes())?;
    Ok(())
}

fn init_training_pack_scaffold(dir: &Path, id: &str, display_name: &str) -> Result<()> {
    std::fs::create_dir_all(dir.join("trees"))?;
    std::fs::create_dir_all(dir.join("achievements"))?;

    let manifest = format!(
        r#"id = "{id}"
name = "{display_name}"
version = "0.1.0"
description = "Declarative training progression pack (skill tree & achievements) for XCPC Workstation."
capabilities = ["training_pack"]

[[skill_trees]]
id = "starter"
name = {{ zh = "{display_name} 技能树", en = "{display_name} Skill Tree" }}
mode = "preset"
entry = "trees/starter.toml"

[[achievement_packs]]
id = "starter-milestones"
name = {{ zh = "{display_name} 成就", en = "{display_name} Milestones" }}
entry = "achievements/starter.toml"
"#
    );

    let starter_tree = format!(
        r#"# Declarative skill tree preset for XCPC Workstation.
# Reference in workspace training/progression.toml as:
#   preset = "plugin:{id}/starter"

[[domains]]
id = "fundamentals"
name = {{ zh = "基础与思维", en = "Fundamentals" }}
order = 0

[[domains]]
id = "ds"
name = {{ zh = "数据结构", en = "Data Structures" }}
order = 1

[[nodes]]
id = "greedy"
domain = "fundamentals"
name = {{ zh = "贪心", en = "Greedy" }}
col = 0
prereqs = []
tags = ["greedy", "贪心"]

[[nodes]]
id = "bsearch"
domain = "fundamentals"
name = {{ zh = "二分", en = "Binary Search" }}
col = 1
prereqs = ["greedy"]
tags = ["binary-search", "二分"]

[[nodes]]
id = "segtree"
domain = "ds"
name = {{ zh = "线段树", en = "Segment Tree" }}
col = 1
prereqs = []
tags = ["segment-tree", "segtree", "线段树"]
"#
    );

    let starter_achievements = r#"# Declarative achievement pack for XCPC Workstation.
# Evaluated deterministically by Rust Core without any JavaScript execution.

[[achievements]]
id = "starter-ac-sprint"
title = { zh = "阶段突破", en = "Starter Sprint" }
description = { zh = "通过 ≥ 1600 难度题目达到目标数量", en = "Solve problems rated ≥ 1600" }
icon = "trophy"
kind = "tiered"
tiers = [5, 15, 30, 60]
unit = { zh = "题", en = "problems" }

[achievements.rule]
metric = "ac_count"
min_rating = 1600
"#;

    let readme = format!(
        r#"# {display_name}

Pure declarative `training_pack` plugin for XCPC Workstation (no `index.js`, no trust prompt).

## Verify & Pack

```bash
xcpc plugin check .
xcpc plugin pack .
xcpc plugin link .
```

## Activate Preset in a Workspace

Add the following to `<workspace>/training/progression.toml`:

```toml
preset = "plugin:{id}/starter"
```
"#
    );

    write_atomic_ensuring_parent(&dir.join("manifest.toml"), manifest.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("trees/starter.toml"), starter_tree.as_bytes())?;
    write_atomic_ensuring_parent(
        &dir.join("achievements/starter.toml"),
        starter_achievements.as_bytes(),
    )?;
    write_atomic_ensuring_parent(&dir.join("README.md"), readme.as_bytes())?;
    Ok(())
}

fn init_info_source_scaffold(dir: &Path, id: &str, display_name: &str) -> Result<()> {
    std::fs::create_dir_all(dir.join("nav"))?;

    let manifest = format!(
        r#"id = "{id}"
name = "{display_name}"
version = "0.1.0"
description = "Declarative info source plugin (nav packs and/or declarative feeds)."
capabilities = ["info_source"]

[[nav_packs]]
id = "starter"
name = {{ zh = "{display_name} 导航", en = "{display_name} Directory" }}
entry = "nav/starter.toml"
"#
    );

    let starter_nav = format!(
        r#"schema_version = 1
name = {{ zh = "{display_name} 导航", en = "{display_name} Directory" }}

[[categories]]
id = "oj"
name = {{ zh = "评测平台", en = "Online Judges" }}
order = 10

[[entries]]
id = "codeforces"
category = "oj"
title = "Codeforces"
url = "https://codeforces.com"
description = {{ zh = "高频算法竞赛与题库平台", en = "Competitive programming contests and problemset" }}
tags = ["contest", "rating"]
"#
    );

    let readme = format!(
        r#"# {display_name}

Declarative `info_source` plugin for XCPC Workstation (zero JavaScript, no trust prompt required).

## Quick Check & Local Link

```bash
xcpc plugin check .
xcpc plugin link .
```

## Extending

- Add curated link collections in `[[nav_packs]]` (`.toml` or `.json`, `schema_version = 1`).
- Add Tier-2 declarative feed extractors in `[[declarative_feeds]]` (`.toml` or `.json`, `schema_version = 1`, `https://` URL, `mode = "html" | "json"`).
- For dynamic API aggregation, add `entry = "index.js"`, `[permissions].domains`, and `[[info_feeds]]` (exporting `fetchInfoFeed`) or `nav_dynamic = true` (exporting `fetchInfoNav`).
"#
    );

    write_atomic_ensuring_parent(&dir.join("manifest.toml"), manifest.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("nav/starter.toml"), starter_nav.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("README.md"), readme.as_bytes())?;
    Ok(())
}

/// Runs an exported action directly against a local plugin directory without installing it.
pub fn test_plugin_dir(
    dir: &Path,
    action: &str,
    args_json: &str,
    http_client: Arc<dyn HttpClient>,
    credentials: Arc<dyn CredentialStore>,
    workspace: Option<Arc<dyn WorkspaceReader>>,
) -> Result<PluginTestReport> {
    test_plugin_dir_with_writer(
        dir,
        action,
        args_json,
        http_client,
        credentials,
        workspace,
        None,
    )
}

/// Runs an exported action directly against a local plugin directory with optional workspace read & write bridges.
pub fn test_plugin_dir_with_writer(
    dir: &Path,
    action: &str,
    args_json: &str,
    http_client: Arc<dyn HttpClient>,
    credentials: Arc<dyn CredentialStore>,
    workspace: Option<Arc<dyn WorkspaceReader>>,
    workspace_writer: Option<Arc<dyn crate::workspace::WorkspaceWriter>>,
) -> Result<PluginTestReport> {
    let manifest = PluginManifest::from_file(&dir.join("manifest.toml"))?;
    let source = read_plugin_file_safe(dir, &manifest.entry, "entry")?;
    if let Some(ref ui) = manifest.ui_entry {
        let _ = read_plugin_file_safe(dir, ui, "ui_entry")?;
    }

    let parsed_args: serde_json::Value = if args_json.trim().is_empty() {
        serde_json::Value::Array(Vec::new())
    } else {
        serde_json::from_str(args_json)?
    };
    let args = match parsed_args {
        serde_json::Value::Array(arr) => arr,
        other => vec![other],
    };

    let host_ctx = HostContext {
        manifest: manifest.clone(),
        http_client,
        credentials,
        kv: Arc::new(KvStore::in_memory()),
        workspace,
        workspace_writer,
        limits: SandboxLimits::default(),
    };

    let start = Instant::now();
    let call = PluginRuntime::call_function(&source, action, &args, &host_ctx)?;
    let duration_ms = start.elapsed().as_millis() as u64;

    Ok(PluginTestReport {
        plugin_id: manifest.id,
        action: action.to_string(),
        duration_ms,
        result: call.value,
        logs: call.logs,
    })
}

fn derive_scaffold_id(dir: &Path) -> String {
    let folder_name = dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("my-plugin")
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>();
    if folder_name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    {
        folder_name
    } else {
        format!("p-{folder_name}")
    }
}

fn title_case_id(id: &str) -> String {
    let words: Vec<String> = id
        .split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect();
    if words.is_empty() {
        "My Plugin".to_string()
    } else {
        words.join(" ")
    }
}

fn init_knowledge_pack_scaffold(dir: &Path, id: &str, display_name: &str) -> Result<()> {
    std::fs::create_dir_all(dir.join("pack").join("docs"))?;

    let manifest = format!(
        r#"id = "{id}"
name = "{display_name}"
version = "0.1.0"
description = "Declarative offline algorithm knowledge pack for XCPC Workstation."
capabilities = ["knowledge_pack"]

[[knowledge_packs]]
id = "{id}"
name = {{ zh = "{display_name}", en = "{display_name}" }}
path = "pack"
license = "CC-BY-SA-4.0"
upstream_repo = "https://example.com/{id}"
"#
    );

    let pack_toml = format!(
        r#"pack_id = "{id}"
name = {{ zh = "{display_name}", en = "{display_name}" }}
version = "0.1.0"
license = "CC-BY-SA-4.0"
upstream_repo = "https://example.com/{id}"
layout_flavor = "flat_dir"
docs_dir = "docs"

[attribution]
title = "{display_name}"
author = "Contributors"
source = "https://example.com/{id}"
license_url = "https://creativecommons.org/licenses/by-sa/4.0/"
"#
    );

    let license_txt = format!(
        r#"{display_name}

This work is licensed under the Creative Commons Attribution-ShareAlike 4.0
International License (CC BY-SA 4.0).

To view a copy of this license, visit:
https://creativecommons.org/licenses/by-sa/4.0/
"#
    );

    let index_md = format!(
        r#"---
title: {display_name}
tags:
  - algorithm
  - notes
---

# {display_name}

Welcome to this offline algorithm knowledge pack.

## Getting Started

Place your Markdown articles under `pack/docs/` and update `pack/pack.toml` with
accurate upstream repository and TASL attribution metadata.

## Sample Complexity Note

Binary search runs in $O(\log n)$ time on a sorted sequence.

```cpp
int lower_bound_idx(const vector<int>& a, int target) {{
    int l = 0, r = (int)a.size();
    while (l < r) {{
        int mid = l + (r - l) / 2;
        if (a[mid] < target) l = mid + 1;
        else r = mid;
    }}
    return l;
}}
```
"#
    );

    write_atomic_ensuring_parent(&dir.join("manifest.toml"), manifest.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("pack").join("pack.toml"), pack_toml.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("pack").join("LICENSE"), license_txt.as_bytes())?;
    write_atomic_ensuring_parent(
        &dir.join("pack").join("docs").join("index.md"),
        index_md.as_bytes(),
    )?;
    Ok(())
}

/// Scaffolds a Vite + TypeScript WebView plugin project using `@xcpc-workstation/plugin-sdk`.
pub fn init_plugin_scaffold_vite(dir: &Path, kind: ScaffoldKind) -> Result<()> {
    if matches!(
        kind,
        ScaffoldKind::Template | ScaffoldKind::TrainingPack | ScaffoldKind::KnowledgePack
    ) {
        return init_plugin_scaffold(dir, kind);
    }
    std::fs::create_dir_all(dir.join("src"))?;
    let id = derive_scaffold_id(dir);
    let display_name = title_case_id(&id);

    let package_json = format!(
        r#"{{
  "name": "xcpc-plugin-{id}",
  "version": "0.1.0",
  "private": true,
  "type": "module",
  "scripts": {{
    "dev": "vite build --watch",
    "build": "vite build",
    "typecheck": "tsc --noEmit"
  }},
  "devDependencies": {{
    "{OFFICIAL_PLUGIN_SDK_PACKAGE}": "{OFFICIAL_PLUGIN_SDK_VERSION}",
    "typescript": "^5.7.0",
    "vite": "^6.0.0"
  }}
}}
"#
    );

    let vite_config_ts = r#"import { defineConfig } from "vite";
import { xcpcPlugin } from "@xcpc-workstation/plugin-sdk/vite";

export default defineConfig({
  plugins: [xcpcPlugin()],
});
"#;

    let tsconfig_json = r#"{
  "compilerOptions": {
    "target": "ES2022",
    "lib": ["ES2022", "DOM", "DOM.Iterable"],
    "module": "ESNext",
    "moduleResolution": "Bundler",
    "strict": true,
    "noEmit": true,
    "skipLibCheck": true
  },
  "include": ["src", "vite.config.ts"]
}
"#;

    let gitignore = "node_modules/\ndist/\n*.zip\n";

    let (manifest_toml, index_ts, web_files) = match kind {
        ScaffoldKind::Template
        | ScaffoldKind::TrainingPack
        | ScaffoldKind::KnowledgePack => unreachable!(),
        ScaffoldKind::Oj => (
            format!(
                r#"# yaml-language-server: $schema=./node_modules/@xcpc-workstation/plugin-sdk/manifest.schema.json
id = "{id}"
name = "{display_name}"
version = "0.1.0"
description = "Custom OJ data source plugin."
entry = "index.js"
capabilities = ["oj_source"]

[permissions]
domains = ["example.com"]
workspace_read = false
"#
            ),
            r#"import type { OjContext, OjSummarySync, OjVerifyResult, ParsedProblemUrl } from "@xcpc-workstation/plugin-sdk/host";

export function verify(ctx: OjContext): OjVerifyResult {
  return { ok: true, handle: ctx.handle };
}

export function syncSummary(ctx: OjContext): OjSummarySync {
  return {
    handle: ctx.handle,
    solved_count: 0,
    submission_count: 0,
    solved_problem_keys: [],
  };
}

export function parseProblemUrl(_url: string): ParsedProblemUrl | null {
  return null;
}
"#
            .to_string(),
            None,
        ),
        ScaffoldKind::InfoSource => (
            format!(
                r#"# yaml-language-server: $schema=./node_modules/@xcpc-workstation/plugin-sdk/manifest.schema.json
id = "{id}"
name = "{display_name}"
version = "0.1.0"
description = "Dynamic info source plugin."
entry = "index.js"
capabilities = ["info_source"]

[permissions]
domains = ["example.com"]
workspace_read = false

[[info_feeds]]
id = "announcements"
name = {{ zh = "赛事公告", en = "Announcements" }}
ttl_seconds = 3600
"#
            ),
            r#"import type { InfoFeedFetchContext, InfoFeedFetchResult } from "@xcpc-workstation/plugin-sdk/host";

export function fetchInfoFeed(ctx: InfoFeedFetchContext): InfoFeedFetchResult {
  return {
    items: [
      {
        id: `${ctx.feedId}-welcome`,
        title: "Example Announcement",
        url: "https://example.com/announcements/welcome",
        summary: "Replace this stub with host.http.fetch calls against your whitelisted domains.",
        content_format: "markdown",
        tags: ["announcement"],
      },
    ],
  };
}
"#
            .to_string(),
            None,
        ),
        ScaffoldKind::Tool => (
            format!(
                r#"# yaml-language-server: $schema=./node_modules/@xcpc-workstation/plugin-sdk/manifest.schema.json
id = "{id}"
name = "{display_name}"
version = "0.1.0"
description = "本地离线工具插件"
entry = "index.js"
ui_entry = "ui.html"
capabilities = ["tool"]

[permissions]
domains = []
workspace_read = false

[[tools]]
id = "hello"
name = "Hello Tool"
description = "Example tool action."

[[tools.inputs]]
name = "text"
label = "Input Text"
kind = "string"
required = true
"#
            ),
            r#"import type { ToolExecutionResult } from "@xcpc-workstation/plugin-sdk/host";

export function runTool(
  toolId: string,
  inputs: Record<string, unknown>,
): ToolExecutionResult {
  if (toolId === "hello") {
    const text = String(inputs?.text ?? "");
    return {
      summary: `Greeted ${text || "world"}`,
      blocks: [
        { type: "text", content: `Hello, ${text || "world"}!` },
      ],
    };
  }
  throw new Error(`Unknown tool: ${toolId}`);
}
"#
            .to_string(),
            Some((
                format!(
                    r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>{display_name}</title>
  </head>
  <body>
    <div id="app"></div>
    <script type="module" src="/src/main.ts"></script>
  </body>
</html>
"#
                ),
                format!(
                    r#"import "./style.css";
import {{ getXcpc }} from "@xcpc-workstation/plugin-sdk/ui";

const xcpc = getXcpc();
const root = document.getElementById("app")!;

root.innerHTML = `
  <main class="card">
    <h1>{display_name}</h1>
    <input id="name-input" type="text" placeholder="Type something..." />
    <pre id="result">Loading...</pre>
  </main>
`;

const input = document.getElementById("name-input") as HTMLInputElement;
const result = document.getElementById("result") as HTMLPreElement;

async function run(text: string) {{
  try {{
    const out = await xcpc.runTool("hello", {{ text }});
    const first = out.blocks[0];
    result.textContent =
      first && first.type === "text" ? first.content : JSON.stringify(out, null, 2);
  }} catch (err) {{
    result.textContent = err instanceof Error ? err.message : String(err);
  }}
}}

async function init() {{
  const saved = await xcpc.storage.get<string>("name");
  input.value = saved ?? "XCPC";
  await run(input.value);

  input.addEventListener("input", () => {{
    const next = input.value;
    void xcpc.storage.set("name", next);
    void run(next);
  }});
}}

void init();
"#
                ),
                r#":root {
  color-scheme: light dark;
  font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
}

body {
  margin: 0;
  padding: 16px;
  background: var(--xcpc-bg, transparent);
  color: var(--xcpc-fg, inherit);
}

.card {
  border: 1px solid var(--xcpc-border, rgba(128, 128, 128, 0.25));
  border-radius: 10px;
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

h1 {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
}

input {
  padding: 8px 10px;
  border-radius: 8px;
  border: 1px solid var(--xcpc-border, rgba(128, 128, 128, 0.35));
  background: var(--xcpc-card, transparent);
  color: inherit;
  font: inherit;
}

pre {
  margin: 0;
  padding: 10px;
  border-radius: 8px;
  background: var(--xcpc-card, rgba(128, 128, 128, 0.1));
  white-space: pre-wrap;
}
"#
                .to_string(),
            )),
        ),
    };

    write_atomic_ensuring_parent(&dir.join("package.json"), package_json.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("vite.config.ts"), vite_config_ts.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("tsconfig.json"), tsconfig_json.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join(".gitignore"), gitignore.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("manifest.toml"), manifest_toml.as_bytes())?;
    write_atomic_ensuring_parent(&dir.join("src/index.ts"), index_ts.as_bytes())?;
    if let Some((index_html, main_ts, style_css)) = web_files {
        write_atomic_ensuring_parent(&dir.join("index.html"), index_html.as_bytes())?;
        write_atomic_ensuring_parent(&dir.join("src/main.ts"), main_ts.as_bytes())?;
        write_atomic_ensuring_parent(&dir.join("src/style.css"), style_css.as_bytes())?;
    }
    Ok(())
}

/// Performs static + runtime dry-run validation of a plugin directory.
pub fn check_plugin_dir(dir: &Path) -> PluginCheckReport {
    let mut issues: Vec<PluginCheckIssue> = Vec::new();
    let push_err = |issues: &mut Vec<PluginCheckIssue>, code: &str, msg: String| {
        let prefix = format!("{code}: ");
        let clean_msg = msg.strip_prefix(&prefix).unwrap_or(&msg).to_string();
        issues.push(PluginCheckIssue {
            severity: "error".to_string(),
            code: code.to_string(),
            message: clean_msg,
        });
    };

    if !dir.is_dir() {
        push_err(
            &mut issues,
            "DIR_NOT_FOUND",
            format!("plugin directory does not exist: '{}'", dir.display()),
        );
        return PluginCheckReport {
            ok: false,
            plugin_id: None,
            version: None,
            exports: Vec::new(),
            has_ui: false,
            provides: Vec::new(),
            issues,
        };
    }

    let manifest_raw = match read_plugin_file_safe(dir, "manifest.toml", "manifest") {
        Ok(raw) => raw,
        Err(e) => {
            push_err(&mut issues, e.code(), e.detail());
            return PluginCheckReport {
                ok: false,
                plugin_id: None,
                version: None,
                exports: Vec::new(),
                has_ui: false,
                provides: Vec::new(),
                issues,
            };
        }
    };

    let manifest = match PluginManifest::from_toml_str(&manifest_raw) {
        Ok(m) => m,
        Err(e) => {
            push_err(&mut issues, e.code(), e.detail());
            return PluginCheckReport {
                ok: false,
                plugin_id: None,
                version: None,
                exports: Vec::new(),
                has_ui: false,
                provides: Vec::new(),
                issues,
            };
        }
    };

    let plugin_id = manifest.id.clone();
    let version = manifest.version.clone();
    let has_ui = manifest.ui_entry.is_some();
    let provides = manifest.provides();

    // Check entry file existence + sandbox + dry-run load when script capability is declared
    // (pure template plugins without index.js skip the QuickJS check).
    let mut exports = Vec::new();
    let should_check_entry = manifest.requires_script_entry()
        || (!manifest.entry.trim().is_empty() && dir.join(&manifest.entry).exists());
    if should_check_entry {
        match read_plugin_file_safe(dir, &manifest.entry, "entry") {
            Ok(entry_source) => {
                let host_ctx = HostContext {
                    manifest: manifest.clone(),
                    http_client: Arc::new(MockHttpClient::new(|_| {
                        Err(PluginError::Http(
                            "network disabled during plugin check".into(),
                        ))
                    })),
                    credentials: Arc::new(MemoryCredentialStore::default()),
                    kv: Arc::new(KvStore::in_memory()),
                    workspace: None,
                    workspace_writer: None,
                    limits: SandboxLimits::default(),
                };
                match PluginRuntime::list_exports(&entry_source, &host_ctx) {
                    Ok(found) => {
                        exports = found;
                        let has_fn = |name: &str| exports.iter().any(|e| e == name);
                        for cap in &manifest.capabilities {
                            match cap {
                                PluginCapability::OjSource => {
                                    if !has_fn("syncAccount") && !has_fn("syncSummary") {
                                        push_err(
                                            &mut issues,
                                            "MISSING_EXPORT",
                                            "oj_source capability requires exported function 'syncSummary' or 'syncAccount'".into(),
                                        );
                                    }
                                }
                                PluginCapability::Tool => {
                                    if !has_fn("runTool") {
                                        push_err(
                                            &mut issues,
                                            "MISSING_EXPORT",
                                            "tool capability requires exported function 'runTool'"
                                                .into(),
                                        );
                                    }
                                }
                                PluginCapability::Commands => {
                                    if !has_fn("runCommand") {
                                        push_err(
                                            &mut issues,
                                            "MISSING_EXPORT",
                                            "commands capability requires exported function 'runCommand'".into(),
                                        );
                                    }
                                }
                                PluginCapability::Importer => {
                                    if !has_fn("importPackage") {
                                        push_err(
                                            &mut issues,
                                            "MISSING_EXPORT",
                                            "importer capability requires exported function 'importPackage'".into(),
                                        );
                                    }
                                }
                                PluginCapability::Exporter => {
                                    if !has_fn("exportPackage") {
                                        push_err(
                                            &mut issues,
                                            "MISSING_EXPORT",
                                            "exporter capability requires exported function 'exportPackage'".into(),
                                        );
                                    }
                                }
                                PluginCapability::InfoSource => {
                                    if !manifest.info_feeds.is_empty() && !has_fn("fetchInfoFeed") {
                                        push_err(
                                            &mut issues,
                                            "MISSING_EXPORT",
                                            "info_source capability declaring [[info_feeds]] requires exported function 'fetchInfoFeed'".into(),
                                        );
                                    }
                                    if manifest.nav_dynamic.unwrap_or(false)
                                        && !has_fn("fetchInfoNav")
                                    {
                                        push_err(
                                            &mut issues,
                                            "MISSING_EXPORT",
                                            "info_source capability declaring nav_dynamic = true requires exported function 'fetchInfoNav'".into(),
                                        );
                                    }
                                    if !manifest.board_sources.is_empty()
                                        && !has_fn("fetchBoardIndex")
                                    {
                                        push_err(
                                            &mut issues,
                                            "MISSING_EXPORT",
                                            "info_source capability declaring [[board_sources]] requires exported function 'fetchBoardIndex'".into(),
                                        );
                                    }
                                }
                                PluginCapability::Credentials
                                | PluginCapability::Template
                                | PluginCapability::TrainingPack
                                | PluginCapability::KnowledgePack => {}
                            }
                        }
                    }
                    Err(e) => {
                        push_err(&mut issues, e.code(), e.detail());
                    }
                }
            }
            Err(e) => {
                let mut detail = e.detail();
                if dir.join("package.json").is_file()
                    && (dir.join("vite.config.ts").is_file()
                        || dir.join("vite.config.js").is_file())
                {
                    detail.push_str(" (hint: Vite source directory detected — run `npm run build` and check `dist/` instead)");
                }
                push_err(&mut issues, e.code(), detail);
            }
        }
    }

    // Check package size limits, font directories, Typst templates, and training_pack TOMLs.
    if let Err(e) = validate_plugin_package_limits(dir, &manifest) {
        push_err(&mut issues, e.code(), e.detail());
    } else {
        if !manifest.templates.is_empty()
            && let Ok(canonical_dir) = std::fs::canonicalize(dir)
        {
            let font_dirs: Vec<PathBuf> = manifest
                .font_dirs
                .iter()
                .filter_map(|rel| std::fs::canonicalize(canonical_dir.join(rel)).ok())
                .filter(|p| p.is_dir() && p.starts_with(&canonical_dir))
                .collect();
            let mount = xcpc_engine::PluginMount {
                plugin_id: manifest.id.clone(),
                plugin_name: manifest.name.clone(),
                version: manifest.version.clone(),
                root: canonical_dir,
                font_dirs,
                templates: manifest
                    .templates
                    .iter()
                    .map(|t| xcpc_engine::PluginTemplateEntry {
                        id: t.id.clone(),
                        entry: t.entry.clone(),
                        kind: t.kind,
                        name: t.name.clone(),
                        description: t.description.clone(),
                    })
                    .collect(),
            };
            let mut engine = xcpc_engine::Engine::new(&xcpc_engine::FontOptions::from_env(), None);
            engine.set_plugin_mounts(vec![mount]);
            engine.activate_plugin_fonts(Some(&manifest.id));
            for tpl in &manifest.templates {
                let import_path = format!("/plugins/{}/{}", manifest.id, tpl.entry);
                if let Err(diags) = engine.validate_template_module(&import_path) {
                    for d in diags {
                        push_err(
                            &mut issues,
                            "TEMPLATE_COMPILE_ERROR",
                            format!("template '{}': {}", tpl.id, d.message),
                        );
                    }
                }
            }
        }
        if !manifest.skill_trees.is_empty()
            || !manifest.achievement_packs.is_empty()
            || !manifest.problem_sheets.is_empty()
        {
            match load_training_pack_from_dir(dir, &manifest) {
                Ok(single) => {
                    for w in single.warnings {
                        issues.push(PluginCheckIssue {
                            severity: "warning".to_string(),
                            code: w.code,
                            message: w.message,
                        });
                    }
                }
                Err(e) => {
                    push_err(&mut issues, e.code(), e.detail());
                }
            }
        }
        if (!manifest.nav_packs.is_empty() || !manifest.declarative_feeds.is_empty())
            && let Err(e) = crate::info::load_info_pack_from_dir(dir, &manifest)
        {
            push_err(&mut issues, e.code(), e.detail());
        }
    }

    // Check optional WebView HTML ui_entry existence, path safety, and non-empty UTF-8 content.
    if let Some(ref ui_rel) = manifest.ui_entry {
        match read_plugin_file_safe(dir, ui_rel, "ui_entry") {
            Ok(html) => {
                if html.trim().is_empty() {
                    push_err(
                        &mut issues,
                        "EMPTY_UI_HTML",
                        format!("ui_entry '{ui_rel}' must be non-empty UTF-8 HTML"),
                    );
                }
            }
            Err(e) => {
                push_err(&mut issues, e.code(), e.detail());
            }
        }
    }

    let ok = !issues.iter().any(|i| i.severity == "error");
    PluginCheckReport {
        ok,
        plugin_id: Some(plugin_id),
        version: Some(version),
        exports,
        has_ui,
        provides,
        issues,
    }
}

/// Validates and packs a plugin directory into a clean distributable `.zip` containing only whitelisted runtime files.
pub fn pack_plugin_dir(dir: &Path, out_zip: Option<&Path>) -> Result<PluginPackReport> {
    let report = check_plugin_dir(dir);
    if !report.ok {
        let summary = report
            .issues
            .iter()
            .map(|i| format!("[{}] {}", i.code, i.message))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(PluginError::InvalidPackage(format!(
            "plugin check failed: {summary}"
        )));
    }

    let manifest = PluginManifest::from_file(&dir.join("manifest.toml"))?;
    let canonical_dir = xcpc_storage::canonicalize_clean(dir)?;

    let mut rel_files: Vec<String> = Vec::new();
    let mut push_if_safe = |rel: &str| -> Result<()> {
        let normalized = rel.replace('\\', "/");
        if rel_files.contains(&normalized) {
            return Ok(());
        }
        let candidate = canonical_dir.join(&normalized);
        let canonical = xcpc_storage::canonicalize_clean(&candidate)?;
        if !canonical.starts_with(&canonical_dir) {
            return Err(PluginError::SymlinkEscape(format!(
                "file '{normalized}' escapes plugin directory"
            )));
        }
        if canonical.is_file() {
            rel_files.push(normalized);
        }
        Ok(())
    };

    push_if_safe("manifest.toml")?;
    if manifest.requires_script_entry()
        || (!manifest.entry.trim().is_empty() && canonical_dir.join(&manifest.entry).is_file())
    {
        push_if_safe(&manifest.entry)?;
    }
    if let Some(ref ui) = manifest.ui_entry {
        push_if_safe(ui)?;
    }
    for optional_doc in ["README.md", "LICENSE", "LICENSE.md", "LICENSE.txt"] {
        if canonical_dir.join(optional_doc).is_file() {
            push_if_safe(optional_doc)?;
        }
    }
    for st in &manifest.skill_trees {
        push_if_safe(&st.entry)?;
    }
    for ap in &manifest.achievement_packs {
        push_if_safe(&ap.entry)?;
    }
    for ps in &manifest.problem_sheets {
        push_if_safe(&ps.entry)?;
    }
    for np in &manifest.nav_packs {
        push_if_safe(&np.entry)?;
    }
    for df in &manifest.declarative_feeds {
        push_if_safe(&df.entry)?;
    }
    for kp in &manifest.knowledge_packs {
        let kp_candidate = canonical_dir.join(&kp.path);
        let kp_canon = xcpc_storage::canonicalize_clean(&kp_candidate)?;
        if !kp_canon.starts_with(&canonical_dir) {
            return Err(PluginError::SymlinkEscape(format!(
                "knowledge_pack path '{}' escapes plugin directory",
                kp.path
            )));
        }
        if kp_canon.is_file() {
            push_if_safe(&kp.path)?;
        } else if kp_canon.is_dir() {
            let mut collected = Vec::new();
            collect_template_pack_files(&kp_canon, &canonical_dir, &mut collected)?;
            collected.sort();
            for rel in collected {
                push_if_safe(&rel)?;
            }
        }
    }
    // For template plugins, recursively pack template files, companion assets, and font_dirs
    // while skipping hidden/temporary/build artifacts.
    if !manifest.templates.is_empty() || !manifest.font_dirs.is_empty() {
        let mut collected = Vec::new();
        collect_template_pack_files(&canonical_dir, &canonical_dir, &mut collected)?;
        collected.sort();
        for rel in collected {
            push_if_safe(&rel)?;
        }
    }

    let out_path = match out_zip {
        Some(p) => p.to_path_buf(),
        None => {
            let filename = format!("{}-{}.zip", manifest.id, manifest.version);
            canonical_dir
                .parent()
                .map(|p| p.join(&filename))
                .unwrap_or_else(|| PathBuf::from(&filename))
        }
    };

    let mut zip_buf = Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut zip_buf);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o644);
        for font_dir in &manifest.font_dirs {
            let dir_entry = format!("{}/", font_dir.trim_end_matches('/'));
            writer
                .add_directory(dir_entry, options)
                .map_err(|e| PluginError::InvalidPackage(format!("zip write error: {e}")))?;
        }
        for rel in &rel_files {
            let bytes = std::fs::read(canonical_dir.join(rel))?;
            writer
                .start_file(rel, options)
                .map_err(|e| PluginError::InvalidPackage(format!("zip write error: {e}")))?;
            writer.write_all(&bytes)?;
        }
        writer
            .finish()
            .map_err(|e| PluginError::InvalidPackage(format!("zip finish error: {e}")))?;
    }

    let zip_bytes = zip_buf.into_inner();
    let sha256 = sha256_hex(&zip_bytes);
    let size_bytes = zip_bytes.len() as u64;
    write_atomic_ensuring_parent(&out_path, &zip_bytes)?;

    Ok(PluginPackReport {
        plugin_id: manifest.id,
        version: manifest.version,
        output_path: out_path,
        sha256,
        size_bytes,
        files: rel_files,
    })
}

pub(crate) fn collect_template_pack_files(
    dir: &Path,
    root: &Path,
    out: &mut Vec<String>,
) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.')
            || matches!(
                name_str.as_ref(),
                "node_modules" | "dist" | "target" | "Thumbs.db"
            )
        {
            continue;
        }
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        if crate::safe_fs::is_symlink_or_reparse_point(&meta) {
            return Err(PluginError::SymlinkEscape(format!(
                "symlink not permitted in plugin dir: {}",
                path.display()
            )));
        }
        if meta.is_dir() {
            collect_template_pack_files(&path, root, out)?;
        } else if meta.is_file() {
            if name_str.to_ascii_lowercase().ends_with(".zip") {
                continue;
            }
            let rel = path
                .strip_prefix(root)
                .map_err(|e| PluginError::InvalidPackage(e.to_string()))?;
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}
