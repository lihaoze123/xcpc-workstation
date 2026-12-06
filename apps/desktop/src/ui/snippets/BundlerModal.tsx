// Single-File C++ Bundler Modal: pick a local .cpp file or paste C++ source, manage -I
// include dirs, toggle compact mode, inspect live bundled output, copy or save as.

import { Clipboard, effect, Scroll, signal, Storage, Text, View } from "nsh";
import { Editor, Switch } from "nsh/base";
import { Preview } from "xcpc-workstation/native";
import { Icon } from "../Icon";
import { t } from "../i18n";
import { Btn, createTransientFlag, IconBtn, TruncText } from "../kit";
import { SectionEmpty } from "../layout";
import { Modal } from "../Modal";
import { bundlerModalOpen, preview } from "../store";
import { MONO, monoFont } from "../theme";
import {
  BUNDLER_PREFS_STORAGE_KEY,
  parseBundlerPrefs,
  parseJsonPayload,
  serializeBundlerPrefs,
} from "./snippetLogic";
import type { BundleResult } from "./types";

import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "../tokens";
export function BundlerModal() {
  const mode = signal<"file" | "paste">("paste");
  const filePath = signal<string>("");
  const sourceText = signal<string>("");
  const includeDirs = signal<string[]>([]);
  const compact = signal(false);
  const result = signal<BundleResult | undefined>(undefined);
  const errorText = signal<string | undefined>(undefined);
  const copied = createTransientFlag(1600);
  const saved = createTransientFlag(1600);
  const reloaded = createTransientFlag(1400);

  let hydrated = false;
  async function hydratePrefs() {
    if (hydrated) return;
    try {
      const raw = await Storage.getItem(BUNDLER_PREFS_STORAGE_KEY);
      if (raw) {
        const prefs = parseBundlerPrefs(raw);
        includeDirs.set(prefs.includeDirs);
        compact.set(prefs.compact);
        if (prefs.filePath) {
          filePath.set(prefs.filePath);
          mode.set("file");
        }
      }
    } catch {
      // Headless test environments may not expose Storage.
    } finally {
      hydrated = true;
    }
  }
  void hydratePrefs();

  function persistPrefs(next?: { filePath?: string; includeDirs?: string[]; compact?: boolean }) {
    const payload = serializeBundlerPrefs({
      filePath: next?.filePath ?? filePath(),
      includeDirs: next?.includeDirs ?? includeDirs(),
      compact: next?.compact ?? compact(),
    });
    try {
      void Storage.setItem(BUNDLER_PREFS_STORAGE_KEY, payload).catch(() => {});
    } catch {
      // Headless test environments may not expose Storage.
    }
  }

  function runBundle(): boolean {
    const dirs = includeDirs();
    const isCompact = compact();
    if (mode() === "file" && filePath().trim()) {
      const res = preview.bundleLocalFileJson(filePath().trim(), dirs, isCompact);
      const parsed = parseJsonPayload<BundleResult>(res);
      if (parsed) {
        result.set(parsed);
        errorText.set(undefined);
        return true;
      } else {
        result.set(undefined);
        errorText.set(res.error ?? t("snippets.error.bundleFailed"));
        return false;
      }
    }
    const src = sourceText();
    if (!src.trim()) {
      result.set(undefined);
      errorText.set(undefined);
      return false;
    }
    const res = preview.bundleLocalSourceJson(src, null, dirs, isCompact);
    const parsed = parseJsonPayload<BundleResult>(res);
    if (parsed) {
      result.set(parsed);
      errorText.set(undefined);
      return true;
    } else {
      result.set(undefined);
      errorText.set(res.error ?? t("snippets.error.bundleFailed"));
      return false;
    }
  }

  effect(() => {
    if (!bundlerModalOpen()) return;
    void mode();
    void filePath();
    void sourceText();
    void includeDirs();
    void compact();
    runBundle();
  });

  async function pickSourceFile() {
    const picked = await preview.pickCppFile({
      title: t("snippets.bundler.pickFile"),
    });
    if (picked.cancelled || picked.paths.length === 0) return;
    const nextPath = picked.paths[0];
    mode.set("file");
    filePath.set(nextPath);
    persistPrefs({ filePath: nextPath });
  }

  function reloadFile() {
    if (mode() !== "file" || !filePath().trim()) return;
    if (runBundle()) reloaded.trigger();
  }

  async function addIncludeDir() {
    const picked = await preview.pickFolder({
      title: t("snippets.bundler.addIncludeDir"),
    });
    if (picked.cancelled || !picked.path) return;
    if (!includeDirs().includes(picked.path)) {
      const next = [...includeDirs(), picked.path];
      includeDirs.set(next);
      persistPrefs({ includeDirs: next });
    }
  }

  function removeIncludeDir(dir: string) {
    const next = includeDirs().filter((d) => d !== dir);
    includeDirs.set(next);
    persistPrefs({ includeDirs: next });
  }

  function copyOutput() {
    const code = result()?.code;
    if (!code) return;
    void Clipboard.writeText(code);
    copied.trigger();
  }

  async function saveOutput() {
    const code = result()?.code;
    if (!code) return;
    const res = await Preview.saveTextFileDialog(code, "bundled.cpp", {
      title: t("snippets.bundler.saveAs"),
    });
    if (res.ok) saved.trigger();
  }

  return (
    <Modal
      open={bundlerModalOpen()}
      onClose={() => bundlerModalOpen.set(false)}
      width={780}
      testID="bundler-modal"
    >
      <View style={{ padding: SPACE[16], gap: SPACE[12] }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
          <View
            style={{ width: 32, height: CONTROL.lg, borderRadius: RADIUS.md, alignItems: "center", justifyContent: "center", flexShrink: 0 }}
            class="bg-muted"
          >
            <Icon name="combine" size="md" tone="foreground" />
          </View>
          <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("snippets.bundler.title")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
              {t("snippets.bundler.desc")}
            </Text>
          </View>
          <IconBtn icon="x" size="sm" tone="muted-foreground" onPress={() => bundlerModalOpen.set(false)} />
        </View>

        <View style={{ flexDirection: "row", alignItems: "center", flexWrap: "wrap", gap: SPACE[8] }}>
          <Btn icon="folderOpen" label={t("snippets.bundler.pickFile")} onPress={() => void pickSourceFile()} />
          <Btn icon="folderPlus" label={t("snippets.bundler.addIncludeDir")} onPress={() => void addIncludeDir()} />
          <View style={{ flex: 1 }} />
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
              {t("snippets.bundler.compact")}
            </Text>
            <Switch
              checked={compact()}
              onChange={(e) => {
                compact.set(e.checked);
                persistPrefs({ compact: e.checked });
              }}
              trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
              thumbClass="size-[14px] m-[2px] rounded-full bg-primary-foreground shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
            />
          </View>
        </View>

        <If when={includeDirs().length > 0}>
          <View style={{ flexDirection: "row", flexWrap: "wrap", alignItems: "center", gap: SPACE[6] }}>
            <Each of={includeDirs()} key={(d) => d}>
              {(dir) => (
                <View
                  style={{
                    height: CONTROL.sm,
                    paddingLeft: SPACE[8],
                    paddingRight: SPACE[4],
                    borderRadius: RADIUS.xs,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[4],
                  }}
                  class="bg-muted"
                >
                  <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
                    {dir()}
                  </Text>
                  <IconBtn icon="x" size="sm" onPress={() => removeIncludeDir(dir())} />
                </View>
              )}
            </Each>
          </View>
        </If>

        <If when={mode() === "file" && !!filePath()}>
          <View
            style={{
              height: CONTROL.lg,
              paddingLeft: SPACE[12],
              paddingRight: SPACE[6],
              borderRadius: RADIUS.sm,
              borderWidth: 1,
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[8],
            }}
            class="border-border bg-muted/50"
          >
            <Icon name="fileText" size="sm" tone="secondary-foreground" />
            <TruncText
              style={{ flex: 1, minWidth: 0, fontSize: FONT_SIZE.caption, fontFamily: MONO, numberOfLines: 1, textOverflow: "ellipsis" }}
              class="text-foreground"
            >
              {filePath()}
            </TruncText>
            <Btn
              testID="bundler-reload-btn"
              size="sm"
              variant="outline"
              icon={reloaded.active() ? "check" : "refreshCw"}
              label={reloaded.active() ? t("snippets.bundler.reloaded") : t("snippets.bundler.reload")}
              onPress={reloadFile}
            />
            <IconBtn
              icon="x"
              size="sm"
              onPress={() => {
                filePath.set("");
                mode.set("paste");
                persistPrefs({ filePath: "" });
              }}
            />
          </View>
        </If>

        <View style={{ flexDirection: "row", gap: SPACE[12], height: 340 }}>
          <If when={mode() === "paste"}>
            <View style={{ flex: 1, borderRadius: RADIUS.md, borderWidth: 1, overflow: "hidden" }} class="border-border bg-card">
              <Editor
                class="bg-card"
                style={{ flex: 1 }}
                value={sourceText()}
                language="cpp"
                placeholder={t("snippets.bundler.inputPlaceholder")}
                fontFamily={monoFont()}
                fontSize={13}
                lineHeight={20}
                scrollBeyondLastLine={80}
                onChange={(e) => sourceText.set(e.value)}
                classes={{ gutter: "pl-2 pr-1", content: "pl-2" }}
              />
            </View>
          </If>

          <View style={{ flex: 1, borderRadius: RADIUS.md, borderWidth: 1, overflow: "hidden" }} class="border-border bg-card">
            <If
              when={!errorText()}
              else={
                <Scroll style={{ flex: 1 }} contentStyle={{ padding: SPACE[12] }}>
                  <View style={{ flexDirection: "row", alignItems: "flex-start", gap: SPACE[8] }}>
                    <Icon name="circleAlert" size="md" tone="destructive" />
                    <Text style={{ flex: 1, fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontFamily: MONO }} class="text-destructive">
                      {errorText()}
                    </Text>
                  </View>
                </Scroll>
              }
            >
              <If
                when={Boolean(result()?.code)}
                else={
                  <SectionEmpty message={t("snippets.bundler.outputPlaceholder")} style={{ flex: 1 }} />
                }
              >
                <Editor
                  class="bg-card"
                  style={{ flex: 1 }}
                  value={result()?.code ?? ""}
                  language="cpp"
                  readOnly
                  fontFamily={monoFont()}
                  fontSize={13}
                  lineHeight={20}
                  activeLine={false}
                  scrollBeyondLastLine={80}
                  classes={{ gutter: "pl-2 pr-1", content: "pl-2" }}
                />
              </If>
            </If>
          </View>
        </View>

        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
          <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground">
            {result() ? t("snippets.bundler.inlinedCount", { count: (result()?.inlined_files ?? []).length }) : ""}
          </Text>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <Btn
              variant="outline"
              icon={saved.active() ? "check" : "fileDown"}
              label={saved.active() ? t("snippets.bundler.saved") : t("snippets.bundler.saveAs")}
              disabled={!result()?.code}
              onPress={() => void saveOutput()}
              style={{ minWidth: 92 }}
            />
            <Btn
              variant="primary"
              icon={copied.active() ? "check" : "copy"}
              label={copied.active() ? t("snippets.action.copied") : t("snippets.bundler.copyOutput")}
              disabled={!result()?.code}
              onPress={copyOutput}
              style={{ minWidth: 124 }}
            />
          </View>
        </View>
      </View>
    </Modal>
  );
}
