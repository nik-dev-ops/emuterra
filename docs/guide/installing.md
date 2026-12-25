# Install Emuterra

This page covers installing a released package on Windows or Linux, verifying it, and removing it.
For what each package holds, see [The packages](packages.md). To build from source, see [Building](../contributing/building.md).

## What a release contains

| File | What it is |
|---|---|
| `emuterra-<version>-setup.exe` | Windows installer |
| `emuterra-<version>-x64-portable.zip` | Windows portable copy |
| `emuterra-<version>-linux-x64.deb` | Linux, Debian package |
| `emuterra-<version>-linux-x64.tar.gz` | Linux archive with desktop entry and icon |
| `emuterra-<version>-linux-x64-portable.zip` | Linux portable copy |
| `SHA256SUMS`, `SHA256SUMS.minisig` | checksums and their signature |
| `manifest.json` | the [update](updating.md) manifest |
| `LICENSE.txt`, `THIRD-PARTY-NOTICES.txt` | licence and third-party notices |
| `sbom/` | CycloneDX software bill of materials, when the release has one |

## Before you install

The Linux packages are built on Debian 12, so they run on distributions with glibc 2.36 or newer.

Verify the download. `SHA256SUMS` is signed with [minisign](https://jedisct1.github.io/minisign/); the public key is [`packaging/minisign.pub`](../../packaging/minisign.pub).

```sh
minisign -Vm SHA256SUMS -P RWQf7puudMSzIIXqUIbRO/P7UqAHND2Bku/X0zhVEOGPCz6xBJIF8j8e
sha256sum -c SHA256SUMS
```

Every line must say `OK`. A `FAILED` line means the file is not the one that was released.

The Windows executables are Authenticode-signed only when the release was built with a certificate. Otherwise, Windows may warn you before running them.

## Windows

### Use the installer

```bat
emuterra-<version>-setup.exe
```

The installer shows the licence, lets you choose the folder, and offers to start Emuterra at the end. By default it installs for you only, into `%LOCALAPPDATA%\Programs\emuterra`, and needs no administrator rights.

It adds both programs, Start-menu entries and an entry under **Apps & features**.

| Switch | Effect |
|---|---|
| `/S` | Install without any window; this accepts the licence |
| `/ALLUSERS` | Install for every user, into `%ProgramFiles%\emuterra`; start it from an administrator prompt |
| `/D=<folder>` | Install into this folder; must be the last switch, without quotes |

### Use the portable zip

Unpack `emuterra-<version>-x64-portable.zip` anywhere, then run `emuterra-gui.exe` or `emt.exe`.
The included `portable.flag` keeps all data in `data\` inside that folder. A portable copy installs nothing and does not use the credential store.

## Linux

### Use the Debian package

```sh
sudo dpkg -i emuterra-<version>-linux-x64.deb
emt --version
```

### Use the archive or the portable zip

Unpack and run in place. The portable zip keeps its data in `data/` beside the programs. The `tar.gz` is not portable and uses `~/.config/emuterra/`.

```sh
tar -xzf emuterra-<version>-linux-x64.tar.gz
./emuterra-<version>-linux-x64/emuterra-gui
```

To add the window to your application menu:

```sh
cd emuterra-<version>-linux-x64
install -Dm755 emuterra-gui ~/.local/bin/emuterra-gui
install -Dm644 emuterra.desktop ~/.local/share/applications/emuterra.desktop
install -Dm644 emuterra.svg ~/.local/share/icons/hicolor/scalable/apps/emuterra.svg
```

## Uninstall

| Installed as | Remove the program | Remove your data |
|---|---|---|
| Windows installer | **Apps & features** or `uninstall.exe` | delete `%APPDATA%\emuterra` and `%LOCALAPPDATA%\emuterra` |
| Portable (either system) | delete the folder | the folder holds the data |
| `.deb` | `sudo dpkg -r emuterra` | see below |
| `tar.gz` | delete the folder | see below |

The Windows uninstaller removes the programs, the shortcuts and the **Apps & features** entry. Files you added to the install folder stay. `uninstall.exe /S` runs without a window, and `uninstall.exe /PURGE` also deletes `%APPDATA%\emuterra` with your settings, bookmarks and vault.

On Linux, remove your data with:

```sh
rm -rf ~/.config/emuterra ~/.local/share/emuterra ~/.cache/emuterra
```

Without `/PURGE`, uninstalling keeps your settings, bookmarks and vault. It never removes `~/.ssh/config` or `~/.ssh/known_hosts`.

## Checking a release yourself

From a source checkout, one script verifies checksums, notices, SBOM, manifest and each package it can run:

```sh
bash ci/verify-release.sh --dist dist --version <version>
```

It exits `0` when every check passes, and `77` when a check is skipped because a tool is missing.

## See also

- [The packages](packages.md)
- [Update Emuterra](updating.md)
- [Configuration: a portable copy](configuration.md#a-portable-copy--everything-beside-the-program)
