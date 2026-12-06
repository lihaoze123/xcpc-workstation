// Lightweight selector modal for importing unsolved problems from a recent official OJ contest
// into 「做题 → 补题」 as an independent official contest upsolve group (Phase 10.5 §2.2).

import { effect, Scroll, signal, Text, View } from "nsh";
import { t } from "../i18n";
import { Btn, Chip, FOCUS_RING, TruncText } from "../kit";
import { DialogHeader, Modal } from "../Modal";
import { preview } from "../store";
import { showToast } from "../Toast";
import { colorTransition, CONTROL, FONT_WEIGHT, RADIUS, SPACE, TYPE } from "../tokens";
import { isEn } from "./locale";
import {
  platformDisplayName,
  type ImportContestUpsolveResult,
  type RecentOfficialContest,
} from "./types";

export interface ImportContestUpsolveModalProps {
  open: boolean;
  onClose: () => void;
  onImported: (result: ImportContestUpsolveResult) => void;
  /** Test seam for listing recent official contests. */
  fetchRecentContests?: () => RecentOfficialContest[];
  /** Test seam for importing one contest's unsolved problems. */
  importContest?: (
    platform: string,
    contestId: string,
    contestName: string,
  ) => { ok: boolean; reportJson?: string | null; error?: string | null };
}

export function ImportContestUpsolveModal(props: ImportContestUpsolveModalProps) {
  const contests = signal<RecentOfficialContest[]>([]);
  const importingKey = signal<string | null>(null);
  const errorMsg = signal("");

  effect(() => {
    if (!props.open) return;
    errorMsg.set("");
    importingKey.set(null);
    try {
      if (props.fetchRecentContests) {
        contests.set(props.fetchRecentContests());
        return;
      }
      const res = preview.trainingRecentOfficialContests(20);
      if (res.ok && res.reportJson) {
        contests.set(JSON.parse(res.reportJson) as RecentOfficialContest[]);
      } else {
        contests.set([]);
        if (res.error) errorMsg.set(res.error);
      }
    } catch {
      contests.set([]);
    }
  });

  const handleSelect = (c: RecentOfficialContest) => {
    if (importingKey()) return;
    const key = `${c.platform}:${c.contest_id}`;
    importingKey.set(key);
    errorMsg.set("");
    try {
      const res = props.importContest
        ? props.importContest(c.platform, c.contest_id, c.contest_name)
        : preview.trainingImportContestUpsolve(c.platform, c.contest_id, c.contest_name);
      if (!res.ok) {
        errorMsg.set(res.error || t("training.practice.importContestFailed"));
        return;
      }
      const parsed: ImportContestUpsolveResult = res.reportJson
        ? (JSON.parse(res.reportJson) as ImportContestUpsolveResult)
        : {
            key: `contest:${c.platform}:${c.contest_id}`,
            platform: c.platform,
            contest_id: c.contest_id,
            contest_name: c.contest_name,
            imported: c.unsolved_count,
            skipped: 0,
          };
      showToast({
        tone: parsed.imported > 0 ? "success" : "info",
        text:
          parsed.imported > 0
            ? t("training.practice.importContestDone", { name: parsed.contest_name, count: parsed.imported })
            : t("training.practice.importContestAllSkipped", { name: parsed.contest_name }),
      });
      props.onClose();
      props.onImported(parsed);
    } catch (err) {
      errorMsg.set(err instanceof Error ? err.message : t("training.practice.importContestFailed"));
    } finally {
      importingKey.set(null);
    }
  };

  return (
    <Modal open={props.open} onClose={props.onClose} width={540} testID="import-contest-upsolve-modal">
      <View style={{ padding: SPACE[20], gap: SPACE[16] }}>
        <DialogHeader
          icon="listPlus"
          title={t("training.practice.importContestTitle")}
          description={t("training.practice.importContestDesc")}
        />

        <If
          when={contests().length > 0}
          else={
            <View
              testID="import-contest-empty"
              style={{ paddingVertical: SPACE[24], alignItems: "center", justifyContent: "center" }}
            >
              <Text style={TYPE.body} class="text-muted-foreground">
                {t("training.practice.importContestEmpty")}
              </Text>
            </View>
          }
        >
          <Scroll style={{ maxHeight: 340 }} contentStyle={{ gap: SPACE[4] }}>
            <Each of={contests()} key={(c) => `${c.platform}:${c.contest_id}`}>
              {(contest) => {
                const key = () => `${contest().platform}:${contest().contest_id}`;
                const busy = () => importingKey() === key();
                return (
                  <View
                    testID={`import-contest-row-${contest().platform}-${contest().contest_id}`}
                    onPress={busy() ? undefined : () => handleSelect(contest())}
                    class={`border border-border/70 hover:bg-muted active:bg-accent ${FOCUS_RING}`}
                    style={{
                      minHeight: CONTROL.lg + SPACE[12],
                      paddingLeft: SPACE[12],
                      paddingRight: SPACE[12],
                      paddingTop: SPACE[8],
                      paddingBottom: SPACE[8],
                      borderRadius: RADIUS.sm,
                      flexDirection: "row",
                      alignItems: "center",
                      gap: SPACE[12],
                      cursor: busy() ? undefined : "pointer",
                      ...colorTransition(),
                    }}
                  >
                    <Chip label={platformDisplayName(contest().platform, isEn())} />
                    <View style={{ flex: 1, minWidth: 0, gap: SPACE[2] }}>
                      <TruncText
                        style={{ ...TYPE.body, fontWeight: FONT_WEIGHT.semibold, numberOfLines: 1, textOverflow: "ellipsis" }}
                        class="text-foreground"
                      >
                        {contest().contest_name}
                      </TruncText>
                      <View style={{ flexDirection: "row", alignItems: "center", gap: SPACE[12] }}>
                        <Text
                          style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
                          class="text-muted-foreground"
                        >
                          {contest().date}
                        </Text>
                        <Text
                          style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
                          class="text-chart-2"
                        >
                          {t("training.practice.importContestSolved", { count: contest().solved_count })}
                        </Text>
                        <Text
                          style={{ ...TYPE.caption, fontVariant: ["tabular-nums"], numberOfLines: 1 }}
                          class="text-secondary-foreground"
                        >
                          {t("training.practice.importContestUnsolved", { count: contest().unsolved_count })}
                        </Text>
                      </View>
                    </View>
                  </View>
                );
              }}
            </Each>
          </Scroll>
        </If>

        <If when={errorMsg().length > 0}>
          <Text testID="import-contest-error" style={TYPE.caption} class="text-destructive">
            {errorMsg()}
          </Text>
        </If>

        <View style={{ flexDirection: "row", justifyContent: "flex-end", gap: SPACE[8] }}>
          <Btn testID="import-contest-cancel" variant="ghost" size="lg" label={t("common.cancel")} onPress={props.onClose} />
        </View>
      </View>
    </Modal>
  );
}
