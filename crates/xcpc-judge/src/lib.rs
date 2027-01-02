//! `xcpc-judge`: Local Polygon native execution engine, strict verification gates,
//! 3-level content-hash cache, and stress testing for XCPC Workstation (Phase 3A).

pub mod assets;
pub mod audit;
pub mod build;
pub mod cache;
pub mod env;
pub mod error;
pub mod external;
pub mod ops;
pub mod package;
pub mod practice;
pub mod practice_bundle;
pub mod report;
pub mod runner;
pub mod sanitize;
pub mod snippet_verify;
pub mod subtask;
pub mod toolchain;

pub use assets::{STANDARD_CHECKERS, TESTLIB_H, is_standard_checker, standard_checker_source};
pub use audit::{
    AuditLintFinding, AuditOptions, AuditPolicy, AuditPolicyResult, AuditRiskFlag, AuditRiskLevel,
    ContestAuditReport, ContestAuditSummary, DEFAULT_MAX_CUMULATIVE_STD_MS,
    DEFAULT_MAX_SINGLE_FILE_BYTES, DEFAULT_MAX_STD_TIME_RATIO, DEFAULT_MIN_AC_TLE_MARGIN_RATIO,
    ProblemAuditRow, ProblemLintSummary, SanitizerAuditStatus, SelfTestAuditStatus,
    VerificationStatus, audit_contest, audit_problem, render_contest_audit_markdown,
};
pub use build::{
    BatchBuildEvent, BatchBuildItemResult, BatchBuildItemStatus, BatchBuildReport, BuildOptions,
    ProgressCallback, build_package, build_packages_batch,
};
pub use cache::{JudgeCache, default_cache_root};
pub use env::{
    DEFAULT_COMPANION_PORT, DetectedTool, EditorFileReport, EditorFileStatus, EditorSetupOptions,
    EditorSetupReport, EditorTarget, EnvCheckItem, EnvCheckStatus, EnvDoctorOptions,
    EnvDoctorReport, EnvFixAction, PchBuildResult, PchCleanResult, PchEntry, PchMeta, PchOptions,
    PchSpec, PchStatusReport, SyncSnippetsHeaderResult, build_pch, clangd_install_commands,
    clean_pch, default_pch_root, detect_clangd, detect_gdb, gdb_install_commands,
    locate_stdc_header, pch_compile_flags, pch_fingerprint, pch_status, resolve_pch_include_dir,
    run_env_doctor, setup_editor_configs, starts_with_snippets_header,
    sync_snippets_header_checked,
};
pub use error::{JudgeError, Result};
pub use external::{
    AdoptSolutionOptions, AdoptSolutionResult, ContestProblemRef, ExternalContestMode,
    ExternalContestReport, ExternalFirstFailure, ExternalProblemReport, ExternalRunOptions,
    ExternalSubmissionResult, UnmatchedExternalFile, adopt_external_solution,
    render_external_contest_markdown, render_external_problem_markdown,
    run_external_solutions_for_contest, run_external_solutions_for_problem,
};
pub use ops::{
    AddedTestInfo, InitPackageOptions, InitPackageResult, PackageAttachmentInfo, PackageFiles,
    PackageGeneratorInfo, PackageInspection, PackageSolutionInfo, PackageSourceKind, SolutionRole,
    StressOptions, StressResult, TestCasePreview, add_generator_test, add_hand_test,
    add_package_attachment, create_package_source, delete_generator, delete_grader_dir,
    delete_interactor, delete_package_source, delete_self_test, delete_solution, delete_subtask,
    enable_grader_mode, import_package_attachment, init_package, init_package_with_options,
    inspect_package, inspect_package_in, inspect_test_case, normalize_dirty_inputs,
    read_package_source, remove_package_attachment, remove_test_rule, rename_grader_header,
    set_package_checker, set_package_runs, set_solution_config, set_solution_scoring,
    set_test_subtask, slug_to_c_ident, solution_role, stress_package, stress_package_observed,
    update_generator_test, update_package_attachment_name, upsert_subtask,
    validate_package_source_rel_path, write_package_source,
};
pub use package::{
    CheckerSpec, DiscoveredSolution, ExpandedTest, PackageFreshness, ResolvedPackageScope,
    TestSource, build_dir_for, build_dir_for_in, check_dirty_inputs, check_package_freshness,
    check_package_freshness_in, check_package_freshness_in_with_cxx, compute_package_hash,
    compute_package_hash_at, compute_package_hash_at_with_compiler, compute_package_hash_in,
    compute_package_hash_in_with_compiler, contest_limits_key, discover_solutions,
    effective_run_limits, expand_tests, find_grader_headers, find_grader_source,
    find_interactor_source, find_sample_grader_source, has_explicit_checker,
    is_legacy_frozen_snapshot, load_latest_report, load_latest_report_for_contest,
    load_latest_report_in_dir, load_verified_report, load_verified_report_for_contest,
    load_verified_report_in, load_verified_report_in_dir, package_freshness_call_count,
    report_path_for, resolve_checker_spec, resolve_package_scope, sanitizer_report_path_for,
    verified_report_path_for, verified_report_path_in, verified_report_path_in_dir,
};
pub use practice::{
    DEFAULT_PRACTICE_CHECKER, DEFAULT_PRACTICE_MEMORY_LIMIT_MB, DEFAULT_PRACTICE_TIME_LIMIT_MS,
    DEFAULT_STRESS_MAX_ITERATIONS, DEFAULT_STRESS_TIMEOUT_SECS, DiffKind, DiffLine,
    PracticeCaseResult, PracticeCaseVerdict, PracticeCompileOptions, PracticeCompileResult,
    PracticeCounterexample, PracticeRunReport, PracticeRunRequest, PracticeSampleCase,
    PracticeStressReport, PracticeStressRequest, WINDOWS_LARGE_STACK_FLAG, compile_practice_cpp,
    compute_line_diff, discover_sample_cases, natural_cmp, practice_compile_flags_for_target,
    resolve_hack_paths, run_cpp_samples, run_cpp_samples_observed, run_cpp_stress,
    run_cpp_stress_observed,
};
pub use practice_bundle::{SnippetsBundle, bundle_snippets_solution, replace_snippets_include};
pub use report::{
    BuildMode, BuildReport, DirtyInputIssue, GateResult, GateStatus, InteractionTranscript,
    MatrixCell, ProgressEvent, SafetyMargin, SelfTestResult, SolutionSubtaskScore, SolutionSummary,
    SubtaskSummary, TestOutputEntry, TestSummary, TranscriptDirection, TranscriptEntry,
};
pub use runner::{
    CheckerOutcome, InteractiveOutcome, RunLimits, RunOutcome, Verdict, parse_memory_limit_kib,
    parse_testlib_verdict, parse_time_limit_ms, run_checker, run_checker_with_score,
    run_checker_with_score_and_limits, run_interactive, run_multi_run_interactive,
    run_multi_run_process, run_process, run_validator, run_validator_with_group,
    run_validator_with_group_and_limits,
};
pub use sanitize::{
    SanitizeOptions, SanitizerFinding, SanitizerReport, SanitizerStatus, SanitizerTargetKind,
    SanitizerTargetResult, extract_sanitizer_diagnostic, is_expected_ac_solution,
    load_sanitizer_report, load_sanitizer_report_in, sanitize_package, sanitize_packages_batch,
};
pub use snippet_verify::{
    SnippetVerifyOptions, all_snippet_verify_statuses, all_snippet_verify_statuses_with_cxx,
    compute_snippet_verify_hash, compute_snippet_verify_hash_with_cxx, load_snippet_verify_report,
    snippet_verify_report_path, snippet_verify_status, snippet_verify_status_with_cxx,
    verify_all_snippets, verify_snippet, verify_snippet_cascade,
};
pub use subtask::{SubtaskValidation, score_subtasks, validate_subtask_config};
pub use toolchain::{
    CompileDiagnostic, CompileFailure, CompilerKind, CppStd, DetectedCompiler, GraderLinkSpec,
    InstallCommand, SourceLanguage, ToolchainStatus, compile_linked_cached,
    compile_linked_cached_sanitized, compile_linked_to_path, detect_toolchain,
    linux_install_commands, parse_compiler_diagnostics, parse_extra_flags, probe_sanitizer_support,
    resolve_active_compiler, validate_compiler_path, validate_extra_flags,
};
