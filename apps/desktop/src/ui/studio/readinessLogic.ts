// Pure types and formatting/aggregation helpers for Phase 3D:
// - Stress test result parsing (still carried via `PackageBuildStatusJs.reportJson`)
// - External tester adopt heuristics
// - Contest readiness audit batch target selection

import type { AuditPolicyResultJs, ContestAuditReportJs } from "xcpc-workstation/native";

export type AuditFailOnData = "none" | "error" | "warning";
export type AuditPolicyResultData = AuditPolicyResultJs;
export type ContestAuditReportData = ContestAuditReportJs;

export function normalizeAuditFailOn(value: string | null | undefined): AuditFailOnData {
  if (value === "warning" || value === "error") return value;
  return "none";
}

export function isContestAuditPolicyBlocked(report: ContestAuditReportJs | undefined): boolean {
  return report?.policyResult?.passed === false;
}

export interface StressTranscriptEntryData {
  run?: number | null;
  direction: "to_solution" | "from_solution" | string;
  data: string;
}

export interface StressTranscriptData {
  entries: StressTranscriptEntryData[];
  truncated?: boolean;
  total_bytes?: number;
}

export interface StressResultData {
  problem_id: string;
  found_counterexample: boolean;
  iterations_run: number;
  elapsed_ms: number;
  seed?: number | null;
  gen_cmd?: string | null;
  saved_test_path?: string | null;
  failing_solution?: string | null;
  verdict?: string | null;
  input_preview?: string | null;
  std_output_preview?: string | null;
  solution_output_preview?: string | null;
  checker_message?: string | null;
  transcript?: StressTranscriptData | null;
  grader?: string | null;
  sample_grader?: string | null;
  grader_headers?: string[];
}

export function parseStressResult(json: string | null | undefined): StressResultData | undefined {
  if (!json) return undefined;
  try {
    return JSON.parse(json) as StressResultData;
  } catch {
    return undefined;
  }
}

/** Suggests default `expect` verdict list when adopting an external submission. */
export function inferAdoptExpect(verdict: string): string[] {
  const upper = verdict.trim().toUpperCase();
  if (upper === "AC" || upper === "WA" || upper === "TLE" || upper === "MLE" || upper === "RE" || upper === "PE") {
    return [upper];
  }
  return ["AC"];
}

/** Problems 「检查」 runs (§4): the ones not checked yet or with issues; every one with `all`. */
export function idsToCheck(report: ContestAuditReportJs | undefined, all: boolean): string[] {
  if (!report) return [];
  return report.problems
    .filter((r) => r.verificationStatus !== "statement_only")
    .filter((r) => all || r.verificationStatus !== "fresh" || r.riskFlags.some((f) => f.level === "error"))
    .map((r) => r.problemId);
}
