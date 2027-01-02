// 3-step skippable competitor onboarding state machine & gating (Phase 13 Batch 3, spec §3).
// Zero-intrusion discipline: only activates after "快速开始" or creating a blank "刷题训练"
// workspace, and never auto-shows again once skipped or completed.

import { signal, Storage } from "nsh";
import { onWorkspaceReset } from "../store/workspace";
import type { PracticeView } from "./types";

export type OnboardingStep = 1 | 2 | 3;

export const COMPETITOR_ONBOARDING_STEPS: readonly OnboardingStep[] = [1, 2, 3];
export const COMPANION_EXTENSION_URL = "https://github.com/jmerle/competitive-companion#readme";

const STORAGE_KEY = "xcpc.competitor_onboarding_done";

export interface OnboardingEligibilityInput {
  /** Armed only by clicking "快速开始" or creating a new workspace in "刷题训练" mode. */
  armed: boolean;
  /** Persisted `competitor_onboarding_done` flag. */
  done: boolean;
  /** Whether any training dashboard data (accounts, local logs, AC, submissions, rating) exists. */
  hasTrainingData: boolean;
  /** Whether any OJ account handle is already configured. */
  hasConfiguredAccounts: boolean;
  /** Whether any practice items (VP groups, contest groups, or loose problems) already exist. */
  hasPracticeItems: boolean;
}

/** Pure gate: determines whether the 3-step competitor onboarding checklist should render. */
export function shouldShowCompetitorOnboarding(input: OnboardingEligibilityInput): boolean {
  return (
    input.armed &&
    !input.done &&
    !input.hasTrainingData &&
    !input.hasConfiguredAccounts &&
    !input.hasPracticeItems
  );
}

/** Returns true when a `PracticeView` already contains any practice entries. */
export function hasAnyPracticeItems(practice: PracticeView | undefined): boolean {
  if (!practice) return false;
  return (
    practice.vpGroups.length > 0 ||
    (practice.contestGroups?.length ?? 0) > 0 ||
    practice.loose.length > 0 ||
    practice.done.length > 0
  );
}

/** Pure step transitions for the 3-step checklist. */
export function nextOnboardingStep(step: OnboardingStep): OnboardingStep {
  if (step === 1) return 2;
  return 3;
}

export function prevOnboardingStep(step: OnboardingStep): OnboardingStep {
  if (step === 3) return 2;
  return 1;
}

/** Concise OS-specific C++ compiler install command for Step 3 missing-compiler hint. */
export function compilerInstallCommandForOs(os: string | undefined): string {
  const norm = (os ?? "").trim().toLowerCase();
  if (norm === "macos" || norm === "darwin") {
    return "xcode-select --install";
  }
  if (norm === "windows" || norm === "win32") {
    return "winget install -e --id BrechtSanders.WinLibs.POSIX.UCRT";
  }
  return "sudo apt install g++";
}

export const competitorOnboardingDone = signal<boolean>(false);
export const competitorOnboardingArmed = signal<boolean>(false);

// Hydrate persisted completion state asynchronously from NSH Storage.
try {
  const pending = Storage.getItem(STORAGE_KEY);
  if (pending && typeof pending.then === "function") {
    void pending
      .then((raw) => {
        if (raw === "1" || raw === "true") {
          competitorOnboardingDone.set(true);
          competitorOnboardingArmed.set(false);
        }
      })
      .catch(() => {});
  }
} catch {
  // Headless test environments may not back Storage.
}

/** Arms the 3-step onboarding checklist after "快速开始" or creating a blank training workspace. */
export function armCompetitorOnboarding(): void {
  if (competitorOnboardingDone()) return;
  competitorOnboardingArmed.set(true);
}

/** Disarms the onboarding checklist (e.g. when opening an existing, example, or authoring workspace). */
export function disarmCompetitorOnboarding(): void {
  competitorOnboardingArmed.set(false);
}

onWorkspaceReset(disarmCompetitorOnboarding);

/** Permanently marks the 3-step competitor onboarding checklist as skipped or completed. */
export function completeCompetitorOnboarding(): void {
  competitorOnboardingDone.set(true);
  competitorOnboardingArmed.set(false);
  try {
    Storage.setItem(STORAGE_KEY, "1");
  } catch {
    // Headless test environments may not back Storage.
  }
}

/** Resets onboarding signals for isolated unit tests. */
export function resetCompetitorOnboardingForTest(opts?: { armed?: boolean; done?: boolean }): void {
  competitorOnboardingDone.set(Boolean(opts?.done));
  competitorOnboardingArmed.set(Boolean(opts?.armed));
}
