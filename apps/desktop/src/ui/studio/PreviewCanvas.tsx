// The paper preview (§6.2, §8.2): pages scroll in a native scroll view, laid out at the
// zoom's size; both zoom (pinch / Ctrl+wheel) and left-drag panning run strictly on the
// GPU compositor (`transform`) until the gesture settles, then commit in a single batch
// with zero mid-drag re-rasterization or `scrollTo` race. Over it, a single unified
// floating HUD capsule that glides with the Inspector drawer and hides cleanly on narrow
// panes so it is never clipped.

import {
  batch,
  cleanup,
  colorScheme,
  computed,
  effect,
  gpuView,
  pixelRatio,
  Scroll,
  signal,
  Text,
  untracked,
  View,
  type ScrollRef,
  type ViewRef,
} from "nsh";
import { Popover } from "nsh/base";
import {
  PageImage,
  type PreviewDiagnostic,
  type PreviewPage,
  type PreviewRequest,
  type PreviewResult,
  type PreviewStart,
  type PreviewView,
} from "xcpc-workstation/native";
import { ErrorDisplay } from "../ErrorDisplay";
import { Icon, type IconName } from "../Icon";
import { t } from "../i18n";
import { Btn, FOCUS_RING, tip, TruncText } from "../kit";
import { PageLoading } from "../layout";
import {
  BASE_SCALE,
  DEFAULT_PAGE,
  diagnosticCounts,
  GAP,
  MAX_ZOOM,
  MIN_ZOOM,
  neighborPagesToPrewarm,
  scaleFor,
  TILE,
  type PageSize,
} from "../logic";
import {
  bottomPadFor,
  clampPanDrag,
  fitZoom,
  glideStep2d,
  heightFor,
  maxScrollFor,
  pageGap,
  pageIndexAt,
  pageLeftFor,
  pageYFor,
  resolvePanWheelDelta,
  topFor,
  topPadFor,
  zoomCameraAroundPoint,
  type CameraLayoutOpts,
  type LiveGpuCamera,
} from "./previewCamera";
import { preview } from "../store/bridge";
import { info } from "../store/workspace";
import { anchorOrigin, colorTransition, overlayTransform, overlayTransition, panelTransition, popupEndingStyle, popupStartingStyle, scrollAnimated, spatialEnabled, type AnchorPlacement } from "../tokens";
import { popoverShadow } from "../theme";
import { traceInteraction } from "../trace";

import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "../tokens";

interface GpuPreviewSurfaceProps {
  docKey: string;
  zoom: number;
  scrollY: number;
  panX: number;
  topPad: number;
  gap: number;
  dark: boolean;
  revision: number;
}

const GpuPreviewSurface = gpuView<GpuPreviewSurfaceProps, { ready: { backend: string; mode: string } }>(
  "xcpc/preview",
  {
    props: ["docKey", "zoom", "scrollY", "panX", "topPad", "gap", "dark", "revision"],
    events: ["ready"],
  },
);

type ViewportMemory = { zoom: number; scrollY: number; panX: number; autoFit: boolean; pageSizes: PageSize[] };

// Kept across studio sessions: going back to a contest finds it where it was left.
const viewports = new Map<string, ViewportMemory>();

const HUD_FADE_DELAY_MS = 1500; // fade HUD out 1.5s after pointer leaves preview area (Phase 8E-Craft D-9)

function requestKey(req: { target: string; id: string; book: string }): string {
  return `${req.target}:${req.id}:${req.book}`;
}

function viewFor(
  list: readonly PageSize[],
  z: number,
  curScrollY: number,
  curPanX: number,
  curPane: { width: number; height: number },
  topPad: number,
  reader = false,
): PreviewView[] {
  const edge = (page: number): PreviewView => ({ page, x: 0, y: 0, width: 0, height: 0 });
  if (list.length === 0 || z === 0) return [edge(0), edge(1)];
  const g = pageGap(z, reader);
  const curLeft = pageLeftFor(list[0].width, z, curPane.width, curPanX, reader);
  const top = curScrollY;
  const bottom = top + curPane.height;
  const x0 = Math.max(0, -curLeft / z);
  const out: PreviewView[] = [];
  let y = topPad;
  list.forEach((page, i) => {
    const h = page.height * z;
    if (y + h >= top && y <= bottom) {
      const y0 = Math.max(0, (top - y) / z);
      const y1 = Math.min(page.height, (bottom - y) / z);
      const x1 = Math.min(page.width, (curPane.width - curLeft) / z);
      out.push({ page: i, x: x0, y: y0, width: Math.max(0, x1 - x0), height: Math.max(0, y1 - y0) });
    }
    y += h + g;
  });
  if (out.length === 0) return [edge(0), edge(1)];
  if (out[0].page > 0) out.unshift(edge(out[0].page - 1));
  if (out[out.length - 1].page < list.length - 1) out.push(edge(out[out.length - 1].page + 1));
  return out;
}

export interface CanvasController {
  /** Typesets the request again (its text changed). */
  compile(): void;
  /** Last completed compile+render duration in ms (feeds adaptive typing debounce). */
  lastCompileMs(): number;
  /** Scrolls to `label`'s first page: smoothly when it is in the pages shown, else once the next result says where. */
  jumpTo(label: string): void;
  /** Scrolls to page `index` (0-based). */
  goPage(index: number, animated?: boolean): void;
  /** Scrolls smoothly to `(page, yPt)` (for forward source-to-preview locate). */
  scrollToLocation(page: number, yPt: number, animated?: boolean): void;
  /** Zooms by `factor` around the middle of the pane. */
  zoomBy(factor: number): void;
  /** Fits the page width. */
  fitWidth(): void;
  /** Closes the preflight popover if open; returns true if it was open. */
  closeHud(): boolean;
}

export function PreviewCanvas(props: {
  request: () => PreviewRequest | undefined;
  controller: (c: CanvasController) => void;
  onResult?: (result: PreviewResult) => void;
  onDiagnostic?: (d: PreviewDiagnostic) => void;
  /** Room the drawer covers on the right: the HUD centers in what is left. */
  inset?: number;
  /** The floating HUD (the studio's); a glance elsewhere goes without. */
  hud?: boolean;
  /** Reader mode (§8.1): fit-width continuous vertical scroll, 16pt side margins, 12pt page gap, no HUD/zoom. */
  readerMode?: boolean;
  /** False while hidden (`display: none`): keeps rendered pages warm without compiling or rasterizing. */
  active?: boolean;
}) {
  const pages = signal<PreviewPage[]>([]);
  const diagnostics = signal<PreviewDiagnostic[]>([]);
  /** Why there are no pages to show (the first error), while there are none. */
  const failure = signal<PreviewDiagnostic | undefined>(undefined);
  const zoom = signal(0); // 0 until the first fit
  const pane = signal({ width: 0, height: 0 });
  const scrollY = signal(0);
  const panX = signal(0); // where the pages' left edge is, when wider than the pane
  const resizing = signal(false);
  let resizeTimer: number | undefined;
  let scroll: ScrollRef | undefined;
  let paneView: ViewRef | undefined;
  let paneOrigin = { x: 0, y: 0 };

  let shownKey: string | undefined;
  let needsFit = false;
  let autoFit = true;
  let pendingJumpPage: number | undefined;
  let lastStarts: PreviewStart[] = [];
  let coldStartTried = false;
  let showingSnapshot = false;
  let snapshotTimer: number | undefined;

  // The content's laid-out height, so a scroll target beyond the previous maximum
  // settles once layout grows, and stays interruptible by the user.
  let contentHeightLaidOut = 0;
  let lastNativeScrollY = 0;
  let pendingScroll: { y: number; fromY: number; minContentHeight: number; timer?: ReturnType<typeof setTimeout> } | undefined;

  const isReader = () => props.readerMode === true;
  const hasHud = () => props.hud ?? !isReader();
  const isActive = () => props.active !== false;
  let deferredCompile = false;
  let pendingPane: { width: number; height: number } | undefined;
  let lastCommittedInset = untracked(() => props.inset ?? 0);

  const key = computed(() => {
    const r = props.request();
    return r ? requestKey(r) : undefined;
  });

  function cancelPendingScroll() {
    if (pendingScroll?.timer !== undefined) clearTimeout(pendingScroll.timer);
    pendingScroll = undefined;
  }

  function currentMaxScroll(): number {
    const curPaneH = pane().height;
    const h = contentHeightLaidOut > 0 ? contentHeightLaidOut : heightFor(pages(), zoom(), curPaneH, hasHud(), isReader());
    return Math.max(0, h - curPaneH);
  }

  function clampScroll(list: readonly PageSize[], z: number, y: number, paneH = pane().height): number {
    const max = Math.max(0, heightFor(list, z, paneH, hasHud(), isReader()) - paneH);
    return Math.min(max, Math.max(0, y));
  }

  function scrollTo(y: number, animated = false) {
    scroll?.scrollTo({ y, animated: scrollAnimated(animated) });
  }

  function commitScroll(targetY: number, oldMaxScroll: number, newMaxScroll: number) {
    const clampedY = Math.min(newMaxScroll, Math.max(0, targetY));
    cancelPendingScroll();
    const needsLayoutGrowth = clampedY > oldMaxScroll + 0.5;
    if (!needsLayoutGrowth && Math.abs(clampedY - lastNativeScrollY) <= 1.0) {
      return;
    }
    const entry: { y: number; fromY: number; minContentHeight: number; timer?: ReturnType<typeof setTimeout> } = {
      y: clampedY,
      fromY: lastNativeScrollY,
      minContentHeight: needsLayoutGrowth ? clampedY + pane().height : 0,
    };
    pendingScroll = entry;
    scrollTo(clampedY);
    entry.timer = setTimeout(() => {
      if (pendingScroll !== entry) return;
      pendingScroll = undefined;
      scrollTo(clampedY);
    }, 200);
  }

  function saveViewport() {
    if (!shownKey || !hasHud()) return;
    const list = pages();
    const z = zoom();
    if (list.length === 0 || z === 0) return;
    viewports.set(shownKey, {
      zoom: z,
      scrollY: scrollY(),
      panX: panX(),
      autoFit,
      pageSizes: list.map((p) => ({ width: p.width, height: p.height })),
    });
  }

  // The live compositor transform (CPU fallback) and exact live GPU camera (Vello path).
  const live = signal({ k: 1, tx: 0, ty: 0 });
  const liveGpu = signal<LiveGpuCamera | null>(null);
  const resizeTransform = signal({ k: 1, tx: 0, ty: 0 });
  const panOffset = signal({ dx: 0, dy: 0 });
  const dragging = signal(false);
  let dragStart:
    | {
        x: number;
        y: number;
        startLeft: number;
        startScrollY: number;
        lastX: number;
        lastY: number;
        lastTime: number;
        vx: number;
        vy: number;
      }
    | undefined;

  let baseScrollY = 0;
  let zoomTarget = 0; // absolute target zoom for damped wheel/button zoom (0 when idle)
  let zoomAnchor = { x: 0, y: 0 };
  let zoomRaf: number | undefined;
  let zoomLastTime = 0;
  let wheelCommitTimer: ReturnType<typeof setTimeout> | undefined;

  // Smooth 2D pan glide (discrete Shift/horizontal wheel) and momentum inertia (touchpad 2D / flick drag).
  let panGlideRaf: number | undefined;
  let panGlideLastTime = 0;
  let panGlideTarget: { x: number; y: number } | null = null;
  let panVel = { vx: 0, vy: 0 }; // px/ms in (panX, scrollY) space
  let panWheelLastTime = 0;
  let panWheelIdleTimer: ReturnType<typeof setTimeout> | undefined;

  const isLiveZooming = () => liveGpu() !== null || live().k !== 1;
  const isLiveZoomingUntracked = () => untracked(liveGpu) !== null || untracked(live).k !== 1;

  const liveTransform = computed(() => {
    const l = live();
    const r = resizeTransform();
    const p = panOffset();
    const k = l.k * r.k;
    const tx = l.tx + r.tx + p.dx;
    const ty = l.ty + r.ty + p.dy;
    return k === 1 && tx === 0 && ty === 0 ? "none" : `translate(${tx}px, ${ty}px) scale(${k})`;
  });

  // Single-viewport Vello GPU preview state (`XCPC_PREVIEW_RENDERER=auto|gpu|cpu`).
  // Stays inactive in CPU-forced mode or headless/no-GPU environments until the first GPU frame emits `ready`.
  const gpuAllowed = (typeof preview.gpuPreviewMode === "function" ? preview.gpuPreviewMode() : "cpu") !== "cpu";
  const gpuReady = signal(
    gpuAllowed && (typeof preview.gpuPreviewAvailable === "function" ? preview.gpuPreviewAvailable() : false),
  );
  const gpuRevision = signal(0);
  const gpuActive = computed(() => gpuAllowed && gpuReady());

  const inset = () => props.inset ?? 0;
  const availableWidth = computed(() => pane().width - inset());
  /** Unobscured horizontal width available to the paper column when the Inspector drawer is open. */
  const effectiveWidth = computed(() => (pane().width > 0 ? Math.max(120, pane().width - inset()) : 0));

  const scale = computed(() => scaleFor(zoom(), pixelRatio()));
  const left = computed(() => pageLeftFor(pages()[0]?.width ?? 0, zoom(), effectiveWidth(), panX(), isReader()));
  /** True while the zoomed page is wider than the pane and can pan horizontally (unlocks free 2D touchpad roaming). */
  const canPanX = computed(() => {
    if (isReader()) return false;
    const p0 = pages()[0];
    const z = zoom();
    const w = effectiveWidth();
    return Boolean(p0 && z > 0 && w - p0.width * z < 2 * GAP - 0.5);
  });
  const topPad = computed(() => topPadFor(pages(), zoom(), pane().height, hasHud(), isReader()));
  const bottomPad = computed(() => bottomPadFor(hasHud(), isReader()));
  const gpuCamera = computed<LiveGpuCamera>(() => {
    const lg = liveGpu();
    if (lg) return lg;
    const r = resizeTransform();
    const p = panOffset();
    const z = zoom();
    if (r.k !== 1 || r.tx !== 0 || r.ty !== 0) {
      const nextZ = z * r.k;
      return {
        zoom: nextZ,
        panX: r.tx + left() * r.k + p.dx,
        topPad: r.ty + topPad() * r.k,
        gap: pageGap(nextZ, isReader()),
        scrollY: scrollY() - p.dy,
      };
    }
    return {
      zoom: z,
      panX: left() + p.dx,
      topPad: topPad(),
      gap: pageGap(z, isReader()),
      scrollY: scrollY() - p.dy,
    };
  });
  const view = computed<PreviewView[]>(() =>
    viewFor(pages(), zoom(), scrollY(), panX(), { width: effectiveWidth(), height: pane().height }, topPad(), isReader()),
  );
  const currentPage = computed(() => {
    const cam = gpuActive() ? gpuCamera() : { zoom: zoom(), scrollY: scrollY(), topPad: topPad() };
    return pageIndexAt(pages(), cam.zoom, cam.scrollY, pane().height, cam.topPad, isReader());
  });

  function tiles(v: PreviewView, s: number, margin: number) {
    const t = (pt: number, m: number) => Math.max(0, Math.floor((pt * s + m) / TILE));
    return [t(v.x, -margin), t(v.y, -margin), t(v.x + v.width, margin), t(v.y + v.height, margin)];
  }

  let asked = { key: "", scale: 0, pages: "", tiles: new Map<number, number[]>() };
  function due() {
    const active = isActive();
    const curKey = key();
    const usingGpu = gpuActive();
    const isResizing = resizing();
    const isDragging = dragging();
    const zooming = isLiveZooming();
    if (!active || !curKey || curKey !== shownKey || isResizing || isDragging || zooming) return false;
    // In single-viewport GPU mode, zoom/pan/scroll redraw vector scenes directly on the GPU
    // without evaluating `view()` or re-entering Typst compilation / CPU tile rasterization.
    if (usingGpu) return curKey !== asked.key;
    const s = scale();
    const list = view();
    if (curKey !== asked.key || s !== asked.scale || list.map((v) => v.page).join() !== asked.pages) return true;
    if (s <= BASE_SCALE) return false;
    return list.some((v) => {
      if (v.width <= 0) return false;
      const [x0, y0, x1, y1] = tiles(v, s, 0);
      const [a0, b0, a1, b1] = asked.tiles.get(v.page) ?? [1, 1, 0, 0];
      return x0 < a0 || y0 < b0 || x1 > a1 || y1 > b1;
    });
  }

  let jumpTo: string | undefined;
  let retries = 0;
  let compileSeq = 0;
  let inFlight = 0;
  let again = false;
  let lastCompileDurationMs = 0;
  let prewarmTimer: number | undefined;

  function cancelPrewarm() {
    if (prewarmTimer !== undefined) {
      clearTimeout(prewarmTimer);
      prewarmTimer = undefined;
    }
  }

  function schedulePrewarm(reqKey: string, s: number, viewPages: number[], totalPages: number) {
    cancelPrewarm();
    const neighbors = neighborPagesToPrewarm(viewPages, totalPages);
    if (neighbors.length === 0) return;
    const seq = compileSeq;
    prewarmTimer = setTimeout(() => {
      prewarmTimer = undefined;
      if (seq !== compileSeq || reqKey !== untracked(key) || !untracked(isActive)) return;
      if (untracked(dragging) || untracked(resizing) || isLiveZoomingUntracked()) return;
      void preview.prewarmNeighbors(s, neighbors);
    }, 40);
  }

  function tryHydrateColdStart(req: PreviewRequest, reqKey: string): boolean {
    if (!hasHud() || coldStartTried || untracked(pages).length > 0 || shownKey) return false;
    coldStartTried = true;
    try {
      const snap = preview.loadColdStartSnapshot();
      const wsRoot = untracked(info).root;
      if (
        !snap ||
        snap.pages.length === 0 ||
        !wsRoot ||
        snap.workspace !== wsRoot ||
        snap.target !== req.target ||
        snap.id !== req.id ||
        snap.book !== req.book
      ) {
        return false;
      }
      const curPane = untracked(pane);
      const effW = untracked(effectiveWidth);
      // Always re-fit against the current effective pane width so window-size changes never jump on frame 1.
      const restoredZoom = effW > 0 ? fitZoom(snap.pages, effW) : 0;
      const rawScrollY = snap.scrollY >= 0 ? snap.scrollY : 0;
      const restoredScrollY =
        restoredZoom > 0 && curPane.height > 0 ? clampScroll(snap.pages, restoredZoom, rawScrollY, curPane.height) : rawScrollY;
      const nextNeedsFit = restoredZoom === 0;
      batch(() => {
        shownKey = reqKey;
        showingSnapshot = true;
        needsFit = nextNeedsFit;
        autoFit = true;
        pages.set(snap.pages);
        zoom.set(restoredZoom);
        panX.set(0);
        scrollY.set(restoredScrollY);
      });
      if (restoredZoom > 0 && curPane.height > 0) {
        const newMaxScroll = Math.max(0, heightFor(snap.pages, restoredZoom, curPane.height, hasHud()) - curPane.height);
        commitScroll(restoredScrollY, 0, newMaxScroll);
      }
      return true;
    } catch {
      return false;
    }
  }

  let lastSnapshotSig = "";

  function saveColdStartSnapshotNow() {
    if (!hasHud() || showingSnapshot || inFlight > 0) return;
    if (isLiveZoomingUntracked() || untracked(dragging) || untracked(resizing)) return;
    const req = untracked(props.request);
    if (!req || requestKey(req) !== shownKey) return;
    const list = untracked(pages);
    const z = untracked(zoom);
    const wsRoot = untracked(info).root;
    if (!wsRoot || list.length === 0 || z <= 0) return;

    const curView = untracked(view);
    const visible = curView.filter((v) => v.width > 0 && v.height > 0).map((v) => v.page);
    const chosen = visible.length > 0 ? visible.slice(0, 2) : [untracked(currentPage)];
    const renderScale = Math.max(1, z * pixelRatio());
    const metaJson = JSON.stringify({
      workspace: wsRoot,
      target: req.target,
      id: req.id,
      book: req.book,
      zoom: Math.round(z * 1000) / 1000,
      scrollY: Math.round(untracked(scrollY)),
    });
    const sig = `${metaJson}|${chosen.join(",")}|${Math.round(renderScale * 100)}`;
    if (sig === lastSnapshotSig) return;
    lastSnapshotSig = sig;
    try {
      void preview.saveColdStartSnapshot(metaJson, chosen, renderScale);
    } catch {
      // Snapshot persistence is best-effort and never blocks preview.
    }
  }

  function scheduleColdStartSnapshot() {
    if (!hasHud() || showingSnapshot) return;
    clearTimeout(snapshotTimer);
    snapshotTimer = setTimeout(() => {
      snapshotTimer = undefined;
      saveColdStartSnapshotNow();
    }, 1500);
  }

  function applyResult(reqKey: string, result: PreviewResult) {
    const isSwitch = reqKey !== shownKey;
    props.onResult?.(result);
    if (result.pages.length === 0) {
      if (!result.error && result.diagnostics.length === 0 && retries < 3) {
        retries += 1;
        setTimeout(compile, 60);
        return;
      }
      batch(() => {
        diagnostics.set(result.diagnostics);
        if (isSwitch) {
          shownKey = reqKey;
          showingSnapshot = false;
          pages.set([]);
        }
        if (pages().length === 0) failure.set(result.diagnostics.find((d) => d.severity === "error") ?? { severity: "error", message: result.error ?? "" });
      });
      return;
    }
    retries = 0;
    showingSnapshot = false;
    failure.set(undefined);
    lastStarts = result.starts;
    const start = jumpTo === undefined ? undefined : result.starts.find((x) => x.label === jumpTo);
    jumpTo = undefined;

    if (!isSwitch) {
      const oldMaxScroll = currentMaxScroll();
      batch(() => {
        diagnostics.set(result.diagnostics);
        pages.set(result.pages);
        if (needsFit) fit();
      });
      const z = zoom();
      const curPaneH = pane().height;
      const newMaxScroll = Math.max(0, heightFor(result.pages, z, curPaneH, hasHud(), isReader()) - curPaneH);
      if (start) {
        if (z > 0) {
          const tp = topPadFor(result.pages, z, curPaneH, hasHud(), isReader());
          const targetY = clampScroll(result.pages, z, topFor(result.pages, z, start.page, tp, isReader()), curPaneH);
          scrollY.set(targetY);
          commitScroll(targetY, oldMaxScroll, newMaxScroll);
        } else {
          pendingJumpPage = start.page;
        }
      } else if (z > 0 && scrollY() > newMaxScroll + 0.5) {
        scrollY.set(newMaxScroll);
        commitScroll(newMaxScroll, oldMaxScroll, newMaxScroll);
      }
      scheduleColdStartSnapshot();
      return;
    }

    const saved = hasHud() ? viewports.get(reqKey) : undefined;
    const curPane = pane();
    const oldMaxScroll = currentMaxScroll();
    let nextZoom: number;
    let nextPanX: number;
    let nextScrollY: number;
    let nextNeedsFit: boolean;
    let nextAutoFit: boolean;
    pendingJumpPage = undefined;
    if (saved && !saved.autoFit) {
      nextZoom = saved.zoom;
      nextPanX = saved.panX;
      nextNeedsFit = false;
      nextAutoFit = false;
      const tp = topPadFor(result.pages, nextZoom, curPane.height, hasHud(), isReader());
      const rawY = start ? topFor(result.pages, nextZoom, start.page, tp, isReader()) : saved.scrollY;
      nextScrollY = clampScroll(result.pages, nextZoom, rawY, curPane.height);
    } else {
      nextZoom = fitZoom(result.pages, untracked(effectiveWidth), isReader());
      nextNeedsFit = nextZoom === 0;
      nextAutoFit = true;
      nextPanX = 0;
      if (start && nextZoom === 0) {
        pendingJumpPage = start.page;
        nextScrollY = 0;
      } else {
        const tp = topPadFor(result.pages, nextZoom, curPane.height, hasHud(), isReader());
        const rawY = start ? topFor(result.pages, nextZoom, start.page, tp, isReader()) : saved ? saved.scrollY : 0;
        nextScrollY = clampScroll(result.pages, nextZoom, rawY, curPane.height);
      }
    }
    const newMaxScroll = Math.max(0, heightFor(result.pages, nextZoom, curPane.height, hasHud(), isReader()) - curPane.height);
    cancelLiveZoom();
    cancelPan();
    cancelPendingScroll();
    batch(() => {
      shownKey = reqKey;
      needsFit = nextNeedsFit;
      autoFit = nextAutoFit;
      diagnostics.set(result.diagnostics);
      pages.set(result.pages);
      zoom.set(nextZoom);
      panX.set(nextPanX);
      scrollY.set(nextScrollY);
    });
    commitScroll(nextScrollY, oldMaxScroll, newMaxScroll);
    scheduleColdStartSnapshot();
  }

  let inFlightSig = "";

  function compile() {
    const req = untracked(props.request);
    if (!req) return;
    if (!untracked(isActive)) {
      deferredCompile = true;
      return;
    }
    deferredCompile = false;
    if (inFlight >= 2) {
      again = true;
      return;
    }
    const reqKey = requestKey(req);
    const isSwitch = reqKey !== shownKey;

    const curPane = pane();
    const effPane = { width: untracked(effectiveWidth), height: curPane.height };
    const dpr = pixelRatio();
    let s: number;
    let list: PreviewView[];
    const usingGpu = untracked(gpuActive);
    if (usingGpu) {
      // Scale <= 0 signals the Rust core to compile and publish vector scenes to `GPU_DOCS`
      // while skipping CPU `tiny-skia` rasterization and PIXELS cache writes.
      s = 0;
      list = [];
    } else if (isSwitch) {
      const saved = hasHud() ? viewports.get(reqKey) : undefined;
      if (saved && !saved.autoFit) {
        s = scaleFor(saved.zoom, dpr);
        const tp = topPadFor(saved.pageSizes, saved.zoom, effPane.height, hasHud());
        list = viewFor(saved.pageSizes, saved.zoom, saved.scrollY, saved.panX, effPane, tp);
      } else {
        const estZoom = fitZoom([DEFAULT_PAGE], effPane.width, isReader());
        s = scaleFor(estZoom, dpr);
        const estPages = [DEFAULT_PAGE, DEFAULT_PAGE];
        const tp = topPadFor(estPages, estZoom, effPane.height, hasHud(), isReader());
        list =
          estZoom > 0 && effPane.height > 0
            ? viewFor(estPages, estZoom, 0, 0, effPane, tp, isReader())
            : [
                { page: 0, x: 0, y: 0, width: 0, height: 0 },
                { page: 1, x: 0, y: 0, width: 0, height: 0 },
              ];
      }
    } else {
      s = untracked(scale);
      list = untracked(view);
    }

    const pagesKey = list.map((v) => v.page).join();
    const tileEntries = list.filter((v) => v.width > 0).map((v) => [v.page, tiles(v, s, TILE / 2)] as const);
    const sig = `${reqKey}|${s}|${pagesKey}|${tileEntries.map(([p, t]) => `${p}:${t}`).join(";")}`;
    // Coalesce duplicate in-flight compiles triggered in the same frame by multiple effects.
    if (inFlight > 0 && sig === inFlightSig) {
      return;
    }

    const seq = ++compileSeq;
    inFlight += 1;
    inFlightSig = sig;

    asked = {
      key: reqKey,
      scale: s,
      pages: pagesKey,
      tiles: new Map(tileEntries),
    };

    cancelPrewarm();
    void preview.compile(req, s, list).then((result) => {
      inFlight -= 1;
      if (inFlight === 0) inFlightSig = "";
      const stale = seq !== compileSeq || reqKey !== untracked(key);
      if (!stale) {
        lastCompileDurationMs = (result.compileMs ?? 0) + (result.renderMs ?? 0);
        applyResult(reqKey, result);
        if (usingGpu) {
          gpuRevision.set(untracked(gpuRevision) + 1);
        } else if (result.pages.length > 1) {
          schedulePrewarm(
            reqKey,
            s,
            list.map((v) => v.page),
            result.pages.length,
          );
        }
      }
      if (again) {
        again = false;
        compile();
      }
    });
  }

  effect(() => {
    if (due()) untracked(compile);
  });

  // Throttle cold-start snapshot persistence when viewport settles after scroll/zoom.
  effect(() => {
    const pLen = pages().length;
    const z = zoom();
    void scrollY();
    const settled = !isLiveZooming() && !dragging() && !resizing();
    if (hasHud() && pLen > 0 && z > 0 && settled && !showingSnapshot) {
      untracked(scheduleColdStartSnapshot);
    }
  });

  let lastKey: string | undefined;
  effect(() => {
    const next = key();
    untracked(() => {
      if (next === lastKey) return;
      lastKey = next;
      cancelLiveZoom();
      cancelPan();
      cancelPendingScroll();
      clearTimeout(resizeTimer);
      resizeTimer = undefined;
      pendingPane = undefined;
      resizeTransform.set({ k: 1, tx: 0, ty: 0 });
      if (untracked(resizing)) resizing.set(false);
      saveViewport();
      clearTimeout(snapshotTimer);
      snapshotTimer = undefined;
      compileSeq += 1;
      again = false;
      pendingJumpPage = undefined;
      if (!next) {
        deferredCompile = false;
        shownKey = undefined;
        showingSnapshot = false;
        needsFit = false;
        autoFit = true;
        lastStarts = [];
        contentHeightLaidOut = 0;
        asked = { key: "", scale: 0, pages: "", tiles: new Map() };
        batch(() => {
          pages.set([]);
          diagnostics.set([]);
          failure.set(undefined);
          zoom.set(0);
          panX.set(0);
          scrollY.set(0);
        });
        scrollTo(0);
        return;
      }
      if (!untracked(isActive)) {
        deferredCompile = true;
        return;
      }
      const req = untracked(props.request);
      if (req) tryHydrateColdStart(req, next);
      compile();
    });
  });

  // When a hidden warm canvas becomes active again, only compile if its request changed
  // or was invalidated while hidden; otherwise its already-rendered pages show on frame 0.
  effect(() => {
    if (!isActive()) return;
    untracked(() => {
      const curKey = key();
      if (!curKey) return;
      if (deferredCompile || curKey !== shownKey) {
        const req = untracked(props.request);
        if (req) tryHydrateColdStart(req, curKey);
        compile();
      }
    });
  });

  cleanup(() => {
    clearTimeout(resizeTimer);
    clearTimeout(wheelCommitTimer);
    clearTimeout(panWheelIdleTimer);
    clearTimeout(snapshotTimer);
    cancelPrewarm();
    if (zoomRaf !== undefined) cancelAnimationFrame(zoomRaf);
    if (panGlideRaf !== undefined) cancelAnimationFrame(panGlideRaf);
    cancelPendingScroll();
  });

  function cancelPanMotion() {
    if (panGlideRaf !== undefined) {
      cancelAnimationFrame(panGlideRaf);
      panGlideRaf = undefined;
    }
    clearTimeout(panWheelIdleTimer);
    panWheelIdleTimer = undefined;
    panGlideTarget = null;
    panVel = { vx: 0, vy: 0 };
    panWheelLastTime = 0;
  }

  function applyPanDelta(moveX: number, moveY: number): { movedX: number; movedY: number } {
    const z = zoom();
    const list = pages();
    if (z <= 0 || list.length === 0) return { movedX: 0, movedY: 0 };
    const opts = cameraOpts();
    const curLeft = left();
    const curScroll = scrollY();
    const nextPanX = pageLeftFor(list[0].width, z, opts.effectiveWidth, curLeft + moveX, opts.reader);
    const maxS = maxScrollFor(list, z, opts.paneHeight, opts.hasHud, opts.reader);
    const nextScrollY = Math.min(maxS, Math.max(0, curScroll + moveY));
    const movedX = nextPanX - curLeft;
    const movedY = nextScrollY - curScroll;
    if (movedX === 0 && movedY === 0) return { movedX: 0, movedY: 0 };
    batch(() => {
      if (movedX !== 0) panX.set(nextPanX);
      if (movedY !== 0) scrollY.set(nextScrollY);
    });
    if (movedY !== 0) {
      commitScroll(nextScrollY, maxS, maxS);
    }
    return { movedX, movedY };
  }

  function stepPanGlide(now: number) {
    panGlideRaf = undefined;
    const dt = panGlideLastTime === 0 ? 16 : Math.min(48, Math.max(1, now - panGlideLastTime));
    panGlideLastTime = now;

    if (panGlideTarget) {
      const curX = left();
      const curY = scrollY();
      const remX = panGlideTarget.x - curX;
      const remY = panGlideTarget.y - curY;
      if ((Math.abs(remX) < 0.35 && Math.abs(remY) < 0.35) || !spatialEnabled()) {
        applyPanDelta(remX, remY);
        panGlideTarget = null;
        scheduleColdStartSnapshot();
        return;
      }
      const alpha = 1 - Math.exp(-dt / 45);
      const { movedX, movedY } = applyPanDelta(remX * alpha, remY * alpha);
      if (Math.abs(movedX) < 0.05 && Math.abs(movedY) < 0.05) {
        panGlideTarget = null;
        scheduleColdStartSnapshot();
        return;
      }
      panGlideRaf = requestAnimationFrame(stepPanGlide);
      return;
    }

    if (Math.hypot(panVel.vx, panVel.vy) < 0.025 || !spatialEnabled()) {
      panVel = { vx: 0, vy: 0 };
      scheduleColdStartSnapshot();
      return;
    }
    const step = glideStep2d(panVel.vx, panVel.vy, dt, 0.9965);
    const { movedX, movedY } = applyPanDelta(step.dx, step.dy);
    panVel.vx = Math.abs(step.dx) > 0.1 && Math.abs(movedX) < 0.01 ? 0 : step.vx;
    panVel.vy = Math.abs(step.dy) > 0.1 && Math.abs(movedY) < 0.01 ? 0 : step.vy;
    if (Math.hypot(panVel.vx, panVel.vy) < 0.025) {
      panVel = { vx: 0, vy: 0 };
      scheduleColdStartSnapshot();
      return;
    }
    panGlideRaf = requestAnimationFrame(stepPanGlide);
  }

  function startPanInertia(vx: number, vy: number) {
    if (!spatialEnabled() || Math.hypot(vx, vy) < 0.08) return;
    panGlideTarget = null;
    panVel = { vx, vy };
    if (panGlideRaf === undefined) {
      panGlideLastTime = 0;
      panGlideRaf = requestAnimationFrame(stepPanGlide);
    }
  }

  function glidePanBy(moveX: number, moveY: number) {
    const z = zoom();
    const list = pages();
    if (z <= 0 || list.length === 0) return;
    if (!spatialEnabled()) {
      applyPanDelta(moveX, moveY);
      scheduleColdStartSnapshot();
      return;
    }
    const opts = cameraOpts();
    const maxS = maxScrollFor(list, z, opts.paneHeight, opts.hasHud, opts.reader);
    const baseX = panGlideTarget ? panGlideTarget.x : left();
    const baseY = panGlideTarget ? panGlideTarget.y : scrollY();
    panVel = { vx: 0, vy: 0 };
    panGlideTarget = {
      x: pageLeftFor(list[0].width, z, opts.effectiveWidth, baseX + moveX, opts.reader),
      y: Math.min(maxS, Math.max(0, baseY + moveY)),
    };
    if (panGlideRaf === undefined) {
      panGlideLastTime = 0;
      panGlideRaf = requestAnimationFrame(stepPanGlide);
    }
  }

  function cameraOpts(): CameraLayoutOpts {
    return {
      effectiveWidth: effectiveWidth(),
      paneHeight: pane().height,
      hasHud: hasHud(),
      reader: isReader(),
    };
  }

  function committedCamera(): LiveGpuCamera {
    const z = zoom();
    return {
      zoom: z,
      panX: left(),
      scrollY: scrollY(),
      topPad: topPad(),
      gap: pageGap(z, isReader()),
    };
  }

  function currentLiveZoom(): number {
    const lg = liveGpu();
    if (lg) return lg.zoom;
    return zoom() * live().k;
  }

  function cancelPan() {
    cancelPanMotion();
    dragStart = undefined;
    if (dragging() || panOffset().dx !== 0 || panOffset().dy !== 0) {
      batch(() => {
        dragging.set(false);
        panOffset.set({ dx: 0, dy: 0 });
      });
    }
  }

  function commitPan(allowInertia = false) {
    const p = panOffset();
    const start = dragStart;
    dragStart = undefined;
    if (!dragging() && p.dx === 0 && p.dy === 0) return;
    const z = zoom();
    const list = pages();
    if (z === 0 || list.length === 0 || (p.dx === 0 && p.dy === 0)) {
      cancelPan();
      return;
    }
    const opts = cameraOpts();
    const oldMaxScroll = currentMaxScroll();
    const newMaxScroll = maxScrollFor(list, z, opts.paneHeight, opts.hasHud, opts.reader);
    const startLeft = start ? start.startLeft : left();
    const startScrollY = start ? start.startScrollY : scrollY();
    const clamped = clampPanDrag(list, z, startLeft, startScrollY, p.dx, p.dy, opts);
    batch(() => {
      dragging.set(false);
      panOffset.set({ dx: 0, dy: 0 });
      panX.set(clamped.panX);
      scrollY.set(clamped.scrollY);
    });
    commitScroll(clamped.scrollY, oldMaxScroll, newMaxScroll);
    if (
      allowInertia &&
      start &&
      Date.now() - start.lastTime < 65 &&
      Math.hypot(start.vx, start.vy) > 0.18
    ) {
      // Gentle flick momentum in (panX, scrollY) coordinates: drag right increases panX, drag up increases scrollY.
      startPanInertia(start.vx, -start.vy);
    } else {
      scheduleColdStartSnapshot();
    }
  }

  function cancelLiveZoom() {
    if (zoomRaf !== undefined) {
      cancelAnimationFrame(zoomRaf);
      zoomRaf = undefined;
    }
    clearTimeout(wheelCommitTimer);
    wheelCommitTimer = undefined;
    zoomTarget = 0;
    batch(() => {
      liveGpu.set(null);
      live.set({ k: 1, tx: 0, ty: 0 });
    });
  }

  function viewportAt(pagePosition: { x: number; y: number }) {
    return { x: pagePosition.x - paneOrigin.x, y: pagePosition.y - paneOrigin.y };
  }

  function applyLiveZoom(nextZoom: number, at: { x: number; y: number }) {
    const z = zoom();
    if (z === 0) return;
    const clampedZ = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, nextZoom));
    if (untracked(gpuActive)) {
      const baseCam = untracked(liveGpu) ?? committedCamera();
      liveGpu.set(zoomCameraAroundPoint(pages(), baseCam, clampedZ, at, cameraOpts()));
      return;
    }
    const cur = live();
    if (cur.k === 1 && cur.tx === 0 && cur.ty === 0) baseScrollY = scrollY();
    const clampedK = clampedZ / z;
    const r = clampedK / cur.k;
    const tx = at.x - r * (at.x - cur.tx);
    const ty = at.y + baseScrollY - r * (at.y + baseScrollY - cur.ty);
    live.set({ k: clampedK, tx, ty });
  }

  function commitZoom() {
    if (zoomRaf !== undefined) {
      cancelAnimationFrame(zoomRaf);
      zoomRaf = undefined;
    }
    clearTimeout(wheelCommitTimer);
    wheelCommitTimer = undefined;
    zoomTarget = 0;

    const z = zoom();
    const lg = untracked(liveGpu);
    if (lg) {
      autoFit = false;
      const list = pages();
      const opts = cameraOpts();
      const oldMaxScroll = currentMaxScroll();
      const newMaxScroll = maxScrollFor(list, lg.zoom, opts.paneHeight, opts.hasHud, opts.reader);
      batch(() => {
        liveGpu.set(null);
        zoom.set(lg.zoom);
        panX.set(lg.panX);
        scrollY.set(lg.scrollY);
      });
      commitScroll(lg.scrollY, oldMaxScroll, newMaxScroll);
      scheduleColdStartSnapshot();
      return;
    }

    const cur = live();
    if (z === 0 || (cur.k === 1 && cur.tx === 0 && cur.ty === 0)) {
      return;
    }
    autoFit = false;
    const list = pages();
    const curPaneH = pane().height;
    const nextZoom = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, z * cur.k));
    const nextPanX = cur.tx + cur.k * left();
    const oldTopPad = topPadFor(list, z, curPaneH, hasHud());
    const newTopPad = topPadFor(list, nextZoom, curPaneH, hasHud());
    const oldMaxScroll = currentMaxScroll();
    const newMaxScroll = Math.max(0, heightFor(list, nextZoom, curPaneH, hasHud()) - curPaneH);
    // Keep the page point under the cursor fixed across any topPad change (e.g. centered -> overflowing).
    const rawScrollY = baseScrollY - cur.ty + (newTopPad - cur.k * oldTopPad);
    const nextScrollY = Math.min(newMaxScroll, Math.max(0, rawScrollY));
    batch(() => {
      live.set({ k: 1, tx: 0, ty: 0 });
      zoom.set(nextZoom);
      panX.set(nextPanX);
      scrollY.set(nextScrollY);
    });
    commitScroll(nextScrollY, oldMaxScroll, newMaxScroll);
    scheduleColdStartSnapshot();
  }

  function stepWheelZoom(now: number) {
    zoomRaf = undefined;
    const dt = zoomLastTime === 0 ? 16 : Math.min(48, Math.max(1, now - zoomLastTime));
    zoomLastTime = now;
    const curZ = currentLiveZoom();
    if (curZ <= 0 || zoomTarget <= 0) {
      commitZoom();
      return;
    }
    if (Math.abs(zoomTarget - curZ) / curZ < 0.0012 || !spatialEnabled()) {
      applyLiveZoom(zoomTarget, zoomAnchor);
      commitZoom();
      return;
    }
    // Log-space exponential damping keeps zoom-in and zoom-out feel perceptually symmetric.
    const alpha = 1 - Math.exp(-dt / 40);
    const nextZ = Math.exp(Math.log(curZ) + (Math.log(zoomTarget) - Math.log(curZ)) * alpha);
    applyLiveZoom(nextZ, zoomAnchor);
    zoomRaf = requestAnimationFrame(stepWheelZoom);
  }

  function applyResizePreview(w: number, h: number, nextInset: number) {
    const curPane = untracked(pane);
    const list = untracked(pages);
    const curZoom = untracked(zoom);
    if (list.length === 0 || curZoom <= 0 || w <= 0 || curPane.width <= 0) return;
    const reader = isReader();
    const oldEffW = Math.max(120, curPane.width - lastCommittedInset);
    const newEffW = Math.max(120, w - nextInset);
    const oldLeft = pageLeftFor(list[0].width, curZoom, oldEffW, untracked(panX), reader);
    if (autoFit || reader) {
      const nextZoom = fitZoom(list, newEffW, reader);
      if (nextZoom <= 0) return;
      const k = nextZoom / curZoom;
      const newLeft = pageLeftFor(list[0].width, nextZoom, newEffW, 0, reader);
      const tx = newLeft - k * oldLeft;
      const oldTop = topPadFor(list, curZoom, curPane.height, hasHud(), reader);
      const newTop = topPadFor(list, nextZoom, h, hasHud(), reader);
      const curScroll = untracked(scrollY);
      const ty = newTop - k * oldTop + (1 - k) * curScroll;
      resizeTransform.set({ k, tx, ty });
    } else {
      const newLeft = pageLeftFor(list[0].width, curZoom, newEffW, untracked(panX), false);
      resizeTransform.set({ k: 1, tx: newLeft - oldLeft, ty: 0 });
    }
  }

  function commitResize() {
    clearTimeout(resizeTimer);
    resizeTimer = undefined;
    const targetPane = pendingPane ?? untracked(pane);
    pendingPane = undefined;
    const curInset = untracked(inset);
    lastCommittedInset = curInset;
    paneView?.measure().then((m) => {
      if (m) paneOrigin = m.pagePosition;
    });
    const list = untracked(pages);
    const curZoom = untracked(zoom);
    if (targetPane.width <= 0 || list.length === 0 || curZoom <= 0) {
      batch(() => {
        resizeTransform.set({ k: 1, tx: 0, ty: 0 });
        if (targetPane.width > 0) pane.set(targetPane);
        resizing.set(false);
      });
      if (needsFit) fit();
      return;
    }
    const reader = isReader();
    const oldMaxScroll = currentMaxScroll();
    const effW = Math.max(120, targetPane.width - curInset);
    const shouldRefit = (autoFit || reader) && !untracked(dragging) && !isLiveZoomingUntracked();
    const nextZoom = shouldRefit ? fitZoom(list, effW, reader) : curZoom;
    const zoomChanged = shouldRefit && nextZoom > 0 && Math.abs(nextZoom - curZoom) > 0.001;
    const finalZoom = zoomChanged ? nextZoom : curZoom;
    const newMaxScroll = Math.max(0, heightFor(list, finalZoom, targetPane.height, hasHud(), reader) - targetPane.height);
    const curScroll = untracked(scrollY);
    const nextScrollY = Math.min(newMaxScroll, Math.max(0, curScroll));
    batch(() => {
      resizeTransform.set({ k: 1, tx: 0, ty: 0 });
      pane.set(targetPane);
      resizing.set(false);
      if (zoomChanged) {
        zoom.set(finalZoom);
        panX.set(0);
        scrollY.set(nextScrollY);
      } else if (curScroll > newMaxScroll + 0.5) {
        scrollY.set(newMaxScroll);
      }
    });
    if (zoomChanged || curScroll > newMaxScroll + 0.5) {
      commitScroll(nextScrollY, oldMaxScroll, newMaxScroll);
    }
  }

  function zoomWheel(factor: number, at: { x: number; y: number }) {
    if (pendingPane || untracked(resizeTransform).k !== 1 || untracked(resizeTransform).tx !== 0) {
      commitResize();
    }
    const z = zoom();
    if (z === 0) return;
    autoFit = false;
    cancelPanMotion();
    commitPan();
    cancelPendingScroll();
    clearTimeout(wheelCommitTimer);
    wheelCommitTimer = undefined;
    const curZ = currentLiveZoom();
    // Always re-anchor `zoomTarget` to the current live zoom when starting a fresh damped wheel sequence
    // so switching between direct pinch and damped wheel can never carry a stale target multiplier.
    const baseTarget = zoomRaf !== undefined && zoomTarget > 0 ? zoomTarget : curZ;
    zoomAnchor = at;
    zoomTarget = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, baseTarget * factor));
    if (zoomRaf === undefined) {
      zoomLastTime = 0;
      zoomRaf = requestAnimationFrame(stepWheelZoom);
    }
  }

  function zoomDirect(factor: number, at: { x: number; y: number }, commitDelayMs?: number) {
    if (pendingPane || untracked(resizeTransform).k !== 1 || untracked(resizeTransform).tx !== 0) {
      commitResize();
    }
    const z = zoom();
    if (z === 0) return;
    autoFit = false;
    cancelPanMotion();
    commitPan();
    cancelPendingScroll();
    if (zoomRaf !== undefined) {
      cancelAnimationFrame(zoomRaf);
      zoomRaf = undefined;
    }
    zoomTarget = 0;
    clearTimeout(wheelCommitTimer);
    wheelCommitTimer = undefined;
    if (factor !== 1) {
      applyLiveZoom(currentLiveZoom() * factor, at);
    }
    if (commitDelayMs !== undefined) {
      wheelCommitTimer = setTimeout(commitZoom, commitDelayMs);
    }
  }

  function zoomPinch(delta: number, phase: "start" | "move" | "end", at: { x: number; y: number }) {
    if (zoom() === 0) return;
    // Native touchpad pinch is strictly 1:1 direct manipulation (zero artificial damping lag,
    // zero mid-gesture commit timer) and commits cleanly on `phase === "end"`.
    if (phase === "end") {
      commitZoom();
      return;
    }
    const clampedDelta = Math.max(-0.5, Math.min(0.8, delta));
    zoomDirect(1 + clampedDelta, at);
  }

  function fit() {
    const list = pages();
    const curPane = pane();
    const effW = effectiveWidth();
    const reader = isReader();
    if (!needsFit || list.length === 0 || effW === 0) return;
    const nextZoom = fitZoom(list, effW, reader);
    if (nextZoom === 0) return;
    needsFit = false;
    autoFit = true;
    const oldMaxScroll = currentMaxScroll();
    const jumpPage = pendingJumpPage;
    pendingJumpPage = undefined;
    const tp = topPadFor(list, nextZoom, curPane.height, hasHud(), reader);
    const nextScrollY =
      jumpPage !== undefined
        ? clampScroll(list, nextZoom, topFor(list, nextZoom, jumpPage, tp, reader), curPane.height)
        : clampScroll(list, nextZoom, scrollY(), curPane.height);
    batch(() => {
      zoom.set(nextZoom);
      panX.set(0);
      if (jumpPage !== undefined || nextScrollY !== scrollY()) scrollY.set(nextScrollY);
    });
    if (jumpPage !== undefined) {
      const newMaxScroll = Math.max(0, heightFor(list, nextZoom, curPane.height, hasHud(), reader) - curPane.height);
      commitScroll(nextScrollY, oldMaxScroll, newMaxScroll);
    }
  }

  function fitWidth() {
    const list = pages();
    if (list.length === 0) return;
    const reader = isReader();
    clearTimeout(resizeTimer);
    resizeTimer = undefined;
    if (pendingPane) {
      pane.set(pendingPane);
      pendingPane = undefined;
    }
    lastCommittedInset = untracked(inset);
    resizeTransform.set({ k: 1, tx: 0, ty: 0 });
    if (untracked(resizing)) resizing.set(false);
    cancelLiveZoom();
    cancelPan();
    cancelPendingScroll();
    const curPane = pane();
    const page = currentPage();
    const nextZoom = fitZoom(list, effectiveWidth(), reader);
    if (nextZoom === 0) return;
    autoFit = true;
    const oldMaxScroll = currentMaxScroll();
    const tp = topPadFor(list, nextZoom, curPane.height, hasHud(), reader);
    const nextScrollY = clampScroll(list, nextZoom, topFor(list, nextZoom, page, tp, reader), curPane.height);
    batch(() => {
      zoom.set(nextZoom);
      panX.set(0);
      scrollY.set(nextScrollY);
    });
    commitScroll(nextScrollY, oldMaxScroll, Math.max(0, heightFor(list, nextZoom, curPane.height, hasHud(), reader) - curPane.height));
  }

  // Preview the Inspector drawer inset via GPU compositor transform during the drawer slide,
  // then commit layout + rasterization once after the slide settles (zero mid-slide reflow).
  let lastInset = untracked(inset);
  effect(() => {
    const nextInset = inset();
    if (nextInset === lastInset) return;
    lastInset = nextInset;
    untracked(() => {
      const list = pages();
      const curPane = pendingPane ?? pane();
      const curZoom = zoom();
      if (list.length === 0 || curPane.width <= 0 || curZoom <= 0) {
        lastCommittedInset = nextInset;
        return;
      }
      if (!dragging() && !isLiveZooming()) {
        pendingPane = curPane;
        if (!resizing()) resizing.set(true);
        applyResizePreview(curPane.width, curPane.height, nextInset);
        clearTimeout(resizeTimer);
        resizeTimer = setTimeout(commitResize, 220);
      } else {
        lastCommittedInset = nextInset;
      }
    });
  });

  function goPage(index: number, animated = true) {
    const list = pages();
    const z = zoom();
    if (list.length === 0 || z === 0) return;
    cancelLiveZoom();
    cancelPan();
    cancelPendingScroll();
    const i = Math.max(0, Math.min(list.length - 1, index));
    const curPaneH = pane().height;
    const tp = topPadFor(list, z, curPaneH, hasHud());
    const y = clampScroll(list, z, topFor(list, z, i, tp), curPaneH);
    if (!animated) scrollY.set(y);
    scrollTo(y, animated);
  }

  function scrollToLocation(page: number, yPt: number, animated = true) {
    const list = pages();
    const z = zoom();
    if (list.length === 0 || z === 0) return;
    cancelLiveZoom();
    cancelPan();
    cancelPendingScroll();
    const i = Math.max(0, Math.min(list.length - 1, page));
    const curPaneH = pane().height;
    const tp = topPadFor(list, z, curPaneH, hasHud());
    const pageTop = pageYFor(list, z, i, tp);
    const rawY = pageTop + yPt * z - curPaneH * 0.3;
    const y = clampScroll(list, z, rawY, curPaneH);
    if (!animated) scrollY.set(y);
    scrollTo(y, animated);
  }

  const counts = computed(() => diagnosticCounts(diagnostics()));
  const flagged = computed(() => diagnostics().filter((d) => d.severity === "error" || d.severity === "warning"));
  const hudOpen = signal(false);
  const hudPointerInside = signal(false);
  const hudVisible = signal(true);
  let hudFadeTimer: ReturnType<typeof setTimeout> | undefined;

  function clearHudFadeTimer() {
    if (hudFadeTimer !== undefined) {
      clearTimeout(hudFadeTimer);
      hudFadeTimer = undefined;
    }
  }

  function scheduleHudFade() {
    clearHudFadeTimer();
    if (untracked(hudPointerInside) || untracked(hudOpen)) return;
    hudFadeTimer = setTimeout(() => {
      hudFadeTimer = undefined;
      if (!untracked(hudPointerInside) && !untracked(hudOpen)) {
        hudVisible.set(false);
      }
    }, HUD_FADE_DELAY_MS);
  }

  function wakeHud() {
    clearHudFadeTimer();
    if (!untracked(hudVisible)) hudVisible.set(true);
    if (!untracked(hudPointerInside) && !untracked(hudOpen)) {
      scheduleHudFade();
    }
  }

  effect(() => {
    if (hudOpen()) {
      clearHudFadeTimer();
      hudVisible.set(true);
    } else if (!untracked(hudPointerInside)) {
      scheduleHudFade();
    }
  });
  cleanup(() => clearHudFadeTimer());

  props.controller({
    compile,
    lastCompileMs: () => lastCompileDurationMs,
    jumpTo(label: string) {
      const start = lastStarts.find((x) => x.label === label);
      if (start && shownKey === key() && zoom() > 0) {
        goPage(start.page, true);
        return;
      }
      jumpTo = label;
    },
    goPage(index: number, animated = true) {
      wakeHud();
      goPage(index, animated);
    },
    scrollToLocation,
    zoomBy: (factor: number) => {
      if (isReader() && !hasHud()) return;
      wakeHud();
      traceInteraction("preview.zoom_step", () =>
        zoomWheel(factor, { x: effectiveWidth() / 2, y: pane().height / 2 }),
      );
    },
    fitWidth() {
      wakeHud();
      fitWidth();
    },
    closeHud() {
      if (!hudOpen()) return false;
      hudOpen.set(false);
      return true;
    },
  });

  // Hide HUD smoothly on narrow panes when the Inspector drawer is open so it is never clipped,
  // or after pointer leaves the preview area for 1.5s.
  const hudClipped = computed(() => inset() > 0 && pane().width > 0 && availableWidth() < 320);
  const hudShown = computed(() => !hudClipped() && (hudVisible() || hudOpen()));

  const preflightLabel = () => {
    const c = counts();
    if (c.errors > 0 && c.warnings > 0) return t("preview.errorsAndWarnings", { errors: c.errors, warnings: c.warnings });
    if (c.errors > 0) return t("preview.errorsOnly", { count: c.errors });
    return t("preview.warningsOnly", { count: c.warnings });
  };

  return (
    <View
      ref={(r) => (paneView = r)}
      style={{ flex: 1, overflow: "hidden" }}
      class="bg-sidebar"
      onMouseEnter={() => {
        hudPointerInside.set(true);
        clearHudFadeTimer();
        hudVisible.set(true);
      }}
      onMouseLeave={() => {
        hudPointerInside.set(false);
        scheduleHudFade();
      }}
      onLayout={(e) => {
        const prev = untracked(pane);
        const w = e.bounds.size.width;
        const h = e.bounds.size.height;
        const moved = prev.width > 0 && (Math.abs(prev.width - w) > 0.5 || Math.abs(prev.height - h) > 0.5);
        const list = untracked(pages);
        const curZoom = untracked(zoom);
        // Continuous split/window resize: drive the page stack purely via GPU compositor
        // `resizeTransform` with zero per-frame layout reflow, `scrollTo`, `measure`, or
        // rasterization, then commit layout + crisp tiles once 120ms after release.
        if (moved && !needsFit && list.length > 0 && curZoom > 0 && !untracked(dragging) && !isLiveZoomingUntracked()) {
          pendingPane = { width: w, height: h };
          if (!untracked(resizing)) resizing.set(true);
          applyResizePreview(w, h, untracked(inset));
          clearTimeout(resizeTimer);
          resizeTimer = setTimeout(commitResize, 120);
          return;
        }
        pane.set({ width: w, height: h });
        if (!moved) {
          paneView?.measure().then((m) => {
            if (m) paneOrigin = m.pagePosition;
          });
        } else {
          resizing.set(true);
          clearTimeout(resizeTimer);
          resizeTimer = setTimeout(commitResize, 120);
        }
        if (needsFit) {
          fit();
          return;
        }
        if (list.length === 0 || w <= 0) return;
        if (curZoom > 0) {
          const newMaxScroll = Math.max(0, heightFor(list, curZoom, h, hasHud(), isReader()) - h);
          if (untracked(scrollY) > newMaxScroll + 0.5) {
            scrollY.set(newMaxScroll);
            scrollTo(newMaxScroll);
          }
        }
      }}
    >
      {/* Single-viewport Vello GPU surface: mounted only while active so inactive tabs release GPU buffers. */}
      <If when={gpuAllowed && isActive()}>
        <GpuPreviewSurface
          docKey={key() ?? ""}
          zoom={gpuCamera().zoom}
          scrollY={gpuCamera().scrollY}
          panX={gpuCamera().panX}
          topPad={gpuCamera().topPad}
          gap={gpuCamera().gap}
          dark={colorScheme() === "dark"}
          revision={gpuRevision()}
          onReady={() => {
            if (!untracked(gpuReady)) {
              gpuReady.set(true);
            }
          }}
          style={{
            position: "absolute",
            top: 0,
            left: 0,
            right: 0,
            bottom: 0,
            pointerEvents: "none",
          }}
        />
      </If>
      <Scroll
        ref={(r) => (scroll = r)}
        style={{ flex: 1 }}
        smoothWheel={spatialEnabled()}
        onScrollDragStart={() => {
          cancelPanMotion();
          cancelPendingScroll();
        }}
        onScroll={(e) => {
          wakeHud();
          lastNativeScrollY = e.offset.y;
          if (e.contentSize.height > 0) contentHeightLaidOut = e.contentSize.height;
          if (isLiveZoomingUntracked()) {
            // Ignore passive scroll-clamping notifications while a zoom gesture is active.
            return;
          }
          if (pendingScroll) {
            if (Math.abs(e.offset.y - pendingScroll.y) <= 1.5) {
              cancelPendingScroll();
              scrollY.set(e.offset.y);
              return;
            }
            if (
              e.contentSize.height < pendingScroll.minContentHeight - 1 ||
              Math.abs(e.offset.y - pendingScroll.fromY) <= 1.5
            ) {
              // Ignore stale or pre-relayout clamped offsets until `scrollTo` lands.
              return;
            }
            cancelPendingScroll();
          }
          scrollY.set(e.offset.y);
        }}
      >
        <View
          panActivation={canPanX() ? undefined : { activeOffsetX: 10 }}
          onLayout={(e) => {
            const h = e.bounds.size.height;
            if (h > 0) contentHeightLaidOut = h;
            if (pendingScroll && h >= pendingScroll.minContentHeight - 1) {
              scrollTo(pendingScroll.y);
            }
          }}
          onWheel={(e) => {
            cancelPendingScroll();
            wakeHud();
            if (isReader() && !hasHud()) return;
            if (e.modifiers.control) {
              cancelPanMotion();
              if (e.deltaMode === "lines") {
                zoomWheel(Math.pow(1.15, -e.delta.y), viewportAt(e.pagePosition));
              } else {
                // Smooth pixel wheel / touchpad Ctrl+scroll: 1:1 direct scaling with calm sensitivity.
                const factor = Math.exp(-e.delta.y / 180);
                zoomDirect(factor, viewportAt(e.pagePosition), 150);
              }
            } else {
              if (isLiveZoomingUntracked()) commitZoom();
              const { moveX, moveY, discrete } = resolvePanWheelDelta(e.delta, e.deltaMode, e.modifiers.shift);
              if (moveX === 0 && moveY === 0) return;
              if (discrete) {
                clearTimeout(panWheelIdleTimer);
                panWheelIdleTimer = undefined;
                glidePanBy(moveX, moveY);
              } else {
                // Touchpad precision 2D pan: 1:1 live response + native-feel exponential release momentum.
                if (panGlideRaf !== undefined) {
                  cancelAnimationFrame(panGlideRaf);
                  panGlideRaf = undefined;
                }
                panGlideTarget = null;
                const { movedX, movedY } = applyPanDelta(moveX, moveY);
                const now = Date.now();
                const dt = panWheelLastTime > 0 ? now - panWheelLastTime : 0;
                panWheelLastTime = now;
                if (dt > 0 && dt < 80) {
                  const clampedDt = Math.max(4, dt);
                  panVel = {
                    vx: panVel.vx * 0.45 + (movedX / clampedDt) * 0.55,
                    vy: panVel.vy * 0.45 + (movedY / clampedDt) * 0.55,
                  };
                } else {
                  panVel = { vx: movedX / 16, vy: movedY / 16 };
                }
                clearTimeout(panWheelIdleTimer);
                panWheelIdleTimer = setTimeout(() => {
                  panWheelIdleTimer = undefined;
                  const vx = panVel.vx;
                  const vy = panVel.vy;
                  panWheelLastTime = 0;
                  if (Math.hypot(vx, vy) > 0.08) {
                    startPanInertia(vx, vy);
                  } else {
                    panVel = { vx: 0, vy: 0 };
                    scheduleColdStartSnapshot();
                  }
                }, 55);
              }
            }
          }}
          onPinch={(e) => {
            if (isReader() && !hasHud()) return;
            cancelPanMotion();
            wakeHud();
            zoomPinch(e.delta, e.phase, viewportAt(e.pagePosition));
          }}
          onMouseMove={(e) => {
            if (isReader()) return;
            if (e.pressedButton !== "left" || e.modifiers.control) {
              if (dragStart || dragging()) commitPan(false);
              return;
            }
            cancelPanMotion();
            cancelPendingScroll();
            if (isLiveZoomingUntracked()) commitZoom();
            const now = Date.now();
            if (!dragStart) {
              dragStart = {
                x: e.pagePosition.x,
                y: e.pagePosition.y,
                startLeft: left(),
                startScrollY: scrollY(),
                lastX: e.pagePosition.x,
                lastY: e.pagePosition.y,
                lastTime: now,
                vx: 0,
                vy: 0,
              };
              return;
            }
            const rawDx = e.pagePosition.x - dragStart.x;
            const rawDy = e.pagePosition.y - dragStart.y;
            if (!dragging() && Math.hypot(rawDx, rawDy) < 2) return;
            const dt = now - dragStart.lastTime;
            if (dt > 0 && dt < 80) {
              const stepDt = Math.max(4, dt);
              const instVx = (e.pagePosition.x - dragStart.lastX) / stepDt;
              const instVy = (e.pagePosition.y - dragStart.lastY) / stepDt;
              dragStart.vx = dragStart.vx * 0.45 + instVx * 0.55;
              dragStart.vy = dragStart.vy * 0.45 + instVy * 0.55;
            } else if (dt >= 80) {
              dragStart.vx = 0;
              dragStart.vy = 0;
            }
            dragStart.lastX = e.pagePosition.x;
            dragStart.lastY = e.pagePosition.y;
            dragStart.lastTime = now;
            const clamped = clampPanDrag(pages(), zoom(), dragStart.startLeft, dragStart.startScrollY, rawDx, rawDy, cameraOpts());
            batch(() => {
              dragging.set(true);
              panOffset.set({ dx: clamped.dx, dy: clamped.dy });
            });
          }}
          onMouseUp={() => {
            if (isReader()) return;
            commitPan(true);
          }}
          onMouseLeave={() => {
            if (isReader()) return;
            commitPan(false);
          }}
          style={{
            paddingTop: topPad(),
            paddingBottom: bottomPad(),
            gap: pageGap(zoom(), isReader()),
            opacity: zoom() === 0 ? 0 : 1,
            transform: gpuActive() ? "none" : liveTransform(),
            transformOrigin: "0 0",
            cursor: isReader() ? "default" : dragging() ? "grabbing" : zoom() > 0 ? "grab" : "default",
          }}
        >
          <Each of={pages()} key="index">
            {(page) => {
              const dark = () => colorScheme() === "dark";
              const onGpu = () => gpuActive();
              return (
                <View
                  style={{
                    width: page().width * zoom(),
                    height: page().height * zoom(),
                    transform: onGpu() ? "none" : `translateX(${left()}px)`,
                    backgroundColor: onGpu() ? "transparent" : "#ffffff",
                    borderWidth: onGpu() ? 0 : 1,
                    borderColor: dark() ? "rgba(0,0,0,0.45)" : "rgba(0,0,0,0.06)",
                    boxShadow: onGpu()
                      ? "none"
                      : dark()
                        ? "0 4px 18px rgba(0,0,0,0.55)"
                        : "0 2px 8px rgba(0,0,0,0.08)",
                    overflow: "hidden",
                  }}
                >
                  <If when={!onGpu()}>
                    <PageImage layers={page().layers} style={{ width: "100%", height: "100%" }} />
                  </If>
                </View>
              );
            }}
          </Each>
        </View>
      </Scroll>

      {/* Initial compile >150 ms loading indicator */}
      <If when={pages().length === 0 && !failure() && !!key()}>
        <PageLoading active={true} style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, pointerEvents: "none" }} />
      </If>

      {/* Typesetting failure overlay */}
      <If when={pages().length === 0 ? failure() : undefined}>
        {(f) => {
          const detailParts = [
            f().file ? `${f().file}${f().line ? `:${f().line}` : ""}` : undefined,
            f().message || undefined,
          ].filter(Boolean);
          const openContainingFolder = async () => {
            const file = f().file;
            const root = info().root;
            if (file) {
              const res = await preview.revealInFolder(file);
              if (res.ok) return;
            }
            if (root) {
              await preview.revealInFolder(root);
            }
          };
          return (
            <View style={{ position: "absolute", top: 0, left: 0, right: 0, bottom: 0, alignItems: "center", justifyContent: "center", padding: SPACE[32] }}>
              <ErrorDisplay
                align="center"
                error={{
                  code: "preview_compile_failed",
                  error: detailParts.join("\n") || undefined,
                }}
                action={
                  info().root ? (
                    <Btn
                      size="sm"
                      variant="ghost"
                      icon="folderOpen"
                      label={t("error.openContainingFolder")}
                      onPress={() => void openContainingFolder()}
                    />
                  ) : undefined
                }
              />
            </View>
          );
        }}
      </If>

      {/* Unified floating HUD capsule */}
      <If when={hasHud()}>
        <PreviewHud
          visible={hudShown()}
          inset={inset()}
          zoomPercent={(() => {
            const z = liveGpu()?.zoom ?? zoom() * live().k * resizeTransform().k;
            return z > 0 ? Math.round(z * 100) : undefined;
          })()}
          canZoomOut={(liveGpu()?.zoom ?? zoom()) > MIN_ZOOM + 0.001}
          canZoomIn={(liveGpu()?.zoom ?? zoom()) > 0 && (liveGpu()?.zoom ?? zoom()) < MAX_ZOOM - 0.001}
          canFitWidth={zoom() > 0}
          pageIndex={currentPage()}
          pageCount={pages().length}
          flagged={flagged()}
          errorCount={counts().errors}
          preflightLabel={preflightLabel()}
          preflightOpen={hudOpen()}
          onPreflightOpenChange={(open) => hudOpen.set(open)}
          onZoomOut={() => {
            wakeHud();
            zoomWheel(1 / 1.25, { x: effectiveWidth() / 2, y: pane().height / 2 });
          }}
          onZoomIn={() => {
            wakeHud();
            zoomWheel(1.25, { x: effectiveWidth() / 2, y: pane().height / 2 });
          }}
          onFitWidth={() => {
            wakeHud();
            fitWidth();
          }}
          onPrevPage={() => {
            wakeHud();
            goPage(currentPage() - 1);
          }}
          onNextPage={() => {
            wakeHud();
            goPage(currentPage() + 1);
          }}
          onSelectDiagnostic={(d) => {
            hudOpen.set(false);
            if (d.page != null && !d.file) goPage(d.page);
            else props.onDiagnostic?.(d);
          }}
        />
      </If>
    </View>
  );
}

/** Unified floating preview HUD capsule shared across Studio, Contests, and TRD previews (Phase 8E-Craft D-9). */
export function PreviewHud(props: {
  visible: boolean;
  inset: number;
  zoomPercent: number | undefined;
  canZoomOut: boolean;
  canZoomIn: boolean;
  canFitWidth: boolean;
  pageIndex: number;
  pageCount: number;
  flagged: readonly PreviewDiagnostic[];
  errorCount: number;
  preflightLabel: string;
  preflightOpen: boolean;
  onPreflightOpenChange: (open: boolean) => void;
  onZoomOut: () => void;
  onZoomIn: () => void;
  onFitWidth: () => void;
  onPrevPage: () => void;
  onNextPage: () => void;
  onSelectDiagnostic: (d: PreviewDiagnostic) => void;
}) {
  const hudPlacement = signal<AnchorPlacement>("top");
  return (
    <View
      testID="preview-hud"
      style={{
        position: "absolute",
        left: 0,
        right: 0,
        bottom: 16,
        alignItems: "center",
        pointerEvents: props.visible ? "box-none" : "none",
        opacity: props.visible ? 1 : 0,
        transform: `translateX(${-props.inset / 2}px)`,
        ...panelTransition(),
      }}
    >
      <View
        style={{
          height: CONTROL.lg,
          flexDirection: "row",
          alignItems: "center",
          borderRadius: RADIUS.full,
          borderWidth: 1,
          paddingLeft: SPACE[4],
          paddingRight: SPACE[4],
          backdropFilter: "blur(12px)",
          boxShadow: popoverShadow(),
        }}
        class="bg-popover/85 border-input/80"
      >
        {/* Zoom group: always includes − / % / + / 适合宽度 */}
        <HudButton
          testID="preview-zoom-out"
          icon="minus"
          disabled={!props.canZoomOut}
          onPress={props.onZoomOut}
          tooltip={tip(t("preview.zoomOut"), "mod+minus")}
        />
        <Text
          style={{ minWidth: 48, textAlign: "center", fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
          class="text-secondary-foreground"
        >
          {props.zoomPercent !== undefined ? `${props.zoomPercent}%` : "–"}
        </Text>
        <HudButton
          testID="preview-zoom-in"
          icon="plus"
          disabled={!props.canZoomIn}
          onPress={props.onZoomIn}
          tooltip={tip(t("preview.zoomIn"), "mod+plus")}
        />
        <View
          testID="preview-fit-width"
          disabled={!props.canFitWidth}
          onPress={() => props.canFitWidth && props.onFitWidth()}
          tooltip={tip(t("preview.fitWidth"), "mod+0")}
          class={props.canFitWidth ? `hover:bg-accent active:bg-accent ${FOCUS_RING}` : ""}
          style={{
            height: CONTROL.sm,
            paddingLeft: SPACE[8],
            paddingRight: SPACE[8],
            borderRadius: RADIUS.full,
            alignItems: "center",
            justifyContent: "center",
            opacity: props.canFitWidth ? 1 : 0.35,
            ...colorTransition(),
          }}
        >
          <Text style={{ fontSize: FONT_SIZE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
            {t("preview.fitWidth")}
          </Text>
        </View>

        <View style={{ width: 1, height: 14, marginLeft: SPACE[4], marginRight: SPACE[4] }} class="bg-border" />

        {/* Page group */}
        <HudButton
          testID="preview-prev-page"
          icon="chevronLeft"
          disabled={props.pageCount === 0 || props.pageIndex <= 0}
          onPress={props.onPrevPage}
          tooltip={tip(t("preview.prevPage"))}
        />
        <Text style={{ minWidth: 44, textAlign: "center", fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
          {props.pageCount > 0 ? `${props.pageIndex + 1} / ${props.pageCount}` : "–"}
        </Text>
        <HudButton
          testID="preview-next-page"
          icon="chevronRight"
          disabled={props.pageCount === 0 || props.pageIndex >= props.pageCount - 1}
          onPress={props.onNextPage}
          tooltip={tip(t("preview.nextPage"))}
        />

        {/* Preflight diagnostics (hidden when there are no issues) */}
        <If when={props.flagged.length > 0}>
          <View style={{ width: 1, height: 14, marginLeft: SPACE[4], marginRight: SPACE[4] }} class="bg-border" />
          <Popover
            open={props.preflightOpen}
            onOpenChange={(e) => props.onPreflightOpenChange(e.open)}
            placement="top"
            offset={8}
            onPosition={(e) => hudPlacement.set(e.placement)}
            onClose={() => hudPlacement.set("top")}
            popupClass="bg-popover border border-border p-1.5"
            popupStyle={{
              borderRadius: RADIUS.lg,
              width: 360,
              maxHeight: 320,
              boxShadow: popoverShadow(),
              transformOrigin: anchorOrigin(hudPlacement(), "center"),
              opacity: 1,
              transform: overlayTransform(true),
              ...overlayTransition(true),
            }}
            popupStartingStyle={popupStartingStyle()}
            popupEndingStyle={popupEndingStyle()}
            trigger={
              <View
                testID="preflight-badge"
                style={{
                  height: CONTROL.sm,
                  paddingLeft: SPACE[8],
                  paddingRight: SPACE[8],
                  borderRadius: RADIUS.full,
                  flexDirection: "row",
                  alignItems: "center",
                  gap: SPACE[4],
                  ...colorTransition(),
                }}
                class={`hover:bg-accent active:bg-accent ${FOCUS_RING}`}
              >
                <View style={{ width: 6, height: 6, borderRadius: RADIUS.xs, flexShrink: 0 }} class={props.errorCount > 0 ? "bg-destructive" : "bg-chart-4"} />
                <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }} class={props.errorCount > 0 ? "text-destructive" : "text-chart-4"}>
                  {props.preflightLabel}
                </Text>
              </View>
            }
          >
            <Scroll style={{ maxHeight: 308 }}>
              <Each of={props.flagged} key={(_, i) => String(i)}>
                {(d) => (
                  <View
                    onPress={() => props.onSelectDiagnostic(d())}
                    class={`hover:bg-accent active:bg-accent ${FOCUS_RING}`}
                    style={{ paddingTop: SPACE[6], paddingBottom: SPACE[6], paddingLeft: SPACE[8], paddingRight: SPACE[8], borderRadius: RADIUS.sm, gap: SPACE[2] }}
                  >
                    <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[6] }}>
                      <View style={{ width: 6, height: 6, borderRadius: RADIUS.xs, flexShrink: 0 }} class={d().severity === "error" ? "bg-destructive" : "bg-chart-4"} />
                      <TruncText style={{ numberOfLines: 2, textOverflow: "ellipsis", flex: 1, minWidth: 0, fontSize: FONT_SIZE.caption }} class="text-foreground">
                        {d().message}
                      </TruncText>
                    </View>
                    <If when={Boolean(d().file || d().page != null)}>
                      <Text style={{ fontSize: FONT_SIZE.caption, marginLeft: SPACE[12], fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
                        {d().file ? `${d().file}${d().line ? `:${d().line}` : ""}` : t("preview.pageNumber", { page: d().page! + 1 })}
                      </Text>
                    </If>
                  </View>
                )}
              </Each>
            </Scroll>
          </Popover>
        </If>
      </View>
    </View>
  );
}

function HudButton(props: { icon: IconName; onPress: () => void; disabled?: boolean; tooltip?: any; testID?: string }) {
  return (
    <View
      testID={props.testID}
      disabled={props.disabled}
      onPress={() => !props.disabled && props.onPress()}
      tooltip={props.tooltip}
      class={props.disabled ? "" : `hover:bg-accent active:bg-accent ${FOCUS_RING}`}
      style={{
        width: 24,
        height: CONTROL.sm,
        borderRadius: RADIUS.full,
        alignItems: "center",
        justifyContent: "center",
        opacity: props.disabled ? 0.35 : 1,
        ...colorTransition(),
      }}
    >
      <Icon name={props.icon} size="sm" />
    </View>
  );
}
