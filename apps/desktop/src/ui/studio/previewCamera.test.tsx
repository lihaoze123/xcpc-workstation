import { describe, expect, test } from "nsh/test";
import { DEFAULT_PAGE } from "../logic";
import {
  clampPanDrag,
  glideStep2d,
  maxScrollFor,
  pageGap,
  pageLeftFor,
  pageYFor,
  resolvePanWheelDelta,
  topPadFor,
  zoomCameraAroundPoint,
  type CameraLayoutOpts,
  type LiveGpuCamera,
} from "./previewCamera";

const THREE_PAGES = [DEFAULT_PAGE, DEFAULT_PAGE, DEFAULT_PAGE];
const OPTS: CameraLayoutOpts = {
  effectiveWidth: 780,
  paneHeight: 920,
  hasHud: true,
  reader: false,
};

function cameraAt(zoom: number, panX: number, scrollY: number): LiveGpuCamera {
  return {
    zoom,
    panX: pageLeftFor(THREE_PAGES[0].width, zoom, OPTS.effectiveWidth, panX, OPTS.reader),
    scrollY,
    topPad: topPadFor(THREE_PAGES, zoom, OPTS.paneHeight, OPTS.hasHud, OPTS.reader),
    gap: pageGap(zoom, OPTS.reader),
  };
}

function expectClose(actual: number, expected: number, eps = 1e-3) {
  expect(Math.abs(actual - expected) <= eps).toBe(true);
}

describe("previewCamera", () => {
  test("preserves exact page-2 cursor anchor from 150% to 2400% across clamped pageGap", () => {
    const start = cameraAt(1.5, -60, 1400);
    const cursor = { x: 420, y: 360 };
    const page2TopBefore = pageYFor(THREE_PAGES, start.zoom, 1, start.topPad, false);
    const pagePtYBefore = (start.scrollY + cursor.y - page2TopBefore) / start.zoom;
    const pagePtXBefore = (cursor.x - start.panX) / start.zoom;

    let cam = start;
    // Simulate 42 incremental pinch frames up to 2400% (well past the 32px gap clamp)
    for (let i = 0; i < 42; i++) {
      cam = zoomCameraAroundPoint(THREE_PAGES, cam, cam.zoom * 1.075, cursor, OPTS);
    }
    expectClose(cam.zoom, 24.0, 1e-5);
    expect(cam.gap).toBe(32);

    const page2TopAfter = pageYFor(THREE_PAGES, cam.zoom, 1, cam.topPad, false);
    const pagePtYAfter = (cam.scrollY + cursor.y - page2TopAfter) / cam.zoom;
    const pagePtXAfter = (cursor.x - cam.panX) / cam.zoom;

    expectClose(pagePtYAfter, pagePtYBefore, 1e-3);
    expectClose(pagePtXAfter, pagePtXBefore, 1e-3);

    // Committing this camera produces bit-for-bit identical geometry (0px jump).
    const committed = cameraAt(cam.zoom, cam.panX, cam.scrollY);
    expectClose(committed.panX, cam.panX, 1e-6);
    expectClose(committed.scrollY, cam.scrollY, 1e-6);
    expect(committed.topPad).toBe(cam.topPad);
    expect(committed.gap).toBe(cam.gap);
  });

  test("smoothly re-centers horizontally and clamps vertically when zooming out to 50%", () => {
    const zoomedIn = cameraAt(4.0, -900, 3200);
    const zoomedOut = zoomCameraAroundPoint(THREE_PAGES, zoomedIn, 0.5, { x: 200, y: 300 }, OPTS);

    const expectedCenteredLeft = (OPTS.effectiveWidth - THREE_PAGES[0].width * 0.5) / 2;
    expectClose(zoomedOut.panX, expectedCenteredLeft, 1e-5);
    expect(zoomedOut.scrollY >= 0).toBe(true);
    expect(
      zoomedOut.scrollY <= maxScrollFor(THREE_PAGES, 0.5, OPTS.paneHeight, OPTS.hasHud, OPTS.reader),
    ).toBe(true);
  });

  test("clamps drag panning live so narrow pages stay centered and edges never snap back", () => {
    // At 100%, 595.28pt fits inside 780pt with >= 2*GAP room -> horizontal drag is locked to center.
    const startLeft = pageLeftFor(THREE_PAGES[0].width, 1.0, OPTS.effectiveWidth, 0, false);
    const narrow = clampPanDrag(THREE_PAGES, 1.0, startLeft, 100, 250, 500, OPTS);
    expect(narrow.dx).toBe(0);
    expectClose(narrow.panX, startLeft, 1e-5);
    expect(narrow.scrollY).toBe(0);
    expect(narrow.dy).toBe(100);

    // At 300%, page overflows horizontally -> horizontal pan moves within [room - GAP, GAP].
    const wideStart = pageLeftFor(THREE_PAGES[0].width, 3.0, OPTS.effectiveWidth, -200, false);
    const wide = clampPanDrag(THREE_PAGES, 3.0, wideStart, 500, 9999, -99999, OPTS);
    expect(wide.panX).toBe(16);
    expectClose(
      wide.scrollY,
      maxScrollFor(THREE_PAGES, 3.0, OPTS.paneHeight, OPTS.hasHud, OPTS.reader),
      1e-5,
    );
  });

  test("maps Shift+wheel to horizontal pan and decays 2D glide velocity smoothly", () => {
    const shifted = resolvePanWheelDelta({ x: 0, y: 1 }, "lines", true);
    expect(shifted.discrete).toBe(true);
    expect(shifted.moveX).toBe(-64);
    expect(shifted.moveY).toBe(0);

    const diagonal = resolvePanWheelDelta({ x: 12, y: -8 }, "points", false);
    expect(diagonal.discrete).toBe(false);
    expect(diagonal.moveX).toBe(-12);
    expect(diagonal.moveY).toBe(-8);

    const step = glideStep2d(1.0, -0.5, 16, 0.9965);
    expect(step.dx > 15 && step.dx < 16).toBe(true);
    expect(step.dy < -7.5 && step.dy > -8).toBe(true);
    expect(step.vx > 0.9 && step.vx < 1.0).toBe(true);
    expect(step.vy < -0.45 && step.vy > -0.5).toBe(true);
  });
});
