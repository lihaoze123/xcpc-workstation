//! OI subtask validation (DAG / cycle / assignment checks) and scoring (`min` / `sum` + `quitp`).

use std::collections::{BTreeMap, HashMap, HashSet};

use xcpc_domain::{SubtaskScoring, SubtaskSpec};

use crate::package::{DiscoveredSolution, ExpandedTest};
use crate::report::{MatrixCell, SolutionSubtaskScore, SubtaskSummary};
use crate::runner::Verdict;

/// Result of statically validating `[[subtask]]` definitions against expanded tests.
#[derive(Debug, Clone, Default)]
pub struct SubtaskValidation {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub summaries: Vec<SubtaskSummary>,
    pub total_score: u32,
    pub transitive_deps: BTreeMap<String, Vec<String>>,
}

/// Validates `[[subtask]]` configuration and test assignments.
pub fn validate_subtask_config(
    subtasks: &[SubtaskSpec],
    tests: &[ExpandedTest],
) -> SubtaskValidation {
    let mut out = SubtaskValidation::default();

    if subtasks.is_empty() {
        for t in tests {
            if let Some(ref sid) = t.subtask {
                out.errors.push(format!(
                    "测试点 #{} ({}) 指定了未知子任务「{sid}」（未声明 [[subtask]]）",
                    t.index, t.name
                ));
            }
        }
        return out;
    }

    let mut id_set: HashSet<&str> = HashSet::new();
    let mut by_id: HashMap<&str, &SubtaskSpec> = HashMap::new();
    for st in subtasks {
        let id = st.id.trim();
        if id.is_empty() {
            out.errors.push("存在空的 [[subtask]].id".to_owned());
            continue;
        }
        if !id_set.insert(id) {
            out.errors.push(format!("存在重复的子任务 ID「{id}」"));
            continue;
        }
        by_id.insert(id, st);
        out.total_score = out.total_score.saturating_add(st.score);
    }

    // Check unknown dependencies and self-dependencies.
    for st in subtasks {
        let id = st.id.trim();
        for dep in &st.depends {
            let dep = dep.trim();
            if dep == id {
                out.errors.push(format!("子任务「{id}」不能依赖自身"));
            } else if !id_set.contains(dep) {
                out.errors
                    .push(format!("子任务「{id}」依赖了未知子任务「{dep}」"));
            }
        }
    }

    // Cycle detection via 3-color DFS (0 = unvisited, 1 = visiting, 2 = visited).
    let mut color: HashMap<&str, u8> = HashMap::new();
    let mut has_cycle = false;
    for st in subtasks {
        let id = st.id.trim();
        if id.is_empty() || color.get(id).copied().unwrap_or(0) != 0 {
            continue;
        }
        if dfs_has_cycle(id, &by_id, &mut color) {
            has_cycle = true;
            break;
        }
    }
    if has_cycle {
        out.errors
            .push("子任务 depends 存在循环依赖（必须构成有向无环图 DAG）".to_owned());
    } else {
        // Compute transitive dependencies for each subtask.
        for st in subtasks {
            let id = st.id.trim();
            if id.is_empty() {
                continue;
            }
            let mut visited: HashSet<String> = HashSet::new();
            let mut stack: Vec<&str> = st.depends.iter().map(String::as_str).collect();
            while let Some(d) = stack.pop() {
                let d = d.trim();
                if d.is_empty() || d == id || !by_id.contains_key(d) {
                    continue;
                }
                if visited.insert(d.to_owned())
                    && let Some(dep_spec) = by_id.get(d)
                {
                    for next in &dep_spec.depends {
                        stack.push(next.as_str());
                    }
                }
            }
            let mut deps_vec: Vec<String> = visited.into_iter().collect();
            deps_vec.sort();
            out.transitive_deps.insert(id.to_owned(), deps_vec);
        }
    }

    // Assign tests to subtasks.
    let mut tests_by_subtask: HashMap<&str, Vec<usize>> = HashMap::new();
    for t in tests {
        match t
            .subtask
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(sid) => {
                if id_set.contains(sid) {
                    tests_by_subtask.entry(sid).or_default().push(t.index);
                } else {
                    out.errors.push(format!(
                        "测试点 #{} ({}) 引用了未知子任务「{sid}」",
                        t.index, t.name
                    ));
                }
            }
            None if !t.is_sample => {
                out.errors.push(format!(
                    "非样例测试点 #{} ({}) 未归属任何子任务（请设置 subtask）",
                    t.index, t.name
                ));
            }
            None => {}
        }
    }

    // Build summaries and check for empty subtasks.
    for st in subtasks {
        let id = st.id.trim();
        let indices = tests_by_subtask.remove(id).unwrap_or_default();
        if indices.is_empty() {
            out.errors
                .push(format!("子任务「{id}」为空（包含 0 个测试点）"));
        }
        out.summaries.push(SubtaskSummary {
            id: id.to_owned(),
            score: st.score,
            scoring: st.scoring,
            depends: st.depends.clone(),
            test_count: indices.len(),
            test_indices: indices,
        });
    }

    if out.total_score != 100 {
        out.warnings.push(format!(
            "子任务分值之和为 {}（通常为 100）",
            out.total_score
        ));
    }

    out
}

fn dfs_has_cycle<'a>(
    node: &'a str,
    by_id: &HashMap<&'a str, &'a SubtaskSpec>,
    color: &mut HashMap<&'a str, u8>,
) -> bool {
    color.insert(node, 1);
    if let Some(spec) = by_id.get(node) {
        for dep in &spec.depends {
            let dep = dep.trim();
            if !by_id.contains_key(dep) {
                continue;
            }
            match color.get(dep).copied().unwrap_or(0) {
                1 => return true,
                0 if dfs_has_cycle(dep, by_id, color) => return true,
                _ => {}
            }
        }
    }
    color.insert(node, 2);
    false
}

/// Evaluates one solution's subtask scores, total score, and whether its `score` / `subtasks`
/// assertions pass.
pub struct SolutionSubtaskEval {
    pub total_score: f64,
    pub max_score: u32,
    pub subtask_scores: Vec<SolutionSubtaskScore>,
    pub assertions_matched: bool,
    pub failure_reasons: Vec<String>,
}

/// Evaluates subtask scores and total score without checking solution-level assertions.
pub fn score_subtasks(
    validation: &SubtaskValidation,
    cells_by_test: &HashMap<usize, &MatrixCell>,
) -> (f64, Vec<SolutionSubtaskScore>) {
    score_subtasks_inner(validation, cells_by_test, &HashSet::new(), false)
}

fn score_subtasks_inner(
    validation: &SubtaskValidation,
    cells_by_test: &HashMap<usize, &MatrixCell>,
    invalid_test_indices: &HashSet<usize>,
    ignore_invalid_tests: bool,
) -> (f64, Vec<SolutionSubtaskScore>) {
    const EPS: f64 = 1e-9;

    let summary_by_id: HashMap<&str, &SubtaskSummary> = validation
        .summaries
        .iter()
        .map(|s| (s.id.as_str(), s))
        .collect();

    let cell_ratio = |test_idx: usize| -> (Verdict, f64) {
        if !ignore_invalid_tests && invalid_test_indices.contains(&test_idx) {
            return (Verdict::JE, 0.0);
        }
        match cells_by_test.get(&test_idx) {
            Some(c) => {
                if c.verdict == Verdict::AC {
                    let r = c.score_ratio.unwrap_or(1.0).clamp(0.0, 1.0);
                    (Verdict::AC, r)
                } else {
                    (c.verdict, 0.0)
                }
            }
            None => (Verdict::JE, 0.0),
        }
    };

    let mut subtask_scores = Vec::with_capacity(validation.summaries.len());
    let mut total_score = 0.0f64;

    for summary in &validation.summaries {
        let deps = validation
            .transitive_deps
            .get(&summary.id)
            .map(Vec::as_slice)
            .unwrap_or(&[]);

        // Check transitive dependencies first.
        let mut deps_all_full = true;
        let mut deps_min_ratio = 1.0f64;
        let mut first_dep_fail_verdict: Option<Verdict> = None;

        for dep_id in deps {
            if let Some(dep_sum) = summary_by_id.get(dep_id.as_str()) {
                for &ti in &dep_sum.test_indices {
                    let (v, r) = cell_ratio(ti);
                    if v != Verdict::AC || r < 1.0 - EPS {
                        deps_all_full = false;
                    }
                    if v != Verdict::AC && first_dep_fail_verdict.is_none() {
                        first_dep_fail_verdict = Some(v);
                    }
                    deps_min_ratio = deps_min_ratio.min(r);
                }
            }
        }

        let mut owned_first_fail: Option<Verdict> = None;
        let mut owned_min_ratio = 1.0f64;
        let mut owned_ratio_sum = 0.0f64;
        let mut owned_all_full = !summary.test_indices.is_empty();

        for &ti in &summary.test_indices {
            let (v, r) = cell_ratio(ti);
            if v != Verdict::AC {
                owned_all_full = false;
                if owned_first_fail.is_none() {
                    owned_first_fail = Some(v);
                }
            } else if r < 1.0 - EPS {
                owned_all_full = false;
            }
            owned_min_ratio = owned_min_ratio.min(r);
            owned_ratio_sum += r;
        }

        let (score, full_score) = if summary.test_indices.is_empty() {
            (0.0, false)
        } else {
            match summary.scoring {
                SubtaskScoring::Min => {
                    let combined_min = owned_min_ratio.min(deps_min_ratio);
                    if combined_min <= EPS
                        || owned_first_fail.is_some()
                        || first_dep_fail_verdict.is_some()
                    {
                        (0.0, false)
                    } else {
                        let s = f64::from(summary.score) * combined_min;
                        (round_score(s), combined_min >= 1.0 - EPS)
                    }
                }
                SubtaskScoring::Sum => {
                    if !deps_all_full {
                        (0.0, false)
                    } else {
                        let per_test =
                            f64::from(summary.score) / (summary.test_indices.len() as f64);
                        let s = per_test * owned_ratio_sum;
                        (round_score(s), owned_all_full)
                    }
                }
            }
        };

        let verdict = owned_first_fail
            .or(first_dep_fail_verdict)
            .unwrap_or(Verdict::AC);

        total_score += score;
        subtask_scores.push(SolutionSubtaskScore {
            subtask_id: summary.id.clone(),
            max_score: summary.score,
            score,
            verdict,
            full_score,
            matched: None,
        });
    }

    (round_score(total_score), subtask_scores)
}

pub fn evaluate_solution_subtasks(
    validation: &SubtaskValidation,
    sol: &DiscoveredSolution,
    cells_by_test: &HashMap<usize, &MatrixCell>,
    invalid_test_indices: &HashSet<usize>,
) -> SolutionSubtaskEval {
    let summary_ids: HashSet<&str> = validation.summaries.iter().map(|s| s.id.as_str()).collect();
    let (total_score, mut subtask_scores) =
        score_subtasks_inner(validation, cells_by_test, invalid_test_indices, sol.is_main);

    let mut assertions_matched = true;
    let mut failure_reasons = Vec::new();

    for st_score in &mut subtask_scores {
        st_score.matched = sol.subtasks.get(&st_score.subtask_id).map(|exp| {
            let ok = exp.matches(st_score.verdict.as_str());
            if !ok {
                assertions_matched = false;
                failure_reasons.push(format!(
                    "subtask `{}` expected {:?}, got {}",
                    st_score.subtask_id,
                    exp.normalized(),
                    st_score.verdict
                ));
            }
            ok
        });
    }

    // Check for any subtask assertions referencing unknown subtask IDs.
    for req_id in sol.subtasks.keys() {
        if !summary_ids.contains(req_id.as_str()) {
            assertions_matched = false;
            failure_reasons.push(format!(
                "subtasks assertion references unknown subtask `{req_id}`"
            ));
        }
    }

    // Main solution must obtain full score across all subtasks.
    if sol.is_main && (total_score - f64::from(validation.total_score)).abs() > 1e-6 {
        assertions_matched = false;
        failure_reasons.push(format!(
            "main solution scored {total_score}/{} (must be full score)",
            validation.total_score
        ));
    }

    // Optional `score` assertion (exact or `[min, max]`).
    if let Some(score_exp) = sol.score
        && !score_exp.matches(total_score)
    {
        assertions_matched = false;
        failure_reasons.push(format!("expected score {score_exp:?}, got {total_score}"));
    }

    SolutionSubtaskEval {
        total_score,
        max_score: validation.total_score,
        subtask_scores,
        assertions_matched,
        failure_reasons,
    }
}

fn round_score(v: f64) -> f64 {
    (v * 10000.0).round() / 10000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::TestSource;

    fn make_test(index: usize, subtask: &str) -> ExpandedTest {
        ExpandedTest {
            index,
            name: format!("{index:02}"),
            tag: None,
            subtask: Some(subtask.to_owned()),
            is_sample: false,
            write_back_sample: false,
            source: TestSource::File {
                file_rel: format!("tests/{index:02}.in"),
            },
            gen_cmd: None,
            rule_index: Some(index - 1),
        }
    }

    fn make_cell(test_index: usize, verdict: Verdict, score_ratio: Option<f64>) -> MatrixCell {
        MatrixCell {
            test_index,
            test_name: format!("{test_index:02}"),
            solution: "ext.cpp".to_owned(),
            verdict,
            cpu_time_ms: 10,
            wall_time_ms: 10,
            peak_memory_kib: 1024,
            cache_hit: false,
            checker_message: String::new(),
            stderr: String::new(),
            output_preview: None,
            stale: false,
            repro_cmd: None,
            score_ratio,
            transcript: None,
            is_anomalous: false,
        }
    }

    #[test]
    fn score_subtasks_handles_forward_declared_dag_and_partial_credit_min() {
        // s2 is declared BEFORE s1, and s2 depends on s1.
        let subtasks = vec![
            SubtaskSpec {
                id: "s2".to_owned(),
                score: 60,
                scoring: SubtaskScoring::Min,
                depends: vec!["s1".to_owned()],
            },
            SubtaskSpec {
                id: "s1".to_owned(),
                score: 40,
                scoring: SubtaskScoring::Min,
                depends: vec![],
            },
        ];
        let tests = vec![make_test(1, "s1"), make_test(2, "s2")];
        let val = validate_subtask_config(&subtasks, &tests);
        assert!(val.errors.is_empty(), "{:?}", val.errors);

        // Partial credit on s1 (0.5) propagates to Min subtask s2 instead of zeroing it.
        let c1 = make_cell(1, Verdict::AC, Some(0.5));
        let c2 = make_cell(2, Verdict::AC, Some(1.0));
        let by_test = HashMap::from([(1, &c1), (2, &c2)]);
        let (total, scores) = score_subtasks(&val, &by_test);
        assert_eq!(scores.len(), 2);
        assert!((scores[0].score - 30.0).abs() < 1e-9, "{scores:?}");
        assert!((scores[1].score - 20.0).abs() < 1e-9, "{scores:?}");
        assert!((total - 50.0).abs() < 1e-9, "got {total}");
    }

    #[test]
    fn score_subtasks_rejects_failed_or_partial_zero_score_dependency() {
        let subtasks = vec![
            SubtaskSpec {
                id: "s0".to_owned(),
                score: 0,
                scoring: SubtaskScoring::Min,
                depends: vec![],
            },
            SubtaskSpec {
                id: "s_sum".to_owned(),
                score: 50,
                scoring: SubtaskScoring::Sum,
                depends: vec!["s0".to_owned()],
            },
            SubtaskSpec {
                id: "s_min".to_owned(),
                score: 50,
                scoring: SubtaskScoring::Min,
                depends: vec!["s0".to_owned()],
            },
        ];
        let tests = vec![
            make_test(1, "s0"),
            make_test(2, "s_sum"),
            make_test(3, "s_min"),
        ];
        let val = validate_subtask_config(&subtasks, &tests);
        assert!(val.errors.is_empty(), "{:?}", val.errors);

        // Zero-score dependency fails (ratio 0.0) -> both dependents get 0.
        let c1 = make_cell(1, Verdict::AC, Some(0.0));
        let c2 = make_cell(2, Verdict::AC, Some(1.0));
        let c3 = make_cell(3, Verdict::AC, Some(1.0));
        let by_test = HashMap::from([(1, &c1), (2, &c2), (3, &c3)]);
        let (total, scores) = score_subtasks(&val, &by_test);
        assert!((total - 0.0).abs() < 1e-9, "{scores:?}");

        // Zero-score dependency partial (ratio 0.4) -> Sum gets 0, Min propagates 0.4 * 50 = 20.
        let c1_partial = make_cell(1, Verdict::AC, Some(0.4));
        let by_test_partial = HashMap::from([(1, &c1_partial), (2, &c2), (3, &c3)]);
        let (total_p, scores_p) = score_subtasks(&val, &by_test_partial);
        assert!((scores_p[1].score - 0.0).abs() < 1e-9, "{scores_p:?}");
        assert!((scores_p[2].score - 20.0).abs() < 1e-9, "{scores_p:?}");
        assert!((total_p - 20.0).abs() < 1e-9, "got {total_p}");
    }

    #[test]
    fn score_subtasks_clamps_ratios_defaults_none_ac_to_one_and_rounds() {
        let subtasks = vec![SubtaskSpec {
            id: "s1".to_owned(),
            score: 100,
            scoring: SubtaskScoring::Sum,
            depends: vec![],
        }];
        let tests = vec![make_test(1, "s1"), make_test(2, "s1"), make_test(3, "s1")];
        let val = validate_subtask_config(&subtasks, &tests);
        assert!(val.errors.is_empty(), "{:?}", val.errors);

        // Test 1: AC with None ratio -> 1.0
        // Test 2: AC with unclamped >1.0 ratio -> clamped to 1.0
        // Test 3: AC with unclamped <0.0 ratio -> clamped to 0.0
        // Expected: (100 / 3) * (1.0 + 1.0 + 0.0) = 66.666666... -> rounded to 66.6667
        let c1 = make_cell(1, Verdict::AC, None);
        let c2 = make_cell(2, Verdict::AC, Some(2.5));
        let c3 = make_cell(3, Verdict::AC, Some(-0.7));
        let by_test = HashMap::from([(1, &c1), (2, &c2), (3, &c3)]);
        let (total, scores) = score_subtasks(&val, &by_test);
        assert!((scores[0].score - 66.6667).abs() < 1e-9, "{scores:?}");
        assert!((total - 66.6667).abs() < 1e-9, "got {total}");
    }
}
