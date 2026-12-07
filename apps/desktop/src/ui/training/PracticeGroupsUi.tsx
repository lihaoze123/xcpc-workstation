// 训练 → 做题 → 题目 的分组与多选部件 (Phase 11C 第五轮批 3)：分组名输入框（新建 / 重命名），
// 以及选中题目后底部居中的浮动批量栏（形状同「题库」）。

import { effect, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { t } from "../i18n";
import { Btn, IconBtn, tip } from "../kit";
import { AppMenu, type MenuEntry } from "../Menu";
import { difficultyMenuEntries, parseDifficultyMenuId } from "../difficultyMenu";
import type { DifficultyLevel } from "../logic";
import { DialogHeader, Modal } from "../Modal";
import { modalShadow } from "../theme";
import { CONTROL, FONT_SIZE, FONT_WEIGHT, overlayTransform, overlayTransition, RADIUS, SPACE } from "../tokens";
import type { PracticeStatus } from "./types";

/** New group / rename group: one name field. `onSubmit` returns an error message or nothing. */
export function GroupNameModal(props: {
  /** `undefined`: closed; `""`: a new group; otherwise the group being renamed. */
  target: string | undefined;
  onClose: () => void;
  onSubmit: (name: string) => string | undefined;
}) {
  const value = signal("");
  const error = signal("");
  effect(() => {
    const target = props.target;
    if (target !== undefined) {
      value.set(target);
      error.set("");
    }
  });
  const renaming = () => Boolean(props.target);
  const submit = () => {
    const name = value().trim();
    if (!name) return;
    const err = props.onSubmit(name);
    if (err) error.set(err);
    else props.onClose();
  };
  return (
    <Modal open={props.target !== undefined} onClose={props.onClose} width={420} testID="practice-group-modal">
      <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
        <DialogHeader icon={renaming() ? "pencil" : "folderPlus"} title={renaming() ? t("dialogs.renameGroup.title") : t("dialogs.newGroup.title")} />
        <View style={{ gap: SPACE[6] }}>
          <View
            class="bg-background border border-border focus-within:border-input"
            style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], justifyContent: "center" }}
          >
            <Input
              testID="practice-group-name"
              class="bg-transparent text-foreground placeholder:text-muted-foreground"
              style={{ height: CONTROL.sm, fontSize: FONT_SIZE.caption }}
              value={value()}
              placeholder={t("training.practice.groupPlaceholder")}
              autoFocus
              onChange={(e) => {
                value.set(e.value);
                error.set("");
              }}
              onSubmit={submit}
            />
          </View>
          <If when={error()}>
            <Text testID="practice-group-error" style={{ fontSize: FONT_SIZE.caption }} class="text-destructive">
              {error()}
            </Text>
          </If>
        </View>
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: SPACE[8], paddingTop: SPACE[4] }}>
          <Btn testID="practice-group-cancel" variant="ghost" size="lg" label={t("common.cancel")} onPress={props.onClose} />
          <Btn
            testID="practice-group-save"
            variant="primary"
            size="lg"
            label={renaming() ? t("dialogs.renameGroup.submit") : t("common.create")}
            disabled={!value().trim()}
            onPress={submit}
          />
        </View>
      </View>
    </Modal>
  );
}

const STATUSES: readonly Exclude<PracticeStatus, "none">[] = ["todo", "attempted", "ac", "upsolved"];

/** Entries for 「移入分组」: each group, then 「新建分组…」 and 「移出分组」. */
export function moveMenuEntries(groups: readonly string[], current?: string): MenuEntry[] {
  return [
    ...groups.map((name) => ({ id: `g:${name}`, label: name, icon: "folder" as const, checked: current === name })),
    ...(groups.length > 0 ? [{ separator: true as const, id: "sep-g" }] : []),
    { id: "__new__", label: t("training.practice.newGroupAndMove"), icon: "plus" as const },
    { id: "__out__", label: t("training.practice.leaveGroup"), icon: "x" as const },
  ];
}

/** The floating bar while problems are selected. */
export function PracticeBatchBar(props: {
  count: number;
  readOnly: boolean;
  groups: readonly string[];
  onSetStatus: (status: Exclude<PracticeStatus, "none">) => void;
  /** A group name, `null` to take them out of their group, or `"__new__"` for a new one. */
  onMove: (target: string | null) => void;
  onSetDifficulty: (level: DifficultyLevel | null) => void;
  onRemove: () => void;
  onClear: () => void;
}) {
  const statusEntries = (): MenuEntry[] => STATUSES.map((s) => ({ id: s, label: t(`training.practice.status.${s}`) }));
  return (
    <View testID="practice-batch-bar" style={{ position: "absolute", left: SPACE[16], right: SPACE[16], bottom: SPACE[16], alignItems: "center", pointerEvents: "box-none" }}>
      <View
        class="bg-popover border border-border"
        style={{
          height: 44,
          borderRadius: RADIUS.lg,
          paddingLeft: SPACE[12],
          paddingRight: SPACE[8],
          flexDirection: "row",
          alignItems: "center",
          gap: SPACE[4],
          boxShadow: modalShadow(),
          transform: overlayTransform(true),
          ...overlayTransition(),
        }}
      >
        <Text testID="practice-batch-count" style={{ fontSize: FONT_SIZE.body, fontWeight: FONT_WEIGHT.semibold, fontVariant: ["tabular-nums"], paddingRight: SPACE[12], flexShrink: 0, numberOfLines: 1 }} class="text-foreground">
          {t("library.batch.selectedCount", { count: props.count })}
        </Text>
        <AppMenu
          entries={statusEntries()}
          onSelect={(id) => props.onSetStatus(id as Exclude<PracticeStatus, "none">)}
          trigger={<Btn testID="practice-batch-status" variant="ghost" icon="circle" label={t("training.practice.setStatus")} disabled={props.readOnly} />}
        />
        <AppMenu
          entries={moveMenuEntries(props.groups)}
          onSelect={(id) => props.onMove(id === "__out__" ? null : id === "__new__" ? "__new__" : id.slice(2))}
          trigger={<Btn testID="practice-batch-move" variant="ghost" icon="folder" label={t("library.batch.moveToGroup")} disabled={props.readOnly} />}
        />
        <AppMenu
          entries={difficultyMenuEntries(undefined)}
          onSelect={(id) => {
            const d = parseDifficultyMenuId(id);
            if (d !== undefined) props.onSetDifficulty(d);
          }}
          trigger={<Btn testID="practice-batch-difficulty" variant="ghost" icon="scale" label={t("difficulty.set")} disabled={props.readOnly} />}
        />
        <Btn testID="practice-batch-remove" variant="ghost" label={t("bench.removeFromPractice")} disabled={props.readOnly} onPress={props.onRemove} />
        <IconBtn testID="practice-batch-clear" icon="x" size="md" style={{ marginLeft: SPACE[4] }} tooltip={tip(t("library.batch.clearSelection"), "escape")} onPress={props.onClear} />
      </View>
    </View>
  );
}
