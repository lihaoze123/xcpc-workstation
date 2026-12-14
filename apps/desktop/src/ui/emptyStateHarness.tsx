// Headless harness for `emptyState.test.tsx` (Phase 9D G-2): the same inset panel twice side by
// side, one with a 52pt toolbar above its empty state and one without, a one-line and a
// two-button variant, so the test can compare where the icons land.

import "./theme";
import { mount, View, type JSX } from "nsh";
import { Btn } from "./kit";
import { EmptyState, Toolbar } from "./layout";

function Panel(props: { children: JSX.Element }) {
  return <View style={{ width: 320, height: 600, flexDirection: "column" }}>{props.children}</View>;
}

function App() {
  return (
    <View style={{ flexDirection: "row" }}>
      <Panel>
        <EmptyState placement="panel" testID="bare" icon="trophy" title="还没有比赛" hint="新建一场比赛" />
      </Panel>
      <Panel>
        <Toolbar />
        <EmptyState
          testID="tooled"
          placement="tab"
          icon="rss"
          title="还没有订阅"
          hint="订阅选手博客或社区动态"
          action={<Btn variant="primary" icon="plus" label="添加订阅" />}
          secondary={<Btn variant="outline" icon="download" label="获取订阅源" />}
        />
      </Panel>
      <Panel>
        <View style={{ flexDirection: "row", flex: 1 }}>
          <EmptyState placement="panel" testID="row" icon="trophy" title="还没有比赛" />
        </View>
      </Panel>
    </View>
  );
}

mount(App);
