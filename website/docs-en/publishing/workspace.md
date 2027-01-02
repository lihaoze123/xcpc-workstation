# Workspace & Open Directory

XCPC Workstation uses an **open directory** as its Single Source of Truth. A workspace is an ordinary local folder where all problems, contests, templates, and training logs are stored as human-readable Markdown and TOML files, with no proprietary binary database.

Click **Open Folder…** (`Ctrl+O`) on the welcome page or under **Settings → Workspace** to open or initialize a workspace in one step: existing workspaces open directly, empty folders initialize silently, and non-empty folders without `workspace.toml` prompt for confirmation before initializing in place.

## Directory Layout

A typical workspace root (identified by the presence of `workspace.toml`) has the following layout:

```text
my-xcpc/
├── workspace.toml            # Workspace config (default template, template options, persistent groups)
├── .gitignore                # Automatically ignores .xcpc/cache/ and build/ on init
├── AGENTS.md                 # Workspace-level AI Agent collaboration guide (written on init, user-maintained)
├── practice/                 # Local practice directory (can be pointed to an external folder in Settings → Practice)
│   └── codeforces/1999/A/
│       ├── meta.toml         # Title, URL, limits, checker, and elapsed stopwatch time
│       ├── main.cpp          # Solution source file
│       └── samples/          # Sample I/O files (01.in / 01.ans ...)
├── notes/                    # Timeline rich-text notes (one Markdown file per note)
│   ├── 20261209-103000.md    # Frontmatter links and inline #tags
│   └── assets/               # Pasted note images
├── training/                 # Training & progression data (Git-tracked)
│   ├── logs.jsonl            # Append-only manual training log
│   ├── difficulty.toml       # 5-tier self-rated difficulty
│   ├── bindings.json         # Local VP board-to-OJ contest bindings
│   ├── progression.toml      # Skill tree, problem sheets, and achievements customization
│   └── sheets/               # Custom workspace problem sheets
├── snippets/                 # Algorithm snippets library (see Snippets & TRD)
├── trds/                     # Team Reference Documents (TRD) directory
├── templates/                # Workspace Typst templates (<name>.typ and optional companion dir <name>/, Git-tracked)
│   ├── olymp-classic.typ
│   ├── my-bundle/            # Optional: companion directory for a multi-file template bundle
│   └── preamble.typ          # Optional: shared custom macros and styles injected across templates
├── assets/                   # Workspace-level shared static assets (e.g., institution logos, cover badges)
├── problems/                 # Problem library: one subfolder per problem, folder slug is the problem ID
│   └── lantern-street/
│       ├── problem.toml      # Problem metadata, time/memory limits, [[source]], package declarations
│       ├── statement.md      # Statement body (or statement.zh.md / statement.en.md for bilingual)
│       ├── editorial.md      # Editorial body (typeset into A4 editorial booklet)
│       ├── samples/          # Sample I/O directory (01.in, 01.ans, 02.in, 02.ans ...)
│       ├── assets/           # Problem-specific images
│       ├── validator.cpp     # Optional: authoring files (validator / checker / interactor)
│       ├── checker.cpp
│       ├── generators/       # Optional: test data generators
│       ├── solutions/        # Optional: reference and test solutions
│       └── tests/            # Optional: hand-written tests and self-tests
├── contests/                 # Contests directory
│   └── welcome-round/
│       ├── contest.toml      # Contest metadata, live problem references, metadata overrides, template options
│       ├── template.typ      # Optional: contest-specific template override
│       ├── template/         # Optional: companion directory for a multi-file contest template
│       ├── assets/           # Optional: contest-specific images or cover logos
│       └── snapshot/         # Present only when finalized (frozen): source copies + template + PDFs (Git-tracked)
├── build/                    # Exported PDFs, PNGs, OJ ZIPs, and generated test data (not in Git)
└── .xcpc/                    # Portable workspace configs (profile.toml, theme.toml in Git) and gitignored cache/
```

## `workspace.toml` Configuration

`workspace.toml` may be empty or declare workspace-level defaults as needed (sidebar space visibility and ordering are personal preferences configured under **Settings → Navigation** rather than stored in `workspace.toml`):

```toml
# Workspace default publishing template (maps to templates/<name>.typ)
template = "olymp-classic"

# Declared persistent problem groups (ordered)
groups = ["Regional Candidates", "Daily Practice", "Fundamentals"]

# Workspace-level template default options (namespaced by template ID)
[template-options.olymp-classic]
cover = "auto"
show-metadata = true
blank-pages = false
```

All TOML writes performed by the desktop app or CLI use a format-preserving editor (`toml_edit`), retaining your hand-written comments, key ordering, and unknown fields.

## Single Source of Truth & Cache Isolation

To keep workspaces clean across Git collaboration and multi-device syncing, XCPC Workstation strictly separates **project content** from **personal or derived data**:

| Data Category | Location | Git-Tracked | Notes |
| :--- | :--- | :---: | :--- |
| Problems, contests, templates, snippets, TRDs, practice dirs, notes, and training configs | Inside workspace | **Yes** | Single source of truth; directly editable in external editors with live reload in the desktop app. |
| Finalized contest snapshots (`contests/<id>/snapshot/`) | Inside workspace | **Yes** | Locks all source files, active template, and PDFs at finalization for permanent reproducibility. |
| Build artifacts (`build/`) | Inside workspace | **No** | Exported temporary PDFs, PNGs, OJ package ZIPs, and generated test data. |
| Portable workspace configs (`.xcpc/profile.toml`, `.xcpc/theme.toml`) | Inside workspace | **Yes** | Tracks workspace plugin profiles and theme overrides in Git; local cache `.xcpc/cache/` is gitignored. |
| Global appearance, practice & AI configs, OJ sync DB, plugins, build cache | User global data/cache dir (`<dataDir>` / `~/.cache/xcpc/`) | **No** | Includes `<dataDir>/theme.toml`, `<dataDir>/practice.toml`, `<dataDir>/ai/ai.toml`, `<dataDir>/oj_sync.db`, `<dataDir>/plugins/`, OS keychain credentials, and the three-tier build cache shared across workspaces. |

!!! note "Training Records Never Pollute Library Files"
    Personal solve history and training records are **never written into `problem.toml`**. They live separately under `training/` and the global `<dataDir>/oj_sync.db`. Sharing a problem library across a team will never cause Git merge conflicts over personal practice history.

## Concurrent Write Protection & External Editors

- **Atomic Writes**: Every file write inside the workspace performed by the Core uses a temporary file followed by an atomic `rename`, preventing partial writes or corruption on interruption.
- **Conflict Detection**: Before saving, the desktop app and MCP server compare the file's content hash against its last-read state. If an external tool modified the file on disk, the Core reports a conflict instead of silently overwriting changes.
- **Live File Watching**: While a workspace is open, the desktop app recursively watches workspace files (ignoring `build/`, `.xcpc/`, `.git/`, `.jj/`, and atomic temporary files), covering `problems/`, `contests/`, `snippets/`, `trds/`, `workspace.toml`, and `templates/*.typ`. Whether you edit statements in VS Code / Vim or let an AI Agent update files via `xcpc mcp`, previews and template options refresh automatically without flash.

## Team Collaboration with Git

XCPC Workstation does not use cloud accounts or an online collaboration server. For team problem setting, create a dedicated Git repository per contest or problem-setting committee:

1. **Initialize the Contest Repo**: The head setter runs `xcpc init my-contest-2026`, and installs the required template via `xcpc template add`.
2. **Assign Independent Directories**: Each problem author works in their own `problems/<slug>/` directory. Because a problem's folder slug is fixed upon creation, directory-level merge conflicts are naturally avoided.
3. **Standardize Fonts & CI Gates**: Agree on a shared `XCPC_FONT_DIRS` setup and run `xcpc check contest <id>` and `xcpc package build <slug> --strict` in CI so every Pull Request passes typesetting and test-data verification before merging.
4. **Finalize & Archive**: Once final proofreading is complete, run `xcpc contest freeze <id>` (or click **Finalize** in the desktop app) on the main branch, commit `contests/<id>/snapshot/` along with the final PDFs, and tag the release in Git.
