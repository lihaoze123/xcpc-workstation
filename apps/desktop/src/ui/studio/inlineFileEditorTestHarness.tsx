// Headless harness for InlineFileEditor flush-on-switch, conflict preservation, and quit flusher.

import "../theme";
import { mount, signal, Text, View } from "nsh";
import { languagePref } from "../i18n";
import { flushAllBeforeQuit } from "../store/workspace";
import { SPACE } from "../tokens";
import { clearPreservedInlineDrafts, InlineFileEditor, type InlineFileIo } from "./BuildDetailPane";

languagePref.set("zh-CN");
clearPreservedInlineDrafts();

interface DiskFile {
  content: string;
  hash: string;
}

const disk = new Map<string, DiskFile>([
  ["p1:std.cpp", { content: "int main() { return 0; }", hash: "hash-std-1" }],
  ["p1:checker.cpp", { content: "// checker", hash: "hash-chk-1" }],
]);

let failNextWrite = false;
let saveCalls = 0;

export default function InlineFileEditorHarness() {
  const relPath = signal("std.cpp");
  const mounted = signal(true);
  const savedCount = signal(0);
  const quitResult = signal("quit:none");
  const diskVersion = signal(0);

  const fileIo: InlineFileIo = {
    readPackageFile(slug, rel) {
      const f = disk.get(`${slug}:${rel}`);
      if (!f) {
        return {
          ok: false,
          content: "",
          contentHash: "",
          sizeBytes: 0,
          tooLarge: false,
          code: "not_found",
          error: "missing",
        };
      }
      return {
        ok: true,
        content: f.content,
        contentHash: f.hash,
        sizeBytes: f.content.length,
        tooLarge: false,
      };
    },
    savePackageFile(slug, rel, content, expectedHash) {
      saveCalls += 1;
      const key = `${slug}:${rel}`;
      const cur = disk.get(key);
      if (failNextWrite) {
        failNextWrite = false;
        return { ok: false, conflict: false, contentHash: cur?.hash ?? "", code: "io_error", error: "disk full" };
      }
      if (expectedHash && cur && cur.hash !== expectedHash) {
        return { ok: false, conflict: true, contentHash: cur.hash };
      }
      const nextHash = `hash-${saveCalls}`;
      disk.set(key, { content, hash: nextHash });
      diskVersion.set(diskVersion() + 1);
      return { ok: true, conflict: false, contentHash: nextHash };
    },
  };

  return (
    <View style={{ flex: 1, gap: SPACE[8], padding: SPACE[8] }} class="bg-card">
      <View style={{ flexDirection: "row", gap: SPACE[8] }}>
        <Text testID="switch-std" onPress={() => relPath.set("std.cpp")}>
          Std
        </Text>
        <Text testID="switch-checker" onPress={() => relPath.set("checker.cpp")}>
          Checker
        </Text>
        <Text
          testID="external-modify-std"
          onPress={() => {
            disk.set("p1:std.cpp", { content: "// external disk change", hash: "hash-std-external" });
            diskVersion.set(diskVersion() + 1);
          }}
        >
          ExternalStd
        </Text>
        <Text
          testID="fail-next-write"
          onPress={() => {
            failNextWrite = true;
          }}
        >
          FailNext
        </Text>
        <Text testID="toggle-mount" onPress={() => mounted.set(!mounted())}>
          ToggleMount
        </Text>
        <Text
          testID="trigger-quit-flush"
          onPress={() => quitResult.set(`quit:${flushAllBeforeQuit() ? "allow" : "block"}`)}
        >
          QuitFlush
        </Text>
      </View>

      <View style={{ flexDirection: "row", gap: SPACE[8] }}>
        <Text testID="disk-std">{`disk-std:${diskVersion() >= 0 ? (disk.get("p1:std.cpp")?.content ?? "") : ""}`}</Text>
        <Text testID="disk-checker">{`disk-checker:${diskVersion() >= 0 ? (disk.get("p1:checker.cpp")?.content ?? "") : ""}`}</Text>
        <Text testID="saved-count">{`saved:${savedCount()}`}</Text>
        <Text testID="quit-result">{quitResult()}</Text>
      </View>

      <If when={mounted()}>
        <InlineFileEditor
          problemId="p1"
          relPath={relPath()}
          readOnly={false}
          title={relPath()}
          onSaved={() => savedCount.set(savedCount() + 1)}
          onOpenExternal={() => {}}
          fileIo={fileIo}
        />
      </If>
    </View>
  );
}

mount(InlineFileEditorHarness);
