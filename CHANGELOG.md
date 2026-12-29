# Changelog

All notable changes to Emuterra are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.1.0-rc4] - 2026-12-29

### Added

- **Experimental macOS build**: `ci/package-macos.sh` makes `Emuterra.app` in a `.dmg` on a Mac.
- **Password in New session**: type it with the host. It is used for that host only and saved after the sign-in, in the keychain or the vault.
- **Search in the sidebar**: the arrow and page keys move through the matches, and **Enter** opens the chosen one. The box also takes a whole `ssh user@host -p 2222` command and offers to save the host after the connection.
- **Command palette** in the **Tools** menu. It finds an action by each of its names, and menus show the keys of all actions that have one.
- **Several files at once** can be edited from a server.
- Text that is cut in a tab, a split pane header or on the Commands page is shown whole when the pointer rests on it.

### Changed

- `emt export` replaces an existing file only with `--force`. The window asks first.
- `emt edit` keeps your copy when a conflict question gets no answer. It discards the copy only when you answer *discard*.
- **Retry** repeats a transfer on the host it was made for, or says that the session is closed.
- **Save** in the offer after a connection stores the host and does not connect again.
- **Auth mode** is now called **Save password**: *Always save*, *Ask each time* or *Never save*. The values in the settings are the same.

### Fixed

- **Files on the wrong server**: editing, downloading, synchronising and file operations could reach the first host you had used in a window instead of the one shown. Each now stays with the session it was started from.
- **Lost edits**: a copy that could not be saved to the server is kept, and its path is shown. Open edits are saved once more when a tab or the window closes.
- **Lost files**:
  - A double-click download asks before it replaces a local file.
  - A move removes the originals only when all of them arrived. What was not copied is named.
  - *Synchronize* with removal keeps what the source holds as a symbolic link, and a file whose name differs only by letter case.
  - A folder copy set to skip existing files is refused when the destination cannot be read, instead of replacing them.
  - A folder that could not be read completely is reported as failed.
- **Terminal**: resizing or splitting no longer loses or reorders lines, also while a full-screen program runs and in local Windows shells, and the prompt stays in view. A saved cursor can be restored more than once.
- **Keys**: rotating a key keeps the old key file while another host, a folder or the SSH config still uses it. A connection lost during the write leaves `authorized_keys` on the server unchanged.
- **Questions over panels**: *Install key*, *Rotate key* and *Server keys* can ask for a password, a passphrase or a host key, and *Run on many hosts* for the vault. The question waited behind the panel.
- **Runs**: a run whose panel you close goes on, can be opened again, and says how it ended. *Run on many hosts* asks again when the hosts or the command change.
- **Closing**: the question before a tab, a window or the program closes says how many transfers it will cancel.
- **Reconnect**: `Esc`, a cancelled question, a refused host key and `exit` stop automatic reconnecting.
- **Macros** no longer play into an unrelated pane after a restart.
- **Paste** into several sessions asks about more than one line when any of them would run the lines at once.
- **Vault**: secrets saved by another running program are seen, and saving no longer fails after one.
- **Connections**: a host that does not answer no longer holds back the others. `user@name` reaches the saved host of that name.
- **Command line**: the connect timeout, `--timeout`, the number of sign-in attempts and the legacy algorithms of a host apply to every command, also through a jump host.
- **Transfers**: large queues and folders stay responsive. **Pause** and **Cancel** stop the bytes at once instead of after the piece being moved. A stopped SCP transfer times out, can be cancelled, and leaves no part file on the server.
- **Linux**: opening a serial port no longer crashes the program. The released packages of 0.1.0-rc3 have this fault.
- **Agent permissions**: two answers given at the same moment are both kept.
- **Look**: menus have thin frames and dark shadows in every theme; tabs, the Settings menu and dialogs follow the display scale; matched letters in the sidebar search are readable; the sort arrow in **Files** stands beside its column's name; Settings shows the window colours that are really drawn.
- **New key** starts with the kind of key that the setting `ssh.keygen_type` names.
- **Commands** and **Diagnostics** pages scroll to their last row.
- **Serbian**: the key panels are translated completely, and the name Emuterra is written one way.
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

[Unreleased]: https://github.com/nik-dev-ops/emuterra/compare/v0.1.0-rc4...HEAD
[0.1.0-rc4]: https://github.com/nik-dev-ops/emuterra/compare/v0.1.0-rc3...v0.1.0-rc4
[0.1.0-rc3]: https://github.com/nik-dev-ops/emuterra/compare/v0.1.0-rc2...v0.1.0-rc3
[0.1.0-rc2]: https://github.com/nik-dev-ops/emuterra/releases/tag/v0.1.0-rc2
