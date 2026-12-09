---
title: Extensions & Competitor Toolbox
---

# Extensions & Competitor Toolbox

XCPC Workstation keeps its core binary fast and lean while letting you install additional OJ sync sources, offline standings archives, offline algorithm wikis, curated resource packs, extra statement layouts, and offline utility tools on demand. You do not need to know anything about the Plugin SDK—everything can be installed, updated, and used directly inside the desktop app.

![XCPC Workstation Extensions Marketplace: recommended packs, mirror settings, and installed extensions](../assets/images/extensions.png)

## Installing Extensions from the Marketplace

There are two quick ways to browse and install extensions:

- **Central Manager**: Open **Settings → Extensions** to browse the official catalog by category, search, install, enable/disable, update, or uninstall extensions.
- **Contextual "Get More"**: Inside **Settings → Accounts**, **Info → Directory / Feeds / Standings / Wiki**, **Tools**, and the Publishing Studio template picker, click **Get More** to view only extensions relevant to that space.

You can also manage extensions from the CLI:

```bash
# List configured plugin repositories
xcpc plugin repo list

# Install extensions from the official repository
xcpc plugin install luogu
xcpc plugin install oi-wiki

# List installed extensions and trust one that requires network access
xcpc plugin list
xcpc plugin trust luogu
```

## Competitor Recommended Pack

If you primarily use XCPC Workstation for daily practice, local virtual participation (VP), and reference lookup, **Settings → Extensions** offers a one-click **Recommended Pack** containing 6 official extensions:

| Extension ID | Capability | What It Adds |
| :--- | :--- | :--- |
| `luogu` | OJ Source | Sync Luogu submissions and solve status via built-in web login. |
| `nowcoder` | OJ Source | Sync NowCoder contest submissions and history. |
| `qoj` | OJ Source | Sync QOJ submissions and auto-match local VP upsolves. |
| `rankland-index` | Board Source | Historical ICPC/CCPC/provincial standings for offline browsing and spoiler-free 5-hour local VP. |
| `oi-wiki` | Knowledge Pack | Fully offline OI Wiki search and reading inside **Info → Wiki**. |
| `graph-editor` | Offline Tool | Interactive graph and tree drawing inside the **Tools** space. |

## Official Repository Mirror (China Network Acceleration)

The official catalog and release archives are hosted on GitHub Releases. If GitHub access is slow or unreliable on your network, configure **Official Plugin Repository Mirror** in **Settings → Extensions**:

1. **Prefer Mirror**: When enabled, catalog fetches and `.zip` downloads go through the mirror proxy prefix first (built-in default: `https://ghfast.top/`) and automatically fall back to GitHub on failure.
2. **Custom Mirror URL**: Enter any compatible GitHub proxy prefix or full `index.json` mirror URL, and click **Reset** anytime to restore the default.
3. **Environment Override (CLI / CI)**: Set `XCPC_OFFICIAL_PLUGIN_REPO_MIRROR` to override the default mirror prefix.

## Permission Review & Trust

XCPC Workstation applies tiered trust based on what an extension requests:

- **Pure Static Packs (Zero Prompts)**: Directory packs, offline wikis, typesetting templates, and problem sheets contain no executable scripts and work immediately after installation.
- **Network or Workspace Extensions**: Extensions requesting external network domains, credentials, or read-only workspace access start in a **Pending Trust** state on first install or permission expansion. Review the declared permissions in **Settings → Extensions** and click **Trust** (or run `xcpc plugin trust <id>`) to enable.

## Using Offline Mini-Tools in the Tools Space

Once a tool extension (such as `graph-editor`) is installed, switch to the **Tools** space in the left sidebar:

- **Completely Offline**: Mini-tools run inside a local sandbox with zero internet requirement and automatically follow the app's light/dark theme and color preset.
- **Two Tool Forms**:
  - **Interactive Canvas / Panel Tools** (e.g. `graph-editor`): Visual interfaces for sketching graphs, inspecting trees, or debugging geometry test cases.
  - **Form-Based Utilities**: Enter parameters and run locally to produce structured text, tables, or Markdown with one-click copy.
- **Zero Clutter**: If you do not use mini-tools, you can hide the **Tools** space under **Settings → Appearance** (Sidebar Navigation section).

---

!!! tip "Want to build your own extension, template, or training pack?"
    See [Plugin Development (SDK)](../plugins/index.md) for the complete authoring guide covering tool plugins, template plugins, training packs, and OJ extensions.
