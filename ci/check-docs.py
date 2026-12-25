#!/usr/bin/env python3
"""Product pages stay product pages (docs/contributing/documentation.md).

Usage: python ci/check-docs.py [--self-test]
"""

from __future__ import annotations

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
PAGES = ["README.md", "CONTRIBUTING.md", "SECURITY.md", "SUPPORT.md", "docs/README.md"]
GENERATED = {"docs/guide/settings-reference.md"}

INTERNAL = [
    ("commit hash", re.compile(r"`(?=[0-9a-f]*\d)(?=[0-9a-f]*[a-f])[0-9a-f]{7,12}`")),
    ("phase or task number", re.compile(r"\b(?:phase|task|slice) \d+[a-z]?\b", re.I)),
    ("issue ID or section sign", re.compile(r"\b[A-Z]{2}-\d{3,}\b|§")),
    ("build date", re.compile(r"\b(?:on|since|until|from|of|done|checked|measured|verified)\W{1,4}20\d\d-\d\d-\d\d", re.I)),
    ("test source", re.compile(r"crates/[\w-]+/(?:tests|src)/")),
]
FENCE = re.compile(r"^\s*(```|~~~)")
HEADING = re.compile(r"^(#{1,6})\s+\S")

def check(name: str, text: str, source_paths: bool = True) -> list[str]:
    found: list[str] = []
    fenced = False
    level = 0
    titles = 0
    for number, line in enumerate(text.splitlines(), 1):
        if FENCE.match(line):
            fenced = not fenced
            continue
        if fenced:
            continue
        for label, pattern in INTERNAL:
            if label == "test source" and not source_paths:
                continue
            hit = pattern.search(line)
            if hit:
                found.append(f"{name}:{number}: {label}: {hit.group(0)}")
        heading = HEADING.match(line)
        if heading:
            depth = len(heading.group(1))
            titles += depth == 1
            if level and depth > level + 1:
                found.append(f"{name}:{number}: heading jumps from H{level} to H{depth}")
            level = depth
    if titles != 1:
        found.append(f"{name}: {titles} H1 headings, expected 1")
    return found

def self_test() -> int:
    clean = "# Title\n\nText.\n\n## Part\n\n```sh\n# not a heading, phase 3\n```\n"
    bad = {
        "hash": "# T\n\nFixed in `14b51cd6`.\n",
        "phase": "# T\n\nBuilt in phase 7.\n",
        "ledger": "# T\n\nSee AB-0125.\n",
        "date": "# T\n\nVerified on 2026-10-25.\n",
        "source": "# T\n\nSee `crates/x/tests/y.rs`.\n",
        "jump": "# T\n\n### Deep\n",
        "two titles": "# T\n\n# U\n",
        "no title": "Text.\n",
    }
    failures = ["clean"] if check("clean", clean) else []
    failures += [name for name, text in bad.items() if not check(name, text)]
    print(f"SELFTEST cases {len(bad) + 1} failures {len(failures)} {failures or ''}")
    return bool(failures)

def main() -> int:
    if "--self-test" in sys.argv:
        return self_test()
    guide = sorted(p.relative_to(ROOT).as_posix() for p in (ROOT / "docs/guide").rglob("*.md"))
    design = sorted(
        p.relative_to(ROOT).as_posix()
        for tree in ("docs/architecture", "docs/reference")
        for p in (ROOT / tree).rglob("*.md")
    )
    pages = [p for p in PAGES + guide + design if p not in GENERATED]
    found: list[str] = []
    for page in pages:
        found += check(page, (ROOT / page).read_text(encoding="utf-8"), page not in design)
    print("\n".join(found))
    print(f"PAGES {len(pages)} FINDINGS {len(found)}")
    return bool(found)

if __name__ == "__main__":
    sys.exit(main())
