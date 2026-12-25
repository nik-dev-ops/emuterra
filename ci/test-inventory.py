#!/usr/bin/env python3
"""Every test source file of a crate with `autotests = false` must be built.

A top-level tests/*.rs file must be a test target, or be included by one with
#[path]. Otherwise it is never compiled and its tests never run.

Usage: python ci/test-inventory.py --check-layout
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def check_layout() -> None:
    proc = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--format-version", "1"],
        cwd=ROOT,
        check=True,
        capture_output=True,
        encoding="utf-8",
    )
    packages = 0
    sources = 0
    for package in json.loads(proc.stdout)["packages"]:
        manifest = Path(package["manifest_path"])
        if not re.search(r"(?m)^autotests\s*=\s*false\s*$", manifest.read_text(encoding="utf-8")):
            continue
        tests_dir = manifest.parent / "tests"
        if not tests_dir.is_dir():
            continue
        packages += 1
        covered: list[Path] = []
        for target in package["targets"]:
            if "test" not in target["kind"]:
                continue
            source = Path(target["src_path"])
            if source.parent == tests_dir and source.suffix == ".rs":
                covered.append(source.resolve())
            content = source.read_text(encoding="utf-8")
            for relative in re.findall(r'^\s*#\[path\s*=\s*"([^"]+\.rs)"\]', content, re.M):
                candidate = (source.parent / relative).resolve()
                if candidate.parent == tests_dir.resolve():
                    covered.append(candidate)
        expected = {path.resolve() for path in tests_dir.glob("*.rs")}
        duplicates = sorted(str(p) for p in set(covered) if covered.count(p) > 1)
        if set(covered) != expected or duplicates:
            raise SystemExit(
                f"test coverage mismatch for {package['name']}: "
                f"missing={sorted(map(str, expected - set(covered)))}, "
                f"extra={sorted(map(str, set(covered) - expected))}, duplicate={duplicates}"
            )
        sources += len(expected)
    print(f"LAYOUT {sources} top-level test sources covered in {packages} packages")


if __name__ == "__main__":
    if sys.argv[1:] != ["--check-layout"]:
        raise SystemExit(__doc__)
    check_layout()
