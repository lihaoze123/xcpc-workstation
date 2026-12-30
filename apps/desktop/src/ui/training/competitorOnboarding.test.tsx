// Unit tests for 3-step competitor onboarding gating & state machine (Phase 13 Batch 3, spec §3).

import { describe, expect, test } from "nsh/test";
import {
  armCompetitorOnboarding,
  compilerInstallCommandForOs,
  competitorOnboardingArmed,
  competitorOnboardingDone,
  completeCompetitorOnboarding,
  disarmCompetitorOnboarding,
  hasAnyPracticeItems,
  nextOnboardingStep,
  prevOnboardingStep,
  resetCompetitorOnboardingForTest,
  shouldShowCompetitorOnboarding,
} from "./competitorOnboardingState";
import type { PracticeView } from "./types";

function emptyPracticeView(): PracticeView {
  return {
    vpGroups: [],
    contestGroups: [],
    loose: [],
    done: [],
    customGroups: [],
  };
}

describe("competitor onboarding trigger gating", () => {
  test("shows only when armed, not done, and workspace has no training/account/practice data", () => {
    expect(
      shouldShowCompetitorOnboarding({
        armed: true,
        done: false,
        hasTrainingData: false,
        hasConfiguredAccounts: false,
        hasPracticeItems: false,
      }),
    ).toBe(true);

    // Existing / example / authoring workspaces are not armed
    expect(
      shouldShowCompetitorOnboarding({
        armed: false,
        done: false,
        hasTrainingData: false,
        hasConfiguredAccounts: false,
        hasPracticeItems: false,
      }),
    ).toBe(false);

    // Previously skipped or completed
    expect(
      shouldShowCompetitorOnboarding({
        armed: true,
        done: true,
        hasTrainingData: false,
        hasConfiguredAccounts: false,
        hasPracticeItems: false,
      }),
    ).toBe(false);

    // Existing training logs / dashboard data
    expect(
      shouldShowCompetitorOnboarding({
        armed: true,
        done: false,
        hasTrainingData: true,
        hasConfiguredAccounts: false,
        hasPracticeItems: false,
      }),
    ).toBe(false);

    // Existing configured OJ account
    expect(
      shouldShowCompetitorOnboarding({
        armed: true,
        done: false,
        hasTrainingData: false,
        hasConfiguredAccounts: true,
        hasPracticeItems: false,
      }),
    ).toBe(false);

    // Existing practice items
    expect(
      shouldShowCompetitorOnboarding({
        armed: true,
        done: false,
        hasTrainingData: false,
        hasConfiguredAccounts: false,
        hasPracticeItems: true,
      }),
    ).toBe(false);
  });

  test("hasAnyPracticeItems detects vp_groups, contest_groups, and loose items", () => {
    expect(hasAnyPracticeItems(undefined)).toBe(false);
    expect(hasAnyPracticeItems(emptyPracticeView())).toBe(false);

    const withLoose = emptyPracticeView();
    withLoose.loose.push({
      key: "codeforces:1999a",
      platform: "codeforces",
      problemKey: "1999A",
      title: "A+B Again?",
      url: "https://codeforces.com/contest/1999/problem/A",
      status: "todo",
      difficulty: null,
      addedAt: 1,
      updatedAt: 1,
    });
    expect(hasAnyPracticeItems(withLoose)).toBe(true);

    const withVp = emptyPracticeView();
    withVp.vpGroups.push({
      contestId: "srk:icpc-2025",
      title: "ICPC 2025",
      shortTitle: "ICPC 2025",
      session: {
        id: "vp-1",
        contestId: "srk:icpc-2025",
        contestTitle: "ICPC 2025",
        teamName: "Me",
        startedAt: 1,
        endedAt: null,
        elapsedSeconds: 0,
        applyFreeze: true,
        ruleSet: "original",
        solvedCount: 0,
        penaltyMinutes: 0,
      },
      active: true,
      durationSeconds: 18000,
      updatedAt: 1,
      done: 0,
      total: 1,
      bindingUrl: null,
      problems: [],
      removed: [],
    });
    expect(hasAnyPracticeItems(withVp)).toBe(true);

    const withContest = emptyPracticeView();
    withContest.contestGroups!.push({
      key: "contest:codeforces:1999",
      platform: "codeforces",
      contestId: "1999",
      title: "Codeforces Round 964",
      updatedAt: 1,
      done: 0,
      total: 1,
      problems: [],
    });
    expect(hasAnyPracticeItems(withContest)).toBe(true);
  });

  test("arm / disarm / complete lifecycle never re-arms once completed", () => {
    try {
      resetCompetitorOnboardingForTest({ armed: false, done: false });
      expect(competitorOnboardingArmed()).toBe(false);
      expect(competitorOnboardingDone()).toBe(false);

      armCompetitorOnboarding();
      expect(competitorOnboardingArmed()).toBe(true);

      disarmCompetitorOnboarding();
      expect(competitorOnboardingArmed()).toBe(false);
      expect(competitorOnboardingDone()).toBe(false);

      armCompetitorOnboarding();
      expect(competitorOnboardingArmed()).toBe(true);

      completeCompetitorOnboarding();
      expect(competitorOnboardingDone()).toBe(true);
      expect(competitorOnboardingArmed()).toBe(false);

      // Subsequent arm calls are ignored once completed/skipped
      armCompetitorOnboarding();
      expect(competitorOnboardingArmed()).toBe(false);
      expect(competitorOnboardingDone()).toBe(true);
    } finally {
      resetCompetitorOnboardingForTest({ armed: false, done: false });
    }
  });
});

describe("competitor onboarding 3-step state machine", () => {
  test("nextOnboardingStep and prevOnboardingStep advance and clamp within 1..3", () => {
    expect(nextOnboardingStep(1)).toBe(2);
    expect(nextOnboardingStep(2)).toBe(3);
    expect(nextOnboardingStep(3)).toBe(3);

    expect(prevOnboardingStep(3)).toBe(2);
    expect(prevOnboardingStep(2)).toBe(1);
    expect(prevOnboardingStep(1)).toBe(1);
  });

  test("compilerInstallCommandForOs returns concise OS-specific install commands", () => {
    expect(compilerInstallCommandForOs("macos")).toBe("xcode-select --install");
    expect(compilerInstallCommandForOs("darwin")).toBe("xcode-select --install");
    expect(compilerInstallCommandForOs("windows")).toContain("winget install");
    expect(compilerInstallCommandForOs("win32")).toContain("winget install");
    expect(compilerInstallCommandForOs("linux")).toBe("sudo apt install g++");
    expect(compilerInstallCommandForOs(undefined)).toBe("sudo apt install g++");
  });
});
