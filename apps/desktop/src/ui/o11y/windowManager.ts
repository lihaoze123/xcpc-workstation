// Multi-window lifecycle manager for the independent `XCPC 诊断` window (NSH 0.7).

import { cleanup, platform } from "nsh";
import { Application, currentWindow, isAvailable as desktopAvailable, Window, type WindowRef } from "nsh/desktop";
import { t } from "../i18n";
import { preview } from "../store/bridge";
import { flushAllBeforeQuit } from "../store/workspace";
import { closeBenchMini } from "../practice/miniWindow";
import { DiagnosticsWindowContent } from "./DiagnosticsWindow";
import {
  diagnosticsOpen,
  isO11yEnvEnabled,
  o11yLog,
  startLiveDiagnostics,
  stopLiveDiagnostics,
} from "./telemetry";

export const DIAGNOSTICS_WINDOW_ID = "diagnostics";

let diagWindowRef: WindowRef | null = null;

/** Opens (or focuses) the independent developer diagnostics window and activates Live Diagnostics. */
export function openDiagnosticsWindow(): void {
  if (desktopAvailable) {
    const existing = Window.get(DIAGNOSTICS_WINDOW_ID);
    if (existing) {
      existing.focus();
      if (!diagnosticsOpen()) startLiveDiagnostics();
      return;
    }
    startLiveDiagnostics();
    try {
      const ref = Window.open(DiagnosticsWindowContent, {
        id: DIAGNOSTICS_WINDOW_ID,
        title: t("o11y.windowTitle"),
        titleBar: { style: "hidden", height: 44 },
        defaultSize: { width: 1120, height: 740 },
        minSize: { width: 920, height: 540 },
        restoreBounds: true,
      });
      diagWindowRef = ref;
      ref.on("close", () => {
        if (diagWindowRef === ref) diagWindowRef = null;
        stopLiveDiagnostics();
        setTimeout(() => {
          if (typeof preview.reclaimMemory === "function") {
            preview.reclaimMemory(false);
          }
        }, 300);
      });
      o11yLog("info", "ui", "Diagnostics window opened");
    } catch (err) {
      stopLiveDiagnostics();
      o11yLog("error", "ui", "Failed to open diagnostics window", {
        error: err instanceof Error ? err.message : String(err),
      });
    }
    return;
  }

  // Headless / non-desktop fallback (tests): toggle live diagnostics state directly.
  startLiveDiagnostics();
}

/** Closes the diagnostics window if open and reverts cleanly to Always-On Ring mode. */
export function closeDiagnosticsWindow(): void {
  if (desktopAvailable) {
    const existing = Window.get(DIAGNOSTICS_WINDOW_ID) ?? diagWindowRef;
    diagWindowRef = null;
    if (existing) {
      try {
        existing.close();
      } catch {
        // Ignore if already closed.
      }
    }
  }
  stopLiveDiagnostics();
}

/** Toggles or focuses the diagnostics window. */
export function toggleDiagnosticsWindow(): void {
  if (diagnosticsOpen()) {
    const existing = desktopAvailable ? Window.get(DIAGNOSTICS_WINDOW_ID) : null;
    if (existing) {
      existing.focus();
      return;
    }
    closeDiagnosticsWindow();
  } else {
    openDiagnosticsWindow();
  }
}

export interface MainWindowLifecycleHost {
  set(attributes: { closeOnPress?: boolean }): void;
  show(): void;
  hide(): void;
  focus(): void;
  on(event: "close", listener: () => void): () => void;
  on(event: "closePress", listener: () => void): () => void;
}

export interface ApplicationLifecycleHost {
  quit(): void;
  cancelQuitRequest(): void;
  on(event: "reopen", listener: () => void): () => void;
  on(event: "quitRequest", listener: () => void): () => void;
}

/**
 * Wires main-window close, macOS hide-to-Dock/reopen, and cancellable quitRequest handlers.
 * On macOS (`QuitMode::Platform`), closing the implicit main window destroys it while leaving
 * the app running in the Dock with no way to reopen; intercepting `closePress` to hide the
 * window and restoring it on `Application.on("reopen")` preserves native macOS Dock behavior.
 */
export function bindMainWindowLifecycle(
  mainWin: MainWindowLifecycleHost,
  app: ApplicationLifecycleHost,
  isMacOs: boolean,
  hooks: {
    flushBeforeQuit: () => boolean;
    closeDiagnostics: () => void;
  },
): () => void {
  const unsubs: Array<() => void> = [];

  if (isMacOs) {
    mainWin.set({ closeOnPress: false });
    unsubs.push(
      mainWin.on("closePress", () => {
        hooks.flushBeforeQuit();
        mainWin.hide();
      }),
    );
  }

  unsubs.push(
    mainWin.on("close", () => {
      hooks.flushBeforeQuit();
      hooks.closeDiagnostics();
    }),
  );

  unsubs.push(
    app.on("reopen", () => {
      mainWin.show();
      mainWin.focus();
    }),
  );

  // NSH 0.7 cancellable quitRequest: atomically flush pending studio/snippet/prefs edits
  // before approving quit; if an unresolved save conflict exists, cancel quit and bring the
  // main window back so the user can see and resolve it.
  unsubs.push(
    app.on("quitRequest", () => {
      if (hooks.flushBeforeQuit()) {
        hooks.closeDiagnostics();
        app.quit();
      } else {
        app.cancelQuitRequest();
        mainWin.show();
        mainWin.focus();
      }
    }),
  );

  return () => {
    for (const unsub of unsubs) {
      unsub();
    }
  };
}

/**
 * Binds the main window's close/reopen lifecycle and cancellable quitRequest handling.
 * Also auto-opens the diagnostics window when launched with `XCPC_O11Y=1`.
 */
export function bindDiagnosticsLifecycle(): void {
  if (desktopAvailable) {
    try {
      const mainWin = currentWindow();
      const dispose = bindMainWindowLifecycle(mainWin, Application, platform.os === "macos", {
        flushBeforeQuit: flushAllBeforeQuit,
        closeDiagnostics: () => {
          closeDiagnosticsWindow();
          closeBenchMini();
        },
      });
      cleanup(dispose);
    } catch {
      // Headless / test environment without desktop window host.
    }
  }

  if (isO11yEnvEnabled()) {
    setTimeout(() => {
      openDiagnosticsWindow();
    }, 50);
  }
}
