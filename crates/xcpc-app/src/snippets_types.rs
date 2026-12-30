//! Typed JavaScript-facing DTOs (`#[derive(JsObject)]`) for Algorithm Snippets,
//! C++ Bundler, and Team Reference Documents (TRDs).

#[cfg(feature = "nsh")]
use nsh_core::element::{JsHost, JsIn, JsKind, JsOwned, JsValue, PropError, TsTypes};
use xcpc_domain::{
    BundleResult, CodeHashBlock, Patch, PrintedSnippetCode, SnippetDetail, SnippetMeta,
    SnippetMetaPatch, SnippetReverseRefs, SnippetSummary, SnippetVerifyCaseResult,
    SnippetVerifyReport, SnippetVerifySpec, SnippetVerifyStatus, TextFile, TrdChapter, TrdDetail,
    TrdFreezeResult, TrdMeta, TrdMetaPatch, TrdPreflightIssue, TrdPreflightKind,
    TrdPreflightSeverity, TrdUnfreezeDiff, TrdUnfreezeSnippetDiff,
};

use crate::render_doc_types::FeedRenderDocJs;
use crate::types::parse_namespaced_options_json;
#[cfg(feature = "nsh")]
use crate::types::{read_opt_field, read_patch_field, write_opt_field, write_patch_field};

fn u32_sat(v: usize) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

#[cfg(feature = "nsh")]
fn read_req_field<T: JsValue>(obj: JsIn<'_>, key: &str) -> Result<T, PropError> {
    let field = obj.field(key)?;
    T::from_js(field.get()).map_err(|e| PropError(format!("`{key}`: {e}")))
}

#[cfg(feature = "nsh")]
fn write_req_field<T: JsValue>(
    host: &dyn JsHost,
    obj: nsh_core::element::JsRaw,
    key: &str,
    val: &T,
) -> Result<(), PropError> {
    host.set_field(obj, key, val.to_js(host)?.into_raw())
}

// ---- Snippet Verify Spec ---------------------------------------------------------------

/// Verification target declared in `snippet.toml` (`[[verify]]`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnippetVerifySpecJs {
    SelfTest { file: String },
    Problem { problem: String, adapter: String },
    LibraryChecker { problem: String, adapter: String },
}

impl From<SnippetVerifySpec> for SnippetVerifySpecJs {
    fn from(spec: SnippetVerifySpec) -> Self {
        match spec {
            SnippetVerifySpec::SelfTest { file } => Self::SelfTest { file },
            SnippetVerifySpec::Problem { problem, adapter } => Self::Problem { problem, adapter },
            SnippetVerifySpec::LibraryChecker { problem, adapter } => {
                Self::LibraryChecker { problem, adapter }
            }
        }
    }
}

impl From<SnippetVerifySpecJs> for SnippetVerifySpec {
    fn from(spec: SnippetVerifySpecJs) -> Self {
        match spec {
            SnippetVerifySpecJs::SelfTest { file } => Self::SelfTest { file },
            SnippetVerifySpecJs::Problem { problem, adapter } => Self::Problem { problem, adapter },
            SnippetVerifySpecJs::LibraryChecker { problem, adapter } => {
                Self::LibraryChecker { problem, adapter }
            }
        }
    }
}

#[cfg(feature = "nsh")]
impl JsValue for SnippetVerifySpecJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("SnippetVerifySpecJs", |_| {
            "export type SnippetVerifySpecJs =\n  \
  | { kind: \"self\"; file: string }\n  \
  | { kind: \"problem\"; problem: string; adapter: string }\n  \
  | { kind: \"library_checker\"; problem: string; adapter: string };"
                .to_owned()
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("a SnippetVerifySpecJs object"));
        }
        let kind: String = read_req_field(value, "kind")?;
        match kind.as_str() {
            "self" => Ok(Self::SelfTest {
                file: read_req_field(value, "file")?,
            }),
            "problem" => Ok(Self::Problem {
                problem: read_req_field(value, "problem")?,
                adapter: read_req_field(value, "adapter")?,
            }),
            "library_checker" => Ok(Self::LibraryChecker {
                problem: read_req_field(value, "problem")?,
                adapter: read_req_field(value, "adapter")?,
            }),
            other => Err(PropError(format!(
                "unknown SnippetVerifySpecJs kind: {other:?}"
            ))),
        }
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        match self {
            Self::SelfTest { file } => {
                write_req_field(host, obj, "kind", &"self".to_owned())?;
                write_req_field(host, obj, "file", file)?;
            }
            Self::Problem { problem, adapter } => {
                write_req_field(host, obj, "kind", &"problem".to_owned())?;
                write_req_field(host, obj, "problem", problem)?;
                write_req_field(host, obj, "adapter", adapter)?;
            }
            Self::LibraryChecker { problem, adapter } => {
                write_req_field(host, obj, "kind", &"library_checker".to_owned())?;
                write_req_field(host, obj, "problem", problem)?;
                write_req_field(host, obj, "adapter", adapter)?;
            }
        }
        Ok(owned)
    }
}

// ---- Snippet Metadata & Patches --------------------------------------------------------

/// Metadata for `snippets/<slug>/snippet.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetMetaJs {
    pub title: String,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub tags: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub time_complexity: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub space_complexity: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub description: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub source_problem: Option<String>,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub verify: Vec<SnippetVerifySpecJs>,
}

impl From<SnippetMeta> for SnippetMetaJs {
    fn from(m: SnippetMeta) -> Self {
        Self {
            title: m.title,
            tags: m.tags,
            time_complexity: m.time_complexity,
            space_complexity: m.space_complexity,
            description: m.description,
            source_problem: m.source_problem,
            verify: m
                .verify
                .into_iter()
                .map(SnippetVerifySpecJs::from)
                .collect(),
        }
    }
}

impl From<SnippetMetaJs> for SnippetMeta {
    fn from(m: SnippetMetaJs) -> Self {
        Self {
            title: m.title,
            tags: m.tags,
            time_complexity: m.time_complexity,
            space_complexity: m.space_complexity,
            description: m.description,
            source_problem: m.source_problem,
            verify: m.verify.into_iter().map(SnippetVerifySpec::from).collect(),
        }
    }
}

/// Partial update for `snippets/<slug>/snippet.toml`.
/// Omitting a nullable field (`undefined`) leaves it untouched; passing `null` clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SnippetMetaPatchJs {
    pub title: Option<String>,
    pub tags: Option<Vec<String>>,
    pub time_complexity: Patch<String>,
    pub space_complexity: Patch<String>,
    pub description: Patch<String>,
    pub source_problem: Patch<String>,
    pub verify: Option<Vec<SnippetVerifySpecJs>>,
}

impl From<SnippetMetaPatchJs> for SnippetMetaPatch {
    fn from(p: SnippetMetaPatchJs) -> Self {
        Self {
            title: p.title,
            tags: p.tags,
            time_complexity: p.time_complexity,
            space_complexity: p.space_complexity,
            description: p.description,
            source_problem: p.source_problem,
            verify: p
                .verify
                .map(|v| v.into_iter().map(SnippetVerifySpec::from).collect()),
        }
    }
}

#[cfg(feature = "nsh")]
impl JsValue for SnippetMetaPatchJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("SnippetMetaPatchJs", |types| {
            let verify_ty = SnippetVerifySpecJs::ts_type(types);
            format!(
                "/** Partial update for `snippet.toml` via `toml_edit`. Omitting a nullable field leaves it untouched; passing `null` clears it. */\n\
export interface SnippetMetaPatchJs {{\n  \
  title?: string;\n  \
  tags?: string[];\n  \
  timeComplexity?: string | null;\n  \
  spaceComplexity?: string | null;\n  \
  description?: string | null;\n  \
  sourceProblem?: string | null;\n  \
  verify?: {verify_ty}[];\n\
}}"
            )
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("an object"));
        }
        Ok(Self {
            title: read_opt_field(value, "title")?,
            tags: read_opt_field(value, "tags")?,
            time_complexity: read_patch_field(value, "timeComplexity")?,
            space_complexity: read_patch_field(value, "spaceComplexity")?,
            description: read_patch_field(value, "description")?,
            source_problem: read_patch_field(value, "sourceProblem")?,
            verify: read_opt_field(value, "verify")?,
        })
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        write_opt_field(host, obj, "title", &self.title)?;
        write_opt_field(host, obj, "tags", &self.tags)?;
        write_patch_field(host, obj, "timeComplexity", &self.time_complexity)?;
        write_patch_field(host, obj, "spaceComplexity", &self.space_complexity)?;
        write_patch_field(host, obj, "description", &self.description)?;
        write_patch_field(host, obj, "sourceProblem", &self.source_problem)?;
        write_opt_field(host, obj, "verify", &self.verify)?;
        Ok(owned)
    }
}

// ---- Snippet Listing & Detail ----------------------------------------------------------

/// One snippet row in `SnippetListPayloadJs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetSummaryItemJs {
    pub slug: String,
    pub title: String,
    pub tags: Vec<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub time_complexity: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub space_complexity: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub description: Option<String>,
    pub has_code: bool,
    pub has_notes: bool,
    pub verify_count: u32,
    pub deps: Vec<String>,
    pub code_lines: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code_hash: Option<String>,
    /// `"unverified" | "passed" | "failed" | "stale"`.
    pub status: String,
    pub reverse_deps: Vec<String>,
    pub related_problems: Vec<String>,
}

impl SnippetSummaryItemJs {
    pub fn from_core(
        s: SnippetSummary,
        status: SnippetVerifyStatus,
        refs: SnippetReverseRefs,
    ) -> Self {
        Self {
            slug: s.slug,
            title: s.title,
            tags: s.tags,
            time_complexity: s.time_complexity,
            space_complexity: s.space_complexity,
            description: s.description,
            has_code: s.has_code,
            has_notes: s.has_notes,
            verify_count: u32_sat(s.verify_count),
            deps: s.deps,
            code_lines: u32_sat(s.code_lines),
            code_hash: s.code_hash,
            status: status.as_str().to_owned(),
            reverse_deps: refs.reverse_deps,
            related_problems: refs.related_problems,
        }
    }
}

/// Payload for `list_snippets_json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetListPayloadJs {
    pub snippets: Vec<SnippetSummaryItemJs>,
    pub tags: Vec<String>,
}

/// Result of `list_snippets_json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data: Option<SnippetListPayloadJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl SnippetListResultJs {
    pub fn ok(data: SnippetListPayloadJs) -> Self {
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

/// One text file inside a snippet directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetTextFileJs {
    pub path: String,
    pub text: String,
}

impl From<TextFile> for SnippetTextFileJs {
    fn from(f: TextFile) -> Self {
        Self {
            path: f.path,
            text: f.text,
        }
    }
}

/// Dependency and reverse-reference graph slice for one snippet.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetReverseRefsJs {
    pub deps: Vec<String>,
    pub transitive_deps: Vec<String>,
    pub reverse_deps: Vec<String>,
    pub related_problems: Vec<String>,
}

impl From<SnippetReverseRefs> for SnippetReverseRefsJs {
    fn from(r: SnippetReverseRefs) -> Self {
        Self {
            deps: r.deps,
            transitive_deps: r.transitive_deps,
            reverse_deps: r.reverse_deps,
            related_problems: r.related_problems,
        }
    }
}

/// One rolling code hash checkpoint in `PrintedSnippetCodeJs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct CodeHashBlockJs {
    pub line: u32,
    pub hash: String,
    pub is_final: bool,
}

impl From<CodeHashBlock> for CodeHashBlockJs {
    fn from(b: CodeHashBlock) -> Self {
        Self {
            line: u32_sat(b.line),
            hash: b.hash,
            is_final: b.is_final,
        }
    }
}

/// Processed code ready for TRD printing with rolling hash checkpoints.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct PrintedSnippetCodeJs {
    pub code: String,
    pub lines: Vec<String>,
    pub stripped_deps: Vec<String>,
    pub hash_blocks: Vec<CodeHashBlockJs>,
    pub total_hash: String,
}

impl From<PrintedSnippetCode> for PrintedSnippetCodeJs {
    fn from(p: PrintedSnippetCode) -> Self {
        Self {
            code: p.code,
            lines: p.lines,
            stripped_deps: p.stripped_deps,
            hash_blocks: p
                .hash_blocks
                .into_iter()
                .map(CodeHashBlockJs::from)
                .collect(),
            total_hash: p.total_hash,
        }
    }
}

/// Full snippet detail.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetDetailJs {
    pub slug: String,
    pub dir: String,
    pub meta: SnippetMetaJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<SnippetTextFileJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub notes: Option<SnippetTextFileJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub test_file: Option<SnippetTextFileJs>,
    pub verify_files: Vec<SnippetTextFileJs>,
    pub reverse_refs: SnippetReverseRefsJs,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub printed_code: Option<PrintedSnippetCodeJs>,
}

impl From<SnippetDetail> for SnippetDetailJs {
    fn from(d: SnippetDetail) -> Self {
        Self {
            slug: d.slug,
            dir: d.dir,
            meta: SnippetMetaJs::from(d.meta),
            code: d.code.map(SnippetTextFileJs::from),
            notes: d.notes.map(SnippetTextFileJs::from),
            test_file: d.test_file.map(SnippetTextFileJs::from),
            verify_files: d
                .verify_files
                .into_iter()
                .map(SnippetTextFileJs::from)
                .collect(),
            reverse_refs: SnippetReverseRefsJs::from(d.reverse_refs),
            printed_code: d.printed_code.map(PrintedSnippetCodeJs::from),
        }
    }
}

/// Result of one verification target case.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetVerifyCaseResultJs {
    pub kind: String,
    pub target: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub adapter: Option<String>,
    pub passed: bool,
    pub verdict: String,
    pub time_ms: f64,
    pub memory_kib: f64,
    pub passed_cases: u32,
    pub total_cases: u32,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub message: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub compile_stderr: Option<String>,
}

impl From<SnippetVerifyCaseResult> for SnippetVerifyCaseResultJs {
    fn from(c: SnippetVerifyCaseResult) -> Self {
        Self {
            kind: c.kind,
            target: c.target,
            adapter: c.adapter,
            passed: c.passed,
            verdict: c.verdict,
            time_ms: c.time_ms as f64,
            memory_kib: c.memory_kib as f64,
            passed_cases: u32_sat(c.passed_cases),
            total_cases: u32_sat(c.total_cases),
            message: c.message,
            compile_stderr: c.compile_stderr,
        }
    }
}

/// Cached or freshly produced verification report for one snippet.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetVerifyReportJs {
    pub slug: String,
    pub content_hash: String,
    /// `"unverified" | "passed" | "failed" | "stale"`.
    pub status: String,
    pub verified_at_epoch_secs: f64,
    pub total_time_ms: f64,
    pub max_memory_kib: f64,
    pub cases: Vec<SnippetVerifyCaseResultJs>,
}

impl From<SnippetVerifyReport> for SnippetVerifyReportJs {
    fn from(r: SnippetVerifyReport) -> Self {
        Self {
            slug: r.slug,
            content_hash: r.content_hash,
            status: r.status.as_str().to_owned(),
            verified_at_epoch_secs: r.verified_at_epoch_secs as f64,
            total_time_ms: r.total_time_ms as f64,
            max_memory_kib: r.max_memory_kib as f64,
            cases: r
                .cases
                .into_iter()
                .map(SnippetVerifyCaseResultJs::from)
                .collect(),
        }
    }
}

/// Payload for `load_snippet_json`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetDetailPayloadJs {
    pub detail: SnippetDetailJs,
    /// `"unverified" | "passed" | "failed" | "stale"`.
    pub status: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub report: Option<SnippetVerifyReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub notes_render: Option<FeedRenderDocJs>,
}

/// Result of `load_snippet_json`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetDetailResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data: Option<SnippetDetailPayloadJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl SnippetDetailResultJs {
    pub fn ok(data: SnippetDetailPayloadJs) -> Self {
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

/// Background snippet verification job state.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetVerifyJobStateJs {
    pub seq: u32,
    pub running: bool,
    pub mode: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub target: Option<String>,
    pub completed: u32,
    pub total: u32,
    pub reports: Vec<SnippetVerifyReportJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error_code: Option<String>,
}

/// Result of `snippet_verify_status_json`.
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct SnippetVerifyJobResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub state: Option<SnippetVerifyJobStateJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl SnippetVerifyJobResultJs {
    pub fn ok(state: SnippetVerifyJobStateJs) -> Self {
        Self {
            ok: true,
            state: Some(state),
            error: None,
            code: None,
        }
    }
}

// ---- Bundler ---------------------------------------------------------------------------

/// Result payload of expanding a snippet into one self-contained C++ file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BundleResultJs {
    pub code: String,
    pub system_includes: Vec<String>,
    pub inlined_files: Vec<String>,
    pub inlined_snippets: Vec<String>,
}

impl From<BundleResult> for BundleResultJs {
    fn from(r: BundleResult) -> Self {
        Self {
            code: r.code,
            system_includes: r.system_includes,
            inlined_files: r.inlined_files,
            inlined_snippets: r.inlined_snippets,
        }
    }
}

/// Result of `bundle_snippet_json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct BundleSnippetResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub bundle: Option<BundleResultJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl BundleSnippetResultJs {
    pub fn ok(bundle: BundleResultJs) -> Self {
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

// ---- TRD -------------------------------------------------------------------------------

/// One chapter inside a TRD.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdChapterJs {
    pub title: String,
    pub items: Vec<String>,
}

impl From<TrdChapter> for TrdChapterJs {
    fn from(c: TrdChapter) -> Self {
        Self {
            title: c.title,
            items: c.items,
        }
    }
}

impl From<TrdChapterJs> for TrdChapter {
    fn from(c: TrdChapterJs) -> Self {
        Self {
            title: c.title,
            items: c.items,
        }
    }
}

/// Metadata for `trds/<id>/trd.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdMetaJs {
    pub name: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub author: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub date: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub template: Option<String>,
    pub frozen: bool,
    pub archived: bool,
    /// JSON-serialized `[template-options.<tpl>]` map from `trd.toml`.
    pub template_options_json: String,
    pub chapters: Vec<TrdChapterJs>,
}

impl From<TrdMeta> for TrdMetaJs {
    fn from(m: TrdMeta) -> Self {
        let template_options_json =
            serde_json::to_string(&m.template_options).unwrap_or_else(|_| "{}".to_owned());
        Self {
            name: m.name,
            author: m.author,
            date: m.date,
            template: m.template,
            frozen: m.frozen,
            archived: m.archived,
            template_options_json,
            chapters: m.chapters.into_iter().map(TrdChapterJs::from).collect(),
        }
    }
}

/// Partial update for `trds/<id>/trd.toml` metadata via `toml_edit`.
/// Omitting a nullable field (`undefined`) leaves it untouched; passing `null` clears it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrdMetaPatchJs {
    pub name: Option<String>,
    pub author: Patch<String>,
    pub date: Patch<String>,
    pub template: Patch<String>,
    pub template_options_json: Option<String>,
}

impl TrdMetaPatchJs {
    pub fn into_core(self) -> Result<TrdMetaPatch, String> {
        let template_options =
            parse_namespaced_options_json(self.template_options_json.as_deref())?;
        Ok(TrdMetaPatch {
            name: self.name,
            author: self.author,
            date: self.date,
            template: self.template,
            template_options,
        })
    }
}

#[cfg(feature = "nsh")]
impl JsValue for TrdMetaPatchJs {
    fn ts_type(types: &mut TsTypes) -> String {
        types.declare("TrdMetaPatchJs", |_| {
            "/** Partial update for `trd.toml` via `toml_edit`. Omitting a nullable field leaves it untouched; passing `null` clears it. */\n\
export interface TrdMetaPatchJs {\n  \
  name?: string;\n  \
  author?: string | null;\n  \
  date?: string | null;\n  \
  template?: string | null;\n  \
  /** JSON-encoded namespaced template options patch: `{ [tpl]: { [key]: value | null } }`. */\n  \
  templateOptionsJson?: string;\n\
}"
            .to_owned()
        })
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("an object"));
        }
        Ok(Self {
            name: read_opt_field(value, "name")?,
            author: read_patch_field(value, "author")?,
            date: read_patch_field(value, "date")?,
            template: read_patch_field(value, "template")?,
            template_options_json: read_opt_field(value, "templateOptionsJson")?,
        })
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let obj = owned.get().raw();
        write_opt_field(host, obj, "name", &self.name)?;
        write_patch_field(host, obj, "author", &self.author)?;
        write_patch_field(host, obj, "date", &self.date)?;
        write_patch_field(host, obj, "template", &self.template)?;
        write_opt_field(
            host,
            obj,
            "templateOptionsJson",
            &self.template_options_json,
        )?;
        Ok(owned)
    }
}

/// Summary row for one TRD in `TrdListResultJs`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdSummaryItemJs {
    pub id: String,
    pub name: String,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub author: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub date: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub template: Option<String>,
    pub frozen: bool,
    pub archived: bool,
    pub chapter_count: u32,
    pub item_count: u32,
    pub chapters: Vec<TrdChapterJs>,
}

/// Result of `list_trds_json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdListResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(default))]
    pub trds: Vec<TrdSummaryItemJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl TrdListResultJs {
    pub fn ok(trds: Vec<TrdSummaryItemJs>) -> Self {
        Self {
            ok: true,
            trds,
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            trds: Vec::new(),
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Full TRD detail.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdDetailJs {
    pub id: String,
    pub dir: String,
    pub meta: TrdMetaJs,
    pub has_local_template: bool,
    pub has_snapshot: bool,
}

impl From<TrdDetail> for TrdDetailJs {
    fn from(d: TrdDetail) -> Self {
        Self {
            id: d.id,
            dir: d.dir,
            meta: TrdMetaJs::from(d.meta),
            has_local_template: d.has_local_template,
            has_snapshot: d.has_snapshot,
        }
    }
}

/// One preflight finding for a TRD.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdPreflightIssueJs {
    /// `"error"` or `"warning"`.
    pub severity: String,
    /// `"missing_snippet" | "missing_dependency" | "dependency_cycle" | "unverified_snippet" | "stale_snippet" | "failed_snippet"`.
    pub kind: String,
    pub snippet: String,
    pub missing_deps: Vec<String>,
    pub message: String,
}

impl From<TrdPreflightIssue> for TrdPreflightIssueJs {
    fn from(i: TrdPreflightIssue) -> Self {
        let severity = match i.severity {
            TrdPreflightSeverity::Error => "error",
            TrdPreflightSeverity::Warning => "warning",
        };
        let kind = match i.kind {
            TrdPreflightKind::MissingSnippet => "missing_snippet",
            TrdPreflightKind::MissingDependency => "missing_dependency",
            TrdPreflightKind::DependencyCycle => "dependency_cycle",
            TrdPreflightKind::UnverifiedSnippet => "unverified_snippet",
            TrdPreflightKind::StaleSnippet => "stale_snippet",
            TrdPreflightKind::FailedSnippet => "failed_snippet",
        };
        Self {
            severity: severity.to_owned(),
            kind: kind.to_owned(),
            snippet: i.snippet,
            missing_deps: i.missing_deps,
            message: i.message,
        }
    }
}

/// Payload for `load_trd_json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdDetailPayloadJs {
    pub detail: TrdDetailJs,
    pub preflight: Vec<TrdPreflightIssueJs>,
    /// JSON-serialized `TemplateInfo` evaluated from `trds/<id>/template.typ` when present.
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub local_template_json: Option<String>,
}

/// Result of `load_trd_json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdDetailResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub data: Option<TrdDetailPayloadJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl TrdDetailResultJs {
    pub fn ok(data: TrdDetailPayloadJs) -> Self {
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

/// Outcome of `freeze_trd`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdFreezePayloadJs {
    pub id: String,
    pub snapshot_dir: String,
    pub snippet_count: u32,
    pub warnings: Vec<TrdPreflightIssueJs>,
    pub pdf_archived: bool,
}

impl From<TrdFreezeResult> for TrdFreezePayloadJs {
    fn from(r: TrdFreezeResult) -> Self {
        Self {
            id: r.id,
            snapshot_dir: r.snapshot_dir,
            snippet_count: u32_sat(r.snippet_count),
            warnings: r
                .warnings
                .into_iter()
                .map(TrdPreflightIssueJs::from)
                .collect(),
            pdf_archived: r.pdf_archived,
        }
    }
}

/// Result of `freeze_trd`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct FreezeTrdResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub result: Option<TrdFreezePayloadJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl FreezeTrdResultJs {
    pub fn ok(result: TrdFreezePayloadJs) -> Self {
        Self {
            ok: true,
            result: Some(result),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            result: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}

/// Per-snippet diff between a frozen TRD snapshot and live snippets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdUnfreezeSnippetDiffJs {
    pub slug: String,
    pub kinds: Vec<String>,
    pub changed_files: Vec<String>,
}

impl From<TrdUnfreezeSnippetDiff> for TrdUnfreezeSnippetDiffJs {
    fn from(d: TrdUnfreezeSnippetDiff) -> Self {
        Self {
            slug: d.slug,
            kinds: d
                .kinds
                .into_iter()
                .map(|k| {
                    serde_json::to_value(k)
                        .ok()
                        .and_then(|v| v.as_str().map(str::to_owned))
                        .unwrap_or_else(|| format!("{k:?}").to_lowercase())
                })
                .collect(),
            changed_files: d.changed_files,
        }
    }
}

/// Diff between a frozen TRD snapshot and live workspace snippets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdUnfreezeDiffJs {
    pub id: String,
    pub diffs: Vec<TrdUnfreezeSnippetDiffJs>,
    pub has_changes: bool,
}

impl From<TrdUnfreezeDiff> for TrdUnfreezeDiffJs {
    fn from(d: TrdUnfreezeDiff) -> Self {
        Self {
            id: d.id,
            diffs: d
                .diffs
                .into_iter()
                .map(TrdUnfreezeSnippetDiffJs::from)
                .collect(),
            has_changes: d.has_changes,
        }
    }
}

/// Result of `diff_trd_for_unfreeze_json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "nsh", derive(nsh_core::prelude::JsObject))]
pub struct TrdUnfreezeDiffResultJs {
    pub ok: bool,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub diff: Option<TrdUnfreezeDiffJs>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub error: Option<String>,
    #[cfg_attr(feature = "nsh", prop(skip_none))]
    pub code: Option<String>,
}

impl TrdUnfreezeDiffResultJs {
    pub fn ok(diff: TrdUnfreezeDiffJs) -> Self {
        Self {
            ok: true,
            diff: Some(diff),
            error: None,
            code: None,
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            diff: None,
            error: Some(error.into()),
            code: Some(code.into()),
        }
    }
}
