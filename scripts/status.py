#!/usr/bin/env python3
"""Generate STATUS.json and STATUS.md from the repository's own facts.

No wall-clock field: reproducibility comes from the commit id and date. The
tarball's own SHA-256 cannot live in this file (a file cannot hash itself); it is
published as the sibling `.sha256` file and in reports/release.md.

    scripts/status.py            # write STATUS.json and STATUS.md
    scripts/status.py --check    # fail if they are stale
"""

from __future__ import annotations

import argparse
import json
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
STATUS_JSON = ROOT / "STATUS.json"
STATUS_MD = ROOT / "STATUS.md"

NOT_RUN = {
    "vmpk_full_transcript": "no vmpk package and no display in the build environment",
    "fp10_usb_velocity_sustain_unplug": "no Roland USB device attached",
    "hardware_callback_p99": "no hardware input device attached",
    "teacher_review": "no human reviewer in this environment",
    "human_learning_transfer": "requires an ethics-reviewed study",
    "disjoint_genre_author_split": "requires the licensed repertoire in issue #10",
}

HARDWARE = [
    "vmpk_full_transcript",
    "fp10_usb_velocity_sustain_unplug",
    "hardware_callback_p99",
    "teacher_review",
    "human_learning_transfer",
]


def git(*args: str) -> str:
    try:
        return subprocess.run(
            ["git", *args], cwd=ROOT, capture_output=True, text=True, check=True
        ).stdout.strip()
    except (subprocess.CalledProcessError, FileNotFoundError):
        return ""


def version() -> str:
    for line in (ROOT / "Cargo.toml").read_text(encoding="utf-8").splitlines():
        if line.startswith("version = "):
            return line.split('"')[1]
    return "unknown"


def selected_bundle() -> dict:
    manifest = json.loads((ROOT / "profiles" / "manifest.json").read_text(encoding="utf-8"))
    sel = manifest.get("selected") or {}
    return {
        "bundle_id": sel.get("bundle_id", ""),
        "file": sel.get("file", ""),
        "sha256": sel.get("sha256", ""),
    }


def verify_receipt() -> dict:
    """reports/verify.json is written by scripts/verify.sh."""
    path = ROOT / "reports" / "verify.json"
    if not path.is_file():
        return {}
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError:
        return {}


def check_status(receipt: dict, name: str) -> str:
    entry = (receipt.get("checks") or {}).get(name)
    if not entry:
        return "NOT_RUN"
    return "PASS" if entry.get("exit") == 0 else "FAIL"


def build_with(git_block: dict) -> tuple[str, str]:
    """Render both files with an explicit git block (live or recorded)."""
    saved = globals()["_GIT_OVERRIDE"] if "_GIT_OVERRIDE" in globals() else None
    globals()["_GIT_OVERRIDE"] = git_block
    try:
        return build()
    finally:
        globals()["_GIT_OVERRIDE"] = saved


def build() -> tuple[str, str]:
    receipt = verify_receipt()
    data = {
        "version": version(),
        "git": globals().get("_GIT_OVERRIDE")
        or {
            "commit": git("rev-parse", "HEAD"),
            "commit_date": git("show", "-s", "--format=%cI", "HEAD"),
            "describe": git("describe", "--tags", "--always", "--dirty"),
        },
        "bundle": selected_bundle(),
        "checks": {
            "source_verification": check_status(receipt, "workspace_tests"),
            "bundle_validation": check_status(receipt, "validate_bundle"),
            "package_build": check_status(receipt, "package"),
            "package_verification": check_status(receipt, "verify_package"),
        },
        "not_run": NOT_RUN,
    }
    md = ["# Status", ""]
    md.append(f"- Version: `{data['version']}`")
    md.append(f"- Commit: `{data['git']['commit']}` ({data['git']['commit_date']})")
    md.append(f"- Describe: `{data['git']['describe']}`")
    md.append(
        f"- Selected bundle: `{data['bundle']['bundle_id']}` "
        f"(`{data['bundle']['sha256'][:12]}…`)"
    )
    md.append("")
    md.append("## Checks")
    md.append("")
    md.append("| Check | Status |")
    md.append("|---|---|")
    for name, value in data["checks"].items():
        md.append(f"| {name} | {value} |")
    md.append("")
    md.append("## Not run in this environment")
    md.append("")
    for name, reason in data["not_run"].items():
        md.append(f"- `{name}`: {reason}")
    md.append("")
    return (
        json.dumps(data, indent=2, sort_keys=True, ensure_ascii=False) + "\n",
        "\n".join(md) + "\n",
    )


def stored_git() -> dict:
    """The git block as recorded in STATUS.json, if it is readable."""
    if not STATUS_JSON.is_file():
        return {}
    try:
        return json.loads(STATUS_JSON.read_text(encoding="utf-8")).get("git") or {}
    except json.JSONDecodeError:
        return {}


def commit_is_ancestor(commit: str) -> bool:
    if not commit:
        return False
    result = subprocess.run(
        ["git", "merge-base", "--is-ancestor", commit, "HEAD"], cwd=ROOT, capture_output=True
    )
    return result.returncode == 0


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    status_json, status_md = build()
    if args.check:
        # The commit id cannot describe the commit that contains it, so the
        # recorded git block is reused and must be an ancestor of HEAD. Every
        # substantive field (version, bundle, checks, not_run) is still compared.
        recorded = stored_git()
        status_json, status_md = build_with(recorded)
        stale = []
        if not STATUS_JSON.is_file() or STATUS_JSON.read_text(encoding="utf-8") != status_json:
            stale.append(STATUS_JSON.name)
        if not STATUS_MD.is_file() or STATUS_MD.read_text(encoding="utf-8") != status_md:
            stale.append(STATUS_MD.name)
        if stale:
            print(f"stale: {', '.join(stale)}; run scripts/status.py")
            return 1
        if not commit_is_ancestor(recorded.get("commit", "")):
            print("STATUS.json records a commit that is not an ancestor of HEAD")
            return 1
        print(
            "STATUS.json and STATUS.md are current "
            f"(recorded commit {recorded.get('commit', '')[:12]}, HEAD "
            f"{git('rev-parse', '--short=12', 'HEAD')})"
        )
        return 0
    STATUS_JSON.write_text(status_json, encoding="utf-8")
    STATUS_MD.write_text(status_md, encoding="utf-8")
    print(f"wrote {STATUS_JSON.name} and {STATUS_MD.name}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
