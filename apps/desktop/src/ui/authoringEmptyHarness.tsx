import "./theme";
import { mount } from "nsh";
import { AuthoringView } from "./AuthoringView";
import { authoringTab, info } from "./store";

// Exercise the real SpaceTabs, lazy panes and split buttons without opening a workspace.
info.set({ ...info(), root: "/tmp/ws", problems: [], contests: [], readOnly: false });
authoringTab.set("problems");

function App() {
  return <AuthoringView active />;
}

mount(App);
