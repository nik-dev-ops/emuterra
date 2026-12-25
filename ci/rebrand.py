#!/usr/bin/env python3
"""Rename the product everywhere, in one step.

    python3 ci/rebrand.py NEWNAME [--display "New Name"] [--command CMD] [--dry-run]

The current name is `[workspace.metadata.brand]` in Cargo.toml. The script
replaces it in every tracked text file and every tracked path: crates, binaries,
environment variables, settings folder, installers, desktop entry, catalogues and
documentation. Then it formats the code and refreshes the lock files.

NEWNAME is the technical name: lower-case ASCII letters and digits, starting with
a letter. The display name is what people read in titles and documentation; it
defaults to NEWNAME. The command is what people type in a shell; without
--command it stays as it is. To change only the command, pass the current name.

Not covered, because they are pictures or services: the icon in `assets/` and
`packaging/`, screenshots in `docs/`, and the name of the hosted repository.
Settings, vaults and saved passwords written under the old name are not migrated.
"""

from __future__ import annotations

import argparse
import pathlib
import re
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
NAME = re.compile(r"[a-z][a-z0-9]{1,23}")
# Crate names Rust or this workspace already uses for something else.
RESERVED = {"core", "std", "alloc", "test", "self", "super", "crate", "russh"}

PROSE = (".md", ".ftl", ".txt", ".nsi", ".desktop", "LICENSE", "NOTICES-assets.toml", "check-notices.py")


def git(*args: str) -> bytes:
    return subprocess.run(["git", *args], cwd=ROOT, check=True, capture_output=True).stdout


def brand() -> tuple[str, str, str]:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    section = text.split("[workspace.metadata.brand]", 1)[1]
    name = re.search(r'^name = "([^"]+)"', section, re.M)
    display = re.search(r'^display = "([^"]+)"', section, re.M)
    command = re.search(r'^command = "([^"]+)"', section, re.M)
    if not name or not display or not command:
        sys.exit("rebrand: Cargo.toml has no [workspace.metadata.brand] name, display and command")
    return name[1], display[1], command[1]


def main() -> int:
    parser = argparse.ArgumentParser(description="Rename the product everywhere.")
    parser.add_argument("name")
    parser.add_argument("--display")
    parser.add_argument("--command", help="the command-line program")
    parser.add_argument("--dry-run", action="store_true")
    options = parser.parse_args()

    old, old_display, old_command = brand()
    new = options.name
    display = options.display or (old_display if new == old else new)
    command = options.command or old_command
    if not NAME.fullmatch(new) or new in RESERVED:
        sys.exit(f"rebrand: {new!r} is not usable: 2-24 lower-case letters and digits, not a reserved name")
    if not NAME.fullmatch(command) or command in RESERVED or command == new:
        sys.exit(f"rebrand: {command!r} is not usable as the command; it must also differ from the name")
    if re.search(r'["\\\n]', display):
        sys.exit("rebrand: the display name may not hold quotes or backslashes")
    if (new, display, command) == (old, old_display, old_command):
        sys.exit(f"rebrand: the product is already called {old}")
    if new != old and new in old:
        sys.exit(f"rebrand: {new!r} is part of {old!r}; go through a temporary name")
    if not options.dry_run and git("status", "--porcelain").strip():
        sys.exit("rebrand: commit or discard your changes first")

    pairs = [(old, new), (old.capitalize(), new.capitalize()), (old.upper(), new.upper())]
    # People read the display name here; everywhere else the capitalised form is code.
    prose = [(old_display, display), *pairs]

    # The command is short, so only the whole word counts.
    word = re.compile(rb"(?<![A-Za-z0-9])" + old_command.encode() + rb"(?![A-Za-z0-9])")
    files = [p.decode() for p in git("ls-files", "-z").split(b"\0") if p]
    hits = renamed = 0
    for path in files:
        source = ROOT / path
        data = source.read_bytes()
        if b"\0" not in data[:8192]:
            changed = data
            for a, b in prose if path.endswith(PROSE) else pairs:
                changed = changed.replace(a.encode(), b.encode())
            if command != old_command:
                changed = word.sub(command.encode(), changed)
            if changed != data:
                hits += 1
                if not options.dry_run:
                    source.write_bytes(changed)
        target = path
        for a, b in pairs[-3:]:
            target = target.replace(a, b)
        if target != path:
            renamed += 1
            if not options.dry_run:
                (ROOT / target).parent.mkdir(parents=True, exist_ok=True)
                source.rename(ROOT / target)
    print(f"{old} -> {new}: {hits} files changed, {renamed} paths renamed")
    if options.dry_run:
        return 0

    # Renaming files leaves the old folders empty.
    for folder in sorted({p.parent for p in map(pathlib.PurePosixPath, files)}, key=lambda p: -len(p.parts)):
        try:
            (ROOT / folder).rmdir()
        except OSError:
            pass
    git("add", "--all")

    manifest = ROOT / "Cargo.toml"
    text = manifest.read_text(encoding="utf-8")
    head, tail = text.split("[workspace.metadata.brand]", 1)
    tail = re.sub(r'^display = "[^"]*"', lambda _: f'display = "{display}"', tail, count=1, flags=re.M)
    manifest.write_text(head + "[workspace.metadata.brand]" + tail, encoding="utf-8", newline="\n")
    subprocess.run(["cargo", "fmt", "--all"], cwd=ROOT, check=True)
    subprocess.run(["cargo", "metadata", "--format-version=1", "--offline"], cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
    print("next: cargo check --workspace --all-targets, bash ci/test.sh, review the icon and screenshots, commit")
    return 0


if __name__ == "__main__":
    sys.exit(main())
