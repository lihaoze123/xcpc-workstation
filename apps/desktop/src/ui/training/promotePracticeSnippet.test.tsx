// Unit tests for promoting local practice source code into an Algorithm Snippet
// (Phase 13 Batch 3, spec §4.3).

import { describe, expect, test } from "nsh/test";
import { buildPracticeSnippetSeed, stripPracticeSourceHeader } from "./promotePracticeSnippet";

describe("stripPracticeSourceHeader", () => {
  test("strips default skeleton leading // comments and #include \"snippets.h\"", () => {
    const raw = [
      "// A+B Again?",
      "// https://codeforces.com/contest/1999/problem/A",
      "// codeforces / 1999A (2026-12-13)",
      "",
      '#include "snippets.h"',
      "using namespace std;",
      "",
      "struct DSU {",
      "  vector<int> p;",
      "};",
    ].join("\n");

    expect(stripPracticeSourceHeader(raw)).toBe(
      ["using namespace std;", "", "struct DSU {", "  vector<int> p;", "};"].join("\n"),
    );
  });

  test("strips leading // metadata comments when snippets.h is absent", () => {
    const raw = [
      "// Problem title",
      "// URL",
      "",
      "#include <bits/stdc++.h>",
      "using namespace std;",
    ].join("\n");

    expect(stripPracticeSourceHeader(raw)).toBe(
      ["#include <bits/stdc++.h>", "using namespace std;"].join("\n"),
    );
  });

  test("strips leading #include \"snippets.h\" when there are no header comments", () => {
    const raw = ['#include "snippets.h"', "", "int add(int a, int b) { return a + b; }"].join("\n");
    expect(stripPracticeSourceHeader(raw)).toBe("int add(int a, int b) { return a + b; }");
  });

  test("leaves custom templates untouched when they have neither header comments nor snippets.h", () => {
    const custom = [
      "#include <bits/stdc++.h>",
      "using namespace std;",
      "",
      "// body comment stays intact",
      "int main() { return 0; }",
    ].join("\n");

    expect(stripPracticeSourceHeader(custom)).toBe(custom);
  });

  test("preserves body comments after the stripped header and normalizes CRLF", () => {
    const raw = [
      "// Meta header",
      '#include "snippets.h"',
      "",
      "// Fenwick tree implementation",
      "struct BIT {};",
    ].join("\r\n");

    expect(stripPracticeSourceHeader(raw)).toBe(
      ["// Fenwick tree implementation", "struct BIT {};"].join("\n"),
    );
  });

  test("handles empty string", () => {
    expect(stripPracticeSourceHeader("")).toBe("");
  });
});

describe("buildPracticeSnippetSeed", () => {
  test("builds seed with stripped code, trimmed title, and canonical sourceProblem", () => {
    const seed = buildPracticeSnippetSeed({
      code: '// 1999A\n\n#include "snippets.h"\nstruct SegTree {};\n',
      title: "  Segment Tree  ",
      sourceProblem: "codeforces:1999a",
    });

    expect(seed).toEqual({
      code: "struct SegTree {};\n",
      title: "Segment Tree",
      sourceProblem: "codeforces:1999a",
    });
  });

  test("supports board canonical IDs and omits empty title or sourceProblem", () => {
    const seed = buildPracticeSnippetSeed({
      code: "#include <vector>\nstruct Trie {};",
      title: "   ",
      sourceProblem: "board:srk:icpc-2025/A",
    });

    expect(seed).toEqual({
      code: "#include <vector>\nstruct Trie {};",
      title: undefined,
      sourceProblem: "board:srk:icpc-2025/A",
    });
  });
});
