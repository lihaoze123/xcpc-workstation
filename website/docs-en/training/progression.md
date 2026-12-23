---
title: "Progression: Skill Tree, Sheets & Achievements"
---

# Progression: Skill Tree, Sheets & Achievements

In the desktop **Training** space, top-level tabs sit flat as **Overview / Practice / Skill Tree / Achievements**, while **Problem Sheets** live inside the **Practice** left sidebar so you can inspect and solve sheet problems with the same detail pane and floating practice window. Progression is derived from your **full-history training data** (synced OJ submissions, manual logs, and verified Algorithm Snippets), independent of the Overview time window, and is fully exposed through the `xcpc training` CLI and MCP tools.

![XCPC Workstation Skill Tree blueprint canvas: 4px progress bar nodes, grayscale mastery, primary highlight on selected and recommended nodes, and left domain recommendations](../assets/images/progression.png)

---

## Algorithm Skill Tree

Ships with the built-in `builtin:xcpc-default` horizontal DAG curriculum adapted from StudyingFather's Luogu Problem List taxonomy, covering the full competitive programming spectrum from fundamentals, data structures, dynamic programming, and graph theory to mathematics, strings, and computational geometry.

### Blueprint Canvas & Visual Hierarchy

Each node card pairs its title with a `4px` progress bar and restrained grayscale shading across five proficiency levels (`untouched` / `learning` / `novice` / `familiar` / `proficient`). Only the **currently selected node** and the **next recommended node** are highlighted in the primary accent color.

Proficiency uses a unified 0–100 scale independent of platform ratings: each node takes the higher of **bound sheet section completion** and **cross-platform tag solves**, plus a bonus from linked verified workspace [Algorithm Snippets](../templates-trd/snippets.md). Proven progress, proficiency inferred from downstream nodes (once a downstream topic reaches `familiar`), and manual `proficient` marks share one consistent counting rule across the Skill Tree canvas, domain rail, Overview progress band, and Achievements, while provenance details ("Solved N problems", "Inferred from X", or "Manually marked") stay in the right-hand node inspector.

### Left Domain Rail Recommendations & Manual Overrides

Below the domain list on the left rail, **Recommended problems** surfaces up to three targeted problems for the active domain. Click any recommendation to add it to **Training → Practice** and select it immediately, or hover to reveal the **`↗`** button that opens the original OJ problem page in your browser. Selecting a node opens the right-hand inspector with prerequisites, linked sheet sections, verified Algorithm Snippets, offline wiki articles, and targeted practice problems.

For fundamentals you already know outside synced platforms, open the `⋯` menu on any node or domain inspector to mark it **Learning** or **Proficient**, batch-mark an entire domain via **Mark Domain Proficient**, or **Reset to Auto** anytime. Manual overrides are stored atomically in `<workspace>/training/skill-states.toml` and tracked cleanly with your workspace.

---

## Problem Sheets

Browse and solve Problem Sheets directly from the **Training → Practice** left sidebar. Three sheet layers merge in ascending order of precedence:

1. **Built-in sheet `builtin:sfoi-luogu`**: Adapted from **StudyingFather**'s [SFOI-Team/luogu-problem-list](https://github.com/SFOI-Team/luogu-problem-list) v2.0, shared under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) and [SATA](https://github.com/zTrix/sata-license). Author attribution, source links, and license notices are displayed in both the UI footer and CLI.
2. **Plugin sheets (`training_pack`)**: Declarative topic sheets provided by installed `training_pack` extensions.
3. **Workspace custom sheets (`training/sheets/*.toml`)**: Personal or team sheets tracked in Git inside your workspace; matching IDs override lower-priority sources.

### Counting & Direct Practice

Sheet progress always counts actual solved problems divided by total problems, independent of skill-tree inference. Solve status is derived at runtime from OJ sync and local logs without writing personal progress back into sheet files.

Hover any unsolved row and click **+** to add it to your **Training → Practice** queue (grouped under the sheet's name) and solve it in the floating window. You can also toggle local AC status in one click or jump bidirectionally between sheet sections and Skill Tree nodes.

---

## Milestone Achievements

Achievements are computed automatically from your full training history, covering multi-tier badges (Bronze I / Silver II / Gold III / Max IV double-ring across solve volume, active streaks, high-difficulty breakthroughs, multi-platform breadth, domain mastery, sheet completion, and verified snippets) alongside highlight milestones and hidden achievements.

The engine evaluates full submission history, sheet records, manual skill timestamps, and workspace artifacts in chronological order to pinpoint exact unlock dates and trigger problems. Achievements requiring Medium, Hard, or Very hard solves count only your own self-rated difficulty (see [Rating Difficulty](./index.md#rating-difficulty)); unrated problems and platform-native ratings are excluded.

---

## Workspace Customization (`training/progression.toml`)

Without writing a plugin, create `training/progression.toml` in your workspace to switch to a plugin-provided preset, hide built-in or plugin sheets, add personal tag aliases, or overlay custom nodes and declarative achievements:

```toml
# Switch to a preset provided by an installed training_pack plugin (defaults to "builtin:xcpc-default")
preset = "plugin:my-training-pack/icpc-sprint"

# Optional: hide built-in or plugin sheets and exclude them from proficiency/recommendations/achievements
disabled_sheets = ["builtin:sfoi-luogu"]

# Add custom tag aliases to existing nodes to match fine-grained OJ tags
[tag_aliases]
segtree = ["segment-tree", "zkw-segtree"]

# Overlay a custom node onto the base skill tree
[[nodes]]
id = "slope-trick"
domain = "dp"
name = { zh = "斜率维护（Slope Trick）", en = "Slope Trick" }
prereqs = ["dp-cht"]
tags = ["slope-trick"]
```

For the complete configuration schema and declarative achievement metrics, see [Training Pack Plugins](../plugins/training-packs.md) and [Configuration Files](../reference/workspace-files.md).

---

## Progression CLI Reference

All commands below belong to `xcpc training` and support `--json`; write operations are blocked under `--read-only`.

```bash
# Inspect skill tree proficiency, recommended problems, active sheets, and achievement dates
xcpc training progression
xcpc training progression --preset builtin:xcpc-default --json

# Set or reset a single skill node (learning / proficient / auto)
xcpc training skill-set dsu proficient
xcpc training skill-set bbst auto

# Batch-set or reset an entire skill domain
xcpc training domain-set intro proficient
xcpc training domain-set intro auto

# List, inspect, or create workspace problem sheets
xcpc training sheets list
xcpc training sheets show builtin:sfoi-luogu
xcpc training sheets create my-dp-sprint --name "动态规划专项" --name-en "DP Sprint"
xcpc training sheets add-item my-dp-sprint linear-dp \
  --platform luogu \
  --problem-key P1020 \
  --title "导弹拦截" \
  --url "https://www.luogu.com.cn/problem/P1020"
```

---

## Next Steps

- View the training overview dashboard, multi-platform sync, and self-rated difficulty: [Overview & Multi-Platform Sync](./index.md)
- Jump from sheets and recommendations straight into local solving: [Practice Queue & Floating Window](./practice-workbench.md)
- Package and share custom skill tree presets, sheets, and achievements: [Training Pack Plugins](../plugins/training-packs.md)
