import { describe, expect, open, test } from "nsh/test";
import { formatStopwatch, verdictTone } from "./practice/benchStore";
import { parsePorts } from "./practice/PracticeSettings";

describe("Phase 11C practice workbench helpers", () => {
  test("stopwatch, verdict tones and port parsing", () => {
    expect(formatStopwatch(0)).toBe("00:00");
    expect(formatStopwatch(125)).toBe("02:05");
    expect(formatStopwatch(3725)).toBe("1:02:05");
    expect(verdictTone("AC")).toBe("ok");
    expect(verdictTone("TLE")).toBe("warn");
    expect(verdictTone("NO_EXPECTED")).toBe("muted");
    expect(verdictTone("RE")).toBe("bad");
    expect(parsePorts("10043, 27121，10043")).toEqual([10043, 27121]);
    expect(parsePorts("")).toBeUndefined();
    expect(parsePorts("70000")).toBeUndefined();
    expect(parsePorts("abc")).toBeUndefined();
  });
});

describe("Phase 11C practice workbench (headless)", () => {
  test("single column: head, summary, failing sample opens with diff and folded stderr", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 1400, height: 900, platform: "linux" });
    await app.waitFor("id:practice-bench");
    const texts = app.texts();
    expect(texts).toContain("Two Sums");
    expect(texts).toContain("cf/1999/A");
    expect(texts).toContain("通过 1/2");
    expect(texts).toContain("最长 18ms");
    expect(texts).toContain("00:00");
    expect(texts).toContain("wcmp");
    expect(texts).toContain("2s");
    expect(texts).toContain("256MB");

    // The failing sample opens by itself and shows the differing line; stderr stays folded.
    expect(app.shows("id:practice-bench >> id:bench-sample-02-diff")).toBe(true);
    expect(app.shows("id:practice-bench >> id:bench-sample-01-diff")).toBe(false);
    expect(texts).toContain("调试输出 2 行");
    expect(app.shows("id:practice-bench >> id:bench-sample-02-stderr")).toBe(false);
    await app.press("id:practice-bench >> id:bench-sample-02-stderr-toggle");
    await app.waitFor("id:practice-bench >> id:bench-sample-02-stderr");

    // Passing sample: press to open, press again to close.
    await app.press("id:practice-bench >> id:bench-sample-01-row");
    await app.waitFor("id:practice-bench >> id:bench-sample-01-actual");
    await app.press("id:practice-bench >> id:bench-sample-01-row");
    await app.waitUntil(() => !app.shows("id:practice-bench >> id:bench-sample-01-actual"));

    // The mini window shares the same state (compact, read-only).
    expect(app.count("id:bench-mini")).toBe(1);
    expect(app.count("id:bench-mini-summary-passed")).toBe(1);
    expect(app.count("id:bench-sample-02-edit")).toBe(1);
  });

  test("stress and code folds open; stress offers to create the starters", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 1400, height: 900, platform: "linux" });
    await app.waitFor("id:practice-bench");
    await app.press("id:bench-stress-toggle");
    await app.waitFor("id:bench-stress-init");
    expect(app.texts()).toContain("创建 brute.cpp 和 gen.cpp");
    await app.press("id:bench-code-toggle");
    await app.waitFor("id:bench-code-input");
    expect(app.value("id:bench-code-input")).toBe("int main(){}\n");
    expect(app.enabled("id:bench-code-save")).toBe(false);
  });

  test("adding a sample opens an inline editor that cancels cleanly", async () => {
    const app = await open("./practiceBenchHarness.tsx", { width: 1400, height: 900, platform: "linux" });
    await app.waitFor("id:bench-add-sample");
    await app.press("id:bench-add-sample");
    await app.waitFor("id:bench-new-sample-input");
    expect(app.enabled("id:bench-new-sample-save")).toBe(false);
    await app.press("id:bench-new-sample-cancel");
    await app.waitFor("id:bench-add-sample");
  });
});
