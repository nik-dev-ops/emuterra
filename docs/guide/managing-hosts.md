# Manage hosts

Emuterra lists every host from `~/.ssh/config` and every bookmark, grouped by folder. Use the host manager or the sidebar tree to organize them.

## Host manager

Choose **Sessions → Manage hosts…**. Folders are header rows with a host count, such as `PROD (6)`, in name order. Hosts without a folder come last, under *No folder*.

| Column | Contents |
|---|---|
| **Name** | The config's `Host` name or the bookmark's name |
| **Address** | The `user@host:port` in force |
| **Imported** | A tick when a bookmark stands for the host (read-only) |
| **Source** | The `file:line` of the config, or the bookmarks file |

A host that is both in the config and bookmarked appears once. An imported bookmark points at the config alias, so edits to `~/.ssh/config` apply to the session.

| Button | Result |
|---|---|
| **Import…** | Opens the [import checklist](importing-hosts.md) below the list |
| **Details…** | Opens [Edit session](host-panel.md) for the selected host |
| **New…** | Creates a host, optionally from a [preset](session-presets.md) |
| **Close** | Closes the list |

If lines of the SSH config cannot be read, a note says how many and **Diagnostics** lists them with file and line (see [troubleshooting](troubleshooting.md)).

## Search in the sidebar

Type in the sidebar's search box. A plain word matches the name or address, ignoring case. The tree becomes a flat list of matches, each showing its folder. If nothing matches, it says *no host matches …*. `Up`, `Down`, `Page Up` and `Page Down` move through the matches; `Enter` opens the chosen one, the first until you move.

If you type an unsaved target (`host`, `host:port`, `user@host` or `user@host:port`), the first row is **Connect to …**. Press `Enter` or click it. You can also type an `ssh` command as in a shell, for example `ssh deploy@web-1 -p 2222`. If `web-1` is a saved host, `user@web-1` connects to it as that user. After a successful connect Emuterra offers to save a host that is not saved yet; turn the offer off with `ssh.offer_save_typed`.

### The query language

The sidebar search and `emt hosts --filter` use the same query. The host manager has a simpler filter that matches its columns.

A plain term is a substring of the alias or host name. These prefixes match resolved values:

| Query | Matches |
|---|---|
| `web` | Name or address containing `web` |
| `user:root` | Resolved user |
| `group:PROD` | Hosts in the group `PROD` |
| `port:2222` | Resolved port, exactly |
| `host:192.0.2` | Resolved host name |

A prefix without a value (`user:`) or an unknown prefix (`foo:bar`) is treated as a plain term.

With `ui.sidebar_filter_mode = fuzzy`, a term can also be a subsequence of the name (`wb1` finds `web-1`), and better matches come first. The default `substring` mode keeps the existing order.

## The tree's right-click menu

`Shift+F10` opens the menu of the selected row. Use `↑`, `↓`, `Enter` and `Esc` in it.

**Empty space:**

| Item | Result |
|---|---|
| **New session…** | Opens the [Connect dialog](new-session.md) with **Save as bookmark** on |
| **New folder…** | Creates an empty folder |
| **Import from SSH config…** | Opens the [import checklist](importing-hosts.md) |
| **Sort by** | See [Order](#order-and-folder-state) |

**Folder:**

| Item | Result |
|---|---|
| **New session in this folder…** | Connect dialog with the folder filled in |
| **New subfolder…** | Creates a folder inside |
| **Rename…** | Renames it; hosts move with it |
| **Delete…** | Deletes an empty folder only; otherwise it says how many hosts it holds |
| **Rotate keys in group…** / **Install key in group…** | Works through the folder's keys, host by host |
| **Folder key…** | Sets the key the folder's hosts share |
| **Server keys for this folder…** | Adds or removes [server keys](server-keys.md) on the folder's hosts |

**Host:**

| Item | Result |
|---|---|
| **Connect** | Opens a session |
| **Edit session…** | Opens [Edit session](host-panel.md) |
| **Duplicate** | Copies the host, user, port and folder under a free name |
| **Rename…** | Renames it; a taken name is refused |
| **Move to folder…** | An empty name moves it to the top level |
| **Delete…** | Deletes the bookmark, with **Undo** (or `Ctrl+Z`) for about eight seconds |
| **Open in Files** | Opens the [Files tab](file-transfer.md) |
| **Rotate key…** / **Install key…** | Replaces the key, or installs one if there is none |
| **Server keys…** | Shows the [keys the server accepts](server-keys.md) |
| **Forget password** | Removes the saved password |

Undo also restores a deleted empty folder. Deleting vault or key material still asks for confirmation.

Changes are written to `bookmarks.toml` atomically, under a lock, with rotated backups.

## Drag to move or reorder

Drag a session or folder:

- onto a folder to move it inside;
- onto the upper or lower half of a session to place it before or after;
- (folders) onto the top or bottom edge of another folder to reorder siblings;
- onto empty space to move it out of all folders.

A folder cannot go into itself, its subfolders, or where a folder of the same name exists. Closed folders open after about half a second, and `Esc` cancels. Hosts that exist only in the SSH config cannot be moved.

`Alt+Up` and `Alt+Down` move the selection among its siblings.

## Order and folder state

Sub-folders are listed above sessions (`ui.sidebar_folders_first`, on by default). **Sort by** sets `ui.sidebar_sort`:

| Choice | Value | Order |
|---|---|---|
| **Manual order** (default) | `manual` | Your own order |
| **Name A–Z** | `name` | By name, ignoring case, numbers in numeric order |
| **Name Z–A** | `name-desc` | Reverse |
| **Host** | `host` | Sessions by host name, then name; folders by name |

While a sort is active, reordering by drag is refused; moving into a folder still works. Your manual order is kept. Closed folders are remembered across restarts in `tree_state.toml` in the data directory.

## Badges and tooltips

| Badge | Meaning |
|---|---|
| Red warning triangle | The host's SSH config block has errors. Hover for line numbers. `Ctrl+Shift+R` reloads the config. |
| Key | A password is saved in the keychain |
| Lock | Password-only authentication (`PreferredAuthentications password`) |
| Amber warning | Needs legacy algorithms |
| Link | Has tunnel definitions |
| Arrow | Reached through `ProxyJump` |
| Tag | Has notes or tags |
| Flag | Host keys are **not** checked; change this under [Host key checking](host-panel.md#host-key-checking-the-bookmarks-own-choice) |

Hover a badge for its explanation (delay: `ui.tooltip_delay_ms`). A row shows up to `ui.tree_badges_max` badges (default 3), then `+N`; the error triangle is never hidden. `ui.tree_badges = false` hides all badges. `emt hosts --json` includes them in a `badges` array.

Hovering a session shows its name, alias, hostname, port, user and authentication (**Password**, or **Key:** and the path). No secrets are read.

## From the shell

```sh
emt hosts --all          # config hosts and bookmarks, with source files
emt folder add PROD
emt folder rename PROD STAGING
emt folder ls
emt folder rm PROD
emt bookmark mv web-1 --to PROD
emt bookmark mv web-1 --after web-2
emt folder mv PROD --to STAGING
emt folder mv STAGING --before PROD
emt bookmark rename web-1 web-2
emt bookmark cp web-1 web-1-copy
```

`emt hosts` without `--all` lists only config hosts. A folder with hosts is not removed, and a taken name is never overwritten.

## When bookmarks.toml cannot be read

If `bookmarks.toml` does not parse, the sidebar names the file, the error with line and column, and the newest backup that parses (`bookmarks.toml.1` to `.5`), with **Restore from backup**. All writes are refused until it is fixed, and the backups are not rotated away.

```sh
emt bookmark restore            # newest good backup
emt bookmark restore --from 3   # a specific slot
```

A restore keeps the replaced file as `<file>.broken-<YYYYMMDD-HHMMSS>` and rotates no backup.

Bookmarks added from the command line appear in a running window within a second.

## Changed host keys

If a trusted server presents a different key and `ssh.host_key_changed = "ask"` (default), Emuterra stops and shows both fingerprints with the `known_hosts` file and line. Compare them before you choose **Replace the key**. **Reject**, the default, keeps the recorded key and does not connect.

With `accept-and-log`, the new key is accepted without a dialog and an audit record is written (time, host, port, both fingerprints, decision; no secrets). If the record cannot be written, Emuterra asks instead.

## See also

- [Import hosts](importing-hosts.md)
- [New session](new-session.md)
- [Edit a session](host-panel.md)
- [Troubleshooting](troubleshooting.md)
