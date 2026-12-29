# Files and transfers

Browse the files of a connected server, move files and folders over SFTP or SCP, edit remote files and synchronize folders.

You need an open remote session. A local shell has no remote side.

| Where | How to open it | What it shows |
|---|---|---|
| **SFTP side tab** | The `SFTP` icon in the strip at the left edge | The remote folder of the open session |
| **Files tab** | **Sessions → Files…** | A local pane, a remote pane and the transfer queue |

Both use the terminal's own connection, so you do not sign in again.

## Opening the browser

1. Open a session from the sidebar or quick connect.
2. Click the `SFTP` icon at the left edge, or choose **Sessions → Files…**.

The pane says why it has nothing to list:

| State | Message |
|---|---|
| Local session | *there is no remote side — this session is local* |
| Still connecting | *this session is still connecting — the files appear when it is connected* |
| Not connected | *this session is not connected — connect it first, then open the Files tab again* |

The listing appears by itself when a pending connection completes.

## The path box, the toolbar and the columns

The sidebar and both Files panes share these controls.

**Path box**

- Click it or press `Ctrl+L` to edit. A click places the caret; `Ctrl+L` selects the whole path. `Enter` opens the path, `Esc` restores the old one.
- The arrow or `Alt+Down` lists `/`, the parent folders and recent folders (`sftp.path_history`, 10 per host).
- `Tab` completes a folder name.
- If the server refuses a path, the wrong part is selected and the reason is shown.

**Toolbar**

The buttons are **Up**, **Refresh**, **Download**, **Upload**, **New folder**, **New file**, **Delete**, **Show hidden files**, **Use sudo**, **Copy path**, **Path to terminal** and **Follow terminal folder**. Tooltips show the key and why a button is disabled. In a narrow sidebar, some buttons move into **More**.

- **New file** creates an empty file and opens it for editing.
- **Copy path** copies the full paths of the selection, one per line.
- **Path to terminal** types the quoted paths at the prompt without pressing `Enter`.

**Columns**

Click a heading to sort, drag a separator to resize, and right-click the heading to choose columns or **Reset columns**. Folders come first, names sort naturally (`file2` before `file10`), and hidden entries are dimmed. In the SFTP side tab, a symbolic link shows as `name -> target`.

### Use sudo

**Use sudo** reopens the browser's file channel as root, on the same connection. The header shows a `sudo` badge while it is on.

- The server's `sftp-server` program runs through `sudo`. Emuterra looks for it in `sftp.sudo_server_paths`.
- If sudo needs a password, Emuterra asks and sends it once, to sudo only. It is never written to a command line, log or crash report. It is stored only if you tick **Remember**.
- The switch is kept per host. `sftp.use_sudo` is the default for other hosts.
- Queued uploads and downloads for the host also run through sudo. Change the switch before you start a transfer; a running queue keeps its channel.
- The switch turns off, with the reason in the status line, if `sftp-server` is not found, sudo refuses the account, or the password is wrong.
- It is not available over SCP.

On the command line, put `--sudo` before the host: `emt sftp --sudo HOST ls /root`. `emt put --sudo` and `emt get --sudo` also work. `--sudo` cannot be combined with `--scp`. The password is read with echo off, and from a pipe only with `--stdin`.

## What the pane does

In the SFTP side tab, clicking a row gives the pane the keyboard. Click elsewhere or press `Esc` to return to the terminal. While the pane has the keyboard, the shell receives nothing.

| Action | Result |
|---|---|
| Click, `Ctrl`+click, `Shift`+click | Select, toggle one row, extend the selection |
| `Ctrl+A` | Select all |
| `Up`, `Down`, `Home`, `End` | Move the cursor |
| Double-click or `Enter` | Open a folder or file |
| `Backspace`, `Alt+Up` or the fourth mouse button | Go to the parent folder |
| `Ctrl+R` | Refresh the listing |
| Middle-click a row | Copy its full path |
| Right-click | Open the menu |

The row menu has **Open**, **Download…**, **Upload…**, **New folder…**, **Rename…**, **Duplicate…**, **Delete…**, **Permissions…**, **Properties**, **Copy path**, **Go to…**, **Refresh** and **Up**. **Upload folder…** picks a whole folder. Uploads go into the folder the browser shows.

By default, double-clicking a text file (chosen by extension) edits it. Other files open the download dialog. `sftp.double_click_action` changes this to `download` or `ask`.

A transfer panel appears under the pane while a transfer is waiting, running, paused or failed. It shows the totals and three transfers; drag its top edge to show up to five. Each row has **Pause** or **Resume** and **Cancel**; a failed row has **Retry**, **Details** and **Remove**. **Open in Files** shows the whole queue. From the list, `Tab` enters the panel. `Space` or `Enter` pauses, resumes or retries, and `Delete` cancels or removes.

### Download and upload

Before a transfer, a confirmation form shows the destination folder and the transfer settings (**Change…**, **Run in the background**, **Don't ask again**). For a download, the folder starts as `sftp.download_dir`, or the Files tab's local folder when that is empty. An empty folder field keeps the form open with the reason.

**Don't ask again** turns off `sftp.confirm_transfer`; turn it back on in **Settings**. With the form off, a download goes to `sftp.download_dir`, or the system's Save dialog asks when that is empty. A move always shows the form.

A move removes an original only after all of it has arrived and was verified as your settings ask. If anything was skipped, cancelled, failed or left out (a symbolic link, a name that cannot be written, a level too deep), or a file changed after it was copied, the whole original stays and the message names the entries. Closing the session or the window keeps the originals too.

### Listing messages

| Message | Meaning |
|---|---|
| *the listing was cut at N entries — the directory holds more* | The folder exceeds `transfer.file_list_limit`. |
| *the server stopped answering* | No reply within `transfer.timeout.stall_ms`. |
| *The server answered the file browser with text instead of SFTP…* | Usually a `ForceCommand` or a login script that prints text. The message quotes the first 60 characters. |

## SCP mode — when the server has no SFTP

`sftp.mode` selects the protocol:

| Value | Behaviour |
|---|---|
| `auto` (default) | SFTP; SCP only if the server refuses the SFTP subsystem |
| `sftp` | SFTP only |
| `scp` | SCP only |

A session can also fix the protocol: **File transfer protocol** on the **Advanced** tab. `emt sftp --scp HOST` forces SCP once.

In SCP mode the pane shows an `SCP` badge. File operations run as shell commands (`ls`, `mkdir`, `mv`, `rm`, `chmod`, `cp -p`) on the same connection. Names that are not UTF-8 or contain NUL are refused.

Limits:

- Files transfer one at a time, through a temporary part file. A transfer that fails or is cancelled removes its part file.
- A transfer that stops moving for `transfer.timeout.stall_ms` fails.
- No resume. A paused or retried file starts again from the beginning.
- Only the size is verified; `remote-hash`, `local` and `full` verification are unavailable.
- No free-space check, and no `ln`, `readlink` or `df`.
- No remote file editing or synchronization.
- On servers without GNU `ls`, a file name that contains a newline breaks the listing.

## The Files tab — two panes and the queue

The local pane starts in `sftp.local_start_dir`; the remote pane shows the open session. The path above each pane is clickable. Drag the splitter between the panes, or the top edge of the **Transfers** area, to resize.

To copy, select entries and press `F5`, use **Upload** or **Download**, or drag them to the other pane. A folder is copied with everything in it.

### Keys

| Key | Setting | Action |
|---|---|---|
| `F2` | `sftp.rename_key` | Rename in the active pane |
| `F4` | | Edit the file |
| `F5` | `sftp.copy_key` | Copy to the other pane |
| `F6` | `sftp.move_key` | Move to the other pane |
| `F7`, `Ctrl+Shift+N` | `sftp.page_new_folder_key`, `sftp.new_folder_key` | New folder in the active pane |
| `F8`, `Delete` | `sftp.page_delete_key`, `sftp.delete_key` | Delete, after confirmation |
| `Alt+Enter` | | Properties |
| `Ctrl+F4` | `sftp.sort_key` | Sort by the next column and direction |
| `Shift+F2` | | Compare the two folders |
| `F9` | `sftp.sync_key` | Synchronize |
| `Ctrl+R` | `sftp.refresh_key` | Refresh both panes |
| `Ctrl+H` | `sftp.hidden_key` | Show or hide hidden entries |
| `Ctrl+F` | `sftp.filter_key` | Filter by name; empty text clears |
| `Ctrl+A` | `sftp.select_all_key` | Select all |
| `Ctrl+I` | `sftp.invert_key` | Invert the selection |
| `Insert` or `Space` | `sftp.select_next_key` (`Insert`) | Select and move down |
| `Ctrl+C` | `sftp.copy_selection_key` | Copy the selected paths |
| `Ctrl+V` | `sftp.paste_key` | Paste paths: upload or download into the active pane |

The SFTP side tab also has these keys:

| Key | Setting | Action |
|---|---|---|
| `Shift+F4` | `sftp.new_file_key` | New file |
| `Ctrl+D`, `Ctrl+U` | `sftp.download_key`, `sftp.upload_key` | Download, upload |
| `Ctrl+Shift+C` | `sftp.copy_path_key` | Copy full paths |
| `Ctrl+Enter` | `sftp.path_to_terminal_key` | Type the paths at the terminal prompt |

`Tab` moves between the panes, the queue and the buttons. Typing letters jumps to a name, once you have used an arrow key, `Tab` or a click in a pane.

The command bar at the bottom offers **Rename**, **Edit**, **Copy**, **Move**, **New folder**, **Delete**, **Properties**, **Synchronize…** and **Compare…**.

**Move** between the panes needs a connected session. The originals are deleted only after every copy finishes. Without a remote side, **Move** asks for a new path on the same machine and never overwrites an existing target.

### Compare the panes

**Compare…** matches the two folders by name, size and modification time. Green marks a name found on one side only, the accent colour marks the newer file, and amber marks other differences. `Esc` clears the marks. The command line equivalent is `emt sftp HOST compare LOCAL REMOTE`.

### Existing names

A dialog shows both files with size and date. Choose **Keep both** (default), **Replace**, **Replace if newer**, **Resume** (only for a shorter file on SFTP), **Skip** or **Cancel**, optionally for all remaining files. `Enter` never replaces.

`sftp.copy_mode` sets the default: `prompt`, `overwrite`, `skip`, `rename`, `newer` (replace only if the source is newer) or `resume` (continue a shorter file). When a whole folder is copied with any choice other than replacing, and the folder at the destination cannot be listed completely, the folder is not copied, the reason is shown, and the transfer counts as failed (`emt` exits with the transfer-failed code).

A folder copied onto a folder with the same name is merged: new files are added, existing files follow your conflict choice, and nothing on the target is removed.

### The queue

Columns are **Operation**, **Source**, **Destination**, **Transferred**, **Speed**, **Time left** and **Progress**. A batch is one row that you can expand. A row that says *Needs an answer* repeats its question when you press `Enter`.

| Control | Effect |
|---|---|
| **Pause**, **Resume**, `Space` | Pause or resume the chosen transfer; bytes stop at once |
| **Cancel**, `Delete` | Stop it at once and remove the partial file, on the server too while it can be reached |
| **Retry**, **Details**, **Remove** | For a failed row; **Details** copies the reason |
| **Restart** | Start a cancelled transfer again |
| **Cancel all** | Stop every transfer in the queue; press it twice |
| **Move up**, **Move down** | Reorder waiting transfers |
| **Speed** | Limit the speed (`transfer.speed_limit_kib`) |
| **Pause all**, **Resume all** | Pause or resume everything |
| **When done** | Nothing, close the session, or notify (`transfer.when_done`) |
| **Clear finished** | Remove done and cancelled rows |

**Retry** and **Restart** repeat the same source and destination on the same host, whichever session is showing. If that session is closed, the row says so and nothing is sent; connect to the host again and retry.

`Alt+Q` moves the keyboard to the queue.

- Closing the panel keeps the queue. Closing a session tab, or losing its connection, cancels that session's transfers. The close and quit questions say how many transfers will be cancelled, and they are asked for unfinished transfers even when `general.confirm_close_with_sessions` is off.
- Several files transfer at once (`transfer.parallel_files`, 3). On a good link this can grow to `transfer.max_files` (4). All hosts together are limited to `transfer.global_max_files` (8) and `transfer.max_memory_mb`.
- Hosts transfer independently.
- Unfinished transfers are journaled. If Emuterra is closed unexpectedly, the Files tab offers them under **Can be resumed**; nothing restarts without your choice. See also `emt transfer ls` and `emt transfer resume`.
- If a disk fills up, the transfers on that side pause and name it. Free space, then resume.
- On start, Emuterra removes leftover local part files (`.emuterra-part-<token>`) of finished, failed and cancelled transfers. `emt transfer sweep` does the same. Part files on the server stay.

### File operations

| Operation | Notes |
|---|---|
| **Rename** | Refuses an empty name, a path, or a name already in use. Works in both panes. |
| **New folder** | Works in both panes. |
| **Delete** | States how many entries will be removed; **Cancel** is the default. |
| **Properties** | Owner, size, modification time and mode (remote). |
| **Permissions** | Nine check boxes and an octal field that stay in step (remote). |
| **Duplicate…** | SFTP side tab, one file. Copied on the server when it supports `copy-data`, otherwise through this computer. |

`emt sftp HOST chmod` accepts octal (`644`) or symbolic (`u+x`, `go-w`, `ug=rw`) modes. `emt sftp HOST cp SRC… DST` copies on the server.

## Editing a file on the server

Select a file in the remote pane and choose **Edit**.

1. Emuterra downloads a private copy into its cache folder (folder mode `0700` on Linux).
2. It opens the copy in `sftp.editor` (a program path), or the system's default application if empty.
3. Each save is uploaded with an atomic replace. Emuterra checks for saves every `sftp.edit_poll_ms` milliseconds.
4. The copy is removed when the edit ends: when the editor closes, or when the tab or the window closes, after one last save. A copy with a change that did not reach the server is never removed: the message names its path, and a failed save is tried again while the edit is open. Several files can be open at once. **Edit** on a file that is already open fetches it again when the copy has no unsaved change, and opens the copy again.

If the file changed on the server since you opened it, your save is not uploaded. Choose **Overwrite**, **Save as…** (a new name beside the file; the default), **Discard** or **Cancel**. **Cancel** writes nothing: the edit stays open and your change stays in the private copy.

A copy whose change is not on the server when the edit ends, after **Cancel** or a failed save, is kept, and the message names its path. If Emuterra was killed during an edit, the next start says how many copies are left and where; it never deletes them.

Double-click in the Files tab's remote pane follows `sftp.double_click_action`: `download` fetches into the local folder through the transfer queue, which asks before it replaces a file, and `ask` asks whether to edit or download. With `preview`, the default, a text file opens for editing and any other file is downloaded. Double-clicking a local file opens it in its default application.

There is no built-in editor.

## Synchronize folders

Press `F9` or choose **Synchronize…**. The sync is one way: the local folder to the remote pane's folder, or to a folder you type when there is no remote side.

1. Choose **Compare** to see the plan: `+` copy, `-` remove, `!` type mismatch (reported, never changed).
2. To remove files that exist only on the destination, tick **Remove the files that are only on the destination**. It is off every time, and ticking it updates the plan. Removal keeps what the source holds as a symbolic link. On a disk that ignores letter case, it also keeps a file whose name differs only by case.
3. Choose **Run**. It is unavailable until a plan is shown.

The panel names the host and stays on it: switching tabs does not move the sync to another server. Delete, rename and the other file dialogs do the same.

**Compare as text…** shows a line diff of a file pair, up to `sftp.diff_text_max_kb` (1024 KiB). A missing source folder is an error and nothing is written. Two-way sync and server-to-server sync are not supported. The command line equivalents are `emt sync` and `emt diff`.

## Dropping files from the desktop

| Drop target | Result |
|---|---|
| Remote pane or SFTP side tab | Upload into the folder under the pointer |
| Terminal pane | Type the quoted paths at the prompt, without `Enter` |
| Local pane | Ignored, with a message |

With `terminal.drop_action = upload`, a drop on an SSH terminal uploads to the folder the shell reports (`OSC 7`), or asks for one. Nothing is typed into the shell. Folders upload with their contents. In an uploaded name, any character other than a letter, a digit, a space or `. _ - + = @ ,` becomes an underscore. The folder must be an absolute path without `..`.

## Moving files and folders

The same rules apply to the window and to `emt put`, `get` and `sftp`.

```bash
emt put ./app.log web-1:/srv/logs/
emt put ./project web-1:/srv/
emt sftp web-1 get /srv/log/a.log .
```

- A file is written to a part file and renamed over the destination when complete. Files larger than `transfer.atomic_replace_space_threshold_mb` (10000), or any file with `transfer.atomic_replace = false`, are written in place.
- A folder copied to an existing folder goes inside it under its own name. Otherwise the destination path becomes the new folder.
- `emt get` needs an existing local folder. `emt sftp HOST get` also accepts a new file path.
- Names containing a separator, `..` or nothing are refused with a reason; the rest of the folder is still copied. Names that are not UTF-8 are kept unchanged.
- A remote link to a file is followed. A link to a folder is skipped, unless `sftp.follow_symlinks = true`; loops are detected. Local symbolic links inside a copied folder are skipped.
- Folders deeper than `transfer.max_depth` (64) are refused.
- A folder that cannot be read completely is reported as failed.
- `transfer.verify` is `off`, `length` (default), `remote-hash`, `local` or `full`. `full` reads the file back. A file written through a part file never replaces the destination if it fails verification. The command exits with code 6.
- `sftp.transfer_mode = ascii` converts line endings, so sizes differ and the transfer cannot resume.

## Settings

| Setting | Default | Purpose |
|---|---|---|
| `sftp.remote_start_dir` | `cwd` | Start folder: `cwd` (the shell's folder), `home` or `/` |
| `sftp.local_start_dir` | `~` | Local pane start folder |
| `sftp.follow_terminal_cwd` | `true` | Follow the shell's folder (`OSC 7`) on the same host |
| `sftp.hidden_files` | `true` | Show hidden entries |
| `sftp.default_sort` | `name` | `name`, `size`, `date`, `type` |
| `sftp.columns_sidebar` | `name,size,modified` | Sidebar columns |
| `sftp.columns_page` | `name,size,modified,type` | Files tab columns |
| `sftp.download_dir` | empty | Download folder; see [Download and upload](#download-and-upload) |
| `sftp.preserve_attributes` | `false` | Keep permissions and times |
| `transfer.atomic_replace` | `true` | Transfer through a part file |
| `ssh.sftp_subsystem` | `true` | `false` runs `sftp-server` through `exec` |

The browser remembers the last folder per host, the sort order and the column widths. See the [settings reference](settings-reference.md) for all keys.

## See also

- [File commands](cli/files.md#browse-a-host--emt-sftp)
- [Compare and sync commands](cli/compare-and-sync.md)
- [Settings reference](settings-reference.md)
