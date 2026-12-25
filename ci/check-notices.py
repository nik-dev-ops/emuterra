#!/usr/bin/env python3
"""THIRD-PARTY-NOTICES.txt matches the dependency tree.

Usage: python ci/check-notices.py [--root DIR]
"""

from __future__ import annotations

import argparse
import pathlib
import sys
import tempfile

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

from notices_common import (
    SCOPE_SHIPPED,
    SCOPE_TEST,
    parse_notices,
    read_assets,
    read_lock,
    workspace_members,
)

NOTICES_NAME = "THIRD-PARTY-NOTICES.txt"
LOCK_NAME = "Cargo.lock"
ASSETS_TOML = "assets/NOTICES-assets.toml"

EXPECTED_ASSETS = {
    "DejaVu Sans Mono": SCOPE_SHIPPED,
    "Inter": SCOPE_SHIPPED,
    "Cascadia Mono": "repo",
    "Emuterra icon family": SCOPE_SHIPPED,
}

def licence_files_under_assets(root: pathlib.Path) -> set[str]:
    found: set[str] = set()
    assets = root / "assets"
    if not assets.is_dir():
        return found
    for path in assets.rglob("*"):
        if not path.is_file():
            continue
        name = path.name
        if "LICENSE" in name or "LICENCE" in name or name in ("COPYING", "NOTICE"):
            found.add(path.relative_to(root).as_posix())
    return found

def check(root: pathlib.Path) -> list[str]:
    findings: list[str] = []
    notices_path = root / NOTICES_NAME
    lock_path = root / LOCK_NAME
    assets_path = root / ASSETS_TOML

    if not notices_path.is_file():
        return [f"{NOTICES_NAME} does not exist"]
    if not lock_path.is_file():
        return [f"{LOCK_NAME} does not exist"]
    if not assets_path.is_file():
        return [f"{ASSETS_TOML} does not exist"]

    notices = parse_notices(notices_path.read_text(encoding="utf-8"))
    lock = read_lock(lock_path)
    own = workspace_members(root)

    listed = notices.crate_names
    appendix = notices.not_shipped_names
    for name, version in lock:
        if name in own:
            if (name, version) in listed:
                findings.append(
                    f"the project's own crate {name} {version} is listed as a third-party component"
                )
            continue
        in_listed = (name, version) in listed
        in_appendix = (name, version) in appendix
        if not in_listed and not in_appendix:
            findings.append(
                f"{name} {version} is in {LOCK_NAME} and in neither the notices nor the "
                "not-shipped appendix"
            )
        if in_listed and in_appendix:
            findings.append(
                f"{name} {version} is listed both as a third-party component and as not shipped"
            )
    for name, version in sorted(listed | appendix):
        if (name, version) not in set(lock):
            findings.append(
                f"{name} {version} is in the notices and not in {LOCK_NAME}"
            )

    assets = read_assets(assets_path)
    declared: dict[str, list[str]] = {}
    for asset in assets:
        declared.setdefault(asset.licence_file, []).append(asset.name)
        if not (root / asset.licence_file).is_file():
            findings.append(
                f"the licence file {asset.licence_file} of {asset.name} does not exist"
            )
        covered = asset.expanded_files(root)
        if not covered:
            findings.append(
                f"the licence file {asset.licence_file} covers no file that exists "
                f"(the asset is {asset.name})"
            )
    for licence_file in sorted(licence_files_under_assets(root)):
        if licence_file not in declared:
            findings.append(
                f"{licence_file} is a licence file under assets/ and no asset in "
                f"{ASSETS_TOML} declares it"
            )

    listed_assets = {asset.name: asset for asset in notices.assets}
    for asset in assets:
        in_notices = asset.name in listed_assets
        if asset.scope == SCOPE_TEST and in_notices:
            findings.append(
                f"{asset.name} is a test fixture and must not be in the notices file"
            )
        if asset.scope != SCOPE_TEST and not in_notices:
            findings.append(f"{asset.name} is not in the notices file")
        if in_notices and listed_assets[asset.name].scope != asset.scope:
            findings.append(
                f"{asset.name} has the scope {listed_assets[asset.name].scope} in the "
                f"notices file and {asset.scope} in {ASSETS_TOML}"
            )
    for name in sorted(listed_assets):
        if name not in {asset.name for asset in assets}:
            findings.append(f"the notices file lists the asset {name}, which {ASSETS_TOML} does not")

    licence_texts = dict(notices.asset_licences)
    for asset in assets:
        if asset.scope == SCOPE_TEST:
            continue
        path = asset.licence_file
        if path not in licence_texts:
            findings.append(
                f"the notices file does not carry the licence text of {asset.name} ({path})"
            )
            continue
        expected = (root / path).read_text(encoding="utf-8").strip("\n")
        if expected not in licence_texts[path]:
            findings.append(
                f"the licence text of {asset.name} in the notices file is not the text of {path}"
            )

    return findings

def staleness_warning(root: pathlib.Path) -> str | None:
    lock_path = root / LOCK_NAME
    notices_path = root / NOTICES_NAME
    if not lock_path.is_file() or not notices_path.is_file():
        return None
    if lock_path.stat().st_mtime > notices_path.stat().st_mtime:
        return f"{NOTICES_NAME} is older than {LOCK_NAME}: run `bash ci/notices.sh`"
    return None

def check_expected_assets(root: pathlib.Path) -> list[str]:
    findings: list[str] = []
    notices_path = root / NOTICES_NAME
    if not notices_path.is_file():
        return [f"{NOTICES_NAME} does not exist"]
    notices = parse_notices(notices_path.read_text(encoding="utf-8"))
    scopes = {asset.name: asset.scope for asset in notices.assets}
    for name, scope in EXPECTED_ASSETS.items():
        if name not in scopes:
            findings.append(f"the notices file does not list the asset {name}")
        elif scopes[name] != scope:
            findings.append(
                f"the asset {name} has the scope {scopes[name]} in the notices file "
                f"and {scope} in {ASSETS_TOML}"
            )
    return findings

LOCK = """\
version = 3

[[package]]
name = "alpha"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "0000000000000000000000000000000000000000000000000000000000000000"

[[package]]
name = "beta"
version = "2.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "0000000000000000000000000000000000000000000000000000000000000000"

[[package]]
name = "gamma"
version = "0.1.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "0000000000000000000000000000000000000000000000000000000000000000"
"""

ROOT_CARGO = """\
[workspace]
members = ["crates/own"]

[workspace.package]
edition = "2021"
version = "0.1.0"
license = "MIT"
"""

OWN_CARGO = """\
[package]
name = "own"
version = "0.1.0"
edition = "2021"
"""

ASSETS = """\
[[asset]]
name = "A Face"
licence = "MIT"
licence_file = "assets/fonts/AFace-LICENSE.txt"
scope = "shipped"
files = ["assets/fonts/AFace.ttf"]
"""

NOTICES_OK = """\
THIRD-PARTY NOTICES FOR EMUTERRA

crate: alpha 1.0.0 | MIT
crate: beta 2.0.0 | MIT

--- licence: MIT (MIT) ---
used by: alpha 1.0.0, beta 2.0.0

MIT Licence

Copyright (c) nobody

asset: A Face
  licence: MIT
  licence file: assets/fonts/AFace-LICENSE.txt
  scope: shipped
  files: assets/fonts/AFace.ttf

--- asset licence: assets/fonts/AFace-LICENSE.txt ---
MIT

not shipped: gamma 0.1.0 | an optional dependency that no feature selection of this project enables
"""

def make_tree(root: pathlib.Path) -> None:
    (root / "crates" / "own").mkdir(parents=True, exist_ok=True)
    (root / "assets" / "fonts").mkdir(parents=True, exist_ok=True)
    (root / "Cargo.toml").write_text(ROOT_CARGO, encoding="utf-8")
    (root / "crates" / "own" / "Cargo.toml").write_text(OWN_CARGO, encoding="utf-8")
    (root / LOCK_NAME).write_text(LOCK, encoding="utf-8")
    (root / ASSETS_TOML).write_text(ASSETS, encoding="utf-8")
    (root / "assets" / "fonts" / "AFace-LICENSE.txt").write_text("MIT\n", encoding="utf-8")
    (root / "assets" / "fonts" / "AFace.ttf").write_bytes(b"\x00\x01")
    (root / NOTICES_NAME).write_text(NOTICES_OK, encoding="utf-8")

def self_test(root: pathlib.Path) -> int:
    failures: list[str] = []

    def case(name: str, expect_findings: bool, mutate) -> None:
        with tempfile.TemporaryDirectory(prefix="notices-selftest-") as tmp:
            tree = pathlib.Path(tmp)
            make_tree(tree)
            mutate(tree)
            findings = check(tree)
            if expect_findings and not findings:
                failures.append(f"{name}: the check found nothing and had to find something")
            if not expect_findings and findings:
                failures.append(f"{name}: the check found {findings} and had to find nothing")

    case("a_clean_tree_is_clean", False, lambda tree: None)

    def drop_a_package(tree: pathlib.Path) -> None:
        path = tree / NOTICES_NAME
        path.write_text(
            path.read_text(encoding="utf-8").replace("crate: beta 2.0.0 | MIT\n", ""),
            encoding="utf-8",
        )

    case("a_package_missing_from_the_notices_fails", True, drop_a_package)

    def make_the_notices_older(tree: pathlib.Path) -> None:
        path = tree / NOTICES_NAME
        path.write_text(path.read_text(encoding="utf-8"), encoding="utf-8")
        lock = tree / LOCK_NAME
        lock.write_text(lock.read_text(encoding="utf-8"), encoding="utf-8")
        import os

        os.utime(path, (1_000_000, 1_000_000))
        os.utime(lock, (2_000_000, 2_000_000))

    with tempfile.TemporaryDirectory(prefix="notices-selftest-") as tmp:
        tree = pathlib.Path(tmp)
        make_tree(tree)
        make_the_notices_older(tree)
        if not staleness_warning(tree):
            failures.append(
                "a_notices_file_older_than_the_lock_warns: the warning was not there"
            )
        if check(tree):
            failures.append(
                "a_notices_file_older_than_the_lock_warns: the staleness is a warning "
                "and not a finding, and it was a finding"
            )

    def plant_an_undeclared_licence(tree: pathlib.Path) -> None:
        (tree / "assets" / "fonts" / "Stray-LICENSE.txt").write_text("MIT\n", encoding="utf-8")

    case("a_licence_file_covering_no_asset_fails", True, plant_an_undeclared_licence)

    def licence_covers_nothing(tree: pathlib.Path) -> None:
        (tree / "assets" / "fonts" / "AFace.ttf").unlink()

    case("a_licence_whose_asset_is_gone_fails", True, licence_covers_nothing)

    def the_test_fixture_is_shipped(tree: pathlib.Path) -> None:
        path = tree / ASSETS_TOML
        path.write_text(
            path.read_text(encoding="utf-8").replace('scope = "shipped"', 'scope = "test"'),
            encoding="utf-8",
        )

    case("a_test_fixture_must_not_be_in_the_notices", True, the_test_fixture_is_shipped)

    def drop_the_licence_text(tree: pathlib.Path) -> None:
        path = tree / NOTICES_NAME
        path.write_text(
            path.read_text(encoding="utf-8").replace(
                "--- asset licence: assets/fonts/AFace-LICENSE.txt ---\nMIT\n", ""
            ),
            encoding="utf-8",
        )

    case("a_missing_licence_text_fails", True, drop_the_licence_text)

    def list_the_project_own_crate(tree: pathlib.Path) -> None:
        path = tree / NOTICES_NAME
        path.write_text(
            path.read_text(encoding="utf-8").replace(
                "crate: alpha 1.0.0 | MIT", "crate: own 0.1.0 | MIT\ncrate: alpha 1.0.0 | MIT"
            ),
            encoding="utf-8",
        )

    case("the_project_own_crate_is_not_a_third_party_component", True, list_the_project_own_crate)

    real = check_expected_assets(root)
    if real:
        failures.append(f"the_fonts_and_icons_are_listed: {real}")

    if failures:
        for failure in failures:
            print(f"FAIL {failure}")
        print(f"SELFTEST failures {len(failures)}")
        return 1
    print("SELFTEST cases 9 failures 0")
    return 0

def main(argv: list[str]) -> int:
    parser = argparse.ArgumentParser(description="the third-party notices check")
    parser.add_argument("--root", default=".", help="the repository root")
    parser.add_argument("--self-test", action="store_true", help="prove the rules reject faults")
    args = parser.parse_args(argv)

    root = pathlib.Path(args.root).resolve()
    if args.self_test:
        return self_test(root)

    warning = staleness_warning(root)
    if warning:
        print(f"WARNING {warning}")
    findings = check(root) + check_expected_assets(root)
    if findings:
        for finding in findings:
            print(f"FINDING {finding}")
        print(f"FINDINGS {len(findings)}")
        return 1
    print("FINDINGS 0")
    return 0

if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
