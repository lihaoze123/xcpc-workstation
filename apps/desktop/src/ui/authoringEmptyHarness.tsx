import "./theme";
import { mount } from "nsh";
import { AuthoringView } from "./AuthoringView";
import { authoringTab } from "./store/navigation";
import { info } from "./store/workspace";

// Exercise the real SpaceTabs, lazy panes and split buttons without opening a workspace.
info.set({ ...info(), root: "/tmp/ws", problems: [], contests: [], readOnly: false });
authoringTab.set("problems");

function App() {
  return <AuthoringView active />;
}

mount(App);
