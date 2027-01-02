# Problem Library & Search

The problem library is the content foundation of XCPC Workstation: each problem is persisted independently under `problems/<slug>/` and does not belong exclusively to any single contest. You can organize groups, preview statements, and run batch operations in the desktop **Authoring → Problems** tab, or perform the same tasks from the CLI using `xcpc search`, `xcpc group`, and `xcpc problem`.

![XCPC Workstation Problem Library: persistent group sidebar, dynamic grouping, check status, and live statement preview](../assets/images/library.png)

## Persistent Groups & Dynamic Views

Persistent groups in the left sidebar are declared in the `groups` array of `workspace.toml`, and each problem can belong to one persistent group (stored in `problem.toml`) or remain **Ungrouped**. The desktop app supports creating, renaming, and deleting groups, while group order can be adjusted via `xcpc group reorder` or by editing `workspace.toml`. **Deleting a group never deletes its problems**; member problems are simply moved to **Ungrouped**.

Without modifying any files on disk, the **Group by** selector in the filter bar dynamically collapses or expands the problem list by **Group**, **Difficulty**, **Source**, **Contest**, or **Check Status**, which is useful when selecting problems for a contest or auditing unverified packages.

## Multi-Select & Batch Operations

Selecting multiple problems in the library list brings up the bottom batch action bar. From there you can append selected problems in order to a draft contest, assign or clear persistent group membership, add or remove tags, or set difficulty across the five levels (Very easy / Easy / Medium / Hard / Very hard).

For problems with packages, the batch bar runs sequential **Check** or **Quick Run** jobs and exports either a single ad-hoc **Merged PDF** booklet or batch **DOMjudge ZIP** / **Hydro ZIP** packages. Batch **Delete** automatically skips problems still referenced by **unfinalized contests** and reports which contests block deletion, while problems referenced only by finalized contests can be safely deleted.

## External Source Metadata

Each `problem.toml` may declare zero or more external `[[source]]` entries (omitted for original problems) to record provenance and match against external OJ sync records at runtime:

```toml
title = "Two Sum"
difficulty = 1             # your own difficulty: 1 very easy … 5 very hard
tags = ["greedy", "implementation"]

[[source]]
platform = "codeforces"
id = "1999A"
url = "https://codeforces.com/problemset/problem/1999/A"
difficulty = "800"          # platform-native difficulty, reference only

[[source]]
platform = "luogu"
id = "CF1999A"
```

> You rate difficulty yourself: top-level `difficulty` takes one of five levels (1–5), and the library's difficulty filters, grouping, and contest difficulty distribution all use it. `[[source]].difficulty` (a numeric string for rating platforms or a tier label such as `"入门"` for tiered platforms) is kept for reference only; it is never written to `difficulty` or counted.

Both the desktop app and CLI support creating a problem directly from an external OJ URL, automatically deduplicating against existing `[[source]]` entries:

```bash
xcpc problem from-url "https://codeforces.com/problemset/problem/1999/A"
```

## Command Palette

Press ++ctrl+k++ (++cmd+k++ on macOS) anywhere in the desktop app to open the **Command Palette**. Typing keywords directly searches across problems (ID and title), contests, algorithm snippets, Team Reference Documents (TRD), and common actions with grouped quotas so you can press Enter to jump straight to the target; prefixing with `>` switches to action-only search for commands such as **New Problem**, **New Contest**, **Import Polygon ZIP**, **Appearance Settings**, or **Open Performance & Diagnostics Window**.

## CLI Library Operations

All search, grouping, and batch management capabilities are exposed as CLI subcommands, each supporting global `--json` output.

### Search Problems

```bash
# Full-text keyword search (matches ID, title, tags, source, statement, and editorial)
xcpc search "segment tree"

# Combined filters: tags (repeatable, intersected) + difficulty range + source platform + group
xcpc search --tag dp --tag graphs --difficulty-min 3 --difficulty-max 5 --platform codeforces
xcpc search --group "Regional Candidates"
xcpc search --ungrouped
```

### Manage Persistent Groups

```bash
# List all groups and ungrouped problem count
xcpc group list

# Create, rename, reorder, and delete groups
xcpc group create "Regional Candidates"
xcpc group rename "Regional Candidates" "ICPC Candidates"
xcpc group reorder "ICPC Candidates" "Daily Practice" "Fundamentals"
xcpc group delete "Fundamentals"
```

### Duplicate & Batch-Maintain Problems

```bash
# Recursively copy a problem directory into an independent new problem (no lineage tracked)
xcpc problem duplicate lantern-street lantern-street-hard --title "Lantern Street (Hard Version)"

# Batch assign or clear persistent group
xcpc problem group "ICPC Candidates" lantern-street matrix-walk
xcpc problem group --clear lantern-street

# Batch add/remove tags (comma-separated or repeated flags)
xcpc problem tag --add dp,constructive --remove draft lantern-street matrix-walk

# Batch set or clear difficulty (1 very easy … 5 very hard)
xcpc problem difficulty 4 lantern-street matrix-walk
xcpc problem difficulty --clear draft-problem

# Batch delete problems (pass --yes to skip interactive confirmation)
xcpc problem delete draft-problem --yes
```

To inspect a problem's full metadata, content hash, and sample list:

```bash
xcpc show problem lantern-street
```
