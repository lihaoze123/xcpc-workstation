import { describe, expect, open, test } from "nsh/test";
import { orderedSettingsNavItems } from "../SettingsView";
import {
  createProviderFromPreset,
  FALLBACK_PRESETS,
  flattenAvailableModels,
  inferVisionSupport,
  mergeFetchedModels,
  uniqueProviderId,
} from "./types";

describe("Phase 12B AI settings pure helpers", () => {
  test("inferVisionSupport recognizes multimodal families", () => {
    expect(inferVisionSupport("gpt-5")).toBe(true);
    expect(inferVisionSupport("gpt-4o-mini")).toBe(true);
    expect(inferVisionSupport("claude-sonnet-4")).toBe(true);
    expect(inferVisionSupport("gemini-2.5-pro")).toBe(true);
    expect(inferVisionSupport("qwen2.5-vl-72b")).toBe(true);
    expect(inferVisionSupport("deepseek-chat")).toBe(false);
    expect(inferVisionSupport("deepseek-reasoner")).toBe(false);
  });

  test("uniqueProviderId and createProviderFromPreset avoid collisions", () => {
    const p1 = createProviderFromPreset(FALLBACK_PRESETS[0]!, []);
    expect(p1.id).toBe("openai");
    expect(p1.protocol).toBe("responses");

    const p2 = createProviderFromPreset(FALLBACK_PRESETS[0]!, [p1]);
    expect(p2.id).toBe("openai-2");
    expect(uniqueProviderId("openai", [p1, p2])).toBe("openai-3");
  });

  test("mergeFetchedModels deduplicates and preserves existing entries", () => {
    const existing = [
      { id: "deepseek-chat", name: "My V3", vision: true, reasoning_effort: "low" as const },
    ];
    const merged = mergeFetchedModels(existing, [
      { id: "deepseek-chat", name: "deepseek-chat", vision: false },
      { id: "gpt-5", name: "gpt-5", vision: true },
    ]);
    expect(merged.length).toBe(2);
    expect(merged[0]!.name).toBe("My V3");
    expect(merged[0]!.vision).toBe(true);
    expect(merged[1]!.id).toBe("gpt-5");
    expect(merged[1]!.vision).toBe(true);

    const flat = flattenAvailableModels([
      {
        id: "deepseek",
        name: "DeepSeek",
        protocol: "chat-completions",
        base_url: "https://api.deepseek.com/v1",
        models: merged,
      },
    ]);
    expect(flat.map((m) => m.key)).toEqual(["deepseek::deepseek-chat", "deepseek::gpt-5"]);
  });

  test("Settings navigation includes AI section", () => {
    const ids = orderedSettingsNavItems(false).map((it) => it.id);
    expect(ids).toContain("ai");
    expect(ids.indexOf("ai")).toBeGreaterThan(ids.indexOf("extensions"));
    expect(ids.indexOf("ai")).toBeLessThan(ids.indexOf("appearance"));
  });
});

describe("Phase 12B AiSettingsPane headless UI", () => {
  test("toggling aiEnabled switch hides all AI sections immediately", async () => {
    const app = await open("./aiSettingsHarness.tsx", {
      width: 780,
      height: 820,
      platform: "linux",
    });

    await app.waitFor("id:ai-provider-deepseek");
    expect(app.shows("id:ai-settings-body")).toBe(true);
    expect(app.shows("id:ai-fallback-credentials-notice")).toBe(true);
    expect(app.texts()).toContain("get:1");

    await app.press("id:ai-enabled-switch");
    await app.waitUntil(() => !app.shows("id:ai-settings-body"));
    expect(app.shows("id:ai-provider-deepseek")).toBe(false);

    await app.press("id:ai-enabled-switch");
    await app.waitFor("id:ai-provider-deepseek");
  });

  test("tests provider connection inline, fetches & imports models, and opens ai.toml", async () => {
    const app = await open("./aiSettingsHarness.tsx", {
      width: 780,
      height: 900,
      platform: "linux",
    });

    await app.waitFor("id:ai-provider-test-deepseek");
    // D7 / D5 / C3 assertions: no max-steps input, no per-model reasoning selector, provider name renders as heading display.
    expect(app.shows("id:ai-max-steps-input")).toBe(false);
    expect(app.shows("id:ai-model-reasoning-deepseek-deepseek-chat")).toBe(false);
    expect(app.shows("id:ai-provider-name-display-deepseek")).toBe(true);

    await app.press("id:ai-provider-test-deepseek");
    await app.waitFor("id:ai-provider-probe-result-deepseek");
    // C5: no latency ms exposed in connection test result.
    expect(app.texts().some((line) => line.includes("连接正常，可用 2 个模型"))).toBe(true);
    expect(app.texts().some((line) => line.includes("42ms"))).toBe(false);

    await app.press("id:ai-open-config-btn");
    await app.waitUntil(() => app.texts().includes("open:1"));

    await app.press("id:ai-provider-fetch-models-deepseek");
    await app.waitFor("id:ai-fetch-models-modal");
    expect(app.shows("id:ai-fetch-models-close-btn")).toBe(true);
    await app.press("id:ai-fetch-model-item-gpt-5");
    await app.press("id:ai-fetch-models-import-btn");
    await app.waitFor("id:ai-model-row-deepseek-gpt-5");
    expect(app.texts()).toContain("save:1");
  });

  test("requires ConfirmDeleteModal before removing AI model or provider and warns on active defaults", async () => {
    const app = await open("./aiSettingsHarness.tsx", {
      width: 780,
      height: 900,
      platform: "linux",
    });

    await app.waitFor("id:ai-model-remove-deepseek-deepseek-chat");
    // Removing the active default model opens ConfirmDeleteModal and explains default clearing.
    await app.press("id:ai-model-remove-deepseek-deepseek-chat");
    await app.waitFor("id:ai-delete-confirm-modal");
    expect(app.shows("id:ai-model-row-deepseek-deepseek-chat")).toBe(true);
    expect(app.texts().some((line) => line.includes("默认模型"))).toBe(true);

    // Pressing Cancel closes the modal without deleting the model.
    await app.press("id:ai-delete-confirm-cancel");
    await app.waitUntil(() => !app.shows("id:ai-delete-confirm-modal"));
    expect(app.shows("id:ai-model-row-deepseek-deepseek-chat")).toBe(true);

    // Re-opening and confirming removes the model.
    await app.press("id:ai-model-remove-deepseek-deepseek-chat");
    await app.waitFor("id:ai-delete-confirm-modal");
    await app.press("id:ai-delete-confirm-btn");
    await app.waitUntil(() => !app.shows("id:ai-model-row-deepseek-deepseek-chat"));

    // Removing the provider also requires ConfirmDeleteModal.
    await app.press("id:ai-provider-remove-deepseek");
    await app.waitFor("id:ai-delete-confirm-modal");
    expect(app.shows("id:ai-provider-deepseek")).toBe(true);
    await app.press("id:ai-delete-confirm-btn");
    await app.waitUntil(() => !app.shows("id:ai-provider-deepseek"));
  });
});
