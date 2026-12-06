// 窄侧条小窗 (Phase 11C §4.4)：工作台「弹出小窗」拆出的约 380pt 宽独立窗口，贴在外部编辑器旁。
// 与主窗口共享 benchStore 的同一份信号：题名 + 停表、一排动作（运行 / ASan / 复制展开版 /
// 外部打开 / 标为已过 / 置顶），下面是只读的紧凑样例结果。不在小窗里编辑样例、对拍或改代码。

import { Scroll, signal, Text, View } from "nsh";
import { isAvailable as desktopAvailable, Window, type WindowRef } from "nsh/desktop";
import { t } from "../i18n";
import { IconBtn, tip, TruncText } from "../kit";
import { showToast } from "../Toast";
import { TitleBar, useWindowTitle } from "../TitleBar";
import { SPACE, TYPE } from "../tokens";
import { benchBusy, benchDetail, benchMarked, markDone, openInEditor, runBench } from "./benchStore";
import { SampleList } from "./SampleList";
import { CopyBundledButton, RunButton, RunSummary, StopwatchPill } from "./Workbench";

export const BENCH_MINI_WINDOW_ID = "practice-mini";

/** Whether the mini window floats above other windows. */
export const benchMiniPinned = signal(false);
let miniRef: WindowRef | null = null;

function setPinned(next: boolean) {
  benchMiniPinned.set(next);
  try {
    (Window.get(BENCH_MINI_WINDOW_ID) ?? miniRef)?.set({ level: next ? "floating" : "normal" });
  } catch {
    // Headless.
  }
}

export function BenchMiniContent() {
  useWindowTitle(() => benchDetail()?.meta.title ?? t("bench.miniTitle"));
  return (
    <View testID="bench-mini" class="bg-background" style={{ flex: 1, minHeight: 0, flexDirection: "column" }}>
      <TitleBar
        leading={
          <TruncText style={{ ...TYPE.body, fontWeight: "600", flexShrink: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-foreground">
            {benchDetail()?.meta.title ?? t("bench.miniEmpty")}
          </TruncText>
        }
        trailing={<StopwatchPill testID="bench-mini-stopwatch" />}
      />
      <If
        when={benchDetail()}
        else={
          <View style={{ flex: 1, alignItems: "center", justifyContent: "center", padding: SPACE[20] }}>
            <Text style={{ ...TYPE.caption, textAlign: "center" }} class="text-muted-foreground">
              {t("bench.miniEmptyHint")}
            </Text>
          </View>
        }
      >
        <View class="border-b border-border" style={{ flexShrink: 0, paddingHorizontal: SPACE[12], paddingVertical: SPACE[8], gap: SPACE[8] }}>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4] }}>
            <RunButton testID="bench-mini-run" size="sm" />
            <IconBtn testID="bench-mini-asan" icon="shieldCheck" size="sm" disabled={Boolean(benchBusy())} tooltip={tip(t("bench.runSanitized"))} onPress={() => void runBench(true)} />
            <CopyBundledButton testID="bench-mini-copy" />
            <IconBtn testID="bench-mini-editor" icon="squareCode" size="sm" tooltip={tip(t("bench.openEditor"))} onPress={() => openInEditor()} />
            <View style={{ flex: 1 }} />
            <IconBtn
              testID="bench-mini-mark"
              icon="check"
              size="sm"
              tone={benchMarked() ? "chart-2" : undefined}
              disabled={benchMarked()}
              tooltip={tip(benchMarked() ? t("bench.marked") : t("bench.mark"))}
              onPress={() => {
                if (markDone()) showToast({ tone: "success", text: t("bench.markedToast") });
              }}
            />
            <IconBtn
              testID="bench-mini-pin"
              icon={benchMiniPinned() ? "pinOff" : "pin"}
              size="sm"
              tooltip={tip(benchMiniPinned() ? t("bench.unpin") : t("bench.pin"))}
              onPress={() => setPinned(!benchMiniPinned())}
            />
          </View>
          <RunSummary testID="bench-mini-summary" />
        </View>
        <Scroll smoothWheel style={{ flex: 1, minHeight: 0 }} contentStyle={{ padding: SPACE[8] }}>
          <SampleList compact readOnly />
        </Scroll>
      </If>
    </View>
  );
}

/** Opens (or focuses) the mini window. */
export function openBenchMini(): void {
  if (!desktopAvailable) return;
  const existing = Window.get(BENCH_MINI_WINDOW_ID);
  if (existing) {
    existing.focus();
    return;
  }
  try {
    miniRef = Window.open(BenchMiniContent, {
      id: BENCH_MINI_WINDOW_ID,
      title: benchDetail()?.meta.title ?? t("bench.miniTitle"),
      titleBar: { style: "hidden", height: 44 },
      defaultSize: { width: 380, height: 640 },
      minSize: { width: 340, height: 360 },
      level: benchMiniPinned() ? "floating" : "normal",
      restoreBounds: true,
    });
    const ref = miniRef;
    ref.on("close", () => {
      if (miniRef === ref) miniRef = null;
    });
  } catch {
    miniRef = null;
  }
}

/** Closes the mini window (when the workbench closes). */
export function closeBenchMini(): void {
  if (!desktopAvailable) return;
  try {
    (Window.get(BENCH_MINI_WINDOW_ID) ?? miniRef)?.close();
  } catch {
    // Already closed.
  }
  miniRef = null;
}
