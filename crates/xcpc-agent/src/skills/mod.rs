//! Three-tier Skills, Guides, `AGENTS.md` loader and compact System Prompt builder.

pub mod builtin;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use xcpc_storage::canonicalize_clean;

use crate::skills::builtin::{BUILTIN_SKILLS, BuiltinSkill};

/// Maximum bytes of `<workspace>/AGENTS.md` injected into the system prompt (32 KiB).
pub const MAX_AGENTS_MD_BYTES: usize = 32 * 1024;

/// Maximum bytes read from a disk skill or reference file (256 KiB).
const MAX_SKILL_FILE_BYTES: usize = 256 * 1024;

/// Discovery tier of a skill (higher priority overrides lower priority by name).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkillTier {
    /// `<workspace>/skills/<name>/SKILL.md` or `<workspace>/.agents/skills/<name>/SKILL.md`.
    Workspace,
    /// `<dataDir>/skills/<name>/SKILL.md`.
    UserGlobal,
    /// Compile-time embedded official XCPC skills.
    Builtin,
}

/// Errors produced while loading skills or reference documents.
#[derive(Debug, Error)]
pub enum SkillError {
    #[error("skill `{0}` not found")]
    NotFound(String),
    #[error("reference `{reference}` not found in skill `{skill}`{hint}")]
    ReferenceNotFound {
        skill: String,
        reference: String,
        hint: String,
    },
    #[error("invalid reference path `{0}`: escapes skill directory")]
    InvalidReferencePath(String),
    #[error("I/O error reading `{path}`: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
}

/// Lightweight metadata for a discovered skill (used for System Prompt & `/` menu).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSummary {
    pub name: String,
    pub description: String,
    pub tier: SkillTier,
    pub references: Vec<String>,
}

/// Loaded skill or sibling reference document returned by [`SkillRegistry::load_skill`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedSkill {
    pub name: String,
    pub description: String,
    pub tier: SkillTier,
    /// `None` when the main `SKILL.md` was loaded, or `Some(rel_path)` for a reference file.
    pub reference: Option<String>,
    /// Markdown body content.
    pub content: String,
    /// Known reference paths available under this skill.
    pub available_references: Vec<String>,
}

#[derive(Debug, Clone)]
enum SkillSource {
    Builtin(&'static BuiltinSkill),
    Disk { dir: PathBuf, skill_md: PathBuf },
}

#[derive(Debug, Clone)]
struct SkillEntry {
    name: String,
    description: String,
    tier: SkillTier,
    source: SkillSource,
    references: Vec<String>,
}

/// Three-tier skill registry combining workspace, user-global, and built-in embedded skills.
#[derive(Debug, Clone)]
pub struct SkillRegistry {
    entries: BTreeMap<String, SkillEntry>,
}

impl SkillRegistry {
    /// Discovers skills across all three tiers (high -> low priority):
    /// 1. Workspace: `<workspace>/skills/` then `<workspace>/.agents/skills/`
    /// 2. User global: `<data_dir>/skills/`
    /// 3. Built-in embedded official skills
    pub fn discover(workspace_root: Option<&Path>, data_dir: Option<&Path>) -> Self {
        let mut entries = BTreeMap::new();

        // Tier 3 (lowest): Built-in embedded skills.
        for builtin in BUILTIN_SKILLS {
            let parsed = parse_frontmatter(builtin.skill_md, builtin.name);
            let refs = builtin
                .references
                .iter()
                .map(|r| r.path.to_owned())
                .collect();
            entries.insert(
                parsed.name.clone(),
                SkillEntry {
                    name: parsed.name,
                    description: parsed.description,
                    tier: SkillTier::Builtin,
                    source: SkillSource::Builtin(builtin),
                    references: refs,
                },
            );
        }

        // Tier 2: User global `<dataDir>/skills/`.
        if let Some(dir) = data_dir {
            let skills_dir = dir.join("skills");
            scan_skills_dir(&skills_dir, SkillTier::UserGlobal, &mut entries);
        }

        // Tier 1 (highest): Workspace `.agents/skills/` then `skills/` (so `skills/` wins on tie).
        if let Some(ws) = workspace_root {
            let agents_skills = ws.join(".agents").join("skills");
            scan_skills_dir(&agents_skills, SkillTier::Workspace, &mut entries);

            let ws_skills = ws.join("skills");
            scan_skills_dir(&ws_skills, SkillTier::Workspace, &mut entries);
        }

        Self { entries }
    }

    /// Creates a registry containing only the compile-time built-in skills.
    pub fn builtin_only() -> Self {
        Self::discover(None, None)
    }

    /// Returns all visible skills sorted by name.
    pub fn list(&self) -> Vec<SkillSummary> {
        self.entries
            .values()
            .map(|e| SkillSummary {
                name: e.name.clone(),
                description: e.description.clone(),
                tier: e.tier,
                references: e.references.clone(),
            })
            .collect()
    }

    /// Returns metadata for a single skill by name.
    pub fn summary(&self, name: &str) -> Option<SkillSummary> {
        self.entries.get(name).map(|e| SkillSummary {
            name: e.name.clone(),
            description: e.description.clone(),
            tier: e.tier,
            references: e.references.clone(),
        })
    }

    /// Loads a skill's `SKILL.md` body, or a sibling reference file inside that skill.
    pub fn load_skill(
        &self,
        name: &str,
        reference: Option<&str>,
    ) -> Result<LoadedSkill, SkillError> {
        let entry = self
            .entries
            .get(name)
            .ok_or_else(|| SkillError::NotFound(name.to_owned()))?;

        match (&entry.source, reference) {
            (SkillSource::Builtin(b), None) => {
                let parsed = parse_frontmatter(b.skill_md, b.name);
                Ok(LoadedSkill {
                    name: entry.name.clone(),
                    description: entry.description.clone(),
                    tier: entry.tier,
                    reference: None,
                    content: parsed.body.to_owned(),
                    available_references: entry.references.clone(),
                })
            }
            (SkillSource::Builtin(b), Some(raw_ref)) => {
                let normalized = normalize_reference_path(raw_ref)?;
                // Allow sub-skills to reference `../mistake-taxonomy.md` cleanly when normalized.
                let found = b.references.iter().find(|r| r.path == normalized);
                let Some(ref_doc) = found else {
                    let hint = if entry.references.is_empty() {
                        String::new()
                    } else {
                        format!(" (available: {})", entry.references.join(", "))
                    };
                    return Err(SkillError::ReferenceNotFound {
                        skill: name.to_owned(),
                        reference: raw_ref.to_owned(),
                        hint,
                    });
                };
                Ok(LoadedSkill {
                    name: entry.name.clone(),
                    description: entry.description.clone(),
                    tier: entry.tier,
                    reference: Some(ref_doc.path.to_owned()),
                    content: ref_doc.content.to_owned(),
                    available_references: entry.references.clone(),
                })
            }
            (SkillSource::Disk { skill_md, .. }, None) => {
                let raw = read_capped_utf8(skill_md, MAX_SKILL_FILE_BYTES)?;
                let parsed = parse_frontmatter(&raw, &entry.name);
                Ok(LoadedSkill {
                    name: entry.name.clone(),
                    description: entry.description.clone(),
                    tier: entry.tier,
                    reference: None,
                    content: parsed.body.to_owned(),
                    available_references: entry.references.clone(),
                })
            }
            (SkillSource::Disk { dir, .. }, Some(raw_ref)) => {
                let normalized = normalize_reference_path(raw_ref)?;
                let canonical_dir = canonicalize_clean(dir).map_err(|source| SkillError::Io {
                    path: dir.display().to_string(),
                    source,
                })?;
                let candidate = canonical_dir.join(&normalized);
                if !candidate.exists() {
                    let hint = if entry.references.is_empty() {
                        String::new()
                    } else {
                        format!(" (available: {})", entry.references.join(", "))
                    };
                    return Err(SkillError::ReferenceNotFound {
                        skill: name.to_owned(),
                        reference: raw_ref.to_owned(),
                        hint,
                    });
                }
                let canonical_file =
                    canonicalize_clean(&candidate).map_err(|source| SkillError::Io {
                        path: candidate.display().to_string(),
                        source,
                    })?;
                if !canonical_file.starts_with(&canonical_dir) {
                    return Err(SkillError::InvalidReferencePath(raw_ref.to_owned()));
                }
                let content = read_capped_utf8(&canonical_file, MAX_SKILL_FILE_BYTES)?;
                Ok(LoadedSkill {
                    name: entry.name.clone(),
                    description: entry.description.clone(),
                    tier: entry.tier,
                    reference: Some(normalized),
                    content,
                    available_references: entry.references.clone(),
                })
            }
        }
    }
}

/// Parsed YAML frontmatter + body of a `SKILL.md` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSkillDoc<'a> {
    pub name: String,
    pub description: String,
    pub body: &'a str,
}

/// Parses optional YAML frontmatter (`--- ... ---`) for `name` and `description`.
pub fn parse_frontmatter<'a>(raw: &'a str, fallback_name: &str) -> ParsedSkillDoc<'a> {
    let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut name: Option<String> = None;
    let mut description: Option<String> = None;
    let mut body = trimmed;

    if let Some(after_open) = trimmed
        .strip_prefix("---\n")
        .or_else(|| trimmed.strip_prefix("---\r\n"))
    {
        // Find closing `---` on its own line.
        let mut offset = 0usize;
        let mut closing: Option<(usize, usize)> = None;
        for line in after_open.split_inclusive('\n') {
            let clean = line.trim_end_matches(['\r', '\n']);
            if clean == "---" {
                closing = Some((offset, offset + line.len()));
                break;
            }
            offset += line.len();
        }
        if let Some((fm_end, body_start)) = closing {
            let fm_block = &after_open[..fm_end];
            body = after_open[body_start..].trim_start_matches(['\r', '\n']);

            let mut current_multiline_key: Option<&str> = None;
            let mut multiline_buf = Vec::<String>::new();

            let flush_multiline =
                |key: Option<&str>,
                 buf: &mut Vec<String>,
                 name: &mut Option<String>,
                 description: &mut Option<String>| {
                    if let Some(k) = key {
                        let joined = buf.join(" ").trim().to_owned();
                        if !joined.is_empty() {
                            match k {
                                "name" => *name = Some(joined),
                                "description" => *description = Some(joined),
                                _ => {}
                            }
                        }
                        buf.clear();
                    }
                };

            for raw_line in fm_block.lines() {
                let line = raw_line.trim_end_matches('\r');
                if current_multiline_key.is_some()
                    && (line.starts_with(' ') || line.starts_with('\t') || line.trim().is_empty())
                {
                    let piece = line.trim();
                    if !piece.is_empty() {
                        multiline_buf.push(piece.to_owned());
                    }
                    continue;
                }
                flush_multiline(
                    current_multiline_key.take(),
                    &mut multiline_buf,
                    &mut name,
                    &mut description,
                );

                if let Some((k, v)) = line.split_once(':') {
                    let key = k.trim();
                    let val = v.trim();
                    if val == ">" || val == "|" || val == ">-" || val == "|-" {
                        if matches!(key, "name" | "description") {
                            current_multiline_key = Some(key);
                        }
                    } else {
                        let unquoted = unquote_yaml_scalar(val);
                        match key {
                            "name" if !unquoted.is_empty() => name = Some(unquoted),
                            "description" if !unquoted.is_empty() => description = Some(unquoted),
                            _ => {}
                        }
                    }
                }
            }
            flush_multiline(
                current_multiline_key.take(),
                &mut multiline_buf,
                &mut name,
                &mut description,
            );
        }
    }

    let final_name = name.unwrap_or_else(|| fallback_name.to_owned());
    let final_desc = description.unwrap_or_else(|| extract_fallback_description(body));

    ParsedSkillDoc {
        name: final_name,
        description: final_desc,
        body,
    }
}

fn unquote_yaml_scalar(s: &str) -> String {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s[1..s.len() - 1].to_owned()
    } else {
        s.to_owned()
    }
}

fn extract_fallback_description(body: &str) -> String {
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("---") {
            continue;
        }
        return truncate_one_line(trimmed, 140);
    }
    String::new()
}

fn truncate_one_line(text: &str, max_chars: usize) -> String {
    let single: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= max_chars {
        return single;
    }
    let mut out: String = single.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn normalize_reference_path(raw: &str) -> Result<String, SkillError> {
    let trimmed = raw.trim().replace('\\', "/");
    let stripped = trimmed.strip_prefix("./").unwrap_or(&trimmed);
    if stripped.is_empty() || stripped.starts_with('/') {
        return Err(SkillError::InvalidReferencePath(raw.to_owned()));
    }
    let mut parts = Vec::new();
    for comp in Path::new(stripped).components() {
        match comp {
            Component::Normal(p) => parts.push(p.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(SkillError::InvalidReferencePath(raw.to_owned()));
            }
        }
    }
    if parts.is_empty() {
        return Err(SkillError::InvalidReferencePath(raw.to_owned()));
    }
    Ok(parts.join("/"))
}

fn read_capped_utf8(path: &Path, max_bytes: usize) -> Result<String, SkillError> {
    let bytes = fs::read(path).map_err(|source| SkillError::Io {
        path: path.display().to_string(),
        source,
    })?;
    if bytes.len() <= max_bytes {
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        let mut end = max_bytes;
        while end > 0 && std::str::from_utf8(&bytes[..end]).is_err() {
            end -= 1;
        }
        let mut text = String::from_utf8_lossy(&bytes[..end]).into_owned();
        text.push_str(&format!(
            "\n\n[... truncated at {} bytes ({} bytes total) ...]",
            end,
            bytes.len()
        ));
        Ok(text)
    }
}

fn scan_skills_dir(dir: &Path, tier: SkillTier, out: &mut BTreeMap<String, SkillEntry>) {
    let Ok(canonical_base) = canonicalize_clean(dir) else {
        return;
    };
    let Ok(read_dir) = fs::read_dir(&canonical_base) else {
        return;
    };
    let mut children: Vec<PathBuf> = read_dir.flatten().map(|e| e.path()).collect();
    children.sort();

    for child in children {
        if !child.is_dir() {
            continue;
        }
        // Register `<dir>/<skill_dir>/SKILL.md`.
        try_register_disk_skill(&child, tier, out);

        // Also register 1-level nested sub-skills `<dir>/<parent>/<sub_skill>/SKILL.md`.
        if let Ok(sub_rd) = fs::read_dir(&child) {
            let mut sub_children: Vec<PathBuf> = sub_rd.flatten().map(|e| e.path()).collect();
            sub_children.sort();
            for sub in sub_children {
                if sub.is_dir() {
                    try_register_disk_skill(&sub, tier, out);
                }
            }
        }
    }
}

fn try_register_disk_skill(
    skill_dir: &Path,
    tier: SkillTier,
    out: &mut BTreeMap<String, SkillEntry>,
) {
    let skill_md = skill_dir.join("SKILL.md");
    if !skill_md.is_file() {
        return;
    }
    let Ok(raw) = read_capped_utf8(&skill_md, MAX_SKILL_FILE_BYTES) else {
        return;
    };
    let fallback_name = skill_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unnamed-skill");
    let parsed = parse_frontmatter(&raw, fallback_name);
    let references = collect_disk_references(skill_dir);

    out.insert(
        parsed.name.clone(),
        SkillEntry {
            name: parsed.name,
            description: parsed.description,
            tier,
            source: SkillSource::Disk {
                dir: skill_dir.to_path_buf(),
                skill_md,
            },
            references,
        },
    );
}

fn collect_disk_references(skill_dir: &Path) -> Vec<String> {
    let mut refs = Vec::new();
    collect_disk_references_rec(skill_dir, skill_dir, 0, &mut refs);
    refs.sort();
    refs
}

fn collect_disk_references_rec(root: &Path, current: &Path, depth: usize, out: &mut Vec<String>) {
    if depth > 2 {
        return;
    }
    let Ok(rd) = fs::read_dir(current) else {
        return;
    };
    for entry in rd.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_disk_references_rec(root, &path, depth + 1, out);
        } else if path.is_file()
            && path.extension().and_then(|e| e.to_str()) == Some("md")
            && let Ok(rel) = path.strip_prefix(root)
        {
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            if rel_str != "SKILL.md" {
                out.push(rel_str);
            }
        }
    }
}

/// Loaded `<workspace>/AGENTS.md` content (with optional 32 KiB truncation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedAgentsMd {
    pub content: String,
    pub total_bytes: usize,
    pub truncated: bool,
}

/// Loads `<workspace>/AGENTS.md` if present, verifying it stays inside `workspace_root`
/// and capping the injected content at [`MAX_AGENTS_MD_BYTES`] (32 KiB) with a clear note.
pub fn load_workspace_agents_md(
    workspace_root: &Path,
) -> Result<Option<LoadedAgentsMd>, SkillError> {
    let canonical_ws = canonicalize_clean(workspace_root).map_err(|source| SkillError::Io {
        path: workspace_root.display().to_string(),
        source,
    })?;
    let candidate = canonical_ws.join("AGENTS.md");
    if !candidate.exists() {
        return Ok(None);
    }
    let canonical_file = canonicalize_clean(&candidate).map_err(|source| SkillError::Io {
        path: candidate.display().to_string(),
        source,
    })?;
    if !canonical_file.starts_with(&canonical_ws) {
        return Err(SkillError::InvalidReferencePath("AGENTS.md".to_owned()));
    }
    if !canonical_file.is_file() {
        return Ok(None);
    }
    let bytes = fs::read(&canonical_file).map_err(|source| SkillError::Io {
        path: canonical_file.display().to_string(),
        source,
    })?;
    let total_bytes = bytes.len();
    if total_bytes <= MAX_AGENTS_MD_BYTES {
        let content = String::from_utf8_lossy(&bytes).into_owned();
        return Ok(Some(LoadedAgentsMd {
            content,
            total_bytes,
            truncated: false,
        }));
    }

    // Truncate cleanly on a UTF-8 boundary, preferring a newline near the cap.
    let mut end = MAX_AGENTS_MD_BYTES;
    while end > 0 && std::str::from_utf8(&bytes[..end]).is_err() {
        end -= 1;
    }
    let slice = &bytes[..end];
    let cut = slice
        .iter()
        .rposition(|&b| b == b'\n')
        .filter(|&pos| pos >= MAX_AGENTS_MD_BYTES.saturating_sub(1024))
        .unwrap_or(end);
    let mut content = String::from_utf8_lossy(&bytes[..cut]).into_owned();
    content.push_str(&format!(
        "\n\n[... AGENTS.md truncated at {} bytes (32 KiB cap; {} bytes total). Use `read` on `AGENTS.md` with `offset` to inspect remaining sections. ...]",
        cut, total_bytes
    ));
    Ok(Some(LoadedAgentsMd {
        content,
        total_bytes,
        truncated: true,
    }))
}

/// Inputs for building the compact System Prompt.
#[derive(Debug, Clone, Default)]
pub struct SystemPromptOptions {
    /// Whether a workspace is currently open.
    pub workspace_open: bool,
    /// Human-readable workspace label (e.g. directory name), if open.
    pub workspace_label: Option<String>,
    /// Whether the practice root directory is enabled.
    pub practice_root_enabled: bool,
    /// Whether the session is running in read-only `Ask` mode.
    pub read_only: bool,
    /// Compact `xcpc` gateway action group index (provided by the dispatcher).
    pub xcpc_group_index: String,
    /// Optional `<workspace>/AGENTS.md` content (already capped at 32 KiB).
    pub workspace_agents_md: Option<String>,
}

/// Builds a compact (~1,000 token base) System Prompt for the XCPC built-in AI Agent.
///
/// Includes:
/// 1. Core role & 6-tool progressive-disclosure workflow
/// 2. Workstation directory conventions & critical statement/guard rules
/// 3. Lightweight environment context (workspace open/label, practice root, mode)
/// 4. Visible Skills index (name + 1-line description) & built-in guides list
/// 5. `xcpc` gateway action group index
/// 6. Optional `<workspace>/AGENTS.md` instructions
pub fn build_system_prompt(registry: &SkillRegistry, opts: &SystemPromptOptions) -> String {
    let mut out = String::with_capacity(4096);

    out.push_str(
        "You are the built-in AI assistant inside XCPC Workstation.\n\
         Use the 6 fixed tools (`read`, `write`, `edit`, `list`, `load_skill`, `xcpc`) directly and concisely.\n\
         - Never assume unseen file contents; inspect with `list`/`read` first.\n\
         - Prefer `edit` over `write` for targeted changes to existing files.\n\
         - Call `load_skill` before complex workflows or unfamiliar `xcpc` actions to load full guides or parameter schemas.\n\
         - No arbitrary shell/bash is available; use `xcpc` domain actions for compilation, judging, stress testing, and rendering.\n\n",
    );

    out.push_str(
        "## Workspace Conventions\n\
         - `problems/<id>/`: `problem.toml`, `statement.md` (or `statement.{zh,en}.md`), `samples/01.{in,ans}`, `editorial.md`, optional package files. Never put `# Title` H1 or inline sample code blocks in `statement*.md`; never write training status into `problem.toml`.\n\
         - `contests/<id>/contest.toml`: live problem references & metadata overrides. Frozen or archived contests (`contests/<id>/`) and TRDs (`trds/<id>/`) are strictly read-only.\n\
         - `snippets/<id>/`, `trds/<id>/`, `training/`, `notes/`, and optional `practice/` root (`@practice/...`).\n\
         - `.git/` is never writable.\n\n",
    );

    out.push_str("## Environment\n");
    if opts.workspace_open {
        let label = opts.workspace_label.as_deref().unwrap_or("workspace");
        out.push_str(&format!("- Workspace: open ({label})\n"));
    } else {
        out.push_str("- Workspace: none (read-only browse / global context)\n");
    }
    out.push_str(&format!(
        "- Practice root: {}\n",
        if opts.practice_root_enabled {
            "enabled (`@practice/...`)"
        } else {
            "not configured"
        }
    ));
    out.push_str(&format!(
        "- Mode: {}\n\n",
        if opts.read_only {
            "Ask (read-only — write/edit and mutating xcpc actions are blocked)"
        } else {
            "Agent (read-write within sandbox)"
        }
    ));

    out.push_str("## Skills & Guides (`load_skill`)\n");
    for skill in registry.list() {
        let summary = truncate_one_line(&skill.description, 100);
        out.push_str(&format!("- `{}`: {}\n", skill.name, summary));
    }
    out.push_str(
        "- Built-in guides (`load_skill(name: \"xcpc://guides/<slug>\")`): \
         `statement-format`, `problem-toml`, `package-workflow`, `contest-and-templates`, `training-and-vp`.\n\
         - For `xcpc` parameter schemas, call `load_skill(xcpc_group: \"<group>\")`.\n",
    );

    let group_index = opts.xcpc_group_index.trim();
    if !group_index.is_empty() {
        out.push_str("\n## `xcpc` Gateway Action Groups\n");
        out.push_str(group_index);
        out.push('\n');
    }

    if opts.workspace_open
        && let Some(agents_md) = opts.workspace_agents_md.as_deref()
        && !agents_md.trim().is_empty()
    {
        out.push_str("\n## Workspace Instructions (`AGENTS.md`)\n");
        out.push_str(agents_md.trim());
        out.push('\n');
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn embeds_all_official_skills_and_references() {
        let reg = SkillRegistry::builtin_only();
        let names: Vec<String> = reg.list().into_iter().map(|s| s.name).collect();
        for expected in [
            "xcpc-problem-creator",
            "xcpc-judge-validator",
            "xcpc-solutions-tutorial",
            "xcpc-wrong-gen",
            "xcpc-training-review",
            "xcpc-trd-curator",
            "xcpc-plugin-creator",
        ] {
            assert!(
                names.iter().any(|n| n == expected),
                "missing built-in skill {expected}; got {names:?}"
            );
            let loaded = reg.load_skill(expected, None).unwrap();
            assert!(!loaded.description.is_empty());
            assert!(!loaded.content.is_empty());
            assert_eq!(loaded.tier, SkillTier::Builtin);
        }

        // Sibling & sub-skill references under xcpc-problem-creator
        for ref_path in [
            "mistake-taxonomy.md",
            "./mistake-taxonomy.md",
            "judge-validator/SKILL.md",
            "solutions-tutorial/SKILL.md",
            "wrong-gen/SKILL.md",
        ] {
            let loaded = reg
                .load_skill("xcpc-problem-creator", Some(ref_path))
                .unwrap();
            assert!(!loaded.content.is_empty());
            assert!(loaded.reference.is_some());
        }

        // Sub-skill reference to mistake-taxonomy.md
        let loaded = reg
            .load_skill("xcpc-wrong-gen", Some("mistake-taxonomy.md"))
            .unwrap();
        assert!(loaded.content.contains("mistake") || loaded.content.contains("wrong-gen"));
    }

    #[test]
    fn three_tier_override_priority() {
        let ws = tempdir().unwrap();
        let data = tempdir().unwrap();

        // Tier 2 (user global) overrides built-in xcpc-trd-curator and adds custom-global.
        let global_trd = data.path().join("skills/xcpc-trd-curator");
        fs::create_dir_all(&global_trd).unwrap();
        fs::write(
            global_trd.join("SKILL.md"),
            "---\nname: xcpc-trd-curator\ndescription: Global TRD override\n---\nGlobal body\n",
        )
        .unwrap();
        let global_custom = data.path().join("skills/custom-global");
        fs::create_dir_all(&global_custom).unwrap();
        fs::write(
            global_custom.join("SKILL.md"),
            "---\nname: custom-global\ndescription: From global\n---\nGlobal custom\n",
        )
        .unwrap();

        // Tier 1a (.agents/skills) overrides user global custom-global.
        let agents_custom = ws.path().join(".agents/skills/custom-global");
        fs::create_dir_all(&agents_custom).unwrap();
        fs::write(
            agents_custom.join("SKILL.md"),
            "---\nname: custom-global\ndescription: From .agents/skills\n---\nAgents body\n",
        )
        .unwrap();

        // Tier 1b (<workspace>/skills) overrides .agents/skills and built-in.
        let ws_trd = ws.path().join("skills/xcpc-trd-curator");
        fs::create_dir_all(&ws_trd).unwrap();
        fs::write(
            ws_trd.join("SKILL.md"),
            "---\nname: xcpc-trd-curator\ndescription: Workspace TRD override\n---\nWorkspace body\n",
        )
        .unwrap();
        fs::write(ws_trd.join("extra-ref.md"), "# Extra Reference\nHello\n").unwrap();

        let reg = SkillRegistry::discover(Some(ws.path()), Some(data.path()));

        let trd = reg.load_skill("xcpc-trd-curator", None).unwrap();
        assert_eq!(trd.tier, SkillTier::Workspace);
        assert_eq!(trd.description, "Workspace TRD override");
        assert!(trd.content.contains("Workspace body"));

        let trd_ref = reg
            .load_skill("xcpc-trd-curator", Some("extra-ref.md"))
            .unwrap();
        assert!(trd_ref.content.contains("Extra Reference"));

        // Reference path traversal must be rejected.
        assert!(matches!(
            reg.load_skill("xcpc-trd-curator", Some("../outside.md")),
            Err(SkillError::InvalidReferencePath(_))
        ));

        let custom = reg.load_skill("custom-global", None).unwrap();
        assert_eq!(custom.tier, SkillTier::Workspace);
        assert!(custom.content.contains("Agents body"));

        // Unoverridden built-in remains Builtin tier.
        let review = reg.load_skill("xcpc-training-review", None).unwrap();
        assert_eq!(review.tier, SkillTier::Builtin);
    }

    #[test]
    fn agents_md_loading_and_32kib_cap() {
        let ws = tempdir().unwrap();
        assert!(load_workspace_agents_md(ws.path()).unwrap().is_none());

        // Small AGENTS.md
        fs::write(ws.path().join("AGENTS.md"), "# Rules\nBe concise.\n").unwrap();
        let small = load_workspace_agents_md(ws.path()).unwrap().unwrap();
        assert!(!small.truncated);
        assert!(small.content.contains("Be concise."));

        // Oversized AGENTS.md (> 32 KiB)
        let big = "line of workspace instructions\n".repeat(2000); // ~62 KiB
        assert!(big.len() > MAX_AGENTS_MD_BYTES);
        fs::write(ws.path().join("AGENTS.md"), &big).unwrap();
        let loaded = load_workspace_agents_md(ws.path()).unwrap().unwrap();
        assert!(loaded.truncated);
        assert_eq!(loaded.total_bytes, big.len());
        assert!(loaded.content.contains("truncated at"));
        assert!(loaded.content.len() <= MAX_AGENTS_MD_BYTES + 256);
    }

    #[test]
    fn system_prompt_is_compact_and_injects_agents_md_only_when_workspace_open() {
        let reg = SkillRegistry::builtin_only();
        let base_prompt = build_system_prompt(
            &reg,
            &SystemPromptOptions {
                workspace_open: true,
                workspace_label: Some("icpc-2026".to_owned()),
                practice_root_enabled: true,
                read_only: false,
                xcpc_group_index: "- problems: get_problem, write_problem, list_problems\n\
                                   - package: init_package, build_package, stress_package\n\
                                   - practice: run_practice, stress_practice"
                    .to_owned(),
                workspace_agents_md: None,
            },
        );

        // Compactness check: base prompt should stay well under ~1,500 tokens (~5,000 bytes).
        assert!(
            base_prompt.len() < 5000,
            "base system prompt too large: {} bytes",
            base_prompt.len()
        );
        assert!(base_prompt.contains("xcpc-problem-creator"));
        assert!(base_prompt.contains("icpc-2026"));
        assert!(base_prompt.contains("run_practice"));

        // AGENTS.md is injected when workspace_open = true, omitted when workspace_open = false.
        let with_agents = build_system_prompt(
            &reg,
            &SystemPromptOptions {
                workspace_open: true,
                workspace_agents_md: Some("Use C++20 everywhere.".to_owned()),
                ..Default::default()
            },
        );
        assert!(with_agents.contains("Use C++20 everywhere."));

        let without_ws = build_system_prompt(
            &reg,
            &SystemPromptOptions {
                workspace_open: false,
                workspace_agents_md: Some("Should not appear.".to_owned()),
                ..Default::default()
            },
        );
        assert!(!without_ws.contains("Should not appear."));
    }
}
