import { describe, expect, test } from "nsh/test";
import { hasContestItemOverrides, nextStudioContestSelectionAfterRemove } from "./logic";

const BASE_ITEM = {
  overriddenTitle: false,
  overriddenTime: false,
  overriddenMemory: false,
  overriddenInput: false,
  overriddenOutput: false,
  overriddenShowMetadata: false,
  overrideOptionsJson: "{}",
};

describe("hasContestItemOverrides", () => {
  test("returns false when no metadata or template-option overrides are set", () => {
    expect(hasContestItemOverrides(BASE_ITEM)).toBe(false);
    expect(hasContestItemOverrides({ ...BASE_ITEM, overrideOptionsJson: "" })).toBe(false);
    expect(hasContestItemOverrides({ ...BASE_ITEM, overrideOptionsJson: "{\"olymp-classic\":{}}" })).toBe(false);
    expect(hasContestItemOverrides({ ...BASE_ITEM, overrideOptionsJson: "not-json" })).toBe(false);
  });

  test("returns true when any per-field metadata override flag is active", () => {
    expect(hasContestItemOverrides({ ...BASE_ITEM, overriddenTitle: true })).toBe(true);
    expect(hasContestItemOverrides({ ...BASE_ITEM, overriddenTime: true })).toBe(true);
    expect(hasContestItemOverrides({ ...BASE_ITEM, overriddenMemory: true })).toBe(true);
    expect(hasContestItemOverrides({ ...BASE_ITEM, overriddenInput: true })).toBe(true);
    expect(hasContestItemOverrides({ ...BASE_ITEM, overriddenOutput: true })).toBe(true);
    expect(hasContestItemOverrides({ ...BASE_ITEM, overriddenShowMetadata: true })).toBe(true);
  });

  test("returns true when template-option overrides contain at least one key", () => {
    expect(
      hasContestItemOverrides({
        ...BASE_ITEM,
        overrideOptionsJson: JSON.stringify({ "olymp-classic": { "show-tags": true } }),
      }),
    ).toBe(true);
  });
});

describe("nextStudioContestSelectionAfterRemove", () => {
  const items = [{ id: "pa" }, { id: "pb" }, { id: "pc" }];

  test("removing the active middle problem selects the next problem at the same label", () => {
    expect(
      nextStudioContestSelectionAfterRemove({
        items,
        removedId: "pb",
        activeProblemId: "pb",
        coverActive: false,
        hasCover: true,
      }),
    ).toEqual({ label: "B", coverActive: false });
  });

  test("removing the active last problem selects the previous problem", () => {
    expect(
      nextStudioContestSelectionAfterRemove({
        items,
        removedId: "pc",
        activeProblemId: "pc",
        coverActive: false,
        hasCover: true,
      }),
    ).toEqual({ label: "B", coverActive: false });
  });

  test("removing an earlier problem follows the active problem to its shifted label", () => {
    expect(
      nextStudioContestSelectionAfterRemove({
        items,
        removedId: "pa",
        activeProblemId: "pc",
        coverActive: false,
        hasCover: true,
      }),
    ).toEqual({ label: "B", coverActive: false });
  });

  test("removing a later problem preserves the active problem label", () => {
    expect(
      nextStudioContestSelectionAfterRemove({
        items,
        removedId: "pc",
        activeProblemId: "pa",
        coverActive: false,
        hasCover: true,
      }),
    ).toEqual({ label: "A", coverActive: false });
  });

  test("removing the last remaining problem falls back to cover when hasCover is true", () => {
    expect(
      nextStudioContestSelectionAfterRemove({
        items: [{ id: "pa" }],
        removedId: "pa",
        activeProblemId: "pa",
        coverActive: false,
        hasCover: true,
      }),
    ).toEqual({ label: undefined, coverActive: true });

    expect(
      nextStudioContestSelectionAfterRemove({
        items: [{ id: "pa" }],
        removedId: "pa",
        activeProblemId: "pa",
        coverActive: false,
        hasCover: false,
      }),
    ).toEqual({ label: undefined, coverActive: false });
  });

  test("stays on cover when cover was already active", () => {
    expect(
      nextStudioContestSelectionAfterRemove({
        items,
        removedId: "pa",
        activeProblemId: "pa",
        coverActive: true,
        hasCover: true,
      }),
    ).toEqual({ label: undefined, coverActive: true });
  });
});
