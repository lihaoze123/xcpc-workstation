// TypeScript models for Phase 5 Snippets, C++ Bundler, and Living TRD (backed by native NSH DTOs).

import type {
  BundleResultJs,
  CodeHashBlockJs,
  PrintedSnippetCodeJs,
  SnippetDetailJs,
  SnippetDetailPayloadJs,
  SnippetListPayloadJs,
  SnippetMetaJs,
  SnippetReverseRefsJs,
  SnippetSummaryItemJs,
  SnippetTextFileJs,
  SnippetVerifyCaseResultJs,
  SnippetVerifyJobStateJs,
  SnippetVerifyReportJs,
  SnippetVerifySpecJs,
  TrdChapterJs,
  TrdDetailJs,
  TrdDetailPayloadJs,
  TrdMetaJs,
  TrdPreflightIssueJs,
  TrdSummaryItemJs,
  TrdUnfreezeDiffJs,
  TrdUnfreezeSnippetDiffJs,
} from "xcpc-workstation/native";
import type { TemplateInfo } from "../templates";

export type SnippetVerifyStatus = "unverified" | "passed" | "failed" | "stale";

export type SnippetVerifySpec = SnippetVerifySpecJs;
export type SnippetSummaryItem = SnippetSummaryItemJs;
export type SnippetListPayload = SnippetListPayloadJs;
export type SnippetTextFile = SnippetTextFileJs;
export type SnippetMeta = SnippetMetaJs;
export type SnippetReverseRefs = SnippetReverseRefsJs;
export type CodeHashBlock = CodeHashBlockJs;
export type PrintedSnippetCode = PrintedSnippetCodeJs;
export type SnippetDetail = SnippetDetailJs;
export type SnippetVerifyCaseResult = SnippetVerifyCaseResultJs;
export type SnippetVerifyReport = SnippetVerifyReportJs;
export type SnippetDetailPayload = SnippetDetailPayloadJs;
export type SnippetVerifyJobState = SnippetVerifyJobStateJs;
export type BundleResult = BundleResultJs;

export type TrdChapter = TrdChapterJs;
export type TrdMeta = TrdMetaJs;
export type TrdSummaryItem = TrdSummaryItemJs;
export type TrdDetail = TrdDetailJs;

export type TrdPreflightKind =
  | "missing_snippet"
  | "missing_dependency"
  | "dependency_cycle"
  | "unverified_snippet"
  | "stale_snippet"
  | "failed_snippet";

export type TrdPreflightIssue = TrdPreflightIssueJs;
export type TrdDetailPayload = TrdDetailPayloadJs;
export type TrdUnfreezeSnippetDiff = TrdUnfreezeSnippetDiffJs;
export type TrdUnfreezeDiff = TrdUnfreezeDiffJs;

export interface TrdTemplatesCatalog {
  default: string;
  templates: TemplateInfo[];
  presets: { id: string; name: unknown; description: unknown }[];
  fonts: string[];
}
