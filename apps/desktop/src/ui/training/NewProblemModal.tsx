// 「添加题目」 (训练 → 做题 → 题目, Phase 11C 第五轮批 2): one input, a problem link or a title.
// Enter makes the practice folder (2s / 256MB, samples added in the practice window), records it
// as 待做 and opens the practice window on it.

import { effect, signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { t } from "../i18n";
import { Btn, IconBtn, tip } from "../kit";
import { DialogHeader, Modal } from "../Modal";
import { preview } from "../store";
import { CONTROL, FONT_SIZE, RADIUS, SPACE } from "../tokens";
import { parseRes } from "../practice/benchStore";

export interface NewProblemResult {
  dir: string;
  log_key: string;
}

type JsonRes = { ok: boolean; reportJson?: string | null; error?: string | null; code?: string | null };

export function NewProblemModal(props: {
  open: boolean;
  onClose: () => void;
  onCreated: (made: NewProblemResult) => void;
  /** Test seam for `practiceNew`. */
  create?: (input: string) => JsonRes;
}) {
  const value = signal("");
  const error = signal("");
  effect(() => {
    if (props.open) {
      value.set("");
      error.set("");
    }
  });
  const submit = () => {
    const input = value().trim();
    if (!input) return;
    const res = parseRes<NewProblemResult>((props.create ?? ((v: string) => preview.practiceNew(v)))(input));
    if (!res.ok) {
      error.set(res.error);
      return;
    }
    props.onClose();
    props.onCreated(res.data);
  };
  return (
    <Modal open={props.open} onClose={props.onClose} width={480} testID="practice-new-modal">
      <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
        <View style={{ flexDirection: "row", alignItems: "flex-start", gap: SPACE[8] }}>
          <View style={{ flex: 1, minWidth: 0 }}>
            <DialogHeader icon="plus" title={t("training.practice.addSingleProblem")} description={t("training.practice.newDesc")} />
          </View>
          <IconBtn testID="practice-new-close" icon="x" size="sm" tone="muted-foreground" tooltip={tip(t("common.close"), "escape")} onPress={props.onClose} />
        </View>
        <View style={{ gap: SPACE[6] }}>
          <View
            class="bg-card border border-border focus-within:border-ring"
            style={{ height: CONTROL.lg, borderRadius: RADIUS.sm, paddingLeft: SPACE[12], paddingRight: SPACE[12], justifyContent: "center" }}
          >
            <Input
              testID="practice-new-input"
              class="bg-transparent text-foreground placeholder:text-muted-foreground"
              style={{ height: CONTROL.sm, fontSize: FONT_SIZE.caption }}
              value={value()}
              placeholder={t("training.practice.newPlaceholder")}
              autoFocus
              autoCapitalize="none"
              autoCorrect={false}
              onChange={(e) => {
                value.set(e.value);
                error.set("");
              }}
              onSubmit={submit}
            />
          </View>
          <If when={error()}>
            <Text testID="practice-new-error" style={{ fontSize: FONT_SIZE.caption }} class="text-destructive">
              {error()}
            </Text>
          </If>
        </View>
        <View style={{ flexDirection: "row", alignItems: "center", justifyContent: "flex-end", gap: SPACE[8], paddingTop: SPACE[4] }}>
          <Btn testID="practice-new-cancel" variant="ghost" size="lg" label={t("common.cancel")} onPress={props.onClose} />
          <Btn testID="practice-new-save" variant="primary" size="lg" label={t("training.practice.newSave")} disabled={!value().trim()} onPress={submit} />
        </View>
      </View>
    </Modal>
  );
}
