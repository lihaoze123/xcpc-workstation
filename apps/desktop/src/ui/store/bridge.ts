// Native preview bridge singleton wrapped with IPC span tracing.

import process from "process";
import { Preview } from "xcpc-workstation/native";
import { traceIpcCall } from "../trace";

const UNTRACED_IPC_METHODS = new Set([
  "o11yEnvEnabled",
  "o11yPollDelta",
  "o11yClear",
  "traceStatus",
  "traceStart",
  "traceStop",
  "traceExportDialog",
]);

/** Wraps a native bridge object so every sync/async method call auto-records `cat: "ipc"` spans (and catches >50ms slow calls in always-on mode). */
export function createTracedPreview<T extends object>(target: T): T {
  return new Proxy(target, {
    get(obj, prop, receiver) {
      const value = Reflect.get(obj, prop, receiver);
      if (typeof value !== "function" || typeof prop !== "string") return value;
      if (UNTRACED_IPC_METHODS.has(prop)) {
        return (...args: unknown[]) => value.apply(obj, args);
      }
      return (...args: unknown[]) => traceIpcCall(prop, () => value.apply(obj, args));
    },
  });
}

export const preview: Preview = createTracedPreview(new Preview(process.dataDir));
