// Headless test harness for ToastHost: exercises showErrorToast, multi-line wrapping,
// primary recovery action alongside Copy Details, clipboard copy feedback, and quiet dismiss.

import "./theme";
import { Clipboard, mount, signal, Text, View } from "nsh";
import { t } from "./i18n";
import { setReducedMotionForTest, SPACE } from "./tokens";
import { dismissToast, showErrorToast, ToastHost } from "./Toast";

setReducedMotionForTest(true);

function App() {
  const actionRan = signal(0);
  const lastCopied = signal("");

  const readClipboard = () => {
    void Clipboard.readText().then((txt) => {
      lastCopied.set(txt ?? "");
    });
  };

  return (
    <View style={{ width: 640, height: 320, padding: SPACE[16], gap: SPACE[8] }} class="bg-background">
      <View
        testID="trigger-known-code"
        onPress={() =>
          showErrorToast({
            ok: false,
            code: "contest_frozen",
            error: "contest is frozen and cannot be modified",
          })
        }
      >
        <Text>known</Text>
      </View>
      <View
        testID="trigger-raw-with-action"
        onPress={() =>
          showErrorToast(
            {
              ok: false,
              code: "no_compiler",
              error: "没有找到可用的 C++ 编译器，请在设置中配置编译器路径后再试。",
            },
            {
              action: {
                label: t("snippets.verify.goSettings"),
                run: () => actionRan.set(actionRan() + 1),
              },
            },
          )
        }
      >
        <Text>raw-with-action</Text>
      </View>
      <View
        testID="trigger-unknown-english"
        onPress={() =>
          showErrorToast(
            { ok: false, error: "HTTP_ERROR: unexpected status 503" },
            { fallbackKey: "tools.exportFailed", plugin: true },
          )
        }
      >
        <Text>unknown-english</Text>
      </View>
      <View testID="trigger-dismiss" onPress={() => dismissToast()}>
        <Text>dismiss</Text>
      </View>
      <View testID="read-clipboard" onPress={readClipboard}>
        <Text>read-clip</Text>
      </View>
      <Text testID="action-count">{`action:${actionRan()}`}</Text>
      <Text testID="clipboard-value">{`clip:${lastCopied()}`}</Text>
      <ToastHost />
    </View>
  );
}

mount(App);
