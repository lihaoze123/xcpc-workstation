import { describe, expect, test } from "nsh/test";
import type { JsonReportResultJs } from "xcpc-workstation/native";
import {
  absPathToWorkspaceRel,
  clearWorkspaceAssetCache,
  readWorkspaceAsset,
  resolveRelativeWorkspacePath,
  resolveWorkspaceImageSrc,
  setWorkspaceAssetHostOverride,
} from "../workspaceAsset";
import { BLOCK_MAX_HEIGHT, computeImageDimensions, DEFAULT_MAX_WIDTH, STREAM_MAX_HEIGHT } from "./ImageNodeView";

function okReport(payload: unknown): JsonReportResultJs {
  return {
    ok: true,
    reportJson: JSON.stringify(payload),
    markdown: null,
    error: null,
    code: null,
  };
}

function errReport(code: string, error: string): JsonReportResultJs {
  return {
    ok: false,
    reportJson: null,
    markdown: null,
    error,
    code,
  };
}

describe("workspaceAsset path resolution & bridge caching", () => {
  test("resolveRelativeWorkspacePath resolves doc-relative paths and rejects escapes", () => {
    expect(resolveRelativeWorkspacePath("problems/a/statement.md", "assets/example.png")).toBe(
      "problems/a/assets/example.png",
    );
    expect(resolveRelativeWorkspacePath("problems/a/statement.md", "./assets/sub/fig.svg")).toBe(
      "problems/a/assets/sub/fig.svg",
    );
    expect(resolveRelativeWorkspacePath("problems\\a\\statement.md", ".\\assets\\win.png")).toBe(
      "problems/a/assets/win.png",
    );
    expect(resolveRelativeWorkspacePath("statement.md", "assets/root.png")).toBe("assets/root.png");

    // Rejects schemes, absolute paths, and traversal
    expect(resolveRelativeWorkspacePath("problems/a/statement.md", "https://example.com/a.png")).toBeUndefined();
    expect(resolveRelativeWorkspacePath("problems/a/statement.md", "data:image/png;base64,AA==")).toBeUndefined();
    expect(resolveRelativeWorkspacePath("problems/a/statement.md", "/etc/passwd")).toBeUndefined();
    expect(resolveRelativeWorkspacePath("problems/a/statement.md", "../b/assets/x.png")).toBeUndefined();
    expect(resolveRelativeWorkspacePath("problems/a/statement.md", "assets/../secret.png")).toBeUndefined();
    expect(resolveRelativeWorkspacePath("problems/a/statement.md", "   ")).toBeUndefined();
  });

  test("absPathToWorkspaceRel handles POSIX and Windows drive paths safely", () => {
    expect(absPathToWorkspaceRel("/home/user/ws", "/home/user/ws/problems/a/assets/fig.png")).toBe(
      "problems/a/assets/fig.png",
    );
    expect(absPathToWorkspaceRel("/home/user/ws/", "/home/user/ws/.xcpc/cache/thumbs/abc.png")).toBe(
      ".xcpc/cache/thumbs/abc.png",
    );
    expect(
      absPathToWorkspaceRel("C:\\Users\\Alice\\ws", "C:\\Users\\Alice\\ws\\problems\\a\\assets\\fig.png"),
    ).toBe("problems/a/assets/fig.png");
    expect(
      absPathToWorkspaceRel("c:\\Users\\Alice\\ws\\", "C:/Users/Alice/ws/.xcpc/cache/thumbs/abc.png"),
    ).toBe(".xcpc/cache/thumbs/abc.png");

    // Rejects sibling directories with shared prefix or escapes
    expect(absPathToWorkspaceRel("/home/user/ws", "/home/user/ws2/problems/a/fig.png")).toBeUndefined();
    expect(absPathToWorkspaceRel("/home/user/ws", "/etc/passwd")).toBeUndefined();
    expect(absPathToWorkspaceRel("/home/user/ws", "/home/user/ws/problems/../secret.png")).toBeUndefined();
  });

  test("readWorkspaceAsset returns data URI + natural dimensions and caches per epoch", () => {
    let calls = 0;
    setWorkspaceAssetHostOverride({
      readWorkspaceAsset(relPath: string) {
        calls += 1;
        if (relPath === "problems/a/assets/example.png") {
          return {
            ok: true,
            asset: { mimeType: "image/png", base64: "iVBORw0KGgo=", width: 800, height: 400 },
          };
        }
        return { ok: false, code: "not_found", error: `missing: ${relPath}` };
      },
    });
    try {
      const first = resolveWorkspaceImageSrc("problems/a/statement.md", "assets/example.png", "1:0");
      expect(first).toEqual({
        uri: "data:image/png;base64,iVBORw0KGgo=",
        width: 800,
        height: 400,
      });
      expect(calls).toBe(1);

      // Same epoch hits cache without invoking Rust again.
      const second = resolveWorkspaceImageSrc("problems/a/statement.md", "./assets/example.png", "1:0");
      expect(second).toEqual(first);
      expect(calls).toBe(1);

      // Epoch bump or explicit cache clear re-reads from Core.
      const third = resolveWorkspaceImageSrc("problems/a/statement.md", "assets/example.png", "1:1");
      expect(third).toEqual(first);
      expect(calls).toBe(2);

      clearWorkspaceAssetCache();
      const fourth = readWorkspaceAsset("problems/a/assets/example.png", "1:1");
      expect(fourth).toEqual(first);
      expect(calls).toBe(3);

      // Missing asset returns undefined cleanly.
      expect(resolveWorkspaceImageSrc("problems/a/statement.md", "assets/nope.png", "1:1")).toBeUndefined();
    } finally {
      setWorkspaceAssetHostOverride(null);
    }
  });
});

describe("ImageNodeView computeImageDimensions stability", () => {
  test("computes deterministic dimensions from outer contentWidth without feedback drift", () => {
    // Dual-pane narrow editor column (e.g. 460px inner width) with a 1200x600 image.
    const d1 = computeImageDimensions({
      contentWidth: 460,
      widthAttr: null,
      natural: { width: 1200, height: 600 },
      maxDisplayHeight: BLOCK_MAX_HEIGHT,
      hasUri: true,
    });
    // availW = 460 - 8 = 452, aspect 2:1 -> 452x226
    expect(d1).toEqual({ width: 452, height: 226 });

    // Re-evaluating with the same outer contentWidth yields identical dimensions (no shrink loop).
    const d2 = computeImageDimensions({
      contentWidth: 460,
      widthAttr: null,
      natural: { width: 1200, height: 600 },
      maxDisplayHeight: BLOCK_MAX_HEIGHT,
      hasUri: true,
    });
    expect(d2).toEqual(d1);
  });

  test("respects percent width presets and maxDisplayHeight caps", () => {
    const half = computeImageDimensions({
      contentWidth: 600,
      widthAttr: "50%",
      natural: { width: 1000, height: 500 },
      maxDisplayHeight: BLOCK_MAX_HEIGHT,
      hasUri: true,
    });
    // availW = 592, 50% = 296, 2:1 -> 296x148
    expect(half).toEqual({ width: 296, height: 148 });

    // Tall portrait image in stream mode clamps to STREAM_MAX_HEIGHT preserving aspect ratio.
    const tall = computeImageDimensions({
      contentWidth: 600,
      widthAttr: null,
      natural: { width: 400, height: 1200 },
      maxDisplayHeight: STREAM_MAX_HEIGHT,
      hasUri: true,
    });
    expect(tall).toEqual({ width: 80, height: STREAM_MAX_HEIGHT });
  });

  test("clamps narrow outer widths cleanly without snapping back to DEFAULT_MAX_WIDTH", () => {
    const narrow = computeImageDimensions({
      contentWidth: 30,
      widthAttr: null,
      natural: null,
      maxDisplayHeight: BLOCK_MAX_HEIGHT,
      hasUri: true,
    });
    // Clamped to MIN_CONTENT_WIDTH = 120 instead of snapping back to 640
    expect(narrow.width).toBe(120);
    expect(narrow.width).toBeLessThan(DEFAULT_MAX_WIDTH);
  });
});
