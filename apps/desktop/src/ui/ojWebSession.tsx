// Desktop WebView login window & hidden same-origin fetch proxy for OJ plugins (`[oj.web_login]`).
//
// Why this architecture:
// NSH 0.7's `<WebView>` persists cookies per app ID (WebKitGTK on Linux, WebView2 on Windows)
// without exposing a raw CookieManager API, while `document.cookie` cannot read `HttpOnly`
// session or anti-bot cookies (`__client_id`, `t`, `UOJSESSID`, `cf_clearance`).
// Keeping a lightweight hidden `<WebView>` per logged-in origin and proxying same-origin
// `host.http.fetch` calls through an in-page `fetch(..., { credentials: "include" })`
// transparently inherits all `HttpOnly`, session, and Cloudflare cookies across Linux & Windows.
//
// Note on script evaluation:
// NSH 0.7.1's Linux WebKitGTK backend sets `web_evaluate: false` (so `WebViewRef.evaluate()`
// rejects with `ERR_FEATURE_UNAVAILABLE_ON_PLATFORM`), while `injectJavaScript()` +
// `window.nsh.postMessage()` (`onMessage`) is supported uniformly across Linux, macOS, and Windows.
// We therefore evaluate scripts through a lightweight request/response `postMessage` bridge.

import { cleanup, effect, signal, Text, View, WebView, type WebViewRef } from "nsh";
import { isAvailable as desktopAvailable, Window, type WindowRef } from "nsh/desktop";
import {
  Preview,
  type WebFetchRequestJs,
  type WebviewSandboxStatusJs,
} from "xcpc-workstation/native";
import { t } from "./i18n";
import { Btn } from "./kit";
import { cachedPluginsOverview, preview } from "./store";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, SPACE } from "./tokens";
import { parseJsonOpt, type OjMetaSpec, type OjWebLoginSpec } from "./training/difficulty";
import { platformDisplayName } from "./training/types";

export interface OpenOjWebLoginOptions {
  pluginId: string;
  pluginName: string;
  webLogin: OjWebLoginSpec;
  currentHandle: string;
  onComplete: (result: { extractedHandle: string | null }) => void;
}

interface PendingEval {
  resolve: (value: unknown) => void;
  reject: (err: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

interface WebViewEvalBridge {
  evaluate: (ref: WebViewRef, expr: string, timeoutMs: number) => Promise<unknown>;
  handleMessage: (rawData: string) => boolean;
  dispose: () => void;
}

const EVAL_MSG_KEY = "__xcpc_wv_eval";

function createWebViewEvalBridge(): WebViewEvalBridge {
  const pending = new Map<string, PendingEval>();
  let seq = 0;

  const evaluate = (ref: WebViewRef, expr: string, timeoutMs: number): Promise<unknown> => {
    return new Promise((resolve, reject) => {
      const id = `ev_${++seq}_${Date.now()}`;
      const timer = setTimeout(() => {
        if (pending.delete(id)) {
          reject(new Error("WebView script evaluation timed out"));
        }
      }, Math.max(500, timeoutMs));
      pending.set(id, { resolve, reject, timer });

      const wrapped = `(async () => {
        const __post = (payload) => {
          if (window.nsh && typeof window.nsh.postMessage === "function") {
            window.nsh.postMessage(JSON.stringify(payload));
          }
        };
        try {
          const __val = await (${expr});
          __post({ ${EVAL_MSG_KEY}: ${JSON.stringify(id)}, ok: true, value: __val });
        } catch (e) {
          __post({
            ${EVAL_MSG_KEY}: ${JSON.stringify(id)},
            ok: false,
            error: String(e && e.message ? e.message : e),
          });
        }
      })();`;

      try {
        ref.injectJavaScript(wrapped);
      } catch (err) {
        clearTimeout(timer);
        pending.delete(id);
        reject(err instanceof Error ? err : new Error(String(err)));
      }
    });
  };

  const handleMessage = (rawData: string): boolean => {
    if (!rawData || !rawData.includes(EVAL_MSG_KEY)) return false;
    try {
      const msg = JSON.parse(rawData) as {
        [EVAL_MSG_KEY]?: unknown;
        ok?: boolean;
        value?: unknown;
        error?: string;
      };
      const id = typeof msg?.[EVAL_MSG_KEY] === "string" ? msg[EVAL_MSG_KEY] : null;
      if (!id) return false;
      const entry = pending.get(id);
      if (!entry) return true;
      pending.delete(id);
      clearTimeout(entry.timer);
      if (msg.ok) {
        entry.resolve(msg.value);
      } else {
        entry.reject(new Error(msg.error || "WebView script evaluation failed"));
      }
      return true;
    } catch {
      return false;
    }
  };

  const dispose = () => {
    for (const [, entry] of pending) {
      clearTimeout(entry.timer);
      entry.reject(new Error("WebView closed"));
    }
    pending.clear();
  };

  return { evaluate, handleMessage, dispose };
}

function normalizeOrigin(rawUrl: string): string | null {
  try {
    const parsed = new URL(rawUrl);
    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") return null;
    return parsed.origin;
  } catch {
    return null;
  }
}

export function effectiveWebLoginOrigin(webLogin: OjWebLoginSpec): string | null {
  return normalizeOrigin(webLogin.origin || webLogin.login_url);
}

/**
 * Checks whether the platform WebView sandbox (Linux WebKitGTK bubblewrap) can launch
 * safely without aborting the process.
 */
export function checkWebViewSandbox(): WebviewSandboxStatusJs {
  try {
    if (typeof Preview.webviewSandboxStatus === "function") {
      return Preview.webviewSandboxStatus();
    }
  } catch {
    // Fall through to available when running in a stubbed environment.
  }
  return { available: true, reason: "", detail: "" };
}

/** I18n key explaining why the WebView sandbox is unavailable for OJ web sign-in. */
export function webLoginSandboxMessageKey(
  status: WebviewSandboxStatusJs,
): "oj.accounts.webLoginSandboxAppArmor" | "oj.accounts.webLoginSandboxRestricted" {
  return status.reason === "apparmor_userns"
    ? "oj.accounts.webLoginSandboxAppArmor"
    : "oj.accounts.webLoginSandboxRestricted";
}

/** Localized explanation when WebView sandbox is unavailable for OJ web sign-in. */
export function webLoginSandboxMessage(status: WebviewSandboxStatusJs): string {
  return t(webLoginSandboxMessageKey(status));
}

// ── Hidden same-origin WebView fetch proxy ───────────────────────────────────

const extraProxyOrigins = signal<string[]>([]);
const proxyWebViewRefs = new Map<string, WebViewRef>();
const proxyLoadedOrigins = new Set<string>();
const proxyLoadWaiters = new Map<string, Array<() => void>>();
const proxyEvalBridge = createWebViewEvalBridge();

function notifyOriginLoaded(origin: string): void {
  proxyLoadedOrigins.add(origin);
  const waiters = proxyLoadWaiters.get(origin);
  if (waiters && waiters.length > 0) {
    proxyLoadWaiters.delete(origin);
    for (const resolve of waiters) resolve();
  }
}

function ensureOriginMounted(origin: string): void {
  const cur = extraProxyOrigins();
  if (!cur.includes(origin)) {
    extraProxyOrigins.set([...cur, origin]);
  }
}

function waitForOriginWebView(origin: string, timeoutMs: number): Promise<WebViewRef | null> {
  ensureOriginMounted(origin);
  const existing = proxyWebViewRefs.get(origin);
  if (existing && proxyLoadedOrigins.has(origin)) {
    return Promise.resolve(existing);
  }
  return new Promise((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      resolve(proxyWebViewRefs.get(origin) ?? null);
    };
    const timer = setTimeout(finish, timeoutMs);
    const list = proxyLoadWaiters.get(origin) ?? [];
    list.push(finish);
    proxyLoadWaiters.set(origin, list);
  });
}

function buildInPageFetchScript(req: WebFetchRequestJs): string {
  const payload = JSON.stringify({
    url: req.url,
    method: req.method || "GET",
    headersJson: req.headersJson || "{}",
    body: req.body ?? null,
    responseType: req.responseType || "text",
  });
  return `(async () => {
    try {
      const cfg = ${payload};
      const rawHeaders = JSON.parse(cfg.headersJson || "{}");
      const headers = {};
      for (const [k, v] of Object.entries(rawHeaders)) {
        const lk = String(k).toLowerCase();
        if (
          lk === "cookie" ||
          lk === "user-agent" ||
          lk === "host" ||
          lk === "origin" ||
          lk === "referer" ||
          lk === "content-length" ||
          lk === "connection" ||
          lk.startsWith("sec-") ||
          lk.startsWith("proxy-")
        ) {
          continue;
        }
        headers[k] = String(v);
      }
      const init = {
        method: cfg.method || "GET",
        headers,
        credentials: "include",
        redirect: "follow",
      };
      if (cfg.body != null && init.method !== "GET" && init.method !== "HEAD") {
        init.body = cfg.body;
      }
      const res = await fetch(cfg.url, init);
      const outHeaders = {};
      res.headers.forEach((v, k) => {
        outHeaders[k.toLowerCase()] = v;
      });
      if (cfg.responseType === "base64") {
        const buf = new Uint8Array(await res.arrayBuffer());
        let bin = "";
        for (let i = 0; i < buf.length; i++) bin += String.fromCharCode(buf[i]);
        return {
          ok: true,
          status: res.status,
          headers: outHeaders,
          body: "",
          bodyBase64: btoa(bin),
          error: null,
        };
      }
      const text = await res.text();
      return {
        ok: true,
        status: res.status,
        headers: outHeaders,
        body: text,
        bodyBase64: null,
        error: null,
      };
    } catch (e) {
      return {
        ok: false,
        status: 0,
        headers: {},
        body: "",
        bodyBase64: null,
        error: String(e && e.message ? e.message : e),
      };
    }
  })()`;
}

async function handleWebFetchRequest(req: WebFetchRequestJs): Promise<void> {
  const origin = normalizeOrigin(req.url);
  if (!origin) {
    preview.resolveWebFetchRequest(req.id, false, 0, "{}", "", null, `invalid url: ${req.url}`);
    return;
  }
  const sandbox = checkWebViewSandbox();
  if (!sandbox.available) {
    preview.resolveWebFetchRequest(
      req.id,
      false,
      0,
      "{}",
      "",
      null,
      webLoginSandboxMessage(sandbox),
    );
    return;
  }
  const ref = await waitForOriginWebView(origin, Math.min(12_000, Math.max(4_000, req.timeoutMs)));
  if (!ref) {
    preview.resolveWebFetchRequest(
      req.id,
      false,
      0,
      "{}",
      "",
      null,
      `WebView session not ready for ${origin}`,
    );
    return;
  }
  try {
    const evalVal = await proxyEvalBridge.evaluate(
      ref,
      buildInPageFetchScript(req),
      Math.max(5_000, req.timeoutMs),
    );
    const val = (evalVal ?? null) as {
      ok?: boolean;
      status?: number;
      headers?: Record<string, string>;
      body?: string;
      bodyBase64?: string | null;
      error?: string | null;
    } | null;
    if (!val || !val.ok) {
      preview.resolveWebFetchRequest(
        req.id,
        false,
        0,
        "{}",
        "",
        null,
        val?.error ?? "WebView fetch returned empty result",
      );
      return;
    }
    preview.resolveWebFetchRequest(
      req.id,
      true,
      Number(val.status ?? 0),
      JSON.stringify(val.headers ?? {}),
      String(val.body ?? ""),
      val.bodyBase64 ?? null,
      null,
    );
  } catch (err) {
    preview.resolveWebFetchRequest(
      req.id,
      false,
      0,
      "{}",
      "",
      null,
      err instanceof Error ? err.message : String(err),
    );
  }
}

/**
 * Invisible host component mounted once in `App.tsx`.
 * Keeps one lightweight 0×0 `<WebView>` per web-logged-in OJ origin so WebKitGTK/WebView2
 * preserves session cookies and handles queued `host.http.fetch` proxy requests from Rust.
 */
export function OjWebFetchProxyHost() {
  if (!desktopAvailable || typeof preview.nextWebFetchRequest !== "function") {
    return null;
  }

  const activeOrigins = (): string[] => {
    if (!checkWebViewSandbox().available) return [];
    const set = new Set<string>(extraProxyOrigins());
    const ov = cachedPluginsOverview();
    if (ov) {
      for (const p of ov.plugins) {
        if (!p.enabled || !p.webLoggedIn) continue;
        const oj = parseJsonOpt<OjMetaSpec>(p.ojJson);
        const wl = oj?.web_login;
        if (!wl) continue;
        const origin = effectiveWebLoginOrigin(wl);
        if (origin) set.add(origin);
      }
    }
    return Array.from(set);
  };

  effect(() => {
    let cancelled = false;
    const pump = async () => {
      while (!cancelled) {
        try {
          const req = await preview.nextWebFetchRequest();
          if (cancelled) break;
          if (req) {
            void handleWebFetchRequest(req);
          }
        } catch {
          if (cancelled) break;
          await new Promise((r) => setTimeout(r, 1000));
        }
      }
    };
    void pump();
    cleanup(() => {
      cancelled = true;
    });
  });

  return (
    <View
      accessibilityElementsHidden
      importantForAccessibility="no-hide-descendants"
      style={{
        position: "absolute",
        left: -9999,
        top: -9999,
        width: 1,
        height: 1,
        opacity: 0,
        pointerEvents: "none",
        overflow: "hidden",
      }}
    >
      <Each of={activeOrigins()} key={(origin) => origin}>
        {(origin) => (
          <WebView
            src={origin()}
            allowOrigin={origin()}
            style={{ width: 1, height: 1 }}
            ref={(node) => {
              if (node) {
                proxyWebViewRefs.set(origin(), node);
              }
            }}
            onMessage={(e) => {
              proxyEvalBridge.handleMessage(e.data);
            }}
            onLoad={() => {
              notifyOriginLoaded(origin());
            }}
          />
        )}
      </Each>
    </View>
  );
}

// ── Independent OJ WebView Login Window ──────────────────────────────────────

const openLoginWindows = new Map<string, WindowRef>();

/** Opens (or focuses) an independent desktop WebView login window for an OJ plugin. */
export function openOjWebLoginWindow(opts: OpenOjWebLoginOptions): boolean {
  if (!desktopAvailable) return false;
  if (!checkWebViewSandbox().available) return false;
  const rawOrigin = effectiveWebLoginOrigin(opts.webLogin);
  if (!rawOrigin) return false;
  const origin: string = rawOrigin;

  const winId = `oj-web-login-${opts.pluginId}`;
  const existing = Window.get(winId) ?? openLoginWindows.get(winId);
  if (existing) {
    try {
      existing.focus();
      return true;
    } catch {
      openLoginWindows.delete(winId);
    }
  }

  const displayName = platformDisplayName(opts.pluginId) || opts.pluginName;

  function LoginWindowContent() {
    let wvRef: WebViewRef | undefined;
    const evalBridge = createWebViewEvalBridge();
    const defaultStatus = () => t("oj.webLogin.defaultStatus");
    const statusText = signal(defaultStatus());
    const finishing = signal(false);
    const loadCount = signal(0);
    const loadError = signal<string | null>(null);

    const closeSelf = () => {
      const w = Window.get(winId) ?? openLoginWindows.get(winId);
      openLoginWindows.delete(winId);
      if (w) {
        try {
          w.close();
        } catch {
          // Ignore if already closed.
        }
      }
    };

    const reloadPage = () => {
      loadError.set(null);
      statusText.set(t("oj.webLogin.reloading"));
      try {
        if (loadCount() === 0) {
          wvRef?.load({ src: opts.webLogin.login_url });
        } else {
          wvRef?.reload();
        }
      } catch {
        // Ignore.
      }
    };

    const finishLogin = async () => {
      if (finishing()) return;
      finishing.set(true);
      statusText.set(t("oj.webLogin.saving"));
      let extractedHandle: string | null = null;
      if (opts.webLogin.extract_handle_js && wvRef) {
        try {
          const val = await evalBridge.evaluate(
            wvRef,
            `(async () => { try { return await (${opts.webLogin.extract_handle_js}); } catch { return null; } })()`,
            6_000,
          );
          if (typeof val === "string" && val.trim().length > 0) {
            extractedHandle = val.trim();
          } else if (typeof val === "number" && Number.isFinite(val)) {
            extractedHandle = String(val);
          }
        } catch {
          // Optional handle extraction failure is non-fatal.
        }
      }
      // Warm up the hidden proxy origin so WebKitGTK keeps the NetworkSession alive
      // even after this login window closes.
      ensureOriginMounted(origin);
      preview.setPluginWebLoggedIn(opts.pluginId, true);
      opts.onComplete({ extractedHandle });
      closeSelf();
    };

    const checkLoggedIn = async () => {
      if (finishing() || !opts.webLogin.check_js || !wvRef || loadCount() === 0) return;
      try {
        const val = await evalBridge.evaluate(
          wvRef,
          `(async () => { try { return Boolean(await (${opts.webLogin.check_js})); } catch { return false; } })()`,
          5_000,
        );
        if (val === true) {
          void finishLogin();
        }
      } catch {
        // Page may be navigating; retry on next load / tick.
      }
    };

    effect(() => {
      cleanup(() => evalBridge.dispose());
    });

    effect(() => {
      if (!opts.webLogin.check_js) return;
      const timer = setInterval(() => {
        void checkLoggedIn();
      }, 2000);
      cleanup(() => clearInterval(timer));
    });

    return (
      <View class="bg-background" style={{ flex: 1, flexDirection: "column", minHeight: 0 }}>
        <View
          class="bg-card border-b border-border"
          style={{
            height: 48,
            paddingLeft: SPACE[12],
            paddingRight: SPACE[12],
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "space-between",
            gap: SPACE[12],
          }}
        >
          <View style={{ flex: 1, minWidth: 0, flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
            <Text style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("oj.webLogin.title", { name: displayName })}
            </Text>
            <Text
              style={{ fontSize: FONT_SIZE.caption, numberOfLines: 1, textOverflow: "ellipsis", flexShrink: 1 }}
              class={loadError() ? "text-destructive" : "text-muted-foreground"}
            >
              {statusText()}
            </Text>
          </View>
          <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flexShrink: 0 }}>
            <Btn label={t("oj.webLogin.reload")} size="sm" onPress={reloadPage} />
            <Btn
              label={finishing() ? t("oj.webLogin.verifying") : t("oj.webLogin.signedInDone")}
              variant="primary"
              size="sm"
              disabled={finishing()}
              onPress={() => {
                void finishLogin();
              }}
            />
          </View>
        </View>
        <View style={{ flex: 1, minHeight: CONTROL.lg, position: "relative" }}>
          <WebView
            src={opts.webLogin.login_url}
            allowOrigin={origin}
            style={{ flex: 1 }}
            ref={(node) => {
              wvRef = node;
            }}
            onMessage={(e) => {
              evalBridge.handleMessage(e.data);
            }}
            onLoadStart={() => {
              loadError.set(null);
            }}
            onLoad={() => {
              loadError.set(null);
              if (!finishing()) statusText.set(defaultStatus());
              loadCount.set(loadCount() + 1);
              void checkLoggedIn();
            }}
            onError={(e) => {
              // On Linux WebKitGTK, blocked third-party sub-frames emit ERR_ACCESS_DENIED
              // without affecting an already loaded main frame.
              const rawUrl = (e as { url?: unknown }).url;
              const errOrigin = typeof rawUrl === "string" ? normalizeOrigin(rawUrl) : null;
              if (e.code === "ERR_ACCESS_DENIED" && loadCount() > 0 && (!errOrigin || errOrigin !== origin)) {
                return;
              }
              const detail = e.message || t("oj.webLogin.loadErrorDefault");
              loadError.set(detail);
              statusText.set(t("oj.webLogin.loadFailed", { detail }));
            }}
          />
          <If when={loadError()}>
            {(err) => (
              <View
                class="bg-background"
                style={{
                  position: "absolute",
                  left: 0,
                  right: 0,
                  top: 0,
                  bottom: 0,
                  alignItems: "center",
                  justifyContent: "center",
                  padding: SPACE[24],
                  gap: SPACE[12],
                }}
              >
                <Text
                  style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold }}
                  class="text-foreground"
                >
                  {t("oj.webLogin.loadErrorTitle")}
                </Text>
                <Text
                  style={{
                    fontSize: FONT_SIZE.caption,
                    lineHeight: LINE_HEIGHT.body,
                    textAlign: "center",
                    maxWidth: 460,
                  }}
                  class="text-muted-foreground"
                >
                  {err()}
                </Text>
                <Btn label={t("oj.webLogin.retry")} variant="primary" size="sm" onPress={reloadPage} />
              </View>
            )}
          </If>
        </View>
      </View>
    );
  }

  try {
    const ref = Window.open(LoginWindowContent, {
      id: winId,
      title: t("oj.webLogin.title", { name: displayName }),
      defaultSize: { width: 980, height: 700 },
      minSize: { width: 720, height: 520 },
    });
    openLoginWindows.set(winId, ref);
    ref.on("close", () => {
      if (openLoginWindows.get(winId) === ref) {
        openLoginWindows.delete(winId);
      }
    });
    return true;
  } catch {
    return false;
  }
}
