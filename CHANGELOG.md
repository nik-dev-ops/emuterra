# Changelog

All notable changes to Emuterra are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- **Experimental macOS build**: `ci/package-macos.sh` makes `Emuterra.app` in a `.dmg` on a Mac.
- **Password in New session**: type it with the host. It is used for that host only and saved after the sign-in, in the keychain or the vault.

### Changed

- **Auth mode** is now called **Save password**: *Always save*, *Ask each time* or *Never save*. The values in the settings are the same.

### Fixed

- **Password sign-in with an empty SSH agent**: an agent that holds no keys, or cannot be opened, no longer ends the sign-in. The next method, such as the password, is tried.
- **macOS**: the terminal's scrollbar can be dragged. The window's resize edge covered it.
- **Touchpad**: a slow scroll moves the terminal. Its small steps were each rounded to nothing.
- **Transfers**: a transfer that ends with its connection is shown as cancelled. Its row could stay *running*.

## [0.1.0-rc3] - 2026-12-25

### Added

- **Close all** on the toolbar, in the **Terminal** menu and in a tab's menu
  closes every tab and leaves the window open; `emt close --all` does the same
  for session tabs.

### Changed

- Emuterra is now open source under the GNU General Public License, version 3 or
  later.
- The Settings page shows more settings at once. A description appears when the
  pointer rests on a row, or for all rows with **Help**.
- The Settings page has **OK** and **Cancel**; both close it.
- The terminal search bar has the look of the other floating panels.

### Fixed

- **Saved hosts everywhere.** Run on many hosts, tunnels, `emt run`, `emt exec`,
  `emt ssh` and the file commands reach a host that is saved only in Emuterra at
  its own address. Before, they knew only the hosts of the SSH config.
- `emt ssh`, `emt exec` and the file commands accept `user@host:port`.
- `emt run --group` and `--filter` use the folders and tags of the sidebar.
- The window is named **Emuterra** in the title bar, the taskbar and Alt-Tab. It
  carried the name of the first tab.
- The font preview on the Settings page uses the terminal's own background.

## [0.1.0-rc2] - 2026-12-25

The first public pre-release, for Windows and Linux.

### Added

- **Terminal:** GPU-drawn terminal with tabs, split panes, scrollback search,
  inline images, clickable links and syntax highlighting.
- **Hosts:** a session tree with folders, search, sorting and drag and drop;
  import from `~/.ssh/config`, PuTTY, Remote Desktop Manager, SecureCRT and CSV;
  session presets; export in seven formats.
- **Files:** a file manager with a local and a remote pane, a transfer queue that
  pauses and resumes, folder comparison and sync, and optional `sudo` for remote
  files.
- **Server keys:** view, add and remove the keys an account accepts, for one host
  or a whole folder. Paste a public key from the clipboard.
- **Key rotation:** install a new key and prove that it works before the old one is
  removed.
- **Passwords:** the system keychain, or an encrypted vault that can be remembered
  on this computer.
- **Tunnels, serial consoles, macros** and commands on many hosts at once.
- **Assistant:** optional command suggestions, and an MCP server for AI agents. An
  agent works only on the hosts you have open and asks about any other; an answer
  can hold once, while the agent is connected, or always for one kind of command on
  one host. Credentials recognised in the output are masked.
- **Command line:** every feature of the window is also an `emt` command.

### Known limits

- The Windows programs are not signed with a publisher certificate, so Windows may
  show a warning when you start the installer.
- The licence is an interim text.

[Unreleased]: https://github.com/nik-dev-ops/emuterra/compare/v0.1.0-rc3...HEAD
[0.1.0-rc3]: https://github.com/nik-dev-ops/emuterra/compare/v0.1.0-rc2...v0.1.0-rc3
[0.1.0-rc2]: https://github.com/nik-dev-ops/emuterra/releases/tag/v0.1.0-rc2
