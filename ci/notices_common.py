#!/usr/bin/env python3
"""Shared code of gen-notices.py and check-notices.py.
"""

from __future__ import annotations

import pathlib
import re
import tomllib

CRATE_PREFIX = "crate: "
NOT_SHIPPED_PREFIX = "not shipped: "
ASSET_PREFIX = "asset: "
LICENCE_BLOCK_PREFIX = "--- licence: "
ASSET_LICENCE_BLOCK_PREFIX = "--- asset licence: "
USED_BY_PREFIX = "used by: "

CRATE_RE = re.compile(r"^crate: (?P<name>\S+) (?P<version>\S+) \| (?P<licence>.+)$")
NOT_SHIPPED_RE = re.compile(
    r"^not shipped: (?P<name>\S+) (?P<version>\S+) \| (?P<reason>.+)$"
)
LICENCE_BLOCK_RE = re.compile(r"^--- licence: (?P<name>.+?) \((?P<id>[^()]+)\) ---$")
ASSET_FIELD_RE = re.compile(r"^  (?P<key>[a-z][a-z ]*): (?P<value>.+)$")

SECTION_RE = re.compile(r"^\d+\. [A-Z]")

SCOPE_SHIPPED = "shipped"
SCOPE_REPO = "repo"
SCOPE_TEST = "test"
SCOPES = (SCOPE_SHIPPED, SCOPE_REPO, SCOPE_TEST)

class Asset:

    def __init__(self, name: str, licence: str, licence_file: str, scope: str, files: list[str]):
        self.name = name
        self.licence = licence
        self.licence_file = licence_file
        self.scope = scope
        self.files = files

    def expanded_files(self, root: pathlib.Path) -> list[pathlib.Path]:
        out: list[pathlib.Path] = []
        for pattern in self.files:
            if any(ch in pattern for ch in "*?["):
                out.extend(sorted(p for p in root.glob(pattern) if p.is_file()))
            else:
                path = root / pattern
                if path.is_file():
                    out.append(path)
        return out

def read_assets(path: pathlib.Path) -> list[Asset]:
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    assets: list[Asset] = []
    for entry in data.get("asset", []):
        for field in ("name", "licence", "licence_file", "scope"):
            if field not in entry:
                raise ValueError(f"{path}: an asset entry has no '{field}': {entry!r}")
        scope = entry["scope"]
        if scope not in SCOPES:
            raise ValueError(
                f"{path}: the scope {scope!r} of {entry['name']!r} is not one of {SCOPES}"
            )
        assets.append(
            Asset(
                name=entry["name"],
                licence=entry["licence"],
                licence_file=entry["licence_file"],
                scope=scope,
                files=list(entry.get("files", [])),
            )
        )
    if not assets:
        raise ValueError(f"{path}: there is no asset in it")
    return assets

def read_lock(path: pathlib.Path) -> list[tuple[str, str]]:
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    out = {(p["name"], p["version"]) for p in data.get("package", [])}
    return sorted(out)

def workspace_members(root: pathlib.Path) -> set[str]:
    root_toml = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    members = root_toml.get("workspace", {}).get("members", [])
    names: set[str] = set()
    for member in members:
        manifest = root / member / "Cargo.toml"
        data = tomllib.loads(manifest.read_text(encoding="utf-8"))
        names.add(data["package"]["name"])
    return names

class Notices:

    def __init__(self) -> None:
        self.crates: list[tuple[str, str, str]] = []
        self.not_shipped: list[tuple[str, str, str]] = []
        self.assets: list[Asset] = []
        self.licence_blocks: list[tuple[str, str, str, str]] = []
        self.asset_licences: list[tuple[str, str]] = []

    @property
    def crate_names(self) -> set[tuple[str, str]]:
        return {(name, version) for name, version, _ in self.crates}

    @property
    def not_shipped_names(self) -> set[tuple[str, str]]:
        return {(name, version) for name, version, _ in self.not_shipped}

def _ends_a_licence_block(line: str) -> bool:
    return (
        line.startswith(LICENCE_BLOCK_PREFIX)
        or line.startswith(ASSET_LICENCE_BLOCK_PREFIX)
        or line.startswith(CRATE_PREFIX)
        or line.startswith(ASSET_PREFIX)
        or line.startswith(NOT_SHIPPED_PREFIX)
        or bool(SECTION_RE.match(line))
    )

def parse_notices(text: str) -> Notices:
    out = Notices()
    lines = text.splitlines()
    i = 0
    while i < len(lines):
        line = lines[i]
        if line.startswith(CRATE_PREFIX):
            match = CRATE_RE.match(line)
            if match:
                out.crates.append(
                    (match["name"], match["version"], match["licence"].strip())
                )
        elif line.startswith(NOT_SHIPPED_PREFIX):
            match = NOT_SHIPPED_RE.match(line)
            if match:
                out.not_shipped.append(
                    (match["name"], match["version"], match["reason"].strip())
                )
        elif line.startswith(ASSET_PREFIX):
            fields: dict[str, str] = {}
            j = i + 1
            while j < len(lines):
                field = ASSET_FIELD_RE.match(lines[j])
                if not field:
                    break
                fields[field["key"]] = field["value"].strip()
                j += 1
            out.assets.append(
                Asset(
                    name=line[len(ASSET_PREFIX):].strip(),
                    licence=fields.get("licence", ""),
                    licence_file=fields.get("licence file", ""),
                    scope=fields.get("scope", ""),
                    files=[
                        f.strip()
                        for f in fields.get("files", "").split(",")
                        if f.strip()
                    ],
                )
            )
            i = j
            continue
        elif line.startswith(LICENCE_BLOCK_PREFIX):
            match = LICENCE_BLOCK_RE.match(line)
            if not match:
                i += 1
                continue
            text_lines: list[str] = []
            used_by = ""
            j = i + 1
            while j < len(lines) and not _ends_a_licence_block(lines[j]):
                if lines[j].startswith(USED_BY_PREFIX):
                    used_by = lines[j][len(USED_BY_PREFIX):].strip()
                else:
                    text_lines.append(lines[j])
                j += 1
            out.licence_blocks.append(
                (
                    match["name"],
                    match["id"],
                    used_by,
                    "\n".join(text_lines).strip("\n"),
                )
            )
            i = j
            continue
        elif line.startswith(ASSET_LICENCE_BLOCK_PREFIX):
            path = line[len(ASSET_LICENCE_BLOCK_PREFIX):].strip()
            if path.endswith("---"):
                path = path[: -len("---")].strip()
            text_lines: list[str] = []
            j = i + 1
            while j < len(lines) and not _ends_a_licence_block(lines[j]):
                text_lines.append(lines[j])
                j += 1
            out.asset_licences.append((path, "\n".join(text_lines).strip("\n")))
            i = j
            continue
        i += 1
    return out

def parse_cargo_tree(text: str) -> set[tuple[str, str]]:
    out: set[tuple[str, str]] = set()
    for raw in text.splitlines():
        line = raw.strip()
        if not line:
            continue
        line = line.split(" (", 1)[0]
        parts = line.rsplit(" ", 1)
        if len(parts) != 2:
            continue
        name, version = parts
        if not version.startswith("v"):
            continue
        out.add((name, version[1:]))
    return out
