# The packages

What each release package contains. To install one, see [Install Emuterra](installing.md); to build them, see [Building](../contributing/building.md).

## Common contents

Every package holds two programs: `emuterra-gui` (the window) and `emt` (the command line), `.exe` on Windows. Each also carries `THIRD-PARTY-NOTICES.txt`.

## Windows

| Package | Contents and behaviour |
|---|---|
| `emuterra-<version>-setup.exe` | Installs for the current user, or for every user with `/ALLUSERS`. Both programs, notices, `README.txt`, an uninstaller, Start-menu entries (window and command line) and an **Apps & features** entry. The window's shortcut starts `emt launch`, which applies a staged [update](updating.md) first. |
| `emuterra-<version>-x64-portable.zip` | Both programs, notices, `README.txt` and `portable.flag`. |

## Linux

| Package | Contents and behaviour |
|---|---|
| `…-linux-x64.tar.gz` | Both programs, notices, `README.txt`, `emuterra.desktop` and `emuterra.svg`. |
| `…-linux-x64.deb` | Programs in `/usr/bin`, desktop entry in `/usr/share/applications`, icon in `/usr/share/icons/hicolor/scalable/apps`, notices and `README.txt` in `/usr/share/doc/emuterra`. |
| `…-linux-x64-portable.zip` | Both programs, notices, `README.txt` and `portable.flag`. |

## Portable copies

The file `portable.flag` beside the executables makes a copy portable. It then keeps the settings, bookmarks, presets, vault and layout under `data/` in its own folder. It never uses the operating system's credential store; saved passwords go into the vault (`data/config/vault.dat`).

See [a portable copy](configuration.md#a-portable-copy--everything-beside-the-program) for details.

## See also

- [Install Emuterra](installing.md)
- [Update Emuterra](updating.md)
