# Configuration

Emuterra keeps its settings in `settings.toml`, which you edit in the window, with `emt config`, or by hand. This page shows where the files are and how the main settings behave. Every key, with its type, default and range, is in the [settings reference](settings-reference.md).

## Where the files are

| File | Windows | Linux |
|---|---|---|
| `settings.toml`, `bookmarks.toml`, `presets.toml`, `themes.toml`, `tunnels.toml`, `vault.dat`, `ai.toml`, `logs/` | `%APPDATA%\emuterra\` | `$XDG_CONFIG_HOME/emuterra/` (`~/.config/emuterra/`) |
| `layout.toml`, `window.toml`, `updates/` | `%APPDATA%\emuterra\` | `$XDG_DATA_HOME/emuterra/` (`~/.local/share/emuterra/`) |
| Cache, transfer journal | `%LOCALAPPDATA%\emuterra\` | `~/.cache/emuterra/` |
| SSH config | `%USERPROFILE%\.ssh\config` | `~/.ssh/config` |

To use another settings file, pass `--config`:

```sh
emt --config /tmp/mine.toml config list
```

The files in the data directory record what the program does, such as window layout and update checks. You do not need to edit them.

## A portable copy — everything beside the program

To make a copy portable, put an empty file named `portable.flag` next to the program (`emt.exe` on Windows, `emt` on Linux). The copy then keeps its files under `data/` in the program's directory. The portable zip already contains the flag; see [packages](packages.md).

| Files | Portable location |
|---|---|
| `settings.toml`, `bookmarks.toml`, `presets.toml`, `themes.toml`, `tunnels.toml`, `vault.dat`, `ai.toml`, `logs/`, syntax definitions, shell-integration scripts | `<program>/data/config/` |
| `layout.toml`, `updates/` | `<program>/data/data/` |
| Cache, transfer journal | `<program>/data/cache/` |
| IPC socket and single-instance lock | `<program>/data/runtime/` |

- A portable copy never uses the operating system's credential store. Passwords go to `data/config/vault.dat`, whatever `secrets.backend` says. The status strip says so.
- To skip the master-password prompt on a computer you trust, use [Remember on this computer](cli/keys-and-secrets.md#remember-the-master-password-on-this-computer--vault-remember-vault-forget). The saved copy works only for your user on that computer.
- A portable copy can run at the same time as an installed one.

> **Note:** `~/.ssh/config` and `known_hosts` still come from your home directory. A host key that you choose to remember is written to the computer you are using, not to the portable copy.

## Change a value

```sh
emt config get ui.theme
emt config set ui.theme solarized
emt config list            # every key with its current value
emt config dump-schema     # every key with type, default and range
```

You can also edit the file. It is TOML, with a `schema` line and one table per section:

```toml
schema = 1

[terminal]
cursor_blink = false
font_size = 11.0

[ui]
sidebar_width = 320
theme = "solarized"
```

Emuterra writes the file atomically, readable only by you, and under a lock, so the window and the command line can write at the same time. `general.lock_wait_ms` (default 5000) sets how long a writer waits. `general.lock_stale_ms` (default 30000) sets when an abandoned lock is taken over.

A running window picks up `emt config set` within a second for `ui.theme`, `terminal.font_size`, `ui.language`, `ui.font_weights`, `update.url`, `update.channel` and `update.check`.

## Use the Settings page

Open **Settings → Preferences…** or the toolbar's **Settings** button. The page opens as a tab and edits the same `settings.toml`. The terminals behind it keep running and receive no input while the page is shown.

![The Settings page with the Terminal section open](../images/settings.png)

| Section | Holds |
|---|---|
| **General** | Language, startup, updates, logs and privacy |
| **Appearance** | Theme, interface, motion, sidebar and tree, window colours |
| **Terminal** | Text, cursor, colours, syntax highlighting, scrollback, bell, behaviour |
| **Mouse & clipboard** | Selection, mouse, clipboard, links |
| **Keyboard** | Shortcuts and keyboard behaviour |
| **Shell & sessions** | Shell, bookmarks, macros, serial, parallel execution, export |
| **SSH** | Connection, authentication, compatibility, credentials |
| **File transfer** | File browser, queue, performance, reliability, verification |
| **Tunnels** | Tunnels and reconnection |
| **AI** | Profile, budget, retry, MCP |
| **Search & filter** | Search and filter |
| **Advanced** | Rendering, limits, interface metrics, command line, images |

To list one section from the shell:

```sh
emt config list --section ssh
emt config list --section "file transfer"
```

An unknown section name exits with code 2 and lists the valid names.

### Read what a setting does

Rest the pointer on a row to read its description, or choose **Help** at the top right to show every description on the page. Settings that decide what an AI agent may do always show theirs.

### Save or discard changes

- **OK** writes the changes and closes the tab. **Cancel** discards them and closes the tab.
- If you close the tab or switch away, pending changes are kept until you reopen the page.
- A number outside what the field allows stays in the field, with a message such as *A number, 4 to 96*.
- A changed row has a reset icon and shows its default.
- A new font size applies to open terminals immediately. A change to `terminal.font_family`, `ui.font_family` or `terminal.font_fallback` applies at the next start.

### Keyboard use

| Key | Action |
|---|---|
| `Tab`, `Shift+Tab` | Move between the search field, rows and buttons |
| `Left`, `Right` | Change section; in a field, move the caret |
| `Space`, `Enter` | Step a choice, edit a field, or press a button |
| `Esc` | Abandon a field edit |
| `Up`, `Down` | Select a search result |
| `Ctrl+Tab` | Leave the page |

The search field finds a setting by name, description or key. `Enter` jumps to the selected result.

**Settings → Show technical names** adds each key to its row. **Copy key** copies the focused setting's key for use with `emt config get`.

### Choose a colour

Click a colour swatch or value to open the picker. Use the hue band, the saturation and brightness square, or the hex field (`#rgb` or `#rrggbb`). **OK** adds the colour to your pending changes. **Reset** restores the default, such as the theme's or palette's colour.

`ui.quick_connect_bg`, `ui.tab_bar_bg`, `ui.tab_inactive_bg` and `ui.status_bar_bg` are accepted but currently have no effect.

## What happens to a bad value

| Input | Result | Exit code |
|---|---|---|
| Unknown key | `unknown setting … — see: emt config list`; nothing is written | 8 |
| Wrong type, such as `terminal.font_size abc` | ``must be float, got abc``; nothing is written | 8 |
| Value outside a fixed list, such as `ui.theme chartreuse` | Refused, with the allowed values; nothing is written | 8 |
| Number out of range, such as `terminal.font_size 900` | Refused, with the allowed range; nothing is written | 8 |
| Invalid key binding | Refused; nothing is written | 8 |
| Invalid colour | Refused; use `#rgb`, `#rrggbb`, or empty to inherit | 8 |

A number out of range that is already in `settings.toml` is not refused at load. The nearest limit is used and a warning says so.

## When settings.toml cannot be read

- **Syntax error:** the window starts with default settings and says so.
- **One value of the wrong type:** that setting uses its default, and the other settings apply. The notice names the key, the expected and actual types, and the line, but not the value. `emt config get` writes this warning to standard error; `--quiet` hides it.
- **Saving from the Settings page over an unreadable file:** the old file is first copied to `settings.toml.broken-<YYYYMMDD-HHMMSS>`.
- **`emt config set` on an unreadable file:** it exits with code 8 and leaves the file unchanged.
- **Read-only configuration directory:** the page shows *Cannot save settings: <dir> is not writable*, and your changes stay pending.

An unreadable `window.toml`, `tunnels.toml` or macro file is renamed to `<file>.bad-<time>`. For `bookmarks.toml`, see [when bookmarks.toml cannot be read](managing-hosts.md#when-bookmarkstoml-cannot-be-read).

## Key bindings

Every shortcut is a `*_key` setting. `emt keybinds list` shows them all.

A binding is one or two steps separated by a space. Two steps form a chord: `ctrl+k t` means `ctrl+k`, then `t`. Each step is any of `ctrl`, `shift`, `alt` plus exactly one key.

- A key is one character or a named key: `f1` to `f12`, `home`, `end`, `delete`, `backspace`, `insert`, `pageup`, `pagedown`, `up`, `down`, `left`, `right`, `tab`, `backtab`, `enter`, `escape`, `space`, `plus`, `minus`.
- A plain letter such as `q` is refused, because it would block typing.
- Three or more steps are refused.

### Use a chord

After the first press, the status strip shows that it is waiting for the second key. You have `keyboard.chord_timeout_ms` (default 1000) to press it. Any other key cancels the chord and acts as usual. A chord whose first step is already a binding of its own is refused at start, and the default stays.

### Rebind a key

1. Open **Settings → Keybindings…**. The list shows each action, its binding, context and whether you changed it.
2. Choose **Record** and press the key, or two keys for a chord. It is saved immediately.
3. To restore the default, choose **Reset**.

A binding that another action holds in an overlapping context is refused, and the message names that action.

You can also click a shortcut field in the **Keyboard** section of the Settings page. The page listens for the next press or chord; **OK** writes it, and it works without a restart.

`Esc` cancels a recording. `Enter`, `Tab`, `Escape` and `Backtab` are not recorded. To bind them, type the sequence into the field after pressing `Esc`.

## Themes

`ui.theme` sets the colours of the window around the terminal. All built-in themes meet WCAG 2.1 AA contrast.

| Name | Description |
|---|---|
| `emuterra-dark` | Default |
| `emuterra-light` | Light |
| `solarized` | Solarized |
| `dracula` | Dracula, with some colours lightened for contrast |
| `one-dark` | One Dark |
| `emuterra-classic` | Light grey window with a navy accent and a dark terminal |

### Your own themes

Create `themes.toml` beside `settings.toml`, with one section per theme:

```toml
# New theme: roles you leave out come from emuterra-dark.
[harbor]
"accent" = "#33ccaa"
"surface-1" = "#14202a"

# A built-in name replaces that theme; missing roles come from it.
[dracula]
"accent" = "#ff79c6"
```

```sh
emt config set ui.theme harbor
```

The roles are `surface-0` to `surface-3`, `sunken`, `scrim`, `border`, `accent`, `accent-muted`, `success`, `warning`, `danger`, `text-primary`, `text-muted`, `text-on-accent`, `icon-blue`, `icon-green`, `icon-amber`, `icon-red`, `icon-violet` and `icon-grey`. Colours are `#rrggbb`; `scrim-alpha` is a number from 0 to 255.

The file is read at start and when settings reload.

- A theme that fails the contrast check is not applied. The status strip names the failing pair, such as `text-primary on surface-1 is 1.05:1 and needs 4.50:1`.
- An unknown role or a malformed colour rejects that theme only.
- A file that is not valid TOML leaves only the built-in themes.

### Terminal colours

The text grid uses its own palette, so changing `ui.theme` does not change it.

| Key | Default | Effect |
|---|---|---|
| `terminal.palette` | `classic-dark` | Sixteen ANSI colours, text, background and cursor. This is the only palette |
| `terminal.foreground` | empty | Overrides the palette's text colour |
| `terminal.background` | empty | Overrides the palette's background |
| `terminal.cursor_color` | empty | Overrides the palette's cursor colour |
| `terminal.bold_is_bright` | `true` | Draws bold text in ANSI colours 0–7 with the bright colours |

| `classic-dark` | SGR 30–37 | SGR 90–97 |
|---|---|---|
| Black | `#1E1E1E` | `#808080` |
| Red | `#FF6060` | `#FF8080` |
| Green | `#0EB16C` | `#18ED93` |
| Yellow | `#BEBE12` | `#DEDC12` |
| Blue | `#1296BE` | `#1BBAE9` |
| Magenta | `#FF4DFF` | `#FF7DFF` |
| Cyan | `#54CCEF` | `#8EDDF4` |
| White | `#CCCCCC` | `#CCCCCC` |

Text is `#ECECEC`, background `#1E1E1E` and cursor `#B4B4C0`. ANSI black is the same colour as the background, so text in SGR 30 is invisible. Bright black has low contrast (4.22:1).

`terminal.bold_is_bright` does not affect backgrounds, colours 8–15 or truecolor text.

## The window's title bar

`ui.dark_title_bar` applies to Windows only; on Linux the window manager draws the title bar.

| Value | Effect |
|---|---|
| `auto` (default) | Follows the theme |
| `on` | Always dark |
| `off` | Always light |

## Display and rendering

| Key | Default | Effect |
|---|---|---|
| `ui.dpi_aware` | `true` | Follow the display's scale factor |
| `ui.ui_scale` | `1.0` | Scale the interface. Multiplies the display factor when `ui.dpi_aware` is on |
| `ui.renderer` | `auto` | `auto`: GPU, with CPU as fallback. `gpu`: GPU only; fails without an adapter. `cpu`: CPU only |
| `terminal.subpixel_steps` | `4` | Horizontal glyph positions per pixel; `1` snaps to whole pixels |
| `terminal.reflow` | `true` | Rewrap lines, including scrollback, when the width changes. `false` cuts off text that no longer fits |
| `terminal.reflow_budget_ms` | `8` | Time per frame for rewrapping scrollback |

Software rendering shows one of these messages:

- `software rendering — no GPU adapter: …` in the status strip, when you set `ui.renderer = "cpu"` or no usable GPU exists.
- `the GPU surface could not be configured, so the window is drawn by the CPU. (<reason>)` as a one-time notice. The detail is also on **Tools → SSH config diagnostics**.

The CPU renderer does not show inline images from servers; it shows a placeholder.

## Fonts

| Key | Default | Effect |
|---|---|---|
| `terminal.font_family` | `Consolas` | Terminal font. Empty, or not installed, uses the bundled JetBrains Mono |
| `terminal.font_size` | `9.75` | Size in points (4 to 96) |
| `terminal.font_fallback` | empty | Comma-separated families for characters the terminal font lacks |
| `ui.font_family` | empty | Interface font; empty uses the bundled Inter |

- A proportional font is refused for the terminal and allowed for the interface.
- A missing family falls back, and the reason is in the Details history.
- A system family without a bold face gets synthetic bold (`terminal.bold_offset_px`).
- Only the default instance of a variable font is used.
- Font licences are listed in [`assets/fonts/README.md`](../../assets/fonts/README.md).

A missing character is looked up in this order: the configured font, the bundled JetBrains Mono, then `terminal.font_fallback`. When that key is empty, the list is:

- **Windows:** Segoe UI Symbol, Segoe UI Emoji, Cascadia Mono, Cascadia Code
- **Linux:** DejaVu Sans Mono, Noto Sans Symbols 2, Noto Sans Mono

Braille characters are always drawn by Emuterra. Emoji are monochrome, or an empty box. The interface font has no fallback.

## Bookmarks

Bookmarks are stored in `bookmarks.toml`, beside `settings.toml`.

```sh
emt bookmark add "Web tier" --hostname 192.0.2.10 --user deploy --port 2222 --group PROD
emt bookmark ls
emt bookmark rm "Web tier"
```

- `add` never overwrites; an existing name exits with code 8.
- `rm` of an unknown name exits with code 5.
- `bookmarks.backup_count` (default 5) previous versions are kept.
- `--alias` links a bookmark to an SSH config host.
- A `syntax` field in a bookmark overrides `terminal.syntax` for its sessions. Values are `none`, `standard`, `unix-shell`, `cisco`, `perl`, `sql` and `custom-1` to `custom-8`; see [syntax highlighting](using-the-terminal/display.md#syntax-highlighting).

`emt show <name>` prints each value with the file and line it comes from.

### Sidebar and first-run guide

| Key | Default | Effect |
|---|---|---|
| `ui.sidebar_source` | `bookmarks` | `bookmarks+config` also lists every host in `~/.ssh/config` |
| `ui.sidebar_import_offered` | `false` | Set by the program after it offers once to import those hosts. Set it to `true` to skip the offer |
| `ui.onboarding_do_not_show` | `false` | Stops the first-run guide from opening by itself |

The guide opens when there is no settings file and no bookmark. It has steps for adding hosts, connecting and opening SFTP. **Help → Getting started** reopens it. The other onboarding keys under `ui` record progress.

### Import hosts from the SSH config

```sh
emt import web
emt import web db --group PROD
```

Each bookmark points at the config alias instead of copying its values. Without `--group`, the group from the SSH config is used. An already imported alias is skipped (exit code 0). An unknown alias exits with code 2 and writes nothing.

You can also connect without importing: type a config alias, a bookmark name or `user@host[:port]` into the sidebar's search box. `emt hosts --all` lists config hosts and bookmarks.

## The shell your local tabs run

`terminal.default_shell` names the program for local tabs. Empty uses `%COMSPEC%` on Windows and `$SHELL` on Linux. A bare name is looked up on `PATH`. If the program does not exist, the default shell starts and the bottom bar says:

```text
terminal.default_shell names `/no/such/shell`, which is not a program this
machine has; the platform's shell is used instead
```

## Shell integration

Shell integration lets the terminal find your prompts, the commands you ran and their exit status. It works in local bash, zsh and fish, and in PowerShell and `cmd.exe` on Windows. `cmd.exe` marks prompts only.

| Key | Default | Effect |
|---|---|---|
| `terminal.shell_integration` | `auto` | `off` starts the shell without any changes |
| `terminal.shell_login` | `true` | Start a login shell, so your profile is read |

Emuterra writes its scripts to `shell_integration/` beside `settings.toml` and starts the shell with them. Your own startup files are read first and are not modified. Other shells start unchanged, and remote hosts are never changed automatically.

**Terminal → Shell integration…** shows the status, a snippet to copy to a remote host, and the diff for **Install** or **Uninstall** in your rc file.

- **Close** is the default button.
- The change is one marked block (`# >>> emuterra shell integration >>>`), so uninstalling removes exactly what was added.
- A backup is written first, and the file mode is kept.
- A file that is not a regular file, or a symlink that points outside your home directory, is refused.

On the command line, use [`emt shell-integration`](cli/shell.md#the-shell-integration--emt-shell-integration). Without `--yes`, it prints the diff and writes nothing.

## SSH config

Emuterra reads `~/.ssh/config`, including `Include` files, the way OpenSSH does; see [how the SSH config is read](../architecture/ssh-config.md). `emt validate` reports problems with file and line, and exits with code 8 if it finds any.

| Key | Default | Effect |
|---|---|---|
| `ssh.legacy_algorithms` | `auto` | Controls weak legacy algorithms: `auto`, `off` or `always` |
| `ssh.store_known_hosts` | `true` | Write new host keys to `known_hosts`. When `false`, you can connect but the key is not remembered |

## Passwords

| Key | Default | Effect |
|---|---|---|
| `ssh.save_passwords` | `true` | Main switch. `false` asks every time and stores nothing |
| `ssh.password_policy` | `always` | **Remember the password** starts on (`always`), starts off (`ask`) or is not offered (`never`) |
| `ssh.max_auth_attempts` | `3` | Attempts before a connection gives up |
| `ssh.password_cache_idle_s` | `900` | Seconds an unused password stays in memory (0 to 1800; `0` keeps it while the program runs) |
| `secrets.backend` | `auto` | `auto`: OS keyring, or the vault file if there is none. `keyring` or `vault` force one |

`NumberOfPasswordPrompts` in the SSH config (default 3) sets how often you are asked for each host.

The vault, `vault.dat`, has its own master password. You are asked only when a saved password is read or saved, never for key or agent authentication. Cancel connects without saving. A typed password is reused for reconnects while the tab is open. A window and `emt` can use the vault at the same time: each sees the secrets the other saved. See [the vault](cli/keys-and-secrets.md#the-vault--vault).

## Key rotation

`ssh.keygen_type` sets the type of key that `emt key rotate <alias>` generates and that the New key dialog starts with: `ed25519 | rsa-4096 | ecdsa-p256`. The first is the default.

- Your `~/.ssh/config` is never edited; the new key is recorded in the host's bookmark.
- The new private key is written with mode `0600`, named `<alias>_<kind>_<date>`.
- The old key is renamed to `<name>.retired-<date>`, never deleted.
- The server's `authorized_keys` is replaced atomically, removing only the old key's line. A new file that does not arrive whole is discarded and the old one stays; a file that is a symbolic link stays one, and its target is written.

See [rotating a key](rotating-a-key.md).

## The transfer journal

The journal records progress so that interrupted transfers resume where they stopped. It holds host names and addresses, but no passwords.

| Key | Default | Effect |
|---|---|---|
| `transfer.journal_path` | empty | Empty means `transfers.json` in the cache directory |
| `transfer.journal_interval_ms` | `1000` | How often progress is saved. Queue changes and final states are saved immediately |

An unreadable journal is renamed to `transfers.json.bad-<YYYYMMDD-HHMMSS>` (UTC), not deleted. See [moving files](cli/files.md#move-a-file--emt-put-and-emt-get).

## The layout file

`layout.toml` records tabs, splits and the origin of each pane, so the window can restore them.

| Key | Default | Effect |
|---|---|---|
| `general.restore_layout_on_start` | `true` | `false` restores nothing and leaves the file untouched |
| `general.restore_connect` | `placeholder` | A restored host pane waits for `Enter`; `connect` connects at start |
| `general.start_tab` | `browser` | Tab shown at start: `browser` (Home), `last` or `empty` (restore nothing) |
| `ui.layout_save_debounce_ms` | `1000` | Delay before changes are written |

- The file holds no passwords, keys, working directories or scrollback.
- A restored local pane runs your configured shell, never a program named in the file.
- An unreadable file is renamed to `layout.toml.bad-<YYYYMMDD-HHMMSS>` (UTC), and the Details history says where.
- `emuterra-gui --dump-layout` prints the file and exits.

## The AI's audit log

Emuterra records each decision about what the [assistant](ai.md) may do. Print it with `emt ai audit`.

| Key | Default | Effect |
|---|---|---|
| `ai.audit` | `true` | `false` writes no file |
| `ai.audit_path` | empty | Empty means `logs/ai-audit.jsonl` in the configuration directory |

Each JSON line has the time, profile, tool, a short summary and the decision: `allowed`, `asked`, `allowed after approval` or `refused`. Terminal output, prompts and API keys are never recorded. The file is append-only and readable only by you.

## Updates

| Key | Default | Effect |
|---|---|---|
| `update.url` | empty | Update server. Empty means no check and no request |
| `update.channel` | `stable` | `stable` or `beta` |
| `update.check` | `true` | Check automatically. Manual checks still work when off |
| `update.check_interval_h` | `24` | Hours between checks (1 to 720) |
| `update.keep_previous` | `true` | Keep the replaced version so it can be rolled back |

With the default empty `update.url`, a check reports that no update server is configured. Automatic checks never install anything. See [updating Emuterra](updating.md).

## See also

- [Settings reference](settings-reference.md)
- [Configuration commands](cli/configuration.md)
- [Managing hosts](managing-hosts.md)
- [Troubleshooting](troubleshooting.md)
