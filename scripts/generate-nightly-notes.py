#!/usr/bin/env python3
"""Generate Markdown release notes for automated Nightly pre-releases."""

from __future__ import annotations

import argparse
import subprocess
import sys
from pathlib import Path


def run_git(args: list[str], cwd: Path | None = None) -> tuple[int, str]:
    proc = subprocess.run(
        ["git", *args],
        cwd=cwd,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
    )
    return proc.returncode, proc.stdout.strip()


def commit_exists(ref: str, cwd: Path | None = None) -> bool:
    code, _ = run_git(["cat-file", "-e", f"{ref}^{{commit}}"], cwd=cwd)
    return code == 0


def resolve_commit(ref: str, cwd: Path | None = None) -> str:
    code, out = run_git(["rev-parse", "--verify", f"{ref}^{{commit}}"], cwd=cwd)
    if code != 0 or not out:
        raise RuntimeError(f"Failed to resolve git commit: {ref}")
    return out


def short_sha(sha: str, cwd: Path | None = None) -> str:
    code, out = run_git(["rev-parse", "--short=7", sha], cwd=cwd)
    return out if code == 0 and out else sha[:7]


def find_latest_version_tag(commit: str, cwd: Path | None = None) -> str | None:
    code, out = run_git(
        ["describe", "--tags", "--abbrev=0", "--match", "v*", commit],
        cwd=cwd,
    )
    if code == 0 and out:
        return out
    return None


def list_commits(rev_range: str, max_count: int | None = None, cwd: Path | None = None) -> list[tuple[str, str, str]]:
    args = ["log", "--pretty=format:%H%x09%h%x09%s"]
    if max_count is not None:
        args.extend(["-n", str(max_count)])
    args.append(rev_range)
    code, out = run_git(args, cwd=cwd)
    if code != 0 or not out:
        return []
    commits: list[tuple[str, str, str]] = []
    for line in out.splitlines():
        parts = line.split("\t", 2)
        if len(parts) == 3:
            commits.append((parts[0], parts[1], parts[2]))
    return commits


def generate_nightly_notes(
    repo: str,
    version: str,
    commit: str,
    build_time: str,
    base_sha: str | None = None,
    cwd: Path | None = None,
) -> str:
    target_sha = resolve_commit(commit, cwd=cwd)
    target_short = short_sha(target_sha, cwd=cwd)
    repo_url = f"https://github.com/{repo}"

    base_label: str | None = None
    base_ref_for_compare: str | None = None
    commits: list[tuple[str, str, str]] = []
    forced_same_commit = False

    if base_sha and base_sha.strip() and commit_exists(base_sha.strip(), cwd=cwd):
        resolved_base = resolve_commit(base_sha.strip(), cwd=cwd)
        base_short = short_sha(resolved_base, cwd=cwd)
        base_label = f"previous nightly (`{base_short}`)"
        base_ref_for_compare = base_short
        if resolved_base == target_sha:
            forced_same_commit = True
        else:
            commits = list_commits(f"{resolved_base}..{target_sha}", cwd=cwd)
    else:
        latest_tag = find_latest_version_tag(target_sha, cwd=cwd)
        if latest_tag:
            base_label = f"`{latest_tag}`"
            base_ref_for_compare = latest_tag
            tag_sha = resolve_commit(latest_tag, cwd=cwd)
            if tag_sha != target_sha:
                commits = list_commits(f"{latest_tag}..{target_sha}", cwd=cwd)
        else:
            commits = list_commits(target_sha, max_count=20, cwd=cwd)

    lines: list[str] = [
        "> [!WARNING]",
        "> This is an automated daily Nightly build from the `main` branch and may be unstable. "
        "Select the **Nightly** update channel in **Settings → About** to receive automatic in-app updates.",
        "",
        "## Build Info",
        "",
        f"- **Version**: `{version}`",
        f"- **Build Time**: {build_time}",
        f"- **Commit**: [`{target_short}`]({repo_url}/commit/{target_sha}) (`main`)",
        "",
    ]

    if base_label:
        lines.append(f"## Changes Since {base_label}")
    else:
        lines.append("## Recent Commits")
    lines.append("")

    if forced_same_commit:
        lines.append(
            f"_No new commits since {base_label} (triggered via manual forced rebuild)._"
        )
    elif not commits:
        if base_label:
            lines.append(f"_No new commits since {base_label}._")
        else:
            lines.append("_No commits found._")
    else:
        for full_hash, abbrev_hash, subject in commits:
            lines.append(f"- [`{abbrev_hash}`]({repo_url}/commit/{full_hash}) {subject}")
        if base_ref_for_compare:
            lines.append("")
            lines.append(
                f"**Full Changelog**: {repo_url}/compare/{base_ref_for_compare}...{target_short}"
            )

    lines.append("")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Generate Markdown release notes for a Nightly pre-release."
    )
    parser.add_argument("--repo", required=True, help="GitHub repository in owner/repo format")
    parser.add_argument("--version", required=True, help="Nightly app version string")
    parser.add_argument("--commit", required=True, help="Target main commit SHA")
    parser.add_argument("--build-time", required=True, help="Formatted build timestamp")
    parser.add_argument(
        "--base-sha",
        default="",
        help="Previous nightly tag commit SHA (empty for first nightly)",
    )
    parser.add_argument(
        "--output",
        "-o",
        default=None,
        help="Output file path (prints to stdout when omitted)",
    )
    args = parser.parse_args(argv)

    notes = generate_nightly_notes(
        repo=args.repo,
        version=args.version,
        commit=args.commit,
        build_time=args.build_time,
        base_sha=args.base_sha or None,
    )

    if args.output is not None:
        out_path = Path(args.output)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(notes, encoding="utf-8")
    else:
        sys.stdout.write(notes)

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
