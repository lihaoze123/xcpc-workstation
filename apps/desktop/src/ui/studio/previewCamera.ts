// Pure camera geometry for PreviewCanvas: anchor-preserving zoom across clamped
// page gaps & dynamic top padding, plus real-time clamped drag panning.
// Guarantees 0px jump between the final frame of a live gesture and commit.

import { GAP, leftFor, MAX_ZOOM, MIN_ZOOM, type PageSize } from "../logic";
import { SPACE } from "../tokens";

export const TOP_PAD = 28; // breathing room above page 1 when content overflows vertically
export const BOTTOM_HUD_PAD = 76; // clears the floating HUD capsule (bottom 16 + height 32 + 28 breathing room; >= 64px)
export const BOTTOM_NO_HUD_PAD = 28;
export const FIT_SIDE_PAD = 36; // comfortable horizontal margin for fit-to-width
export const MAX_FIT_ZOOM = 1.25; // crisp and generous without blowing up on ultrawide monitors
export const READER_SIDE_PAD = SPACE[16]; // §8.1 reader mode: 16pt left/right margin
export const READER_PAGE_GAP = SPACE[12]; // §8.1 reader mode: 12pt vertical gap between pages
export const READER_VERT_PAD = SPACE[16]; // §8.1 reader mode: 16pt top/bottom breathing room

export interface CameraLayoutOpts {
  effectiveWidth: number;
  paneHeight: number;
  hasHud: boolean;
  reader: boolean;
}

export interface LiveGpuCamera {
  zoom: number;
  panX: number;
  scrollY: number;
  topPad: number;
  gap: number;
}

/** Clamped visual gap between pages so extreme zoom levels never stretch or collapse spacing. */
export function pageGap(z: number, reader = false): number {
  if (reader) return READER_PAGE_GAP;
  if (z <= 0) return GAP;
  return Math.max(10, Math.min(32, GAP * z));
}

/** Generous fit-to-width zoom with comfortable side margins and a sensible upper bound. */
export function fitZoom(list: readonly { width: number }[], paneWidth: number, reader = false): number {
  if (list.length === 0 || paneWidth <= 0) return 0;
  if (reader) {
    // Same 125% cap as the studio: wider panes center the page instead of enlarging it.
    const raw = (paneWidth - 2 * READER_SIDE_PAD) / list[0].width;
    return Math.min(MAX_FIT_ZOOM, Math.max(MIN_ZOOM, raw));
  }
  const pad = Math.min(FIT_SIDE_PAD, Math.max(GAP, paneWidth * 0.06));
  const raw = (paneWidth - 2 * pad) / list[0].width;
  return Math.min(MAX_FIT_ZOOM, Math.max(MIN_ZOOM, raw));
}

export function pageLeftFor(pageWidth: number, z: number, paneWidth: number, curPanX: number, reader = false): number {
  if (reader) {
    return Math.max(0, (paneWidth - pageWidth * z) / 2);
  }
  return leftFor(pageWidth, z, paneWidth, curPanX);
}

export function bottomPadFor(hasHud: boolean, reader = false): number {
  if (hasHud) return BOTTOM_HUD_PAD;
  return reader ? READER_VERT_PAD : BOTTOM_NO_HUD_PAD;
}

/** Pure height of the page stack (all pages plus gaps between them, excluding top/bottom padding). */
export function stackHeight(list: readonly { height: number }[], z: number, reader = false): number {
  if (list.length === 0 || z <= 0) return 0;
  const g = pageGap(z, reader);
  let h = 0;
  for (let i = 0; i < list.length; i++) {
    h += list[i].height * z;
    if (i > 0) h += g;
  }
  return h;
}

/**
 * Top padding of the page column: vertically centers the stack when shorter than the viewport
 * (while still clearing the bottom HUD without introducing a spurious scrollbar), otherwise
 * keeps a comfortable `TOP_PAD` breathing margin.
 */
export function topPadFor(list: readonly { height: number }[], z: number, paneHeight: number, hasHud: boolean, reader = false): number {
  if (reader) return READER_VERT_PAD;
  if (list.length === 0 || z <= 0 || paneHeight <= 0) return TOP_PAD;
  const sh = stackHeight(list, z, false);
  const minBottom = bottomPadFor(hasHud, false);
  const room = paneHeight - sh;
  if (room <= TOP_PAD + minBottom) return TOP_PAD;
  const centered = Math.floor(room / 2);
  return Math.max(TOP_PAD, Math.min(centered, room - minBottom));
}

export function heightFor(list: readonly { height: number }[], z: number, paneHeight: number, hasHud: boolean, reader = false): number {
  if (list.length === 0 || z <= 0) return 0;
  return topPadFor(list, z, paneHeight, hasHud, reader) + stackHeight(list, z, reader) + bottomPadFor(hasHud, reader);
}

export function maxScrollFor(list: readonly { height: number }[], z: number, paneHeight: number, hasHud: boolean, reader = false): number {
  return Math.max(0, heightFor(list, z, paneHeight, hasHud, reader) - paneHeight);
}

/** Y offset of page `index`'s top edge in scroll-content coordinates. */
export function pageYFor(list: readonly { height: number }[], z: number, index: number, topPad: number, reader = false): number {
  const g = pageGap(z, reader);
  let y = topPad;
  for (let i = 0; i < index && i < list.length; i++) {
    y += list[i].height * z + g;
  }
  return y;
}

/** Target `scrollY` to jump to page `index`. */
export function topFor(list: readonly { height: number }[], z: number, index: number, topPad: number, reader = false): number {
  if (index <= 0) return 0;
  return Math.max(0, pageYFor(list, z, index, topPad, reader) - pageGap(z, reader));
}

export function pageIndexAt(
  list: readonly { height: number }[],
  z: number,
  scrollY: number,
  paneHeight: number,
  topPad: number,
  reader = false,
): number {
  if (list.length === 0 || z <= 0) return 0;
  const g = pageGap(z, reader);
  const mid = scrollY + paneHeight / 3;
  let y = topPad;
  for (let i = 0; i < list.length; i++) {
    y += list[i].height * z + g;
    if (mid < y) return i;
  }
  return list.length - 1;
}

type DocAnchor =
  | { kind: "page"; page: number; ptY: number }
  | { kind: "gap"; afterPage: number; frac: number };

function docAnchorAt(
  list: readonly PageSize[],
  z: number,
  scrollY: number,
  topPad: number,
  screenY: number,
  reader: boolean,
): DocAnchor {
  const yDoc = scrollY + screenY;
  const g = pageGap(z, reader);
  let y = topPad;
  for (let i = 0; i < list.length; i++) {
    const h = list[i].height * z;
    if (i === 0 && yDoc < y) {
      return { kind: "page", page: 0, ptY: (yDoc - y) / z };
    }
    if (yDoc <= y + h || i === list.length - 1) {
      return { kind: "page", page: i, ptY: (yDoc - y) / z };
    }
    if (yDoc < y + h + g) {
      return { kind: "gap", afterPage: i, frac: g > 0 ? (yDoc - (y + h)) / g : 0 };
    }
    y += h + g;
  }
  return { kind: "page", page: 0, ptY: 0 };
}

function docYForAnchor(
  list: readonly PageSize[],
  z: number,
  topPad: number,
  anchor: DocAnchor,
  reader: boolean,
): number {
  if (anchor.kind === "page") {
    return pageYFor(list, z, anchor.page, topPad, reader) + anchor.ptY * z;
  }
  const g = pageGap(z, reader);
  return pageYFor(list, z, anchor.afterPage, topPad, reader) + list[anchor.afterPage].height * z + anchor.frac * g;
}

/**
 * Computes the exact camera at `nextZoom` that keeps the document point under
 * viewport coordinate `at` stationary — accounting for clamped `pageGap`,
 * dynamic `topPad`, horizontal centering, and valid scroll bounds.
 */
export function zoomCameraAroundPoint(
  list: readonly PageSize[],
  cur: LiveGpuCamera,
  rawNextZoom: number,
  at: { x: number; y: number },
  opts: CameraLayoutOpts,
): LiveGpuCamera {
  const nextZoom = Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, rawNextZoom));
  const nextTopPad = topPadFor(list, nextZoom, opts.paneHeight, opts.hasHud, opts.reader);
  const nextGap = pageGap(nextZoom, opts.reader);
  if (list.length === 0 || cur.zoom <= 0) {
    return {
      zoom: nextZoom,
      panX: cur.panX,
      scrollY: cur.scrollY,
      topPad: nextTopPad,
      gap: nextGap,
    };
  }

  const ratio = nextZoom / cur.zoom;
  const rawLeft = at.x - (at.x - cur.panX) * ratio;
  const nextPanX = pageLeftFor(list[0].width, nextZoom, opts.effectiveWidth, rawLeft, opts.reader);

  const anchor = docAnchorAt(list, cur.zoom, cur.scrollY, cur.topPad, at.y, opts.reader);
  const nextDocY = docYForAnchor(list, nextZoom, nextTopPad, anchor, opts.reader);
  const nextMaxScroll = maxScrollFor(list, nextZoom, opts.paneHeight, opts.hasHud, opts.reader);
  const nextScrollY = Math.min(nextMaxScroll, Math.max(0, nextDocY - at.y));

  return {
    zoom: nextZoom,
    panX: nextPanX,
    scrollY: nextScrollY,
    topPad: nextTopPad,
    gap: nextGap,
  };
}

/**
 * Computes clamped live drag-pan offsets `(dx, dy)` and resulting camera coordinates
 * so dragging never pulls the page past valid horizontal/vertical bounds and never snaps back on release.
 */
export function clampPanDrag(
  list: readonly PageSize[],
  z: number,
  startLeft: number,
  startScrollY: number,
  rawDx: number,
  rawDy: number,
  opts: CameraLayoutOpts,
): { dx: number; dy: number; panX: number; scrollY: number } {
  if (list.length === 0 || z <= 0) {
    return { dx: 0, dy: 0, panX: startLeft, scrollY: startScrollY };
  }
  const nextPanX = pageLeftFor(list[0].width, z, opts.effectiveWidth, startLeft + rawDx, opts.reader);
  const maxS = maxScrollFor(list, z, opts.paneHeight, opts.hasHud, opts.reader);
  const nextScrollY = Math.min(maxS, Math.max(0, startScrollY - rawDy));
  return {
    dx: nextPanX - startLeft,
    dy: startScrollY - nextScrollY,
    panX: nextPanX,
    scrollY: nextScrollY,
  };
}

/**
 * Resolves a non-Ctrl wheel event into content displacement `(moveX, moveY)` in points:
 * positive `moveX` moves content right (panX increases), positive `moveY` scrolls down (scrollY increases).
 * Supports Shift+vertical mouse wheel for horizontal scrolling.
 */
export function resolvePanWheelDelta(
  delta: { x: number; y: number },
  deltaMode: "lines" | "points",
  shift: boolean,
): { moveX: number; moveY: number; discrete: boolean } {
  const discrete = deltaMode === "lines";
  const scale = discrete ? 64 : 1;
  if (shift && delta.x === 0 && delta.y !== 0) {
    return { moveX: -delta.y * scale, moveY: 0, discrete };
  }
  return {
    moveX: -delta.x * scale,
    moveY: delta.y * scale,
    discrete,
  };
}

/**
 * Exponential deceleration step matching NSH's UIKit-style scroll physics (`rate` kept per ms).
 * Returns `(dx, dy, nextVx, nextVy)` for a frame of `dtMs`.
 */
export function glideStep2d(
  vx: number,
  vy: number,
  dtMs: number,
  rate = 0.9965,
): { dx: number; dy: number; vx: number; vy: number } {
  const dt = Math.max(0, Math.min(48, dtMs));
  if (dt === 0) return { dx: 0, dy: 0, vx, vy };
  const lnRate = Math.log(rate);
  const k = Math.pow(rate, dt);
  const factor = (k - 1) / lnRate;
  return {
    dx: vx * factor,
    dy: vy * factor,
    vx: vx * k,
    vy: vy * k,
  };
}

