//「成长 → 技能树」three-pane Blueprint DAG (Phase 8B/8C, collapsed by 8D, refined by v0.12 P3):
// - Left domain rail: overall progress + domains (name, lit/total) + domain recommended problems (≤ 3)
// - Center dot-grid DAG canvas: Core-derived layers, barycenter-ordered rows, routed long edges,
//   GPU transform pan/zoom, left-anchored on inspector toggle with minimal spring pan only on occlusion,
//   grayscale proficiency cards with brand stroke reserved for selected & recommended-next focus
// - Right 296px inspector: node header, sheet problems, prerequisites and recent solves when a node
//   is selected. Narrow windows turn it into an overlay drawer. Esc closes the inspector.

import {
  Canvas,
  cleanup,
  colorScheme,
  computed,
  effect,
  Scroll,
  signal,
  Text,
  untracked,
  View,
  type ViewStyle,
} from "nsh";
import { Input } from "nsh/base";
import { Preview, type WikiDocTocJs, type WikiSearchHitJs } from "xcpc-workstation/native";
import { Icon } from "../Icon";
import { resolveLocalized, t } from "../i18n";
import { Btn, Chip, DelayedSpinner, FOCUS_RING, IconBtn, RatingBadge, tip, TruncText } from "../kit";
import { PageLoading } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { cardShadow, popoverShadow, skillTreePalette, token } from "../theme";
import { showErrorToast, showToast } from "../Toast";
import {
  colorTransition,
  CONTROL,
  FONT_WEIGHT,
  hoverHighlightTransition,
  panelExitMs,
  panelTransform,
  panelTransition,
  RADIUS,
  SPACE,
  spatialEnabled,
  SPRING,
  springCss,
  springSettleMs,
  TYPE,
} from "../tokens";
import { isEn } from "./locale";
import { openProblemInPractice } from "./openInPractice";
import { ProblemRow } from "./ProblemRow";
import { practiceCanonicalKey } from "./types";
import {
  wikiLinkSkill,
  wikiListPacks,
  wikiResolveSkill,
  wikiSearch,
  wikiUnlinkSkill,
} from "../info/wikiBridge";
import { pluginsRevision } from "../store/plugins";
import {
  computeChainHighlight,
  computeFitTransform,
  DAG_NODE_H,
  DAG_NODE_W,
  layoutDomainDag,
  resolveBoundSections,
  sheetItemKey,
  zoomAtPoint,
  type DagTransform,
  type MasteryLevel,
  type ProblemSheetItemState,
  type RecommendedProblem,
  type SkillDomainState,
  type SkillManualStatus,
  type SkillNodeState,
  type ToggleSheetItemAcRequest,
  type TrainingProgression,
} from "./progressionLogic";

const DOMAIN_RAIL_W_ZH = 188;
const DOMAIN_RAIL_W_EN = 240;
const INSPECTOR_W = 296;
const NARROW_BREAKPOINT = 960;
const DOT_GRID_STEP = 20;
const MAX_RECENT_SHOWN = 3;
/** S3: thickened 4px bottom progress bar on skill tree node cards. */
const NODE_BAR_H = 4;

/**
 * P3: Computes the minimal pan adjustment needed to keep a selected node inside the visible
 * canvas bounds (e.g., when the right inspector opens and would cover the selected node).
 * Never changes scale, and returns the exact input transform unchanged when the node is not occluded.
 */
export function computeInspectorOcclusionPan(params: {
  transform: DagTransform;
  nodeX: number;
  nodeY: number;
  visibleWidth: number;
  visibleHeight: number;
  margin?: number;
}): DagTransform {
  const { transform: tr, nodeX, nodeY, visibleWidth, visibleHeight } = params;
  const margin = params.margin ?? SPACE[16];
  const nodeW = DAG_NODE_W * tr.scale;
  const nodeH = DAG_NODE_H * tr.scale;
  const visW = Math.max(nodeW + margin * 2, visibleWidth);
  const visH = Math.max(nodeH + margin * 2, visibleHeight);
  const screenX = tr.tx + nodeX * tr.scale;
  const screenY = tr.ty + nodeY * tr.scale;
  const rightLimit = visW - margin;
  const bottomLimit = visH - margin;

  let nextTx = tr.tx;
  let nextTy = tr.ty;
  let changed = false;

  if (screenX + nodeW > rightLimit) {
    nextTx -= screenX + nodeW - rightLimit;
    changed = true;
  }
  if (nextTx + nodeX * tr.scale < margin) {
    nextTx += margin - (nextTx + nodeX * tr.scale);
    changed = true;
  }
  if (screenY + nodeH > bottomLimit) {
    nextTy -= screenY + nodeH - bottomLimit;
    changed = true;
  }
  if (nextTy + nodeY * tr.scale < margin) {
    nextTy += margin - (nextTy + nodeY * tr.scale);
    changed = true;
  }

  if (!changed) return tr;
  return { scale: tr.scale, tx: Math.round(nextTx), ty: Math.round(nextTy) };
}

function levelDisplayLabel(level: string): string {
  switch (level) {
    case "untouched":
      return t("training.progression.levelUntouched");
    case "learning":
      return t("training.progression.levelLearning");
    case "novice":
      return t("training.progression.levelNovice");
    case "familiar":
      return t("training.progression.levelFamiliar");
    case "proficient":
      return t("training.progression.levelProficient");
    default:
      return level;
  }
}

/** P3: grayscale proficiency bar — dark neutral gray for proficient, neutral gray for in-progress tiers. */
export function proficiencyBarColor(node: SkillNodeState): string {
  if (node.level === "proficient") return token("secondary-foreground");
  return token("muted-foreground");
}

/**
 * P3: grayscale node surfaces by mastery tier; brand color (`primary`) is reserved strictly
 * for the focus strokes of the currently selected node and "recommended next" node (R1).
 */
export function nodeCardSurfaceStyle(node: SkillNodeState, selected: boolean): ViewStyle {
  const pal = skillTreePalette();
  const brand = token("ring");

  let borderWidth = 1;
  let borderColor = token("border");
  let backgroundColor = token("card");
  let boxShadow = cardShadow();

  if (node.level === "proficient") {
    borderWidth = 1;
    borderColor = token("foreground");
  } else if (node.level === "familiar" || node.level === "novice" || node.level === "learning") {
    borderWidth = 1;
    borderColor = token("input");
  } else if (!node.recommendedNext) {
    // Untouched: light muted surface, thin border, no shadow.
    borderColor = token("border");
    backgroundColor = colorScheme() === "dark" ? pal.untouchedBg : token("muted");
    boxShadow = "none";
  }

  if (node.recommendedNext && !selected) {
    borderWidth = 1.5;
    borderColor = brand;
  }

  if (selected) {
    borderWidth = 1.5;
    borderColor = brand;
    boxShadow = `0 0 0 2px ${brand}`;
  }

  return { borderWidth, borderStyle: "solid", borderColor, backgroundColor, boxShadow };
}

/** S3: tier-based bottom progress bar fill percentage. */
function nodeTierBarPct(node: SkillNodeState): number {
  if (node.level === "proficient") return 100;
  if (node.level === "familiar") return Math.max(66, Math.min(100, node.proficiency));
  if (node.level === "novice" || node.level === "learning") {
    return Math.max(33, Math.min(100, node.proficiency));
  }
  return 0;
}

function SkillNodeCard(props: {
  node: SkillNodeState;
  x: number;
  y: number;
  selected: boolean;
  dimmed: boolean;
  onSelect: () => void;
  onHoverChange: (hovered: boolean) => void;
}) {
  const n = () => props.node;
  const quiet = () => n().level === "untouched" && !n().recommendedNext;
  const proficient = () => n().level === "proficient";
  const showRecBadge = () => n().recommendedNext && !proficient();
  const barPct = () => nodeTierBarPct(n());

  return (
    <View
      testID={`skill-node-${n().id}`}
      onPress={() => props.onSelect()}
      onMouseEnter={() => props.onHoverChange(true)}
      onMouseLeave={() => props.onHoverChange(false)}
      class={FOCUS_RING}
      style={{
        position: "absolute",
        left: props.x,
        top: props.y,
        width: DAG_NODE_W,
        height: DAG_NODE_H,
        borderRadius: RADIUS.md,
        paddingLeft: SPACE[12],
        paddingRight: SPACE[12],
        justifyContent: "center",
        overflow: "hidden",
        cursor: "pointer",
        opacity: props.dimmed ? 0.28 : 1,
        ...hoverHighlightTransition(),
        ...nodeCardSurfaceStyle(n(), props.selected),
      }}
    >
      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
        <TruncText
          style={{
            ...TYPE.caption,
            fontWeight: proficient() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
            flex: 1,
            minWidth: 0,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class={quiet() ? "text-muted-foreground" : "text-foreground"}
        >
          {resolveLocalized(n().name) || n().id}
        </TruncText>
        <If when={showRecBadge()}>
          <Text
            testID={`skill-node-rec-badge-${n().id}`}
            style={{
              ...TYPE.micro,
              fontWeight: FONT_WEIGHT.regular,
              flexShrink: 0,
              numberOfLines: 1,
              textOverflow: "ellipsis",
            }}
            class="text-secondary-foreground"
          >
            {isEn() ? "Next" : "推荐"}
          </Text>
        </If>
      </View>

      {/* Bottom 4px proficiency bar, strictly clipped to rounded bottom corners (S3). */}
      <If when={barPct() > 0}>
        <View
          style={{
            position: "absolute",
            left: 0,
            right: 0,
            bottom: 0,
            height: NODE_BAR_H,
            borderBottomLeftRadius: RADIUS.md,
            borderBottomRightRadius: RADIUS.md,
            overflow: "hidden",
            pointerEvents: "none",
          }}
        >
          <View
            testID={`skill-node-bar-${n().id}`}
            style={{
              width: `${barPct()}%`,
              height: "100%",
              backgroundColor: proficiencyBarColor(n()),
            }}
          />
        </View>
      </If>
    </View>
  );
}

export function SkillTreePane(props: {
  progression: TrainingProgression | undefined;
  selectedDomainId: string;
  selectedNodeId: string | null;
  readOnly?: boolean;
  /** True while a manual skill or domain status IPC update is in flight. */
  statusPending?: boolean;
  /** Lowercase canonical keys currently open in 「做题」 (Phase 10.5 §1.5). */
  inPracticeKeys?: ReadonlySet<string>;
  onSelectDomain: (domainId: string) => void;
  onSelectNode: (nodeId: string | null) => void;
  onSetNodeStatus: (nodeId: string, status: SkillManualStatus) => void;
  onSetDomainStatus?: (domainId: string, status: SkillManualStatus) => void;
  onToggleSheetItemAc?: (req: ToggleSheetItemAcRequest) => void;
  onAddSheetItemToPractice?: (item: ProblemSheetItemState) => void;
  onOpenSheetSection?: (sheetId: string, sectionId: string) => void;
  onDrilldownNode: (node: SkillNodeState) => void;
  onOpenSnippet?: (slug: string) => void;
  onOpenWiki?: (target: { docUid: string; anchor?: string }) => void;
  onOpenProblemEditorial?: (problemId: string) => void;
}) {
  const paneWidth = signal(1120);
  const paneMeasured = signal(false);
  const canvasSize = signal({ width: 640, height: 480 });
  const canvasMeasured = signal(false);
  const transform = signal<DagTransform>({ scale: 1, tx: 24, ty: 24 });
  const panAnimating = signal(false);
  const hoveredNodeId = signal<string | null>(null);
  const dragging = signal(false);
  let pointerDown = false;
  let dragOrigin = { x: 0, y: 0, tx: 0, ty: 0 };
  let lastFitKey = "";
  let panSettleTimer: ReturnType<typeof setTimeout> | undefined;

  const clearPanAnimation = () => {
    if (panSettleTimer !== undefined) {
      clearTimeout(panSettleTimer);
      panSettleTimer = undefined;
    }
    if (untracked(panAnimating)) {
      panAnimating.set(false);
    }
  };

  const triggerPanAnimation = (next: DagTransform) => {
    if (panSettleTimer !== undefined) {
      clearTimeout(panSettleTimer);
      panSettleTimer = undefined;
    }
    if (spatialEnabled()) {
      panAnimating.set(true);
      panSettleTimer = setTimeout(() => {
        panSettleTimer = undefined;
        panAnimating.set(false);
      }, springSettleMs(SPRING.smooth));
    } else {
      panAnimating.set(false);
    }
    transform.set(next);
  };

  const narrowMode = computed(() => paneWidth() < NARROW_BREAKPOINT);

  const domains = computed(() => props.progression?.domains ?? []);
  const allNodes = computed(() => props.progression?.nodes ?? []);
  const sheets = computed(() => props.progression?.sheets ?? []);
  const hasSheets = computed(() => sheets().length > 0);

  const nodeById = computed(() => {
    const m = new Map<string, SkillNodeState>();
    for (const n of allNodes()) m.set(n.id, n);
    return m;
  });

  const activeDomain = computed<SkillDomainState | undefined>(() => {
    const list = domains();
    return list.find((d) => d.id === props.selectedDomainId) ?? list[0];
  });

  const domainNodes = computed(() => {
    const dom = activeDomain();
    if (!dom) return [];
    return allNodes().filter((n) => n.domain === dom.id);
  });

  /** Core already caps recommendations at 3 per domain, in priority order. */
  const domainRecommendations = computed<RecommendedProblem[]>(() => {
    const dom = activeDomain();
    if (!dom) return [];
    return (props.progression?.recommendedProblems ?? []).filter((r) => r.domainId === dom.id);
  });

  const dagLayout = computed(() => layoutDomainDag(domainNodes()));

  const chain = computed(() => computeChainHighlight(domainNodes(), hoveredNodeId()));

  const selectedNode = computed(() =>
    props.selectedNodeId ? nodeById().get(props.selectedNodeId) : undefined,
  );

  // Hide closed floating drawer with `display: "none"` after exit transition so off-screen
  // controls never leak into the Tab focus chain (matching `studio/Inspector.tsx`).
  const drawerOpen = computed(() => narrowMode() && Boolean(selectedNode()));
  const drawerDisplayed = signal(false);
  const drawerShown = signal(false);
  let drawerHideTimer: ReturnType<typeof setTimeout> | undefined;
  let drawerOpenRaf: number | undefined;
  effect(() => {
    const isOpen = drawerOpen();
    if (drawerHideTimer !== undefined) {
      clearTimeout(drawerHideTimer);
      drawerHideTimer = undefined;
    }
    if (drawerOpenRaf !== undefined) {
      cancelAnimationFrame(drawerOpenRaf);
      drawerOpenRaf = undefined;
    }
    if (isOpen) {
      if (untracked(drawerDisplayed)) {
        drawerShown.set(true);
      } else {
        drawerDisplayed.set(true);
        if (panelExitMs() === 0) {
          drawerShown.set(true);
        } else {
          drawerShown.set(false);
          drawerOpenRaf = requestAnimationFrame(() => {
            drawerOpenRaf = undefined;
            drawerShown.set(true);
          });
        }
      }
    } else {
      drawerShown.set(false);
      const dur = panelExitMs();
      if (dur === 0) {
        drawerDisplayed.set(false);
      } else {
        drawerHideTimer = setTimeout(() => {
          drawerHideTimer = undefined;
          drawerDisplayed.set(false);
        }, dur);
      }
    }
  });
  cleanup(() => {
    if (drawerHideTimer !== undefined) clearTimeout(drawerHideTimer);
    if (drawerOpenRaf !== undefined) cancelAnimationFrame(drawerOpenRaf);
    if (panSettleTimer !== undefined) clearTimeout(panSettleTimer);
  });

  const selectedBoundSections = computed(() => {
    const sel = selectedNode();
    if (!sel || sel.boundSections.length === 0) return [];
    return resolveBoundSections(sheets(), sel.boundSections);
  });

  const hasWikiPacks = computed(() => {
    pluginsRevision();
    return wikiListPacks().length > 0;
  });

  const linkedWikiDocs = signal<WikiDocTocJs[]>([]);
  const wikiLinkPickerOpen = signal(false);
  const wikiLinkQuery = signal("");
  const wikiLinkRev = signal(0);

  effect(() => {
    const sel = selectedNode();
    wikiLinkRev();
    pluginsRevision();
    if (!sel) {
      linkedWikiDocs.set([]);
      return;
    }
    const res = wikiResolveSkill(sel.id);
    linkedWikiDocs.set(res?.docs ?? []);
  });

  effect(() => {
    selectedNode();
    wikiLinkPickerOpen.set(false);
    wikiLinkQuery.set("");
  });

  const wikiCandidates = computed<WikiSearchHitJs[]>(() => {
    if (!wikiLinkPickerOpen()) return [];
    const q = wikiLinkQuery().trim();
    if (!q) return [];
    const existing = new Set(linkedWikiDocs().map((d) => d.docUid));
    return wikiSearch(q, { limit: 8 })
      .filter((h) => !existing.has(h.docUid))
      .slice(0, 6);
  });

  const handleLinkWikiDoc = (docUid: string) => {
    const sel = selectedNode();
    if (!sel) return;
    const res = wikiLinkSkill(sel.id, docUid);
    if (!res.ok) {
      if (res.error) showErrorToast(res);
      return;
    }
    wikiLinkPickerOpen.set(false);
    wikiLinkQuery.set("");
    wikiLinkRev.set(wikiLinkRev() + 1);
  };

  const handleUnlinkWikiDoc = (docUid: string) => {
    const sel = selectedNode();
    if (!sel) return;
    const res = wikiUnlinkSkill(sel.id, docUid);
    if (!res.ok) {
      if (res.error) showErrorToast(res);
      return;
    }
    wikiLinkRev.set(wikiLinkRev() + 1);
  };

  // P3: Fit centers the DAG purely by tree bounds (no floating card obstacle on canvas).
  const fitCanvas = () => {
    clearPanAnimation();
    const lay = dagLayout();
    const vp = canvasSize();
    transform.set(computeFitTransform(lay.width, lay.height, vp.width, vp.height));
  };

  // P3: Only auto-fit on initial canvas measurement or when switching domains / node set.
  // Opening or closing the right inspector changes canvas width without triggering a re-fit,
  // keeping the tree anchored at its left edge with scale and position preserved.
  effect(() => {
    const domId = activeDomain()?.id ?? "";
    const measured = canvasMeasured();
    const lay = dagLayout();
    const vp = untracked(canvasSize);
    if (!domId || vp.width <= 0 || vp.height <= 0) return;
    const key = `${domId}:${lay.nodes.length}:${measured ? 1 : 0}`;
    if (key !== lastFitKey) {
      lastFitKey = key;
      clearPanAnimation();
      transform.set(computeFitTransform(lay.width, lay.height, vp.width, vp.height));
    }
  });

  const stepZoom = (factor: number) => {
    clearPanAnimation();
    const vp = canvasSize();
    transform.set(
      zoomAtPoint(transform(), transform().scale * factor, vp.width / 2, vp.height / 2),
    );
  };

  const statusMenuEntries = (node: SkillNodeState): MenuEntry[] => [
    { id: "learning", label: t("training.progression.markLearning"), checked: node.manualStatus === "learning" },
    { id: "proficient", label: t("training.progression.markProficient"), checked: node.manualStatus === "proficient" },
    { id: "auto", label: t("training.progression.markAuto"), checked: node.manualStatus === "auto" },
  ];

  const domainHasManualOverride = computed(() =>
    domainNodes().some((n) => n.manualStatus !== "auto"),
  );

  const domainMenuEntries = computed<MenuEntry[]>(() => {
    const entries: MenuEntry[] = [
      { id: "proficient", label: t("training.progression.markDomainProficient") },
    ];
    if (domainHasManualOverride()) {
      entries.push({ id: "auto", label: t("training.progression.markAuto") });
    }
    return entries;
  });

  // P3: When a node is selected and the right inspector opens, keep the tree left-anchored
  // without re-fitting. Only when the selected node would be occluded by the inspector (or out
  // of bounds), pan minimally via a warm GPU spring so the node stays visible with margin.
  // Closing the inspector does not snap or jump back.
  effect(() => {
    const selId = props.selectedNodeId;
    if (!selId) return;
    const lay = dagLayout();
    const pos = lay.nodes.find((n) => n.node.id === selId);
    if (!pos) return;
    const vp = canvasSize();
    const tr = untracked(transform);
    const domainRailW = isEn() ? DOMAIN_RAIL_W_EN : DOMAIN_RAIL_W_ZH;
    let visibleWidth = vp.width;
    if (narrowMode()) {
      visibleWidth = Math.max(0, vp.width - INSPECTOR_W);
    } else if (paneMeasured() && paneWidth() > domainRailW + INSPECTOR_W) {
      // Predict the post-shrink canvas width synchronously before Yoga's next onLayout fires.
      visibleWidth = Math.min(vp.width, paneWidth() - domainRailW - INSPECTOR_W);
    }
    const next = computeInspectorOcclusionPan({
      transform: tr,
      nodeX: pos.x,
      nodeY: pos.y,
      visibleWidth,
      visibleHeight: vp.height,
    });
    if (next.tx !== tr.tx || next.ty !== tr.ty) {
      triggerPanAnimation(next);
    }
  });

  const nextGapText = (node: SkillNodeState): string | null => {
    if (node.inferred || node.level === "proficient") return null;
    const gap = node.nextLevelGap;
    if (!gap) return null;
    const level = levelDisplayLabel(gap.targetLevel);
    if (gap.requiredItemsRemaining > 0) {
      return t("training.progression.nextGapRequired", { level, count: gap.requiredItemsRemaining });
    }
    return null;
  };

  const headerLevel = (node: SkillNodeState) => levelDisplayLabel(node.level);

  const nodeSourceText = (node: SkillNodeState): string | null => {
    if (node.inferred) {
      const src = node.inferredFromNodeId ? nodeById().get(node.inferredFromNodeId) : undefined;
      if (src) {
        return t("training.progression.sourceInferredFrom", {
          name: resolveLocalized(src.name) || src.id,
        });
      }
      return t("training.progression.inferredNote");
    }
    if (node.manualStatus !== "auto") {
      return t("training.progression.sourceManual");
    }
    if (node.solves > 0) {
      return node.solves === 1
        ? t("training.progression.sourceSolvedOne")
        : t("training.progression.sourceSolved", { count: node.solves });
    }
    return null;
  };

  const summary = () => props.progression?.treeSummary;
  const overallPct = () => {
    const s = summary();
    if (!s || s.totalNodes <= 0) return 0;
    return Math.min(100, Math.round((s.litNodes / s.totalNodes) * 100));
  };

  const jumpToNode = (nodeId: string) => {
    const target = nodeById().get(nodeId);
    if (!target) return;
    if (target.domain !== activeDomain()?.id) {
      props.onSelectDomain(target.domain);
    }
    props.onSelectNode(target.id);
  };

  const openExternal = (url: string | null | undefined) => {
    if (!url) return;
    const res = Preview.openExternalUrl(url);
    if (!res.ok && res.error) showErrorToast(res);
  };

  const toggleItemAc = (item: {
    platform?: string | null;
    problemKey?: string | null;
    problemId?: string | null;
    title: string;
    url?: string | null;
    rating?: number | null;
    solved: boolean;
  }) => {
    if (props.readOnly) return;
    props.onToggleSheetItemAc?.({
      platform: item.platform ?? null,
      problemKey: item.problemKey ?? null,
      problemId: item.problemId ?? null,
      title: item.title,
      url: item.url ?? null,
      solved: !item.solved,
    });
  };

  const dotGridTransform = () => {
    const tr = transform();
    const ox = ((tr.tx % DOT_GRID_STEP) + DOT_GRID_STEP) % DOT_GRID_STEP - DOT_GRID_STEP;
    const oy = ((tr.ty % DOT_GRID_STEP) + DOT_GRID_STEP) % DOT_GRID_STEP - DOT_GRID_STEP;
    return `translate(${ox}px, ${oy}px)`;
  };

  const sectionLabel = (text: string) => (
    <Text style={TYPE.caption} class="text-secondary-foreground">
      {text}
    </Text>
  );

  const inspectorBody = () => (
    <Scroll
      smoothWheel
      testID="skill-inspector-scroll"
      style={{ flex: 1, minHeight: 0 }}
      contentStyle={{ padding: SPACE[16], gap: SPACE[24], paddingBottom: SPACE[24] }}
    >
      <If when={selectedNode()}>
        {(sel) => (
          <View testID="skill-inspector-node-detail" style={{ gap: SPACE[24] }}>
            {/* 1. Header: name + ⋯ status menu; level & percentage; bar; gap hint */}
            <View style={{ gap: SPACE[6] }}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
                <TruncText
                  style={[TYPE.strong, { flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                  class="text-foreground"
                >
                  {resolveLocalized(sel().name) || sel().id}
                </TruncText>
                <If when={!props.readOnly}>
                  <DelayedSpinner active={Boolean(props.statusPending)} size={12} />
                  <AppMenu
                    entries={statusMenuEntries(sel())}
                    align="end"
                    minWidth={168}
                    onSelect={(id) => props.onSetNodeStatus(sel().id, id as SkillManualStatus)}
                    trigger={
                      <IconBtn
                        testID="skill-status-menu"
                        icon="ellipsis"
                        size="sm"
                        tooltip={tip(t("training.progression.manualLabel"))}
                      />
                    }
                  />
                </If>
                <IconBtn
                  testID="skill-inspector-close"
                  icon="x"
                  size="sm"
                  tooltip={tip(t("training.progression.backToOverview"), "Escape")}
                  onPress={() => props.onSelectNode(null)}
                />
              </View>

              <View style={{ flexDirection: "row", alignItems: "baseline", gap: SPACE[8], marginTop: SPACE[4] }}>
                <Text testID="skill-inspector-level" style={TYPE.body} class="text-foreground">
                  {headerLevel(sel())}
                </Text>
                <If when={!sel().inferred && sel().level !== "proficient"}>
                  <Text
                    testID="skill-inspector-proficiency"
                    style={[TYPE.caption, { fontVariant: ["tabular-nums"] }]}
                    class="text-secondary-foreground"
                  >
                    {`${sel().proficiency}%`}
                  </Text>
                </If>
              </View>
              <View class="bg-muted" style={{ height: 4, borderRadius: RADIUS.full, overflow: "hidden" }}>
                <View
                  style={{
                    width: `${sel().level === "proficient" ? 100 : Math.min(100, sel().proficiency)}%`,
                    height: "100%",
                    borderRadius: RADIUS.full,
                    backgroundColor: proficiencyBarColor(sel()),
                  }}
                />
              </View>
              <If when={nodeSourceText(sel())}>
                {(srcText) => (
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                    <Text
                      testID={
                        sel().inferred
                          ? "skill-inspector-inferred"
                          : sel().manualStatus !== "auto"
                            ? "skill-manual-note"
                            : "skill-inspector-source"
                      }
                      style={[TYPE.caption, { fontVariant: ["tabular-nums"] }]}
                      class="text-secondary-foreground"
                    >
                      {srcText()}
                    </Text>
                    <If when={sel().manualStatus !== "auto" && !props.readOnly}>
                      <View
                        testID="skill-manual-undo"
                        onPress={() => props.onSetNodeStatus(sel().id, "auto")}
                        class={`hover:bg-muted ${FOCUS_RING}`}
                        style={{ paddingLeft: SPACE[4], paddingRight: SPACE[4], borderRadius: RADIUS.xs, ...colorTransition() }}
                      >
                        <Text style={TYPE.caption} class="text-ring">
                          {t("training.progression.manualUndo")}
                        </Text>
                      </View>
                    </If>
                  </View>
                )}
              </If>
              <If when={nextGapText(sel())}>
                {(gapHint) => (
                  <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"] }]} class="text-secondary-foreground">
                    {gapHint()}
                  </Text>
                )}
              </If>
            </View>

            <If when={linkedWikiDocs().length > 0}>
              <View
                testID="skill-inspector-links"
                style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", columnGap: SPACE[16], rowGap: SPACE[6] }}
              >
                <Each of={linkedWikiDocs()} key={(d) => d.docUid}>
                  {(doc) => {
                    const linkEntry = () => {
                      const sid = selectedNode()?.id;
                      return doc().skillLinks?.find((l) => l.skillNodeId === sid);
                    };
                    return (
                      <View
                        testID={`skill-header-wiki-${doc().docUid}`}
                        onPress={() => {
                          const hint = linkEntry()?.anchorHint ?? undefined;
                          props.onOpenWiki?.({ docUid: doc().docUid, anchor: hint });
                        }}
                        class={`group ${FOCUS_RING}`}
                        style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6], height: CONTROL.sm, maxWidth: "100%" }}
                      >
                        <Icon name="bookOpen" size="sm" tone="secondary-foreground" />
                        <Text
                          style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
                          class="text-secondary-foreground group-hover:text-foreground"
                        >
                          {doc().title}
                        </Text>
                      </View>
                    );
                  }}
                </Each>
              </View>
            </If>

            {/* 2. Sheet problems (main body) */}
            <Each of={selectedBoundSections()} key={(b) => `${b.ref.sheetId}:${b.ref.sectionId}`}>
              {(bound) => {
                const bRef = () => bound().ref;
                const items = () => bound().section?.items ?? [];
                return (
                  <View testID="skill-inspector-bound-sheets" style={{ gap: SPACE[8] }}>
                    <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
                      {sectionLabel(
                        selectedBoundSections().length > 1
                          ? resolveLocalized(bRef().sectionName) || bRef().sectionId
                          : t("training.progression.boundSheetTitle"),
                      )}
                      <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"] }]} class="text-muted-foreground">
                        {`${bRef().solvedItems} / ${bRef().totalItems}`}
                      </Text>
                    </View>
                    <View>
                      <Each of={items()} key={(it) => sheetItemKey(it)}>
                        {(item) => (
                          <ProblemRow
                            testID={`skill-bound-item-${sheetItemKey(item())}`}
                            dense
                            item={item()}
                            readOnly={props.readOnly || !props.onToggleSheetItemAc}
                            inPractice={(() => {
                              const ck = practiceCanonicalKey(item().platform, item().problemKey, item().problemId);
                              return Boolean(ck && props.inPracticeKeys?.has(ck));
                            })()}
                            onToggleAc={() => toggleItemAc(item())}
                            onOpenExternal={openExternal}
                            onOpenLibrary={props.onOpenProblemEditorial}
                            onAddToPractice={props.onAddSheetItemToPractice ? () => props.onAddSheetItemToPractice?.(item()) : undefined}
                          />
                        )}
                      </Each>
                    </View>
                    <If when={props.onOpenSheetSection}>
                      <View style={{ alignItems: "flex-start" }}>
                        <Btn
                          testID={`skill-open-sheet-section-${bRef().sectionId}`}
                          label={t("training.progression.openSheetSection")}
                          icon="arrowRight"
                          size="sm"
                          variant="ghost"
                          onPress={() => props.onOpenSheetSection?.(bRef().sheetId, bRef().sectionId)}
                        />
                      </View>
                    </If>
                  </View>
                );
              }}
            </Each>

            {/* 3. Prerequisites */}
            <If when={sel().prereqs.length > 0}>
              <View style={{ gap: SPACE[8] }}>
                {sectionLabel(t("training.progression.prereqsTitle"))}
                <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
                  <Each of={sel().prereqs} key={(id) => id}>
                    {(pid) => {
                      const pNode = () => nodeById().get(pid());
                      return (
                        <Chip
                          testID={`skill-prereq-pill-${pid()}`}
                          label={pNode() ? resolveLocalized(pNode()!.name) || pid() : pid()}
                          onPress={() => jumpToNode(pid())}
                        />
                      );
                    }}
                  </Each>
                </View>
              </View>
            </If>

            {/* Verified snippets backing this skill (links into the snippet library) */}
            <If when={sel().verifiedSnippets.length > 0}>
              <View style={{ gap: SPACE[8] }}>
                {sectionLabel(t("training.progression.snippetsTitle"))}
                <View>
                  <Each of={sel().verifiedSnippets} key={(sn) => sn.slug}>
                    {(snip) => (
                      <View
                        testID={`skill-snippet-card-${snip().slug}`}
                        onPress={() => props.onOpenSnippet?.(snip().slug)}
                        class={`hover:bg-muted ${FOCUS_RING}`}
                        style={{
                          height: CONTROL.lg,
                          paddingLeft: SPACE[4],
                          paddingRight: SPACE[4],
                          borderRadius: RADIUS.sm,
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[8],
                          ...colorTransition(),
                        }}
                      >
                        <Icon name="code" size="sm" tone="primary" />
                        <TruncText
                          style={[TYPE.caption, { flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                          class="text-foreground"
                        >
                          {snip().title || snip().slug}
                        </TruncText>
                      </View>
                    )}
                  </Each>
                </View>
              </View>
            </If>

            {/* Wiki pages backing this skill (open in Info -> Wiki, at the linked section) */}
            <If when={linkedWikiDocs().length > 0 || hasWikiPacks()}>
              <View style={{ gap: SPACE[8] }}>
                <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
                  {sectionLabel(t("training.progression.wikiTitle"))}
                  <If when={hasWikiPacks()}>
                    <View
                      testID="skill-wiki-link-trigger"
                      onPress={() => {
                        const next = !wikiLinkPickerOpen();
                        wikiLinkPickerOpen.set(next);
                        if (!next) wikiLinkQuery.set("");
                      }}
                      class={`hover:bg-muted ${FOCUS_RING}`}
                      style={{
                        height: CONTROL.sm,
                        paddingHorizontal: SPACE[6],
                        borderRadius: RADIUS.xs,
                        flexDirection: "row",
                        alignItems: "center",
                        gap: SPACE[4],
                        ...colorTransition(),
                      }}
                    >
                      <Icon name="plus" size="sm" tone="muted-foreground" />
                      <Text
                        style={[TYPE.micro, { numberOfLines: 1, textOverflow: "ellipsis" }]}
                        class="text-muted-foreground"
                      >
                        {t("training.progression.linkWiki")}
                      </Text>
                    </View>
                  </If>
                </View>

                <If when={wikiLinkPickerOpen()}>
                  <View
                    testID="skill-wiki-link-picker"
                    class="bg-card border-border"
                    style={{
                      padding: SPACE[8],
                      borderWidth: 1,
                      borderRadius: RADIUS.sm,
                      gap: SPACE[6],
                    }}
                  >
                    <Input
                      testID="skill-wiki-link-input"
                      value={wikiLinkQuery()}
                      onChange={(e) => wikiLinkQuery.set(e.value)}
                      placeholder={t("training.progression.linkWikiPlaceholder")}
                      class="bg-card border border-border text-foreground placeholder:text-muted-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
                      style={{ height: CONTROL.sm, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], fontSize: TYPE.caption.fontSize }}
                    />
                    <If when={wikiLinkQuery().trim().length > 0}>
                      <If
                        when={wikiCandidates().length > 0}
                        else={
                          <Text style={TYPE.micro} class="text-muted-foreground">
                            {t("training.progression.linkWikiEmpty")}
                          </Text>
                        }
                      >
                        <View style={{ gap: SPACE[2] }}>
                          <Each of={wikiCandidates()} key={(h) => h.docUid}>
                            {(hit) => (
                              <View
                                testID={`skill-wiki-candidate-${hit().docUid}`}
                                onPress={() => handleLinkWikiDoc(hit().docUid)}
                                class={`hover:bg-muted ${FOCUS_RING}`}
                                style={{
                                  paddingVertical: SPACE[4],
                                  paddingHorizontal: SPACE[6],
                                  borderRadius: RADIUS.xs,
                                  gap: SPACE[2],
                                  ...colorTransition(),
                                }}
                              >
                                <TruncText
                                  style={[TYPE.caption, { numberOfLines: 1, textOverflow: "ellipsis" }]}
                                  class="text-foreground"
                                >
                                  {hit().title || hit().relPath}
                                </TruncText>
                                <TruncText
                                  style={[TYPE.micro, { numberOfLines: 1, textOverflow: "ellipsis" }]}
                                  class="text-muted-foreground"
                                >
                                  {hit().relPath}
                                </TruncText>
                              </View>
                            )}
                          </Each>
                        </View>
                      </If>
                    </If>
                  </View>
                </If>

                <If when={linkedWikiDocs().length > 0}>
                  <View>
                    <Each of={linkedWikiDocs()} key={(d) => d.docUid}>
                      {(doc) => {
                        const linkEntry = () => {
                          const sid = selectedNode()?.id;
                          return doc().skillLinks?.find((l) => l.skillNodeId === sid);
                        };
                        const isUserLink = () => linkEntry()?.origin === "user";
                        return (
                          <View
                            style={{
                              height: CONTROL.lg,
                              flexDirection: "row",
                              alignItems: "center",
                              gap: SPACE[4],
                            }}
                          >
                            <View
                              testID={`skill-wiki-card-${doc().docUid}`}
                              onPress={() => {
                                const hint = linkEntry()?.anchorHint ?? undefined;
                                props.onOpenWiki?.({ docUid: doc().docUid, anchor: hint });
                              }}
                              class={`hover:bg-muted ${FOCUS_RING}`}
                              style={{
                                flex: 1,
                                minWidth: 0,
                                height: CONTROL.lg,
                                paddingLeft: SPACE[4],
                                paddingRight: SPACE[4],
                                borderRadius: RADIUS.sm,
                                flexDirection: "row",
                                alignItems: "center",
                                gap: SPACE[8],
                                ...colorTransition(),
                              }}
                            >
                              <Icon name="bookOpen" size="sm" tone="primary" />
                              <TruncText
                                style={[TYPE.caption, { flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                                class="text-foreground"
                              >
                                {doc().title}
                              </TruncText>
                            </View>
                            <If when={isUserLink()}>
                              <IconBtn
                                testID={`skill-wiki-unlink-${doc().docUid}`}
                                icon="x"
                                size="sm"
                                tooltip={t("training.progression.unlinkWiki")}
                                onPress={() => handleUnlinkWikiDoc(doc().docUid)}
                              />
                            </If>
                          </View>
                        );
                      }}
                    </Each>
                  </View>
                </If>
              </View>
            </If>

            {/* 4. Recent solves (≤ 3) */}
            <If when={sel().recentProblems.length > 0}>
              <View style={{ gap: SPACE[8] }}>
                {sectionLabel(t("training.progression.recentProblemsTitle"))}
                <View>
                  <Each of={sel().recentProblems.slice(0, MAX_RECENT_SHOWN)} key={(p) => `${p.platform}:${p.problemKey}`}>
                    {(prob) => (
                      <View
                        testID={`skill-recent-problem-${prob().problemKey}`}
                        onPress={prob().url ? () => openExternal(prob().url) : undefined}
                        class={`hover:bg-muted ${FOCUS_RING}`}
                        style={{
                          height: CONTROL.lg,
                          paddingLeft: SPACE[4],
                          paddingRight: SPACE[4],
                          borderRadius: RADIUS.sm,
                          flexDirection: "row",
                          alignItems: "center",
                          gap: SPACE[8],
                          ...colorTransition(),
                        }}
                      >
                        <TruncText
                          style={[TYPE.caption, { flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                          class="text-foreground"
                        >
                          {prob().title || prob().problemKey}
                        </TruncText>
                        <If when={prob().rating != null || prob().difficultyLabel}>
                          <RatingBadge
                            tone="oj"
                            rating={prob().rating}
                            platform={prob().platform}
                            label={prob().difficultyLabel}
                            labelEn={prob().difficultyLabelEn}
                            color={prob().difficultyColor}
                          />
                        </If>
                      </View>
                    )}
                  </Each>
                </View>
                <View style={{ alignItems: "flex-start" }}>
                  <Btn
                    testID="skill-view-submissions-btn"
                    label={t("training.progression.viewSubmissions")}
                    icon="arrowRight"
                    size="sm"
                    variant="ghost"
                    onPress={() => props.onDrilldownNode(sel())}
                  />
                </View>
              </View>
            </If>
          </View>
        )}
      </If>
    </Scroll>
  );

  return (
    <If
      when={props.progression !== undefined}
      else={<PageLoading active />}
    >
      <View
        testID="training-skill-tree-pane"
        focusable
        onKeyDown={(e) => {
          if (e.key === "Escape" && props.selectedNodeId) {
            props.onSelectNode(null);
          }
        }}
        onLayout={(e) => {
          if (e.bounds.size.width > 0) {
            if (Math.abs(e.bounds.size.width - paneWidth()) > 1) {
              paneWidth.set(e.bounds.size.width);
            }
            if (!paneMeasured()) paneMeasured.set(true);
          }
        }}
        class="bg-card"
        style={{
          flex: 1,
          minHeight: 0,
          flexDirection: "row",
          position: "relative",
          overflow: "hidden",
        }}
      >
          {/* Left Domain Rail (B10: wider in English so Dynamic Programming / Computational Geometry do not clip) */}
          <View
            testID="skill-domain-rail"
            class="bg-card border-r border-border"
            style={{
              width: isEn() ? DOMAIN_RAIL_W_EN : DOMAIN_RAIL_W_ZH,
              flexShrink: 0,
              minHeight: 0,
              flexDirection: "column",
            }}
          >
            {/* Overall progress (Phase 8E A-5: unified "点亮 x / N" + progress bar only) */}
            <View testID="skill-overall-header" style={{ padding: SPACE[8], gap: SPACE[6] }}>
              <View style={{ flexDirection: "row", alignItems: "baseline", justifyContent: "space-between", gap: SPACE[4] }}>
                <TruncText
                  style={[TYPE.caption, { flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                  class="text-muted-foreground"
                >
                  {t("training.progression.overallProgress")}
                </TruncText>
                <Text
                  style={[TYPE.caption, { fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], flexShrink: 0 }]}
                  class="text-foreground"
                >
                  {`${summary()?.litNodes ?? 0} / ${summary()?.totalNodes ?? 0}`}
                </Text>
              </View>
              <View class="bg-muted" style={{ height: 4, borderRadius: RADIUS.full, overflow: "hidden" }}>
                <View class="bg-primary" style={{ width: `${overallPct()}%`, height: "100%", borderRadius: RADIUS.full }} />
              </View>
            </View>

            {/* Domains + P3: Domain recommended problems below domain list */}
            <Scroll
              smoothWheel
              style={{ flex: 1, minHeight: 0 }}
              contentStyle={{ padding: SPACE[8], gap: SPACE[4], paddingBottom: SPACE[16] }}
            >
              <Each of={domains()} key={(d) => d.id}>
                {(dom) => {
                  const active = () => dom().id === activeDomain()?.id;
                  return (
                    <View
                      testID={`skill-domain-item-${dom().id}`}
                      onPress={() => {
                        props.onSelectDomain(dom().id);
                        props.onSelectNode(null);
                      }}
                      class={active() ? `bg-accent ${FOCUS_RING}` : `hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                      style={{
                        height: CONTROL.lg,
                        paddingLeft: SPACE[8],
                        paddingRight: SPACE[8],
                        borderRadius: RADIUS.sm,
                        flexDirection: "row",
                        alignItems: "center",
                        justifyContent: "space-between",
                        gap: SPACE[4],
                        ...colorTransition(),
                      }}
                    >
                      <TruncText
                        label={resolveLocalized(dom().name) || dom().id}
                        style={[TYPE.body, { flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                        class={active() ? "text-foreground" : "text-secondary-foreground"}
                      >
                        {resolveLocalized(dom().name) || dom().id}
                      </TruncText>
                      <Text
                        style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]}
                        class="text-muted-foreground"
                      >
                        {`${dom().litNodes}/${dom().totalNodes}`}
                      </Text>
                    </View>
                  );
                }}
              </Each>

              {/* P3: Recommended problems for active domain (always visible in left rail, max 3 problem titles) */}
              <View
                testID="skill-domain-recommendations"
                style={{ marginTop: SPACE[12], gap: SPACE[4] }}
              >
                <View
                  style={{
                    flexDirection: "row",
                    alignItems: "center",
                    justifyContent: "space-between",
                    paddingLeft: SPACE[8],
                    paddingRight: SPACE[4],
                    gap: SPACE[4],
                  }}
                >
                  <Text
                    style={[TYPE.caption, { flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]}
                    class="text-secondary-foreground"
                  >
                    {t("training.progression.recommendedTitle")}
                  </Text>
                  <If when={!props.readOnly && props.onSetDomainStatus && activeDomain()}>
                    <DelayedSpinner active={Boolean(props.statusPending)} size={12} />
                    <AppMenu
                      entries={domainMenuEntries()}
                      align="end"
                      minWidth={176}
                      onSelect={(id) => {
                        const dom = activeDomain();
                        if (dom) props.onSetDomainStatus?.(dom.id, id as SkillManualStatus);
                      }}
                      trigger={
                        <IconBtn
                          testID="skill-domain-status-menu"
                          icon="ellipsis"
                          size="sm"
                          tooltip={tip(t("training.progression.manualLabel"))}
                        />
                      }
                    />
                  </If>
                </View>

                <If
                  when={domainRecommendations().length > 0}
                  else={
                    <Text
                      style={[TYPE.caption, { paddingLeft: SPACE[8], paddingRight: SPACE[8] }]}
                      class="text-muted-foreground"
                    >
                      {hasSheets()
                        ? t("training.progression.recommendedEmpty")
                        : t("training.progression.recommendedNoSheetsHint")}
                    </Text>
                  }
                >
                  <View style={{ gap: SPACE[2] }}>
                    <Each
                      of={domainRecommendations().slice(0, 3)}
                      key={(r) => `${r.sheetId}:${r.sectionId}:${sheetItemKey(r)}`}
                    >
                      {(rec) => (
                        <View
                          testID={`skill-rec-problem-${rec().problemKey ?? rec().problemId ?? rec().title}`}
                          class="group hover:bg-muted"
                          style={{
                            height: CONTROL.md,
                            borderRadius: RADIUS.sm,
                            paddingLeft: SPACE[8],
                            paddingRight: SPACE[4],
                            flexDirection: "row",
                            alignItems: "center",
                            gap: SPACE[4],
                            ...colorTransition(),
                          }}
                        >
                          <View
                            onPress={() =>
                              void openProblemInPractice({
                                platform: rec().platform ?? undefined,
                                problemId: rec().problemKey ?? undefined,
                                slug: rec().problemId ?? undefined,
                                title: rec().title,
                                url: rec().url ?? undefined,
                              })
                            }
                            class={FOCUS_RING}
                            style={{ flex: 1, minWidth: 0, height: CONTROL.md, justifyContent: "center", borderRadius: RADIUS.xs }}
                          >
                            <TruncText
                              style={[TYPE.caption, { numberOfLines: 1, textOverflow: "ellipsis" }]}
                              class="text-foreground"
                            >
                              {rec().title}
                            </TruncText>
                          </View>
                          <If when={Boolean(rec().url)}>
                            <View class="opacity-0 group-hover:opacity-100" style={{ flexShrink: 0 }}>
                              <IconBtn
                                testID={`skill-rec-open-oj-${rec().problemKey ?? rec().problemId ?? rec().title}`}
                                icon="externalLink"
                                size="sm"
                                tone="muted-foreground"
                                tooltip={tip(t("bench.openPage"))}
                                onPress={() => openExternal(rec().url)}
                              />
                            </View>
                          </If>
                        </View>
                      )}
                    </Each>
                  </View>
                </If>
              </View>
            </Scroll>
          </View>

          {/* Center Dot-grid Blueprint DAG Canvas (ultra-light neutral ground #F8F8FA / #0D0D10, D-11) */}
          <View
            testID="skill-dag-canvas"
            style={{
              flex: 1,
              minWidth: 0,
              minHeight: 0,
              position: "relative",
              overflow: "hidden",
              backgroundColor: colorScheme() === "dark" ? "#0D0D10" : "#F8F8FA",
              cursor: dragging() ? "grabbing" : "grab",
            }}
            onLayout={(e) => {
              const w = e.bounds.size.width;
              const h = e.bounds.size.height;
              if (w > 0 && h > 0) {
                if (Math.abs(w - canvasSize().width) > 1 || Math.abs(h - canvasSize().height) > 1) {
                  canvasSize.set({ width: w, height: h });
                }
                if (!canvasMeasured()) canvasMeasured.set(true);
              }
            }}
            onPressDown={(e) => {
              clearPanAnimation();
              pointerDown = true;
              const cur = transform();
              dragOrigin = { x: e.position.x, y: e.position.y, tx: cur.tx, ty: cur.ty };
            }}
            onMouseMove={(e) => {
              if (!pointerDown) return;
              const dx = e.position.x - dragOrigin.x;
              const dy = e.position.y - dragOrigin.y;
              if (!dragging() && Math.hypot(dx, dy) > 3) {
                dragging.set(true);
              }
              if (dragging()) {
                const cur = transform();
                transform.set({ scale: cur.scale, tx: dragOrigin.tx + dx, ty: dragOrigin.ty + dy });
              }
            }}
            onMouseUp={() => {
              pointerDown = false;
              if (dragging()) dragging.set(false);
            }}
            onPressUp={() => {
              pointerDown = false;
              if (dragging()) dragging.set(false);
            }}
            onMouseLeave={() => {
              pointerDown = false;
              if (dragging()) dragging.set(false);
            }}
            onWheel={(e) => {
              clearPanAnimation();
              const cur = transform();
              const dy = e.delta.y;
              const factor = e.modifiers.control || e.modifiers.platform
                ? dy < 0 ? 1.12 : 1 / 1.12
                : dy < 0 ? 1.09 : 1 / 1.09;
              transform.set(zoomAtPoint(cur, cur.scale * factor, e.position.x, e.position.y));
            }}
            onPinch={(e) => {
              clearPanAnimation();
              const cur = transform();
              const factor = Math.max(0.5, 1 + e.delta);
              transform.set(zoomAtPoint(cur, cur.scale * factor, e.position.x, e.position.y));
            }}
          >
            {/* Static overscanned dot-grid translated via GPU transform */}
            <Canvas
              style={{
                position: "absolute",
                left: 0,
                top: 0,
                width: canvasSize().width + DOT_GRID_STEP * 2,
                height: canvasSize().height + DOT_GRID_STEP * 2,
                transform: dotGridTransform(),
                ...(panAnimating() && spatialEnabled()
                  ? {
                      transitionProperty: "transform",
                      transitionTimingFunction: springCss(SPRING.smooth),
                    }
                  : {}),
                pointerEvents: "none",
              }}
              draw={(cx, size) => {
                const pal = skillTreePalette(colorScheme() === "dark");
                cx.clearRect(0, 0, size.width, size.height);
                cx.fillStyle = pal.dotGrid;
                for (let x = 0; x < size.width; x += DOT_GRID_STEP) {
                  for (let y = 0; y < size.height; y += DOT_GRID_STEP) {
                    cx.fillRect(x, y, 1.25, 1.25);
                  }
                }
              }}
            />

            {/* GPU-transformed Blueprint world layer (edges Canvas + positioned node cards) */}
            <View
              testID="skill-dag-world"
              style={{
                position: "absolute",
                left: 0,
                top: 0,
                width: dagLayout().width,
                height: dagLayout().height,
                transformOrigin: "top left",
                transform: `translate(${transform().tx}px, ${transform().ty}px) scale(${transform().scale})`,
                ...(panAnimating() && spatialEnabled()
                  ? {
                      transitionProperty: "transform",
                      transitionTimingFunction: springCss(SPRING.smooth),
                    }
                  : {}),
              }}
            >
              {/* Edges: Béziers between layers, straight runs through reserved lanes */}
              <Canvas
                style={{
                  position: "absolute",
                  left: 0,
                  top: 0,
                  width: dagLayout().width,
                  height: dagLayout().height,
                  pointerEvents: "none",
                }}
                draw={(cx, size) => {
                  const pal = skillTreePalette(colorScheme() === "dark");
                  const lay = dagLayout();
                  const hov = hoveredNodeId();
                  const activeEdges = chain().activeEdgeKeys;
                  const litEdge = token("secondary-foreground");

                  cx.clearRect(0, 0, size.width, size.height);
                  cx.lineCap = "round";

                  for (const edge of lay.edges) {
                    const isActive = !hov || activeEdges.has(edge.key);
                    const pts = edge.points;
                    cx.beginPath();
                    cx.moveTo(pts[0].x, pts[0].y);
                    for (let i = 0; i + 1 < pts.length; i += 1) {
                      const a = pts[i];
                      const b = pts[i + 1];
                      if (i % 2 === 1) {
                        // Straight run through a reserved lane of an intermediate layer.
                        cx.lineTo(b.x, b.y);
                      } else {
                        const dx = Math.max(24, (b.x - a.x) * 0.5);
                        cx.bezierCurveTo(a.x + dx, a.y, b.x - dx, b.y, b.x, b.y);
                      }
                    }

                    cx.globalAlpha = isActive ? 1 : 0.14;
                    if (edge.kind === "lit") {
                      cx.strokeStyle = litEdge;
                      cx.lineWidth = 1.5;
                      cx.setLineDash([]);
                    } else if (edge.kind === "recommended") {
                      cx.strokeStyle = pal.recommendedEdge;
                      cx.lineWidth = 1.5;
                      cx.setLineDash([]);
                    } else {
                      cx.strokeStyle = pal.mutedEdge;
                      cx.lineWidth = 1.35;
                      cx.setLineDash([]);
                    }
                    cx.stroke();
                  }
                  cx.setLineDash([]);
                  cx.globalAlpha = 1;
                }}
              />

              {/* Positioned skill node cards */}
              <Each of={dagLayout().nodes} key={(item) => item.node.id}>
                {(item) => {
                  const isDimmed = () => {
                    const hov = hoveredNodeId();
                    return hov !== null && !chain().activeNodeIds.has(item().node.id);
                  };
                  return (
                    <SkillNodeCard
                      node={item().node}
                      x={item().x}
                      y={item().y}
                      selected={props.selectedNodeId === item().node.id}
                      dimmed={isDimmed()}
                      onSelect={() => props.onSelectNode(item().node.id)}
                      onHoverChange={(h) => {
                        if (h) hoveredNodeId.set(item().node.id);
                        else if (hoveredNodeId() === item().node.id) hoveredNodeId.set(null);
                      }}
                    />
                  );
                }}
              </Each>
            </View>

            {/* Bottom-right floating frosted zoom HUD */}
            <View
              testID="skill-zoom-hud-wrap"
              style={{
                position: "absolute",
                right: narrowMode() && Boolean(selectedNode()) ? INSPECTOR_W + SPACE[16] : SPACE[16],
                bottom: SPACE[16],
                alignItems: "flex-end",
                pointerEvents: "box-none",
              }}
            >
              <View
                testID="skill-zoom-hud"
                class="bg-popover border border-border"
                style={{
                  height: CONTROL.lg,
                  borderRadius: RADIUS.full,
                  paddingLeft: SPACE[4],
                  paddingRight: SPACE[4],
                  flexDirection: "row",
                  alignItems: "center",
                  gap: SPACE[2],
                  backdropFilter: "blur(12px)",
                  boxShadow: popoverShadow(),
                }}
              >
                <IconBtn
                  testID="skill-zoom-out"
                  icon="minus"
                  size="sm"
                  style={{ borderRadius: RADIUS.full }}
                  tooltip={tip(t("training.progression.zoomOut"))}
                  onPress={() => stepZoom(1 / 1.18)}
                />
                <Text
                  testID="skill-zoom-pct"
                  style={[
                    TYPE.caption,
                    { minWidth: 42, textAlign: "center", fontVariant: ["tabular-nums"] },
                  ]}
                  class="text-secondary-foreground"
                >
                  {`${Math.round(transform().scale * 100)}%`}
                </Text>
                <IconBtn
                  testID="skill-zoom-in"
                  icon="plus"
                  size="sm"
                  style={{ borderRadius: RADIUS.full }}
                  tooltip={tip(t("training.progression.zoomIn"))}
                  onPress={() => stepZoom(1.18)}
                />
                <View style={{ width: 1, height: 14 }} class="bg-border" />
                <Btn
                  testID="skill-zoom-fit"
                  label={t("training.progression.fitCanvas")}
                  size="sm"
                  variant="ghost"
                  style={{ borderRadius: RADIUS.full }}
                  onPress={() => fitCanvas()}
                />
              </View>
            </View>
          </View>
          {/* Right 296px inspector: shown only when a node is selected (overlay drawer when narrow, S3) */}
          <If
            when={!narrowMode()}
            else={
              <>
                <If when={selectedNode()}>
                  <View
                    testID="skill-inspector-backdrop"
                    onPress={() => props.onSelectNode(null)}
                    style={{ position: "absolute", left: 0, top: 0, right: 0, bottom: 0 }}
                  />
                </If>
                <View
                  testID="skill-inspector-drawer"
                  class="bg-card border-l border-border"
                  style={{
                    position: "absolute",
                    top: 0,
                    right: 0,
                    bottom: 0,
                    width: INSPECTOR_W,
                    display: drawerDisplayed() ? "flex" : "none",
                    flexDirection: "column",
                    boxShadow: popoverShadow(),
                    opacity: drawerShown() ? 1 : 0,
                    transform: panelTransform(drawerShown(), INSPECTOR_W),
                    pointerEvents: drawerOpen() ? "auto" : "none",
                    ...panelTransition(),
                  }}
                >
                  {inspectorBody()}
                </View>
              </>
            }
          >
            <If when={selectedNode()}>
              <View
                testID="skill-inspector"
                class="bg-card border-l border-border"
                style={{ width: INSPECTOR_W, flexShrink: 0, minHeight: 0, flexDirection: "column" }}
              >
                {inspectorBody()}
              </View>
            </If>
          </If>
      </View>
    </If>
  );
}
