#!/usr/bin/env python3
"""Every settings key named in the documentation exists in the schema.

Usage: python ci/check-named-keys.py
"""

import pathlib
import re
import subprocess
import sys

SCANNED = (".rs", ".md", ".py", ".sh", ".yml", ".yaml", ".ps1")

DEFAULTS = pathlib.Path("crates/emuterra-session/src/defaults")
KEY = re.compile(r'"([a-z][a-z0-9_]*(?:\.[a-z][a-z0-9_]*)+)"')
LOOKALIKE = re.compile(r"\b([a-z][a-z0-9_]*(?:\.[a-z][a-z0-9_]*)+)\b")

MARKER = "named-keys: absent"

HISTORY_MARKER = "named-keys: history"

CHANGELOG = "CHANGELOG.md"



FILE_SUFFIXES = frozenset(
    """rs toml md py sh yml yaml ps1 json txt bin exe tmp lock d
    code example tests src lib main config""".split()
)

def schema_keys() -> set[str]:
    parts = sorted(DEFAULTS.glob("*.rs"))
    if not parts:
        raise SystemExit(f"{DEFAULTS}: no schema files -- the schema moved")
    keys: set[str] = set()
    found = False
    for part in parts:
        text = part.read_text(encoding="utf-8")
        if part.name == "mod.rs":
            start = text.find("pub const SPECS")
            if start < 0:
                raise SystemExit(f"{part}: no `pub const SPECS` -- the schema moved")
            found = True
            text = text[start:]
        keys |= set(KEY.findall(text))
    if not found:
        raise SystemExit(f"{DEFAULTS}: no `mod.rs` -- the schema moved")
    return keys

def tracked_files() -> list[str]:
    out = subprocess.run(
        ["git", "ls-files", "-z"], capture_output=True, text=True, check=True
    ).stdout
    return [f for f in out.split("\0") if f]

def main(argv: list[str]) -> int:
    if len(argv) > 1 and argv[1] in ("-h", "--help"):
        print(__doc__)
        return 0
    keys = schema_keys()
    if not keys:
        print("  no keys parsed from the schema -- refusing to report a clean tree")
        return 2
    sections = {k.split(".")[0] for k in keys}

    files = [
        f
        for f in tracked_files()
        if f.endswith(SCANNED)
        and not f.startswith(DEFAULTS.as_posix() + "/")
        and "/tests/" not in f
        and pathlib.Path(f).name != pathlib.Path(__file__).name
    ]

    findings: list[str] = []
    checked = 0
    groups = 0
    files_named = 0
    calls = 0
    opted_out = 0
    history: list[str] = []
    for f in files:
        try:
            text = pathlib.Path(f).read_text(errors="replace")
        except OSError:
            continue
        for n, line in enumerate(text.split("\n"), 1):
            if MARKER in line or HISTORY_MARKER in line:
                opted_out += 1
                continue
            for match in LOOKALIKE.finditer(line):
                token = match.group(1)
                if token.split(".")[0] not in sections:
                    continue
                after = line[match.end() : match.end() + 1]
                before = line[match.start() - 1 : match.start()] if match.start() else ""
                if after == "(" or before in ".-&|":
                    calls += 1
                    continue
                if f.endswith(".rs") and "`" not in line:
                    calls += 1
                    continue
                if any(k.startswith(token + ".") for k in keys):
                    groups += 1
                    continue
                if token.rsplit(".", 1)[1] in FILE_SUFFIXES:
                    files_named += 1
                    continue
                if before == "[" and after == "]":
                    groups += 1
                    continue
                checked += 1
                if token not in keys:
                    line = f"{f}:{n}  ->  {token}  (no such settings key)"
                    if f == CHANGELOG:
                        history.append(line)
                    else:
                        findings.append(line)

    for f in findings:
        print(f"  {f}")
    if history:
        print(f"  quoted in {CHANGELOG}, which records what was true on the day:")
        for f in history[:20]:
            print(f"    {f}")
        if len(history) > 20:
            print(f"    ... and {len(history) - 20} more")
    print(
        f"KEYS {len(keys)}  NAMED {checked}  UNKNOWN {len(findings)}"
        f"  (skipped: {groups} groups, {files_named} file names,"
        f" {calls} calls/fields, {opted_out} declared-absent lines,"
        f" {len(history)} quoted in {CHANGELOG})"
    )
    if not findings:
        print(f"  sections: {', '.join(sorted(sections))}")
    return 1 if findings else 0

if __name__ == "__main__":
    sys.exit(main(sys.argv))
