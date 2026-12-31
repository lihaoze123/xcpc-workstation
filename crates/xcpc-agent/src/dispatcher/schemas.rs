//! JSON Schema definitions for the shared XCPC tool suite.

use serde_json::{Value, json};

pub(crate) fn list_tools_vec() -> Vec<Value> {
    let what = json!({
        "target": { "type": "string", "enum": ["problem", "contest", "trd"], "description": "What to typeset (`problem`, `contest`, or `trd`)." },
        "id": { "type": "string", "description": "The problem's, contest's, or TRD's ID: its directory name under problems/, contests/, or trds/." },
        "book": { "type": "string", "enum": ["statements", "editorial"], "description": "The statements (default) or the A4 editorial book (ignored for `trd`)." },
        "language": { "type": "string", "enum": ["chinese", "english"], "description": "For a single problem: the language to set it in. A contest or TRD has its own." },
    });
    let with = |extra: Value| {
        let mut props = what.clone();
        props
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        json!({ "type": "object", "properties": props, "required": ["target", "id"], "additionalProperties": false })
    };
    let base = json!([
        {
            "name": "compile_and_diagnose",
            "title": "Compile and diagnose",
            "description": "Typeset a problem or contest and report compile errors, preflight lint findings \
                (missing problem/image errors; sample, I/O section, editorial, and overflow warnings) with \
                workspace file locations, total page count, and pages per problem. Writes nothing.",
            "inputSchema": with(json!({})),
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "render_page_png",
            "title": "Render a page",
            "description": "Typeset a problem or contest and return one page as a PNG image, to check how it looks. Writes nothing.",
            "inputSchema": with(json!({
                "page": { "type": "integer", "minimum": 1, "description": "The page, 1-based (default 1). A contest's cover is page 1." },
                "scale": { "type": "number", "minimum": 0.5, "maximum": 4, "description": "Pixels per point (default 1.5)." },
            })),
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "export_pdf",
            "title": "Export PDF",
            "description": "Typeset a problem (single statement), a contest (the whole book with its cover) or either's editorial \
                book, and write the PDF into the workspace. Nothing is written when there are compile or lint errors.",
            "inputSchema": with(json!({
                "output": { "type": "string", "description": "Where to write it, relative to the workspace (default build/<title>.pdf, build/<contest>-试题册.pdf, or build/<title>-题解.pdf)." },
            })),
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "list_templates",
            "title": "List templates and schemas",
            "description": "List all workspace Typst templates (`templates/*.typ`) together with their declarative `#let schema` fields, groups, defaults, current workspace defaults, and installable preset seeds.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "add_template",
            "title": "Install preset template",
            "description": "Install a bundled preset seed (`olymp-classic`, `cnoi-classic`, or `minimal`) as an editable template file under `templates/<name>.typ`. Refuses to overwrite an existing file.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "preset": { "type": "string", "description": "Preset seed ID (`olymp-classic`, `cnoi-classic`, or `minimal`)." },
                    "name": { "type": "string", "description": "Optional target template slug under `templates/<name>.typ` (defaults to `preset`)." },
                },
                "required": ["preset"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "search_problems",
            "title": "Search problems",
            "description": "Search the workspace problem library by optional text, tags, difficulty range (1-5), source platform, or persistent group. \
                Returns metadata summaries only (ID, title, group, difficulty, tags, sources, editorial/solution presence; no statement body).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Free-text query matched against ID, title, author, tags, sources, statements, and editorial." },
                    "text": { "type": "string", "description": "Alias for `query`." },
                    "tags": { "type": "array", "items": { "type": "string" }, "description": "Required tags (a problem must have all listed tags)." },
                    "difficulty_min": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Minimum difficulty 1-5 (inclusive)." },
                    "difficulty_max": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Maximum difficulty 1-5 (inclusive)." },
                    "platform": { "type": "string", "description": "Filter by external source platform (e.g. codeforces, atcoder, luogu)." },
                    "group": { "type": "string", "description": "Filter by exact persistent group name (mutually exclusive with `ungrouped: true`)." },
                    "ungrouped": { "type": "boolean", "description": "When true, only return problems without a group (mutually exclusive with `group`)." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "manage_groups",
            "title": "Manage persistent problem groups",
            "description": "List, create, rename, delete, or reorder persistent problem groups stored in `workspace.toml` and `problem.toml`. \
                Only `action=\"list\"` is allowed under `--read-only`; deleting a group moves member problems to ungrouped without deleting problems.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "create", "rename", "delete", "reorder"], "description": "Group operation to perform." },
                    "name": { "type": "string", "description": "Group name (required for create, rename, delete)." },
                    "new_name": { "type": "string", "description": "New group name (required for rename)." },
                    "order": { "type": "array", "items": { "type": "string" }, "description": "Complete ordered list of declared group names (required for reorder)." },
                },
                "required": ["action"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "batch_update_problems",
            "title": "Batch update problem metadata",
            "description": "Atomically update `group`, `tags` (`tags_add`/`tags_remove`), and/or `difficulty` (1-5) across multiple problems in a single call. \
                Pass `null` for `group` or `difficulty` to clear the field; omit to keep unchanged. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" }, "description": "Problem IDs to update." },
                    "group": { "type": ["string", "null"], "description": "Set persistent group name, or null to clear." },
                    "tags_add": { "type": "array", "items": { "type": "string" }, "description": "Tags to append if absent." },
                    "tags_remove": { "type": "array", "items": { "type": "string" }, "description": "Tags to remove (case-insensitive)." },
                    "difficulty": { "type": ["integer", "null"], "minimum": 1, "maximum": 5, "description": "Set difficulty 1 (very easy) to 5 (very hard), or null to clear." },
                },
                "required": ["ids"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "batch_delete_problems",
            "title": "Batch delete problems",
            "description": "Delete multiple problems from `problems/<id>/`. Problems referenced by any unfrozen contest are skipped with \
                `code=\"problem_referenced\"` and `referencing_contests`. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "ids": { "type": "array", "items": { "type": "string" }, "description": "Problem IDs to delete." },
                },
                "required": ["ids"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false },
        },
        {
            "name": "get_problem",
            "title": "Get problem",
            "description": "Read a problem's parsed metadata, full text and SHA-256 content hashes of statement*.md and editorial.md, \
                samples, and solutions/ filenames.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (directory name under problems/)." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "get_contest",
            "title": "Get contest",
            "description": "List all contests when `id` is omitted, or return one contest's metadata, frozen state, \
                problem list (label, ID, effective title, overrides, compiled page start/count), and difficulty/tag statistics.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID (directory name under contests/). Omit to list all contests." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "write_problem",
            "title": "Write problem files",
            "description": "Atomically create or update whitelisted files inside problems/<id>/ (problem.toml, statement*.md, \
                editorial.md, samples/*, solutions/*, generators/*, tests/*, checker.{cpp,17.cpp,20.cpp,23.cpp}, \
                validator.{cpp,17.cpp,20.cpp,23.cpp}, interactor.{cpp,17.cpp,20.cpp,23.cpp}, \
                grader/grader.{cpp,17.cpp,20.cpp,23.cpp}, grader/sample_grader.{cpp,17.cpp,20.cpp,23.cpp}, grader/<name>.{h,hpp}). \
                Call this FIRST to create a new problem (`problem.toml`, `statement.md`, `samples/01.in`, `samples/01.ans`) \
                before calling `init_package`. Statement rules: do NOT write an H1 `# Title` (rendered automatically from `problem.toml`), \
                use H2 `##` headings (`## 输入格式`/`## Input`, `## 输出格式`/`## Output`, `## 提示`/`## Note`), and put sample I/O in \
                `samples/01.in` & `samples/01.ans` (NOT code blocks in `statement.md`). Replaces each listed file in full — read \
                `problem.toml` first if updating after `init_package` so `[[test]]` / `[solutions.*]` are preserved. Validates \
                `problem.toml` syntax, optionally checks `expected_hash`, and returns lightweight static lint `warnings` when \
                writing statement/metadata/sample files. See MCP resource `xcpc://guides/statement-format` for details.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                    "files": {
                        "type": "object",
                        "additionalProperties": { "type": "string" },
                        "description": "Map of problem-relative file paths to full UTF-8 contents.",
                    },
                    "expected_hash": { "type": "string", "description": "Optional expected SHA-256 hex digest of the primary target file on disk (empty string if missing)." },
                },
                "required": ["id", "files"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "duplicate_problem",
            "title": "Duplicate problem",
            "description": "Recursively copy an existing problem directory (`problems/<source_id>/`) into a new problem slug (`problems/<new_id>/`), optionally updating its title while preserving `problem.toml` comments and unknown fields.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source_id": { "type": "string", "description": "Existing source problem ID." },
                    "new_id": { "type": "string", "description": "New problem ID (lowercase slug under problems/)." },
                    "title": { "type": "string", "description": "Optional new problem title (defaults to source title)." },
                },
                "required": ["source_id", "new_id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "compose_contest",
            "title": "Compose contest",
            "description": "Create or update a contest's ordered problem list (max 26, labelled A..Z) and optional metadata. \
                Preserves existing overrides on kept problems and removes dropped problems. Refuses frozen contests.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID (slug under contests/). Created if absent." },
                    "problems": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Ordered problem IDs (max 26).",
                    },
                    "name": { "type": "string", "description": "Contest display name." },
                    "location": { "type": ["string", "null"], "description": "Contest location (null to clear)." },
                    "date": { "type": ["string", "null"], "description": "Contest date (null to clear)." },
                    "author": { "type": ["string", "null"], "description": "Cover author line (null to clear)." },
                    "language": { "type": "string", "enum": ["chinese", "english"], "description": "Contest language." },
                    "template": { "type": ["string", "null"], "description": "Template ID (e.g. olymp-classic, cnoi-classic, or custom; null to inherit workspace default)." },
                    "show-metadata": { "type": "boolean", "description": "Show limits table by default." },
                    "cover": { "type": ["boolean", "null"], "description": "Show cover page (null for default: >= 2 problems)." },
                    "blank-pages": { "type": "boolean", "description": "Start every problem on an odd page." },
                },
                "required": ["id", "problems"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "set_override",
            "title": "Set contest problem override",
            "description": "Set or clear metadata overrides (title, limits, show-metadata) for one problem in a contest. \
                Pass null for a field to delete its override; matching the library's original value also clears the override.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "contest": { "type": "string", "description": "Contest ID." },
                    "label": { "type": "string", "description": "Problem label in the contest (e.g. A, B, C)." },
                    "fields": {
                        "type": "object",
                        "description": "Override fields to update; null removes the override.",
                        "properties": {
                            "title": { "type": ["string", "null"], "description": "Override title, or null to clear." },
                            "show-metadata": { "type": ["boolean", "null"], "description": "Override limits-table visibility, or null to clear." },
                            "limits": {
                                "type": ["object", "null"],
                                "description": "Override limit fields, or null to clear all limit overrides.",
                                "properties": {
                                    "time": { "type": ["string", "null"] },
                                    "memory": { "type": ["string", "null"] },
                                    "input": { "type": ["string", "null"] },
                                    "output": { "type": ["string", "null"] },
                                },
                                "additionalProperties": false,
                            },
                            "options": {
                                "type": ["object", "null"],
                                "description": "Problem-scoped template option overrides, namespaced by template ID ({ \"<template>\": { \"<key>\": value | null } }).",
                            },
                        },
                        "additionalProperties": false,
                    },
                },
                "required": ["contest", "label", "fields"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "set_template_options",
            "title": "Set template and template options",
            "description": "Update template selection and namespaced template schema options at workspace, contest, or problem scope. Use namespace \"local\" when a contest has its own `contests/<id>/template.typ`. Pass null for an option key to clear it and inherit from the parent scope.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "scope": { "type": "string", "enum": ["workspace", "contest", "problem"], "description": "Target scope to update." },
                    "id": { "type": "string", "description": "Contest ID or problem ID (required when scope is \"contest\" or \"problem\")." },
                    "template": { "type": ["string", "null"], "description": "Statement template ID to select (workspace or contest scope; null clears to default)." },
                    "editorial_template": { "type": ["string", "null"], "description": "Optional editorial-specific template ID (workspace or contest scope; null clears to inherit statement template)." },
                    "options": {
                        "type": ["object", "null"],
                        "description": "Namespaced option patch: { \"<template-id>\": { \"<key>\": value | null } }.",
                    },
                },
                "required": ["scope"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "freeze_contest",
            "title": "Freeze contest",
            "description": "Validate, compile, export snapshot PDFs, and freeze a contest into a read-only archive. \
                Refuses to freeze if any compile or lint error exists; warnings do not block freezing.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID to freeze." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "archive_contest",
            "title": "Archive contest",
            "description": "Mark a contest as archived (read-only until unarchived; orthogonal to frozen status). Idempotent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID to archive." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "unarchive_contest",
            "title": "Unarchive contest",
            "description": "Remove the archived flag from a contest, restoring its previous editable or frozen state. Idempotent.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID to unarchive." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
    ]);
    let mut all = base.as_array().cloned().unwrap_or_default();
    if let Some(pkg) = package_tools().as_array() {
        all.extend(pkg.iter().cloned());
    }
    if let Some(tr) = training_tools().as_array() {
        all.extend(tr.iter().cloned());
    }
    if let Some(trd) = super::trd_mcp::trd_tools().as_array() {
        all.extend(trd.iter().cloned());
    }
    if let Some(info) = super::info_mcp::info_tools().as_array() {
        all.extend(info.iter().cloned());
    }
    if let Some(notes) = super::notes_mcp::notes_tools().as_array() {
        all.extend(notes.iter().cloned());
    }
    if let Some(practice) = super::practice::practice_tools().as_array() {
        all.extend(practice.iter().cloned());
    }
    all
}

fn training_tools() -> Value {
    json!([
        {
            "name": "get_training_dashboard",
            "title": "Get training dashboard",
            "description": "Read-only personal training analytics aggregated from synced OJ cache (`oj_sync.db`) and the workspace: \
                per-platform ratings, KPIs (today/week/month/window/total AC & submissions, streak), heatmap, \
                rating trajectories, the distribution of solved problems by the user's own 1-5 difficulty, tag distribution, \
                unsolved attempted problems, and workspace backlog (`todo`/`attempted`).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "window": { "type": "string", "enum": ["30d", "90d", "year", "all"], "description": "Global time window (default \"all\")." },
                    "heatmap_year": { "type": "integer", "description": "Calendar year for the daily heatmap (default current year)." },
                    "tag_min_difficulty": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Optional minimum difficulty (1-5) for the tag distribution." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "get_training_progression",
            "title": "Get training progression",
            "description": "Read-only full-history algorithm skill tree (0-100 proficiency), active problem sheets, concrete \
                recommended problems, and milestone achievements derived from `oj_sync.db`, `training/logs.jsonl`, \
                workspace editorials, and verified snippets.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "preset": { "type": "string", "description": "Optional skill tree preset ID (e.g. \"builtin:xcpc-default\" or \"plugin:<id>/<tree>\")." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "set_skill_status",
            "title": "Set skill node status",
            "description": "Atomically set or clear a manual status override (`auto`, `learning`, or `proficient`) for a skill tree node \
                in `training/skill-states.toml` (never modifies `problem.toml`) and return the updated node state. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "node_id": { "type": "string", "description": "Skill node ID in the active skill tree (e.g. \"dsu\", \"bbst\", \"dp-mono\")." },
                    "status": { "type": "string", "enum": ["auto", "learning", "proficient"], "description": "Manual status override (`auto` clears the override)." },
                },
                "required": ["node_id", "status"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "list_problem_sheets",
            "title": "List problem sheets",
            "description": "Read-only list of all active problem sheets (built-in, enabled training-pack plugins, and workspace `training/sheets/*.toml`) \
                with section/item completion progress and attribution metadata.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "get_problem_sheet",
            "title": "Get problem sheet",
            "description": "Read-only full detail for one active problem sheet by `sheet_id`, including all sections, problem AC statuses \
                (derived from `oj_sync.db`, workspace library, and `training/logs.jsonl`), and attribution/license metadata.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sheet_id": { "type": "string", "description": "Active problem sheet ID (e.g. \"builtin:sfoi-luogu\")." },
                },
                "required": ["sheet_id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "upsert_problem_sheet",
            "title": "Upsert workspace problem sheet",
            "description": "Atomically create or replace a validated workspace problem sheet in `training/sheets/<id>.toml` \
                (never modifies `problem.toml`) and return its derived state. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Sheet ID matching `^[a-z0-9][a-z0-9:_-]{0,63}$`." },
                    "name": { "description": "Localized display name (plain string or `{ zh, en }` object)." },
                    "description": { "description": "Optional localized description." },
                    "attribution": { "type": "object", "description": "Optional attribution/license metadata." },
                    "sections": { "type": "array", "description": "Ordered list of sheet sections (`id`, `name`, `skill_nodes`, `items`)." },
                },
                "required": ["id", "name"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "set_training_status",
            "title": "Set training status",
            "description": "Append a personal training status change (`todo`, `attempted`, `ac`, or `clear`) to `training/logs.jsonl` \
                and return the updated derived status (never writes training status into `problem.toml`). Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "problem_id": { "type": "string", "description": "Workspace problem ID (slug under problems/), or `board:<board_contest_id>/<label>` for a VP problem." },
                    "status": { "type": "string", "enum": ["todo", "attempted", "ac", "clear"], "description": "Training status to record." },
                    "platform": { "type": "string", "description": "Optional external OJ platform (must be paired with `source_id`; defaults to problem's first `[[source]]`)." },
                    "source_id": { "type": "string", "description": "Optional external problem key/ID (must be paired with `platform`)." },
                },
                "required": ["problem_id", "status"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "ingest_problem",
            "title": "Ingest external OJ problem",
            "description": "Ingest an external OJ problem (by URL or `(platform, problem_key)`) into the workspace problem library, \
                automatically deduplicating by `[[source]]`, enriching title/tags from `oj_sync.db` (the native rating only goes to `[[source]].difficulty`), and optionally recording \
                an initial training status in `training/logs.jsonl`. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "External OJ problem URL (e.g. Codeforces or AtCoder)." },
                    "platform": { "type": "string", "description": "External OJ platform ID (e.g. codeforces, atcoder)." },
                    "problem_key": { "type": "string", "description": "External OJ problem key (e.g. 1999A, abc350_d)." },
                    "id": { "type": "string", "description": "Optional explicit problem slug under `problems/<id>/`." },
                    "title": { "type": "string", "description": "Optional explicit problem title override." },
                    "tags": { "type": "array", "items": { "type": "string" }, "description": "Optional explicit tags list." },
                    "difficulty": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Optional difficulty 1-5 for `problem.toml`, only when the user gave one." },
                    "initial_status": { "type": "string", "enum": ["todo", "attempted", "ac", "clear"], "description": "Optional initial training status to append to `training/logs.jsonl`." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "log_training_record",
            "title": "Log manual training record",
            "description": "Append a manual training record (workspace problem check-in or standalone external/offline problem) \
                to `training/logs.jsonl`, optionally enriching from offline URL parsing / `oj_sync.db`. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "problem_id": { "type": "string", "description": "Optional existing workspace problem ID (slug under problems/), or `board:<board_contest_id>/<label>` for a VP problem." },
                    "title": { "type": "string", "description": "Problem title (required for standalone logs unless resolved from URL or problem_id)." },
                    "url": { "type": "string", "description": "Optional external problem URL (offline-resolved via enabled plugins when recognized)." },
                    "platform": { "type": "string", "description": "Optional platform label (e.g. codeforces, luogu, local)." },
                    "difficulty": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Optional difficulty 1-5, only when the user gave one." },
                    "tags": { "type": "array", "items": { "type": "string" }, "description": "Optional tags list." },
                    "status": { "type": "string", "enum": ["todo", "attempted", "ac", "clear"], "description": "Training status to record (default \"ac\")." },
                    "at": { "type": "string", "description": "Optional RFC 3339 timestamp (defaults to current UTC time)." },
                    "note": { "type": "string", "description": "Optional short note for this training entry." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "get_oj_platforms_metadata",
            "title": "Get OJ platforms metadata",
            "description": "Read-only list of discovered `oj_source` plugins with their declared native `[difficulty]`, \
                effective `[rating]` and `[oj]` metadata. Native difficulty is a reference only; the app groups and \
                aggregates by the user's own 1-5 difficulty.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "set_training_difficulty",
            "title": "Set training difficulty",
            "description": "Sets (or clears with `null`) the user's own difficulty rating, 1 (very easy) to 5 (very hard), \
                for training problems in the workspace `training/difficulty.toml`. Keys are training keys such as \
                `codeforces:1999a`, `atcoder:abc350_g` or `board:<contest>/<label>`. Only set what the user asked for. \
                Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "keys": { "type": "array", "items": { "type": "string" }, "minItems": 1, "description": "Training keys (`<platform>:<problem_key>`)." },
                    "difficulty": { "type": ["integer", "null"], "minimum": 1, "maximum": 5, "description": "1 very easy, 2 easy, 3 medium, 4 hard, 5 very hard; null clears." },
                },
                "required": ["keys", "difficulty"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "set_domain_skill_status",
            "title": "Set skill domain status",
            "description": "Batch-update manual status overrides (`auto`, `learning`, or `proficient`) for all nodes in a skill domain \
                in `training/skill-states.toml` (never modifies `problem.toml`) and return affected node IDs and updated tree summary. \
                Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "domain_id": { "type": "string", "description": "Skill domain ID in the active skill tree (e.g. \"intro\", \"basic\", \"ds\", \"graph\")." },
                    "status": { "type": "string", "enum": ["auto", "learning", "proficient"], "description": "Manual status override (`auto` clears domain overrides)." },
                },
                "required": ["domain_id", "status"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "add_problem_sheet_item",
            "title": "Append items to workspace problem sheet",
            "description": "Incrementally append one or more problem items to a section of an existing workspace problem sheet \
                (`training/sheets/<id>.toml`) without overwriting existing items; skips exact duplicates in the same section. \
                Pass `section_name` to create the section if it does not yet exist. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "sheet_id": { "type": "string", "description": "Existing workspace problem sheet ID." },
                    "section_id": { "type": "string", "description": "Target section ID inside the sheet." },
                    "section_name": { "description": "Optional localized name (string or `{ zh, en }`) to create the section if `section_id` does not yet exist." },
                    "section_skill_nodes": { "type": "array", "items": { "type": "string" }, "description": "Optional skill node IDs when creating a new section." },
                    "items": {
                        "type": "array",
                        "minItems": 1,
                        "description": "Non-empty list of problem items to append (each must specify `platform`+`problem_key` or `problem_id`, plus optional `title`, `url`, `required`, `note`).",
                        "items": { "type": "object" },
                    },
                },
                "required": ["sheet_id", "section_id", "items"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "get_practice_view",
            "title": "Get practice queue view",
            "description": "Read-only aggregated view of the user's training practice queue: active and past VP contest upsolve groups, \
                contest groups, open loose problems (`todo`/`attempted`), solved loose problems (`ac`), \
                derived contest groupings, and custom practice groups.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "bind_practice",
            "title": "Bind VP contest or problems to OJ URLs",
            "description": "Bind (or unbind with empty URL) a board VP contest and/or individual problem labels to external OJ URLs \
                in `training/bindings.json`, enabling automatic upsolve verification from synced OJ submissions. Refused under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "contest_id": { "type": "string", "description": "Board contest ID (`<source_id>::<contest_key>`)." },
                    "contest_url": { "type": "string", "description": "Optional OJ contest URL to bind all labels (empty string `\"\"` unbinds the contest)." },
                    "problems": {
                        "type": "array",
                        "description": "Optional list of individual `{ label, url }` problem bindings (empty `url` unbinds that label).",
                        "items": {
                            "type": "object",
                            "properties": {
                                "label": { "type": "string", "description": "Board problem label (e.g. \"A\", \"B\")." },
                                "url": { "type": "string", "description": "External OJ problem URL (empty string `\"\"` unbinds)." },
                            },
                            "required": ["label", "url"],
                            "additionalProperties": false,
                        },
                    },
                },
                "required": ["contest_id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "list_training_submissions",
            "title": "List synced OJ training submissions",
            "description": "Read-only query over synced OJ submissions in `oj_sync.db` (enriched with workspace self-rated 1-5 difficulty), \
                with optional per-problem deduplication, unsolved-only filter, platform/verdict/tag/search/difficulty filters, and pagination.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "by_problem": { "type": "boolean", "description": "When true, deduplicate by problem (latest attempt, attempt count, solved status)." },
                    "unsolved_only": { "type": "boolean", "description": "When true, return only problems not yet solved." },
                    "platform": { "type": "string", "description": "Optional OJ platform ID filter (e.g. \"codeforces\", \"atcoder\")." },
                    "verdict": { "type": "string", "description": "Optional normalized verdict filter (e.g. \"AC\", \"WA\", \"TLE\")." },
                    "min_difficulty": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Optional minimum self-rated difficulty (1-5, inclusive)." },
                    "max_difficulty": { "type": "integer", "minimum": 1, "maximum": 5, "description": "Optional maximum self-rated difficulty (1-5, inclusive)." },
                    "tag": { "type": "string", "description": "Optional problem tag filter (case-insensitive)." },
                    "search": { "type": "string", "description": "Optional free-text search across problem key, title, and contest ID." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "Maximum number of rows to return (default 50, max 200)." },
                    "offset": { "type": "integer", "minimum": 0, "description": "Number of rows to skip for pagination (default 0)." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "list_upcoming_contests",
            "title": "List upcoming OJ contests",
            "description": "Read-only list of aggregated upcoming/running (and optionally finished) contests cached from synced OJ platforms in `oj_sync.db`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "platform": { "type": "string", "description": "Optional OJ platform ID filter (e.g. \"codeforces\", \"atcoder\")." },
                    "include_finished": { "type": "boolean", "description": "When true, include already finished contests (default false)." },
                },
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
    ])
}

fn package_tools() -> Value {
    json!([
        {
            "name": "inspect_package",
            "title": "Inspect problem package",
            "description": "Read-only overview of a problem's local package: file inventory (including interactor.cpp, \
                `grader`, `sample_grader`, and `grader_headers`), interactive/multi-run flags (`interactive`, `runs`), \
                OI `subtasks` summary & `total_score`, per-solution expectations (`score`, `subtasks`), statically expanded tests, \
                package content hash, static freshness status (not_a_package / verified_fresh / stale / unverified / failed), \
                dirty-input issues, latest build report, per-gate status, and dynamic next_steps. Never compiles or executes code.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "inspect_test_case",
            "title": "Inspect test case preview",
            "description": "Safely inspect one expanded test case's generator command, file size, line count, and bounded head/tail preview \
                without overflowing context. Read-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                    "test": { "type": ["string", "integer"], "description": "Test selector: 1-based test index or test name (e.g. \"sample-01\" or 1)." },
                    "head_lines": { "type": "integer", "minimum": 1, "description": "Maximum leading lines to include (default 20)." },
                    "tail_lines": { "type": "integer", "minimum": 1, "description": "Maximum trailing lines to include (default 20)." },
                },
                "required": ["id", "test"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "init_package",
            "title": "Initialize problem package scaffold",
            "description": "Scaffold a problem package inside an EXISTING problem directory problems/<id>/ (validator.cpp, \
                generators/gen_random.cpp, solutions/std.cpp, validator self-tests, and initial [[test]] / [solutions.std] \
                appended to problem.toml) without overwriting existing files. PREREQUISITE: `problems/<id>/problem.toml` MUST \
                already exist — call `write_problem` first to create the problem before calling `init_package`. \
                Supports optional `grader` (functional interactive grader scaffold under `grader/`), `sample_grader` (generates `grader/sample_grader.cpp`; \
                requires `grader: true`), `interactive` (generates interactor.cpp with flush/deadlock best practices; combinable with `grader` for dual-process), \
                `runs` (multi-run pass count >= 2), and `subtasks` (OI [[subtask]] scaffold). See MCP resource `xcpc://guides/package-workflow`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                    "grader": { "type": "boolean", "description": "Generate functional grader scaffold (`grader/grader.cpp`, `grader/<slug_ident>.h`, functional `std.cpp` and `wa.cpp`)." },
                    "sample_grader": { "type": "boolean", "description": "Also generate `grader/sample_grader.cpp` (requires `grader: true`)." },
                    "interactive": { "type": "boolean", "description": "Generate interactive problem scaffold (`interactor.cpp` + interactive `std.cpp`, or dual-process stub when combined with `grader: true`)." },
                    "runs": { "type": "integer", "minimum": 1, "description": "Optional multi-run communication pass count (`>= 2` writes `[package].runs = N`)." },
                    "subtasks": { "type": "boolean", "description": "Generate OI `[[subtask]]` scaffold in `problem.toml`." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "build_package",
            "title": "Build and verify problem package",
            "description": "Compile validator/interactor/checker/generators/solutions (auto-linking with `grader/grader.*` and `-I grader/` when present), \
                run self-tests, generate and validate tests, and execute the tests × solutions matrix (including interactive dual-pipe proxy with bounded `transcript`, \
                multi-run `runs`, and OI `subtasks` / per-solution `total_score` & `subtask_scores`). Supports mode \"debug\" (default, allows subset filtering via tests/solutions, \
                never issues verified=true), mode \"verify\" (full strict acceptance including `sample_grader_compile` gate when `grader/sample_grader.*` exists; issues verified=true \
                only when all hard gates pass), and mode \"sanitize\" (isolated ASan/UBSan undefined-behavior check with relaxed time limits that writes only sanitizer-report.json \
                and never overwrites report.json or verified status).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                    "mode": { "type": "string", "enum": ["debug", "verify", "sanitize"], "description": "Build mode: \"debug\" (default), \"verify\" (strict full acceptance), or \"sanitize\" (isolated ASan/UBSan UB check)." },
                    "tests": { "type": "array", "items": { "type": "string" }, "description": "Optional subset of tests (1-based index, name, or tag); debug/sanitize mode." },
                    "solutions": { "type": "array", "items": { "type": "string" }, "description": "Optional subset of solution names; debug/sanitize mode." },
                    "jobs": { "type": "integer", "minimum": 1, "description": "Optional parallel worker count override." },
                    "contest": { "type": "string", "description": "Optional contest ID: check under that contest's overridden time and memory limits (needed before freezing a contest that overrides limits)." },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "stress_package",
            "title": "Stress test problem package",
            "description": "Run bounded differential stress testing (supporting traditional, interactive, functional `grader/` linked, and multi-run packages) with a generator against std \
                and one or more target solutions. Saves the first counterexample to tests/stress-<n>.in without modifying problem.toml, and returns seed, \
                gen_cmd, truncated input/outputs, checker diagnostic, `grader`/`sample_grader`/`grader_headers`, and bounded interactive `transcript` when applicable.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Problem ID (slug under problems/)." },
                    "gen": { "type": "string", "description": "Generator name under generators/<name>.cpp." },
                    "args": { "type": "string", "description": "Generator arguments template ({i} or {seed} replaced by iteration number)." },
                    "solutions": { "type": "array", "items": { "type": "string" }, "description": "Target solution names to compare against std (default: all non-main solutions)." },
                    "max_iter": { "type": "integer", "minimum": 1, "description": "Maximum iterations to run (default 100)." },
                    "timeout": { "type": "integer", "minimum": 1, "description": "Time budget in seconds (default 30)." },
                },
                "required": ["id", "gen"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "audit_contest",
            "title": "Audit contest readiness",
            "description": "Read-only contest-wide readiness audit across all problems in a contest: verification freshness, time-limit safety margins \
                (std ratio & AC-vs-TLE margin), max test file sizes, cumulative std runtime, solution coverage, validator/checker self-tests, sanitizer \
                UB check status, xcpc-lint statement/editorial/sample/image counts, actionable risk flags, and next_steps. Safe under `--read-only`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Contest ID (directory name under contests/)." },
                    "fail_on": {
                        "type": "string",
                        "enum": ["none", "error", "warning"],
                        "description": "Optional CI failure policy threshold overriding contest and workspace [audit] config."
                    },
                    "strict": {
                        "type": "boolean",
                        "description": "Alias for fail_on=\"warning\" (cannot be combined with fail_on)."
                    },
                },
                "required": ["id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "run_external_solution",
            "title": "Run external tester solution(s)",
            "description": "Evaluate external C/C++ submission file(s) against a single problem (`target=\"problem\"`, using `path` or `paths`) or a \
                single-level / multi-tester directory against an entire contest (`target=\"contest\"`, using `path`). Compiles and executes strictly \
                in a temporary directory without modifying `solutions/` or `problem.toml`. Allowed under `--read-only` when `auto_build` is false.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": { "type": "string", "enum": ["problem", "contest"], "description": "Evaluate against a single problem or an entire contest." },
                    "id": { "type": "string", "description": "Problem ID or contest ID." },
                    "path": { "type": "string", "description": "Local absolute or workspace-relative path to a C/C++ file (for problem) or directory (for contest)." },
                    "paths": { "type": "array", "items": { "type": "string" }, "description": "Array of local C/C++ file paths (only when target is \"problem\")." },
                    "auto_build": { "type": "boolean", "description": "Automatically build missing test data in debug mode before running (default false; refused under --read-only)." },
                    "jobs": { "type": "integer", "minimum": 1, "description": "Optional parallel worker count when auto_build triggers a build." },
                },
                "required": ["target", "id"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "import_polygon",
            "title": "Import Polygon ZIP archive",
            "description": "Import a Polygon problem or contest `.zip` archive into the workspace. Auto-detects single problem \
                (`problem.xml`) vs contest (`contest.xml`), converts statements/samples/generators/validator/checker/solutions, \
                enforces Zip Slip and decompression limits, and refuses overwriting existing slugs. Accepts any local absolute or \
                workspace-relative `.zip` path (non-`.zip` paths are rejected before opening); all writes stay inside the workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "zip_path": { "type": "string", "description": "Local absolute or workspace-relative path to a Polygon `.zip` archive." },
                    "id": { "type": "string", "description": "Optional target problem slug or contest ID override." },
                    "group": { "type": "string", "description": "Optional persistent group name to assign to imported problem(s) (overrides auto-grouping)." },
                    "no_auto_group": { "type": "boolean", "description": "When true, disables automatic grouping by contest name for Polygon contest imports." },
                },
                "required": ["zip_path"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "export_oj_package",
            "title": "Export OJ package (DOMjudge / Hydro)",
            "description": "Export a strictly verified problem, contest, or batch of problems to minimal-set DOMjudge or Hydro ZIP package(s) inside the workspace. \
                Never compiles or executes C++ code; requires prior `build_package` with mode=\"verify\" unless `force` is true \
                (which still requires built testdata under `build/problems/<slug>/tests/`). Batch export (`target=\"problems\"`) confines output to `build/`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "format": { "type": "string", "enum": ["domjudge", "hydro"], "description": "Target OJ package format." },
                    "target": { "type": "string", "enum": ["problem", "contest", "problems"], "description": "Whether to export a single problem, an entire contest, or a batch of problems." },
                    "id": { "type": "string", "description": "Problem ID or contest ID (required when target is \"problem\" or \"contest\")." },
                    "ids": { "type": "array", "items": { "type": "string" }, "description": "Problem IDs (required when target is \"problems\")." },
                    "output": { "type": "string", "description": "Optional workspace-relative output path (`.zip` for problem, directory for contest or problems; batch export must stay inside `build/`)." },
                    "force": { "type": "boolean", "description": "Bypass strict verification check (default false; built testdata is still required)." },
                },
                "required": ["format", "target"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
        {
            "name": "import_xcpc_package",
            "title": "Import XCPC native package ZIP",
            "description": "Import a lossless XCPC Workstation native standard package (`.xcpc.zip` / `.zip` with `xcpc-package.toml`) for a single problem or an entire contest into the workspace. \
                Refuses on any ID conflict without partial writes; blocked in read-only workspaces.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "zip_path": { "type": "string", "description": "Local absolute or workspace-relative path to an XCPC `.zip` archive." },
                    "id": { "type": "string", "description": "Optional target problem slug or contest ID override." },
                    "group": { "type": "string", "description": "Optional persistent group name to assign to imported problem(s) (overrides auto-grouping)." },
                    "no_auto_group": { "type": "boolean", "description": "When true, disables automatic grouping by contest name for contest imports." },
                },
                "required": ["zip_path"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false },
        },
        {
            "name": "export_xcpc_package",
            "title": "Export XCPC native package ZIP",
            "description": "Export a problem, an entire contest (including contest templates, assets, referenced problems, and frozen snapshot), or a batch of problems to lossless source-only XCPC native `.xcpc.zip` package(s) inside the workspace. \
                Does not require prior strict verification and excludes `build/` artifacts. Batch export (`target=\"problems\"`) confines output to `build/`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "target": { "type": "string", "enum": ["problem", "contest", "problems"], "description": "Whether to export a single problem, an entire contest, or a batch of problems." },
                    "id": { "type": "string", "description": "Problem ID or contest ID (required when target is \"problem\" or \"contest\")." },
                    "ids": { "type": "array", "items": { "type": "string" }, "description": "Problem IDs (required when target is \"problems\")." },
                    "output": { "type": "string", "description": "Optional workspace-relative output path (`.zip` for problem/contest, directory inside `build/` for problems)." },
                },
                "required": ["target"],
                "additionalProperties": false,
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true },
        },
    ])
}
