// Public barrel for `<RichMarkdownEditor>` (Phase 10.6).

export { PAPER_COLUMN, PAPER_MARGIN, RichMarkdownEditor } from "./RichMarkdownEditor";
export { BubbleMenuBar } from "./BubbleMenuBar";
export { createImageNodeView } from "./ImageNodeView";
export { BlockMathNodeView, InlineMathNodeView } from "./MathNodeViews";
export {
  executeSlashItem,
  filterSlashItems,
  SlashMenu,
  slashItemsForScope,
  type RichSlashItem,
} from "./SlashMenu";
export {
  applyMathInputRules,
  BlockMathExtension,
  buildEditorExtensions,
  buildEditorPlugins,
  InlineMathExtension,
  MENTION_SUGGESTION_KEY,
  SLASH_SUGGESTION_KEY,
} from "./extensions";
export {
  edText,
  rectToBounds,
  type MentionTriggerState,
  type RichEditorMode,
  type RichMarkdownEditorProps,
  type RichMarkdownEditorRef,
  type SlashScope,
} from "./types";
export { markdownToRichDoc, richDocToMarkdown } from "./markdownCodec";
export { SourceModeToggle } from "./SourceModeToggle";
export { SourceEditor, type SourceEditorRef } from "./SourceEditor";
