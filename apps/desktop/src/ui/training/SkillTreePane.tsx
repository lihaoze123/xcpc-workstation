//「成长 → 技能树」three-pane Blueprint DAG (Phase 8B/8C, collapsed by 8D):
// - Left 188px domain rail: overall progress + domains (name, lit/total, 3px bar)
// - Center dot-grid DAG canvas: Core-derived layers, barycenter-ordered rows, routed long edges,
//   GPU transform pan/zoom, hover lineage highlight, cards = name + 3px proficiency bar
// - Right 296px inspector: domain recommendations (≤ 3 problems) when nothing is selected,
//   otherwise node header, sheet problems, prerequisites and recent solves. Narrow windows turn it
//   into an overlay drawer. Esc returns to the domain overview.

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
import { Preview } from "xcpc-workstation/native";
import { Icon } from "../Icon";
import { resolveLocalized, t } from "../i18n";
import { Btn, Chip, FOCUS_RING, IconBtn, RatingBadge, tip, TruncText } from "../kit";
import { PageLoading } from "../layout";
import { AppMenu, type MenuEntry } from "../Menu";
import { cardShadow, popoverShadow, skillTreePalette, token } from "../theme";
import { showToast } from "../Toast";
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
import type { WikiDocToc, WikiSearchHit } from "../info/types";
import { pluginsRevision } from "../store";
import {
  clampDagScale,
  computeChainHighlight,
  DAG_FIT_MIN_SCALE,
  DAG_NODE_H,
  DAG_NODE_W,
  findInferredSourceNode,
  layoutDomainDag,
  resolveBoundSections,
  sheetItemKey,
  zoomAtPoint,
  type DagTransform,
  type DomainDagLayout,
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
/** B31: bottom-left recommendation card and bottom-right zoom HUD avoidance bounds. */
const REC_CARD_MAX_W = 280;
const REC_CARD_MIN_W = 180;
const ZOOM_HUD_EST_W = 196;

/**
 * Computes a fit-to-viewport transform that keeps DAG nodes clear of the bottom-left
 * recommendation card (when visible) and the bottom-right zoom HUD (B31).
 */
function computeSafeFitTransform(
  lay: DomainDagLayout,
  vp: { width: number; height: number },
  recObstacle: { width: number; height: number; bottom: number } | null,
): DagTransform {
  if (lay.width <= 0 || lay.height <= 0 || vp.width <= 0 || vp.height <= 0) {
    return { scale: 1, tx: 0, ty: 0 };
  }
  const hudBottomReserve = SPACE[16] + CONTROL.lg + SPACE[12];
  const recBottomReserve = recObstacle ? recObstacle.bottom + recObstacle.height + SPACE[12] : 0;
  const safeBottom = Math.max(hudBottomReserve, recBottomReserve);
  const usableW = Math.max(120, vp.width - SPACE[32]);
  const usableH = Math.max(120, vp.height - SPACE[16] - safeBottom);

  const rawScale = Math.min(usableW / lay.width, usableH / lay.height, 1.05);
  const scale = clampDagScale(Math.max(DAG_FIT_MIN_SCALE, rawScale));
  const scaledW = lay.width * scale;
  const scaledH = lay.height * scale;

  let tx = scaledW <= usableW ? Math.round(SPACE[16] + (usableW - scaledW) / 2) : SPACE[16];
  const ty = scaledH <= usableH ? Math.round(SPACE[16] + (usableH - scaledH) / 2) : SPACE[16];

  // If min-scale keeps the graph taller than the band above the recommendation card,
  // shift right when any node intersects the bottom-left card and horizontal room permits.
  if (recObstacle && scaledH > usableH && lay.nodes.length > 0) {
    const obsRight = SPACE[16] + recObstacle.width + SPACE[12];
    const obsTop = vp.height - recObstacle.bottom - recObstacle.height - SPACE[12];
    const hitsObstacle = lay.nodes.some((n) => {
      const nx = tx + n.x * scale;
      const ny = ty + n.y * scale;
      const nw = DAG_NODE_W * scale;
      const nh = DAG_NODE_H * scale;
      return nx < obsRight && nx + nw > SPACE[16] && ny + nh > obsTop;
    });
    if (hitsObstacle) {
      const rightSpace = vp.width - SPACE[16] - obsRight;
      if (rightSpace >= scaledW) {
        tx = Math.round(obsRight + (rightSpace - scaledW) / 2);
      } else if (obsRight < vp.width - DAG_NODE_W * scale - SPACE[16]) {
        tx = Math.round(obsRight);
      }
    }
  }

  return { scale, tx, ty };
}

function levelDisplayLabel(level: MasteryLevel): string {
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
  }
}

/** Bar color by unified tier only (Phase 8E A-8: canvas does not distinguish proven/inferred/manual). */
function proficiencyBarColor(node: SkillNodeState): string {
  const pal = skillTreePalette();
  if (node.level === "proficient") return pal.tealDeep;
  if (node.level === "familiar") return token("primary");
  return pal.tealLight;
}

/** S3: node states expressed via solid surfaces & 4px tier progress bar (no dashed borders). */
function nodeCardSurfaceStyle(node: SkillNodeState, selected: boolean): ViewStyle {
  const pal = skillTreePalette();
  const teal = token("primary");

  let borderWidth = 1;
  let borderColor = token("border");
  let backgroundColor = token("card");
  let boxShadow = cardShadow();

  if (node.level === "proficient") {
    borderWidth = 1.5;
    borderColor = pal.tealDeep;
    boxShadow = `inset 0 0 0 1px ${pal.tealInner}, ${cardShadow()}`;
  } else if (node.level === "familiar") {
    borderWidth = 1.25;
    borderColor = teal;
  } else if (node.level === "novice") {
    borderColor = pal.tealLight;
  } else if (node.level === "learning") {
    borderWidth = 1.25;
    borderColor = token("chart-4");
  } else if (node.recommended_next) {
    // S3: solid brand border (replaces dashed border).
    borderWidth = 1.5;
    borderColor = teal;
  } else {
    // S3: untouched — light muted surface, thin border, no shadow.
    borderColor = token("border");
    backgroundColor = colorScheme() === "dark" ? pal.untouchedBg : token("muted");
    boxShadow = "none";
  }

  if (selected) {
    borderColor = teal;
    boxShadow = `0 0 0 2px ${teal}`;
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
  const quiet = () => n().level === "untouched" && !n().recommended_next;
  const proficient = () => n().level === "proficient";
  const showRecBadge = () => n().recommended_next && !proficient();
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
  const canvasSize = signal({ width: 640, height: 480 });
  const recCardSize = signal({ width: 0, height: 0 });
  const zoomHudWidth = signal(ZOOM_HUD_EST_W);
  const transform = signal<DagTransform>({ scale: 1, tx: 24, ty: 24 });
  const hoveredNodeId = signal<string | null>(null);
  const dragging = signal(false);
  let pointerDown = false;
  let dragOrigin = { x: 0, y: 0, tx: 0, ty: 0 };
  let lastFitKey = "";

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
    return (props.progression?.recommended_problems ?? []).filter((r) => r.domain_id === dom.id);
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
  });

  const selectedBoundSections = computed(() => {
    const sel = selectedNode();
    if (!sel || sel.bound_sections.length === 0) return [];
    return resolveBoundSections(sheets(), sel.bound_sections);
  });

  const hasWikiPacks = computed(() => {
    pluginsRevision();
    return wikiListPacks().length > 0;
  });

  const linkedWikiDocs = signal<WikiDocToc[]>([]);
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

  const wikiCandidates = computed<WikiSearchHit[]>(() => {
    if (!wikiLinkPickerOpen()) return [];
    const q = wikiLinkQuery().trim();
    if (!q) return [];
    const existing = new Set(linkedWikiDocs().map((d) => d.doc_uid));
    return wikiSearch(q, { limit: 8 })
      .filter((h) => !existing.has(h.doc_uid))
      .slice(0, 6);
  });

  const handleLinkWikiDoc = (docUid: string) => {
    const sel = selectedNode();
    if (!sel) return;
    const res = wikiLinkSkill(sel.id, docUid);
    if (!res.ok) {
      if (res.error) showToast({ tone: "issues", text: res.error });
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
      if (res.error) showToast({ tone: "issues", text: res.error });
      return;
    }
    wikiLinkRev.set(wikiLinkRev() + 1);
  };

  // B31: keep bottom-left recommendation card and bottom-right zoom HUD mutually non-overlapping.
  const recAvailW = computed(() => canvasSize().width - SPACE[16] * 2 - zoomHudWidth() - SPACE[12]);
  const recStackedAboveHud = computed(() => recAvailW() < REC_CARD_MIN_W);
  const recCardWidth = computed(() =>
    recStackedAboveHud()
      ? Math.min(REC_CARD_MAX_W, Math.max(REC_CARD_MIN_W, canvasSize().width - SPACE[32]))
      : Math.min(REC_CARD_MAX_W, recAvailW()),
  );
  const recCardBottom = computed(() => (recStackedAboveHud() ? SPACE[16] + CONTROL.lg + SPACE[12] : SPACE[16]));

  const estimatedRecHeight = () => {
    const count = Math.min(3, domainRecommendations().length);
    return count > 0 ? 56 + count * 46 : 76;
  };

  const currentRecObstacle = () => {
    if (selectedNode()) return null;
    const measured = recCardSize();
    return {
      width: measured.width > 0 ? measured.width : recCardWidth(),
      height: measured.height > 0 ? measured.height : estimatedRecHeight(),
      bottom: recCardBottom(),
    };
  };

  const fitCanvas = () => {
    transform.set(computeSafeFitTransform(dagLayout(), canvasSize(), currentRecObstacle()));
  };

  effect(() => {
    const domId = activeDomain()?.id ?? "";
    const vp = canvasSize();
    const lay = dagLayout();
    const recH = untracked(selectedNode) ? 0 : recCardSize().height;
    if (!domId || vp.width <= 0 || vp.height <= 0) return;
    const key = `${domId}:${lay.nodes.length}:${Math.round(vp.width / 20)}:${Math.round(vp.height / 20)}:${Math.round(recH / 20)}`;
    if (key !== lastFitKey) {
      lastFitKey = key;
      transform.set(computeSafeFitTransform(lay, vp, untracked(currentRecObstacle)));
    }
  });

  const stepZoom = (factor: number) => {
    const vp = canvasSize();
    transform.set(
      zoomAtPoint(transform(), transform().scale * factor, vp.width / 2, vp.height / 2),
    );
  };

  const statusMenuEntries = (node: SkillNodeState): MenuEntry[] => [
    { id: "learning", label: t("training.progression.markLearning"), checked: node.manual_status === "learning" },
    { id: "proficient", label: t("training.progression.markProficient"), checked: node.manual_status === "proficient" },
    { id: "auto", label: t("training.progression.markAuto"), checked: node.manual_status === "auto" },
  ];

  const domainHasManualOverride = computed(() =>
    domainNodes().some((n) => n.manual_status !== "auto"),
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

  // When a node is selected (especially when the floating drawer opens in narrow mode),
  // pan the canvas minimally so the selected node stays inside the visible area.
  effect(() => {
    const selId = props.selectedNodeId;
    if (!selId) return;
    const lay = dagLayout();
    const pos = lay.nodes.find((n) => n.node.id === selId);
    if (!pos) return;
    const vp = canvasSize();
    const tr = untracked(transform);
    const rightReserve = narrowMode() ? INSPECTOR_W + SPACE[16] : SPACE[16];
    const visW = Math.max(DAG_NODE_W + SPACE[32], vp.width - rightReserve);
    const visH = Math.max(DAG_NODE_H + SPACE[32], vp.height - SPACE[32]);
    const screenX = tr.tx + pos.x * tr.scale;
    const screenY = tr.ty + pos.y * tr.scale;
    const nodeW = DAG_NODE_W * tr.scale;
    const nodeH = DAG_NODE_H * tr.scale;
    let nextTx = tr.tx;
    let nextTy = tr.ty;
    if (screenX + nodeW > visW) nextTx -= screenX + nodeW - visW;
    if (screenX < SPACE[16]) nextTx += SPACE[16] - screenX;
    if (screenY + nodeH > visH) nextTy -= screenY + nodeH - visH;
    if (screenY < SPACE[16]) nextTy += SPACE[16] - screenY;
    if (nextTx !== tr.tx || nextTy !== tr.ty) {
      transform.set({ scale: tr.scale, tx: Math.round(nextTx), ty: Math.round(nextTy) });
    }
  });

  const nextGapText = (node: SkillNodeState): string | null => {
    if (node.inferred || node.level === "proficient") return null;
    const gap = node.next_level_gap;
    if (!gap) return null;
    const level = levelDisplayLabel(gap.target_level);
    if (gap.required_items_remaining > 0) {
      return t("training.progression.nextGapRequired", { level, count: gap.required_items_remaining });
    }
    return null;
  };

  const headerLevel = (node: SkillNodeState) => levelDisplayLabel(node.level);

  const nodeSourceText = (node: SkillNodeState): string | null => {
    if (node.inferred) {
      const src = findInferredSourceNode(allNodes(), node.id);
      if (src) {
        return t("training.progression.sourceInferredFrom", {
          name: resolveLocalized(src.name) || src.id,
        });
      }
      return t("training.progression.inferredNote");
    }
    if (node.manual_status !== "auto") {
      return t("training.progression.sourceManual");
    }
    if (node.solves > 0) {
      return node.solves === 1
        ? t("training.progression.sourceSolvedOne")
        : t("training.progression.sourceSolved", { count: node.solves });
    }
    return null;
  };

  const summary = () => props.progression?.tree_summary;
  const overallPct = () => {
    const s = summary();
    if (!s || s.total_nodes <= 0) return 0;
    return Math.min(100, Math.round((s.lit_nodes / s.total_nodes) * 100));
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
    if (!res.ok && res.error) showToast({ tone: "issues", text: res.error });
  };

  const toggleItemAc = (item: {
    platform?: string | null;
    problem_key?: string | null;
    problem_id?: string | null;
    title: string;
    url?: string | null;
    rating?: number | null;
    solved: boolean;
  }) => {
    if (props.readOnly) return;
    props.onToggleSheetItemAc?.({
      platform: item.platform ?? null,
      problem_key: item.problem_key ?? null,
      problem_id: item.problem_id ?? null,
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
                          : sel().manual_status !== "auto"
                            ? "skill-manual-note"
                            : "skill-inspector-source"
                      }
                      style={[TYPE.caption, { fontVariant: ["tabular-nums"] }]}
                      class="text-secondary-foreground"
                    >
                      {srcText()}
                    </Text>
                    <If when={sel().manual_status !== "auto" && !props.readOnly}>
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
                <Each of={linkedWikiDocs()} key={(d) => d.doc_uid}>
                  {(doc) => {
                    const linkEntry = () => {
                      const sid = selectedNode()?.id;
                      return doc().skill_links?.find((l) => l.skill_node_id === sid);
                    };
                    return (
                      <View
                        testID={`skill-header-wiki-${doc().doc_uid}`}
                        onPress={() => {
                          const hint = linkEntry()?.anchor_hint ?? undefined;
                          props.onOpenWiki?.({ docUid: doc().doc_uid, anchor: hint });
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
            <Each of={selectedBoundSections()} key={(b) => `${b.ref.sheet_id}:${b.ref.section_id}`}>
              {(bound) => {
                const bRef = () => bound().ref;
                const items = () => bound().section?.items ?? [];
                return (
                  <View testID="skill-inspector-bound-sheets" style={{ gap: SPACE[8] }}>
                    <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
                      {sectionLabel(
                        selectedBoundSections().length > 1
                          ? resolveLocalized(bRef().section_name) || bRef().section_id
                          : t("training.progression.boundSheetTitle"),
                      )}
                      <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"] }]} class="text-muted-foreground">
                        {`${bRef().solved_items} / ${bRef().total_items}`}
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
                              const ck = practiceCanonicalKey(item().platform, item().problem_key, item().problem_id);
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
                          testID={`skill-open-sheet-section-${bRef().section_id}`}
                          label={t("training.progression.openSheetSection")}
                          icon="arrowRight"
                          size="sm"
                          variant="ghost"
                          onPress={() => props.onOpenSheetSection?.(bRef().sheet_id, bRef().section_id)}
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
            <If when={sel().verified_snippets.length > 0}>
              <View style={{ gap: SPACE[8] }}>
                {sectionLabel(t("training.progression.snippetsTitle"))}
                <View>
                  <Each of={sel().verified_snippets} key={(sn) => sn.slug}>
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
                      style={{ height: CONTROL.sm }}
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
                          <Each of={wikiCandidates()} key={(h) => h.doc_uid}>
                            {(hit) => (
                              <View
                                testID={`skill-wiki-candidate-${hit().doc_uid}`}
                                onPress={() => handleLinkWikiDoc(hit().doc_uid)}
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
                                  {hit().title || hit().rel_path}
                                </TruncText>
                                <TruncText
                                  style={[TYPE.micro, { numberOfLines: 1, textOverflow: "ellipsis" }]}
                                  class="text-muted-foreground"
                                >
                                  {hit().rel_path}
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
                    <Each of={linkedWikiDocs()} key={(d) => d.doc_uid}>
                      {(doc) => {
                        const linkEntry = () => {
                          const sid = selectedNode()?.id;
                          return doc().skill_links?.find((l) => l.skill_node_id === sid);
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
                              testID={`skill-wiki-card-${doc().doc_uid}`}
                              onPress={() => {
                                const hint = linkEntry()?.anchor_hint ?? undefined;
                                props.onOpenWiki?.({ docUid: doc().doc_uid, anchor: hint });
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
                                testID={`skill-wiki-unlink-${doc().doc_uid}`}
                                icon="x"
                                size="sm"
                                tooltip={t("training.progression.unlinkWiki")}
                                onPress={() => handleUnlinkWikiDoc(doc().doc_uid)}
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
            <If when={sel().recent_problems.length > 0}>
              <View style={{ gap: SPACE[8] }}>
                {sectionLabel(t("training.progression.recentProblemsTitle"))}
                <View>
                  <Each of={sel().recent_problems.slice(0, MAX_RECENT_SHOWN)} key={(p) => `${p.platform}:${p.problem_key}`}>
                    {(prob) => (
                      <View
                        testID={`skill-recent-problem-${prob().problem_key}`}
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
                          {prob().title || prob().problem_key}
                        </TruncText>
                        <If when={prob().rating != null || prob().difficulty_label}>
                          <RatingBadge
                            tone="oj"
                            rating={prob().rating}
                            platform={prob().platform}
                            label={prob().difficulty_label}
                            labelEn={prob().difficulty_label_en}
                            color={prob().difficulty_color}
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
          if (e.bounds.size.width > 0 && Math.abs(e.bounds.size.width - paneWidth()) > 1) {
            paneWidth.set(e.bounds.size.width);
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
                  {`${summary()?.lit_nodes ?? 0} / ${summary()?.total_nodes ?? 0}`}
                </Text>
              </View>
              <View class="bg-muted" style={{ height: 4, borderRadius: RADIUS.full, overflow: "hidden" }}>
                <View class="bg-primary" style={{ width: `${overallPct()}%`, height: "100%", borderRadius: RADIUS.full }} />
              </View>
            </View>

            {/* Domains */}
            <Scroll
              smoothWheel
              style={{ flex: 1, minHeight: 0 }}
              contentStyle={{ padding: SPACE[8], gap: SPACE[4] }}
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
                        {`${dom().lit_nodes}/${dom().total_nodes}`}
                      </Text>
                    </View>
                  );
                }}
              </Each>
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
              if (w > 0 && h > 0 && (Math.abs(w - canvasSize().width) > 1 || Math.abs(h - canvasSize().height) > 1)) {
                canvasSize.set({ width: w, height: h });
              }
            }}
            onPressDown={(e) => {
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
              const cur = transform();
              const dy = e.delta.y;
              const factor = e.modifiers.control || e.modifiers.platform
                ? dy < 0 ? 1.12 : 1 / 1.12
                : dy < 0 ? 1.09 : 1 / 1.09;
              transform.set(zoomAtPoint(cur, cur.scale * factor, e.position.x, e.position.y));
            }}
            onPinch={(e) => {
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
              style={{
                position: "absolute",
                left: 0,
                top: 0,
                width: dagLayout().width,
                height: dagLayout().height,
                transformOrigin: "top left",
                transform: `translate(${transform().tx}px, ${transform().ty}px) scale(${transform().scale})`,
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
                  const teal = token("primary");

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
                      cx.strokeStyle = teal;
                      cx.lineWidth = 1.75;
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

            {/* S3 / B31: Floating bottom-left domain recommendation card when no node is selected (avoids zoom HUD) */}
            <If when={!selectedNode()}>
              <View
                testID="skill-domain-recommendations"
                class="bg-popover border border-border"
                onLayout={(e) => {
                  const w = e.bounds.size.width;
                  const h = e.bounds.size.height;
                  if (
                    w > 0 &&
                    h > 0 &&
                    (Math.abs(w - recCardSize().width) > 1 || Math.abs(h - recCardSize().height) > 1)
                  ) {
                    recCardSize.set({ width: w, height: h });
                  }
                }}
                style={{
                  position: "absolute",
                  left: SPACE[16],
                  bottom: recCardBottom(),
                  width: recCardWidth(),
                  borderRadius: RADIUS.lg,
                  padding: SPACE[12],
                  gap: SPACE[8],
                  boxShadow: popoverShadow(),
                }}
              >
                <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[6] }}>
                  <Text style={[TYPE.caption, { fontWeight: FONT_WEIGHT.semibold, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }]} class="text-foreground">
                    {t("training.progression.recommendedTitle")}
                  </Text>
                  <If when={activeDomain()}>
                    {(dom) => (
                      <Text style={[TYPE.caption, { fontVariant: ["tabular-nums"], flexShrink: 0 }]} class="text-muted-foreground">
                        {`${dom().lit_nodes}/${dom().total_nodes}`}
                      </Text>
                    )}
                  </If>
                  <If when={!props.readOnly && props.onSetDomainStatus && activeDomain()}>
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
                    <Text style={TYPE.caption} class="text-muted-foreground">
                      {hasSheets()
                        ? t("training.progression.recommendedEmpty")
                        : t("training.progression.recommendedNoSheetsHint")}
                    </Text>
                  }
                >
                  <View style={{ gap: SPACE[2] }}>
                    <Each of={domainRecommendations().slice(0, 3)} key={(r) => `${r.sheet_id}:${r.section_id}:${sheetItemKey(r)}`}>
                      {(rec) => (
                        <View
                          testID={`skill-rec-problem-${rec().problem_key ?? rec().problem_id ?? rec().title}`}
                          class="group hover:bg-muted"
                          style={{
                            borderRadius: RADIUS.sm,
                            paddingLeft: SPACE[6],
                            paddingRight: SPACE[4],
                            paddingVertical: SPACE[4],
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
                                problemId: rec().problem_key ?? undefined,
                                slug: rec().problem_id ?? undefined,
                                title: rec().title,
                                url: rec().url ?? undefined,
                              })
                            }
                            class={FOCUS_RING}
                            style={{ flex: 1, minWidth: 0, gap: SPACE[2], borderRadius: RADIUS.xs }}
                          >
                            <TruncText
                              style={[TYPE.body, { numberOfLines: 1, textOverflow: "ellipsis" }]}
                              class="text-foreground"
                            >
                              {rec().title}
                            </TruncText>
                            <TruncText
                              style={[TYPE.caption, { numberOfLines: 1, textOverflow: "ellipsis" }]}
                              class="text-secondary-foreground"
                            >
                              {resolveLocalized(rec().node_name) || rec().node_id}
                            </TruncText>
                          </View>
                          <If when={Boolean(rec().url)}>
                            <View class="opacity-0 group-hover:opacity-100" style={{ flexShrink: 0 }}>
                              <IconBtn
                                testID={`skill-rec-open-oj-${rec().problem_key ?? rec().problem_id ?? rec().title}`}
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
            </If>

            {/* B31: Bottom-right floating frosted zoom HUD (never collides with bottom-left recommendation card) */}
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
                onLayout={(e) => {
                  const w = e.bounds.size.width;
                  if (w > 0 && Math.abs(w - zoomHudWidth()) > 1) {
                    zoomHudWidth.set(w);
                  }
                }}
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
