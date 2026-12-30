// Shared Core-rendered Markdown + KaTeX + image renderer for note cards, fullscreen reader,
// and fullscreen split-pane live preview.

import { colorScheme, computed, Image, openUrl, View, type JSX } from "nsh";
import { TextView, type TextViewDocument, type TextViewImage } from "nsh/base";
import type { FeedRenderDocJs } from "xcpc-workstation/native";
import { isSafeExternalUrl } from "../info/infoLogic";
import { READER_TEXT_CLASSES, READER_TEXT_STYLES } from "../markdown";
import { MissingImage, naturalSize } from "../info/WikiReader";
import { RADIUS, SPACE } from "../tokens";
import { notesReadAsset } from "./notesBridge";

const DEFAULT_MAX_W = 720;
const uriCache = new Map<string, string>();
const imageCache = new Map<string, { uri: string; width: number; height: number } | null>();

/** Resolves a note-relative asset path (e.g. `assets/a.png` or `./assets/a.png`) to a data URI. */
export function resolveNoteImageSrc(src: string): string | undefined {
  const key = src.trim();
  if (!key) return undefined;
  const cached = uriCache.get(key);
  if (cached !== undefined) return cached;
  const uri = notesReadAsset(key);
  if (uri) {
    uriCache.set(key, uri);
    return uri;
  }
  return undefined;
}

export function renderNoteImage(image: TextViewImage, maxWidth = DEFAULT_MAX_W): JSX.Element {
  const cacheKey = `${maxWidth}:${image.src}`;
  let loaded = imageCache.get(cacheKey);
  if (loaded === undefined) {
    const uri = resolveNoteImageSrc(image.src);
    if (uri) {
      const size = naturalSize(uri) ?? { width: maxWidth, height: Math.round(maxWidth / 2) };
      const scale = Math.min(1, (maxWidth - 2 * SPACE[16]) / size.width);
      loaded = { uri, width: Math.round(size.width * scale), height: Math.round(size.height * scale) };
    } else {
      loaded = null;
    }
    imageCache.set(cacheKey, loaded);
  }
  if (!loaded) return <MissingImage label={image.alt ?? ""} />;
  return (
    <Image
      src={loaded.uri}
      style={{ width: loaded.width, height: loaded.height, maxWidth: "100%", objectFit: "contain", borderRadius: RADIUS.sm }}
    />
  );
}

/**
 * Renders a Core `FeedRenderDoc` via NSH's native KaTeX `TextView` path (B32/B38).
 * - Leaves TeX unwrapped so NSH paints formulas with `currentColor` (`text-foreground`) and
 *   preserves clean `$…$` copy text.
 * - Keys `<TextView>` on `renderKey` (defaulting to `colorScheme`) so light/dark switches repaint
 *   inline math canvases cleanly (working around NSH 0.8.1's `mark_view_painted` stopping at
 *   `Kind::Text`). Callers inside a `display: "none"` stage (such as `NotesView`) should pass a
 *   visibility-gated `renderKey` and defer mounting until visible so NSH's inline-attachment math
 *   canvases receive non-zero layout frames.
 */
export function NoteMarkdownView(props: {
  doc: () => FeedRenderDocJs;
  maxWidth?: number;
  renderKey?: () => string;
}) {
  const blocks = computed(() => props.doc().blocks as TextViewDocument["blocks"]);
  const footnotes = computed(() => (props.doc().footnotes ?? []) as NonNullable<TextViewDocument["footnotes"]>);
  const keyList = computed(() => [props.renderKey ? props.renderKey() : colorScheme()]);

  return (
    <Each of={keyList()} key={(k) => k}>
      {() => (
        <TextView
          document={{ blocks: blocks(), footnotes: footnotes() }}
          selectable
          classes={READER_TEXT_CLASSES}
          styles={READER_TEXT_STYLES}
          onLinkPress={(e) => {
            if (isSafeExternalUrl(e.url)) void openUrl(e.url).catch(() => {});
          }}
          renderImage={(img) => renderNoteImage(img, props.maxWidth ?? DEFAULT_MAX_W)}
          renderCustom={(node) =>
            node.name === "blockedImage" ? (
              <MissingImage label={node.attributes?.label ?? ""} url={node.attributes?.url ?? null} />
            ) : (
              <View />
            )
          }
        />
      )}
    </Each>
  );
}
