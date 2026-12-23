// Creation modals for Algorithm Snippets (supporting pre-filled code from Library/Editorial)
// and Living TRD Handbooks.

import { effect, signal, Text, View } from "nsh";
import { Input, Switch } from "nsh/base";
import { Icon } from "../Icon";
import { t } from "../i18n";
import { Btn, IconBtn, tip } from "../kit";
import { Modal } from "../Modal";
import {
  bumpSnippetsRevision,
  newSnippetSeed,
  newTrdModalOpen,
  openSnippetStudio,
  openTrdStudio,
  preview,
  selectedSnippetSlug,
  selectedTrdId,
} from "../store";
import { MONO } from "../theme";
import { encodeStringPatch, suggestSnippetSlug } from "./snippetLogic";

import { CONTROL, FONT_SIZE, FONT_WEIGHT, LINE_HEIGHT, RADIUS, SPACE } from "../tokens";
export function NewSnippetModal() {
  const slug = signal("");
  const slugTouched = signal(false);
  const showAdvanced = signal(false);
  const title = signal("");
  const formulaOnly = signal(false);
  const sourceProblem = signal("");
  const seedCode = signal<string | undefined>(undefined);
  const error = signal<string | undefined>(undefined);

  function autoSlug(rawTitle: string): string {
    const trimmed = rawTitle.trim();
    if (!trimmed) return "";
    try {
      const coreSuggest = (preview as unknown as { suggestSlug?: (t: string, k: string) => string }).suggestSlug;
      if (typeof coreSuggest === "function") {
        const res = coreSuggest.call(preview, trimmed, "snippet");
        if (res) return res;
      }
    } catch {
      // Headless fallback
    }
    return suggestSnippetSlug(trimmed);
  }

  effect(() => {
    const seed = newSnippetSeed();
    if (!seed) return;
    // Per review 2.6: when promoting from a problem/editorial, avoid pre-filling raw Chinese
    // problem title that produces a generic `snippet` slug; let user name the algorithm cleanly.
    const fromPromote = Boolean(seed.code);
    title.set(fromPromote ? "" : (seed.title ?? ""));
    slug.set(!fromPromote && seed.title ? autoSlug(seed.title) : "");
    slugTouched.set(false);
    showAdvanced.set(false);
    formulaOnly.set(false);
    sourceProblem.set(seed.sourceProblem ?? "");
    seedCode.set(seed.code);
    error.set(undefined);
  });

  function close() {
    newSnippetSeed.set(undefined);
  }

  function submit() {
    const cleanTitle = title().trim();
    if (!cleanTitle) {
      error.set(t("snippets.newModal.slugHint"));
      return;
    }
    const cleanSlug = slug().trim() || autoSlug(cleanTitle);
    const meta = {
      title: cleanTitle,
      tags: [],
      time_complexity: null,
      space_complexity: null,
      source_problem: sourceProblem().trim() || null,
      verify: [],
    };
    const code = formulaOnly()
      ? null
      : (seedCode() ?? "#pragma once\n#include <bits/stdc++.h>\nusing namespace std;\n");
    const notes = formulaOnly() ? "" : "";
    const res = preview.createSnippet(cleanSlug, JSON.stringify(meta), code, notes);
    if (!res.ok) {
      error.set(res.error ?? t("snippets.error.createFailed"));
      return;
    }
    bumpSnippetsRevision();
    selectedSnippetSlug.set(cleanSlug);
    close();
    openSnippetStudio(cleanSlug);
  }

  const importedLines = () => (seedCode() ? seedCode()!.split("\n").length : 0);
  const importedPreview = () => (seedCode() ? seedCode()!.split("\n").slice(0, 6).join("\n") : "");

  return (
    <Modal open={newSnippetSeed() !== undefined} onClose={close} width={460} testID="new-snippet-modal">
      <View style={{ padding: SPACE[16], gap: SPACE[12] }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
          <View
            style={{ width: 32, height: CONTROL.lg, borderRadius: RADIUS.md, alignItems: "center", justifyContent: "center", flexShrink: 0 }}
            class="bg-muted"
          >
            <Icon name="code" size="md" tone="foreground" />
          </View>
          <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("snippets.newModal.title")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
              {t("snippets.newModal.desc")}
            </Text>
          </View>
          <IconBtn icon="x" size="sm" tone="muted-foreground" tooltip={tip(t("common.close"), "escape")} onPress={close} />
        </View>

        <View style={{ gap: SPACE[12] }}>
          <View style={{ gap: SPACE[4] }}>
            <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
              {t("snippets.newModal.name")}
            </Text>
            <Input
              value={title()}
              autoFocus
              onChange={(e) => {
                title.set(e.value);
                if (!slugTouched()) slug.set(autoSlug(e.value));
              }}
              onSubmit={submit}
              class="bg-card border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
              style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.body }}
            />
          </View>

          {/* S9: Auto-generated slug folded under 「高级」 */}
          <View style={{ gap: SPACE[6] }}>
            <View
              testID="new-snippet-advanced-toggle"
              onPress={() => showAdvanced.set(!showAdvanced())}
              style={{ flexDirection: "row", alignItems: "center", gap: SPACE[4], alignSelf: "flex-start" }}
            >
              <Icon name={showAdvanced() ? "chevronDown" : "chevronRight"} size="sm" tone="muted-foreground" />
              <Text style={{ fontSize: FONT_SIZE.caption, numberOfLines: 1 }} class="text-muted-foreground">
                {t("common.advanced")}
              </Text>
              <If when={!showAdvanced() && Boolean(slug())}>
                <Text style={{ fontSize: FONT_SIZE.caption, fontFamily: MONO, numberOfLines: 1 }} class="text-muted-foreground">
                  {slug()}
                </Text>
              </If>
            </View>
            <If when={showAdvanced() || Boolean(error())}>
              <View style={{ gap: SPACE[4] }}>
                <Text style={{ fontSize: FONT_SIZE.caption }} class="text-secondary-foreground">
                  {t("snippets.newModal.slug")}
                </Text>
                <Input
                  value={slug()}
                  onChange={(e) => {
                    slugTouched.set(true);
                    slug.set(e.value);
                    error.set(undefined);
                  }}
                  onSubmit={submit}
                  class="bg-card border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
                  style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.body }}
                />
                <Text
                  style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
                  class={error() ? "text-destructive" : "text-muted-foreground"}
                >
                  {error() ?? t("snippets.newModal.slugHint")}
                </Text>
              </View>
            </If>
          </View>

          <If when={Boolean(seedCode())}>
            <View style={{ gap: SPACE[4] }}>
              <Text style={{ fontSize: FONT_SIZE.caption, fontVariant: ["tabular-nums"] }} class="text-secondary-foreground">
                {t("snippets.newModal.importedPreview", { lines: importedLines() })}
              </Text>
              <View
                style={{ padding: SPACE[8], borderRadius: RADIUS.sm, borderWidth: 1, maxHeight: 112, overflow: "hidden" }}
                class="border-border bg-muted/60"
              >
                <Text style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption, fontFamily: MONO }} class="text-secondary-foreground">
                  {importedPreview()}
                </Text>
              </View>
            </View>
          </If>

          <If when={!seedCode()}>
            <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "space-between", paddingTop: SPACE[2] }}>
              <Text style={{ fontSize: FONT_SIZE.body }} class="text-foreground">
                {t("snippets.newModal.formulaOnly")}
              </Text>
              <Switch
                checked={formulaOnly()}
                onChange={(e) => formulaOnly.set(e.checked)}
                trackClass="w-8 h-[18px] rounded-full bg-input checked:bg-primary transition-colors duration-[120ms]"
                thumbClass="size-[14px] m-[2px] rounded-full bg-primary-foreground shadow-sm checked:translate-x-[14px] transition-transform duration-[120ms]"
              />
            </View>
          </If>
        </View>

        <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8], paddingTop: SPACE[4] }}>
          <Btn variant="outline" label={t("common.cancel")} onPress={close} />
          <Btn variant="primary" label={t("snippets.newModal.create")} disabled={!title().trim()} onPress={submit} />
        </View>
      </View>
    </Modal>
  );
}

export function NewTrdModal() {
  const id = signal("");
  const idTouched = signal(false);
  const name = signal("");
  const author = signal("");
  const error = signal<string | undefined>(undefined);

  effect(() => {
    if (!newTrdModalOpen()) return;
    id.set("");
    idTouched.set(false);
    name.set("");
    author.set("");
    error.set(undefined);
  });

  function close() {
    newTrdModalOpen.set(false);
  }

  function submit() {
    const cleanId = id().trim();
    const cleanName = name().trim();
    if (!cleanId || !cleanName) {
      error.set(t("snippets.newModal.slugHint"));
      return;
    }
    const patch = {
      name: cleanName,
      author: encodeStringPatch(author()),
      template: encodeStringPatch("trd-compact"),
    };
    const res = preview.composeTrd(cleanId, JSON.stringify([]), JSON.stringify(patch));
    if (!res.ok) {
      error.set(res.error ?? t("snippets.error.createFailed"));
      return;
    }
    bumpSnippetsRevision();
    selectedTrdId.set(cleanId);
    close();
    openTrdStudio(cleanId);
  }

  return (
    <Modal open={newTrdModalOpen()} onClose={close} width={440} testID="new-trd-modal">
      <View style={{ padding: SPACE[16], gap: SPACE[12] }}>
        <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[8] }}>
          <View
            style={{ width: 32, height: CONTROL.lg, borderRadius: RADIUS.md, alignItems: "center", justifyContent: "center", flexShrink: 0 }}
            class="bg-muted"
          >
            <Icon name="bookOpen" size="md" tone="foreground" />
          </View>
          <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
            <Text style={{ fontSize: FONT_SIZE.strong, fontWeight: FONT_WEIGHT.semibold }} class="text-foreground">
              {t("snippets.trd.newTitle")}
            </Text>
            <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
              {t("snippets.trd.newDesc")}
            </Text>
          </View>
          <IconBtn icon="x" size="sm" tone="muted-foreground" tooltip={tip(t("common.close"), "escape")} onPress={close} />
        </View>

        <View style={{ gap: SPACE[12] }}>
          <View style={{ gap: SPACE[4] }}>
            <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
              {t("snippets.trd.nameLabel")}
            </Text>
            <Input
              value={name()}
              autoFocus
              onChange={(e) => {
                name.set(e.value);
                if (!idTouched()) id.set(suggestSnippetSlug(e.value));
              }}
              onSubmit={submit}
              class="bg-card border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
              style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.body }}
            />
          </View>
          <View style={{ gap: SPACE[4] }}>
            <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
              {t("snippets.trd.idLabel")}
            </Text>
            <Input
              value={id()}
              onChange={(e) => {
                idTouched.set(true);
                id.set(e.value);
                error.set(undefined);
              }}
              onSubmit={submit}
              class="bg-card border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
              style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.body }}
            />
            <Text
              style={{ fontSize: FONT_SIZE.caption, lineHeight: LINE_HEIGHT.caption }}
              class={error() ? "text-destructive" : "text-muted-foreground"}
            >
              {error() ?? t("snippets.newModal.slugHint")}
            </Text>
          </View>
          <View style={{ gap: SPACE[4] }}>
            <Text style={{ fontSize: FONT_SIZE.body }} class="text-secondary-foreground">
              {t("snippets.trd.authorLabel")}
            </Text>
            <Input
              value={author()}
              onChange={(e) => author.set(e.value)}
              onSubmit={submit}
              class="bg-card border border-border text-foreground focus:ring-1 focus:ring-inset focus:ring-ring"
              style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], fontSize: FONT_SIZE.body }}
            />
          </View>
        </View>

        <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8], paddingTop: SPACE[4] }}>
          <Btn variant="outline" label={t("common.cancel")} onPress={close} />
          <Btn variant="primary" label={t("snippets.newModal.create")} disabled={!name().trim()} onPress={submit} />
        </View>
      </View>
    </Modal>
  );
}
