// Shared UI error shape and ActionResult adapter.
// Kept as a leaf module with zero store imports so Toast, ErrorDisplay, and feature types stay acyclic.

import type { ActionResult } from "xcpc-workstation/native";

/** An error the views show with `ErrorDisplay`: the Core's code and raw text, and where it came from. */
export type UiError = { code?: string | null; error?: string | null; context?: string; referencing?: string[] };

export function errorOf(res: ActionResult, context?: string): UiError | undefined {
  if (res.ok) return undefined;
  return { code: res.code, error: res.error, context, referencing: res.referencingContests };
}
