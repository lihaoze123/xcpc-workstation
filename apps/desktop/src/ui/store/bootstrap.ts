// Explicit desktop store startup bootstrap.
// Keeps all background timers, Storage reads, theme override loads, and locale initialization
// out of module import time so domain store modules can be imported cleanly in headless tests.

import { languagePref, normalizeLanguagePref, normalizeLocale, systemLocale } from "../i18n";
import { hydrateInfoSubTab } from "../info/infoStore";
import { ojPlatformsMetadata } from "../training/difficultyState";
import { refreshWorkspaceMissingExtensions, refreshWorkspaceProfileStatus } from "../workspaceProfile";
import { preview } from "./bridge";
import { cachedPluginsOverview, refreshOjPlatformsMetadata } from "./plugins";
import { loadPrefs, reloadThemeOverrides } from "./prefs";
import { hasWorkspace, info, refresh } from "./workspace";

let bootstrapped = false;

/** Initializes desktop store startup side effects once before `mount(App)`. */
export function bootstrapDesktopStore(): void {
  if (bootstrapped) return;
  bootstrapped = true;

  // Apply global `<dataDir>/theme.toml` overrides.
  reloadThemeOverrides();

  // Initialize i18n from OS locale and persisted language preference.
  try {
    systemLocale.set(normalizeLocale(preview.systemLocale()));
  } catch {
    // Headless tests stay on default locale.
  }
  languagePref.set(normalizeLanguagePref(loadPrefs().language));

  // Restore last visited Info sub-tab asynchronously (default: "schedule").
  hydrateInfoSubTab();

  // Silent startup OJ auto-sync (runs at most once per session on a background thread; silent on success).
  setTimeout(() => {
    try {
      if (typeof preview.startupSyncIfEnabled === "function") {
        void preview.startupSyncIfEnabled().then((synced) => {
          if (synced) refresh();
        });
      }
    } catch {
      // Ignore in headless tests or when no data directory is configured.
    }
  }, 200);

  // Preload plugins overview, OJ platform metadata, and workspace profile status off the first frame.
  setTimeout(() => {
    try {
      if (cachedPluginsOverview() === undefined && typeof preview.getPluginsOverview === "function") {
        cachedPluginsOverview.set(preview.getPluginsOverview());
      }
      if (ojPlatformsMetadata().length === 0) {
        refreshOjPlatformsMetadata();
      }
      if (hasWorkspace()) {
        refreshWorkspaceProfileStatus(preview);
        refreshWorkspaceMissingExtensions(preview, { notify: true, workspaceRoot: info().root });
      }
    } catch {
      // Ignore in headless tests.
    }
  }, 0);
}
