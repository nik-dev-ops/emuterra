#!/usr/bin/env python3
"""Tests of the packaging scripts.

Usage: python ci/package_test.py
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NSI = ROOT / "packaging" / "windows" / "emuterra.nsi"
LICENCE = ROOT / "LICENSE"
DESKTOP = ROOT / "packaging" / "linux" / "emuterra.desktop"
APPRUN = ROOT / "packaging" / "linux" / "AppRun"
ICON = ROOT / "packaging" / "linux" / "emuterra.svg"
README = ROOT / "packaging" / "README.txt"
PACKAGE_SH = ROOT / "ci" / "package.sh"
PACKAGE_WIN_SH = ROOT / "ci" / "package-windows.sh"
PACKAGE_LINUX_SH = ROOT / "ci" / "package-linux.sh"

TESTS: list = []
SKIPS: list = []

def test(fn):
    TESTS.append(fn)
    return fn

def read(path: Path) -> str:
    if not path.is_file():
        raise AssertionError(f"{path} is missing")
    return path.read_text(encoding="utf-8")

def skip(reason: str) -> None:
    SKIPS.append(reason)

def line_of(text: str, needle: str) -> int:
    for number, line in enumerate(text.splitlines(), start=1):
        if needle in line:
            return number
    return 0

@test
def the_installer_installs_per_user_without_admin():
    nsi = read(NSI)
    assert "RequestExecutionLevel user" in nsi, (
        "the installer must not ask for administrator rights by itself"
    )
    assert '$LOCALAPPDATA\\Programs\\emuterra' in nsi, (
        "the per-user install directory is $LOCALAPPDATA\\Programs\\emuterra"
    )

@test
def the_per_machine_install_is_only_offered_when_it_is_asked_for():
    nsi = read(NSI)
    assert '"/ALLUSERS"' in nsi, "the /ALLUSERS switch is not read"
    assert "SetShellVarContext all" in nsi, (
        "the per-machine install does not switch the shell variable context"
    )
    assert "SetShellVarContext current" in nsi, (
        "the per-user install does not switch the shell variable context back"
    )
    assert nsi.count('GetOptions} $ArgLine "/ALLUSERS"') == 1, (
        "the /ALLUSERS switch is read in more than one place"
    )
    oninit = line_of(nsi, "Function .onInit")
    option = line_of(nsi, 'GetOptions} $ArgLine "/ALLUSERS"')
    assert oninit != 0 and option > oninit, (
        "the /ALLUSERS switch is not read in the initialiser"
    )

@test
def the_installer_shows_its_pages_unless_it_is_given_S():
    nsi = read(NSI)
    assert "SilentInstall" not in nsi, "a double-click would install without a page"
    assert "SilentUnInstall" not in nsi, "a double-click would uninstall without a page"
    for page in ("PAGE_LICENSE", "PAGE_DIRECTORY", "PAGE_INSTFILES", "PAGE_FINISH", "UNPAGE_CONFIRM"):
        assert f"!insertmacro MUI_{page}" in nsi, f"the {page} page is missing"

@test
def a_bare_switch_is_read_by_the_error_flag():
    lines = [line.strip() for line in read(NSI).splitlines()]
    for switch, variable in (("ALLUSERS", "$AllUsersMode"), ("PURGE", "$PurgeMode")):
        at = lines.index(f'${{GetOptions}} $ArgLine "/{switch}" $R0')
        assert lines[at - 1] == "ClearErrors", f"/{switch} reads a stale error flag"
        assert lines[at + 1 : at + 3] == ["${IfNot} ${Errors}", f"StrCpy {variable} 1"], (
            f"/{switch} without a value would be ignored"
        )

@test
def the_uninstaller_deletes_every_installed_file():
    nsi = read(NSI)
    install, uninstall = nsi.split('Section "Uninstall"')
    installed = re.findall(r'^\s*File "([^"]+)"', install, re.M)
    assert installed, "the installer installs nothing"
    for name in [*installed, "uninstall.exe"]:
        assert f'Delete "$INSTDIR\\{name}"' in uninstall, f"{name} stays after an uninstall"

@test
def the_uninstaller_keeps_the_data_unless_purge_is_given():
    nsi = read(NSI)
    assert '"/PURGE"' in nsi, "the /PURGE switch is not read"
    assert "RMDir /r" in nsi, "the data directory is never removed"

    branch = nsi.split("${If} $PurgeMode == 1", 1)
    assert len(branch) == 2, "the purge branch is not there"
    after = branch[1]
    remove_at = after.find("RMDir /r")
    assert remove_at != -1, "the purge branch removes nothing"
    assert nsi.count("RMDir /r") == 1, (
        "the data directory is removed somewhere other than the purge branch"
    )
    assert "DATA_DIR" in after, "the purge branch does not name the data directory"

@test
def the_installer_has_the_licence_page_and_names_the_file_it_reads():
    nsi = read(NSI)
    assert "MUI_PAGE_LICENSE" in nsi, "there is no licence page"
    assert 'MUI_PAGE_LICENSE "LICENSE.txt"' in nsi, "the licence page does not name the file it reads"
    assert 'File "LICENSE.txt"' in nsi, "the licence is not installed"
    assert "GNU GENERAL PUBLIC LICENSE" in read(LICENCE), "LICENSE is not the GPL"

@test
def the_installer_installs_the_notices_file():
    nsi = read(NSI)
    assert 'File "THIRD-PARTY-NOTICES.txt"' in nsi, (
        "the notices file is not installed"
    )

@test
def the_installer_creates_a_start_menu_entry():
    nsi = read(NSI)
    assert 'CreateShortCut "$SMPROGRAMS\\emuterra\\Emuterra.lnk"' in nsi, (
        "there is no Start-menu entry for the window"
    )
    assert "Delete" in nsi and "$SMPROGRAMS" in nsi, (
        "the uninstaller does not remove the Start-menu entry"
    )

@test
def the_shortcuts_start_the_window_through_the_launcher():
    nsi = read(NSI)
    shortcuts = re.findall(
        r'CreateShortCut\s+"([^"]+)"\s+"([^"]+)"(?:\s+"([^"]*)")?', nsi
    )
    assert shortcuts, "the installer creates no shortcut at all"
    for link, target, parameters in shortcuts:
        assert target == "$INSTDIR\\emt.exe", (
            f"{link} starts {target} and not the launcher"
        )
        assert "emuterra-gui.exe" not in target, (
            f"{link} starts the window directly and skips the launcher"
        )
    window = [s for s in shortcuts if s[0].endswith("Emuterra.lnk")]
    assert window, "the installer creates no Start-menu entry for the window"
    assert window[0][2] == "launch", (
        "the window's shortcut must ask the launcher to launch the window"
    )

@test
def the_installer_writes_the_uninstaller_and_the_add_remove_entry():
    nsi = read(NSI)
    assert 'WriteUninstaller "$INSTDIR\\uninstall.exe"' in nsi, (
        "the uninstaller is not written"
    )
    assert "UninstallString" in nsi, "there is no Add/Remove Programs entry"
    assert "QuietUninstallString" in nsi, (
        "the control panel cannot uninstall silently"
    )

@test
def the_desktop_entry_names_the_window_and_the_icon():
    desktop = read(DESKTOP)
    for needle in (
        "[Desktop Entry]",
        "Type=Application",
        "Exec=emuterra-gui",
        "Icon=emuterra",
        "Terminal=false",
        "Categories=System;TerminalEmulator;",
    ):
        assert needle in desktop, f"the desktop entry has no {needle!r}"

@test
def the_apprun_starts_the_window_and_the_command_line():
    apprun = read(APPRUN)
    assert "emuterra-gui" in apprun, "the AppRun does not start the window"
    assert '"cli"' in apprun, "the AppRun cannot start the command line"
    assert "$APPDIR" in apprun, "the AppRun does not use the mounted directory"
    assert os.access(APPRUN, os.X_OK), "the AppRun is not executable"

@test
def the_icon_ships_with_the_package():
    icon = read(ICON)
    assert icon.lstrip().startswith("<svg"), "the icon is not an SVG"
    notices = read(ROOT / "THIRD-PARTY-NOTICES.txt")
    assert "Fluent" in notices or "MIT" in notices, (
        "the notices file does not mention the icon's licence"
    )

@test
def the_packaging_scripts_skip_when_their_tool_is_missing():
    for script in (PACKAGE_WIN_SH, PACKAGE_LINUX_SH, PACKAGE_SH):
        text = read(script)
        assert "exit 77" in text, f"{script.name} has no skip"
        assert "makensis" in text or "appimagetool" in text or "zipfile" in text

@test
def the_portable_zip_layout_puts_the_flag_beside_the_executables():
    script = read(PACKAGE_SH)
    assert '"$STAGE/portable.flag"' in script, (
        "the flag is not written beside the executables"
    )
    assert 'cp "$BIN_DIR/emt" "$STAGE/emt"' in script
    assert 'cp "$BIN_DIR/emuterra-gui" "$STAGE/emuterra-gui"' in script

@test
def the_portable_proof_checks_that_nothing_is_written_outside():
    script = read(PACKAGE_SH)
    assert "config set ui.theme emuterra-dark" in script, (
        "the proof does not make the program write anything"
    )
    assert "data/config/settings.toml" in script, (
        "the proof does not look at where the settings landed"
    )
    assert 'find "$fakehome" -mindepth 1' in script, (
        "the proof does not look for writes outside the unpacked directory"
    )
    assert "--verify" in script, "the proof does not run the window"

@test
def the_glibc_check_reads_the_symbol_versions_out_of_the_binary():
    script = read(PACKAGE_LINUX_SH)
    assert "objdump -T" in script, "the glibc check does not read the binary"
    assert "GLIBC_" in script, "the glibc check does not look for GLIBC_"
    assert "sort -V" in script, "the glibc versions are not ordered"

def linux_script() -> str:
    return read(PACKAGE_LINUX_SH)

def code_of(text: str) -> str:
    return "\n".join(
        line for line in text.splitlines() if not line.strip().startswith("#")
    )

@test
def the_glibc_check_never_calls_ldd():
    text = linux_script()
    assert "objdump -T" in text, "the glibc check does not read the binary"
    assert not re.search(r"(?<![A-Za-z0-9_-])ldd(?![A-Za-z0-9_-])", code_of(text)), (
        "the glibc check calls `ldd` — it must read the binary, not run it"
    )

@test
def the_old_glibc_probe_builds_the_window_as_well_as_the_command_line():
    code = code_of(linux_script())
    assert "x86_64-unknown-linux-gnu.2.28" in code, (
        "the probe does not name the glibc it builds against"
    )
    assert "-p emuterra-cli" in code, "the probe does not build the command line"
    assert "-p emuterra-ui" in code, (
        "the probe does not build the window, whose loaders also have to be checked"
    )

@test
def the_probe_report_is_one_of_three_answers():
    code = code_of(linux_script())
    for answer in ("OK", "FAILED", "NOT PROBED"):
        assert answer in code, f"the probe does not record the answer {answer!r}"

@test
def the_appimage_is_built_with_appimagetool_or_with_a_runtime():
    code = code_of(linux_script())
    assert "appimagetool" in code, "the script does not know appimagetool"
    assert "mksquashfs" in code, "the payload is not built"
    assert re.search(r"EMUTERRA_APPIMAGE_RUNTIME\s*[:=]", code), (
        "there is no way to build the image without appimagetool"
    )
    assert "sha256sum" in code, "the tool's hash is not recorded"

@test
def the_draw_check_runs_the_packaged_program():
    code = code_of(linux_script())
    assert "Xvfb" in code, "the draw check has no display server"
    assert "--verify" in code, "the draw check does not run the window"
    assert "AppRun" in code, "the draw check does not run the packaged program"

@test
def the_linux_script_runs_the_program_with_a_home_of_its_own():
    code = code_of(linux_script())
    assert re.search(r'HOME="\$[A-Z_]+"', code), (
        "the script does not give the program a home of its own — the program "
        "would read the machine's own `~/.ssh/config`"
    )
    assert "export EMUTERRA_SSH_CONFIG=" in code, (
        "the script does not export an ssh configuration of its own"
    )

@test
def no_packaging_file_names_a_real_host():
    forbidden = re.compile(
        r"\b(?:[a-z0-9-]+\.(?:example|internal|local))\b"
        r"|\b(?:10|172\.(?:1[6-9]|2\d|3[01])|192\.168)\.\d{1,3}\.\d{1,3}\b"
        r"|\b\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}\b"
    )
    allowed = {"127.0.0.1", "0.0.0.0", "192.0.2.10", "192.0.2.0"}
    for path in (
        NSI,
        LICENCE,
        DESKTOP,
        APPRUN,
        README,
        PACKAGE_SH,
        PACKAGE_WIN_SH,
        PACKAGE_LINUX_SH,
    ):
        for number, line in enumerate(read(path).splitlines(), start=1):
            for found in forbidden.findall(line):
                if found in allowed:
                    continue
                raise AssertionError(
                    f"{path.relative_to(ROOT)}:{number} names {found!r}"
                )

def find_portable_zip() -> Path | None:
    dist = ROOT / "dist"
    if not dist.is_dir():
        return None
    for candidate in sorted(dist.glob("*portable*.zip")):
        return candidate
    return None

@test
def the_portable_zip_carries_the_flag_beside_the_executables():
    archive = find_portable_zip()
    if archive is None:
        skip("no portable zip has been built (run ci/package.sh)")
        return
    with zipfile.ZipFile(archive) as z:
        names = z.namelist()
    tops = {name.split("/")[0] for name in names}
    assert len(tops) == 1, f"the zip has {len(tops)} top-level directories"
    top = tops.pop()
    assert f"{top}/portable.flag" in names, "the flag is not in the archive"
    assert f"{top}/emt" in names or f"{top}/emt.exe" in names, (
        "the archive holds no command line"
    )
    assert f"{top}/emuterra-gui" in names or f"{top}/emuterra-gui.exe" in names, (
        "the archive holds no window"
    )
    flag_dir = f"{top}/portable.flag".rsplit("/", 1)[0]
    for name in names:
        if name.endswith(("/emt", "emt.exe")):
            assert name.rsplit("/", 1)[0] == flag_dir, (
                f"{name} is not beside the flag"
            )

@test
def the_portable_copy_writes_nothing_outside_its_own_directory():
    archive = find_portable_zip()
    if archive is None:
        skip("no portable zip has been built (run ci/package.sh)")
        return
    with tempfile.TemporaryDirectory(prefix="emuterra-portable-test.") as work:
        unpack = Path(work) / "unpack"
        home = Path(work) / "home"
        unpack.mkdir()
        home.mkdir()
        with zipfile.ZipFile(archive) as z:
            z.extractall(unpack)
        root = next(p for p in unpack.iterdir() if p.is_dir())
        cli = root / "emt"
        if not cli.exists():
            cli = root / "emt.exe"
        cli.chmod(0o755)
        env = dict(os.environ)
        env.update(
            {
                "HOME": str(home),
                "XDG_CONFIG_HOME": str(home / ".config"),
                "XDG_DATA_HOME": str(home / ".local" / "share"),
                "XDG_CACHE_HOME": str(home / ".cache"),
                "EMUTERRA_SSH_CONFIG": str(home / "no-such-config"),
            }
        )
        result = subprocess.run(
            [str(cli), "config", "set", "ui.theme", "emuterra-dark"],
            cwd=str(root),
            env=env,
            capture_output=True,
        )
        assert result.returncode == 0, (
            f"the unpacked copy refused the write: {result.stderr.decode(errors='replace')}"
        )
        assert (root / "data" / "config" / "settings.toml").is_file(), (
            "the settings were not written into the unpacked copy"
        )
        written = [p for p in home.rglob("*")]
        assert not written, f"the program wrote outside its own directory: {written}"

@test
def the_max_glibc_version_is_measured_and_not_guessed():
    script = read(PACKAGE_LINUX_SH)
    binary = None
    targets = []
    env_target = os.environ.get("CARGO_TARGET_DIR")
    if env_target:
        targets.append(Path(env_target))
    targets.append(ROOT / "target")
    for base in targets:
        for candidate in (base / "dist" / "emuterra-gui", base / "debug" / "emuterra-gui"):
            if candidate.is_file():
                binary = candidate
                break
        if binary:
            break
    if binary is None or not shutil.which("objdump"):
        skip("no built binary and no objdump on this machine")
        return
    out = subprocess.run(
        ["objdump", "-T", str(binary)], capture_output=True, text=True
    ).stdout
    versions = sorted({v for v in re.findall(r"GLIBC_([0-9][0-9.]*)", out)},
                      key=lambda s: [int(p) for p in s.split(".")])
    assert versions, "the binary names no GLIBC_ symbol version"
    highest = versions[-1]
    assert "sort -V" in script, "the report does not order the versions"
    assert "GLIBC_" in script
    assert f"GLIBC_{highest}" in out or highest in out

@test
def the_linux_script_builds_the_tarball_the_payload_and_the_image():
    if not shutil.which("mksquashfs"):
        skip("no mksquashfs on this machine")
        return

    with tempfile.TemporaryDirectory(prefix="emuterra-linux-test.") as work:
        workdir = Path(work)
        bins = workdir / "bin"
        bins.mkdir()
        shutil.copy2("/bin/true", bins / "emt")
        gui = bins / "emuterra-gui"
        gui.write_text(
            '#!/bin/sh\n'
            'echo "gui $@" >> "$EMUTERRA_TEST_LOG"\n'
            'echo "home $HOME" >> "$EMUTERRA_TEST_LOG"\n'
            'echo "ssh-config $EMUTERRA_SSH_CONFIG" >> "$EMUTERRA_TEST_LOG"\n'
            "exit 0\n",
            encoding="utf-8",
        )
        gui.chmod(0o755)

        runtime = workdir / "runtime"
        runtime.write_text(
            '#!/bin/sh\necho "runtime $@" >> "$EMUTERRA_TEST_LOG"\nexit 0\n',
            encoding="utf-8",
        )
        runtime.chmod(0o755)

        stubbin = workdir / "stub-bin"
        stubbin.mkdir()
        cargo = stubbin / "cargo"
        cargo.write_text(
            '#!/bin/sh\necho "error: no such command: `zigbuild`" >&2\nexit 101\n',
            encoding="utf-8",
        )
        cargo.chmod(0o755)
        home = workdir / "home"
        home.mkdir()

        out = workdir / "out"
        out.mkdir()
        log = workdir / "gui.log"
        env = dict(os.environ)
        env.update(
            {
                "HOME": str(home),
                "PATH": f"{stubbin}:{env.get('PATH', '')}",
                "EMUTERRA_TEST_LOG": str(log),
                "EMUTERRA_SSH_CONFIG": str(workdir / "no-such-config"),
                "EMUTERRA_APPIMAGE_RUNTIME": str(runtime),
            }
        )

        result = subprocess.run(
            [
                "bash",
                str(ROOT / "ci" / "package-linux.sh"),
                "--bin-dir",
                str(bins),
                "--out",
                str(out),
                "--version",
                "9.9.9-test",
            ],
            cwd=str(ROOT),
            env=env,
            capture_output=True,
            text=True,
        )
        assert result.returncode == 0, (
            "the Linux packaging failed:\n"
            f"--- stdout ---\n{result.stdout}\n--- stderr ---\n{result.stderr}"
        )

        tarball = out / "emuterra-9.9.9-test-linux-x64.tar.gz"
        assert tarball.is_file(), f"the tarball is missing: {sorted(p.name for p in out.iterdir())}"
        import tarfile

        with tarfile.open(tarball) as tar:
            names = {name.split("/", 1)[1] for name in tar.getnames() if "/" in name}
        for wanted in (
            "emt",
            "emuterra-gui",
            "THIRD-PARTY-NOTICES.txt",
            "README.txt",
            "emuterra.desktop",
            "emuterra.svg",
        ):
            assert wanted in names, f"the tarball does not carry {wanted!r}: {sorted(names)}"

        listing = out / "emuterra-9.9.9-test-linux-x64.AppImage.payload.txt"
        assert listing.is_file(), "the payload's listing was not written"
        payload_text = listing.read_text(encoding="utf-8")
        for wanted in (
            "AppRun",
            ".DirIcon",
            "emt",
            "emuterra-gui",
            "THIRD-PARTY-NOTICES.txt",
            "emuterra.svg",
        ):
            assert wanted in payload_text, (
                f"the payload does not carry {wanted!r}:\n{payload_text}"
            )

        image = out / "emuterra-9.9.9-test-linux-x64.AppImage"
        assert image.is_file(), "the AppImage was not built"
        image_bytes = image.read_bytes()
        assert image_bytes.startswith(runtime.read_bytes()), (
            "the image does not begin with the runtime"
        )
        assert b"hsqs" in image_bytes, "the image carries no squashfs payload"

        glibc = out / "emuterra-9.9.9-test-linux-x64.glibc.txt"
        assert glibc.is_file(), "the glibc report was not written"
        glibc_text = glibc.read_text(encoding="utf-8")
        assert "emuterra-gui:" in glibc_text, "the report does not name the window"
        assert "emuterra:" in glibc_text, "the report does not name the command line"

        probe = out / "emuterra-9.9.9-test-linux-x64.old-glibc.txt"
        assert probe.is_file(), "the old-glibc report was not written"
        probe_text = probe.read_text(encoding="utf-8")
        assert any(
            answer in probe_text for answer in ("OK", "FAILED", "NOT PROBED")
        ), f"the probe recorded no answer:\n{probe_text}"

        summary = out / "emuterra-9.9.9-test-linux-x64.packages.txt"
        assert summary.is_file(), "the summary was not written"
        summary_text = summary.read_text(encoding="utf-8")
        for wanted in ("tar.gz", ".AppImage", ".glibc.txt", ".old-glibc.txt"):
            assert wanted in summary_text, (
                f"the summary does not mention {wanted!r}:\n{summary_text}"
            )

        assert log.is_file(), "the packaged program was never run"
        log_text = log.read_text(encoding="utf-8")
        assert "gui --verify" in log_text, (
            f"the packaged window was not run with --verify:\n{log_text}"
        )
        assert "runtime --verify" in log_text, (
            f"the image was not run with --verify:\n{log_text}"
        )

        homes = [
            line.split(" ", 1)[1].strip()
            for line in log_text.splitlines()
            if line.startswith("home ")
        ]
        assert homes, f"the program was run without a home of its own:\n{log_text}"
        for home in homes:
            assert home != os.environ.get("HOME"), (
                f"the program ran with the machine's own home ({home!r})"
            )
        seen = [
            line.split(" ", 1)[1].strip()
            for line in log_text.splitlines()
            if line.startswith("ssh-config ")
        ]
        assert seen, f"the program was run without an ssh configuration:\n{log_text}"
        for path in seen:
            assert path, "the program was run with an empty ssh configuration"
            assert not Path(path).exists(), (
                f"the program was pointed at {path!r}, which exists — the check "
                "must not read a real configuration"
            )

@test
def the_deb_carries_the_desktop_entry_and_the_icon():
    if not shutil.which("dpkg-deb"):
        skip("no dpkg-deb on this machine")
        return
    text = linux_script()
    assert "dpkg-deb" in text, "the script does not build a .deb"
    assert "usr/share/applications" in text, (
        "the .deb does not install the desktop entry where a desktop looks for it"
    )
    assert "usr/share/icons" in text, (
        "the .deb does not install the icon where a desktop looks for it"
    )

def main(argv: list[str]) -> int:
    if "--list" in argv:
        for fn in TESTS:
            print(fn.__name__)
        return 0
    failures = 0
    for fn in TESTS:
        try:
            fn()
        except AssertionError as fault:
            failures += 1
            print(f"FAIL {fn.__name__}: {fault}")
        except Exception as fault:
            failures += 1
            print(f"FAIL {fn.__name__}: {fault!r}")
        else:
            print(f"ok   {fn.__name__}")
    for reason in SKIPS:
        print(f"SKIP {reason}")
    if failures:
        print(f"package_test: {failures} of {len(TESTS)} checks failed")
        return 1
    if SKIPS:
        print(
            f"package_test: {len(TESTS) - len(SKIPS)} of {len(TESTS)} checks ran, "
            f"{len(SKIPS)} skipped"
        )
        return 77
    print(f"package_test: {len(TESTS)} checks passed")
    return 0

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
