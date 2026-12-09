#!/usr/bin/env python3
"""Copy the 24 bundled statement fonts from XCPC_FONT_DIRS into a target directory.

Used by desktop packaging (scripts/package.sh and .github/workflows/release.yml)
so the desktop binary does not need to embed fonts via include_bytes! while
remaining 100% offline-capable.

Usage:
    python3 scripts/copy-bundled-fonts.py <dest_dir>
"""

import os
import shutil
import sys

BUNDLED_FONTS = (
    # Latin Modern Roman
    "lmroman10-regular.otf",
    "lmroman10-bold.otf",
    "lmroman10-italic.otf",
    "lmroman10-bolditalic.otf",
    "lmroman12-regular.otf",
    "lmroman12-bold.otf",
    "lmroman12-italic.otf",
    "lmroman17-regular.otf",
    # Latin Modern Sans
    "lmsans10-regular.otf",
    "lmsans10-bold.otf",
    "lmsans10-oblique.otf",
    "lmsans10-boldoblique.otf",
    "lmsans12-regular.otf",
    "lmsans12-oblique.otf",
    "lmsans17-regular.otf",
    "lmsans17-oblique.otf",
    # Latin Modern Mono
    "lmmono10-regular.otf",
    "lmmono10-italic.otf",
    "lmmono12-regular.otf",
    # Latin Modern Math
    "latinmodern-math.otf",
    # JetBrains Mono (TTF)
    "JetBrainsMono-Regular.ttf",
    "JetBrainsMono-Italic.ttf",
    "JetBrainsMono-Bold.ttf",
    "JetBrainsMono-BoldItalic.ttf",
)


def main() -> int:
    if len(sys.argv) != 2:
        print(f"Usage: {sys.argv[0]} <dest_dir>", file=sys.stderr)
        return 2

    dest_dir = sys.argv[1]
    font_dirs_env = os.environ.get("XCPC_FONT_DIRS", "")
    if not font_dirs_env:
        print("error: XCPC_FONT_DIRS must be set", file=sys.stderr)
        return 1

    wanted = set(BUNDLED_FONTS)
    found: dict[str, str] = {}
    for raw_dir in font_dirs_env.split(os.pathsep):
        if not raw_dir or not os.path.isdir(raw_dir):
            continue
        for root, _, files in os.walk(raw_dir):
            for name in files:
                if name in wanted and name not in found:
                    found[name] = os.path.join(root, name)

    missing = [name for name in BUNDLED_FONTS if name not in found]
    if missing:
        print(
            f"error: missing bundled fonts in XCPC_FONT_DIRS: {', '.join(missing)}",
            file=sys.stderr,
        )
        return 1

    os.makedirs(dest_dir, exist_ok=True)
    total_bytes = 0
    for name in BUNDLED_FONTS:
        dst = os.path.join(dest_dir, name)
        shutil.copy2(found[name], dst)
        total_bytes += os.path.getsize(dst)

    print(
        f"Copied {len(BUNDLED_FONTS)} bundled fonts ({total_bytes / (1024 * 1024):.2f} MiB) to {dest_dir}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
