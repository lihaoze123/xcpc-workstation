// 「添加题目」 (训练 → 做题, Phase 10 §2.2): a pasted OJ URL (resolved offline for title and
// rating), a free title, or a workspace problem, recorded as 待补 or, for an offline AC, 已过.

import { cleanup, computed, effect, Scroll, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import type { ProblemSummaryJs, ResolvedProblemUrlJs } from "xcpc-workstation/native";
import { t } from "../i18n";
import { Icon } from "../Icon";
import { Btn, Chip, DelayedSpinner, FieldLabel, FOCUS_RING, IconBtn, RatingBadge, Segmented, TruncText } from "../kit";
import { DialogHeader, Modal } from "../Modal";
import { colorTransition } from "../tokens";
import { preview, refresh } from "../store";
import { popoverShadow } from "../theme";
import { isEn } from "./locale";
import { platformDisplayName, type ManualLogStatus } from "./types";

import { CONTROL, FONT_SIZE, FONT_WEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
export interface ManualLogModalProps {
  open: boolean;
  onClose: () => void;
  onSaved: () => void;
  submitRecord?: (reqJson: string) => {
    ok: boolean;
    libraryProblemId?: string | null;
    error?: string | null;
  };
  /** Test seam for real-time offline URL resolution (Phase 10.5 §2.3). */
  resolveProblemUrl?: (url: string) => Promise<ResolvedProblemUrlJs>;
}

function todayDateString(): string {
  const now = new Date();
  const y = now.getFullYear();
  const m = String(now.getMonth() + 1).padStart(2, "0");
  const d = String(now.getDate()).padStart(2, "0");
  return `${y}-${m}-${d}`;
}

function looksLikeUrl(s: string): boolean {
  const trimmed = s.trim().toLowerCase();
  return trimmed.startsWith("http://") || trimmed.startsWith("https://");
}

function parseTagsInput(raw: string): string[] {
  return raw
    .split(/[,，]/)
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

function formatDateToRfc3339(dateStr: string): string | null {
  const trimmed = dateStr.trim();
  if (!trimmed) return null;
  if (/^\d{4}-\d{2}-\d{2}$/.test(trimmed)) {
    const today = todayDateString();
    if (trimmed === today) {
      return new Date().toISOString();
    }
    return `${trimmed}T12:00:00Z`;
  }
  return trimmed;
}

export function ManualLogModal(props: ManualLogModalProps) {
  const problemInput = signal("");
  const debouncedProblemInput = signal("");
  const linkedProblemId = signal<string | undefined>(undefined);
  const status = signal<ManualLogStatus>("todo");
  const ratingInput = signal("");
  const tagsInput = signal("");
  const urlInput = signal("");
  const dateInput = signal(todayDateString());
  const noteInput = signal("");
  const showSuggestions = signal(false);
  const showMore = signal(false);
  const resolvingUrl = signal(false);
  const resolvedUrl = signal<ResolvedProblemUrlJs | null>(null);
  const urlResolveFailed = signal(false);
  const errorMsg = signal("");
  const saving = signal(false);
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let resolveTimer: ReturnType<typeof setTimeout> | undefined;
  let resolveSeq = 0;

  cleanup(() => {
    clearTimeout(searchTimer);
    clearTimeout(resolveTimer);
  });

  const scheduleUrlResolve = (raw: string) => {
    clearTimeout(resolveTimer);
    const trimmed = raw.trim();
    if (!looksLikeUrl(trimmed)) {
      resolvingUrl.set(false);
      resolvedUrl.set(null);
      urlResolveFailed.set(false);
      return;
    }
    const seq = ++resolveSeq;
    resolvingUrl.set(true);
    urlResolveFailed.set(false);
    resolveTimer = setTimeout(() => {
      const resolver = props.resolveProblemUrl ?? ((u: string) => preview.resolveProblemUrl(u));
      if (typeof resolver !== "function") {
        resolvingUrl.set(false);
        return;
      }
      void resolver(trimmed)
        .then((res) => {
          if (seq !== resolveSeq) return;
          resolvingUrl.set(false);
          if (res.ok) {
            resolvedUrl.set(res);
            urlResolveFailed.set(false);
            if (res.rating != null && !ratingInput().trim()) ratingInput.set(String(res.rating));
            if (res.tags && res.tags.length > 0 && !tagsInput().trim()) tagsInput.set(res.tags.join(", "));
            if (res.url) urlInput.set(res.url);
          } else {
            resolvedUrl.set(null);
            urlResolveFailed.set(true);
          }
        })
        .catch(() => {
          if (seq !== resolveSeq) return;
          resolvingUrl.set(false);
          resolvedUrl.set(null);
          urlResolveFailed.set(true);
        });
    }, 180);
  };

  const setProblemQuery = (val: string, immediate = false) => {
    problemInput.set(val);
    clearTimeout(searchTimer);
    if (immediate || val === "") {
      debouncedProblemInput.set(val);
      return;
    }
    searchTimer = setTimeout(() => {
      searchTimer = undefined;
      debouncedProblemInput.set(val);
    }, 120);
  };

  // Reset form each time the modal opens.
  effect(() => {
    if (props.open) {
      clearTimeout(searchTimer);
      clearTimeout(resolveTimer);
      resolveSeq += 1;
      problemInput.set("");
      debouncedProblemInput.set("");
      linkedProblemId.set(undefined);
      status.set("todo");
      ratingInput.set("");
      tagsInput.set("");
      urlInput.set("");
      dateInput.set(todayDateString());
      noteInput.set("");
      showSuggestions.set(false);
      showMore.set(false);
      resolvingUrl.set(false);
      resolvedUrl.set(null);
      urlResolveFailed.set(false);
      errorMsg.set("");
      saving.set(false);
    }
  });

  const suggestions = computed<ProblemSummaryJs[]>(() => {
    if (!props.open || !showSuggestions() || linkedProblemId()) return [];
    const q = debouncedProblemInput().trim();
    if (looksLikeUrl(q)) return [];
    try {
      const list = preview.searchProblems({
        text: q || null,
        tags: [],
        ratingMin: null,
        ratingMax: null,
        platform: null,
        group: null,
        ungroupedOnly: false,
      });
      return list.slice(0, 6);
    } catch {
      return [];
    }
  });

  const pickWorkspaceProblem = (p: ProblemSummaryJs) => {
    linkedProblemId.set(p.id);
    setProblemQuery(p.title || p.id, true);
    if (p.rating != null) ratingInput.set(String(p.rating));
    if (p.tags.length > 0) tagsInput.set(p.tags.join(", "));
    const firstUrl = p.sources.find((s) => s.url)?.url;
    if (firstUrl && !urlInput().trim()) urlInput.set(firstUrl);
    showSuggestions.set(false);
    errorMsg.set("");
  };

  const clearLinkedProblem = () => {
    linkedProblemId.set(undefined);
    showSuggestions.set(true);
  };

  const statusItems = computed(() => [
    { value: "todo" as const, label: t("training.manualLog.statusTodo"), testID: "manual-log-status-todo" },
    { value: "ac" as const, label: t("training.manualLog.statusAc"), testID: "manual-log-status-ac" },
  ]);

  const submit = () => {
    if (saving()) return;
    const rawProblem = problemInput().trim();
    const pid = linkedProblemId();
    const rawUrl = urlInput().trim();

    if (!pid && !rawProblem && !rawUrl) {
      errorMsg.set(t("training.manualLog.errorRequired"));
      return;
    }

    let parsedRating: number | null = null;
    const rawRating = ratingInput().trim();
    if (rawRating.length > 0) {
      const n = Number(rawRating);
      if (!Number.isInteger(n) || n < 0 || n > 5000) {
        errorMsg.set(t("training.manualLog.errorRating"));
        return;
      }
      parsedRating = n;
    }

    const isUrlInProblemField = !pid && looksLikeUrl(rawProblem);
    const meta = resolvedUrl();
    const effectiveUrl = rawUrl || (isUrlInProblemField ? (meta?.url || rawProblem) : null);
    const effectiveTitle = pid
      ? null
      : isUrlInProblemField
        ? (meta?.title || null)
        : rawProblem || null;
    const parsedTags = parseTagsInput(tagsInput());
    const effectiveAt = formatDateToRfc3339(dateInput());
    const effectiveNote = noteInput().trim() || null;

    const payload: Record<string, unknown> = {
      status: status(),
    };
    if (pid) payload.problem_id = pid;
    if (meta?.ok && meta.platform) payload.platform = meta.platform;
    if (meta?.ok && meta.problemKey) payload.problem_key = meta.problemKey;
    if (effectiveTitle) payload.title = effectiveTitle;
    if (effectiveUrl) payload.url = effectiveUrl;
    if (parsedRating !== null) payload.rating = parsedRating;
    else if (meta?.ok && meta.rating != null) payload.rating = meta.rating;
    if (parsedTags.length > 0) payload.tags = parsedTags;
    if (effectiveAt) payload.at = effectiveAt;
    if (effectiveNote) payload.note = effectiveNote;

    saving.set(true);
    errorMsg.set("");
    try {
      const submitFn = props.submitRecord ?? ((json: string) => preview.trainingLogRecord(json));
      const res = submitFn(JSON.stringify(payload));
      if (!res.ok) {
        errorMsg.set(res.error || t("training.manualLog.errorSaveFailed"));
        return;
      }
      refresh();
      props.onClose();
      props.onSaved();
    } catch (err) {
      errorMsg.set(err instanceof Error ? err.message : t("training.manualLog.errorSaveFailed"));
    } finally {
      saving.set(false);
    }
  };

  return (
    <Modal open={props.open} onClose={props.onClose} width={520} testID="manual-log-modal">
      <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
        <DialogHeader
          icon="filePenLine"
          title={t("training.manualLog.title")}
          description={t("training.manualLog.desc")}
        />

        {/* Required: Problem title / URL / workspace picker */}
        <View style={{ gap: SPACE[6], position: "relative", zIndex: 20 }}>
          <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", gap: SPACE[8] }}>
            <FieldLabel label={t("training.manualLog.problemLabel")} />
            <If when={linkedProblemId()}>
              {(pid) => (
                <View
                  testID="manual-log-linked-badge"
                  class="bg-muted"
                  style={{
                    height: 20, // token-exempt: compact tag chip height
                    paddingLeft: SPACE[8],
                    paddingRight: SPACE[4],
                    borderRadius: RADIUS.xs,
                    flexDirection: "row",
                    alignItems: "center",
                    gap: SPACE[4],
                  }}
                >
                  <Icon name="link" size="sm" tone="muted-foreground" />
                  <Text style={{ fontSize: FONT_SIZE.micro, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                    {pid()}
                  </Text>
                  <IconBtn
                    testID="manual-log-unlink-btn"
                    icon="x"
                    size="sm"
                    tone="muted-foreground"
                    onPress={clearLinkedProblem}
                  />
                </View>
              )}
            </If>
          </View>

          <View style={{ position: "relative", zIndex: 30 }}>
            <View
              class="bg-background border border-border focus-within:border-input"
              style={{
                height: CONTROL.lg,
                borderRadius: RADIUS.sm,
                paddingLeft: SPACE[12],
                paddingRight: SPACE[8],
                flexDirection: "row",
                alignItems: "center",
                gap: SPACE[6],
              }}
            >
              <Input
                testID="manual-log-problem-input"
                class="bg-transparent text-foreground placeholder:text-muted-foreground"
                style={{ flex: 1, height: CONTROL.md, fontSize: FONT_SIZE.body }}
                value={problemInput()}
                placeholder={t("training.manualLog.problemPlaceholder")}
                autoCapitalize="none"
                autoCorrect={false}
                onFocus={() => {
                  if (!linkedProblemId()) showSuggestions.set(true);
                }}
                onChange={(e) => {
                  const val = e.value;
                  setProblemQuery(val);
                  errorMsg.set("");
                  if (linkedProblemId()) {
                    linkedProblemId.set(undefined);
                  }
                  if (looksLikeUrl(val)) {
                    urlInput.set(val.trim());
                    scheduleUrlResolve(val);
                  } else {
                    scheduleUrlResolve("");
                  }
                  showSuggestions.set(true);
                }}
              />
              <If when={problemInput().length > 0}>
                <IconBtn
                  icon="x"
                  size="sm"
                  tone="muted-foreground"
                  onPress={() => {
                    setProblemQuery("", true);
                    linkedProblemId.set(undefined);
                    urlInput.set("");
                    scheduleUrlResolve("");
                    showSuggestions.set(true);
                  }}
                />
              </If>
            </View>

            {/* Live workspace problem suggestions (floating overlay: never shifts modal height or input) */}
            <If when={suggestions().length > 0}>
              <View
                testID="manual-log-suggestions"
                class="bg-popover border border-border"
                style={{
                  position: "absolute",
                  top: 38,
                  left: 0,
                  right: 0,
                  zIndex: 50,
                  borderRadius: RADIUS.md,
                  maxHeight: 168,
                  overflow: "hidden",
                  boxShadow: popoverShadow(),
                }}
              >
                <Scroll style={{ maxHeight: 168 }}>
                  <Each of={suggestions()} key={(p) => p.id}>
                    {(prob, idx) => (
                      <View>
                        <If when={idx() > 0}>
                          <View style={{ height: 1, marginLeft: SPACE[8], marginRight: SPACE[8] }} class="bg-border" />
                        </If>
                        <View
                          testID={`manual-log-suggestion-${prob().id}`}
                          onPress={() => pickWorkspaceProblem(prob())}
                          class={`hover:bg-accent active:bg-accent ${FOCUS_RING}`}
                          style={{
                            paddingTop: SPACE[8],
                            paddingBottom: SPACE[8],
                            paddingLeft: SPACE[12],
                            paddingRight: SPACE[12],
                            flexDirection: "row",
                            alignItems: "center",
                            gap: SPACE[8],
                            ...colorTransition(),
                          }}
                        >
                          <TruncText
                            style={{ fontSize: FONT_SIZE.caption, fontWeight: FONT_WEIGHT.semibold, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                            class="text-foreground"
                          >
                            {prob().title || prob().id}
                          </TruncText>
                          <Text style={{ fontSize: FONT_SIZE.micro, fontVariant: ["tabular-nums"], flexShrink: 0 }} class="text-muted-foreground">
                            {prob().id}
                          </Text>
                          <If when={prob().rating != null || !!prob().sources?.[0]?.difficulty}>
                            <RatingBadge
                              rating={prob().rating}
                              sourceDifficulty={prob().sources?.[0]?.difficulty}
                              platform={prob().sources?.[0]?.platform}
                            />
                          </If>
                        </View>
                      </View>
                    )}
                  </Each>
                </Scroll>
              </View>
            </If>
          </View>
        </View>

        {/* Live offline URL resolution preview card (Phase 10.5 §2.3) */}
        <If when={resolvingUrl() || Boolean(resolvedUrl()) || urlResolveFailed()}>
          <View
            testID="manual-log-url-preview"
            class="bg-muted/50 border border-border/70"
            style={{
              padding: SPACE[12],
              borderRadius: RADIUS.sm,
              gap: SPACE[6],
            }}
          >
            <If when={resolvingUrl()}>
              <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
                <DelayedSpinner active size={14} />
                <Text style={TYPE.caption} class="text-muted-foreground">
                  {t("training.manualLog.urlResolveLoading")}
                </Text>
              </View>
            </If>
            <If when={!resolvingUrl() && Boolean(resolvedUrl())}>
              {() => {
                const meta = resolvedUrl()!;
                return (
                  <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8], flexWrap: "wrap" }}>
                    <If when={meta.platform}>
                      <Chip label={platformDisplayName(meta.platform!, isEn())} />
                    </If>
                    <If when={meta.problemKey}>
                      <Text
                        style={{ ...TYPE.caption, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
                        class="text-foreground"
                      >
                        {meta.problemKey}
                      </Text>
                    </If>
                    <If when={meta.title}>
                      <TruncText
                        style={{ ...TYPE.body, flex: 1, minWidth: 0, numberOfLines: 1, textOverflow: "ellipsis" }}
                        class="text-foreground"
                      >
                        {meta.title}
                      </TruncText>
                    </If>
                    <If when={meta.rating != null}>
                      <RatingBadge tone="oj" rating={meta.rating} platform={meta.platform} />
                    </If>
                  </View>
                );
              }}
            </If>
            <If when={!resolvingUrl() && !resolvedUrl() && urlResolveFailed()}>
              <Text style={TYPE.caption} class="text-muted-foreground">
                {t("training.manualLog.urlResolveFailed")}
              </Text>
            </If>
          </View>
        </If>

        {/* Required: Status segmented control (full-width matching inputs, Phase 8E §5) */}
        <View style={{ gap: SPACE[6] }}>
          <FieldLabel label={t("training.manualLog.statusLabel")} />
          <Segmented
            items={statusItems()}
            value={status()}
            onChange={(next) => status.set(next)}
            fullWidth
          />
        </View>

        {/* Optional manual fields: collapsed by default (Phase 10.5 §2.3) */}
        <View style={{ gap: SPACE[12] }}>
          <View
            testID="manual-log-more-toggle"
            onPress={() => showMore.set(!showMore())}
            class={`hover:bg-muted ${FOCUS_RING}`}
            style={{
              height: CONTROL.md,
              paddingLeft: SPACE[4],
              paddingRight: SPACE[8],
              borderRadius: RADIUS.sm,
              flexDirection: "row",
              alignItems: "center",
              gap: SPACE[6],
              alignSelf: "flex-start",
              ...colorTransition(),
            }}
          >
            <Icon name={showMore() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
            <Text style={{ ...TYPE.caption, numberOfLines: 1, textOverflow: "ellipsis" }} class="text-muted-foreground">
              {showMore() ? t("training.manualLog.hideMoreFields") : t("training.manualLog.moreFields")}
            </Text>
          </View>

          <If when={showMore()}>
            <View style={{ gap: SPACE[12] }}>
          {/* Row 1: Rating + Date */}
          <View style={{ flexDirection: "row", gap: SPACE[8] }}>
            <View style={{ flex: 1, gap: SPACE[4] }}>
              <FieldLabel label={t("training.manualLog.ratingLabel")} />
              <View
                class="bg-background border border-border focus-within:border-input"
                style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], justifyContent: "center" }}
              >
                <Input
                  testID="manual-log-rating-input"
                  class="bg-transparent text-foreground placeholder:text-muted-foreground"
                  style={{ height: CONTROL.sm, fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }}
                  value={ratingInput()}
                  placeholder={t("training.manualLog.ratingPlaceholder")}
                  onChange={(e) => {
                    ratingInput.set(e.value);
                    errorMsg.set("");
                  }}
                />
              </View>
            </View>

            <View style={{ flex: 1, gap: SPACE[4] }}>
              <FieldLabel label={t("training.manualLog.dateLabel")} />
              <View
                class="bg-background border border-border focus-within:border-input"
                style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], justifyContent: "center" }}
              >
                <Input
                  testID="manual-log-date-input"
                  class="bg-transparent text-foreground placeholder:text-muted-foreground"
                  style={{ height: CONTROL.sm, fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }}
                  value={dateInput()}
                  placeholder="YYYY-MM-DD"
                  onChange={(e) => dateInput.set(e.value)}
                />
              </View>
            </View>
          </View>

          {/* Row 2: Tags + Source/URL */}
          <View style={{ flexDirection: "row", gap: SPACE[8] }}>
            <View style={{ flex: 1, gap: SPACE[4] }}>
              <FieldLabel label={t("training.manualLog.tagsLabel")} />
              <View
                class="bg-background border border-border focus-within:border-input"
                style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], justifyContent: "center" }}
              >
                <Input
                  testID="manual-log-tags-input"
                  class="bg-transparent text-foreground placeholder:text-muted-foreground"
                  style={{ height: CONTROL.sm, fontSize: FONT_SIZE.caption }}
                  value={tagsInput()}
                  placeholder={t("training.manualLog.tagsPlaceholder")}
                  autoCapitalize="none"
                  autoCorrect={false}
                  onChange={(e) => tagsInput.set(e.value)}
                />
              </View>
            </View>

            <View style={{ flex: 1, gap: SPACE[4] }}>
              <FieldLabel label={t("training.manualLog.urlLabel")} />
              <View
                class="bg-background border border-border focus-within:border-input"
                style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], justifyContent: "center" }}
              >
                <Input
                  testID="manual-log-url-input"
                  class="bg-transparent text-foreground placeholder:text-muted-foreground"
                  style={{ height: CONTROL.sm, fontSize: FONT_SIZE.caption }}
                  value={urlInput()}
                  placeholder={t("training.manualLog.urlPlaceholder")}
                  autoCapitalize="none"
                  autoCorrect={false}
                  onChange={(e) => urlInput.set(e.value)}
                />
              </View>
            </View>
          </View>

          {/* Row 3: Note */}
          <View style={{ gap: SPACE[4] }}>
            <FieldLabel label={t("training.manualLog.noteLabel")} />
            <View
              class="bg-background border border-border focus-within:border-input"
              style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], justifyContent: "center" }}
            >
              <Input
                testID="manual-log-note-input"
                class="bg-transparent text-foreground placeholder:text-muted-foreground"
                style={{ height: CONTROL.sm, fontSize: FONT_SIZE.caption }}
                value={noteInput()}
                placeholder={t("training.manualLog.notePlaceholder")}
                onChange={(e) => noteInput.set(e.value)}
              />
            </View>
          </View>
            </View>
          </If>
        </View>

        {/* Fixed error slot */}
        <If when={errorMsg().length > 0}>
          <Text testID="manual-log-error" style={{ fontSize: FONT_SIZE.caption }} class="text-destructive">
            {errorMsg()}
          </Text>
        </If>

        {/* Footer actions (lg 32px buttons, Bug #4 / design-system §5) */}
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: SPACE[8], paddingTop: SPACE[4] }}>
          <Btn
            testID="manual-log-cancel"
            label={t("common.cancel")}
            variant="ghost"
            size="lg"
            disabled={saving()}
            onPress={props.onClose}
          />
          <Btn
            testID="manual-log-save"
            label={t("training.manualLog.save")}
            variant="primary"
            size="lg"
            disabled={saving()}
            onPress={submit}
          />
        </View>
      </View>
    </Modal>
  );
}
