//! Typed JavaScript-facing DTOs (`#[derive(JsObject)]`) for the Practice Workbench,
//! Practice Settings, Judge/Run/Stress, and Competitive Companion receiver.
//!
//! Reflected directly into `.nsh/types/xcpc-workstation/native.d.ts` by `nsh check`.
//! Rust `i64`/`u64`/`usize` timestamps and counters are converted to `f64`/`u32`
//! at this boundary, matching `crates/xcpc-app/src/types.rs`.

use std::collections::BTreeMap;

#[cfg(feature = "nsh")]
use nsh_core::element::{JsHost, JsIn, JsOwned, JsValue, PropError, TsTypes};
use xcpc_domain::Patch;
use xcpc_judge::{
    DiffKind, DiffLine, PracticeCaseResult, PracticeCaseVerdict, PracticeCounterexample,
    PracticeRunReport, PracticeStressReport,
};
use xcpc_storage::{PracticeConfig, PracticeMeta};

use crate::companion::{CompanionEvent, CompanionPortStatus, CompanionProblem, CompanionStatus};
use crate::env_settings_types::CompileFailureJs;
use crate::practice_bench::{
    BenchDetail, BenchSample, BenchSibling, BenchSource, LocalPracticeEntry, LocalPracticeList,
    PracticeBundle, PracticeMetaPatch, PracticeNewResult, PracticeOpenRequest,
    PracticeSettingsView, PracticeSourcePreview,
};
use crate::types::DetectedCompilerJs;
#[cfg(feature = "nsh")]
use crate::types::{read_opt_field, read_patch_field, write_opt_field, write_patch_field};

fn u32_sat(v: usize) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

// ---- Practice Settings & Path Preview --------------------------------------------------

/// User-configurable practice settings passed to/from `practice_settings` & `set_practice_settings`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeConfigJs {
    #[cfg_attr(feature = "nsh", prop(default))]
    pub root_dir: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub path_template_contest: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub path_template_single: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub path_template_vp: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub source_file_template: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub platform_aliases: BTreeMap<String, String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub skeleton_default: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub skeleton_by_platform: BTreeMap<String, String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub companion_enabled: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub companion_ports: Vec<u32>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub companion_action: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub editor_preset: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub editor_command: String,
}

impl From<PracticeConfig> for PracticeConfigJs {
    fn from(c: PracticeConfig) -> Self {
        Self {
            root_dir: c.root_dir,
            path_template_contest: c.path_template_contest,
            path_template_single: c.path_template_single,
            path_template_vp: c.path_template_vp,
            source_file_template: c.source_file_template,
            platform_aliases: c.platform_aliases,
            skeleton_default: c.skeleton_default,
            skeleton_by_platform: c.skeleton_by_platform,
            companion_enabled: c.companion_enabled,
            companion_ports: c.companion_ports.into_iter().map(u32::from).collect(),
            companion_action: c.companion_action,
            editor_preset: c.editor_preset,
            editor_command: c.editor_command,
        }
    }
}

impl From<PracticeConfigJs> for PracticeConfig {
    fn from(c: PracticeConfigJs) -> Self {
        let def = PracticeConfig::default();
        Self {
            root_dir: c.root_dir,
            path_template_contest: if c.path_template_contest.is_empty() {
                def.path_template_contest
            } else {
                c.path_template_contest
            },
            path_template_single: if c.path_template_single.is_empty() {
                def.path_template_single
            } else {
                c.path_template_single
            },
            path_template_vp: if c.path_template_vp.is_empty() {
                def.path_template_vp
            } else {
                c.path_template_vp
            },
            source_file_template: c.source_file_template,
            platform_aliases: c.platform_aliases,
            skeleton_default: c.skeleton_default,
            skeleton_by_platform: c.skeleton_by_platform,
            companion_enabled: c.companion_enabled,
            companion_ports: c
                .companion_ports
                .into_iter()
                .filter_map(|p| u16::try_from(p).ok())
                .collect(),
            companion_action: c.companion_action,
            editor_preset: if c.editor_preset.is_empty() {
                def.editor_preset
            } else {
                c.editor_preset
            },
            editor_command: c.editor_command,
        }
    }
}

/// The effective practice settings, root, and template resolution metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeSettingsViewJs {
    pub config: PracticeConfigJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub root: Option<String>,
    pub custom_template: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub template_path: Option<String>,
    /// `"workspace"`, `"global"`, or `"builtin"`.
    pub template_scope: String,
}

impl From<PracticeSettingsView> for PracticeSettingsViewJs {
    fn from(v: PracticeSettingsView) -> Self {
        Self {
            config: PracticeConfigJs::from(v.config),
            root: v.root.map(|p| p.to_string_lossy().into_owned()),
            custom_template: v.custom_template,
            template_path: v.template_path.map(|p| p.to_string_lossy().into_owned()),
            template_scope: v.template_scope,
        }
    }
}

/// Result of `practice_settings`, `set_practice_settings`, and `practice_template_reset`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeSettingsResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub settings: Option<PracticeSettingsViewJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PracticeSettingsResultJs {
    pub fn ok(settings: PracticeSettingsViewJs) -> Self {
        Self {
            ok: true,
            settings: Some(settings),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            settings: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Request input for `practice_path_preview`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticePathPreviewRequestJs {
    #[cfg_attr(feature = "nsh", prop(default))]
    pub path_template_contest: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub path_template_single: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub path_template_vp: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub source_file_template: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub platform_aliases: Option<BTreeMap<String, String>>,
}

/// One path template preview item (`contest`, `single`, or `vp`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticePathPreviewEntryJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub path: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Source filename template preview item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeSourceFilePreviewJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub file: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

/// Full path & source filename preview payload returned by `practice_path_preview`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticePathPreviewReportJs {
    pub contest: PracticePathPreviewEntryJs,
    pub single: PracticePathPreviewEntryJs,
    pub vp: PracticePathPreviewEntryJs,
    pub source_file: PracticeSourceFilePreviewJs,
    pub valid: bool,
}

/// Result of `practice_path_preview`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticePathPreviewResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<PracticePathPreviewReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PracticePathPreviewResultJs {
    pub fn ok(report: PracticePathPreviewReportJs) -> Self {
        Self {
            ok: true,
            report: Some(report),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            report: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

// ---- Competitive Companion -------------------------------------------------------------

/// One bound (or failed) Competitive Companion HTTP port.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CompanionPortStatusJs {
    pub port: u32,
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
}

impl From<CompanionPortStatus> for CompanionPortStatusJs {
    fn from(p: CompanionPortStatus) -> Self {
        Self {
            port: u32::from(p.port),
            ok: p.ok,
            error: p.error,
        }
    }
}

/// Competitive Companion receiver status returned by `companion_sync`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CompanionStatusJs {
    pub running: bool,
    pub ports: Vec<CompanionPortStatusJs>,
}

impl From<CompanionStatus> for CompanionStatusJs {
    fn from(s: CompanionStatus) -> Self {
        Self {
            running: s.running,
            ports: s
                .ports
                .into_iter()
                .map(CompanionPortStatusJs::from)
                .collect(),
        }
    }
}

/// One received problem inside a `CompanionEventJs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CompanionProblemJs {
    pub dir: String,
    pub rel_path: String,
    pub title: String,
    pub problem_key: String,
    pub group: String,
    pub created: bool,
}

impl From<CompanionProblem> for CompanionProblemJs {
    fn from(p: CompanionProblem) -> Self {
        Self {
            dir: p.dir.to_string_lossy().into_owned(),
            rel_path: p.rel_path,
            title: p.title,
            problem_key: p.problem_key,
            group: p.group,
            created: p.created,
        }
    }
}

/// Event emitted by the Competitive Companion receiver (`next_companion_event`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CompanionEventJs {
    /// `"received"` or `"failed"`.
    pub kind: String,
    pub problems: Vec<CompanionProblemJs>,
    pub batch: bool,
    pub group: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub message: Option<String>,
}

impl From<CompanionEvent> for CompanionEventJs {
    fn from(ev: CompanionEvent) -> Self {
        match ev {
            CompanionEvent::Received {
                problems,
                batch,
                group,
            } => Self {
                kind: "received".to_owned(),
                problems: problems.into_iter().map(CompanionProblemJs::from).collect(),
                batch,
                group,
                title: None,
                message: None,
            },
            CompanionEvent::Failed { title, message } => Self {
                kind: "failed".to_owned(),
                problems: Vec::new(),
                batch: false,
                group: String::new(),
                title: Some(title),
                message: Some(message),
            },
        }
    }
}

// ---- Practice Workbench Entries, Detail, Samples, Meta & Actions -----------------------

/// Metadata stored in `<problem_dir>/meta.toml`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeMetaJs {
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub url: Option<String>,
    pub platform: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub contest: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub index: Option<String>,
    pub problem_key: String,
    pub time_limit_ms: u32,
    pub memory_limit_mb: u32,
    pub checker: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source_file: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub cpp_std: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub define_local: Option<bool>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub extra_flags: Option<Vec<String>>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub use_pch: Option<bool>,
    pub elapsed_seconds: f64,
    pub created_at: String,
    pub updated_at: String,
}

impl From<PracticeMeta> for PracticeMetaJs {
    fn from(m: PracticeMeta) -> Self {
        Self {
            title: m.title,
            url: m.url,
            platform: m.platform,
            contest: m.contest,
            index: m.index,
            problem_key: m.problem_key,
            time_limit_ms: m.time_limit_ms,
            memory_limit_mb: m.memory_limit_mb,
            checker: m.checker,
            source_file: m.source_file,
            cpp_std: m.cpp_std,
            define_local: m.define_local,
            extra_flags: m.extra_flags,
            use_pch: m.use_pch,
            elapsed_seconds: m.elapsed_seconds as f64,
            created_at: m.created_at,
            updated_at: m.updated_at,
        }
    }
}

/// Result of `practice_update_meta`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeMetaResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub meta: Option<PracticeMetaJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PracticeMetaResultJs {
    pub fn ok(meta: PracticeMetaJs) -> Self {
        Self {
            ok: true,
            meta: Some(meta),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            meta: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// One local practice problem directory plus its `training/logs.jsonl` identity key.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct LocalPracticeEntryJs {
    pub dir: String,
    pub rel_path: String,
    pub group: String,
    pub meta: PracticeMetaJs,
    pub sample_count: u32,
    pub source_file: String,
    pub has_main_cpp: bool,
    pub main_cpp_created: bool,
    pub has_stress: bool,
    pub log_key: String,
}

impl From<LocalPracticeEntry> for LocalPracticeEntryJs {
    fn from(e: LocalPracticeEntry) -> Self {
        Self {
            dir: e.entry.dir.to_string_lossy().into_owned(),
            rel_path: e.entry.rel_path,
            group: e.entry.group,
            meta: PracticeMetaJs::from(e.entry.meta),
            sample_count: u32_sat(e.entry.sample_count),
            source_file: e.entry.source_file,
            has_main_cpp: e.entry.has_main_cpp,
            main_cpp_created: e.entry.main_cpp_created,
            has_stress: e.entry.has_stress,
            log_key: e.log_key,
        }
    }
}

/// Local practice problems list payload returned by `practice_local_list`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct LocalPracticeListJs {
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub root: Option<String>,
    pub problems: Vec<LocalPracticeEntryJs>,
}

impl From<LocalPracticeList> for LocalPracticeListJs {
    fn from(l: LocalPracticeList) -> Self {
        Self {
            root: l.root.map(|p| p.to_string_lossy().into_owned()),
            problems: l
                .problems
                .into_iter()
                .map(LocalPracticeEntryJs::from)
                .collect(),
        }
    }
}

/// Result of `practice_local_list`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct LocalPracticeListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub list: Option<LocalPracticeListJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl LocalPracticeListResultJs {
    pub fn ok(list: LocalPracticeListJs) -> Self {
        Self {
            ok: true,
            list: Some(list),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            list: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// One sample case in the practice workbench.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BenchSampleJs {
    pub name: String,
    pub input: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub expected: Option<String>,
}

impl From<BenchSample> for BenchSampleJs {
    fn from(s: BenchSample) -> Self {
        Self {
            name: s.name,
            input: s.input,
            expected: s.expected,
        }
    }
}

/// `main.cpp` text and content hash for external-edit detection.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BenchSourceJs {
    pub text: String,
    pub hash: String,
}

impl From<BenchSource> for BenchSourceJs {
    fn from(s: BenchSource) -> Self {
        Self {
            text: s.text,
            hash: s.hash,
        }
    }
}

/// One sibling problem in the same contest as the open practice problem.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BenchSiblingJs {
    pub dir: String,
    pub index: String,
    pub title: String,
    pub log_key: String,
}

impl From<BenchSibling> for BenchSiblingJs {
    fn from(s: BenchSibling) -> Self {
        Self {
            dir: s.dir.to_string_lossy().into_owned(),
            index: s.index,
            title: s.title,
            log_key: s.log_key,
        }
    }
}

/// Full workbench detail for one practice problem directory.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BenchDetailJs {
    pub dir: String,
    pub rel_path: String,
    pub group: String,
    pub meta: PracticeMetaJs,
    pub sample_count: u32,
    pub source_file: String,
    pub has_main_cpp: bool,
    pub main_cpp_created: bool,
    pub has_stress: bool,
    pub log_key: String,
    pub samples: Vec<BenchSampleJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source: Option<BenchSourceJs>,
    pub has_brute: bool,
    pub has_gen: bool,
    pub siblings: Vec<BenchSiblingJs>,
}

impl From<BenchDetail> for BenchDetailJs {
    fn from(d: BenchDetail) -> Self {
        Self {
            dir: d.entry.entry.dir.to_string_lossy().into_owned(),
            rel_path: d.entry.entry.rel_path,
            group: d.entry.entry.group,
            meta: PracticeMetaJs::from(d.entry.entry.meta),
            sample_count: u32_sat(d.entry.entry.sample_count),
            source_file: d.entry.entry.source_file,
            has_main_cpp: d.entry.entry.has_main_cpp,
            main_cpp_created: d.entry.entry.main_cpp_created,
            has_stress: d.entry.entry.has_stress,
            log_key: d.entry.log_key,
            samples: d.samples.into_iter().map(BenchSampleJs::from).collect(),
            source: d.source.map(BenchSourceJs::from),
            has_brute: d.has_brute,
            has_gen: d.has_gen,
            siblings: d.siblings.into_iter().map(BenchSiblingJs::from).collect(),
        }
    }
}

/// Result of `practice_open`, `practice_detail`, `practice_save_sample`, `practice_delete_sample`,
/// `practice_stress_init`, and `practice_save_stress_sample`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BenchDetailResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub detail: Option<BenchDetailJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BenchDetailResultJs {
    pub fn ok(detail: BenchDetailJs) -> Self {
        Self {
            ok: true,
            detail: Some(detail),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            detail: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Read-only inline source preview returned by `practice_read_source`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeSourcePreviewJs {
    pub exists: bool,
    pub file_name: String,
    pub code: String,
    pub total_lines: u32,
    pub truncated: bool,
}

impl From<PracticeSourcePreview> for PracticeSourcePreviewJs {
    fn from(p: PracticeSourcePreview) -> Self {
        Self {
            exists: p.exists,
            file_name: p.file_name,
            code: p.code,
            total_lines: u32_sat(p.total_lines),
            truncated: p.truncated,
        }
    }
}

/// Result of `practice_read_source`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeSourcePreviewResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub preview: Option<PracticeSourcePreviewJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PracticeSourcePreviewResultJs {
    pub fn ok(preview: PracticeSourcePreviewJs) -> Self {
        Self {
            ok: true,
            preview: Some(preview),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            preview: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Created problem folder and training log key returned by `practice_new`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeNewDataJs {
    pub dir: String,
    pub log_key: String,
}

impl From<PracticeNewResult> for PracticeNewDataJs {
    fn from(r: PracticeNewResult) -> Self {
        Self {
            dir: r.dir.to_string_lossy().into_owned(),
            log_key: r.log_key,
        }
    }
}

/// Result of `practice_new`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeNewResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data: Option<PracticeNewDataJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PracticeNewResultJs {
    pub fn ok(data: PracticeNewDataJs) -> Self {
        Self {
            ok: true,
            data: Some(data),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            data: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Request input for `practice_open`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeOpenRequestJs {
    pub target: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub title: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub url: Option<String>,
}

impl From<PracticeOpenRequestJs> for PracticeOpenRequest {
    fn from(r: PracticeOpenRequestJs) -> Self {
        Self {
            target: r.target,
            title: r.title,
            url: r.url,
        }
    }
}

/// Partial update for `<problem_dir>/meta.toml` (`practice_update_meta`).
///
/// Clearable compile-override fields (`cpp_std`, `define_local`, `extra_flags`,
/// `extra_flags_raw`, `use_pch`) use tri-state semantics: omitting (`undefined`) leaves
/// the field untouched, passing `null` clears it, and passing a value sets it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PracticeMetaPatchJs {
    pub checker: Option<String>,
    pub time_limit_ms: Option<u32>,
    pub memory_limit_mb: Option<u32>,
    pub elapsed_seconds: Option<f64>,
    pub cpp_std: Patch<String>,
    pub define_local: Patch<bool>,
    pub extra_flags: Patch<Vec<String>>,
    pub extra_flags_raw: Patch<String>,
    pub use_pch: Patch<bool>,
    pub clear_compile_overrides: Option<bool>,
}

fn patch_to_opt_opt<T>(p: Patch<T>) -> Option<Option<T>> {
    match p {
        Patch::Keep => None,
        Patch::Clear => Some(None),
        Patch::Set(v) => Some(Some(v)),
    }
}

impl From<PracticeMetaPatchJs> for PracticeMetaPatch {
    fn from(p: PracticeMetaPatchJs) -> Self {
        Self {
            checker: p.checker,
            time_limit_ms: p.time_limit_ms,
            memory_limit_mb: p.memory_limit_mb,
            elapsed_seconds: p.elapsed_seconds.map(|s| s.max(0.0) as u64),
            cpp_std: patch_to_opt_opt(p.cpp_std),
            define_local: patch_to_opt_opt(p.define_local),
            extra_flags: patch_to_opt_opt(p.extra_flags),
            extra_flags_raw: patch_to_opt_opt(p.extra_flags_raw),
            use_pch: patch_to_opt_opt(p.use_pch),
            clear_compile_overrides: p.clear_compile_overrides,
        }
    }
}

#[cfg(feature = "nsh")]
impl JsValue for PracticeMetaPatchJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("PracticeMetaPatchJs", |_| {
            "/** Partial update for practice `meta.toml`. Omitting a nullable compile override leaves it untouched; passing `null` clears it. */\n\
export interface PracticeMetaPatchJs {\n  \
  checker?: string;\n  \
  timeLimitMs?: number;\n  \
  memoryLimitMb?: number;\n  \
  elapsedSeconds?: number;\n  \
  cppStd?: string | null;\n  \
  defineLocal?: boolean | null;\n  \
  extraFlags?: (string)[] | null;\n  \
  extraFlagsRaw?: string | null;\n  \
  usePch?: boolean | null;\n  \
  clearCompileOverrides?: boolean;\n\
}"
            .to_owned()
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != nsh_core::element::JsKind::Object {
            return Err(value.expected("an object"));
        }
        Ok(Self {
            checker: read_opt_field(value, "checker")?,
            time_limit_ms: read_opt_field(value, "timeLimitMs")?,
            memory_limit_mb: read_opt_field(value, "memoryLimitMb")?,
            elapsed_seconds: read_opt_field(value, "elapsedSeconds")?,
            cpp_std: read_patch_field(value, "cppStd")?,
            define_local: read_patch_field(value, "defineLocal")?,
            extra_flags: read_patch_field(value, "extraFlags")?,
            extra_flags_raw: read_patch_field(value, "extraFlagsRaw")?,
            use_pch: read_patch_field(value, "usePch")?,
            clear_compile_overrides: read_opt_field(value, "clearCompileOverrides")?,
        })
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        write_opt_field(host, obj, "checker", &self.checker)?;
        write_opt_field(host, obj, "timeLimitMs", &self.time_limit_ms)?;
        write_opt_field(host, obj, "memoryLimitMb", &self.memory_limit_mb)?;
        write_opt_field(host, obj, "elapsedSeconds", &self.elapsed_seconds)?;
        write_patch_field(host, obj, "cppStd", &self.cpp_std)?;
        write_patch_field(host, obj, "defineLocal", &self.define_local)?;
        write_patch_field(host, obj, "extraFlags", &self.extra_flags)?;
        write_patch_field(host, obj, "extraFlagsRaw", &self.extra_flags_raw)?;
        write_patch_field(host, obj, "usePch", &self.use_pch)?;
        write_opt_field(
            host,
            obj,
            "clearCompileOverrides",
            &self.clear_compile_overrides,
        )?;
        Ok(owned)
    }
}

/// Bundled single-file submission code returned by `practice_bundle_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeBundleDataJs {
    pub code: String,
    pub all_snippets: bool,
    pub snippets: Vec<String>,
}

impl From<PracticeBundle> for PracticeBundleDataJs {
    fn from(b: PracticeBundle) -> Self {
        Self {
            code: b.code,
            all_snippets: b.all_snippets,
            snippets: b.snippets,
        }
    }
}

/// Result of `practice_bundle_async`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeBundleResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub bundle: Option<PracticeBundleDataJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PracticeBundleResultJs {
    pub fn ok(bundle: PracticeBundleDataJs) -> Self {
        Self {
            ok: true,
            bundle: Some(bundle),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            bundle: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `practice_open_editor` and `practice_template_edit`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeOpenEditorResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub program: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PracticeOpenEditorResultJs {
    pub fn ok(program: String) -> Self {
        Self {
            ok: true,
            program: Some(program),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            program: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Result of `practice_mark`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeMarkResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub log_key: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PracticeMarkResultJs {
    pub fn ok(log_key: String) -> Self {
        Self {
            ok: true,
            log_key: Some(log_key),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            log_key: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

// ---- Practice Judge / Run / Stress -----------------------------------------------------

fn practice_verdict_str(v: PracticeCaseVerdict) -> String {
    match v {
        PracticeCaseVerdict::AC => "AC",
        PracticeCaseVerdict::WA => "WA",
        PracticeCaseVerdict::PE => "PE",
        PracticeCaseVerdict::TLE => "TLE",
        PracticeCaseVerdict::MLE => "MLE",
        PracticeCaseVerdict::RE => "RE",
        PracticeCaseVerdict::CE => "CE",
        PracticeCaseVerdict::JE => "JE",
        PracticeCaseVerdict::NoExpected => "NO_EXPECTED",
    }
    .to_owned()
}

/// One row of a line-level diff between expected output and actual stdout.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeDiffLineJs {
    /// `"equal"`, `"added"`, `"removed"`, or `"changed"`.
    pub kind: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub expected_line: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub actual_line: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub expected: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub actual: Option<String>,
}

impl From<DiffLine> for PracticeDiffLineJs {
    fn from(d: DiffLine) -> Self {
        Self {
            kind: match d.kind {
                DiffKind::Equal => "equal",
                DiffKind::Added => "added",
                DiffKind::Removed => "removed",
                DiffKind::Changed => "changed",
            }
            .to_owned(),
            expected_line: d.expected_line.map(u32_sat),
            actual_line: d.actual_line.map(u32_sat),
            expected: d.expected,
            actual: d.actual,
        }
    }
}

/// Execution result of a single practice sample case.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeCaseResultJs {
    pub index: u32,
    pub name: String,
    pub verdict: String,
    pub cpu_time_ms: f64,
    pub wall_time_ms: f64,
    pub peak_memory_kib: f64,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub exit_code: Option<i32>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub signal: Option<i32>,
    pub input: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub expected: Option<String>,
    pub stdout: String,
    pub stderr: String,
    pub checker_message: String,
    pub diff: Vec<PracticeDiffLineJs>,
}

impl From<PracticeCaseResult> for PracticeCaseResultJs {
    fn from(c: PracticeCaseResult) -> Self {
        Self {
            index: u32_sat(c.index),
            name: c.name,
            verdict: practice_verdict_str(c.verdict),
            cpu_time_ms: c.cpu_time_ms as f64,
            wall_time_ms: c.wall_time_ms as f64,
            peak_memory_kib: c.peak_memory_kib as f64,
            exit_code: c.exit_code,
            signal: c.signal,
            input: c.input,
            expected: c.expected,
            stdout: c.stdout,
            stderr: c.stderr,
            checker_message: c.checker_message,
            diff: c.diff.into_iter().map(PracticeDiffLineJs::from).collect(),
        }
    }
}

/// Structured report returned by `practice_run_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeRunReportJs {
    pub source_file: String,
    pub compiler: DetectedCompilerJs,
    pub std: String,
    pub define_local: bool,
    pub sanitize: bool,
    pub checker: String,
    pub ok: bool,
    pub verdict: String,
    pub compile_cache_hit: bool,
    pub pch_hit: bool,
    pub compile_time_ms: f64,
    pub compile_stderr: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub compile_error: Option<CompileFailureJs>,
    pub total_cases: u32,
    pub passed_cases: u32,
    pub max_cpu_time_ms: f64,
    pub max_memory_kib: f64,
    pub cases: Vec<PracticeCaseResultJs>,
}

impl From<PracticeRunReport> for PracticeRunReportJs {
    fn from(r: PracticeRunReport) -> Self {
        Self {
            source_file: r.source_file,
            compiler: DetectedCompilerJs::from(r.compiler),
            std: r.std.as_str().to_owned(),
            define_local: r.define_local,
            sanitize: r.sanitize,
            checker: r.checker,
            ok: r.ok,
            verdict: practice_verdict_str(r.verdict),
            compile_cache_hit: r.compile_cache_hit,
            pch_hit: r.pch_hit,
            compile_time_ms: r.compile_time_ms as f64,
            compile_stderr: r.compile_stderr,
            compile_error: r.compile_error.map(CompileFailureJs::from),
            total_cases: u32_sat(r.total_cases),
            passed_cases: u32_sat(r.passed_cases),
            max_cpu_time_ms: r.max_cpu_time_ms as f64,
            max_memory_kib: r.max_memory_kib as f64,
            cases: r
                .cases
                .into_iter()
                .map(PracticeCaseResultJs::from)
                .collect(),
        }
    }
}

/// Result of `practice_run_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeRunResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<PracticeRunReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PracticeRunResultJs {
    pub fn ok(report: PracticeRunReportJs) -> Self {
        Self {
            ok: true,
            report: Some(report),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            report: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Options input for `practice_stress_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeStressOptionsJs {
    #[cfg_attr(feature = "nsh", prop(default))]
    pub max_iterations: Option<u32>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub timeout_secs: Option<f64>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub gen_args: Option<Vec<String>>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub sanitize: Option<bool>,
}

/// Counterexample captured by `practice_stress_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeCounterexampleJs {
    pub seed: u32,
    pub verdict: String,
    pub cpu_time_ms: f64,
    pub peak_memory_kib: f64,
    pub input: String,
    pub solution_stdout: String,
    pub solution_stderr: String,
    pub brute_stdout: String,
    pub checker_message: String,
    pub diff: Vec<PracticeDiffLineJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub saved_input_path: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub saved_answer_path: Option<String>,
}

impl From<PracticeCounterexample> for PracticeCounterexampleJs {
    fn from(c: PracticeCounterexample) -> Self {
        Self {
            seed: c.seed,
            verdict: c.verdict.as_str().to_owned(),
            cpu_time_ms: c.cpu_time_ms as f64,
            peak_memory_kib: c.peak_memory_kib as f64,
            input: c.input,
            solution_stdout: c.solution_stdout,
            solution_stderr: c.solution_stderr,
            brute_stdout: c.brute_stdout,
            checker_message: c.checker_message,
            diff: c.diff.into_iter().map(PracticeDiffLineJs::from).collect(),
            saved_input_path: c.saved_input_path.map(|p| p.to_string_lossy().into_owned()),
            saved_answer_path: c
                .saved_answer_path
                .map(|p| p.to_string_lossy().into_owned()),
        }
    }
}

/// Structured report returned by `practice_stress_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeStressReportJs {
    pub solution: String,
    pub brute: String,
    pub generator: String,
    pub checker: String,
    pub compiler: DetectedCompilerJs,
    pub found_counterexample: bool,
    pub timed_out: bool,
    pub iterations_run: u32,
    pub max_iterations: u32,
    pub elapsed_ms: f64,
    pub solution_pch_hit: bool,
    pub solution_cache_hit: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub compile_error: Option<CompileFailureJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub counterexample: Option<PracticeCounterexampleJs>,
}

impl From<PracticeStressReport> for PracticeStressReportJs {
    fn from(r: PracticeStressReport) -> Self {
        Self {
            solution: r.solution,
            brute: r.brute,
            generator: r.generator,
            checker: r.checker,
            compiler: DetectedCompilerJs::from(r.compiler),
            found_counterexample: r.found_counterexample,
            timed_out: r.timed_out,
            iterations_run: r.iterations_run,
            max_iterations: r.max_iterations,
            elapsed_ms: r.elapsed_ms as f64,
            solution_pch_hit: r.solution_pch_hit,
            solution_cache_hit: r.solution_cache_hit,
            compile_error: r.compile_error.map(CompileFailureJs::from),
            counterexample: r.counterexample.map(PracticeCounterexampleJs::from),
        }
    }
}

/// Result of `practice_stress_async`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PracticeStressResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<PracticeStressReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl PracticeStressResultJs {
    pub fn ok(report: PracticeStressReportJs) -> Self {
        Self {
            ok: true,
            report: Some(report),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            report: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}
