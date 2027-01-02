//! Codeforces Polygon Standard Package ZIP importer (single problem & contest).

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use xcpc_domain::{
    AttachmentSpec, ContestItem, ContestMeta, ExpectVerdict, Language, Limits,
    MAX_GROUP_NAME_CHARS, PackageConfig, ProblemMeta, SolutionSpec, Source, SubtaskScoring,
    SubtaskSpec, TestSpec, check_id, label_for_index, normalize_group_name,
};
use xcpc_judge::is_standard_checker;
use xcpc_storage::Workspace;

use crate::error::{PackageError, Result};
use crate::latex::{
    PolygonTexSections, assemble_statement_markdown, clean_tex_title, convert_latex_fragment,
    parse_polygon_problem_tex,
};
use crate::types::{
    ImportedProblemSummary, PackageWarning, PolygonImportKind, PolygonImportOptions,
    PolygonImportResult,
};
use crate::zip_util::{DEFAULT_MAX_ENTRY_COUNT, DEFAULT_MAX_UNCOMPRESSED_BYTES, SafeZipContents};

/// Imports a Codeforces Polygon ZIP archive (single problem or contest) into `ws`.
///
/// Enforces Zip Slip protection, size/entry limits, conflict refusal, and atomic staging
/// (no workspace files are modified if validation or parsing fails).
pub fn import_polygon(
    ws: &Workspace,
    zip_path: &Path,
    opts: &PolygonImportOptions,
) -> Result<PolygonImportResult> {
    if ws.is_read_only() {
        return Err(xcpc_storage::Error::ReadOnly.into());
    }

    let max_bytes = opts
        .max_uncompressed_bytes
        .unwrap_or(DEFAULT_MAX_UNCOMPRESSED_BYTES);
    let max_entries = opts.max_entry_count.unwrap_or(DEFAULT_MAX_ENTRY_COUNT);

    let raw_zip = SafeZipContents::read_from_path(zip_path, max_bytes, max_entries)?;
    let zip = raw_zip.strip_single_root_prefix();

    let fallback_stem = zip_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("imported");

    if let Some(contest_xml) = zip.get_text("contest.xml") {
        import_polygon_contest(ws, &zip, &contest_xml, fallback_stem, opts)
    } else if let Some(problem_xml) = zip.get_text("problem.xml") {
        import_polygon_single_problem(ws, &zip, &problem_xml, fallback_stem, opts)
    } else {
        Err(PackageError::InvalidFormat(
            "archive contains neither problem.xml nor contest.xml".to_owned(),
        ))
    }
}

/// Sanitizes a Polygon contest name into a valid persistent group name: strips control
/// characters, collapses whitespace runs into a single ASCII space, trims ends, and
/// truncates to [`MAX_GROUP_NAME_CHARS`] Unicode scalar values.
fn sanitize_auto_group_name(raw: &str) -> Option<String> {
    let mut collapsed = String::with_capacity(raw.len());
    let mut last_was_space = false;
    for ch in raw.chars() {
        if ch.is_control() {
            continue;
        }
        if ch.is_whitespace() {
            if !last_was_space {
                collapsed.push(' ');
                last_was_space = true;
            }
        } else {
            collapsed.push(ch);
            last_was_space = false;
        }
    }
    let truncated: String = collapsed
        .trim()
        .chars()
        .take(MAX_GROUP_NAME_CHARS)
        .collect();
    let trimmed = truncated.trim();
    if trimmed.is_empty() {
        None
    } else {
        normalize_group_name(trimmed).ok()
    }
}

fn import_polygon_single_problem(
    ws: &Workspace,
    zip: &SafeZipContents,
    problem_xml: &str,
    fallback_stem: &str,
    opts: &PolygonImportOptions,
) -> Result<PolygonImportResult> {
    let parsed = parse_problem_xml(problem_xml)?;
    let slug = resolve_target_id(
        opts.target_id.as_deref(),
        parsed.short_name.as_deref(),
        fallback_stem,
    )?;

    ensure_problem_not_exists(ws, &slug)?;

    let effective_group = match opts.group.as_deref() {
        Some(g) => Some(normalize_group_name(g).map_err(xcpc_storage::Error::from)?),
        None => None,
    };

    let mut staged: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut warnings = Vec::new();
    let summary = stage_polygon_problem(
        zip,
        &parsed,
        &slug,
        None,
        effective_group.as_deref(),
        &mut staged,
        &mut warnings,
    )?;

    commit_staged_files(ws, &staged)?;
    if let Some(ref group) = effective_group {
        ws.ensure_group_registered(group)?;
    }

    Ok(PolygonImportResult {
        kind: PolygonImportKind::Problem,
        contest_id: None,
        group: effective_group,
        problems: vec![summary],
        warnings,
    })
}

fn import_polygon_contest(
    ws: &Workspace,
    zip: &SafeZipContents,
    contest_xml: &str,
    fallback_stem: &str,
    opts: &PolygonImportOptions,
) -> Result<PolygonImportResult> {
    let parsed_contest = parse_contest_xml(contest_xml)?;
    if parsed_contest.problems.is_empty() {
        return Err(PackageError::InvalidFormat(
            "contest.xml contains no <problem> entries".to_owned(),
        ));
    }

    let contest_name = pick_preferred_name(&parsed_contest.names)
        .or_else(|| parsed_contest.name_attr.clone())
        .unwrap_or_else(|| fallback_stem.to_owned());

    let effective_group = if let Some(ref g) = opts.group {
        Some(normalize_group_name(g).map_err(xcpc_storage::Error::from)?)
    } else if !opts.no_auto_group {
        sanitize_auto_group_name(&contest_name)
    } else {
        None
    };

    let preferred_contest_slug = if contest_name.chars().any(|c| c.is_ascii_alphabetic()) {
        Some(contest_name.as_str())
    } else {
        None
    };
    let contest_id = resolve_target_id(
        opts.target_id.as_deref(),
        preferred_contest_slug,
        fallback_stem,
    )?;
    ensure_contest_not_exists(ws, &contest_id)?;

    let mut staged: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut summaries = Vec::new();
    let mut contest_items = Vec::new();
    let mut used_slugs = HashSet::new();
    let mut detected_lang: Option<Language> = None;

    for (idx, pref) in parsed_contest.problems.iter().enumerate() {
        let label = pref
            .index
            .clone()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_ascii_uppercase())
            .or_else(|| label_for_index(idx))
            .unwrap_or_else(|| format!("P{}", idx + 1));

        let sub_prefix = locate_contest_subproblem_dir(zip, pref, &label).ok_or_else(|| {
            PackageError::InvalidFormat(format!(
                "contest.xml references problem {label:?} but its problem.xml was not found in archive"
            ))
        })?;

        let sub_zip = zip.subtree(&sub_prefix);
        let sub_xml_text = sub_zip.get_text("problem.xml").ok_or_else(|| {
            PackageError::InvalidFormat(format!("missing {sub_prefix}/problem.xml in archive"))
        })?;
        let sub_parsed = parse_problem_xml(&sub_xml_text)?;

        let base_slug = slugify_id(
            pref.short_name
                .as_deref()
                .or(sub_parsed.short_name.as_deref())
                .unwrap_or(&label),
            &format!("{contest_id}-{}", label.to_ascii_lowercase()),
        );

        let mut slug = base_slug.clone();
        if !used_slugs.insert(slug.clone()) {
            slug = slugify_id(
                &format!("{contest_id}-{base_slug}"),
                &format!("{contest_id}-p{}", idx + 1),
            );
            used_slugs.insert(slug.clone());
        }

        ensure_problem_not_exists(ws, &slug)?;

        let summary = stage_polygon_problem(
            &sub_zip,
            &sub_parsed,
            &slug,
            Some(label.clone()),
            effective_group.as_deref(),
            &mut staged,
            &mut warnings,
        )?;

        if detected_lang.is_none() {
            if summary.languages.iter().any(|l| l == "zh") {
                detected_lang = Some(Language::Chinese);
            } else if summary.languages.iter().any(|l| l == "en") {
                detected_lang = Some(Language::English);
            }
        }

        contest_items.push(ContestItem {
            id: slug,
            label,
            ..Default::default()
        });
        summaries.push(summary);
    }

    let contest_meta = ContestMeta {
        name: contest_name,
        language: detected_lang.unwrap_or(Language::Chinese),
        show_metadata: true,
        problems: contest_items,
        ..Default::default()
    };
    let contest_toml = toml::to_string_pretty(&contest_meta)
        .map_err(|e| PackageError::InvalidFormat(format!("serialize contest.toml: {e}")))?;
    staged.insert(
        format!("contests/{contest_id}/contest.toml"),
        contest_toml.into_bytes(),
    );

    commit_staged_files(ws, &staged)?;
    if let Some(ref group) = effective_group {
        ws.ensure_group_registered(group)?;
    }

    Ok(PolygonImportResult {
        kind: PolygonImportKind::Contest,
        contest_id: Some(contest_id),
        group: effective_group,
        problems: summaries,
        warnings,
    })
}

fn locate_contest_subproblem_dir(
    zip: &SafeZipContents,
    pref: &ContestProblemRef,
    label: &str,
) -> Option<String> {
    let mut candidates = Vec::new();
    if let Some(p) = &pref.path {
        candidates.push(p.trim_matches('/').to_owned());
    }
    if let Some(sn) = &pref.short_name {
        candidates.push(format!("problems/{sn}"));
        candidates.push(sn.clone());
    }
    if let Some(url) = &pref.url
        && let Some(slug) = url.trim_end_matches('/').rsplit('/').next()
        && !slug.is_empty()
    {
        candidates.push(format!("problems/{slug}"));
        candidates.push(slug.to_owned());
    }
    candidates.push(format!("problems/{}", label.to_ascii_lowercase()));
    candidates.push(format!("problems/{label}"));

    for cand in candidates {
        if zip.files.contains_key(&format!("{cand}/problem.xml")) {
            return Some(cand);
        }
    }

    // Fallback: match `<problem url="...">` inside any `*/problem.xml` in the archive.
    if let Some(target_url) = pref.url.as_deref().map(str::trim).filter(|u| !u.is_empty()) {
        for (path, bytes) in &zip.files {
            if let Some(dir) = path.strip_suffix("/problem.xml")
                && let Ok(text) = std::str::from_utf8(bytes)
                && let Ok(parsed) = parse_problem_xml(text)
                && parsed.url.as_deref().map(str::trim) == Some(target_url)
            {
                return Some(dir.to_owned());
            }
        }
    }
    None
}

fn stage_polygon_problem(
    zip: &SafeZipContents,
    xml: &PolygonProblemXml,
    slug: &str,
    label: Option<String>,
    group: Option<&str>,
    staged: &mut BTreeMap<String, Vec<u8>>,
    warnings: &mut Vec<PackageWarning>,
) -> Result<ImportedProblemSummary> {
    let prob_dir = format!("problems/{slug}");

    // 1. Resolve title & limits & sources.
    let mut title = pick_preferred_name(&xml.names)
        .or_else(|| xml.short_name.clone())
        .unwrap_or_else(|| slug.to_owned());

    let limits = Limits {
        time: xml.time_limit_ms.map(format_time_limit_ms),
        memory: xml.memory_limit_bytes.map(format_memory_limit_bytes),
        input: xml.input_file.clone().filter(|s| !s.is_empty()),
        output: xml.output_file.clone().filter(|s| !s.is_empty()),
    };

    let mut sources = Vec::new();
    if xml.url.is_some() || xml.short_name.is_some() {
        sources.push(Source {
            platform: "polygon".to_owned(),
            id: xml.short_name.clone().unwrap_or_else(|| slug.to_owned()),
            url: xml.url.clone().filter(|s| !s.is_empty()),
            difficulty: None,
        });
    }

    // 2. Statements & assets.
    let (languages, asset_names, stmt_title) =
        stage_statements_and_assets(zip, xml, &prob_dir, staged, warnings);
    if (title == slug || title.trim().is_empty())
        && let Some(t) = stmt_title
        && !t.trim().is_empty()
    {
        title = t;
    }

    // 3. Resources (`<files><resources>`) & attachments (`<files><attachments>`).
    stage_resources(zip, xml, &prob_dir, staged, warnings);
    let attachment_specs = stage_attachments(zip, xml, &prob_dir, staged, warnings);

    // 4. Generators (`<files><executables>`).
    let mut cpp_generators: HashSet<String> = HashSet::new();
    let mut seen_gen_paths: HashSet<String> = HashSet::new();
    let mut used_gen_files: HashSet<String> = HashSet::new();
    let mut used_gen_stems: HashSet<String> = HashSet::new();
    for exe in &xml.executables {
        if !seen_gen_paths.insert(exe.path.clone()) {
            continue;
        }
        let Some(bytes) = zip.get_bytes(&exe.path) else {
            continue;
        };
        let orig_fname = file_name_of(&exe.path);
        let is_cpp = is_cpp_source(&exe.source_type, &exe.path);
        let (fname, stem, collided) = disambiguate_staged_name(
            &orig_fname,
            &used_gen_files,
            if is_cpp { Some(&used_gen_stems) } else { None },
            |name| {
                Path::new(name)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(name)
                    .to_owned()
            },
        );
        used_gen_files.insert(fname.clone());
        let dest = format!("{prob_dir}/generators/{fname}");
        staged.insert(dest.clone(), bytes.to_vec());

        if collided {
            warnings.push(PackageWarning::with_path(
                "generator_name_collision",
                format!(
                    "generator `{}` collided with an existing generator filename or stem; staged as `{fname}`",
                    exe.path
                ),
                dest.clone(),
            ));
        }

        if is_cpp {
            used_gen_stems.insert(stem.clone());
            cpp_generators.insert(stem);
        } else {
            warnings.push(PackageWarning::with_path(
                "non_cpp_program",
                format!(
                    "non-C++ generator `{fname}` (type={:?}) was preserved; tests using it will fall back to static inputs",
                    exe.source_type
                ),
                dest,
            ));
        }
    }
    let generators_count = used_gen_files.len();

    // 5. Samples, `[[subtask]]`, and `[[test]]` specs.
    let mut samples_count = 0usize;
    let mut test_specs: Vec<TestSpec> = Vec::new();
    let mut non_sample_group_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut non_sample_group_points: BTreeMap<String, f64> = BTreeMap::new();
    let mut sample_group_points: BTreeMap<String, f64> = BTreeMap::new();
    let mut sample_only_groups: HashSet<String> = HashSet::new();
    let mut staged_group_samples: Vec<(String, String)> = Vec::new();
    let has_defined_groups = !xml.groups.is_empty();

    for (idx0, test) in xml.tests.iter().enumerate() {
        let idx = idx0 + 1;
        let in_zip = format_printf_pattern(&xml.input_pattern, idx);
        let ans_zip = format_printf_pattern(&xml.answer_pattern, idx);

        if test.sample {
            samples_count += 1;
            let stem = format!("{samples_count:02}");
            let sample_rel = format!("samples/{stem}.in");
            let has_in = if let Some(in_bytes) = zip.get_bytes(&in_zip) {
                staged.insert(format!("{prob_dir}/{sample_rel}"), in_bytes.to_vec());
                true
            } else {
                false
            };
            if let Some(ans_bytes) = zip.get_bytes(&ans_zip) {
                staged.insert(format!("{prob_dir}/samples/{stem}.ans"), ans_bytes.to_vec());
            }
            if let Some(ref g) = test.group {
                sample_only_groups.insert(g.clone());
                if let Some(pts) = test.points {
                    *sample_group_points.entry(g.clone()).or_insert(0.0) += pts;
                }
                if has_defined_groups && has_in {
                    staged_group_samples.push((sample_rel, g.clone()));
                }
            }
            continue;
        }

        let test_subtask = if has_defined_groups {
            test.group.clone()
        } else {
            None
        };
        if let Some(ref g) = test_subtask {
            *non_sample_group_counts.entry(g.clone()).or_insert(0) += 1;
            if let Some(pts) = test.points {
                *non_sample_group_points.entry(g.clone()).or_insert(0.0) += pts;
            }
        }

        // Non-sample test: prefer declarative `[[test]] gen = ...` when C++ generator exists & no `from-file`.
        let mut used_generator = false;
        if test.method == "generated"
            && test.from_file.is_none()
            && let Some(cmd) = test.cmd.as_deref().map(str::trim).filter(|s| !s.is_empty())
            && let Some(tokens) = shlex::split(cmd)
            && let Some(gen_name) = tokens.first()
            && cpp_generators.contains(gen_name)
        {
            let args = if tokens.len() > 1 {
                shlex::try_join(tokens[1..].iter().map(String::as_str)).ok()
            } else {
                None
            };
            test_specs.push(TestSpec {
                generator: Some(gen_name.clone()),
                args,
                subtask: test_subtask.clone(),
                ..Default::default()
            });
            used_generator = true;
        }

        if !used_generator {
            if let Some(in_bytes) = zip.get_bytes(&in_zip) {
                let rel_file = format!("tests/{idx:02}.in");
                staged.insert(format!("{prob_dir}/{rel_file}"), in_bytes.to_vec());
                test_specs.push(TestSpec {
                    file: Some(rel_file.clone()),
                    subtask: test_subtask,
                    ..Default::default()
                });
                if test.from_file.is_some() {
                    warnings.push(PackageWarning::with_path(
                        "fallback_static_test",
                        format!(
                            "test #{idx} uses Polygon multi-test `from-file`; imported as static input `{rel_file}`"
                        ),
                        format!("{prob_dir}/{rel_file}"),
                    ));
                } else if test.method == "generated" {
                    warnings.push(PackageWarning::with_path(
                        "fallback_static_test",
                        format!(
                            "test #{idx} generator source not available as C++; imported as static input `{rel_file}`"
                        ),
                        format!("{prob_dir}/{rel_file}"),
                    ));
                }
            } else {
                warnings.push(PackageWarning::new(
                    "missing_test_input",
                    format!("test #{idx} input `{in_zip}` was not found in archive"),
                ));
            }
        }
    }

    // Build `[[subtask]]` specs from `<groups>`, dropping sample-only 0-point groups that have
    // no non-sample tests (standard Polygon convention for group "0" samples).
    let dropped_sample_groups: HashSet<String> = xml
        .groups
        .iter()
        .filter(|g| {
            let non_sample_cnt = non_sample_group_counts.get(&g.name).copied().unwrap_or(0);
            let pts = g
                .points
                .or_else(|| sample_group_points.get(&g.name).copied())
                .unwrap_or(0.0);
            non_sample_cnt == 0 && pts == 0.0 && sample_only_groups.contains(&g.name)
        })
        .map(|g| g.name.clone())
        .collect();

    let subtask_specs: Vec<SubtaskSpec> = xml
        .groups
        .iter()
        .filter(|g| !dropped_sample_groups.contains(&g.name))
        .map(|g| {
            let raw_points = g
                .points
                .or_else(|| {
                    match (
                        non_sample_group_points.get(&g.name).copied(),
                        sample_group_points.get(&g.name).copied(),
                    ) {
                        (Some(a), Some(b)) => Some(a + b),
                        (Some(a), None) => Some(a),
                        (None, Some(b)) => Some(b),
                        (None, None) => None,
                    }
                })
                .unwrap_or(0.0);
            let score = if raw_points.is_finite() && raw_points > 0.0 {
                raw_points.round() as u32
            } else {
                0
            };
            let scoring = match g.points_policy.as_deref() {
                Some("each-test") => SubtaskScoring::Sum,
                _ => SubtaskScoring::Min,
            };
            let depends = g
                .dependencies
                .iter()
                .filter(|d| !dropped_sample_groups.contains(d.as_str()))
                .cloned()
                .collect();
            SubtaskSpec {
                id: g.name.clone(),
                score,
                depends,
                scoring,
            }
        })
        .collect();

    // Include every staged sample test whose group is in `kept_subtasks`, including mixed
    // `complete-group` subtasks without per-test points. `expand_tests` deduplicates explicit
    // `samples/<stem>.in` specs against automatic `samples/` discovery.
    let kept_subtasks: HashSet<&str> = subtask_specs.iter().map(|s| s.id.as_str()).collect();
    for (sample_rel, group_name) in &staged_group_samples {
        if kept_subtasks.contains(group_name.as_str()) {
            test_specs.push(TestSpec {
                file: Some(sample_rel.clone()),
                subtask: Some(group_name.clone()),
                ..Default::default()
            });
        }
    }

    // Fallback: if no samples were marked in problem.xml, look for `statement-sections/<lang>/example.NN`.
    if samples_count == 0 {
        samples_count = stage_statement_section_examples(zip, &prob_dir, staged);
    }

    // 5. Checker + checker self-tests.
    let checker_name = stage_checker(zip, xml, &prob_dir, staged, warnings);

    // 6. Validator + validator self-tests.
    let has_validator = stage_validator(zip, xml, &prob_dir, staged, warnings);

    // 7. Interactor (`<assets><interactor>` -> `interactor.cpp`).
    let has_interactor = stage_interactor(zip, xml, &prob_dir, staged, warnings);

    // 8. Solutions (`<assets><solutions>`).
    let mut solutions_map: BTreeMap<String, SolutionSpec> = BTreeMap::new();
    let mut seen_sol_paths: HashSet<String> = HashSet::new();
    let mut used_sol_files: HashSet<String> = HashSet::new();
    let mut used_sol_stems: HashSet<String> = HashSet::new();
    let mut has_main = false;
    for sol in &xml.solutions {
        if !seen_sol_paths.insert(sol.path.clone()) {
            continue;
        }
        let Some(bytes) = zip.get_bytes(&sol.path) else {
            continue;
        };
        let orig_fname = file_name_of(&sol.path);
        let is_cpp = is_cpp_source(&sol.source_type, &sol.path);
        let (fname, logical_stem, collided) = disambiguate_staged_name(
            &orig_fname,
            &used_sol_files,
            if is_cpp { Some(&used_sol_stems) } else { None },
            solution_logical_stem,
        );
        used_sol_files.insert(fname.clone());
        let dest = format!("{prob_dir}/solutions/{fname}");
        staged.insert(dest.clone(), bytes.to_vec());

        if collided {
            warnings.push(PackageWarning::with_path(
                "solution_name_collision",
                format!(
                    "solution `{}` collided with an existing solution filename or logical stem; staged as `{fname}`",
                    sol.path
                ),
                dest.clone(),
            ));
        }

        if !is_cpp {
            warnings.push(PackageWarning::with_path(
                "non_cpp_program",
                format!(
                    "non-C++ solution `{fname}` (type={:?}) was preserved in solutions/ but excluded from C++ [solutions.*] verification",
                    sol.source_type
                ),
                dest,
            ));
            continue;
        }

        used_sol_stems.insert(logical_stem.clone());
        let (is_main, expect) = map_polygon_solution_tag(&sol.tag);
        let main_flag = if is_main && !has_main {
            has_main = true;
            Some(true)
        } else {
            None
        };
        solutions_map.insert(
            logical_stem,
            SolutionSpec {
                main: main_flag,
                expect: Some(expect),
                tags: None,
                score: None,
                subtasks: BTreeMap::new(),
            },
        );
    }
    let solutions_count = used_sol_files.len();

    // 9. Build and serialize `problem.toml`.
    let package_checker = if has_interactor && xml.checker.is_none() {
        None
    } else {
        Some(checker_name.clone())
    };
    let meta = ProblemMeta {
        title: title.clone(),
        group: group.map(str::to_owned),
        limits,
        sources,
        package: Some(PackageConfig {
            checker: package_checker,
            runs: xml.run_count,
        }),
        attachment: attachment_specs,
        subtask: subtask_specs.clone(),
        test: test_specs.clone(),
        solutions: solutions_map,
        ..Default::default()
    };

    let toml_text = toml::to_string_pretty(&meta)
        .map_err(|e| PackageError::InvalidFormat(format!("serialize problem.toml: {e}")))?;
    staged.insert(format!("{prob_dir}/problem.toml"), toml_text.into_bytes());

    Ok(ImportedProblemSummary {
        id: slug.to_owned(),
        label,
        title,
        languages,
        samples_count,
        tests_count: test_specs.len(),
        generators_count,
        solutions_count,
        has_validator,
        has_interactor,
        runs: xml.run_count,
        subtasks_count: subtask_specs.len(),
        checker: checker_name,
        assets_count: asset_names.len(),
    })
}

fn stage_statements_and_assets(
    zip: &SafeZipContents,
    xml: &PolygonProblemXml,
    prob_dir: &str,
    staged: &mut BTreeMap<String, Vec<u8>>,
    warnings: &mut Vec<PackageWarning>,
) -> (Vec<String>, HashSet<String>, Option<String>) {
    // Collect available languages from both `statement-sections/<lang>/` and `<statements>`.
    let mut raw_langs: Vec<String> = Vec::new();
    for key in zip.files.keys() {
        if let Some(rest) = key.strip_prefix("statement-sections/")
            && let Some((lang, _)) = rest.split_once('/')
            && !raw_langs.iter().any(|l| l == lang)
        {
            raw_langs.push(lang.to_owned());
        }
    }
    for st in &xml.statements {
        if !raw_langs.iter().any(|l| l == &st.language) {
            raw_langs.push(st.language.clone());
        }
    }

    let mut written_langs = Vec::new();
    let mut copied_assets: HashSet<String> = HashSet::new();
    let mut first_title: Option<String> = None;
    let mut wrote_editorial = false;

    for raw_lang in &raw_langs {
        let mapped_lang = map_polygon_language(raw_lang);
        let (target_file, render_lang, lang_code) = match mapped_lang {
            Some(Language::Chinese) => ("statement.zh.md", Language::Chinese, "zh"),
            Some(Language::English) => ("statement.en.md", Language::English, "en"),
            None => {
                if raw_langs.len() > 1 {
                    warnings.push(PackageWarning::new(
                        "unsupported_statement_language",
                        format!("skipped statement in unsupported language `{raw_lang}`"),
                    ));
                    continue;
                }
                warnings.push(PackageWarning::new(
                    "unsupported_statement_language",
                    format!(
                        "statement language `{raw_lang}` is not Chinese/English; imported as `statement.md`"
                    ),
                ));
                ("statement.md", Language::English, "default")
            }
        };

        let sec_prefix = format!("statement-sections/{raw_lang}");
        let has_sections = zip
            .files
            .keys()
            .any(|k| k.starts_with(&format!("{sec_prefix}/")) && k.ends_with(".tex"));

        let sections = if has_sections {
            PolygonTexSections {
                title: zip
                    .get_text(&format!("{sec_prefix}/name.tex"))
                    .map(|s| clean_tex_title(&s))
                    .filter(|s| !s.is_empty()),
                legend: zip
                    .get_text(&format!("{sec_prefix}/legend.tex"))
                    .unwrap_or_default(),
                input: zip
                    .get_text(&format!("{sec_prefix}/input.tex"))
                    .unwrap_or_default(),
                output: zip
                    .get_text(&format!("{sec_prefix}/output.tex"))
                    .unwrap_or_default(),
                interaction: zip
                    .get_text(&format!("{sec_prefix}/interaction.tex"))
                    .unwrap_or_default(),
                notes: zip
                    .get_text(&format!("{sec_prefix}/notes.tex"))
                    .unwrap_or_default(),
                scoring: zip
                    .get_text(&format!("{sec_prefix}/scoring.tex"))
                    .unwrap_or_default(),
                tutorial: zip.get_text(&format!("{sec_prefix}/tutorial.tex")),
            }
        } else {
            let tex_path = xml
                .statements
                .iter()
                .find(|s| s.language == *raw_lang)
                .map(|s| s.path.clone())
                .unwrap_or_else(|| format!("statements/{raw_lang}/problem.tex"));
            match zip.get_text(&tex_path) {
                Some(tex) => parse_polygon_problem_tex(&tex),
                None => continue,
            }
        };

        if first_title.is_none() && sections.title.is_some() {
            first_title = sections.title.clone();
        }

        let converted = assemble_statement_markdown(&sections, render_lang, warnings, &sec_prefix);
        if !converted.markdown.trim().is_empty() {
            staged.insert(
                format!("{prob_dir}/{target_file}"),
                converted.markdown.into_bytes(),
            );
            written_langs.push(lang_code.to_owned());
        }

        // Convert optional tutorial.tex -> editorial.md (first language that has one).
        if !wrote_editorial
            && let Some(ref tut) = sections.tutorial
            && !tut.trim().is_empty()
        {
            let conv_tut =
                convert_latex_fragment(tut, warnings, &format!("{sec_prefix}/tutorial.tex"));
            if !conv_tut.markdown.trim().is_empty() {
                staged.insert(
                    format!("{prob_dir}/editorial.md"),
                    format!("{}\n", conv_tut.markdown.trim()).into_bytes(),
                );
                wrote_editorial = true;
                for img in conv_tut.images {
                    copy_statement_asset(
                        zip,
                        raw_lang,
                        &img,
                        prob_dir,
                        staged,
                        &mut copied_assets,
                        warnings,
                    );
                }
            }
        }

        for img in converted.images {
            copy_statement_asset(
                zip,
                raw_lang,
                &img,
                prob_dir,
                staged,
                &mut copied_assets,
                warnings,
            );
        }
    }

    if written_langs.is_empty() {
        warnings.push(PackageWarning::with_path(
            "missing_statement",
            "no TeX statement found in archive; created empty placeholder statement.md",
            format!("{prob_dir}/statement.md"),
        ));
        staged.insert(format!("{prob_dir}/statement.md"), Vec::new());
        written_langs.push("default".to_owned());
    }

    (written_langs, copied_assets, first_title)
}

fn copy_statement_asset(
    zip: &SafeZipContents,
    raw_lang: &str,
    raw_img: &str,
    prob_dir: &str,
    staged: &mut BTreeMap<String, Vec<u8>>,
    copied_assets: &mut HashSet<String>,
    warnings: &mut Vec<PackageWarning>,
) {
    let fname = file_name_of(raw_img);
    if copied_assets.contains(&fname) {
        return;
    }
    let search_paths = [
        format!("statement-sections/{raw_lang}/{raw_img}"),
        format!("statement-sections/{raw_lang}/{fname}"),
        format!("statements/{raw_lang}/{raw_img}"),
        format!("statements/{raw_lang}/{fname}"),
        format!("files/{fname}"),
        raw_img.to_owned(),
    ];
    for cand in &search_paths {
        if let Some(bytes) = zip.get_bytes(cand) {
            staged.insert(format!("{prob_dir}/assets/{fname}"), bytes.to_vec());
            copied_assets.insert(fname);
            return;
        }
    }
    warnings.push(PackageWarning::with_path(
        "asset_missing",
        format!("referenced statement image `{raw_img}` was not found in archive"),
        format!("{prob_dir}/assets/{fname}"),
    ));
}

fn stage_statement_section_examples(
    zip: &SafeZipContents,
    prob_dir: &str,
    staged: &mut BTreeMap<String, Vec<u8>>,
) -> usize {
    let mut count = 0usize;
    // Find first `statement-sections/<lang>/example.01`
    let lang = zip.files.keys().find_map(|k| {
        let rest = k.strip_prefix("statement-sections/")?;
        let (l, file) = rest.split_once('/')?;
        file.starts_with("example.").then(|| l.to_owned())
    });
    let Some(lang) = lang else {
        return 0;
    };
    for idx in 1..=99 {
        let in_key = format!("statement-sections/{lang}/example.{idx:02}");
        let ans_key = format!("statement-sections/{lang}/example.{idx:02}.a");
        if let (Some(in_b), Some(ans_b)) = (zip.get_bytes(&in_key), zip.get_bytes(&ans_key)) {
            count += 1;
            staged.insert(format!("{prob_dir}/samples/{count:02}.in"), in_b.to_vec());
            staged.insert(format!("{prob_dir}/samples/{count:02}.ans"), ans_b.to_vec());
        } else {
            break;
        }
    }
    count
}

fn stage_checker(
    zip: &SafeZipContents,
    xml: &PolygonProblemXml,
    prob_dir: &str,
    staged: &mut BTreeMap<String, Vec<u8>>,
    warnings: &mut Vec<PackageWarning>,
) -> String {
    let Some(ref checker) = xml.checker else {
        return "wcmp".to_owned();
    };

    // Map `std::wcmp.cpp` or `std::wcmp` -> `wcmp` if in STANDARD_CHECKERS.
    if let Some(ref name) = checker.name {
        let trimmed = name.trim();
        let no_prefix = trimmed.strip_prefix("std::").unwrap_or(trimmed);
        let stripped = no_prefix.strip_suffix(".cpp").unwrap_or(no_prefix);
        if is_standard_checker(stripped) {
            return stripped.to_owned();
        }
    }

    // Custom checker.
    if let Some(ref src_path) = checker.source_path
        && let Some(bytes) = zip.get_bytes(src_path)
    {
        if is_cpp_source(&checker.source_type, src_path) {
            staged.insert(format!("{prob_dir}/checker.cpp"), bytes.to_vec());

            // Import checker self-tests if present.
            if let Some(ref ts) = checker.testset {
                for (i0, verdict) in ts.verdicts.iter().enumerate() {
                    let idx = i0 + 1;
                    let prefix = match verdict.as_str() {
                        "ok" => "ok",
                        "wrong-answer" => "wa",
                        "presentation-error" => "pe",
                        _ => continue,
                    };
                    let in_key = format_printf_pattern(&ts.input_pattern, idx);
                    let out_key = format_printf_pattern(&ts.output_pattern, idx);
                    let ans_key = format_printf_pattern(&ts.answer_pattern, idx);
                    if let (Some(in_b), Some(out_b), Some(ans_b)) = (
                        zip.get_bytes(&in_key),
                        zip.get_bytes(&out_key),
                        zip.get_bytes(&ans_key),
                    ) {
                        let case_dir = format!("{prob_dir}/tests/checker/{prefix}-{idx:02}");
                        staged.insert(format!("{case_dir}/in"), in_b.to_vec());
                        staged.insert(format!("{case_dir}/out"), out_b.to_vec());
                        staged.insert(format!("{case_dir}/ans"), ans_b.to_vec());
                    }
                }
            }
            return "checker.cpp".to_owned();
        } else {
            let fname = file_name_of(src_path);
            let dest = format!("{prob_dir}/{fname}");
            staged.insert(dest.clone(), bytes.to_vec());
            warnings.push(PackageWarning::with_path(
                "non_cpp_program",
                format!(
                    "non-C++ checker `{fname}` (type={:?}) was preserved; falling back to `wcmp` in problem.toml",
                    checker.source_type
                ),
                dest,
            ));
        }
    }

    "wcmp".to_owned()
}

fn stage_validator(
    zip: &SafeZipContents,
    xml: &PolygonProblemXml,
    prob_dir: &str,
    staged: &mut BTreeMap<String, Vec<u8>>,
    warnings: &mut Vec<PackageWarning>,
) -> bool {
    let Some(primary) = xml.validators.first() else {
        return false;
    };

    let mut has_primary = false;
    if let Some(bytes) = zip.get_bytes(&primary.source_path) {
        if !is_cpp_source(&primary.source_type, &primary.source_path) {
            let fname = file_name_of(&primary.source_path);
            let dest = format!("{prob_dir}/{fname}");
            staged.insert(dest.clone(), bytes.to_vec());
            warnings.push(PackageWarning::with_path(
                "non_cpp_program",
                format!(
                    "non-C++ validator `{fname}` (type={:?}) was preserved but cannot be executed by xcpc-judge",
                    primary.source_type
                ),
                dest,
            ));
        } else {
            staged.insert(format!("{prob_dir}/validator.cpp"), bytes.to_vec());
            stage_validator_testset(zip, primary, &format!("{prob_dir}/tests/validator"), staged);
            has_primary = true;
        }
    }

    // Preserve any additional validators beyond the primary one and warn that only the
    // primary validator runs automatically.
    let mut used_extra_names: HashSet<String> = HashSet::new();
    for (extra_idx, val) in xml.validators.iter().enumerate().skip(1) {
        let Some(bytes) = zip.get_bytes(&val.source_path) else {
            continue;
        };
        let orig_fname = file_name_of(&val.source_path);
        let (fname, _, _) = disambiguate_staged_name(&orig_fname, &used_extra_names, None, |n| {
            Path::new(n)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(n)
                .to_owned()
        });
        used_extra_names.insert(fname.clone());
        let rel_dest = format!("validators/{fname}");
        let dest = format!("{prob_dir}/{rel_dest}");
        staged.insert(dest.clone(), bytes.to_vec());
        stage_validator_testset(
            zip,
            val,
            &format!("{prob_dir}/tests/validator-{}", extra_idx + 1),
            staged,
        );
        warnings.push(PackageWarning::with_path(
            "multiple_validators",
            format!(
                "additional validator `{}` was staged to `{rel_dest}`, but only the primary validator runs automatically",
                val.source_path
            ),
            dest,
        ));
    }

    has_primary
}

fn stage_validator_testset(
    zip: &SafeZipContents,
    val: &PolygonValidator,
    base_dir: &str,
    staged: &mut BTreeMap<String, Vec<u8>>,
) {
    let Some(ref ts) = val.testset else {
        return;
    };
    let mut valid_idx = 0usize;
    let mut invalid_idx = 0usize;
    for (i0, verdict) in ts.verdicts.iter().enumerate() {
        let idx = i0 + 1;
        let in_key = format_printf_pattern(&ts.input_pattern, idx);
        let Some(in_b) = zip.get_bytes(&in_key) else {
            continue;
        };
        match verdict.as_str() {
            "valid" => {
                valid_idx += 1;
                staged.insert(format!("{base_dir}/valid/{valid_idx:02}.in"), in_b.to_vec());
            }
            "invalid" => {
                invalid_idx += 1;
                staged.insert(
                    format!("{base_dir}/invalid/{invalid_idx:02}.in"),
                    in_b.to_vec(),
                );
            }
            _ => {}
        }
    }
}

fn stage_resources(
    zip: &SafeZipContents,
    xml: &PolygonProblemXml,
    prob_dir: &str,
    staged: &mut BTreeMap<String, Vec<u8>>,
    warnings: &mut Vec<PackageWarning>,
) {
    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut used_resource_files: HashSet<String> = HashSet::new();
    for res in &xml.resources {
        if !seen_paths.insert(res.path.clone()) {
            continue;
        }
        let Some(bytes) = zip.get_bytes(&res.path) else {
            continue;
        };
        let orig_fname = file_name_of(&res.path);
        if orig_fname == "testlib.h" {
            let dest = format!("{prob_dir}/testlib.h");
            staged.entry(dest).or_insert_with(|| bytes.to_vec());
            continue;
        }

        let (fname, _, collided) =
            disambiguate_staged_name(&orig_fname, &used_resource_files, None, |n| {
                Path::new(n)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(n)
                    .to_owned()
            });
        used_resource_files.insert(fname.clone());
        let dest = format!("{prob_dir}/resources/{fname}");
        staged.insert(dest.clone(), bytes.to_vec());

        if collided {
            warnings.push(PackageWarning::with_path(
                "resource_name_collision",
                format!(
                    "resource `{}` collided with an existing resource filename; staged as `resources/{fname}`",
                    res.path
                ),
                dest.clone(),
            ));
        }

        if is_cpp_header(&res.file_type, &res.path) {
            warnings.push(PackageWarning::with_path(
                "resource_header_include_check",
                format!(
                    "custom resource header `{orig_fname}` was staged to `resources/{fname}`; verify `#include` paths if problem sources include it"
                ),
                dest,
            ));
        }
    }
}

fn stage_attachments(
    zip: &SafeZipContents,
    xml: &PolygonProblemXml,
    prob_dir: &str,
    staged: &mut BTreeMap<String, Vec<u8>>,
    warnings: &mut Vec<PackageWarning>,
) -> Vec<AttachmentSpec> {
    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut used_attachment_files: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for att in &xml.attachments {
        if !seen_paths.insert(att.path.clone()) {
            continue;
        }
        let Some(bytes) = zip.get_bytes(&att.path) else {
            continue;
        };
        let orig_fname = file_name_of(&att.path);
        let (fname, _, collided) =
            disambiguate_staged_name(&orig_fname, &used_attachment_files, None, |n| {
                Path::new(n)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(n)
                    .to_owned()
            });
        used_attachment_files.insert(fname.clone());
        let rel = format!("attachments/{fname}");
        let dest = format!("{prob_dir}/{rel}");
        staged.insert(dest.clone(), bytes.to_vec());

        if collided {
            warnings.push(PackageWarning::with_path(
                "attachment_name_collision",
                format!(
                    "attachment `{}` collided with an existing attachment filename; staged as `{rel}`",
                    att.path
                ),
                dest,
            ));
        }

        out.push(AttachmentSpec {
            file: rel,
            name: None,
        });
    }
    out
}

fn solution_logical_stem(fname: &str) -> String {
    xcpc_judge::SourceLanguage::logical_stem(Path::new(fname)).unwrap_or_else(|| {
        Path::new(fname)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(fname)
            .to_owned()
    })
}

fn disambiguate_staged_name<F>(
    orig_fname: &str,
    used_files: &HashSet<String>,
    used_stems: Option<&HashSet<String>>,
    stem_of: F,
) -> (String, String, bool)
where
    F: Fn(&str) -> String,
{
    let orig_stem = stem_of(orig_fname);
    let collides =
        used_files.contains(orig_fname) || used_stems.is_some_and(|s| s.contains(&orig_stem));
    if !collides {
        return (orig_fname.to_owned(), orig_stem, false);
    }

    let path = Path::new(orig_fname);
    let base_stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(orig_fname);
    let ext_suffix = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();

    for n in 2usize.. {
        let cand_fname = format!("{base_stem}_{n}{ext_suffix}");
        let cand_stem = stem_of(&cand_fname);
        if !used_files.contains(&cand_fname) && !used_stems.is_some_and(|s| s.contains(&cand_stem))
        {
            return (cand_fname, cand_stem, true);
        }
    }
    unreachable!()
}

fn is_cpp_header(file_type: &str, path: &str) -> bool {
    let t = file_type.trim().to_ascii_lowercase();
    if t.starts_with("h.") || t == "h" || t.contains("header") {
        return true;
    }
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "h" | "hpp" | "hh" | "hxx")
}

fn stage_interactor(
    zip: &SafeZipContents,
    xml: &PolygonProblemXml,
    prob_dir: &str,
    staged: &mut BTreeMap<String, Vec<u8>>,
    warnings: &mut Vec<PackageWarning>,
) -> bool {
    let Some(ref interactor) = xml.interactor else {
        return false;
    };
    let Some(bytes) = zip.get_bytes(&interactor.path) else {
        warnings.push(PackageWarning::with_path(
            "missing_interactor_source",
            format!(
                "interactor source `{}` referenced in problem.xml was not found in archive",
                interactor.path
            ),
            format!("{prob_dir}/interactor.cpp"),
        ));
        return false;
    };

    if !is_cpp_source(&interactor.source_type, &interactor.path) {
        let fname = file_name_of(&interactor.path);
        let dest = format!("{prob_dir}/{fname}");
        staged.insert(dest.clone(), bytes.to_vec());
        warnings.push(PackageWarning::with_path(
            "non_cpp_program",
            format!(
                "non-C++ interactor `{fname}` (type={:?}) was preserved but cannot be executed by xcpc-judge",
                interactor.source_type
            ),
            dest,
        ));
        return false;
    }

    staged.insert(format!("{prob_dir}/interactor.cpp"), bytes.to_vec());
    true
}

fn commit_staged_files(ws: &Workspace, staged: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    // Pre-validate every single destination path before writing anything.
    for rel in staged.keys() {
        ws.check_writable(rel)?;
        ws.resolve(rel)?;
    }
    for (rel, bytes) in staged {
        ws.write(rel, bytes)?;
    }
    Ok(())
}

fn ensure_problem_not_exists(ws: &Workspace, slug: &str) -> Result<()> {
    let dir = ws.resolve(&format!("problems/{slug}"))?;
    if dir.exists() {
        return Err(PackageError::TargetExists {
            kind: "problem",
            id: slug.to_owned(),
        });
    }
    Ok(())
}

fn ensure_contest_not_exists(ws: &Workspace, id: &str) -> Result<()> {
    let dir = ws.resolve(&format!("contests/{id}"))?;
    if dir.exists() {
        return Err(PackageError::TargetExists {
            kind: "contest",
            id: id.to_owned(),
        });
    }
    Ok(())
}

fn resolve_target_id(
    explicit: Option<&str>,
    preferred: Option<&str>,
    fallback: &str,
) -> Result<String> {
    if let Some(id) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        check_id(id).map_err(xcpc_storage::Error::from)?;
        return Ok(id.to_owned());
    }
    let raw = preferred
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback);
    Ok(slugify_id(raw, "imported"))
}

/// Normalizes an arbitrary string into a valid XCPC slug (`[a-z0-9][a-z0-9_-]*`, len <= 64).
pub(crate) fn slugify_id(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !out.is_empty() && !prev_dash {
            out.push(if ch == '_' { '_' } else { '-' });
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches(['-', '_']).to_owned();
    let mut candidate = if trimmed.is_empty() {
        fallback.to_ascii_lowercase()
    } else {
        trimmed
    };
    if candidate.len() > 64 {
        candidate.truncate(64);
        candidate = candidate.trim_matches(['-', '_']).to_owned();
    }
    if check_id(&candidate).is_ok() {
        candidate
    } else {
        "imported".to_owned()
    }
}

fn map_polygon_language(raw: &str) -> Option<Language> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "chinese" | "zh" | "zh-cn" | "zh_cn" | "zh-hans" => Some(Language::Chinese),
        "english" | "en" | "en-us" | "en_us" => Some(Language::English),
        _ => None,
    }
}

fn pick_preferred_name(names: &[(String, String)]) -> Option<String> {
    for want in ["chinese", "zh", "english", "en"] {
        if let Some((_, val)) = names
            .iter()
            .find(|(l, v)| l.eq_ignore_ascii_case(want) && !v.trim().is_empty())
        {
            return Some(val.trim().to_owned());
        }
    }
    names
        .iter()
        .find(|(_, v)| !v.trim().is_empty())
        .map(|(_, v)| v.trim().to_owned())
}

fn map_polygon_solution_tag(tag: &str) -> (bool, ExpectVerdict) {
    match tag.trim().to_ascii_lowercase().as_str() {
        "main" => (true, ExpectVerdict::Single("AC".to_owned())),
        "accepted" => (false, ExpectVerdict::Single("AC".to_owned())),
        "wrong-answer" => (false, ExpectVerdict::Single("WA".to_owned())),
        "time-limit-exceeded" => (false, ExpectVerdict::Single("TLE".to_owned())),
        "time-limit-exceeded-or-accepted" => (
            false,
            ExpectVerdict::Multiple(vec!["TLE".to_owned(), "AC".to_owned()]),
        ),
        "time-limit-exceeded-or-memory-limit-exceeded" => (
            false,
            ExpectVerdict::Multiple(vec!["TLE".to_owned(), "MLE".to_owned()]),
        ),
        "memory-limit-exceeded" => (false, ExpectVerdict::Single("MLE".to_owned())),
        "presentation-error" => (false, ExpectVerdict::Single("PE".to_owned())),
        "rejected" | "failed" => (
            false,
            ExpectVerdict::Multiple(vec![
                "WA".to_owned(),
                "TLE".to_owned(),
                "MLE".to_owned(),
                "RE".to_owned(),
                "PE".to_owned(),
            ]),
        ),
        _ => (false, ExpectVerdict::Single("ANY".to_owned())),
    }
}

fn is_cpp_source(source_type: &str, path: &str) -> bool {
    let t = source_type.trim().to_ascii_lowercase();
    if t.starts_with("cpp") || t.contains("g++") || t.contains("c++") {
        return true;
    }
    if !t.is_empty() {
        return false;
    }
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(ext.as_str(), "cpp" | "cc" | "cxx")
}

fn format_time_limit_ms(ms: u64) -> String {
    if ms.is_multiple_of(1000) {
        format!("{}s", ms / 1000)
    } else if ms >= 1000 && ms.is_multiple_of(100) {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else {
        format!("{ms}ms")
    }
}

fn format_memory_limit_bytes(bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    if bytes.is_multiple_of(MIB) {
        format!("{}MB", bytes / MIB)
    } else {
        format!("{}KB", bytes.div_ceil(1024))
    }
}

/// Formats a simple Polygon printf-style path pattern like `tests/%02d` or `tests/%03d.a`.
fn format_printf_pattern(pattern: &str, idx: usize) -> String {
    if let Some(pct) = pattern.find('%') {
        let rest = &pattern[pct + 1..];
        if let Some(d_pos) = rest.find('d') {
            let spec = &rest[..d_pos];
            let width: usize = spec.trim_start_matches('0').parse().unwrap_or(0);
            let zero_pad = spec.starts_with('0');
            let formatted = if zero_pad && width > 0 {
                format!("{idx:0width$}")
            } else if width > 0 {
                format!("{idx:width$}")
            } else {
                idx.to_string()
            };
            return format!("{}{}{}", &pattern[..pct], formatted, &rest[d_pos + 1..]);
        }
    }
    pattern.to_owned()
}

fn file_name_of(path: &str) -> String {
    let trimmed = path.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_owned()
}

// ---------------------------------------------------------------------------
// Polygon XML models & quick-xml parsers
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct PolygonProblemXml {
    short_name: Option<String>,
    url: Option<String>,
    names: Vec<(String, String)>,
    statements: Vec<PolygonStatementRef>,
    input_file: Option<String>,
    output_file: Option<String>,
    run_count: Option<u32>,
    time_limit_ms: Option<u64>,
    memory_limit_bytes: Option<u64>,
    input_pattern: String,
    answer_pattern: String,
    groups: Vec<PolygonGroup>,
    tests: Vec<PolygonTestEntry>,
    resources: Vec<PolygonFileEntry>,
    attachments: Vec<PolygonFileEntry>,
    executables: Vec<PolygonSourceFile>,
    checker: Option<PolygonChecker>,
    validators: Vec<PolygonValidator>,
    solutions: Vec<PolygonSolution>,
    interactor: Option<PolygonSourceFile>,
}

#[derive(Debug)]
struct PolygonFileEntry {
    path: String,
    file_type: String,
}

#[derive(Debug)]
struct PolygonGroup {
    name: String,
    points: Option<f64>,
    points_policy: Option<String>,
    dependencies: Vec<String>,
}

#[derive(Debug)]
struct PolygonStatementRef {
    language: String,
    path: String,
}

#[derive(Debug)]
struct PolygonTestEntry {
    method: String,
    cmd: Option<String>,
    sample: bool,
    from_file: Option<String>,
    group: Option<String>,
    points: Option<f64>,
}

#[derive(Debug)]
struct PolygonSourceFile {
    path: String,
    source_type: String,
}

#[derive(Debug, Default)]
struct PolygonChecker {
    name: Option<String>,
    source_path: Option<String>,
    source_type: String,
    testset: Option<PolygonCheckerTestset>,
}

#[derive(Debug, Default)]
struct PolygonCheckerTestset {
    input_pattern: String,
    output_pattern: String,
    answer_pattern: String,
    verdicts: Vec<String>,
}

#[derive(Debug, Default)]
struct PolygonValidator {
    source_path: String,
    source_type: String,
    testset: Option<PolygonValidatorTestset>,
}

#[derive(Debug, Default)]
struct PolygonValidatorTestset {
    input_pattern: String,
    verdicts: Vec<String>,
}

#[derive(Debug)]
struct PolygonSolution {
    tag: String,
    path: String,
    source_type: String,
}

#[derive(Debug, Default)]
struct PolygonContestXml {
    name_attr: Option<String>,
    names: Vec<(String, String)>,
    problems: Vec<ContestProblemRef>,
}

#[derive(Debug)]
struct ContestProblemRef {
    index: Option<String>,
    path: Option<String>,
    short_name: Option<String>,
    url: Option<String>,
}

fn attr_str(e: &BytesStart<'_>, name: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == name)
        .and_then(|a| a.unescape_value().ok())
        .map(|v| v.into_owned())
}

fn parse_problem_xml(xml: &str) -> Result<PolygonProblemXml> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut out = PolygonProblemXml {
        input_pattern: "tests/%02d".to_owned(),
        answer_pattern: "tests/%02d.a".to_owned(),
        ..Default::default()
    };

    let mut stack: Vec<String> = Vec::new();
    let mut current_text = String::new();
    let mut in_primary_testset = false;
    let mut saw_primary_testset = false;
    let mut current_solution_tag: Option<String> = None;
    let mut current_name_lang: Option<String> = None;
    let mut current_name_has_value = false;

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                handle_problem_open_tag(
                    &tag,
                    e,
                    &stack,
                    &mut out,
                    &mut in_primary_testset,
                    &mut saw_primary_testset,
                    &mut current_solution_tag,
                    &mut current_name_lang,
                    &mut current_name_has_value,
                );
                stack.push(tag);
                current_text.clear();
            }
            Ok(Event::Empty(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                handle_problem_open_tag(
                    &tag,
                    e,
                    &stack,
                    &mut out,
                    &mut in_primary_testset,
                    &mut saw_primary_testset,
                    &mut current_solution_tag,
                    &mut current_name_lang,
                    &mut current_name_has_value,
                );
                if tag == "solution" {
                    current_solution_tag = None;
                }
            }
            Ok(Event::Text(ref e)) => {
                if let Ok(t) = e.xml_content() {
                    current_text.push_str(&t);
                }
            }
            Ok(Event::End(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let parent = stack
                    .len()
                    .checked_sub(2)
                    .and_then(|i| stack.get(i))
                    .map(String::as_str);

                if tag == "name"
                    && parent == Some("names")
                    && !current_name_has_value
                    && let Some(lang) = current_name_lang.take()
                    && !current_text.trim().is_empty()
                {
                    out.names.push((lang, current_text.trim().to_owned()));
                } else if in_primary_testset {
                    match tag.as_str() {
                        "time-limit" => {
                            if let Ok(v) = current_text.trim().parse::<u64>() {
                                out.time_limit_ms = Some(v);
                            }
                        }
                        "memory-limit" => {
                            if let Ok(v) = current_text.trim().parse::<u64>() {
                                out.memory_limit_bytes = Some(v);
                            }
                        }
                        "input-path-pattern" if !current_text.trim().is_empty() => {
                            out.input_pattern = current_text.trim().to_owned();
                        }
                        "answer-path-pattern" if !current_text.trim().is_empty() => {
                            out.answer_pattern = current_text.trim().to_owned();
                        }
                        "testset" => {
                            in_primary_testset = false;
                        }
                        _ => {}
                    }
                } else if stack.iter().any(|s| s == "checker")
                    && stack.iter().any(|s| s == "testset")
                    && let Some(ref mut chk) = out.checker
                    && let Some(ref mut ts) = chk.testset
                {
                    match tag.as_str() {
                        "input-path-pattern" if !current_text.trim().is_empty() => {
                            ts.input_pattern = current_text.trim().to_owned();
                        }
                        "output-path-pattern" if !current_text.trim().is_empty() => {
                            ts.output_pattern = current_text.trim().to_owned();
                        }
                        "answer-path-pattern" if !current_text.trim().is_empty() => {
                            ts.answer_pattern = current_text.trim().to_owned();
                        }
                        _ => {}
                    }
                } else if stack.iter().any(|s| s == "validator")
                    && stack.iter().any(|s| s == "testset")
                    && let Some(val) = out.validators.last_mut()
                    && let Some(ref mut ts) = val.testset
                    && tag == "input-path-pattern"
                    && !current_text.trim().is_empty()
                {
                    ts.input_pattern = current_text.trim().to_owned();
                }

                if tag == "solution" {
                    current_solution_tag = None;
                }
                stack.pop();
                current_text.clear();
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(PackageError::InvalidFormat(format!(
                    "failed to parse problem.xml: {e}"
                )));
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn handle_problem_open_tag(
    tag: &str,
    e: &BytesStart<'_>,
    stack: &[String],
    out: &mut PolygonProblemXml,
    in_primary_testset: &mut bool,
    saw_primary_testset: &mut bool,
    current_solution_tag: &mut Option<String>,
    current_name_lang: &mut Option<String>,
    current_name_has_value: &mut bool,
) {
    let parent = stack.last().map(String::as_str);

    match tag {
        "problem" if stack.is_empty() => {
            out.short_name = attr_str(e, b"short-name");
            out.url = attr_str(e, b"url");
        }
        "name" if parent == Some("names") => {
            let lang = attr_str(e, b"language").unwrap_or_default();
            if let Some(val) = attr_str(e, b"value") {
                out.names.push((lang, val));
                *current_name_has_value = true;
                *current_name_lang = None;
            } else {
                *current_name_has_value = false;
                *current_name_lang = Some(lang);
            }
        }
        "statement" if parent == Some("statements") => {
            let ty = attr_str(e, b"type").unwrap_or_default();
            if (ty.is_empty() || ty == "application/x-tex")
                && let (Some(lang), Some(path)) = (attr_str(e, b"language"), attr_str(e, b"path"))
            {
                out.statements.push(PolygonStatementRef {
                    language: lang,
                    path,
                });
            }
        }
        "judging" => {
            out.input_file = attr_str(e, b"input-file");
            out.output_file = attr_str(e, b"output-file");
            out.run_count = attr_str(e, b"run-count")
                .and_then(|v| v.trim().parse::<u32>().ok())
                .filter(|&n| n > 1);
        }
        "testset" if parent == Some("judging") => {
            let name = attr_str(e, b"name").unwrap_or_default();
            if name == "tests" || !*saw_primary_testset {
                if name == "tests" && *saw_primary_testset {
                    // Reset if an earlier non-"tests" testset was parsed first.
                    out.tests.clear();
                    out.groups.clear();
                }
                *in_primary_testset = true;
                *saw_primary_testset = true;
            }
        }
        "group" if *in_primary_testset && parent == Some("groups") => {
            if let Some(name) = attr_str(e, b"name").filter(|s| !s.trim().is_empty()) {
                let points = attr_str(e, b"points").and_then(|v| v.trim().parse::<f64>().ok());
                let points_policy = attr_str(e, b"points-policy");
                out.groups.push(PolygonGroup {
                    name: name.trim().to_owned(),
                    points,
                    points_policy,
                    dependencies: Vec::new(),
                });
            }
        }
        "dependency" if *in_primary_testset && parent == Some("dependencies") => {
            if let Some(last_group) = out.groups.last_mut()
                && let Some(dep) = attr_str(e, b"group").filter(|s| !s.trim().is_empty())
            {
                let dep = dep.trim().to_owned();
                if !last_group.dependencies.contains(&dep) {
                    last_group.dependencies.push(dep);
                }
            }
        }
        "test" if *in_primary_testset && parent == Some("tests") => {
            let method = attr_str(e, b"method").unwrap_or_else(|| "manual".to_owned());
            let cmd = attr_str(e, b"cmd");
            let sample = attr_str(e, b"sample").is_some_and(|v| v == "true");
            let from_file = attr_str(e, b"from-file");
            let group = attr_str(e, b"group")
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            let points = attr_str(e, b"points").and_then(|v| v.trim().parse::<f64>().ok());
            out.tests.push(PolygonTestEntry {
                method,
                cmd,
                sample,
                from_file,
                group,
                points,
            });
        }
        "file" if parent == Some("resources") && stack.iter().any(|s| s == "files") => {
            if let Some(path) = attr_str(e, b"path") {
                out.resources.push(PolygonFileEntry {
                    path,
                    file_type: attr_str(e, b"type").unwrap_or_default(),
                });
            }
        }
        "file" if parent == Some("attachments") && stack.iter().any(|s| s == "files") => {
            if let Some(path) = attr_str(e, b"path") {
                out.attachments.push(PolygonFileEntry {
                    path,
                    file_type: attr_str(e, b"type").unwrap_or_default(),
                });
            }
        }
        "source" if parent == Some("executable") => {
            if let Some(path) = attr_str(e, b"path") {
                out.executables.push(PolygonSourceFile {
                    path,
                    source_type: attr_str(e, b"type").unwrap_or_default(),
                });
            }
        }
        "checker" if parent == Some("assets") => {
            out.checker = Some(PolygonChecker {
                name: attr_str(e, b"name"),
                ..Default::default()
            });
        }
        "source" if parent == Some("checker") => {
            if let Some(ref mut chk) = out.checker {
                chk.source_path = attr_str(e, b"path");
                chk.source_type = attr_str(e, b"type").unwrap_or_default();
            }
        }
        "testset" if parent == Some("checker") => {
            if let Some(ref mut chk) = out.checker {
                chk.testset = Some(PolygonCheckerTestset {
                    input_pattern: "files/tests/checker-tests/%02d".to_owned(),
                    output_pattern: "files/tests/checker-tests/%02d.o".to_owned(),
                    answer_pattern: "files/tests/checker-tests/%02d.a".to_owned(),
                    verdicts: Vec::new(),
                });
            }
        }
        "test"
            if parent == Some("tests")
                && stack.iter().any(|s| s == "checker")
                && let Some(ref mut chk) = out.checker
                && let Some(ref mut ts) = chk.testset =>
        {
            if let Some(v) = attr_str(e, b"verdict") {
                ts.verdicts.push(v);
            }
        }
        "validator" if parent == Some("validators") => {
            out.validators.push(PolygonValidator::default());
        }
        "source" if parent == Some("validator") => {
            if let Some(val) = out.validators.last_mut() {
                val.source_path = attr_str(e, b"path").unwrap_or_default();
                val.source_type = attr_str(e, b"type").unwrap_or_default();
            }
        }
        "testset" if parent == Some("validator") => {
            if let Some(val) = out.validators.last_mut() {
                val.testset = Some(PolygonValidatorTestset {
                    input_pattern: "files/tests/validator-tests/%02d".to_owned(),
                    verdicts: Vec::new(),
                });
            }
        }
        "test"
            if parent == Some("tests")
                && stack.iter().any(|s| s == "validator")
                && let Some(val) = out.validators.last_mut()
                && let Some(ref mut ts) = val.testset =>
        {
            if let Some(v) = attr_str(e, b"verdict") {
                ts.verdicts.push(v);
            }
        }
        "solution" if parent == Some("solutions") => {
            *current_solution_tag = Some(attr_str(e, b"tag").unwrap_or_default());
        }
        "source" if parent == Some("solution") => {
            if let Some(path) = attr_str(e, b"path") {
                out.solutions.push(PolygonSolution {
                    tag: current_solution_tag.clone().unwrap_or_default(),
                    path,
                    source_type: attr_str(e, b"type").unwrap_or_default(),
                });
            }
        }
        "source" if parent == Some("interactor") => {
            if let Some(path) = attr_str(e, b"path") {
                out.interactor = Some(PolygonSourceFile {
                    path,
                    source_type: attr_str(e, b"type").unwrap_or_default(),
                });
            }
        }
        _ => {}
    }
}

fn parse_contest_xml(xml: &str) -> Result<PolygonContestXml> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut out = PolygonContestXml::default();
    let mut stack: Vec<String> = Vec::new();
    let mut current_text = String::new();
    let mut current_name_lang: Option<String> = None;
    let mut current_name_has_value = false;

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                handle_contest_open_tag(
                    &tag,
                    e,
                    &stack,
                    &mut out,
                    &mut current_name_lang,
                    &mut current_name_has_value,
                );
                stack.push(tag);
                current_text.clear();
            }
            Ok(Event::Empty(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                handle_contest_open_tag(
                    &tag,
                    e,
                    &stack,
                    &mut out,
                    &mut current_name_lang,
                    &mut current_name_has_value,
                );
            }
            Ok(Event::Text(ref e)) => {
                if let Ok(t) = e.xml_content() {
                    current_text.push_str(&t);
                }
            }
            Ok(Event::End(ref e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                let parent = stack
                    .len()
                    .checked_sub(2)
                    .and_then(|i| stack.get(i))
                    .map(String::as_str);
                if tag == "name"
                    && parent == Some("names")
                    && !current_name_has_value
                    && let Some(lang) = current_name_lang.take()
                    && !current_text.trim().is_empty()
                {
                    out.names.push((lang, current_text.trim().to_owned()));
                }
                stack.pop();
                current_text.clear();
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(PackageError::InvalidFormat(format!(
                    "failed to parse contest.xml: {e}"
                )));
            }
            _ => {}
        }
        buf.clear();
    }

    Ok(out)
}

fn handle_contest_open_tag(
    tag: &str,
    e: &BytesStart<'_>,
    stack: &[String],
    out: &mut PolygonContestXml,
    current_name_lang: &mut Option<String>,
    current_name_has_value: &mut bool,
) {
    let parent = stack.last().map(String::as_str);
    match tag {
        "contest" if stack.is_empty() => {
            out.name_attr = attr_str(e, b"name");
        }
        "name" if parent == Some("names") => {
            let lang = attr_str(e, b"language").unwrap_or_default();
            if let Some(val) = attr_str(e, b"value") {
                out.names.push((lang, val));
                *current_name_has_value = true;
                *current_name_lang = None;
            } else {
                *current_name_has_value = false;
                *current_name_lang = Some(lang);
            }
        }
        "problem" if parent == Some("problems") => {
            out.problems.push(ContestProblemRef {
                index: attr_str(e, b"index"),
                path: attr_str(e, b"path"),
                short_name: attr_str(e, b"short-name"),
                url: attr_str(e, b"url"),
            });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::path::PathBuf;

    use tempfile::TempDir;
    use xcpc_judge::{BuildMode, BuildOptions, build_package};
    use xcpc_storage::init_workspace;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipArchive, ZipWriter};

    use super::*;
    use crate::export::export_oj_package;
    use crate::types::{ExportOjOptions, ExportTarget, OjFormat};

    fn shared_test_cache_dir() -> PathBuf {
        let dir = std::env::var_os("XCPC_CACHE_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("xcpc-judge-test-cache"));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn create_test_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).expect("create test zip");
        let mut writer = ZipWriter::new(file);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (name, data) in entries {
            writer.start_file(*name, opts).expect("start zip entry");
            writer.write_all(data).expect("write zip entry");
        }
        writer.finish().expect("finish test zip");
    }

    fn read_zip_text(path: &Path, entry_name: &str) -> String {
        let file = File::open(path).expect("open zip");
        let mut archive = ZipArchive::new(file).expect("read zip");
        let mut entry = archive.by_name(entry_name).expect("entry exists");
        let mut out = String::new();
        entry.read_to_string(&mut out).expect("read utf8");
        out
    }

    #[test]
    fn polygon_import_stages_resources_and_attachments() {
        let tmp = TempDir::new().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();
        let zip_path = tmp.path().join("res-att.zip");

        let problem_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="res-att">
  <names><name language="english" value="Resources And Attachments"/></names>
  <judging>
    <testset name="tests">
      <time-limit>1000</time-limit>
      <memory-limit>268435456</memory-limit>
      <input-path-pattern>tests/%02d</input-path-pattern>
      <answer-path-pattern>tests/%02d.a</answer-path-pattern>
      <tests>
        <test method="manual" sample="true"/>
      </tests>
    </testset>
  </judging>
  <files>
    <resources>
      <file path="files/testlib.h" type="h.g++"/>
      <file path="files/my_lib.hpp" type="h.g++"/>
      <file path="files/olymp.sty" type="tex"/>
    </resources>
    <attachments>
      <file path="files/public_helper.py" type="python.3"/>
      <file path="files/sub/sample_data.txt" type="other"/>
    </attachments>
  </files>
  <assets>
    <solutions>
      <solution tag="main"><source path="solutions/std.cpp" type="cpp.g++17"/></solution>
    </solutions>
  </assets>
</problem>"#;

        create_test_zip(
            &zip_path,
            &[
                ("problem.xml", problem_xml.as_bytes()),
                ("statement-sections/english/legend.tex", b"Legend."),
                ("tests/01", b"1\n"),
                ("tests/01.a", b"1\n"),
                ("files/testlib.h", b"// custom polygon testlib\n"),
                ("files/my_lib.hpp", b"#pragma once\nint helper();\n"),
                ("files/olymp.sty", b"% tex style\n"),
                ("files/public_helper.py", b"print('hi')\n"),
                ("files/sub/sample_data.txt", b"extra data\n"),
                ("solutions/std.cpp", b"int main(){}\n"),
            ],
        );

        let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
        assert_eq!(res.problems.len(), 1);

        // Problem-local testlib.h staged at problem root; other resources under resources/.
        assert_eq!(
            ws.read_text("problems/res-att/testlib.h").unwrap(),
            "// custom polygon testlib\n"
        );
        assert_eq!(
            ws.read_text("problems/res-att/resources/my_lib.hpp")
                .unwrap(),
            "#pragma once\nint helper();\n"
        );
        assert_eq!(
            ws.read_text("problems/res-att/resources/olymp.sty")
                .unwrap(),
            "% tex style\n"
        );

        // Header warning emitted only for custom header, not testlib.h or olymp.sty.
        let header_warns: Vec<_> = res
            .warnings
            .iter()
            .filter(|w| w.code == "resource_header_include_check")
            .collect();
        assert_eq!(header_warns.len(), 1);
        assert!(header_warns[0].message.contains("my_lib.hpp"));

        // Attachments staged under attachments/ and registered in problem.toml [[attachment]].
        assert_eq!(
            ws.read_text("problems/res-att/attachments/public_helper.py")
                .unwrap(),
            "print('hi')\n"
        );
        assert_eq!(
            ws.read_text("problems/res-att/attachments/sample_data.txt")
                .unwrap(),
            "extra data\n"
        );
        let loaded = ws.load_problem("res-att").unwrap();
        let att_files: Vec<&str> = loaded
            .meta
            .attachment
            .iter()
            .map(|a| a.file.as_str())
            .collect();
        assert_eq!(
            att_files,
            vec![
                "attachments/public_helper.py",
                "attachments/sample_data.txt"
            ]
        );
    }

    #[test]
    fn polygon_import_quoted_escaped_and_utf8_generator_args() {
        let tmp = TempDir::new().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();
        let zip_path = tmp.path().join("quoted-gen.zip");

        let problem_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="quoted-gen">
  <names><name language="english" value="Quoted Gen"/></names>
  <judging>
    <testset name="tests">
      <time-limit>1000</time-limit>
      <memory-limit>268435456</memory-limit>
      <input-path-pattern>tests/%02d</input-path-pattern>
      <answer-path-pattern>tests/%02d.a</answer-path-pattern>
      <tests>
        <test method="generated" cmd="&quot;gen&quot; 10 &quot;hello world&quot;"/>
        <test method="generated" cmd="'gen_α' 1 2"/>
        <test method="generated" cmd="gen\  --seed 99"/>
      </tests>
    </testset>
  </judging>
  <files>
    <executables>
      <executable><source path="files/gen.cpp" type="cpp.g++17"/></executable>
      <executable><source path="files/gen_α.cpp" type="cpp.g++17"/></executable>
      <executable><source path="files/gen .cpp" type="cpp.g++17"/></executable>
    </executables>
  </files>
  <assets>
    <solutions>
      <solution tag="main"><source path="solutions/std.cpp" type="cpp.g++17"/></solution>
    </solutions>
  </assets>
</problem>"#;

        create_test_zip(
            &zip_path,
            &[
                ("problem.xml", problem_xml.as_bytes()),
                ("statement-sections/english/legend.tex", b"Legend."),
                ("files/gen.cpp", b"int main(){}\n"),
                ("files/gen_α.cpp", b"int main(){}\n"),
                ("files/gen .cpp", b"int main(){}\n"),
                ("solutions/std.cpp", b"int main(){}\n"),
            ],
        );

        let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
        assert_eq!(res.problems[0].tests_count, 3);

        let loaded = ws.load_problem("quoted-gen").unwrap();
        assert_eq!(loaded.meta.test.len(), 3);

        assert_eq!(loaded.meta.test[0].generator.as_deref(), Some("gen"));
        assert_eq!(
            shlex::split(loaded.meta.test[0].args.as_deref().unwrap()),
            Some(vec!["10".to_owned(), "hello world".to_owned()])
        );

        assert_eq!(loaded.meta.test[1].generator.as_deref(), Some("gen_α"));
        assert_eq!(
            shlex::split(loaded.meta.test[1].args.as_deref().unwrap()),
            Some(vec!["1".to_owned(), "2".to_owned()])
        );

        assert_eq!(loaded.meta.test[2].generator.as_deref(), Some("gen "));
        assert_eq!(
            shlex::split(loaded.meta.test[2].args.as_deref().unwrap()),
            Some(vec!["--seed".to_owned(), "99".to_owned()])
        );
    }

    #[test]
    fn polygon_import_disambiguates_generator_and_solution_collisions() {
        let tmp = TempDir::new().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();
        let zip_path = tmp.path().join("collisions.zip");

        let problem_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="collisions">
  <names><name language="english" value="Collisions"/></names>
  <judging>
    <testset name="tests">
      <time-limit>1000</time-limit>
      <memory-limit>268435456</memory-limit>
      <input-path-pattern>tests/%02d</input-path-pattern>
      <answer-path-pattern>tests/%02d.a</answer-path-pattern>
      <tests>
        <test method="manual" sample="true"/>
      </tests>
    </testset>
  </judging>
  <files>
    <executables>
      <executable><source path="files/a/gen.cpp" type="cpp.g++17"/></executable>
      <executable><source path="files/b/gen.cpp" type="cpp.g++17"/></executable>
      <executable><source path="files/gen.cc" type="cpp.g++17"/></executable>
    </executables>
  </files>
  <assets>
    <solutions>
      <solution tag="main"><source path="solutions/a/sol.cpp" type="cpp.g++17"/></solution>
      <solution tag="accepted"><source path="solutions/b/sol.cpp" type="cpp.g++17"/></solution>
      <solution tag="wrong-answer"><source path="solutions/sol.cc" type="cpp.g++17"/></solution>
      <solution tag="accepted"><source path="solutions/a/alt.py" type="python.3"/></solution>
      <solution tag="accepted"><source path="solutions/b/alt.py" type="python.3"/></solution>
    </solutions>
  </assets>
</problem>"#;

        create_test_zip(
            &zip_path,
            &[
                ("problem.xml", problem_xml.as_bytes()),
                ("statement-sections/english/legend.tex", b"Legend."),
                ("tests/01", b"1\n"),
                ("tests/01.a", b"1\n"),
                ("files/a/gen.cpp", b"// gen A\n"),
                ("files/b/gen.cpp", b"// gen B\n"),
                ("files/gen.cc", b"// gen C\n"),
                ("solutions/a/sol.cpp", b"// sol A\n"),
                ("solutions/b/sol.cpp", b"// sol B\n"),
                ("solutions/sol.cc", b"// sol C\n"),
                ("solutions/a/alt.py", b"# alt A\n"),
                ("solutions/b/alt.py", b"# alt B\n"),
            ],
        );

        let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
        let p = &res.problems[0];
        assert_eq!(p.generators_count, 3);
        assert_eq!(p.solutions_count, 5);

        assert_eq!(
            ws.read_text("problems/collisions/generators/gen.cpp")
                .unwrap(),
            "// gen A\n"
        );
        assert_eq!(
            ws.read_text("problems/collisions/generators/gen_2.cpp")
                .unwrap(),
            "// gen B\n"
        );
        assert_eq!(
            ws.read_text("problems/collisions/generators/gen_3.cc")
                .unwrap(),
            "// gen C\n"
        );

        assert_eq!(
            ws.read_text("problems/collisions/solutions/sol.cpp")
                .unwrap(),
            "// sol A\n"
        );
        assert_eq!(
            ws.read_text("problems/collisions/solutions/sol_2.cpp")
                .unwrap(),
            "// sol B\n"
        );
        assert_eq!(
            ws.read_text("problems/collisions/solutions/sol_3.cc")
                .unwrap(),
            "// sol C\n"
        );
        assert_eq!(
            ws.read_text("problems/collisions/solutions/alt.py")
                .unwrap(),
            "# alt A\n"
        );
        assert_eq!(
            ws.read_text("problems/collisions/solutions/alt_2.py")
                .unwrap(),
            "# alt B\n"
        );

        let gen_warns = res
            .warnings
            .iter()
            .filter(|w| w.code == "generator_name_collision")
            .count();
        let sol_warns = res
            .warnings
            .iter()
            .filter(|w| w.code == "solution_name_collision")
            .count();
        assert_eq!(gen_warns, 2);
        assert_eq!(sol_warns, 3);

        let loaded = ws.load_problem("collisions").unwrap();
        assert_eq!(loaded.meta.solutions.len(), 3);
        assert!(loaded.meta.solutions.contains_key("sol"));
        assert!(loaded.meta.solutions.contains_key("sol_2"));
        assert!(loaded.meta.solutions.contains_key("sol_3"));
    }

    #[test]
    fn polygon_import_stages_additional_validators_with_warning() {
        let tmp = TempDir::new().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();
        let zip_path = tmp.path().join("multi-val.zip");

        let problem_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="multi-val">
  <names><name language="english" value="Multi Validator"/></names>
  <judging>
    <testset name="tests">
      <time-limit>1000</time-limit>
      <memory-limit>268435456</memory-limit>
      <input-path-pattern>tests/%02d</input-path-pattern>
      <answer-path-pattern>tests/%02d.a</answer-path-pattern>
      <tests>
        <test method="manual" sample="true"/>
      </tests>
    </testset>
  </judging>
  <assets>
    <validators>
      <validator>
        <source path="files/val1.cpp" type="cpp.g++17"/>
        <testset>
          <input-path-pattern>files/tests/v1/%02d</input-path-pattern>
          <tests><test verdict="valid"/></tests>
        </testset>
      </validator>
      <validator>
        <source path="files/val2.cpp" type="cpp.g++17"/>
        <testset>
          <input-path-pattern>files/tests/v2/%02d</input-path-pattern>
          <tests><test verdict="valid"/></tests>
        </testset>
      </validator>
    </validators>
    <solutions>
      <solution tag="main"><source path="solutions/std.cpp" type="cpp.g++17"/></solution>
    </solutions>
  </assets>
</problem>"#;

        create_test_zip(
            &zip_path,
            &[
                ("problem.xml", problem_xml.as_bytes()),
                ("statement-sections/english/legend.tex", b"Legend."),
                ("tests/01", b"1\n"),
                ("tests/01.a", b"1\n"),
                ("files/val1.cpp", b"// primary validator\n"),
                ("files/val2.cpp", b"// extra validator\n"),
                ("files/tests/v1/01", b"1\n"),
                ("files/tests/v2/01", b"2\n"),
                ("solutions/std.cpp", b"int main(){}\n"),
            ],
        );

        let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
        assert!(res.problems[0].has_validator);
        assert_eq!(
            ws.read_text("problems/multi-val/validator.cpp").unwrap(),
            "// primary validator\n"
        );
        assert_eq!(
            ws.read_text("problems/multi-val/validators/val2.cpp")
                .unwrap(),
            "// extra validator\n"
        );
        assert_eq!(
            ws.read_text("problems/multi-val/tests/validator/valid/01.in")
                .unwrap(),
            "1\n"
        );
        assert_eq!(
            ws.read_text("problems/multi-val/tests/validator-2/valid/01.in")
                .unwrap(),
            "2\n"
        );

        let val_warns: Vec<_> = res
            .warnings
            .iter()
            .filter(|w| w.code == "multiple_validators")
            .collect();
        assert_eq!(val_warns.len(), 1);
        assert_eq!(
            val_warns[0].path.as_deref(),
            Some("problems/multi-val/validators/val2.cpp")
        );
    }

    #[test]
    fn polygon_import_scored_sample_subtasks_produce_non_empty_hydro_cases() {
        let tmp = TempDir::new().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();
        let zip_path = tmp.path().join("scored-sample.zip");

        let problem_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="scored-sample">
  <names><name language="english" value="Scored Sample"/></names>
  <judging>
    <testset name="tests">
      <time-limit>1000</time-limit>
      <memory-limit>268435456</memory-limit>
      <input-path-pattern>tests/%02d</input-path-pattern>
      <answer-path-pattern>tests/%02d.a</answer-path-pattern>
      <groups>
        <group name="0" points="10" points-policy="complete-group"/>
        <group name="1" points="90" points-policy="complete-group">
          <dependencies><dependency group="0"/></dependencies>
        </group>
      </groups>
      <tests>
        <test method="manual" sample="true" group="0"/>
        <test method="manual" group="1"/>
      </tests>
    </testset>
  </judging>
  <assets>
    <checker name="std::ncmp.cpp" type="testlib"/>
    <validators>
      <validator>
        <source path="files/val.cpp" type="cpp.g++17"/>
        <testset>
          <input-path-pattern>files/tests/val/%02d</input-path-pattern>
          <tests>
            <test verdict="valid"/>
            <test verdict="invalid"/>
          </tests>
        </testset>
      </validator>
    </validators>
    <solutions>
      <solution tag="main"><source path="solutions/std.cpp" type="cpp.g++17"/></solution>
    </solutions>
  </assets>
</problem>"#;

        create_test_zip(
            &zip_path,
            &[
                ("problem.xml", problem_xml.as_bytes()),
                ("statement-sections/english/legend.tex", b"Echo x."),
                ("tests/01", b"5\n"),
                ("tests/01.a", b"5\n"),
                ("tests/02", b"42\n"),
                ("tests/02.a", b"42\n"),
                (
                    "files/val.cpp",
                    br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 100, "x");
    inf.readEoln();
    inf.readEof();
}
"#,
                ),
                ("files/tests/val/01", b"10\n"),
                ("files/tests/val/02", b"-10\n"),
                (
                    "solutions/std.cpp",
                    b"#include <iostream>\nint main(){int x;std::cin>>x;std::cout<<x<<\"\\n\";}\n",
                ),
            ],
        );

        let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
        assert_eq!(res.problems[0].subtasks_count, 2);

        let loaded = ws.load_problem("scored-sample").unwrap();
        assert!(
            loaded
                .meta
                .test
                .iter()
                .any(|t| t.file.as_deref() == Some("samples/01.in")
                    && t.subtask.as_deref() == Some("0")),
            "scored sample-only group must emit a [[test]] pointing to samples/01.in: {:?}",
            loaded.meta.test
        );

        let expanded =
            xcpc_judge::expand_tests(&ws.resolve(&loaded.dir).unwrap(), &loaded.meta).unwrap();
        assert_eq!(
            expanded.len(),
            2,
            "scored sample must expand once without duplication: {expanded:#?}"
        );
        let sample_tests: Vec<_> = expanded.iter().filter(|t| t.is_sample).collect();
        assert_eq!(sample_tests.len(), 1);
        assert_eq!(sample_tests[0].subtask.as_deref(), Some("0"));

        let report = build_package(
            &ws,
            "scored-sample",
            &BuildOptions {
                mode: BuildMode::Verify,
                cache_dir: Some(shared_test_cache_dir()),
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap();
        assert!(report.verified, "gates: {:?}", report.gates);

        let hydro_zip = tmp.path().join("scored-sample-hydro.zip");
        export_oj_package(
            &ws,
            &ExportTarget::Problem("scored-sample".to_owned()),
            &ExportOjOptions {
                format: OjFormat::Hydro,
                output_path: hydro_zip.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();

        let cfg = read_zip_text(&hydro_zip, "testdata/config.yaml");
        let lines: Vec<&str> = cfg.lines().collect();
        let cases_positions: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter_map(|(i, l)| (l.trim() == "cases:").then_some(i))
            .collect();
        assert_eq!(
            cases_positions.len(),
            2,
            "expected 2 subtask cases blocks:\n{cfg}"
        );
        for pos in cases_positions {
            let next = lines.get(pos + 1).copied().unwrap_or("");
            assert!(
                next.trim_start().starts_with("- input:"),
                "subtask cases: block must not be empty:\n{cfg}"
            );
        }
    }

    #[test]
    fn polygon_import_mixed_complete_group_subtask_keeps_sample_without_duplication() {
        let tmp = TempDir::new().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();
        let zip_path = tmp.path().join("mixed-group.zip");

        let problem_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="mixed-group">
  <names><name language="english" value="Mixed Group"/></names>
  <judging>
    <testset name="tests">
      <time-limit>1000</time-limit>
      <memory-limit>268435456</memory-limit>
      <input-path-pattern>tests/%02d</input-path-pattern>
      <answer-path-pattern>tests/%02d.a</answer-path-pattern>
      <groups>
        <group name="1" points="100" points-policy="complete-group"/>
      </groups>
      <tests>
        <test method="manual" sample="true" group="1"/>
        <test method="manual" group="1"/>
      </tests>
    </testset>
  </judging>
  <assets>
    <checker name="std::ncmp.cpp" type="testlib"/>
    <validators>
      <validator>
        <source path="files/val.cpp" type="cpp.g++17"/>
        <testset>
          <input-path-pattern>files/tests/val/%02d</input-path-pattern>
          <tests>
            <test verdict="valid"/>
            <test verdict="invalid"/>
          </tests>
        </testset>
      </validator>
    </validators>
    <solutions>
      <solution tag="main"><source path="solutions/std.cpp" type="cpp.g++17"/></solution>
    </solutions>
  </assets>
</problem>"#;

        create_test_zip(
            &zip_path,
            &[
                ("problem.xml", problem_xml.as_bytes()),
                ("statement-sections/english/legend.tex", b"Echo x."),
                ("tests/01", b"5\n"),
                ("tests/01.a", b"5\n"),
                ("tests/02", b"42\n"),
                ("tests/02.a", b"42\n"),
                (
                    "files/val.cpp",
                    br#"#include "testlib.h"
int main(int argc, char* argv[]) {
    registerValidation(argc, argv);
    inf.readInt(1, 100, "x");
    inf.readEoln();
    inf.readEof();
}
"#,
                ),
                ("files/tests/val/01", b"10\n"),
                ("files/tests/val/02", b"-10\n"),
                (
                    "solutions/std.cpp",
                    b"#include <iostream>\nint main(){int x;std::cin>>x;std::cout<<x<<\"\\n\";}\n",
                ),
            ],
        );

        let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
        assert_eq!(res.problems[0].subtasks_count, 1);

        let loaded = ws.load_problem("mixed-group").unwrap();
        assert!(
            loaded
                .meta
                .test
                .iter()
                .any(|t| t.file.as_deref() == Some("samples/01.in")
                    && t.subtask.as_deref() == Some("1")),
            "mixed complete-group subtask must emit a [[test]] for samples/01.in: {:?}",
            loaded.meta.test
        );

        let expanded =
            xcpc_judge::expand_tests(&ws.resolve(&loaded.dir).unwrap(), &loaded.meta).unwrap();
        assert_eq!(
            expanded.len(),
            2,
            "mixed complete-group sample must not be duplicated: {expanded:#?}"
        );
        assert!(
            expanded.iter().all(|t| t.subtask.as_deref() == Some("1")),
            "all tests in mixed group should carry subtask 1: {expanded:#?}"
        );
        assert_eq!(expanded.iter().filter(|t| t.is_sample).count(), 1);

        let report = build_package(
            &ws,
            "mixed-group",
            &BuildOptions {
                mode: BuildMode::Verify,
                cache_dir: Some(shared_test_cache_dir()),
                ..Default::default()
            },
            None,
            None,
        )
        .unwrap();
        assert!(report.verified, "gates: {:?}", report.gates);

        let hydro_zip = tmp.path().join("mixed-group-hydro.zip");
        export_oj_package(
            &ws,
            &ExportTarget::Problem("mixed-group".to_owned()),
            &ExportOjOptions {
                format: OjFormat::Hydro,
                output_path: hydro_zip.clone(),
                force: false,
                language: Some(Language::English),
                plugin_mounts: Vec::new(),
            },
        )
        .unwrap();

        let cfg = read_zip_text(&hydro_zip, "testdata/config.yaml");
        let input_count = cfg
            .lines()
            .filter(|l| l.trim_start().starts_with("- input:"))
            .count();
        assert_eq!(
            input_count, 2,
            "Hydro config.yaml must include both sample and non-sample tests in mixed subtask:\n{cfg}"
        );
        let zip_contents = crate::zip_util::SafeZipContents::read_from_path(
            &hydro_zip,
            crate::zip_util::DEFAULT_MAX_UNCOMPRESSED_BYTES,
            crate::zip_util::DEFAULT_MAX_ENTRY_COUNT,
        )
        .unwrap();
        assert!(zip_contents.get_bytes("testdata/01.in").is_some());
        assert!(zip_contents.get_bytes("testdata/02.in").is_some());
        assert!(zip_contents.get_bytes("testdata/03.in").is_none());
    }

    #[test]
    fn polygon_import_windows_backslash_xml_paths_resolve_cleanly() {
        assert_eq!(file_name_of(r"files\gen.cpp"), "gen.cpp");
        assert_eq!(file_name_of("files/gen.cpp"), "gen.cpp");
        assert_eq!(file_name_of(r"a/b\c\sub/val.cpp"), "val.cpp");
        assert_eq!(file_name_of(r"files\gen.cpp\"), "gen.cpp");

        let tmp = TempDir::new().unwrap();
        let ws = init_workspace(tmp.path().join("ws")).unwrap();
        let zip_path = tmp.path().join("win-paths.zip");

        let problem_xml = r#"<?xml version="1.0" encoding="utf-8"?>
<problem short-name="win-paths">
  <names><name language="english" value="Windows Paths"/></names>
  <files>
    <resources>
      <file path="files\testlib.h" type="h.g++"/>
    </resources>
    <executables>
      <executable>
        <source path="files\gen.cpp" type="cpp.g++17"/>
      </executable>
    </executables>
  </files>
  <judging>
    <testset name="tests">
      <time-limit>1000</time-limit>
      <memory-limit>268435456</memory-limit>
      <input-path-pattern>tests\%02d</input-path-pattern>
      <answer-path-pattern>tests\%02d.a</answer-path-pattern>
      <tests>
        <test method="manual" sample="true"/>
        <test method="generated" cmd="gen 10"/>
      </tests>
    </testset>
  </judging>
  <assets>
    <checker name="std::ncmp.cpp" type="testlib"/>
    <validators>
      <validator>
        <source path="files\val.cpp" type="cpp.g++17"/>
      </validator>
    </validators>
    <solutions>
      <solution tag="main"><source path="solutions\std.cpp" type="cpp.g++17"/></solution>
    </solutions>
  </assets>
</problem>"#;

        create_test_zip(
            &zip_path,
            &[
                ("problem.xml", problem_xml.as_bytes()),
                ("statement-sections/english/legend.tex", b"Echo x."),
                ("files/testlib.h", b"// win testlib\n"),
                (
                    "files/gen.cpp",
                    b"#include <iostream>\nint main(){std::cout<<10<<\"\\n\";}\n",
                ),
                ("files/val.cpp", b"int main(){return 0;}\n"),
                (
                    "solutions/std.cpp",
                    b"#include <iostream>\nint main(){int x;std::cin>>x;std::cout<<x<<\"\\n\";}\n",
                ),
                ("tests/01", b"5\n"),
                ("tests/01.a", b"5\n"),
                ("tests/02", b"10\n"),
                ("tests/02.a", b"10\n"),
            ],
        );

        let res = import_polygon(&ws, &zip_path, &PolygonImportOptions::default()).unwrap();
        assert_eq!(res.problems.len(), 1);
        assert_eq!(res.problems[0].generators_count, 1);
        assert_eq!(res.problems[0].solutions_count, 1);
        assert_eq!(res.problems[0].samples_count, 1);
        assert!(res.problems[0].has_validator);

        let prob_dir = ws.resolve("problems/win-paths").unwrap();
        assert!(prob_dir.join("generators/gen.cpp").is_file());
        assert!(prob_dir.join("solutions/std.cpp").is_file());
        assert!(prob_dir.join("validator.cpp").is_file());
        assert!(prob_dir.join("testlib.h").is_file());
        assert!(prob_dir.join("samples/01.in").is_file());
        assert!(prob_dir.join("samples/01.ans").is_file());
        assert!(
            !prob_dir.join(r"generators/files\gen.cpp").exists(),
            "staged generator filename must not retain backslash prefix"
        );
        assert!(
            !prob_dir.join(r"solutions/solutions\std.cpp").exists(),
            "staged solution filename must not retain backslash prefix"
        );
    }
}
