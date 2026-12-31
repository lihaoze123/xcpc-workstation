// Progression failure surfaces (8D §7):
// - ProgressionErrorState: replaces the spinner when Core cannot compute progression
//   (plain sentence, `file line N` + Core's reason in small mono, Reveal / Retry).
// - ProgressionWarningBar: a dismissible one-line notice when an optional file was ignored.

import { Text, View } from "nsh";
import { t } from "../i18n";
import { Btn, IconBtn, tip } from "../kit";
import { preview } from "../store/bridge";
import { showErrorToast } from "../Toast";
import { MONO } from "../theme";
import { SPACE, TYPE } from "../tokens";
import type { ProgressionLoadError } from "./progressionBridge";
import type { ConfigFileIssue } from "./progressionLogic";

function issueLocation(issue: ConfigFileIssue): string {
  return issue.line != null
    ? t("training.progression.configLocation", { file: issue.file, line: issue.line })
    : issue.file;
}

async function revealIssueFile(issue: ConfigFileIssue): Promise<void> {
  try {
    const res = await preview.revealInFolder(issue.file);
    if (!res.ok && res.error) showErrorToast(res);
  } catch {
    // Headless tests have no file manager.
  }
}

export function ProgressionErrorState(props: { error: ProgressionLoadError; onRetry: () => void }) {
  const issue = () => props.error.issue;
  return (
    <View
      testID="progression-error-state"
      style={{ flex: 1, alignItems: "center", justifyContent: "center", padding: SPACE[24], paddingBottom: SPACE[32] }}
    >
      <View style={{ alignItems: "center", gap: SPACE[8], maxWidth: 440 }}>
        <Text style={{ ...TYPE.strong, textAlign: "center" }} class="text-foreground">
          {issue() ? t("training.progression.loadErrorTitle") : t("training.progression.loadErrorGeneric")}
        </Text>
        <If when={issue()}>
          {(iss) => (
            <View style={{ alignItems: "center", gap: SPACE[4] }}>
              <Text
                testID="progression-error-location"
                style={{ ...TYPE.caption, fontFamily: MONO, textAlign: "center" }}
                class="text-secondary-foreground"
              >
                {issueLocation(iss())}
              </Text>
              <Text
                style={{ ...TYPE.caption, fontFamily: MONO, textAlign: "center" }}
                class="text-muted-foreground"
              >
                {iss().message}
              </Text>
            </View>
          )}
        </If>
      </View>
      <View style={{ flexDirection: "row", gap: SPACE[8], marginTop: SPACE[24] }}>
        <If when={issue()}>
          {(iss) => (
            <Btn
              testID="progression-error-reveal"
              label={t("common.revealInFolder")}
              variant="outline"
              onPress={() => void revealIssueFile(iss())}
            />
          )}
        </If>
        <Btn testID="progression-error-retry" label={t("training.progression.retry")} variant="primary" onPress={props.onRetry} />
      </View>
    </View>
  );
}

export function ProgressionWarningBar(props: { issue: ConfigFileIssue; onDismiss: () => void }) {
  return (
    <View
      testID="progression-warning-bar"
      class="bg-muted"
      style={{
        flexShrink: 0,
        minHeight: 36,
        paddingLeft: SPACE[16],
        paddingRight: SPACE[8],
        flexDirection: "row",
        alignItems: "center",
        gap: SPACE[12],
      }}
    >
      <Text style={[TYPE.caption, { flex: 1, minWidth: 0 }]} class="text-secondary-foreground">
        {t("training.progression.warningIgnored", { file: issueLocation(props.issue) })}
      </Text>
      <Btn
        label={t("common.revealInFolder")}
        size="sm"
        variant="ghost"
        onPress={() => void revealIssueFile(props.issue)}
      />
      <IconBtn icon="x" size="sm" tooltip={tip(t("common.close"))} onPress={props.onDismiss} />
    </View>
  );
}
