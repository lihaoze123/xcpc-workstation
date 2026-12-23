// Shared types and bilingual label helper for `<RichMarkdownEditor>` (Phase 10.6).

import type { Bounds, JSX, StyleProp, ViewStyle } from "nsh";
import type { RichEditorSession, RichNodeJSON, RichRange } from "nsh/base";
import { locale } from "../i18n";
import type { ResolvedImageAsset } from "../workspaceAsset";
import type { PublishLanguage } from "./slashTint";

export type RichEditorMode = "stream" | "block";

export type SlashScope = "general" | "authoring";

/** Active `@` mention suggestion state exposed to external pickers (e.g. `MentionPopover`). */
export interface MentionTriggerState {
  active: boolean;
  query: string;
  range: RichRange;
  anchor: Bounds | null;
  replace: (content: string | RichNodeJSON | RichNodeJSON[]) => void;
  dismiss: () => void;
}

/** Imperative handle exposed via `ref` / `onRef` on `<RichMarkdownEditor>`. */
export interface RichMarkdownEditorRef {
  focus(): void;
  blur(): void;
  getMarkdown(): string;
  setMarkdown(md: string): void;
  insertImage(src: string, alt?: string): void;
  insertBlockMath(latex?: string): void;
  insertCodeBlock(lang?: string): void;
  triggerMention(): void;
  isFocused(): boolean;
  /** Flushes any pending debounced Markdown serialization and `onChange` emit synchronously. */
  flush(): void;
  session(): RichEditorSession | null;
  /** Closes the source mode's find bar: whether it was open. */
  closeFind(): boolean;
}

export interface RichMarkdownEditorProps {
  /** `"stream"` for compact inline composers; `"block"` for full-page notes & studio with `+` block insert. */
  mode: RichEditorMode;
  /** Controlled Markdown value. When changed externally, syncs into the active editor. */
  value?: string;
  /** Initial Markdown value when uncontrolled. */
  defaultValue?: string;
  onChange?: (markdown: string) => void;
  readOnly?: boolean;
  placeholder?: string;
  /** Controls which `/` slash commands are available (`"general"` vs `"authoring"`). Defaults to `"general"`. */
  slashScope?: SlashScope;
  /** Publishing language for bilingual authoring snippets (`"chinese" | "english"`). */
  publishLanguage?: PublishLanguage;
  /** Enables native `@` suggestion plugin and emits state via `onMentionState` / `renderMentionMenu`. */
  enableMention?: boolean;
  /** Enables restrained inline `#tag` badge rendering and Space/Enter conversion (Notes). */
  enableTags?: boolean;
  onMentionState?: (state: MentionTriggerState | null) => void;
  /** Renders the `@` picker inside `RichEditor`'s `bubbleMenu` so it follows scrolling natively. */
  renderMentionMenu?: (state: MentionTriggerState) => JSX.Element;
  /** Resolves a Markdown image `src` (e.g. `./assets/a.png`) to a displayable URI or resolved asset. */
  resolveImageSrc?: (src: string) => string | ResolvedImageAsset | undefined;
  /** Invoked when the user triggers image insertion from `/` or `+` menu. */
  onInsertImage?: () => void | Promise<void>;
  /** Handles pasted image bytes; return the saved relative path to insert an `image` node. */
  onPasteImage?: (ext: string, bytes: Uint8Array) => string | null | Promise<string | null>;
  /** Controlled source-mode flag. When `true`, renders `<SourceEditor>` with the text carried over. */
  sourceMode?: boolean;
  onSourceModeChange?: (sourceMode: boolean) => void;
  /** Called on `Mod+Enter` (submit / finish). */
  onSubmit?: () => void;
  /** Called on `Escape` when no popover/inline-editor is open. */
  onCancel?: () => void;
  /** Minimum height in points (especially useful in `stream` mode). */
  minHeight?: number;
  /** Maximum height in points (especially useful in `stream` mode). */
  maxHeight?: number;
  autoFocus?: boolean;
  /** Whether the editor is the one in view (source mode binds `Mod+F` only then). Defaults to `() => true`. */
  active?: () => boolean;
  ref?: (ref: RichMarkdownEditorRef) => void;
  onRef?: (ref: RichMarkdownEditorRef) => void;
  testID?: string;
  class?: string;
  style?: StyleProp<ViewStyle>;
}

/** Lightweight bilingual selector for editor-local UI copy (avoids touching global i18n dicts). */
export function edText(zh: string, en: string): string {
  return locale() === "en" ? en : zh;
}

/** Converts a `{ x, y, width, height }` rect from `RichEditorSession` into NSH `Bounds`. */
export function rectToBounds(rect: unknown): Bounds | null {
  if (!rect || typeof rect !== "object") return null;
  const r = rect as { x?: unknown; y?: unknown; width?: unknown; height?: unknown };
  if (
    typeof r.x !== "number" ||
    typeof r.y !== "number" ||
    typeof r.width !== "number" ||
    typeof r.height !== "number"
  ) {
    return null;
  }
  return {
    origin: { x: r.x, y: r.y },
    size: { width: Math.max(1, r.width), height: Math.max(1, r.height) },
  };
}
