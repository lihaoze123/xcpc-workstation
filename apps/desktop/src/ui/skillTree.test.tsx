import { describe, expect, open, test } from "nsh/test";
import { token } from "./theme";
import {
  computeInspectorOcclusionPan,
  nodeCardSurfaceStyle,
  proficiencyBarColor,
} from "./training/SkillTreePane";
import { DAG_NODE_H, DAG_NODE_W, type SkillNodeState } from "./training/progressionLogic";

function makeNode(overrides: Partial<SkillNodeState> = {}): SkillNodeState {
  return {
    id: "bit",
    domain: "ds",
    name: { zh: "树状数组", en: "Fenwick Tree" },
    layer: 0,
    prereqs: [],
    tags: ["bit"],
    level: "untouched",
    proven_level: "untouched",
    proficiency: 0,
    proficiency_source: "none",
    solves: 0,
    manual_status: "auto",
    inferred: false,
    self_assessed: false,
    recommended_next: false,
    recent_problems: [],
    verified_snippets: [],
    bound_sections: [],
    ...overrides,
  };
}

describe("SkillTreePane v0.12 P3: grayscale nodes, left-rail recommendations & inspector anchoring", () => {
  test("P3 ③: node cards and bars are grayscale by tier, with brand color strictly on selected and recommended_next borders", () => {
    const brand = token("primary");
    const fg = token("foreground");
    const secondary = token("secondary-foreground");
    const mutedFg = token("muted-foreground");
    const borderSubtle = token("border");
    const borderStrong = token("input");
    const amber = token("chart-4");

    // Proficient: foreground thin border, neutral dark-gray full bar, no brand color.
    const proficientNode = makeNode({ level: "proficient", proficiency: 100 });
    const proficientStyle = nodeCardSurfaceStyle(proficientNode, false);
    expect(proficientStyle.borderColor).toBe(fg);
    expect(proficientStyle.borderWidth).toBe(1);
    expect(proficiencyBarColor(proficientNode)).toBe(secondary);
    expect(proficientStyle.borderColor).not.toBe(brand);

    // Familiar / Novice / Learning: neutral border & neutral gray bar (no amber/teal/green).
    for (const level of ["familiar", "novice", "learning"] as const) {
      const node = makeNode({ level, proficiency: level === "familiar" ? 70 : 40 });
      const style = nodeCardSurfaceStyle(node, false);
      expect(style.borderColor).toBe(borderStrong);
      expect(style.borderColor).not.toBe(brand);
      expect(style.borderColor).not.toBe(amber);
      expect(proficiencyBarColor(node)).toBe(mutedFg);
    }

    // Untouched: subtle border, no shadow, no brand color.
    const untouchedNode = makeNode({ level: "untouched", proficiency: 0 });
    const untouchedStyle = nodeCardSurfaceStyle(untouchedNode, false);
    expect(untouchedStyle.borderColor).toBe(borderSubtle);
    expect(untouchedStyle.boxShadow).toBe("none");

    // Recommended next (unselected): brand border focus stroke even on untouched/learning nodes.
    for (const level of ["untouched", "learning"] as const) {
      const recNode = makeNode({ level, recommended_next: true });
      const recStyle = nodeCardSurfaceStyle(recNode, false);
      expect(recStyle.borderColor).toBe(brand);
      expect(recStyle.borderWidth).toBe(1.5);
    }

    // Selected node: brand focus border + brand focus ring.
    const selectedStyle = nodeCardSurfaceStyle(proficientNode, true);
    expect(selectedStyle.borderColor).toBe(brand);
    expect(selectedStyle.boxShadow).toBe(`0 0 0 2px ${brand}`);
  });

  test("P3 ②: computeInspectorOcclusionPan leaves non-occluded nodes untouched and pans minimally only when occluded", () => {
    const initial = { scale: 1, tx: 40, ty: 60 };

    // Node on the left side of the visible canvas: not occluded -> exact identity (zero movement, zero scale change).
    const untouched = computeInspectorOcclusionPan({
      transform: initial,
      nodeX: 20,
      nodeY: 40,
      visibleWidth: 620,
      visibleHeight: 500,
    });
    expect(untouched).toBe(initial);

    // Node whose right edge (40 + 520 + DAG_NODE_W = 708) exceeds visibleWidth - 16 (604) by 104px:
    // pans left by exactly 104px, keeping scale and ty unchanged.
    const occluded = computeInspectorOcclusionPan({
      transform: initial,
      nodeX: 520,
      nodeY: 40,
      visibleWidth: 620,
      visibleHeight: 500,
      margin: 16,
    });
    const expectedDelta = 40 + 520 + DAG_NODE_W - (620 - 16);
    expect(occluded.scale).toBe(initial.scale);
    expect(occluded.ty).toBe(initial.ty);
    expect(occluded.tx).toBe(Math.round(initial.tx - expectedDelta));
    expect(occluded.tx + 520 + DAG_NODE_W).toBeLessThanOrEqual(620 - 16);

    // Works with non-unit scale without altering scale.
    const scaled = { scale: 0.85, tx: 24, ty: 32 };
    const scaledOccluded = computeInspectorOcclusionPan({
      transform: scaled,
      nodeX: 600,
      nodeY: 40,
      visibleWidth: 500,
      visibleHeight: 480,
      margin: 16,
    });
    expect(scaledOccluded.scale).toBe(0.85);
    expect(scaledOccluded.ty).toBe(32);
    expect(scaledOccluded.tx).toBeLessThan(scaled.tx);
    expect(scaledOccluded.tx + 600 * 0.85 + DAG_NODE_W * 0.85).toBeLessThanOrEqual(500 - 16 + 1);
    expect(DAG_NODE_H).toBeGreaterThan(0);
  });

  test("P3 ①②: recommended problems live in left domain rail (no canvas floating card) and inspector toggle keeps canvas scale & left-edge anchor", async () => {
    const app = await open("./training/testHarness.tsx", {
      width: 1200,
      height: 820,
      storage: { mode: "shell-populated" },
    });
    await new Promise((r) => setTimeout(r, 40));

    // Jump to Skill Tree (opens with a node selected and inspector visible)
    await app.press("id:progression-strip-skills");
    await new Promise((r) => setTimeout(r, 60));

    expect(app.shows("id:training-skill-tree-pane")).toBe(true);
    expect(app.shows("id:skill-inspector-node-detail")).toBe(true);

    // P3 ①: Recommended problems are inside the left domain rail and NOT inside the DAG canvas,
    // and remain visible even while a node is selected.
    expect(app.shows("id:skill-domain-rail >> id:skill-domain-recommendations")).toBe(true);
    expect(app.shows("id:skill-dag-canvas >> id:skill-domain-recommendations")).toBe(false);
    expect(app.shows("id:skill-domain-rail >> id:skill-rec-problem-P3374")).toBe(true);

    const railBox = app.layout("id:skill-domain-rail");
    const recBox = app.layout("id:skill-domain-recommendations");
    expect(railBox).not.toBeNull();
    expect(recBox).not.toBeNull();
    if (railBox && recBox) {
      expect(recBox.x).toBeGreaterThanOrEqual(railBox.x - 1);
      expect(recBox.x + recBox.width).toBeLessThanOrEqual(railBox.x + railBox.width + 1);
    }

    // Record zoom percentage & world position while inspector is open
    const zoomTextBeforeClose = app.texts().find((s) => /^\d+%$/.test(s));
    const nodeBeforeClose = app.layout("id:skill-node-bit");
    expect(zoomTextBeforeClose).toBeDefined();
    expect(nodeBeforeClose).not.toBeNull();

    // P3 ②: Closing the inspector must NOT re-fit/re-scale or jump the tree back
    await app.press("id:skill-inspector-close");
    await new Promise((r) => setTimeout(r, 60));

    expect(app.shows("id:skill-inspector-node-detail")).toBe(false);
    expect(app.shows("id:skill-domain-rail >> id:skill-domain-recommendations")).toBe(true);
    expect(app.shows("id:skill-dag-canvas >> id:skill-domain-recommendations")).toBe(false);

    const zoomTextAfterClose = app.texts().find((s) => /^\d+%$/.test(s));
    const nodeAfterClose = app.layout("id:skill-node-bit");
    expect(zoomTextAfterClose).toBe(zoomTextBeforeClose);
    expect(nodeAfterClose).not.toBeNull();
    if (nodeBeforeClose && nodeAfterClose) {
      expect(Math.abs(nodeAfterClose.x - nodeBeforeClose.x)).toBeLessThanOrEqual(1);
      expect(Math.abs(nodeAfterClose.y - nodeBeforeClose.y)).toBeLessThanOrEqual(1);
    }

    // Re-selecting a non-occluded node re-opens inspector without changing zoom or jumping the left edge
    await app.press("id:skill-node-bit");
    await new Promise((r) => setTimeout(r, 60));

    expect(app.shows("id:skill-inspector-node-detail")).toBe(true);
    const zoomTextAfterReopen = app.texts().find((s) => /^\d+%$/.test(s));
    const nodeAfterReopen = app.layout("id:skill-node-bit");
    expect(zoomTextAfterReopen).toBe(zoomTextBeforeClose);
    if (nodeAfterClose && nodeAfterReopen) {
      expect(Math.abs(nodeAfterReopen.x - nodeAfterClose.x)).toBeLessThanOrEqual(1);
      expect(Math.abs(nodeAfterReopen.y - nodeAfterClose.y)).toBeLessThanOrEqual(1);
    }
  });
});
