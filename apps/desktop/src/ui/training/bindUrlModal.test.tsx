// Unit tests for shared BindUrlModal and contest/problem bind execution (Phase 13 P2 §5.2).

import { describe, expect, test } from "nsh/test";
import { languagePref } from "../i18n";
import {
  bindContestToastNotice,
  executeBindTarget,
  parseBindContestReport,
  type BindToastNotice,
} from "./BindUrlModal";

describe("BindUrlModal helpers", () => {
  test("parseBindContestReport parses valid payloads and rejects malformed input", () => {
    expect(parseBindContestReport(null)).toBeNull();
    expect(parseBindContestReport("not-json")).toBeNull();
    expect(parseBindContestReport(JSON.stringify({ foo: 1 }))).toBeNull();

    const parsed = parseBindContestReport(
      JSON.stringify({
        matched: 11,
        total: 13,
        unmatched_labels: ["L", "M"],
        binding: {
          url: "https://codeforces.com/gym/105500",
          problems: {
            A: { url: "https://codeforces.com/gym/105500/problem/A", platform: "codeforces", id: "105500A" },
          },
        },
      }),
    );
    expect(parsed?.matched).toBe(11);
    expect(parsed?.total).toBe(13);
    expect(parsed?.unmatched_labels).toEqual(["L", "M"]);
    expect(parsed?.binding?.url).toBe("https://codeforces.com/gym/105500");
  });

  test("bindContestToastNotice handles full match, partial match, and unbind in zh-CN and en", () => {
    const prev = languagePref();
    try {
      languagePref.set("zh-CN");
      expect(bindContestToastNotice("", null)).toEqual({
        tone: "info",
        text: "已取消 OJ 比赛关联",
      });
      expect(
        bindContestToastNotice("https://qoj.ac/contest/1800", {
          matched: 13,
          total: 13,
          unmatched_labels: [],
        }),
      ).toEqual({
        tone: "success",
        text: "已自动关联 13 / 13 题",
      });
      expect(
        bindContestToastNotice("https://qoj.ac/contest/1800", {
          matched: 10,
          total: 13,
          unmatched_labels: ["K", "L", "M"],
        }),
      ).toEqual({
        tone: "info",
        text: "已自动关联 10 / 13 题，未匹配题可逐题改链接",
      });

      languagePref.set("en");
      expect(bindContestToastNotice("", null)).toEqual({
        tone: "info",
        text: "Unlinked OJ contest",
      });
      expect(
        bindContestToastNotice("https://qoj.ac/contest/1800", {
          matched: 12,
          total: 12,
          unmatched_labels: [],
        }),
      ).toEqual({
        tone: "success",
        text: "Linked 12 / 12 problems",
      });
    } finally {
      languagePref.set(prev);
    }
  });

  test("executeBindTarget unifies contest bind, unbind, error handling, and refresh", () => {
    const notices: BindToastNotice[] = [];
    let refreshes = 0;

    // Full match
    const okRes = executeBindTarget(
      { kind: "contest", contestId: "srk:icpc-2025", current: "" },
      "  https://codeforces.com/gym/105500  ",
      {
        bindContest: (cid, url) => {
          expect(cid).toBe("srk:icpc-2025");
          expect(url).toBe("https://codeforces.com/gym/105500");
          return {
            ok: true,
            reportJson: JSON.stringify({ matched: 12, total: 12, unmatched_labels: [] }),
          };
        },
        notify: (n) => notices.push(n),
        onRefresh: () => {
          refreshes += 1;
        },
      },
    );
    expect(okRes.ok).toBe(true);
    expect(okRes.url).toBe("https://codeforces.com/gym/105500");
    expect(refreshes).toBe(1);
    expect(notices.length).toBe(1);
    expect(notices[0]?.tone).toBe("success");

    // Unbind
    const unbindRes = executeBindTarget(
      { kind: "contest", contestId: "srk:icpc-2025", current: "https://codeforces.com/gym/105500" },
      "",
      {
        bindContest: (_cid, url) => {
          expect(url).toBe("");
          return { ok: true, reportJson: JSON.stringify({ matched: 0, total: 0, unmatched_labels: [] }) };
        },
        notify: (n) => notices.push(n),
        onRefresh: () => {
          refreshes += 1;
        },
      },
    );
    expect(unbindRes.ok).toBe(true);
    expect(refreshes).toBe(2);
    expect(notices.length).toBe(2);
    expect(notices[1]?.tone).toBe("info");

    // Failure does not refresh or toast
    const errRes = executeBindTarget(
      { kind: "contest", contestId: "srk:icpc-2025", current: "" },
      "https://bad.example/contest",
      {
        bindContest: () => ({ ok: false, error: "Unsupported OJ URL" }),
        notify: (n) => notices.push(n),
        onRefresh: () => {
          refreshes += 1;
        },
      },
    );
    expect(errRes.ok).toBe(false);
    expect(errRes.error).toBe("Unsupported OJ URL");
    expect(refreshes).toBe(2);
    expect(notices.length).toBe(2);
  });

  test("executeBindTarget handles partial match and single-problem binding", () => {
    const notices: BindToastNotice[] = [];
    let refreshes = 0;

    // Partial match contest bind
    const partialRes = executeBindTarget(
      { kind: "contest", contestId: "srk:icpc-2025-shanghai", current: "" },
      "https://qoj.ac/contest/1800",
      {
        bindContest: () => ({
          ok: true,
          reportJson: JSON.stringify({
            matched: 10,
            total: 13,
            unmatched_labels: ["K", "L", "M"],
            binding: {
              url: "https://qoj.ac/contest/1800",
              problems: {
                A: { url: "https://qoj.ac/contest/1800/problem/9001", platform: "qoj", id: "9001" },
              },
            },
          }),
        }),
        notify: (n) => notices.push(n),
        onRefresh: () => {
          refreshes += 1;
        },
      },
    );
    expect(partialRes.ok).toBe(true);
    expect(partialRes.report?.binding?.problems.A?.url).toBe("https://qoj.ac/contest/1800/problem/9001");
    expect(notices.length).toBe(1);
    expect(notices[0]?.tone).toBe("info");
    expect(refreshes).toBe(1);

    // Single problem bind calls bindProblem + refresh without contest toast
    let capturedProblem: { cid: string; label: string; url: string } | null = null;
    const probRes = executeBindTarget(
      { kind: "problem", contestId: "srk:icpc-2025-shanghai", label: "K", current: "" },
      "https://qoj.ac/problem/9011",
      {
        bindProblem: (cid, label, url) => {
          capturedProblem = { cid, label, url };
          return { ok: true };
        },
        notify: (n) => notices.push(n),
        onRefresh: () => {
          refreshes += 1;
        },
      },
    );
    expect(probRes.ok).toBe(true);
    expect(capturedProblem).toEqual({
      cid: "srk:icpc-2025-shanghai",
      label: "K",
      url: "https://qoj.ac/problem/9011",
    });
    expect(notices.length).toBe(1);
    expect(refreshes).toBe(2);
  });
});
