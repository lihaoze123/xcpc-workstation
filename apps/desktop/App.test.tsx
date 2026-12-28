// `nsh test` runs this file in a headless runner it builds with the crate.
import { expect, test } from "nsh/test";
import { Preview, type PreviewRequest, type PreviewView } from "xcpc-workstation/native";
import { languagePref } from "./src/ui/i18n";
import {
  abbreviateHome,
  cleanSample,
  clampRatio,
  computeView,
  contentToPage,
  dropIndex,
  errorCopy,
  exportAction,
  fitZoomFor,
  GAP,
  labels,
  minimalEdit,
  moveItem,
  pageAt,
  pageTopFor,
  pathBase,
  ratingTier,
  ratioOf,
  revealState,
  validId,
  windowTitle,
} from "./src/ui/logic";
import {
  indicatorTransition,
  overlayTransition,
  panelTransition,
  pressTransition,
  SPRING,
  studioTransition,
} from "./src/ui/tokens";
import { formatAppVersion } from "./src/ui/SettingsView";
import { filterShortcutGroups } from "./src/ui/ShortcutsModal";

// The pixels are shared by every Preview, so each test uses scales of its own. Every
// test opens the contest-zh fixture read-only.

const C = "problems/contest-zh-c/statement.md";

async function open() {
  const preview = new Preview(null);
  await preview.openWorkspace(Preview.fixture(), true);
  return preview;
}

const A = "problems/contest-zh-a/statement.md";

/** The contest, with the statement `path` (problem C's) as `text` when given (unsaved). */
function contest(text?: string, path = C): PreviewRequest {
  return { target: "contest", id: "contest-zh", book: "statements", path: text === undefined ? "" : path, text: text ?? "" };
}

/** Pages `pages` in view, whole (`parts`) or with no part (whole-page layers only). */
function inView(pages: number[], part?: Omit<PreviewView, "page">): PreviewView[] {
  return pages.map((page) => ({ page, x: 0, y: 0, width: 0, height: 0, ...part }));
}

test("lists the workspace", async () => {
  const info = (await open()).workspace();
  expect(info.readOnly).toBe(true);
  expect(info.problems.map((p) => p.id).join()).toBe("contest-zh-a,contest-zh-b,contest-zh-c");
  const c = info.contests[0];
  expect(c.items.map((i) => i.label).join()).toBe("A,B,C");
  expect(c.items[2].statement).toBe(C);
});

test("compiles a contest to pages", async () => {
  const result = await (await open()).compile(contest(), 1, inView([0, 1, 2, 3, 4]));
  expect(result.error ?? undefined).toBe(undefined);
  expect(result.pages.length).toBe(5);
  expect(result.pages[0].layers.length).toBe(1);
  expect(result.starts.map((s) => `${s.label}${s.page}`).join()).toBe("A1,B2,C3");
});

test("reports an error in the Markdown with its place, and keeps no pages", async () => {
  const preview = await open();
  const text = preview.read(C).text + "\n公式 $\\left( x$\n";
  const result = await preview.compile(contest(text), 1, inView([0]));
  expect(result.pages.length).toBe(0);
  expect(result.error).toMatch(/^problems\/contest-zh-c\/statement\.md:\d+: /);
  expect(result.diagnostics[0].file).toBe(C);
});

test("refuses to save in a read-only workspace", async () => {
  const preview = await open();
  const file = preview.read(C);
  expect(file.readOnly).toBe(true);
  expect(file.hash.length).toBe(64);
  const res = preview.save(C, "x", file.hash);
  expect(res.ok).toBe(false);
  expect(res.conflict).toBe(false);
  expect(res.error ?? "").toMatch(/read-only/);
});

test("rasterizes only the pages an edit changed", async () => {
  const preview = await open();
  const sample = preview.read(C).text;
  const all = inView([0, 1, 2, 3, 4]);
  const first = await preview.compile(contest(sample), 1.25, all);
  expect(first.rendered).toBe(5);
  const again = await preview.compile(contest(sample), 1.25, all);
  expect(again.rendered).toBe(0);
  const edited = await preview.compile(contest(sample.replace("请使用 64 位整数", "请使用 64 位有符号整数")), 1.25, all);
  expect(edited.rendered).toBe(1);
  expect(edited.pages[1].layers[0].key).toBe(first.pages[1].layers[0].key);
});

test("rasterizes the pages in view, and keeps the others' pixels at another scale", async () => {
  const preview = await open();
  const sample = preview.read(C).text;
  const first = await preview.compile(contest(sample), 0.75, inView([0, 1]));
  expect(first.rendered).toBe(2);
  // Out of view: no new pixels (an earlier test's, at another scale, are fine).
  expect(first.pages[2].layers.every((l) => !l.key.endsWith("@0.75"))).toBe(true);
  const sharper = await preview.compile(contest(sample), 1.1, inView([1, 2]));
  expect(sharper.rendered).toBe(2);
  expect(sharper.pages[0].layers[0].key).toBe(first.pages[0].layers[0].key);
});

test("tiles the part in view when the scale is above the whole page's", async () => {
  const preview = await open();
  const sample = preview.read(C).text;
  // The top left 100 × 100 points of page 1 at 4.5 px/pt: 450 px and half a tile
  // around it, so the 512 px tiles (0, 0), (1, 0), (0, 1) and (1, 1).
  const result = await preview.compile(contest(sample), 4.5, inView([0], { x: 0, y: 0, width: 100, height: 100 }));
  const layers = result.pages[0].layers;
  expect(layers.length).toBe(5);
  expect(layers[0].key.endsWith("@1.5")).toBe(true);
  expect(layers[0].width).toBe(1);
  expect(layers.slice(1).every((l) => l.key.includes("@4.5#"))).toBe(true);
  const tile = layers[4];
  const page = result.pages[0];
  expect(Math.abs(tile.left - 512 / 4.5 / page.width) < 1e-9).toBe(true);
  expect(Math.abs(tile.width - 512 / 4.5 / page.width) < 1e-9).toBe(true);
  // Scrolling within what is tiled rasterizes nothing new.
  const nudged = await preview.compile(contest(sample), 4.5, inView([0], { x: 0, y: 5, width: 100, height: 100 }));
  expect(nudged.rendered).toBe(0);
});

test("an edit rasterizes again only the tiles it touches", async () => {
  const preview = await open();
  const sample = preview.read(A).text;
  // All of page 2 (problem A; page 1 is the cover) at 2.25 px/pt: its whole-page
  // layer at 1.5 and 3 × 4 tiles.
  const page = inView([1], { x: 0, y: 0, width: 1000, height: 1000 });
  const first = await preview.compile(contest(sample, A), 2.25, page);
  expect(first.pages[1].layers.length).toBe(13);
  const edited = await preview.compile(contest(sample.replace("这是一道签到题", "这是一道很简单的签到题"), A), 2.25, page);
  // The whole-page layer and the tiles of the changed lines.
  expect(edited.rendered > 1 && edited.rendered < 5).toBe(true);
  const kept = edited.pages[1].layers.filter((l) => first.pages[1].layers.some((f) => f.key === l.key));
  expect(kept.length).toBe(13 - edited.rendered);
});

test("reuses compiled document when only view or scale changes", async () => {
  const preview = await open();
  const sample = preview.read(C).text;
  const first = await preview.compile(contest(sample), 0.9, inView([0]));
  expect(first.compileMs > 0).toBe(true);
  expect(first.pages.length).toBe(5);
  expect(first.rendered).toBe(1);
  // Out-of-view pages have not lazily computed fingerprints yet.
  expect(first.pages[1].layers.length).toBe(0);

  // Only scale and view changed: skips publish::document_with + compile completely.
  const zoomed = await preview.compile(contest(sample), 1.3, inView([1]));
  expect(zoomed.compileMs).toBe(0);
  expect(zoomed.rendered).toBe(1);
  expect(zoomed.pages[0].layers[0].key).toBe(first.pages[0].layers[0].key);
  expect(zoomed.pages[2].layers.length).toBe(0);

  // Scrolling back over already-rasterized page 1 keeps compileMs === 0.
  const scrolled = await preview.compile(contest(sample), 1.3, inView([0, 1]));
  expect(scrolled.compileMs).toBe(0);
  expect(scrolled.rendered).toBe(1);

  // Editing text invalidates the compiled cache and recompiles.
  const edited = await preview.compile(contest(sample + "\n"), 1.3, inView([0, 1]));
  expect(edited.compileMs > 0).toBe(true);
});

test("supersedes older in-flight compile calls with the latest generation", async () => {
  const preview = await open();
  const sample = preview.read(C).text;
  const p1 = preview.compile(contest(sample), 4.0, inView([0, 1, 2], { x: 0, y: 0, width: 600, height: 850 }));
  const p2 = preview.compile(contest(sample), 1.0, inView([0]));
  const [stale, latest] = await Promise.all([p1, p2]);
  expect(stale.pages.length).toBe(0);
  expect(latest.error ?? undefined).toBe(undefined);
  expect(latest.pages.length).toBe(5);
  expect(latest.pages[0].layers.length).toBe(1);
});

test("exposes Phase 2 search, detail, stats, fuzzy jump and MCP snippet", async () => {
  const preview = await open();
  const compiled = await preview.compile(contest(), 1, inView([1]));
  expect(compiled.starts[0].id).toBe("contest-zh-a");
  expect(compiled.starts[0].first).toBe(2);
  expect(compiled.starts[0].count >= 1).toBe(true);

  // Problem library search, facets, and details.
  const all = preview.searchProblems({});
  expect(all.length).toBe(3);
  const facets = preview.workspaceFacets();
  expect(Array.isArray(facets.tags)).toBe(true);
  expect(Array.isArray(facets.platforms)).toBe(true);
  const pDetail = preview.problemDetail("contest-zh-a");
  expect(pDetail.error ?? undefined).toBe(undefined);
  expect(pDetail.statement.path).toBe(A);
  expect(pDetail.statement.hash.length).toBe(64);
  expect(pDetail.referencingContests.join()).toBe("contest-zh");

  // Contest detail, stats, and active-contest fuzzy jump.
  const cDetail = preview.contestDetail("contest-zh");
  expect(cDetail.error ?? undefined).toBe(undefined);
  expect(cDetail.items.length).toBe(3);
  expect(cDetail.items[0].overriddenTitle).toBe(false);
  const stats = preview.contestStats("contest-zh");
  expect(stats.problemCount).toBe(3);
  expect(stats.difficultyLevels.length).toBe(5);

  const labelHits = preview.fuzzyJump("B", "contest-zh");
  expect(labelHits[0].kind).toBe("contest_item");
  expect(labelHits[0].label).toBe("B");
  expect(labelHits[0].id).toBe("contest-zh-b");

  // Tri-state patch decoding across QuickJS FFI (hits read-only guard without PropError).
  const ovRes = preview.setOverride("contest-zh", "A", { title: "Override", time: null, showMetadata: false });
  expect(ovRes.ok).toBe(false);
  expect(ovRes.code).toBe("read_only");

  // MCP config snippet & preferences.
  const cli = await preview.cliStatusAsync();
  if (cli.path) {
    const server = JSON.parse(cli.snippet).mcpServers.xcpc;
    expect(server.command).toBe(cli.path);
    expect(server.args).toContain("--read-only");
  } else {
    expect(cli.snippet).toBe("");
  }
  const prefs = preview.loadPrefs();
  expect(prefs.splitRatio).toBe(0.5);
  preview.savePrefs({ ...prefs, splitRatio: 0.45, propsOpen: false });
  expect(preview.loadPrefs().splitRatio).toBe(0.45);
  expect(preview.loadPrefs().propsOpen).toBe(false);

  // Export status, lastWorkspaceMissing, and revealInFolder sandbox checks.
  expect(preview.workspace().lastWorkspaceMissing).toBe(false);
  const status = await preview.exportStatusAsync(contest());
  expect(status.statements.relPath).toBe("build/第一届 XCPC 工作站测试赛-试题册.pdf");
  expect(status.editorial.relPath).toBe("build/第一届 XCPC 工作站测试赛-题解.pdf");
  const about = Preview.aboutInfo();
  expect(about.version.length > 0).toBe(true);
  expect(about.os.length > 0 && about.arch.length > 0).toBe(true);
  const escapeRes = await preview.revealInFolder("../outside.txt");
  expect(escapeRes.ok).toBe(false);
  expect(escapeRes.code).toBe("path_escape");
  const missingRes = await preview.revealInFolder("build/nonexistent.pdf");
  expect(missingRes.ok).toBe(false);
  expect(missingRes.code).toBe("not_found");
});

test("wakes nextChange cleanly when Preview is disposed", async () => {
  // 1. Disposed immediately before first poll.
  const immediate = await open();
  const pendingImmediate = immediate.nextChange();
  immediate.dispose();
  const ev1 = await pendingImmediate;
  expect(ev1.kind).toBe("closed");
  expect(ev1.paths.length).toBe(0);

  // 2. Disposed while parked inside blocking mpsc::recv().
  const parked = await open();
  const pendingParked = parked.nextChange();
  await new Promise((resolve) => setTimeout(resolve, 25));
  parked.dispose();
  const ev2 = await pendingParked;
  expect(ev2.kind).toBe("closed");
  expect(ev2.paths.length).toBe(0);
});

test("offloads workspace open/close asynchronously and preserves latest-wins ordering", async () => {
  const preview = new Preview(null);
  try {
    // openWorkspace returns a Promise and does not block JS execution before resolution.
    const openPromise = preview.openWorkspace(Preview.fixture(), true);
    expect(typeof openPromise.then).toBe("function");
    let microtaskRan = false;
    Promise.resolve().then(() => {
      microtaskRan = true;
    });
    const opened = await openPromise;
    expect(microtaskRan).toBe(true);
    expect(opened.error ?? undefined).toBe(undefined);
    expect(opened.root.length > 0).toBe(true);

    // Overlapping open followed immediately by close: latest (close) wins deterministically.
    const pOpen = preview.openWorkspace(Preview.fixture(), true);
    const pClose = preview.closeWorkspace();
    await Promise.all([pOpen, pClose]);
    expect(preview.workspace().root).toBe("");

    // Overlapping close followed immediately by open: latest (open) wins deterministically.
    const pClose2 = preview.closeWorkspace();
    const pOpen2 = preview.openWorkspace(Preview.fixture(), true);
    await Promise.all([pClose2, pOpen2]);
    expect(preview.workspace().root.length > 0).toBe(true);
  } finally {
    preview.dispose();
  }
});

// ── UI state logic (src/ui/logic.ts) ─────────────────────────────────────────

const A4 = { width: 595.28, height: 841.89 };

test("preview geometry: fit, page tops, the page in view, and a click's page point", () => {
  const z = fitZoomFor([A4], 600 + 2 * GAP);
  expect(Math.abs(z * A4.width - 600) < 1e-9).toBe(true);
  const pages = [A4, A4, A4];
  expect(pageTopFor(pages, 1, 2)).toBe(2 * (A4.height + GAP));
  expect(pageAt(pages, 1, 0, 800)).toBe(0);
  expect(pageAt(pages, 1, pageTopFor(pages, 1, 1) + 10, 800)).toBe(1);
  const hit = contentToPage(pages, 1, 20, 20 + 100, GAP + A4.height + GAP + 50);
  expect(hit?.page).toBe(1);
  expect(Math.abs(hit!.xPt - 100) < 1e-9 && Math.abs(hit!.yPt - 50) < 1e-9).toBe(true);
  expect(contentToPage(pages, 1, 20, 5, GAP + 10)).toBe(null);
  const view = computeView(pages, 1, 0, 0, { width: 700, height: 400 });
  expect(view.map((v) => v.page).join()).toBe("0,1");
  expect(view[1].width).toBe(0);
});

test("ratings fall into the 7 tiers and unrated", () => {
  expect(ratingTier(null)).toBe("unrated");
  expect(ratingTier(800)).toBe("newbie");
  expect(ratingTier(1200)).toBe("pupil");
  expect(ratingTier(1899)).toBe("expert");
  expect(ratingTier(2100)).toBe("master");
  expect(ratingTier(3500)).toBe("grandmaster");
});

test("drag reordering: where a row lands and the order after it, labels follow", () => {
  const slots = [0, 40, 80, 120].map((top) => ({ top, height: 40 }));
  expect(dropIndex(slots, 3, 5)).toBe(0); // above the first row's middle
  expect(dropIndex(slots, 0, 70)).toBe(1);
  expect(dropIndex(slots, 0, 200)).toBe(3);
  expect(dropIndex(slots, 1, 50)).toBe(1); // stays
  expect(moveItem(["a", "b", "c", "d"], 3, 0).join()).toBe("d,a,b,c");
  expect(moveItem(["a", "b", "c"], 0, 2).join()).toBe("b,c,a");
  expect(labels(3).join()).toBe("A,B,C");
  expect(labels(30).length).toBe(26);
});

test("samples are cleaned of BOM and carriage returns", () => {
  expect(cleanSample("\uFEFF1 2\r\n3 4\r\n")).toBe("1 2\n3 4\n");
  expect(cleanSample("a\rb")).toBe("a\nb");
});

test("the export button reveals only a fresh PDF of the current book", () => {
  const f = (exists: boolean, fresh: boolean) => ({ relPath: "", absPath: "", exists, fresh });
  const status = { statements: f(true, true), editorial: f(true, false) };
  expect(exportAction(status, "statements")).toBe("reveal");
  expect(exportAction(status, "editorial")).toBe("export");
  expect(exportAction(undefined, "statements")).toBe("export");
  expect(revealState(status, "editorial")).toBe("stale");
  expect(revealState({ statements: f(false, false), editorial: f(false, false) }, "statements")).toBe("none");
});

test("the window title names what is open", () => {
  const prev = languagePref();
  languagePref.set("zh-CN");
  try {
    expect(windowTitle({ workspace: false, space: "authoring" })).toBe("XCPC Workstation");
    expect(windowTitle({ workspace: true, space: "authoring" })).toBe("出题");
    expect(windowTitle({ workspace: true, workspaceName: "icpc-2026", space: "authoring" })).toBe("出题 — icpc-2026");
    expect(windowTitle({ workspace: true, space: "authoring", studio: { problemTitle: "Two Sum", label: "A", contestName: "春季训练赛" } })).toBe(
      "A. Two Sum — 春季训练赛",
    );
    expect(windowTitle({ workspace: true, space: "authoring", studio: { problemTitle: "Two Sum" } })).toBe("Two Sum");
  } finally {
    languagePref.set(prev);
  }
});

test("path helpers handle POSIX, macOS, and Windows paths", () => {
  expect(pathBase("/home/alice/xcpc-ws/")).toBe("xcpc-ws");
  expect(pathBase("C:\\Users\\alice\\xcpc-ws\\")).toBe("xcpc-ws");
  expect(abbreviateHome("/home/alice/work")).toBe("~/work");
  expect(abbreviateHome("/Users/alice/work")).toBe("~/work");
  expect(abbreviateHome("C:\\Users\\alice\\work")).toBe("~\\work");
});

test("an external change lands as one minimal edit", () => {
  const e = minimalEdit("line one\nline two\nline three", "line one\nline 2\nline three");
  expect(e?.text).toBe("2");
  expect(e?.range.start.line).toBe(1);
  expect(e?.range.start.column).toBe(5);
  expect(e?.range.end.column).toBe(8);
  expect(minimalEdit("same", "same")).toBe(null);
  const tail = minimalEdit("abc", "abcdef");
  expect(tail?.text).toBe("def");
  expect(tail?.range.start.column).toBe(3);
});

test("rule refusals read as facts, errors hide codes, IDs validate", () => {
  const prev = languagePref();
  languagePref.set("zh-CN");
  try {
    expect(errorCopy("contest_frozen").rule).toBe(true);
    expect(errorCopy("problem_referenced").next !== undefined).toBe(true);
    expect(errorCopy("io").rule).toBe(false);
    expect(/[a-z_]{4,}/.test(errorCopy("io").message)).toBe(false);
    expect(errorCopy(undefined, "x already exists").message).toBe("同名 ID 已存在");
    expect(validId("two-sum")).toBe(true);
    expect(validId("Two")).toBe(false);
    expect(validId("-a")).toBe(false);
  } finally {
    languagePref.set(prev);
  }
});

test("the split ratio is kept within its range", () => {
  expect(clampRatio(undefined)).toBe(0.5);
  expect(clampRatio(0.95)).toBe(0.9);
  expect(ratioOf([300, 700])).toBe(0.3);
  expect(ratioOf([500])).toBe(undefined);
});

test("motion springs converge to ζ ∈ [0.86, 0.90] without hardcoded transitionDuration", () => {
  const presets = [SPRING.quick, SPRING.standard, SPRING.smooth];
  for (const p of presets) {
    const k = p.stiffness ?? 0;
    const c = p.damping ?? 0;
    const m = p.mass ?? 1;
    const zeta = c / (2 * Math.sqrt(k * m));
    expect(zeta >= 0.86 && zeta <= 0.90).toBe(true);
  }
  const transitions = [overlayTransition(), indicatorTransition(), panelTransition(), studioTransition(), pressTransition()];
  for (const t of transitions) {
    if (String(t.transitionTimingFunction ?? "").startsWith("spring(")) {
      expect(t.transitionDuration).toBe(undefined);
    }
  }
});

test("formatAppVersion formats dev and release builds consistently", () => {
  expect(formatAppVersion({ version: "0.1.0", commit: "abcdef1234", isDev: true })).toBe("v0.1.0-dev (abcdef1)");
  expect(formatAppVersion({ version: "v0.1.0", commit: "unknown", isDev: true })).toBe("v0.1.0-dev");
  expect(formatAppVersion({ version: "0.1.0", commit: "abcdef1234", isDev: false })).toBe("v0.1.0");
});

test("shortcuts disambiguate the two Ctrl+F entries by context", () => {
  const groups = filterShortcutGroups("mod+f");
  const items = groups.flatMap((g) => g.items).filter((it) => it.keys === "mod+f");
  expect(items.length).toBe(2);
  expect(Boolean(items[0].context && items[1].context)).toBe(true);
  expect(items[0].context !== items[1].context).toBe(true);
});

test("shortcuts reference has no uncontextualized editor collisions and syncs studio, notes, and feed keys", () => {
  const groups = filterShortcutGroups("");
  const byId = new Map(groups.map((g) => [g.id, g]));

  const editor = byId.get("editor");
  expect(editor !== undefined).toBe(true);
  const editorItems = editor!.items;

  // Every duplicate key in the editor group must be disambiguated by distinct context badges.
  const byKey = new Map<string, typeof editorItems>();
  for (const item of editorItems) {
    if (!item.keys) continue;
    const list = byKey.get(item.keys) ?? [];
    byKey.set(item.keys, [...list, item]);
  }
  for (const [, list] of byKey) {
    if (list.length > 1) {
      expect(list.every((it) => Boolean(it.context))).toBe(true);
      expect(new Set(list.map((it) => it.context)).size).toBe(list.length);
    }
  }

  const editorKeys = new Map(editorItems.map((it) => [it.id, it.keys]));
  expect(editorKeys.get("inspector")).toBe("mod+shift+i");
  expect(editorKeys.get("export-pdf")).toBe("mod+shift+e");
  expect(editorKeys.get("tab-build")).toBe("alt+4");
  expect(editorKeys.get("toggle-preview")).toBe("mod+\\");
  expect(editorKeys.get("italic")).toBe("mod+i");
  expect(editorKeys.get("inline-code")).toBe("mod+e");

  const notes = byId.get("notes");
  expect(notes !== undefined).toBe(true);
  expect(notes!.items.some((it) => it.keys === "n")).toBe(true);

  const feed = byId.get("feed");
  expect(feed !== undefined).toBe(true);
  const feedKeys = new Set(feed!.items.map((it) => it.keys));
  for (const k of ["j", "k", "m", "s", "o", "r"]) {
    expect(feedKeys.has(k)).toBe(true);
  }
});
