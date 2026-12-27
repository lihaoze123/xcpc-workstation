// Headless UI tests for all five Info & Training destructive confirmation flows (§9.1 rule 4).

import { describe, expect, open, test } from "nsh/test";
import { formatContestDate, formatRunTimestamp } from "./info/infoLogic";

describe("Info & Training destructive action confirmations", () => {
  test("BoardView: VP session delete requires ConfirmDeleteModal, Cancel/Esc aborts, Confirm deletes (zh-CN & en)", async () => {
    await using app = await open("./deleteConfirmationHarness.tsx", {
      width: 960,
      height: 760,
      platform: "linux",
      storage: { mode: "board", lang: "zh-CN" },
    });

    await app.waitFor("id:board-session-vp-1");
    await app.waitFor("id:board-session-delete-vp-1");

    // 1. Clicking trash opens ConfirmDeleteModal with team name, date, and permanent removal copy.
    await app.press("id:board-session-delete-vp-1");
    await app.waitFor("id:board-delete-session-modal");
    const expectedDate = formatContestDate(1_760_000_000);
    expect(app.texts().some((s) => s.includes("Alpha Team"))).toBe(true);
    expect(app.texts().some((s) => s.includes(expectedDate))).toBe(true);
    expect(app.texts()).toContain("deleted-sessions:");

    // 2. Cancel aborts without deleting.
    await app.press("id:board-delete-session-cancel");
    await app.waitUntil(() => !app.shows("id:board-delete-session-modal"));
    expect(app.shows("id:board-session-vp-1")).toBe(true);
    expect(app.texts()).toContain("deleted-sessions:");

    // 3. Re-open and press Esc -> aborts without deleting.
    await app.press("id:board-session-delete-vp-1");
    await app.waitFor("id:board-delete-session-modal");
    await app.keyboard.press("escape");
    await app.waitUntil(() => !app.shows("id:board-delete-session-modal"));
    expect(app.shows("id:board-session-vp-1")).toBe(true);
    expect(app.texts()).toContain("deleted-sessions:");

    // 4. Switch to English, re-open, verify localized English copy, then Confirm deletes.
    await app.press("id:harness-toggle-lang");
    await app.waitFor("text:zh-CN");
    await app.press("id:board-session-delete-vp-1");
    await app.waitFor("id:board-delete-session-modal");
    expect(app.texts().some((s) => s.includes('Delete VP session for "Alpha Team"?'))).toBe(true);
    expect(app.texts().some((s) => s.includes(expectedDate) && s.includes("permanently removed"))).toBe(true);

    await app.press("id:board-delete-session-confirm");
    await app.waitUntil(() => !app.shows("id:board-delete-session-modal"));
    await app.waitUntil(() => !app.shows("id:board-session-vp-1"));
    expect(app.texts()).toContain("deleted-sessions:vp-1");
  });

  test("VpView: VP run delete requires ConfirmDeleteModal, Esc closes only modal (keeps popover & VpView), Confirm deletes and recomputes standings", async () => {
    await using app = await open("./deleteConfirmationHarness.tsx", {
      width: 960,
      height: 760,
      platform: "linux",
      storage: { mode: "vp", lang: "zh-CN" },
    });

    await app.waitFor("id:vp-view");
    await app.waitFor("id:vp-pinned-row");

    // Open problem A popover using keyboard shortcut 'a'.
    await app.keyboard.press("a");
    await app.waitFor("id:vp-cell-popover-0");
    await app.waitFor("id:vp-run-delete-run-1");

    // 1. Clicking run trash opens ConfirmDeleteModal showing run status & timestamp.
    const readStandingsCount = () => {
      const status = app.texts().find((s) => s.startsWith("deleted-runs:")) ?? "";
      const match = /standings:(\d+)/.exec(status);
      return match ? Number(match[1]) : 0;
    };
    const standingsBefore = readStandingsCount();
    expect(standingsBefore).toBeGreaterThanOrEqual(1);

    await app.press("id:vp-run-delete-run-1");
    await app.waitFor("id:vp-delete-run-modal");
    const expectedTime = formatRunTimestamp(125);
    expect(app.texts().some((s) => s.includes("AC") && s.includes(expectedTime))).toBe(true);
    expect(app.texts().some((s) => s.startsWith("deleted-runs:;") && s.endsWith(";back:0"))).toBe(true);

    // 2. Pressing Esc closes ONLY ConfirmDeleteModal — popover stays open and VpView does not navigate back.
    await app.keyboard.press("escape");
    await app.waitUntil(() => !app.shows("id:vp-delete-run-modal"));
    expect(app.shows("id:vp-cell-popover-0")).toBe(true);
    expect(app.shows("id:vp-run-delete-run-1")).toBe(true);
    expect(app.texts().some((s) => s.startsWith("deleted-runs:;") && s.endsWith(";back:0"))).toBe(true);

    // 3. Cancel also aborts without deleting.
    await app.press("id:vp-run-delete-run-1");
    await app.waitFor("id:vp-delete-run-modal");
    await app.press("id:vp-delete-run-cancel");
    await app.waitUntil(() => !app.shows("id:vp-delete-run-modal"));
    expect(app.shows("id:vp-run-delete-run-1")).toBe(true);
    expect(app.texts().some((s) => s.startsWith("deleted-runs:;") && s.endsWith(";back:0"))).toBe(true);

    // 4. Confirm deletes the run and recomputes standings.
    const standingsBeforeConfirm = readStandingsCount();
    await app.press("id:vp-run-delete-run-1");
    await app.waitFor("id:vp-delete-run-modal");
    await app.press("id:vp-delete-run-confirm");
    await app.waitUntil(() => !app.shows("id:vp-delete-run-modal"));
    await app.waitUntil(
      () =>
        app.texts().some((s) => s.startsWith("deleted-runs:run-1;") && s.endsWith(";back:0")) &&
        readStandingsCount() > standingsBeforeConfirm,
    );
    expect(app.shows("id:vp-run-delete-run-1")).toBe(false);
  });

  test("SourceManagerModal: remove opens ConfirmDeleteModal above SourceManagerModal, Esc closes only ConfirmDeleteModal, Confirm removes source", async () => {
    await using app = await open("./deleteConfirmationHarness.tsx", {
      width: 960,
      height: 760,
      platform: "linux",
      storage: { mode: "sources", lang: "zh-CN" },
    });

    await app.waitFor("id:info-source-manager-modal");
    await app.waitFor("id:info-source-row-feed-1");

    // 1. Choose Delete from row overflow menu -> opens ConfirmDeleteModal with source title.
    await app.press("id:info-source-more-feed-1");
    await app.waitFor("text:删除");
    await app.press("text:删除");
    await app.waitFor("id:info-source-remove-modal");
    expect(app.texts().some((s) => s.includes("选手博客"))).toBe(true);
    expect(app.texts()).toContain("removed:;changed:0;closed:0");

    // 2. Pressing Esc closes ONLY ConfirmDeleteModal; SourceManagerModal stays open underneath.
    await app.keyboard.press("escape");
    await app.waitUntil(() => !app.shows("id:info-source-remove-modal"));
    expect(app.shows("id:info-source-manager-modal")).toBe(true);
    expect(app.shows("id:info-source-row-feed-1")).toBe(true);
    expect(app.texts()).toContain("removed:;changed:0;closed:0");

    // 3. Re-open and press Cancel -> aborts without removing source.
    await app.press("id:info-source-more-feed-1");
    await app.waitFor("text:删除");
    await app.press("text:删除");
    await app.waitFor("id:info-source-remove-modal");
    await app.press("id:info-source-remove-cancel");
    await app.waitUntil(() => !app.shows("id:info-source-remove-modal"));
    expect(app.shows("id:info-source-manager-modal")).toBe(true);
    expect(app.shows("id:info-source-row-feed-1")).toBe(true);

    // 4. Re-open and Confirm -> removes source and refreshes list.
    await app.press("id:info-source-more-feed-1");
    await app.waitFor("text:删除");
    await app.press("text:删除");
    await app.waitFor("id:info-source-remove-modal");
    await app.press("id:info-source-remove-confirm");
    await app.waitUntil(() => !app.shows("id:info-source-remove-modal"));
    await app.waitUntil(() => !app.shows("id:info-source-row-feed-1"));
    expect(app.shows("id:info-source-manager-modal")).toBe(true);
    expect(app.texts()).toContain("removed:feed-1;changed:1;closed:0");
  });

  test("PracticeTab: batch remove requires ConfirmDeleteModal with count, Cancel/Esc preserves selection, Confirm clears statuses", async () => {
    await using app = await open("./deleteConfirmationHarness.tsx", {
      width: 1100,
      height: 760,
      platform: "linux",
      storage: { mode: "practice", lang: "zh-CN" },
    });

    await app.waitFor("id:practice-row-codeforces:1900a");
    await app.waitFor("id:practice-row-luogu:p3374");

    // Select both rows via section header checkbox.
    await app.press("id:practice-section-header-group:DP专题-check");
    await app.waitFor("id:practice-batch-remove");
    expect(app.texts().some((s) => s.includes("2"))).toBe(true);

    // 1. Clicking practice-batch-remove opens ConfirmDeleteModal showing selected count.
    await app.press("id:practice-batch-remove");
    await app.waitFor("id:practice-remove-confirm-modal");
    expect(app.texts().some((s) => s.includes("将 2 道题目移出做题？"))).toBe(true);
    expect(app.texts()).toContain("deleted-groups:;cleared:");

    // 2. Cancel preserves selection and problem statuses.
    await app.press("id:practice-remove-confirm-cancel");
    await app.waitUntil(() => !app.shows("id:practice-remove-confirm-modal"));
    expect(app.shows("id:practice-batch-remove")).toBe(true);
    expect(app.texts()).toContain("deleted-groups:;cleared:");

    // 3. Re-open and press Esc -> closes modal and PRESERVES selection (does not clear selection).
    await app.press("id:practice-batch-remove");
    await app.waitFor("id:practice-remove-confirm-modal");
    await app.keyboard.press("escape");
    await app.waitUntil(() => !app.shows("id:practice-remove-confirm-modal"));
    expect(app.shows("id:practice-batch-remove")).toBe(true);
    expect(app.texts()).toContain("deleted-groups:;cleared:");

    // 4. Confirm removes both problems and clears selection.
    await app.press("id:practice-batch-remove");
    await app.waitFor("id:practice-remove-confirm-modal");
    await app.press("id:practice-remove-confirm-btn");
    await app.waitUntil(() => !app.shows("id:practice-remove-confirm-modal"));
    await app.waitUntil(() => !app.shows("id:practice-batch-remove"));
    expect(app.texts().some((s) => s.includes("codeforces:1900a") && s.includes("luogu:p3374"))).toBe(true);
  });

  test("PracticeTab: section header & sidebar context menus mark Delete Group as destructive and open ConfirmDeleteModal", async () => {
    await using app = await open("./deleteConfirmationHarness.tsx", {
      width: 1100,
      height: 760,
      platform: "linux",
      storage: { mode: "practice", lang: "zh-CN" },
    });

    await app.waitFor("id:practice-section-header-group:DP专题");
    await app.waitFor("id:practice-sidebar-group-DP专题");

    // 1. Section header context menu: Delete Group must have destructive: true and open ConfirmDeleteModal.
    await app.rightClick("id:practice-section-header-group:DP专题");
    await app.waitFor("id:harness-captured-menu");
    expect(app.texts()).toContain("删除分组[destructive]");
    await app.press("text:删除分组[destructive]");
    await app.waitFor("id:practice-delete-group-modal");
    expect(app.texts().some((s) => s.includes("DP专题"))).toBe(true);
    expect(app.texts().some((s) => s.includes("保留在做题列表"))).toBe(true);
    expect(app.texts()).toContain("deleted-groups:;cleared:");

    // Esc aborts without deleting the group.
    await app.keyboard.press("escape");
    await app.waitUntil(() => !app.shows("id:practice-delete-group-modal"));
    expect(app.texts()).toContain("deleted-groups:;cleared:");

    // 2. Sidebar context menu: Delete Group must also have destructive: true and open ConfirmDeleteModal.
    await app.rightClick("id:practice-sidebar-group-DP专题");
    await app.waitFor("id:harness-captured-menu");
    expect(app.texts()).toContain("删除分组[destructive]");
    await app.press("text:删除分组[destructive]");
    await app.waitFor("id:practice-delete-group-modal");
    expect(app.texts().some((s) => s.includes("DP专题"))).toBe(true);

    // Cancel aborts without deleting the group.
    await app.press("id:practice-delete-group-cancel");
    await app.waitUntil(() => !app.shows("id:practice-delete-group-modal"));
    expect(app.texts()).toContain("deleted-groups:;cleared:");

    // Re-open in English, verify localized copy, and Confirm deletes group while keeping problems in Practice.
    await app.press("id:harness-toggle-lang");
    await app.waitFor("text:zh-CN");
    await app.rightClick("id:practice-sidebar-group-DP专题");
    await app.waitFor("id:harness-captured-menu");
    expect(app.texts()).toContain("Delete Group[destructive]");
    await app.press("text:Delete Group[destructive]");
    await app.waitFor("id:practice-delete-group-modal");
    expect(app.texts().some((s) => s.includes('Delete group "DP专题"?'))).toBe(true);
    expect(app.texts().some((s) => s.includes("remain in Practice"))).toBe(true);

    await app.press("id:practice-delete-group-confirm");
    await app.waitUntil(() => !app.shows("id:practice-delete-group-modal"));
    expect(app.texts()).toContain("deleted-groups:DP专题;cleared:");
    // Problems remain in Practice.
    expect(app.shows("id:practice-row-codeforces:1900a")).toBe(true);
  });

  test("PracticeTab: row context-menu remove from Practice requires ConfirmDeleteModal and preserves selection on cancel", async () => {
    await using app = await open("./deleteConfirmationHarness.tsx", {
      width: 1100,
      height: 760,
      platform: "linux",
      storage: { mode: "practice", lang: "zh-CN" },
    });

    await app.waitFor("id:practice-row-codeforces:1900a");
    // Select one row first so we verify selection preservation on cancel.
    await app.press("id:practice-row-codeforces:1900a-check");
    await app.waitFor("id:practice-batch-remove");

    await app.rightClick("id:practice-row-codeforces:1900a");
    await app.waitFor("id:harness-captured-menu");
    expect(app.texts()).toContain("移出做题[destructive]");
    await app.press("text:移出做题[destructive]");
    await app.waitFor("id:practice-remove-confirm-modal");
    expect(app.texts().some((s) => s.includes("将 1 道题目移出做题？"))).toBe(true);

    // Cancel preserves selection and problem status.
    await app.press("id:practice-remove-confirm-cancel");
    await app.waitUntil(() => !app.shows("id:practice-remove-confirm-modal"));
    expect(app.shows("id:practice-batch-remove")).toBe(true);
    expect(app.texts()).toContain("deleted-groups:;cleared:");

    // Confirm removes the problem and clears selection.
    await app.rightClick("id:practice-row-codeforces:1900a");
    await app.waitFor("id:harness-captured-menu");
    await app.press("text:移出做题[destructive]");
    await app.waitFor("id:practice-remove-confirm-modal");
    await app.press("id:practice-remove-confirm-btn");
    await app.waitUntil(() => !app.shows("id:practice-remove-confirm-modal"));
    await app.waitUntil(() => !app.shows("id:practice-batch-remove"));
    expect(app.texts()).toContain("deleted-groups:;cleared:codeforces:1900a");
  });
});
