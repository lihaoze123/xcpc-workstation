// Single-slot bottom-right toast for long-running user-triggered tasks and menu/shortcut
// completions (design-system §6.5 tier 3). New notifications replace the current one rather
// than stacking, hover pauses auto-dismiss, and when the PDF preview zoom pill is visible
// the toast lifts above it so it never overlaps preview controls.

import { cleanup, Clipboard, effect, signal, Text, View } from "nsh";
import { t } from "./i18n";
import { Icon } from "./Icon";
import { FOCUS_RING, TruncText } from "./kit";
import { resolveErrorPresentation, type ErrorToastInput, type ResolveErrorOptions } from "./logic";
import { popoverShadow } from "./theme";
import {
  colorTransition,
  FONT_SIZE,
  FONT_WEIGHT,
  isReducedMotion,
  LINE_HEIGHT,
  overlayCloseMs,
  overlayTransition,
  RADIUS,
  SPACE,
  toastTransform,
} from "./tokens";

export type { ErrorToastInput };

export type ToastTone = "success" | "issues" | "info";

export const DEFAULT_ISSUES_TOAST_MS = 7000;
export const DEFAULT_TOAST_MS = 3000;

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface ToastPayload {
  id: number;
  tone: ToastTone;
  text: string;
  /** Optional structured error details copied by the Copy Details control. */
  details?: string;
  action?: ToastAction;
  durationMs: number;
}

export interface ErrorToastOptions extends ResolveErrorOptions {
  /** Optional primary recovery action shown alongside Copy Details. */
  action?: ToastAction;
  /** Optional auto-dismiss duration override in ms. */
  durationMs?: number;
}

const activeToast = signal<ToastPayload | undefined>(undefined);
const toastBottomLift = signal(false);

let nextToastId = 1;
let dismissTimer: number | undefined;
let hovered = false;

function scheduleDismiss(payload: ToastPayload) {
  clearTimeout(dismissTimer);
  dismissTimer = setTimeout(() => {
    if (activeToast()?.id === payload.id && !hovered) {
      activeToast.set(undefined);
    }
  }, payload.durationMs);
}

/** Shows a single-slot toast in the bottom-right corner, replacing any active toast. */
export function showToast(opts: {
  tone: ToastTone;
  text: string;
  details?: string;
  action?: ToastAction;
  durationMs?: number;
}): void {
  const durationMs = opts.durationMs ?? (opts.tone === "issues" ? DEFAULT_ISSUES_TOAST_MS : DEFAULT_TOAST_MS);
  const payload: ToastPayload = {
    id: nextToastId++,
    tone: opts.tone,
    text: opts.text,
    details: opts.details?.trim() || undefined,
    action: opts.action,
    durationMs,
  };
  hovered = false;
  activeToast.set(payload);
  scheduleDismiss(payload);
}

/**
 * Shows a localized error toast (design-system §7.3): translates Core/plugin error codes and
 * raw messages through `resolveErrorPresentation`, and attaches structured `errorDetails` for Copy Details.
 */
export function showErrorToast(error: ErrorToastInput, opts?: ErrorToastOptions): void {
  const { text, details } = resolveErrorPresentation(error, opts);

  showToast({
    tone: "issues",
    text,
    details,
    action: opts?.action,
    durationMs: opts?.durationMs,
  });
}

/** Dismisses the currently visible toast immediately. */
export function dismissToast(): void {
  clearTimeout(dismissTimer);
  dismissTimer = undefined;
  hovered = false;
  activeToast.set(undefined);
}

/** Lifts the toast above the preview canvas's bottom-right zoom pill when preview is visible. */
export function setToastBottomLift(lifted: boolean): void {
  if (toastBottomLift() !== lifted) toastBottomLift.set(lifted);
}

/** Reads the current toast payload (for tests). */
export function currentToast(): ToastPayload | undefined {
  return activeToast();
}

export function ToastHost() {
  const rendered = signal<ToastPayload | undefined>(activeToast());
  const shown = signal(false);
  const closing = signal(false);
  const copied = signal(false);
  let raf: number | undefined;
  let unmountTimer: number | undefined;
  let copyTimer: number | undefined;

  effect(() => {
    const next = activeToast();
    if (raf !== undefined) {
      cancelAnimationFrame(raf);
      raf = undefined;
    }
    clearTimeout(unmountTimer);
    if (next) {
      closing.set(false);
      if (rendered()?.id !== next.id) {
        copied.set(false);
        clearTimeout(copyTimer);
      }
      rendered.set(next);
      if (isReducedMotion()) {
        shown.set(true);
      } else {
        raf = requestAnimationFrame(() => {
          raf = undefined;
          shown.set(true);
        });
      }
    } else if (rendered()) {
      closing.set(true);
      shown.set(false);
      const dur = overlayCloseMs();
      if (dur === 0) {
        rendered.set(undefined);
        closing.set(false);
      } else {
        unmountTimer = setTimeout(() => {
          rendered.set(undefined);
          closing.set(false);
        }, dur);
      }
    }
  });

  cleanup(() => {
    if (raf !== undefined) cancelAnimationFrame(raf);
    clearTimeout(unmountTimer);
    clearTimeout(copyTimer);
  });

  return (
    <If when={rendered()}>
      {(item) => (
        <View
          testID="app-toast"
          onMouseEnter={() => {
            hovered = true;
            clearTimeout(dismissTimer);
          }}
          onMouseLeave={() => {
            hovered = false;
            const cur = activeToast();
            if (cur) scheduleDismiss({ ...cur, durationMs: 1200 });
          }}
          class="bg-popover border border-border"
          style={{
            position: "absolute",
            right: 20,
            bottom: 20,
            maxWidth: item().tone === "issues" ? 460 : 420,
            minHeight: 36,
            paddingLeft: SPACE[12],
            paddingRight: SPACE[12],
            paddingTop: SPACE[8],
            paddingBottom: SPACE[8],
            borderRadius: RADIUS.md,
            flexDirection: "row",
            alignItems: "center",
            gap: SPACE[8],
            boxShadow: popoverShadow(),
            opacity: shown() ? 1 : 0,
            transform: toastTransform(shown() || closing(), toastBottomLift() ? -48 : 0),
            ...overlayTransition(!closing()),
          }}
        >
          <If when={item().tone === "success"}>
            <Icon name="check" size="sm" tone="chart-2" />
          </If>
          <If when={item().tone === "issues"}>
            <View style={{ width: 7, height: 7, borderRadius: RADIUS.xs, flexShrink: 0 }} class="bg-destructive" />
          </If>
          <If when={item().tone === "info"}>
            <Icon name="info" size="sm" tone="secondary-foreground" />
          </If>
          <TruncText
            testID="app-toast-text"
            style={{
              flexShrink: 1,
              minWidth: 0,
              fontSize: FONT_SIZE.body,
              lineHeight: LINE_HEIGHT.body,
              numberOfLines: item().tone === "issues" ? 2 : 1,
              textOverflow: "ellipsis",
              fontVariant: ["tabular-nums"],
            }}
            class="text-foreground"
          >
            {item().text}
          </TruncText>
          <If when={item().action}>
            {(act) => (
              <View
                testID="app-toast-action"
                onPress={() => {
                  const run = act().run;
                  dismissToast();
                  run();
                }}
                class={FOCUS_RING}
                style={{ borderRadius: RADIUS.xs, flexShrink: 0, paddingLeft: SPACE[4], paddingRight: SPACE[4] }}
              >
                <Text
                  style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold }}
                  class="text-ring"
                >
                  {act().label}
                </Text>
              </View>
            )}
          </If>
          <If when={item().details}>
            {(details) => (
              <View
                testID="app-toast-copy-details"
                onPress={() => {
                  const text = details();
                  if (!text) return;
                  void Clipboard.writeText(text).then(() => {
                    copied.set(true);
                    clearTimeout(copyTimer);
                    copyTimer = setTimeout(() => copied.set(false), 1200);
                  });
                }}
                class={FOCUS_RING}
                style={{ borderRadius: RADIUS.xs, flexShrink: 0, paddingLeft: SPACE[4], paddingRight: SPACE[4] }}
              >
                <Text
                  style={{ fontSize: FONT_SIZE.caption }}
                  class="text-muted-foreground hover:text-secondary-foreground"
                >
                  {copied() ? t("common.copied") : t("common.copyDetails")}
                </Text>
              </View>
            )}
          </If>
          <If when={item().tone === "issues"}>
            <View
              testID="app-toast-dismiss"
              onPress={() => dismissToast()}
              class={`hover:bg-accent active:bg-accent ${FOCUS_RING}`}
              style={{
                width: 20,
                height: 20, // token-exempt: compact inline toast dismiss icon button
                borderRadius: RADIUS.xs,
                flexShrink: 0,
                alignItems: "center",
                justifyContent: "center",
                ...colorTransition(),
              }}
            >
              <Icon name="x" size="sm" tone="muted-foreground" />
            </View>
          </If>
        </View>
      )}
    </If>
  );
}
