// Shared Core-rendered Markdown + KaTeX + image renderer for note cards, fullscreen reader,
// and fullscreen split-pane live preview.

import { colorScheme, computed, Image, openUrl, View, type JSX } from "nsh";
import { TextView, type TextViewImage } from "nsh/base";
import { isSafeExternalUrl } from "../info/infoLogic";
import type { FeedRenderDoc } from "../info/types";
import { READER_TEXT_CLASSES, READER_TEXT_STYLES } from "../markdown";
import { MissingImage, naturalSize } from "../info/WikiReader";
import { inkWikiFormulas } from "../info/wikiLogic";
import { token } from "../theme";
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

/** Renders a Core `FeedRenderDoc` with KaTeX formula ink matching the active color scheme. */
export function NoteMarkdownView(props: { doc: () => FeedRenderDoc; maxWidth?: number }) {
  const ink = computed(() => {
    void colorScheme();
    return token("foreground") || null;
  });
  const blocks = computed(() => inkWikiFormulas(props.doc().blocks, ink()));
  const footnotes = computed(() =>
    (props.doc().footnotes ?? []).map((f) => ({ ...f, children: inkWikiFormulas(f.children, ink()) })),
  );

  return (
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
  );
}
