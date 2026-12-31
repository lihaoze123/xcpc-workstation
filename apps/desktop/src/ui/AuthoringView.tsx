// The authoring space (Phase 10 §1.3): 题库 | 比赛 as underline tabs in the 52pt `SpaceTabs`,
// each sub-view keeping its own list toolbar (as 算法库 does). Both stay mounted so switching
// tabs keeps filters, selection and scroll; the hidden one does no work (`active` is false).

import { effect, signal, View, type JSX } from "nsh";
import { ContestsView } from "./ContestsView";
import { t } from "./i18n";
import { SpaceTabs } from "./layout";
import { LibraryView } from "./LibraryView";
import { authoringTab, setAuthoringTab, type AuthoringTab } from "./store/navigation";

// Stacked and hidden, not `display: none` (which tears down native views and their scroll offsets).
// Lazily mounts on first visit so entering 出题 does not mount both LibraryView and ContestsView at once.
function Pane(props: { visible: boolean; children: JSX.Element }) {
  const mounted = signal(props.visible);
  effect(() => {
    if (props.visible && !mounted()) mounted.set(true);
  });
  return (
    <View
      style={{
        position: "absolute",
        top: 0,
        right: 0,
        bottom: 0,
        left: 0,
        flexDirection: "column",
        visibility: props.visible ? "visible" : "hidden",
        pointerEvents: props.visible ? "auto" : "none",
      }}
    >
      <If when={mounted()}>{props.children}</If>
    </View>
  );
}

export function AuthoringView(props: { active: boolean }) {
  const items = () => [
    { value: "problems" as AuthoringTab, label: t("authoring.tab.problems"), testID: "authoring-tab-problems" },
    { value: "contests" as AuthoringTab, label: t("authoring.tab.contests"), testID: "authoring-tab-contests" },
  ];
  return (
    <View testID="authoring-view" style={{ flex: 1, minHeight: 0, flexDirection: "column" }} class="bg-card">
      <SpaceTabs testID="authoring-tabs" items={items()} value={authoringTab()} onChange={setAuthoringTab} />
      <View style={{ flex: 1, minHeight: 0, flexDirection: "column", position: "relative" }}>
        <Pane visible={authoringTab() === "problems"}>
          <LibraryView active={props.active && authoringTab() === "problems"} />
        </Pane>
        <Pane visible={authoringTab() === "contests"}>
          <ContestsView active={props.active && authoringTab() === "contests"} />
        </Pane>
      </View>
    </View>
  );
}
