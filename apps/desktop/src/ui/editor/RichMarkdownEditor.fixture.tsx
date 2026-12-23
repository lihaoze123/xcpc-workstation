// Headless test fixture for `RichMarkdownEditor.test.tsx` (used via `open()` from `nsh/test`).
import { mount, signal, Text, View } from "nsh";
import { insertContent } from "nsh/base";
import { SPACE } from "../tokens";
import { RichMarkdownEditor } from "./RichMarkdownEditor";
import type { RichMarkdownEditorRef } from "./types";

function RichMarkdownEditorFixture() {
  const changeCount = signal(0);
  const lastMd = signal("initial");
  const submitMd = signal("");
  const cancelMd = signal("");
  let editorRef: RichMarkdownEditorRef | undefined;

  return (
    <View style={{ flex: 1, padding: SPACE[16], gap: SPACE[8] }}>
      <RichMarkdownEditor
        testID="fixture-editor"
        mode="stream"
        active={() => false}
        defaultValue="initial"
        autoFocus
        onRef={(r) => {
          editorRef = r;
        }}
        onChange={(md) => {
          changeCount.set(changeCount() + 1);
          lastMd.set(md);
        }}
        onSubmit={() => {
          submitMd.set(lastMd());
        }}
        onCancel={() => {
          cancelMd.set(lastMd());
        }}
      />
      <Text testID="change-count">{`changes:${changeCount()}`}</Text>
      <Text testID="last-md">{`md:${lastMd()}`}</Text>
      <Text testID="submit-md">{`submit:${submitMd()}`}</Text>
      <Text testID="cancel-md">{`cancel:${cancelMd()}`}</Text>
      <View
        testID="insert-char"
        onPress={() => {
          editorRef?.focus();
          editorRef?.session()?.run(insertContent("!"));
        }}
      >
        <Text>insert</Text>
      </View>
      <View
        testID="trigger-blur"
        onPress={() => {
          editorRef?.blur();
        }}
      >
        <Text>blur</Text>
      </View>
    </View>
  );
}

mount(RichMarkdownEditorFixture);
