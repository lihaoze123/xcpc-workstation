// Resource Navigation View for Info Hub (`docs/specs/info/hub.md` §8.3, `9a-polish.md` §3–§5).
// A sidebar (search, pinned, each source's categories, folded by source) picks one view; the right
// pane shows only that view: a fixed-column grid of equal-height tiles (site icon, name, one-line
// description) or a borderless table for `layout = "table"` categories. Search spans the whole
// directory. Copy values confirm in place without layout shift.
import { Clipboard, computed, effect, openUrl, Scroll, signal, Text, View, type ScrollRef, type ViewStyle } from "nsh";
import { Input } from "nsh/base";
import { locale, resolveLocalized, t, type Locale } from "../i18n";
import { Icon } from "../Icon";
import {
  Btn,
  Chip,
  createTransientFlag,
  FieldLabel,
  FOCUS_RING,
  IconBtn,
  SearchInput,
  tip,
  TruncText,
} from "../kit";
import { Collapsible, EmptyState, FilterEmpty, SectionEmpty, SidebarRow, WithSidebar } from "../layout";
import { ConfirmDeleteModal, DialogHeader, Modal } from "../Modal";
import { bumpInfoRevision, infoRevision } from "./infoStore";
import { preview } from "../store/bridge";
import { activeStampedEffect } from "../store/workspace";
import { showErrorToast, showToast } from "../Toast";
import {
  chevronTransition,
  colorTransition,
  CONTROL,
  FONT_SIZE,
  FONT_WEIGHT,
  GUTTER,
  ICON_SIZE,
  LINE_HEIGHT,
  opacityTransition,
  RADIUS,
  ROW,
  SPACE,
  TYPE,
} from "../tokens";
import type {
  CustomNavInputJs,
  CustomNavPatchJs,
  InfoSourceJs,
  NavCategoryGroupJs,
  NavEntryJs,
  NavListJs,
} from "xcpc-workstation/native";
import {
  buildNavSidebar,
  defaultNavSelection,
  extractUrlHost,
  fitNavTableColumns,
  hasNavTableDetail,
  isSafeExternalUrl,
  matchesNavQuery,
  NAV_PINNED,
  NAV_TABLE_FIXED,
  NAV_TABLE_MIN,
  navGridGeometry,
  navGroupSourceKey,
  navIconKey,
  rankNavMatches,
  resolveNavTableColumns,
  validateCustomNavForm,
  type NavSidebarCategory,
  type NavTableColumns,
} from "./infoLogic";
import { requestSiteIcons, SiteIcon } from "./SiteIcon";

const EMPTY_NAV: NavListJs = { pinned: [], categories: [] };

function openExternalSafe(url: string | null | undefined) {
  if (!isSafeExternalUrl(url)) return;
  void openUrl(url!.trim()).catch(() => {});
}

function copyTextToClipboard(value: string, onCopied: () => void) {
  void Clipboard.writeText(value)
    .then(() => onCopied())
    .catch(() => {});
}

/**
 * One-click copy pill with a body-font `tabular-nums` value (Phase 9D G-6) and zero-layout-shift
 * in-place transient `"已复制"` / `"Copied"` feedback.
 */
export function CopyPill(props: {
  value: string;
  label?: string;
  compact?: boolean;
  /** When given, the copy icon shows only while this is true (its slot stays). */
  revealIcon?: boolean;
  testID?: string;
}) {
  const copied = createTransientFlag(1600);

  const tooltipText = () =>
    props.label
      ? `${t("info.nav.copy")} ${props.label}: ${props.value}`
      : `${t("info.nav.copy")}: ${props.value}`;

  return (
    <View
      testID={props.testID}
      tooltip={tip(tooltipText())}
      onPress={() => copyTextToClipboard(props.value, () => copied.trigger())}
      class={`bg-muted/70 hover:bg-accent border border-border/70 ${FOCUS_RING}`}
      style={{
        position: "relative",
        flexDirection: "row",
        alignItems: "center",
        alignSelf: "flex-start",
        borderRadius: RADIUS.sm,
        paddingHorizontal: props.compact ? SPACE[6] : SPACE[8],
        height: props.compact ? 22 : 24,
        minWidth: 72,
        maxWidth: "100%",
        ...colorTransition(),
      }}
    >
      {/* In-flow content preserves exact width so switching to Copied causes zero shift */}
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[4],
          opacity: copied.active() ? 0 : 1,
          maxWidth: "100%",
        }}
      >
        <Text
          style={{
            fontSize: props.compact ? FONT_SIZE.micro : FONT_SIZE.caption,
            lineHeight: props.compact ? LINE_HEIGHT.micro : LINE_HEIGHT.caption,
            fontVariant: ["tabular-nums"],
            flexShrink: 1,
            numberOfLines: 1,
            textOverflow: "ellipsis",
          }}
          class="text-foreground"
        >
          {props.value}
        </Text>
        <View style={{ opacity: props.revealIcon === false ? 0 : 1, ...opacityTransition("base") }}>
          <Icon name="copy" size="sm" tone="muted-foreground" />
        </View>
      </View>

      <View
        style={{
          position: "absolute",
          top: 0,
          right: 0,
          bottom: 0,
          left: 0,
          flexDirection: "row",
          alignItems: "center",
          justifyContent: "center",
          gap: SPACE[4],
          opacity: copied.active() ? 1 : 0,
        }}
      >
        <Icon name="check" size="sm" tone="primary" />
        <Text
          style={{
            fontSize: props.compact ? FONT_SIZE.micro : FONT_SIZE.caption,
            lineHeight: props.compact ? LINE_HEIGHT.micro : LINE_HEIGHT.caption,
            fontWeight: FONT_WEIGHT.semibold,
          }}
          class="text-ring"
        >
          {t("info.nav.copied")}
        </Text>
      </View>
    </View>
  );
}

/**
 * Inline detail under an expanded entry (`9a-polish.md` P-6): only what the row does not already
 * show (the long `detail`, and tags), aligned to the name column and set at a comfortable measure.
 */
function NavDetailPanel(props: { entry: NavEntryJs; indent: number; folded?: NavTableColumns["folded"] }) {
  const loc = () => locale();
  const detail = () => resolveLocalized(props.entry.detail, loc()).trim();
  const desc = () => (props.folded?.description ? resolveLocalized(props.entry.description, loc()).trim() : "");
  const note = () => (props.folded?.note ? resolveLocalized(props.entry.note, loc()).trim() : "");

  return (
    <View
      testID={`info-nav-detail-${props.entry.id}`}
      style={{
        paddingLeft: props.indent,
        paddingRight: SPACE[12],
        paddingTop: SPACE[4],
        paddingBottom: SPACE[12],
        gap: SPACE[8],
      }}
    >
      {desc() ? (
        <Text style={{ ...TYPE.body, maxWidth: READING_MEASURE }} class="text-secondary-foreground">
          {desc()}
        </Text>
      ) : null}

      {note() ? (
        <Text style={{ ...TYPE.caption, maxWidth: READING_MEASURE }} class="text-muted-foreground">
          {note()}
        </Text>
      ) : null}

      {detail() ? (
        <Text
          style={{ ...TYPE.body, maxWidth: READING_MEASURE }}
          class="text-secondary-foreground"
        >
          {detail().replace(/\n{3,}/g, "\n\n")}
        </Text>
      ) : null}

      {props.entry.tags.length > 0 ? (
        <View style={{ flexDirection: "row", flexWrap: "wrap", gap: SPACE[6] }}>
          <Each of={props.entry.tags} key={(tag) => tag}>
            {(tag) => <Chip label={tag()} />}
          </Each>
        </View>
      ) : null}
    </View>
  );
}

function CustomLinkModal(props: {
  open: boolean;
  editing?: NavEntryJs;
  onClose: () => void;
  onSaved: () => void;
}) {
  const titleVal = signal("");
  const urlVal = signal("");
  const copyValueVal = signal("");
  const copyLabelVal = signal("");
  const categoryVal = signal("");
  const metaVal = signal("");
  const descVal = signal("");
  const noteVal = signal("");
  const detailVal = signal("");
  const detailHeight = signal(76);
  const tagsVal = signal("");
  const errorMsg = signal<string | undefined>(undefined);

  effect(() => {
    if (!props.open) {
      errorMsg.set(undefined);
      return;
    }
    const ed = props.editing;
    if (ed) {
      const loc = locale();
      titleVal.set(ed.title);
      urlVal.set(ed.url ?? "");
      copyValueVal.set(ed.copyValue ?? "");
      copyLabelVal.set(resolveLocalized(ed.copyLabel, loc));
      categoryVal.set(ed.category === "custom" ? "" : ed.category);
      metaVal.set(resolveLocalized(ed.meta, loc));
      descVal.set(resolveLocalized(ed.description, loc));
      noteVal.set(resolveLocalized(ed.note, loc));
      detailVal.set(resolveLocalized(ed.detail, loc));
      tagsVal.set(ed.tags.join(", "));
    } else {
      titleVal.set("");
      urlVal.set("");
      copyValueVal.set("");
      copyLabelVal.set("");
      categoryVal.set("");
      metaVal.set("");
      descVal.set("");
      noteVal.set("");
      detailVal.set("");
      detailHeight.set(76);
      tagsVal.set("");
    }
    errorMsg.set(undefined);
  });

  function submit() {
    const title = titleVal().trim();
    const url = urlVal().trim();
    const copyValue = copyValueVal().trim();
    const validationErr = validateCustomNavForm({ title, url, copyValue });
    if (validationErr) {
      if (validationErr === "title_required") {
        errorMsg.set(t("info.nav.modal.titleRequired"));
      } else if (validationErr === "url_or_copy_required") {
        errorMsg.set(t("info.nav.modal.urlOrCopyRequired"));
      } else {
        errorMsg.set(t("info.nav.modal.urlInvalid"));
      }
      return;
    }

    const category = categoryVal().trim() || "custom";
    const description = descVal().trim();
    const copyLabel = copyLabelVal().trim();
    const meta = metaVal().trim();
    const note = noteVal().trim();
    const detail = detailVal().trim();
    const tags = tagsVal()
      .split(/[,，]/)
      .map((s) => s.trim())
      .filter(Boolean);

    const ed = props.editing;
    let res;
    if (ed) {
      const patch: CustomNavPatchJs = {
        title,
        url: url || null,
        category,
        description,
        tags,
        copyValue: copyValue || null,
        copyLabel: copyLabel || null,
        meta: meta || null,
        note: note || null,
        detail: detail || null,
      };
      res = preview.infoUpdateCustomNav(ed.id, patch);
    } else {
      const input: CustomNavInputJs = {
        title,
        url: url || null,
        category,
        description: description || null,
        tags,
        copyValue: copyValue || null,
        copyLabel: copyLabel || null,
        meta: meta || null,
        note: note || null,
        detail: detail || null,
      };
      res = preview.infoAddCustomNav(input);
    }

    if (!res.ok) {
      errorMsg.set(res.error ?? t("info.action.save"));
      return;
    }
    props.onSaved();
    props.onClose();
  }

  return (
    <Modal open={props.open} onClose={props.onClose} width={500} testID="info-custom-link-modal">
      <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
        <DialogHeader
          icon="globe"
          title={props.editing ? t("info.nav.modal.editTitle") : t("info.nav.modal.addTitle")}
        />
        <Scroll style={{ maxHeight: 460 }}>
          <View style={{ gap: SPACE[12], paddingRight: SPACE[4] }}>
            <View style={{ gap: SPACE[6] }}>
              <FieldLabel label={t("info.nav.modal.title")} />
              <View
                class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
                style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center" }}
              >
                <Input
                  testID="info-custom-title-input"
                  value={titleVal()}
                  placeholder={t("info.nav.modal.titlePlaceholder")}
                  onChange={(e) => titleVal.set(e.value)}
                  onSubmit={submit}
                  class="bg-transparent text-foreground placeholder:text-muted-foreground"
                  style={{ height: CONTROL.sm, fontSize: FONT_SIZE.body }}
                />
              </View>
            </View>

            <View style={{ gap: SPACE[6] }}>
              <FieldLabel label={t("info.nav.modal.url")} />
              <View
                class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
                style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center" }}
              >
                <Input
                  testID="info-custom-url-input"
                  value={urlVal()}
                  placeholder={t("info.nav.modal.urlPlaceholder")}
                  onChange={(e) => urlVal.set(e.value)}
                  onSubmit={submit}
                  class="bg-transparent text-foreground placeholder:text-muted-foreground"
                  style={{ height: CONTROL.sm, fontSize: FONT_SIZE.body }}
                />
              </View>
            </View>

            <View style={{ flexDirection: "row", gap: SPACE[12] }}>
              <View style={{ flex: 1.4, gap: SPACE[6] }}>
                <FieldLabel label={t("info.nav.modal.copyValue")} />
                <View
                  class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
                  style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center" }}
                >
                  <Input
                    testID="info-custom-copy-value-input"
                    value={copyValueVal()}
                    placeholder={t("info.nav.modal.copyValuePlaceholder")}
                    onChange={(e) => copyValueVal.set(e.value)}
                    onSubmit={submit}
                    class="bg-transparent text-foreground placeholder:text-muted-foreground"
                    style={{ height: CONTROL.sm, fontSize: FONT_SIZE.body, fontVariant: ["tabular-nums"] }}
                  />
                </View>
              </View>

              <View style={{ flex: 1, gap: SPACE[6] }}>
                <FieldLabel label={t("info.nav.modal.copyLabel")} />
                <View
                  class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
                  style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center" }}
                >
                  <Input
                    testID="info-custom-copy-label-input"
                    value={copyLabelVal()}
                    placeholder={t("info.nav.modal.copyLabelPlaceholder")}
                    onChange={(e) => copyLabelVal.set(e.value)}
                    onSubmit={submit}
                    class="bg-transparent text-foreground placeholder:text-muted-foreground"
                    style={{ height: CONTROL.sm, fontSize: FONT_SIZE.body }}
                  />
                </View>
              </View>
            </View>

            <View style={{ flexDirection: "row", gap: SPACE[12] }}>
              <View style={{ flex: 1, gap: SPACE[6] }}>
                <FieldLabel label={t("info.nav.modal.category")} />
                <View
                  class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
                  style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center" }}
                >
                  <Input
                    testID="info-custom-category-input"
                    value={categoryVal()}
                    placeholder={t("info.nav.modal.categoryPlaceholder")}
                    onChange={(e) => categoryVal.set(e.value)}
                    onSubmit={submit}
                    class="bg-transparent text-foreground placeholder:text-muted-foreground"
                    style={{ height: CONTROL.sm, fontSize: FONT_SIZE.body }}
                  />
                </View>
              </View>

              <View style={{ flex: 1, gap: SPACE[6] }}>
                <FieldLabel label={t("info.nav.modal.meta")} />
                <View
                  class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
                  style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center" }}
                >
                  <Input
                    testID="info-custom-meta-input"
                    value={metaVal()}
                    placeholder={t("info.nav.modal.metaPlaceholder")}
                    onChange={(e) => metaVal.set(e.value)}
                    onSubmit={submit}
                    class="bg-transparent text-foreground placeholder:text-muted-foreground"
                    style={{ height: CONTROL.sm, fontSize: FONT_SIZE.body }}
                  />
                </View>
              </View>
            </View>

            <View style={{ gap: SPACE[6] }}>
              <FieldLabel label={t("info.nav.modal.description")} />
              <View
                class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
                style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center" }}
              >
                <Input
                  testID="info-custom-desc-input"
                  value={descVal()}
                  placeholder={t("info.nav.modal.descriptionPlaceholder")}
                  onChange={(e) => descVal.set(e.value)}
                  onSubmit={submit}
                  class="bg-transparent text-foreground placeholder:text-muted-foreground"
                  style={{ height: CONTROL.sm, fontSize: FONT_SIZE.body }}
                />
              </View>
            </View>

            <View style={{ gap: SPACE[6] }}>
              <FieldLabel label={t("info.nav.modal.note")} />
              <View
                class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
                style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center" }}
              >
                <Input
                  testID="info-custom-note-input"
                  value={noteVal()}
                  placeholder={t("info.nav.modal.notePlaceholder")}
                  onChange={(e) => noteVal.set(e.value)}
                  onSubmit={submit}
                  class="bg-transparent text-foreground placeholder:text-muted-foreground"
                  style={{ height: CONTROL.sm, fontSize: FONT_SIZE.body }}
                />
              </View>
            </View>

            <View style={{ gap: SPACE[6] }}>
              <FieldLabel label={t("info.nav.modal.detail")} />
              <View
                class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
                style={{
                  minHeight: 88,
                  borderRadius: RADIUS.sm,
                  paddingHorizontal: SPACE[8],
                  paddingVertical: SPACE[6],
                }}
              >
                <Input
                  testID="info-custom-detail-input"
                  multiline
                  value={detailVal()}
                  placeholder={t("info.nav.modal.detailPlaceholder")}
                  onContentSizeChange={(e) => {
                    const next = Math.max(76, Math.min(180, Math.ceil(e.size.height) + 8));
                    if (next !== detailHeight()) detailHeight.set(next);
                  }}
                  onChange={(e) => detailVal.set(e.value)}
                  class="bg-transparent text-foreground placeholder:text-muted-foreground"
                  style={{
                    height: detailHeight(),
                    fontSize: FONT_SIZE.body,
                    lineHeight: LINE_HEIGHT.body,
                  }}
                />
              </View>
            </View>

            <View style={{ gap: SPACE[6] }}>
              <FieldLabel label={t("info.nav.modal.tags")} />
              <View
                class={`bg-card border border-border focus-within:border-primary ${FOCUS_RING}`}
                style={{ height: CONTROL.md, borderRadius: RADIUS.sm, paddingHorizontal: SPACE[8], justifyContent: "center" }}
              >
                <Input
                  testID="info-custom-tags-input"
                  value={tagsVal()}
                  placeholder={t("info.nav.modal.tagsPlaceholder")}
                  onChange={(e) => tagsVal.set(e.value)}
                  onSubmit={submit}
                  class="bg-transparent text-foreground placeholder:text-muted-foreground"
                  style={{ height: CONTROL.sm, fontSize: FONT_SIZE.body }}
                />
              </View>
            </View>
          </View>
        </Scroll>

        {errorMsg() && (
          <Text
            testID="info-custom-link-error"
            style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
            class="text-destructive"
          >
            {errorMsg()}
          </Text>
        )}

        <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
          <Btn size="md" variant="ghost" label={t("common.cancel")} onPress={props.onClose} />
          <Btn
            testID="info-custom-link-submit"
            size="md"
            variant="primary"
            label={t("info.action.save")}
            onPress={submit}
          />
        </View>
      </View>
    </Modal>
  );
}


/** Fixed directory tile height: every row of the grid shares one rhythm (`9a-polish.md` S-4). */
export const NAV_TILE_HEIGHT = 56;
const TILE_PAD = 10; // token-exempt: centers the 32pt icon slot in the 56pt tile with SPACE[12] between columns
const GRID_GAP = SPACE[8];
const MIN_TILE_WIDTH = 220;
/** Section header (caption line + gap below) above a grid, for scroll compensation. */
const SECTION_HEADER = LINE_HEIGHT.caption + SPACE[8];
const SECTION_GAP = SPACE[24];
/** Comfortable reading measure for long directory details. */
const READING_MEASURE = 640;

function entryTooltip(entry: NavEntryJs, loc: Locale, sourceName: string | null): string {
  const parts = [entry.title];
  const desc = resolveLocalized(entry.description, loc).trim();
  if (desc) parts.push(desc);
  const note = resolveLocalized(entry.note, loc).trim();
  if (note) parts.push(note);
  const tail = [sourceName, entry.url ? extractUrlHost(entry.url) : ""].filter(Boolean).join("  ");
  if (tail) parts.push(tail);
  return parts.join("\n");
}

export function NavTile(props: {
  entry: NavEntryJs;
  width: number;
  /** Shown in the tooltip only when several sources feed the directory. */
  sourceName: string | null;
  onTogglePin: (entry: NavEntryJs) => void;
  onEdit: (entry: NavEntryJs) => void;
  onDelete: (entry: NavEntryJs) => void;
}) {
  const hovered = signal(false);
  const tileCopied = createTransientFlag(1600);
  const loc = () => locale();
  const desc = () => resolveLocalized(props.entry.description, loc()).trim();
  const copyValue = () => props.entry.copyValue?.trim() || "";
  const copyLabel = () => resolveLocalized(props.entry.copyLabel, loc()).trim();
  const hasUrl = () => isSafeExternalUrl(props.entry.url);
  const subtitle = () => desc() || resolveLocalized(props.entry.meta, loc()).trim() || (hasUrl() ? extractUrlHost(props.entry.url!) : "");

  function handleTilePress() {
    if (hasUrl()) {
      openExternalSafe(props.entry.url);
    } else if (copyValue()) {
      copyTextToClipboard(copyValue(), () => tileCopied.trigger());
    }
  }

  return (
    <View
      testID={`info-nav-tile-${props.entry.id}`}
      onMouseEnter={() => hovered.set(true)}
      onMouseLeave={() => hovered.set(false)}
      onPress={handleTilePress}
      tooltip={tip(entryTooltip(props.entry, loc(), props.sourceName))}
      class={`hover:bg-muted active:bg-accent ${FOCUS_RING}`}
      style={{
        width: props.width,
        height: NAV_TILE_HEIGHT,
        borderRadius: RADIUS.md,
        paddingHorizontal: TILE_PAD,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[12],
        ...colorTransition(),
      }}
    >
      <SiteIcon
        title={props.entry.title}
        seed={props.entry.url ? extractUrlHost(props.entry.url) : props.entry.title}
        iconKey={navIconKey(props.entry)}
        inline={props.entry.icon?.startsWith("data:") ? props.entry.icon : null}
        outerRadius={RADIUS.md}
        outerPadding={TILE_PAD}
      />
      <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
        <Text
          style={{ fontSize: FONT_SIZE.body, lineHeight: LINE_HEIGHT.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }}
          class="text-foreground"
        >
          {props.entry.title}
        </Text>
        <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class={tileCopied.active() ? "text-ring" : "text-muted-foreground"}>
          {tileCopied.active() ? t("info.nav.copied") : subtitle()}
        </Text>
      </View>

      {copyValue() && hasUrl() ? (
        <CopyPill testID={`info-nav-copy-${props.entry.id}`} value={copyValue()} label={copyLabel() || undefined} compact revealIcon={hovered()} />
      ) : null}

      {/* Actions keep their slot (no reflow); only their opacity follows hover. */}
      <View
        style={{
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[2],
          flexShrink: 0,
          opacity: hovered() ? 1 : 0,
          ...opacityTransition("base"),
        }}
      >
        <IconBtn
          testID={`info-nav-pin-${props.entry.id}`}
          size="sm"
          icon={props.entry.isPinned ? "pinOff" : "pin"}
          tone="muted-foreground"
          tooltip={tip(props.entry.isPinned ? t("info.nav.unpin") : t("info.nav.pin"))}
          onPress={() => props.onTogglePin(props.entry)}
        />
        {props.entry.isCustom && (
          <IconBtn
            testID={`info-nav-edit-${props.entry.id}`}
            size="sm"
            icon="pencil"
            tone="muted-foreground"
            tooltip={tip(t("common.edit"))}
            onPress={() => props.onEdit(props.entry)}
          />
        )}
        {props.entry.isCustom && (
          <IconBtn
            testID={`info-nav-delete-${props.entry.id}`}
            size="sm"
            icon="trash"
            tone="muted-foreground"
            tooltip={tip(t("common.delete"))}
            onPress={() => props.onDelete(props.entry)}
          />
        )}
      </View>
    </View>
  );
}

/** Table geometry shared by the header and rows so every column lines up. */
const TABLE_PAD_X = NAV_TABLE_FIXED.padX;
const TABLE_CHEVRON = NAV_TABLE_FIXED.chevron;
const TABLE_ACTIONS = NAV_TABLE_FIXED.actions;
const TABLE_GAP = NAV_TABLE_FIXED.gap;
const TABLE_NAME_INDENT = TABLE_PAD_X + TABLE_CHEVRON + TABLE_GAP;

function NavTableRow(props: {
  entry: NavEntryJs;
  columns: NavTableColumns;
  onTogglePin: (entry: NavEntryJs) => void;
  onEdit: (entry: NavEntryJs) => void;
  onDelete: (entry: NavEntryJs) => void;
}) {
  const hovered = signal(false);
  const expanded = signal(false);
  const loc = () => locale();
  const copyValue = () => props.entry.copyValue?.trim() || "";
  const copyLabel = () => resolveLocalized(props.entry.copyLabel, loc()).trim() || props.columns.labels.copy;
  const meta = () => resolveLocalized(props.entry.meta, loc()).trim();
  const desc = () => resolveLocalized(props.entry.description, loc()).trim();
  const note = () => resolveLocalized(props.entry.note, loc()).trim();
  const hasUrl = () => isSafeExternalUrl(props.entry.url);
  // Description and note cells are one line; a cut-off cell also goes into the row detail.
  const descCut = signal(false);
  const noteCut = signal(false);
  const folded = () => ({
    description: Boolean(props.columns.folded?.description) || descCut(),
    note: Boolean(props.columns.folded?.note) || noteCut(),
  });
  // Only rows with something the row cannot show expand (`9a-polish.md` P-6).
  const canExpand = () => hasNavTableDetail(props.entry, loc(), folded());

  return (
    <View testID={`info-nav-row-wrap-${props.entry.id}`} class="border-border/70" style={{ borderTopWidth: 1 }}>
      <View
        testID={`info-nav-row-${props.entry.id}`}
        onMouseEnter={() => hovered.set(true)}
        onMouseLeave={() => hovered.set(false)}
        onPress={canExpand() ? () => expanded.set(!expanded()) : undefined}
        class={canExpand() ? `hover:bg-muted/60 ${FOCUS_RING}` : undefined}
        style={{
          flexDirection: "row",
          alignItems: "center",
          minHeight: ROW.list,
          paddingHorizontal: TABLE_PAD_X,
          paddingVertical: SPACE[8],
          gap: TABLE_GAP,
          borderRadius: RADIUS.sm,
          ...colorTransition(),
        }}
      >
        <View style={{ width: TABLE_CHEVRON, alignItems: "center", flexShrink: 0 }}>
          {canExpand() ? (
            <View style={{ transform: expanded() ? "rotate(90deg)" : "rotate(0deg)", ...chevronTransition() }}>
              <Icon name="chevronRight" size="sm" tone="muted-foreground" />
            </View>
          ) : null}
        </View>

        <View style={{ flex: 2, minWidth: NAV_TABLE_MIN.name }}>
          <TruncText style={{ ...TYPE.body, numberOfLines: 2, textOverflow: "ellipsis" }} class="text-foreground">
            {props.entry.title}
          </TruncText>
        </View>

        {props.columns.showCopy && (
          <View style={{ flex: 1.4, minWidth: NAV_TABLE_MIN.copy, justifyContent: "center" }}>
            {copyValue() ? (
              <CopyPill testID={`info-nav-copy-${props.entry.id}`} value={copyValue()} label={copyLabel()} compact revealIcon={hovered()} />
            ) : null}
          </View>
        )}

        {props.columns.showMeta && (
          <View style={{ flex: 1.1, minWidth: NAV_TABLE_MIN.meta }}>
            <TruncText style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1, textOverflow: "ellipsis" }} class="text-secondary-foreground">
              {meta()}
            </TruncText>
          </View>
        )}

        {props.columns.showDescription && (
          <View style={{ flex: 2.2, minWidth: NAV_TABLE_MIN.description }}>
            <TruncText
              style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
              class="text-secondary-foreground"
              onTruncatedChange={(cut) => descCut.set(cut)}
            >
              {desc()}
            </TruncText>
          </View>
        )}

        {props.columns.showNote && (
          <View style={{ flex: 1.6, minWidth: NAV_TABLE_MIN.note }}>
            <TruncText
              style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }}
              class="text-muted-foreground"
              onTruncatedChange={(cut) => noteCut.set(cut)}
            >
              {note()}
            </TruncText>
          </View>
        )}

        <View
          style={{
            width: TABLE_ACTIONS,
            flexDirection: "row",
            alignItems: "center",
            justifyContent: "flex-end",
            gap: SPACE[2],
            flexShrink: 0,
          }}
        >
          <View style={{ flexDirection: "row", gap: SPACE[2], opacity: hovered() ? 1 : 0, ...opacityTransition("base") }}>
            <IconBtn
              testID={`info-nav-pin-${props.entry.id}`}
              size="sm"
              icon={props.entry.isPinned ? "pinOff" : "pin"}
              tone="muted-foreground"
              tooltip={tip(props.entry.isPinned ? t("info.nav.unpin") : t("info.nav.pin"))}
              onPress={() => props.onTogglePin(props.entry)}
            />
            {props.entry.isCustom && (
              <IconBtn
                testID={`info-nav-edit-${props.entry.id}`}
                size="sm"
                icon="pencil"
                tone="muted-foreground"
                tooltip={tip(t("common.edit"))}
                onPress={() => props.onEdit(props.entry)}
              />
            )}
          </View>
          {/* The link keeps its slot on rows without one, so the actions never shift. */}
          <View style={{ width: CONTROL.sm, flexShrink: 0 }}>
            {hasUrl() && (
              <IconBtn
                testID={`info-nav-open-${props.entry.id}`}
                size="sm"
                icon="externalLink"
                tone="muted-foreground"
                tooltip={tip(t("info.action.openInBrowser"))}
                onPress={() => openExternalSafe(props.entry.url)}
              />
            )}
          </View>
        </View>
      </View>

      {expanded() && <NavDetailPanel entry={props.entry} indent={TABLE_NAME_INDENT} folded={folded()} />}
    </View>
  );
}

/** A directory category laid out as a borderless table (`hub.md` §8.3, `9a-polish.md` P-6). */
export function NavTableSection(props: {
  group: NavCategoryGroupJs;
  /** Available width; columns that do not fit fold into the row detail. */
  width?: number;
  onTogglePin: (entry: NavEntryJs) => void;
  onEdit: (entry: NavEntryJs) => void;
  onDelete: (entry: NavEntryJs) => void;
}) {
  const columns = computed(() => fitNavTableColumns(resolveNavTableColumns(props.group, locale()), props.width));
  const header = (label: string, style: ViewStyle, testID?: string) => (
    <View testID={testID} style={style}>
      <Text style={TYPE.caption} class="text-muted-foreground">
        {label}
      </Text>
    </View>
  );

  return (
    <View testID={`info-nav-table-${props.group.id}`}>
      <View
        testID={`info-nav-table-header-${props.group.id}`}
        style={{
          flexDirection: "row",
          alignItems: "center",
          height: CONTROL.md,
          paddingHorizontal: TABLE_PAD_X,
          gap: TABLE_GAP,
        }}
      >
        <View style={{ width: TABLE_CHEVRON, flexShrink: 0 }} />
        {header(columns().labels.name, { flex: 2, minWidth: NAV_TABLE_MIN.name })}
        {columns().showCopy && header(columns().labels.copy, { flex: 1.4, minWidth: NAV_TABLE_MIN.copy }, `info-nav-col-copy-${props.group.id}`)}
        {columns().showMeta && header(columns().labels.meta, { flex: 1.1, minWidth: NAV_TABLE_MIN.meta }, `info-nav-col-meta-${props.group.id}`)}
        {columns().showDescription &&
          header(columns().labels.description, { flex: 2.2, minWidth: NAV_TABLE_MIN.description }, `info-nav-col-desc-${props.group.id}`)}
        {columns().showNote && header(columns().labels.note, { flex: 1.6, minWidth: NAV_TABLE_MIN.note }, `info-nav-col-note-${props.group.id}`)}
        <View style={{ width: TABLE_ACTIONS, flexShrink: 0 }} />
      </View>

      <Each of={props.group.entries} key={(e) => e.id}>
        {(e) => (
          <NavTableRow
            entry={e()}
            columns={columns()}
            onTogglePin={props.onTogglePin}
            onEdit={props.onEdit}
            onDelete={props.onDelete}
          />
        )}
      </Each>
    </View>
  );
}

function SectionHeader(props: { label: string; count: number }) {
  return (
    <View style={{ flexDirection: "row", alignItems: "baseline", gap: SPACE[8], paddingLeft: TILE_PAD, height: LINE_HEIGHT.caption }}>
      <Text style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold }} class="text-muted-foreground">
        {props.label}
      </Text>
      <Text style={{ ...TYPE.caption, fontVariant: ["tabular-nums"] }} class="text-muted-foreground/70">
        {String(props.count)}
      </Text>
    </View>
  );
}

function NavGrid(props: {
  entries: NavEntryJs[];
  tileWidth: number;
  keyPrefix: string;
  sourceName: (entry: NavEntryJs) => string | null;
  onTogglePin: (entry: NavEntryJs) => void;
  onEdit: (entry: NavEntryJs) => void;
  onDelete: (entry: NavEntryJs) => void;
}) {
  return (
    <View style={{ flexDirection: "row", flexWrap: "wrap", gap: GRID_GAP }}>
      <Each of={props.entries} key={(e) => `${props.keyPrefix}${e.id}`}>
        {(e) => (
          <NavTile
            entry={e()}
            width={props.tileWidth}
            sourceName={props.sourceName(e())}
            onTogglePin={props.onTogglePin}
            onEdit={props.onEdit}
            onDelete={props.onDelete}
          />
        )}
      </Each>
    </View>
  );
}

/** A source heading in the directory sidebar; folds the source's categories. */
function NavSourceRow(props: { label: string; count: number; open: boolean; onToggle: () => void; testID?: string }) {
  return (
    <View
      testID={props.testID}
      onPress={props.onToggle}
      class={`hover:bg-muted ${FOCUS_RING}`}
      style={{
        height: CONTROL.md,
        paddingLeft: SPACE[8],
        paddingRight: SPACE[8],
        borderRadius: RADIUS.sm,
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[6],
        minWidth: 0,
        ...colorTransition(),
      }}
    >
      <View style={{ transform: props.open ? "rotate(90deg)" : "rotate(0deg)", ...chevronTransition() }}>
        <Icon name="chevronRight" size="sm" tone="muted-foreground" />
      </View>
      <TruncText
        style={{ flex: 1, minWidth: 0, ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }}
        class="text-foreground"
      >
        {props.label}
      </TruncText>
      <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"], flexShrink: 0 }} class="text-muted-foreground">
        {String(props.count)}
      </Text>
    </View>
  );
}

/** Category rows nest under their source heading by the chevron plus its gap. */
const SIDEBAR_NEST = ICON_SIZE.sm + SPACE[6];

export function NavView(props: {
  active: boolean;
  sources: InfoSourceJs[];
  addLinkOpen: boolean;
  onCloseAddLink: () => void;
  onOpenAddLink: () => void;
  onBrowsePacks: () => void;
  onHasEntriesChange?: (has: boolean) => void;
}) {
  const query = signal("");
  /** The sidebar row the user picked; `null` until then (falls back to `defaultNavSelection`). */
  const picked = signal<string | null>(null);
  const expandedSources = signal<ReadonlySet<string> | null>(null);
  const allNav = signal<NavListJs>(EMPTY_NAV);
  const editingEntry = signal<NavEntryJs | undefined>(undefined);
  const contentWidth = signal(0);
  const scrollY = signal(0);
  let scrollRef: ScrollRef | undefined;

  function reloadNav(): boolean {
    const res = preview.infoListNav(null, null, false);
    const full = res.ok && res.nav ? res.nav : EMPTY_NAV;
    allNav.set(full);
    requestSiteIcons([...full.pinned, ...full.categories.flatMap((c) => c.entries)].map(navIconKey));
    return res.ok;
  }

  activeStampedEffect(
    () => props.active,
    () => `${infoRevision()}|${props.sources.length}`,
    () => reloadNav(),
  );

  const searching = computed(() => query().trim().length > 0);
  const sidebar = computed(() => buildNavSidebar(allNav().categories, locale(), t("info.nav.customCategory")));
  /** Headings only help when more than one source feeds the directory. */
  const multiSource = computed(() => sidebar().length > 1);

  /** The view on the right: the picked row while it still exists, else the default. */
  const selection = computed<string | null>(() => {
    const full = allNav();
    const p = picked();
    if (p === NAV_PINNED || (p && full.categories.some((g) => g.id === p && g.entries.length > 0))) return p;
    return defaultNavSelection(full.pinned.length, full.categories);
  });

  function sourceKeyOf(categoryId: string | null): string | null {
    const g = allNav().categories.find((c) => c.id === categoryId);
    return g ? navGroupSourceKey(g) : null;
  }

  // Sources start folded except the one holding the current view, so the sidebar fits at a glance.
  effect(() => {
    if (expandedSources() !== null || sidebar().length === 0) return;
    const key = sourceKeyOf(selection());
    expandedSources.set(new Set(key === null ? [] : [key]));
  });

  function toggleSource(key: string) {
    const next = new Set(expandedSources() ?? []);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    expandedSources.set(next);
  }

  function select(id: string) {
    query.set("");
    picked.set(id);
  }

  // Each view and each new search starts at the top.
  effect(() => {
    void selection();
    void query();
    scrollRef?.scrollTo({ y: 0, animated: false });
  });

  /** What the right pane shows: search results across everything, or the selected view. */
  const visibleNav = computed<NavListJs>(() => {
    const full = allNav();
    const q = query().trim();
    const loc = locale();
    if (q) {
      const pinned = full.pinned.filter((e) => matchesNavQuery(e, q, loc));
      const categories = full.categories
        .map((g) => ({ ...g, entries: rankNavMatches(g.entries.filter((e) => matchesNavQuery(e, q, loc)), q) }))
        .filter((g) => g.entries.length > 0);
      return { pinned, categories };
    }
    const sel = selection();
    if (sel === NAV_PINNED) return { pinned: full.pinned, categories: [] };
    return { pinned: [], categories: full.categories.filter((g) => g.id === sel) };
  });

  const hasAnyEntries = computed(() => allNav().pinned.length > 0 || allNav().categories.some((c) => c.entries.length > 0));
  effect(() => {
    props.onHasEntriesChange?.(hasAnyEntries());
  });
  const geometry = computed(() => navGridGeometry(contentWidth(), GRID_GAP, MIN_TILE_WIDTH));
  const hasVisibleResults = computed(
    () => visibleNav().pinned.length > 0 || visibleNav().categories.some((c) => c.entries.length > 0),
  );

  function categoryLabel(g: NavCategoryGroupJs): string {
    return g.id === "custom" ? t("info.nav.customCategory") : resolveLocalized(g.label, locale()) || g.id;
  }

  function sourceNameOf(entry: NavEntryJs): string | null {
    if (!multiSource()) return null;
    if (entry.isCustom) return t("info.nav.customCategory");
    return resolveLocalized(entry.sourceName, locale()).trim() || null;
  }

  /** Height of the pinned block in search results for `count` tiles (header, rows, section gap). */
  function pinnedBlockHeight(count: number): number {
    if (count === 0) return 0;
    const rows = Math.ceil(count / geometry().cols);
    return SECTION_HEADER + rows * NAV_TILE_HEIGHT + (rows - 1) * GRID_GAP + SECTION_GAP;
  }

  function handleTogglePin(entry: NavEntryJs) {
    const before = pinnedBlockHeight(visibleNav().pinned.length);
    const res = entry.isPinned ? preview.infoUnpinNav(entry.id) : preview.infoPinNav(entry.id);
    if (!res.ok) {
      showErrorToast(res, { context: t("info.nav.pin") });
      return;
    }
    bumpInfoRevision();
    reloadNav();
    // In search results the pinned block sits above everything: shift the scroll by the same
    // amount in this turn so the entry under the pointer stays put (`9a-polish.md` B-6).
    if (!searching()) return;
    const delta = pinnedBlockHeight(visibleNav().pinned.length) - before;
    if (delta !== 0 && scrollY() > 0) {
      scrollRef?.scrollTo({ y: Math.max(0, scrollY() + delta), animated: false });
    }
  }

  const pendingDelete = signal<NavEntryJs | undefined>(undefined);

  function handleDeleteCustom(entry: NavEntryJs) {
    const res = preview.infoRemoveCustomNav(entry.id);
    if (!res.ok) {
      showErrorToast(res, { context: t("common.delete") });
      return;
    }
    bumpInfoRevision();
  }

  function requestDeleteCustom(entry: NavEntryJs) {
    pendingDelete.set(entry);
  }

  const modalOpen = () => props.addLinkOpen || editingEntry() !== undefined;
  const closeModal = () => {
    editingEntry.set(undefined);
    props.onCloseAddLink();
  };

  const categoryRow = (c: NavSidebarCategory, indent: number) => (
    <SidebarRow
      testID={`info-nav-cat-${c.id}`}
      indent={indent}
      label={c.label}
      count={c.count}
      active={!searching() && selection() === c.id}
      onPress={() => select(c.id)}
    />
  );

  return (
    <View style={{ flex: 1, minHeight: 0, flexDirection: "column" }} testID="info-nav-view">
      <If
        when={hasAnyEntries()}
        else={
          <EmptyState
            testID="info-nav-empty"
            placement="tab"
            icon="compass"
            title={t("info.nav.empty.title")}
            hint={t("info.nav.empty.desc")}
            action={<Btn testID="info-nav-empty-cta" variant="primary" icon="download" label={t("info.nav.empty.cta")} onPress={props.onBrowsePacks} />}
            secondary={<Btn testID="info-nav-empty-add-link" variant="outline" icon="plus" label={t("info.nav.empty.addLink")} onPress={props.onOpenAddLink} />}
          />
        }
      >
        <View style={{ flex: 1, minHeight: 0, flexDirection: "row" }}>
          {/* Sidebar: search over the whole directory, then pinned and each source's categories. */}
          <WithSidebar
            open
            width="wide"
            testID="info-nav-sidebar"
            sidebar={
            <View style={{ flex: 1, minHeight: 0 }}>
              <View style={{ padding: SPACE[8], flexShrink: 0 }}>
                <SearchInput
                  testID="info-nav-search"
                  value={query()}
                  placeholder={t("info.nav.searchPlaceholder")}
                  onChange={(v) => query.set(v)}
                />
              </View>
              <Scroll style={{ flex: 1 }}>
                <View style={{ paddingHorizontal: SPACE[8], paddingBottom: SPACE[8], gap: SPACE[2] }}>
                  {/* Always present so pinning the first entry never shifts the list. */}
                  <SidebarRow
                    testID="info-nav-cat-pinned"
                    icon="pin"
                    label={t("info.nav.pinnedSection")}
                    count={allNav().pinned.length > 0 ? allNav().pinned.length : undefined}
                    active={!searching() && selection() === NAV_PINNED}
                    onPress={() => select(NAV_PINNED)}
                  />
                  <View style={{ height: SPACE[8] }} />
                  <Each of={sidebar()} key={(src) => src.key}>
                    {(src) => (
                      <If
                        when={multiSource() && src().categories.length > 1}
                        else={
                          <View style={{ gap: SPACE[2] }}>
                            <Each of={src().categories} key={(c) => c.id}>
                              {(c) => categoryRow(c(), 0)}
                            </Each>
                          </View>
                        }
                      >
                        <View style={{ gap: SPACE[2] }}>
                          <NavSourceRow
                            testID={`info-nav-source-${src().key}`}
                            label={src().label}
                            count={src().count}
                            open={expandedSources()?.has(src().key) ?? false}
                            onToggle={() => toggleSource(src().key)}
                          />
                          <Collapsible open={expandedSources()?.has(src().key) ?? false}>
                            <View style={{ gap: SPACE[2] }}>
                              <Each of={src().categories} key={(c) => c.id}>
                                {(c) => categoryRow(c(), SIDEBAR_NEST)}
                              </Each>
                            </View>
                          </Collapsible>
                        </View>
                      </If>
                    )}
                  </Each>
                </View>
              </Scroll>
            </View>
            }
          >

          <View style={{ flex: 1, minWidth: 0, minHeight: 0 }}>
            <If
              when={hasVisibleResults()}
              else={
                <If
                  when={searching()}
                  else={<SectionEmpty message={t("info.nav.pinnedEmpty")} style={{ flex: 1 }} />}
                >
                  <FilterEmpty message={t("info.nav.emptyFiltered")} onClear={() => query.set("")} />
                </If>
              }
            >
              <Scroll
                ref={(r: ScrollRef) => (scrollRef = r)}
                onScroll={(e) => scrollY.set(e.offset.y)}
                style={{ flex: 1 }}
              >
                <View
                  onLayout={(e) => {
                    const w = Math.floor(e.bounds.size.width) - 2 * (GUTTER - TILE_PAD);
                    if (w !== contentWidth()) contentWidth.set(w);
                  }}
                  style={{ paddingHorizontal: GUTTER - TILE_PAD, paddingTop: SPACE[16], paddingBottom: SPACE[32], gap: SECTION_GAP }}
                >
                  <If when={visibleNav().pinned.length > 0}>
                    <View testID="info-nav-pinned-section" style={{ gap: SPACE[8] }}>
                      <If when={searching()}>
                        <SectionHeader label={t("info.nav.pinnedSection")} count={visibleNav().pinned.length} />
                      </If>
                      <NavGrid
                        entries={visibleNav().pinned}
                        tileWidth={geometry().tileWidth}
                        keyPrefix="pin:"
                        sourceName={sourceNameOf}
                        onTogglePin={handleTogglePin}
                        onEdit={(entry) => editingEntry.set(entry)}
                        onDelete={requestDeleteCustom}
                      />
                    </View>
                  </If>

                  <Each of={visibleNav().categories} key={(g) => g.id}>
                    {(g) => (
                      <View testID={`info-nav-group-${g().id}`} style={{ gap: SPACE[8] }}>
                        <If when={searching()}>
                          <SectionHeader label={categoryLabel(g())} count={g().entries.length} />
                        </If>
                        <If
                          when={g().layout === "table"}
                          else={
                            <NavGrid
                              entries={g().entries}
                              tileWidth={geometry().tileWidth}
                              keyPrefix=""
                              sourceName={sourceNameOf}
                              onTogglePin={handleTogglePin}
                              onEdit={(entry) => editingEntry.set(entry)}
                              onDelete={requestDeleteCustom}
                            />
                          }
                        >
                          <NavTableSection
                            group={g()}
                            width={contentWidth()}
                            onTogglePin={handleTogglePin}
                            onEdit={(entry) => editingEntry.set(entry)}
                            onDelete={requestDeleteCustom}
                          />
                        </If>
                      </View>
                    )}
                  </Each>
                </View>
              </Scroll>
            </If>
          </View>
          </WithSidebar>
        </View>
      </If>

      <CustomLinkModal open={modalOpen()} editing={editingEntry()} onClose={closeModal} onSaved={() => bumpInfoRevision()} />
      <ConfirmDeleteModal
        open={Boolean(pendingDelete())}
        onClose={() => pendingDelete.set(undefined)}
        testID="info-nav-delete-modal"
        confirmTestID="info-nav-delete-confirm"
        title={pendingDelete() ? t("info.nav.deleteTitle", { name: pendingDelete()!.title }) : ""}
        description={t("info.nav.deleteDesc")}
        onConfirm={() => {
          const target = pendingDelete();
          pendingDelete.set(undefined);
          if (target) handleDeleteCustom(target);
        }}
      />
    </View>
  );
}
