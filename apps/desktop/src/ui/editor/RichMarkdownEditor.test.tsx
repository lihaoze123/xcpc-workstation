import { mount, signal } from "nsh";
import { insertContent } from "nsh/base";
import { describe, expect, open, test } from "nsh/test";
import { Preview } from "xcpc-workstation/native";
import { RichMarkdownEditor } from "./RichMarkdownEditor";
import type { RichMarkdownEditorRef } from "./types";

function buildLargeMarkdown(sectionCount = 70): string {
  const blocks: string[] = [];
  for (let i = 1; i <= sectionCount; i++) {
    blocks.push(`## Section ${i}`);
    blocks.push(
      `Given an array of length $n \\le 10^5$ with value $a_i = ${i}$, compute $\\sum_{j=1}^{n} a_j \\bmod (10^9 + 7)$ using **segment tree** and \`O(n log n)\` time.`,
    );
    blocks.push(`- Constraint ${i}.1: $1 \\le l \\le r \\le n$\n- Constraint ${i}.2: **fast I/O** recommended`);
  }
  return blocks.join("\n\n");
}

function spyRichDocToMarkdown() {
  const original = Preview.richDocToMarkdown.bind(Preview);
  let calls = 0;
  Preview.richDocToMarkdown = ((json: string) => {
    calls += 1;
    return original(json);
  }) as typeof Preview.richDocToMarkdown;
  return {
    get calls() {
      return calls;
    },
    reset() {
      calls = 0;
    },
    restore() {
      Preview.richDocToMarkdown = original;
    },
  };
}

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

describe("RichMarkdownEditor debounced Markdown serialization", () => {
  test("coalesces 50 rapid insertions on a 210-block document into one serialization after pause", async () => {
    const doc = buildLargeMarkdown(70); // 70 * 3 = 210 blocks
    let ref: RichMarkdownEditorRef | undefined;
    const changes: string[] = [];
    const spy = spyRichDocToMarkdown();
    const unmount = mount(() => (
      <RichMarkdownEditor
        mode="block"
        active={() => false}
        defaultValue={doc}
        onRef={(r) => {
          ref = r;
        }}
        onChange={(md) => {
          changes.push(md);
        }}
      />
    ));
    try {
      const session = ref?.session();
      expect(session).not.toBe(null);
      // Reset after initial mount/load.
      spy.reset();
      changes.length = 0;

      for (let i = 0; i < 50; i++) {
        session!.run(insertContent("a"));
      }
      // Drain the `session.on("update")` callbacks on the next JS turn (well under 120 ms).
      await wait(15);
      const callsDuringBurst = spy.calls;
      const changesDuringBurst = changes.length;

      // Regression guard: neither `Preview.richDocToMarkdown` nor `onChange` may run per keystroke.
      expect(callsDuringBurst).toBe(0);
      expect(changesDuringBurst).toBe(0);

      // `getMarkdown()` still reflects the latest document immediately while debounce is pending.
      expect(ref!.getMarkdown()).toContain("a".repeat(50));
      spy.reset();

      // Wait past the 120 ms debounce window: exactly one serialization and one `onChange`.
      await wait(180);
      expect(spy.calls).toBe(1);
      expect(changes.length).toBe(1);
      expect(changes[0]).toContain("a".repeat(50));
    } finally {
      unmount();
      spy.restore();
    }
  });

  test("flushes pending edits immediately on ref.flush() without duplicate emit after debounce", async () => {
    let ref: RichMarkdownEditorRef | undefined;
    const changes: string[] = [];
    const spy = spyRichDocToMarkdown();
    const unmount = mount(() => (
      <RichMarkdownEditor
        mode="block"
        active={() => false}
        defaultValue="hello"
        onRef={(r) => {
          ref = r;
        }}
        onChange={(md) => {
          changes.push(md);
        }}
      />
    ));
    try {
      const session = ref!.session()!;
      spy.reset();
      changes.length = 0;

      session.run(insertContent(" world"));
      await wait(15);
      expect(changes.length).toBe(0);
      expect(spy.calls).toBe(0);

      ref!.flush();
      expect(spy.calls).toBe(1);
      expect(changes.length).toBe(1);
      expect(changes[0]).toContain("world");

      // A second flush and waiting past the debounce window must be no-ops.
      ref!.flush();
      await wait(180);
      expect(spy.calls).toBe(1);
      expect(changes.length).toBe(1);
    } finally {
      unmount();
      spy.restore();
    }
  });

  test("flushes pending edits immediately on rich-to-source mode switch", async () => {
    let ref: RichMarkdownEditorRef | undefined;
    const sourceMode = signal(false);
    const changes: string[] = [];
    const spy = spyRichDocToMarkdown();
    const unmount = mount(() => (
      <RichMarkdownEditor
        mode="block"
        active={() => false}
        sourceMode={sourceMode()}
        defaultValue="hello"
        onRef={(r) => {
          ref = r;
        }}
        onChange={(md) => {
          changes.push(md);
        }}
      />
    ));
    try {
      const session = ref!.session()!;
      spy.reset();
      changes.length = 0;

      session.run(insertContent("!"));
      await wait(15);
      expect(changes.length).toBe(0);
      expect(spy.calls).toBe(0);

      sourceMode.set(true);
      await wait(15);
      expect(spy.calls).toBe(1);
      expect(changes.length).toBe(1);
      expect(changes[0]).toContain("!");

      await wait(180);
      expect(spy.calls).toBe(1);
      expect(changes.length).toBe(1);
    } finally {
      unmount();
      spy.restore();
    }
  });

  test("cancels pending debounced emit when setMarkdown() resets the document", async () => {
    let ref: RichMarkdownEditorRef | undefined;
    const changes: string[] = [];
    const spy = spyRichDocToMarkdown();
    const unmount = mount(() => (
      <RichMarkdownEditor
        mode="block"
        active={() => false}
        defaultValue="initial"
        onRef={(r) => {
          ref = r;
        }}
        onChange={(md) => {
          changes.push(md);
        }}
      />
    ));
    try {
      const session = ref!.session()!;
      spy.reset();
      changes.length = 0;

      session.run(insertContent(" dirty"));
      await wait(15);
      expect(changes.length).toBe(0);

      // External reset must cancel the pending timer and never emit the stale edit.
      ref!.setMarkdown("external reset");
      spy.reset();
      await wait(180);
      expect(spy.calls).toBe(0);
      expect(changes.length).toBe(0);
      expect(ref!.getMarkdown()).toBe("external reset");
    } finally {
      unmount();
      spy.restore();
    }
  });

  test("flushes pending edits immediately on blur", async () => {
    const app = await open("./RichMarkdownEditor.fixture.tsx", {
      platform: "linux",
      width: 800,
      height: 600,
      clock: {},
    });
    await app.press("id:insert-char");
    // With manual clock still at t=0 (< 120 ms), onChange must not have fired yet.
    expect(app.texts()).toContain("changes:0");
    expect(app.texts()).toContain("md:initial");

    // Blurring the editor flushes pending edits immediately.
    await app.press("id:trigger-blur");
    expect(app.texts()).toContain("changes:1");
    expect(app.texts().some((t) => t.startsWith("md:") && t.includes("!"))).toBe(true);

    // Advancing past the 120 ms debounce window must not emit a duplicate change.
    await app.wait(200);
    expect(app.texts()).toContain("changes:1");
  });

  test("flushes pending edits immediately on Mod+Enter before onSubmit", async () => {
    const app = await open("./RichMarkdownEditor.fixture.tsx", {
      platform: "macos",
      width: 800,
      height: 600,
      clock: {},
    });
    await app.press("id:insert-char");
    expect(app.texts()).toContain("changes:0");

    await app.keyboard.press("mod+enter");
    expect(app.texts()).toContain("changes:1");
    expect(app.texts().some((t) => t.startsWith("submit:") && t.includes("!"))).toBe(true);

    await app.wait(200);
    expect(app.texts()).toContain("changes:1");
  });

  test("flushes pending edits immediately on Escape before onCancel", async () => {
    const app = await open("./RichMarkdownEditor.fixture.tsx", {
      platform: "linux",
      width: 800,
      height: 600,
      clock: {},
    });
    await app.press("id:insert-char");
    expect(app.texts()).toContain("changes:0");

    await app.keyboard.press("escape");
    expect(app.texts()).toContain("changes:1");
    expect(app.texts().some((t) => t.startsWith("cancel:") && t.includes("!"))).toBe(true);

    await app.wait(200);
    expect(app.texts()).toContain("changes:1");
  });

  test("flushes pending edits on unmount before session.dispose()", async () => {
    let ref: RichMarkdownEditorRef | undefined;
    const changes: string[] = [];
    const spy = spyRichDocToMarkdown();
    const unmount = mount(() => (
      <RichMarkdownEditor
        mode="block"
        active={() => false}
        defaultValue="draft"
        onRef={(r) => {
          ref = r;
        }}
        onChange={(md) => {
          changes.push(md);
        }}
      />
    ));
    try {
      const session = ref!.session()!;
      spy.reset();
      changes.length = 0;

      session.run(insertContent(" edit"));
      await wait(15);
      expect(changes.length).toBe(0);

      unmount();
      expect(spy.calls).toBe(1);
      expect(changes.length).toBe(1);
      expect(changes[0]).toContain("edit");

      await wait(180);
      expect(spy.calls).toBe(1);
      expect(changes.length).toBe(1);
    } finally {
      spy.restore();
    }
  });
});
