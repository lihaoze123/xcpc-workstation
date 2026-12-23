// Custom `image` node view for `<RichMarkdownEditor>` (Phase 10.6).
// Resolves relative workspace/note asset paths via `resolveImageSrc`, respects `{width=NN%}`,
// and shows a lightweight width preset bar (`50%`, `75%`, `100%`, `默认`) when selected.

import { effect, Image, signal, Text, View } from "nsh";
import type { RichNodeViewProps } from "nsh/base";
import { MissingImage, naturalSize } from "../info/WikiReader";
import { FOCUS_RING } from "../kit";
import { popoverShadow } from "../theme";
import { colorTransition, CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "../tokens";
import type { ResolvedImageAsset } from "../workspaceAsset";
import { edText } from "./types";

export const DEFAULT_MAX_WIDTH = 640;
export const STREAM_MAX_HEIGHT = 240;
export const BLOCK_MAX_HEIGHT = 480;
const MIN_CONTENT_WIDTH = 120;

interface WidthPreset {
  readonly value: string | null;
  readonly labelZh: string;
  readonly labelEn: string;
}

const WIDTH_PRESETS: readonly WidthPreset[] = [
  { value: "50%", labelZh: "50%", labelEn: "50%" },
  { value: "75%", labelZh: "75%", labelEn: "75%" },
  { value: "100%", labelZh: "100%", labelEn: "100%" },
  { value: null, labelZh: "默认", labelEn: "Default" },
];

export type ImageSrcResolver = (src: string) => string | ResolvedImageAsset | undefined;

export function parsePercentWidth(width: unknown): number | null {
  if (typeof width !== "string") return null;
  const m = width.trim().match(/^(\d+(?:\.\d+)?)%$/);
  if (!m) return null;
  const n = Number(m[1]);
  return Number.isFinite(n) && n > 0 && n <= 100 ? n : null;
}

function normalizeImageWidth(raw: unknown): string | null {
  if (typeof raw !== "string") return null;
  const trimmed = raw.trim();
  return trimmed.length > 0 ? trimmed : null;
}

/**
 * Pure image box calculation driven solely by the outer editor column width and the image's
 * natural dimensions — never by the node view's own measured bounds (avoiding layout feedback).
 */
export function computeImageDimensions(params: {
  contentWidth: number;
  widthAttr: string | null;
  natural: { width: number; height: number } | null;
  maxDisplayHeight: number;
  hasUri: boolean;
}): { width: number; height: number } {
  const { contentWidth, widthAttr, natural, maxDisplayHeight, hasUri } = params;
  const pct = parsePercentWidth(widthAttr);
  const availW =
    contentWidth > 0
      ? Math.max(MIN_CONTENT_WIDTH, Math.min(Math.floor(contentWidth) - SPACE[8], DEFAULT_MAX_WIDTH))
      : DEFAULT_MAX_WIDTH;
  const targetMaxW = pct !== null ? Math.max(48, Math.round((availW * pct) / 100)) : availW;
  if (!hasUri) {
    return { width: targetMaxW, height: Math.min(maxDisplayHeight, Math.round(targetMaxW * 0.5)) };
  }
  if (natural && natural.width > 0 && natural.height > 0) {
    let w = pct !== null ? targetMaxW : Math.min(natural.width, targetMaxW);
    let h = Math.max(24, Math.round((natural.height * w) / natural.width));
    if (h > maxDisplayHeight) {
      const scale = maxDisplayHeight / h;
      h = maxDisplayHeight;
      w = Math.max(24, Math.round(w * scale));
    }
    return { width: w, height: h };
  }
  return { width: targetMaxW, height: Math.min(maxDisplayHeight, Math.round(targetMaxW * 0.55)) };
}

export function createImageNodeView(
  resolveImageSrc?: () => ImageSrcResolver | undefined,
  mode: "stream" | "block" = "block",
  getContentWidth?: () => number,
) {
  const maxDisplayHeight = mode === "stream" ? STREAM_MAX_HEIGHT : BLOCK_MAX_HEIGHT;
  return function ImageNodeView(props: RichNodeViewProps) {
    const loadFailed = signal(false);
    const rawSrc = () => (typeof props.node.attrs?.src === "string" ? props.node.attrs.src : "");
    const alt = () => (typeof props.node.attrs?.alt === "string" ? props.node.attrs.alt : "");
    const widthAttr = () => normalizeImageWidth(props.node.attrs?.width);

    const resolvedAsset = (): ResolvedImageAsset | undefined => {
      const src = rawSrc().trim();
      if (!src) return undefined;
      const resolver = resolveImageSrc?.();
      if (resolver) {
        const mapped = resolver(src);
        if (typeof mapped === "string") {
          if (mapped) return { uri: mapped };
        } else if (mapped && mapped.uri) {
          return mapped;
        }
      }
      if (
        src.startsWith("data:") ||
        src.startsWith("http://") ||
        src.startsWith("https://")
      ) {
        return { uri: src };
      }
      return undefined;
    };

    const resolvedUri = () => resolvedAsset()?.uri;

    effect(() => {
      void resolvedUri();
      loadFailed.set(false);
    });

    const dimensions = () => {
      const asset = resolvedAsset();
      const uri = asset?.uri;
      const nat =
        asset && asset.width && asset.height
          ? { width: asset.width, height: asset.height }
          : uri
            ? naturalSize(uri)
            : null;
      return computeImageDimensions({
        contentWidth: getContentWidth ? getContentWidth() : 0,
        widthAttr: widthAttr(),
        natural: nat,
        maxDisplayHeight,
        hasUri: Boolean(uri),
      });
    };

    const currentWidth = () => widthAttr();
    const canShowImage = () => resolvedUri() !== undefined && !loadFailed();

    return (
      <View
        testID="rich-image-node"
        style={{
          marginVertical: SPACE[6],
          alignItems: "center",
          gap: SPACE[6],
        }}
      >
        <View
          class={props.selected ? "border-2 border-ring" : "border-2 border-transparent"}
          style={{
            borderRadius: RADIUS.md,
            overflow: "hidden",
            ...colorTransition(),
          }}
        >
          <If
            when={canShowImage()}
            else={<MissingImage label={alt() || rawSrc()} />}
          >
            <Image
              src={resolvedUri()!}
              onError={() => loadFailed.set(true)}
              style={{
                width: dimensions().width,
                height: dimensions().height,
                objectFit: "contain",
                borderRadius: RADIUS.sm,
              }}
            />
          </If>
        </View>

        <If when={props.selected && props.editor.isEditable}>
          <View
            testID="image-width-presets"
            class="bg-popover border border-border"
            style={{
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[2],
              padding: SPACE[2],
              borderRadius: RADIUS.md,
              boxShadow: popoverShadow(),
            }}
          >
            <Each of={WIDTH_PRESETS} key={(p) => p.value ?? "default"}>
              {(preset) => {
                const isActive = () => currentWidth() === preset().value;
                return (
                  <View
                    testID={`image-width-${preset().value ?? "default"}`}
                    onPress={() => props.updateAttributes({ width: preset().value })}
                    class={
                      isActive()
                        ? `bg-primary ${FOCUS_RING}`
                        : `hover:bg-accent ${FOCUS_RING}`
                    }
                    style={{
                      height: CONTROL.sm,
                      paddingHorizontal: SPACE[8],
                      borderRadius: RADIUS.sm,
                      alignItems: "center",
                      justifyContent: "center",
                      ...colorTransition(),
                    }}
                  >
                    <Text
                      style={{
                        fontSize: FONT_SIZE.micro,
                        fontWeight: isActive() ? FONT_WEIGHT.semibold : FONT_WEIGHT.regular,
                        lineHeight: LINE_HEIGHT.micro,
                        fontVariant: ["tabular-nums"],
                        numberOfLines: 1,
                        textOverflow: "ellipsis",
                      }}
                      class={isActive() ? "text-primary-foreground" : "text-foreground"}
                    >
                      {edText(preset().labelZh, preset().labelEn)}
                    </Text>
                  </View>
                );
              }}
            </Each>
          </View>
        </If>
      </View>
    );
  };
}
