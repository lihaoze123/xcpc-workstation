// Friendly localized error formatting for plugin install, repository fetch, and QuickJS UI sandbox errors.

import { t } from "../i18n";

export interface PluginUiErrorInfo {
  title: string;
  summary: string;
  details?: string;
  untrusted?: boolean;
}

/** Maps known Core/CLI plugin error codes & transport errors into localized user-facing text, or `undefined` if unmatched. */
export function matchPluginError(raw?: string | null): string | undefined {
  const msg = (raw ?? "").trim();
  if (!msg) return undefined;

  const upper = msg.toUpperCase();
  const lower = msg.toLowerCase();

  if (upper.includes("CHECKSUM_MISMATCH") || lower.includes("sha256") && lower.includes("mismatch")) {
    return t("tools.error.packageChecksumMismatchInstallCancelled");
  }
  if (upper.includes("SYMLINK_ESCAPE") || lower.includes("symlink") && lower.includes("escape")) {
    return t("tools.error.pluginPackageContainsAnEscaping");
  }
  if (upper.includes("ZIP_SLIP") || lower.includes("path traversal")) {
    return t("tools.error.pluginPackageContainsAnInvalid");
  }
  if (upper.includes("PLUGIN_UNTRUSTED")) {
    return t("tools.error.thisPluginIsNotTrusted");
  }
  if (upper.includes("HTTP_NOT_ALLOWED")) {
    return t("tools.error.onlyHttpsRepositoryUrlsAre");
  }
  if (upper.includes("UNSUPPORTED_UI_ENTRY")) {
    return t("tools.error.thisPluginUsesAnOutdated");
  }
  if (upper.includes("INVALID_PLUGIN_ID") || upper.includes("INVALID_MANIFEST")) {
    return t("tools.error.invalidPluginManifest");
  }
  if (upper.includes("PLUGIN_NOT_FOUND")) {
    return t("tools.error.pluginNotFound");
  }
  const isNetworkError =
    lower.includes("dns error") ||
    lower.includes("dns failed") ||
    lower.includes("failed to lookup") ||
    lower.includes("connection refused") ||
    lower.includes("connection failed") ||
    lower.includes("connect error") ||
    lower.includes("error sending request") ||
    lower.includes("connection reset") ||
    lower.includes("failed to connect") ||
    msg.includes("连接被拒绝") ||
    msg.includes("无法连接") ||
    msg.includes("连接超时") ||
    msg.includes("名称解析失败") ||
    (upper.includes("HTTP_ERROR") && lower.includes("timed out"));

  if (isNetworkError) {
    return t("tools.error.networkErrorUnableToReach");
  }
  if (
    upper.includes("TIMEOUT") ||
    lower.includes("timed out") ||
    lower.includes("interrupted") ||
    msg.includes("超时")
  ) {
    return t("tools.error.pluginExecutionTimedOutAnd");
  }
  if (
    upper.includes("MEMORY_LIMIT") ||
    lower.includes("out of memory") ||
    lower.includes("memory limit") ||
    msg.includes("内存超限")
  ) {
    return t("tools.error.pluginExceededMemoryLimitAnd");
  }
  if (
    upper.includes("JSON_ERROR") ||
    lower.includes("expected value at line") ||
    lower.includes("eof while parsing") ||
    lower.includes("invalid json")
  ) {
    return t("tools.error.invalidRepositoryIndexFormatExpected");
  }
  if (
    lower.includes("status 404") ||
    lower.includes("404 not found") ||
    lower.includes("http 404")
  ) {
    return t("tools.error.remoteFileNotFound404");
  }

  return undefined;
}

/** Maps raw Core/CLI plugin error codes & transport errors into localized user-facing text. */
export function formatPluginError(raw?: string | null, fallback?: string): string {
  return matchPluginError(raw) ?? fallback ?? t("tools.error.operationFailed");
}

/** Classifies a QuickJS sandbox UI error into a clear title, concise summary, and collapsible raw stack trace. */
export function classifyPluginUiError(
  rawError: string | null | undefined,
  phase: "mount" | "action",
): PluginUiErrorInfo {
  const raw = (rawError ?? "").trim();
  const upper = raw.toUpperCase();
  const lower = raw.toLowerCase();

  if (upper.includes("PLUGIN_UNTRUSTED")) {
    return {
      title: t("tools.error.pluginNotTrusted"),
      summary: t("tools.error.thisPluginRequestsSensitivePermissions"),
      untrusted: true,
    };
  }

  const isTimeout =
    upper.includes("TIMEOUT") ||
    lower.includes("timed out") ||
    lower.includes("interrupted") ||
    raw.includes("超时");
  const isOom =
    upper.includes("MEMORY_LIMIT") ||
    lower.includes("out of memory") ||
    lower.includes("memory limit") ||
    raw.includes("内存超限");

  const hasStack = raw.includes("\n") || raw.includes("xcpc-plugin://") || raw.includes("    at ");
  const firstLine = raw.split(/\r?\n/u).find((l) => l.trim().length > 0)?.trim() ?? "";

  if (phase === "mount") {
    return {
      title: t("tools.error.failedToLoadPluginUi"),
      summary: isTimeout
        ? t("tools.error.pluginInitializationTimedOutIn")
        : isOom
          ? t("tools.error.pluginExceededMemoryLimitDuring")
          : firstLine
            ? formatPluginError(firstLine)
            : t("tools.error.anErrorOccurredWhileInitializing"),
      details: hasStack || (raw.length > 0 && raw !== firstLine) ? raw : raw || undefined,
    };
  }

  if (isTimeout) {
    return {
      title: t("tools.error.pluginActionTimedOut"),
      summary: t("tools.error.thisActionTimedOutAnd"),
      details: raw || undefined,
    };
  }

  if (isOom) {
    return {
      title: t("tools.error.pluginExceededMemoryLimit"),
      summary: t("tools.error.thisActionExceededTheMemory"),
      details: raw || undefined,
    };
  }

  return {
    title: t("tools.error.pluginActionFailed"),
    summary: firstLine
      ? formatPluginError(firstLine)
      : t("tools.error.thePluginEncounteredAnError"),
    details: raw || undefined,
  };
}
