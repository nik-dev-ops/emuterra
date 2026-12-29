# The keyboard

Window shortcuts, keys in text fields and dialogs, and keyboard-only navigation. You can change shortcuts in **Settings → Keybindings…**, and run `emt keybinds list` to print them.

← [Using the terminal](../using-the-terminal.md)

## When a text field has the keyboard

A focused text field (search box, scrollback search, settings, dialogs) takes every key. Nothing reaches the shell. Click in the field to focus it, and click outside to release it. Only `Ctrl+Q` (quit) and `F1` (help) still work. In a dialog, `F1` shows the dialog's own help text instead of the Help page.

In a field, drag to select a range, double-click for a word, and triple-click for the whole value.

| Keys | Action |
|---|---|
| `Ctrl+A` | Select all |
| `Ctrl+C`, `Ctrl+Insert` | Copy |
| `Ctrl+V`, `Shift+Insert` | Paste, replacing the selection |
| `Ctrl+X`, `Shift+Delete` | Cut |
| `Left` `Right` `Home` `End` | Move the caret; add `Shift` to select. In multi-line fields, `Shift+Up` and `Shift+Down` select lines. |
| `Ctrl+Left`, `Ctrl+Right` | Move by word; add `Shift` to select |
| `Ctrl+Home`, `Ctrl+End` | Start or end of the text; add `Shift` to select |
| `Backspace`, `Delete` | Delete the selection or one character |
| `Ctrl+Backspace`, `Ctrl+Delete` | Delete a word |
| `Ctrl+Z`, `Ctrl+Y`, `Ctrl+Shift+Z` | Undo and redo |

Password fields do not copy or cut, keep no undo history, and treat the value as one word.

In the sidebar search box, `Up`, `Down`, `PageUp` and `PageDown` move through the matches, and `Enter` opens the chosen one. See [search in the sidebar](../managing-hosts.md#search-in-the-sidebar).

**Rename tab** starts with the current title selected. Leave it empty to restore the session name.

## Window shortcuts

| Keys | Action | Setting and default |
|---|---|---|
| `Ctrl+Q` | Quit. Asks first if a session is open and `general.confirm_close_with_sessions` is on. | `terminal.quit_key` = `ctrl+q` |
| `Ctrl+Shift+W` | Close the active tab or page. A live SSH session, or a tab with unfinished transfers, asks first. After the last session tab, **Home** is shown; with `ui.home_tab = false`, the window closes. | `terminal.close_tab_key` = `ctrl+shift+w` |
| `Ctrl+Shift+T` | Reopen the last closed tab, or open a local session | `terminal.new_tab_key` = `ctrl+shift+t` |
| `Ctrl+Tab` | Next tab, including Home | `terminal.next_tab_key` = `ctrl+tab` |
| `Ctrl+Shift+Tab` | Previous tab | `terminal.prev_tab_key` = `ctrl+shift+tab` |
| `Ctrl+Alt+Right` | Focus the next pane, in reading order | `terminal.next_pane_key` = `ctrl+alt+right` |
| `Ctrl+Alt+Left` | Focus the previous pane | `terminal.prev_pane_key` = `ctrl+alt+left` |
| `Ctrl+Shift+Right` | Swap the pane with the next one | `terminal.swap_pane_next_key` = `ctrl+shift+right` |
| `Ctrl+Shift+Left` | Swap the pane with the previous one | `terminal.swap_pane_prev_key` = `ctrl+shift+left` |
| `Ctrl+Shift+N` | New window with a local shell | `terminal.new_window_key` = `ctrl+shift+n` |
| `Ctrl+Shift+D` | Move the focused pane to a new window | `terminal.detach_pane_key` = `ctrl+shift+d` |
| `Ctrl+Shift+C` | Copy the selection | `terminal.copy_key` = `ctrl+shift+c` |
| `Ctrl+Shift+V` | Paste | `terminal.paste_key` = `ctrl+shift+v` |
| `Ctrl+Shift+F` | Search the scrollback | `ui.search_key` = `ctrl+shift+f` |
| `Ctrl+Shift+S` | Focus the sidebar filter, expanding the sidebar if needed | `ui.session_browser_key` = `ctrl+shift+s` |
| `Ctrl+Shift+P` | Focus the sidebar search box | `ui.quick_connect_key` = `ctrl+shift+p` |
| `Ctrl+Shift+J` | Collapse or show the sidebar | `ui.sidebar_toggle_key` = `ctrl+shift+j` |
| `Ctrl+Shift+U` | Open the tunnels panel | `ui.tunnels_key` = `ctrl+shift+u` |
| `Ctrl+Shift+Y` | Command palette: actions, hosts, tabs, panes, settings and recent destinations. Also *Tools → Command palette…*. `Up`/`Down`, `Enter`, `Esc`. | `ui.command_palette_key` = `ctrl+shift+y` |
| `Ctrl+Shift+I` | Open the AI palette. Nothing is sent until you act. | `ai.palette_key` = `ctrl+shift+i` |
| `F1` | Help | `ui.help_key` = `f1` |
| `F12` | Performance overlay: frame time, input latency, memory | `ui.overlay_key` = `f12` |
| `Ctrl+F10` | Open the menu bar | `ui.menu_bar_key` = `ctrl+f10` |
| `Ctrl+F6` | Move focus to the next region | `ui.focus_region_key` = `ctrl+f6` |
| `Ctrl+Shift+F6` | Move focus to the previous region | `ui.focus_region_back_key` = `ctrl+shift+f6` |
| `Ctrl+Shift+E`, `Ctrl+Shift+O` | Split side by side, stacked | `terminal.split_vertical_key`, `terminal.split_horizontal_key` |
| `Ctrl+Shift+B` | Broadcast to the selected tabs | `terminal.broadcast_key` = `ctrl+shift+b` |
| `Ctrl+Shift+X` | Run on many hosts | `ui.parallel_key` = `ctrl+shift+x` |
| `Ctrl+Shift+R` | Reload the SSH configuration and bookmarks | `ui.reload_ssh_config_key` = `ctrl+shift+r` |
| `Ctrl+Shift+A` | Select all | `terminal.select_all_key` = `ctrl+shift+a` |
| `Ctrl+Shift+Home`, `Ctrl+Shift+End` | Select from the cursor to the line start or end | `terminal.select_to_line_start_key`, `terminal.select_to_line_end_key` |
| `Ctrl+Shift+L` | Clear scrollback | `terminal.clear_scrollback_key` = `ctrl+shift+l` |
| `Ctrl+Shift+Space` | Copy mode | `terminal.copy_mode_key` = `ctrl+shift+space` |
| `Alt+Up`, `Alt+Down` | Previous, next prompt | `terminal.prev_prompt_key`, `terminal.next_prompt_key` |
| `Ctrl+Shift+M` | Mark a prompt | `terminal.mark_prompt_key` = `ctrl+shift+m` |
| `F3` | Type the last command again | `terminal.rerun_key` = `f3` |
| `Ctrl+plus` | Larger terminal font | `terminal.zoom_in_key` = `ctrl+plus` |
| `Ctrl+minus` | Smaller terminal font | `terminal.zoom_out_key` = `ctrl+minus` |
| `Ctrl+0` | Reset the terminal font size | `terminal.zoom_reset_key` = `ctrl+0` |

Other keys:

- `Shift+PageUp`, `Shift+PageDown` and `Shift+Home` scroll the history. `Shift+End` returns to the live bottom.
- `Shift+Insert` pastes.
- The prompt keys reach your program when they have nothing to do. See [prompts](paste.md#the-prompts).
- `Ctrl+Z` undoes a deleted bookmark, empty folder, tunnel or macro while the **Undo** notice is visible (about eight seconds).

Bindings are case-insensitive: `ctrl+shift+f` and `Ctrl+Shift+F` are the same. `Ctrl+Shift+plus` and `Ctrl+=` count as `Ctrl+plus`. If two actions share a key, quit wins over close tab.

`Ctrl+W` and `Ctrl+P` are not bound by default, so your shell keeps them.

## Help

`F1`, the **Help** menu and the **Help** toolbar button open the Help page in its own tab. Press `F1` again to close it. It lists the bindings with your current keys, then the mouse gestures. Scroll it with the wheel, `Up`/`Down` or `PageUp`/`PageDown`.

## Dialogs and panels

While a dialog is open, no key or click reaches your shell. Output keeps arriving behind it, and the window is dimmed.

- `Tab` and `Shift+Tab` move between fields, check boxes and buttons, and wrap around. `Up`/`Down` stop at the ends.
- `Esc` closes the dialog. The title-bar close button does the same; a dialog that asks a question treats both as refusal.
- A click places the caret, ticks a box, presses a button or opens a list.
- A click outside closes a dialog that only shows information and has nothing to press. It does nothing for a question, such as a password or host-key prompt.
- Drag the title bar to move a dialog. A dialog in its own window opens where you last left it, or centred on the terminal window the first time. A sheet inside the window opens centred each time.

**Help → About Emuterra** shows the version, the paths of `settings.toml`, the SSH configuration, `bookmarks.toml` and the log folder, and the current theme and fonts.

The sidebar filter accepts queries such as `user:`, `group:`, `port:` and `host:`. See [managing hosts](../managing-hosts.md#the-query-language).

The sidebar tree keys (`Up`, `Down`, `Enter`, `Esc`) work only while a row is selected. `Alt+Up` and `Alt+Down` move that row among its neighbors, and `Shift+F10` opens its menu. `Ctrl+Up`, `Ctrl+Down` and `Ctrl+Enter` still go to your shell.

## The keyboard without a pointer

`Ctrl+F6` cycles **Terminal → Tree → Tabs → Side tabs → Status**; `Ctrl+Shift+F6` goes backward. A focus ring shows where keys go (`ui.focus_ring`, `ui.focus_ring_px`).

| Region | Keys |
|---|---|
| Terminal | All keys go to your program. |
| Tree | `Up`/`Down` select, `Enter` opens a row or folds a folder, `Esc` returns to the terminal. |
| Tabs | `Left`/`Right` move, `Enter` shows the tab, `Delete` closes it (not Home), `Shift+F10` opens its menu, `Esc` returns. |
| Shell selector and `+` | Press `Right` past the last tab to reach the shell selector, then again for `+`. `Enter` or `Space` opens the shell list, or a local tab. |
| Side tabs | Arrows move, `Enter` or `Space` selects, `Tab` or `Down` enters the panel, `Esc` returns. |
| Status bar | `Enter` or `Space` opens the details of status notes, if there are any. `Esc` returns. |

While the tab strip has the keyboard, nothing reaches your program.

Opening a session moves the keyboard to the new terminal. Clicking the **Tools** or **Macros** side tab focuses the strip; press `Down` or `Tab` to enter the panel. In the panel, use `Enter`, `F2` or `E`, `Delete`, `Shift+F10` and `Esc`.

### Menus

`Ctrl+F10` opens the first menu. `Up`/`Down` move, `Left`/`Right` change menus, `Enter` chooses and `Esc` closes. `Alt` plus a menu's underlined letter opens that menu. Any other key closes the menu and goes nowhere. See [the menu bar](mouse.md#the-menu-bar).

Each toolbar button has a keyboard route through a menu or a shortcut, except the extra choices in the **Split** button's menu: single terminal mode and what a new pane opens.

## The file pane's keys

These keys apply in the **Files** tab (**Sessions → Files…**) and do not conflict with terminal keys. The SFTP side tab takes most of the same keys, including download, upload, new file, new folder, rename, delete and the path list. It also moves with `Up`/`Down`/`Home`/`End`, jumps to an entry as you type, and reaches the transfer panel with `Tab`. See [files and transfers](../file-transfer.md#what-the-pane-does).

| Key | Action | Setting and default |
|---|---|---|
| `F5` | Copy to the other pane | `sftp.copy_key` = `f5` |
| `F6` | Move to the other pane | `sftp.move_key` = `f6` |
| `F2` | Rename | `sftp.rename_key` = `f2` |
| `Ctrl+Shift+N` | New folder | `sftp.new_folder_key` = `ctrl+shift+n` |
| `Delete` | Delete the selection | `sftp.delete_key` = `delete` |
| `Ctrl+R` | Refresh | `sftp.refresh_key` = `ctrl+r` |
| `Ctrl+H` | Show or hide hidden entries | `sftp.hidden_key` = `ctrl+h` |
| `Ctrl+A` | Select all | `sftp.select_all_key` = `ctrl+a` |
| `Ctrl+I` | Invert the selection | `sftp.invert_key` = `ctrl+i` |
| `Ctrl+F` | Filter by name | `sftp.filter_key` = `ctrl+f` |
| `Ctrl+L` | Edit the path | `sftp.path_key` = `ctrl+l` |
| `Backspace` | Parent folder | `sftp.parent_key` = `backspace` |
| `F9` | Sync the panes | `sftp.sync_key` = `f9` |
| `F7` | New folder (Files page) | `sftp.page_new_folder_key` = `f7` |
| `F8` | Delete (Files page) | `sftp.page_delete_key` = `f8` |
| `Insert` | Select and move down | `sftp.select_next_key` = `insert` |
| `Ctrl+F4` | Change the sort column and direction | `sftp.sort_key` = `ctrl+f4` |
| `Ctrl+D` | Download | `sftp.download_key` = `ctrl+d` |
| `Ctrl+U` | Upload | `sftp.upload_key` = `ctrl+u` |
| `Shift+F4` | New empty file | `sftp.new_file_key` = `shift+f4` |
| `Ctrl+Shift+C` | Copy full paths (the folder if nothing is selected) | `sftp.copy_path_key` = `ctrl+shift+c` |
| `Ctrl+Enter` | Type the paths at the terminal prompt without `Enter` | `sftp.path_to_terminal_key` = `ctrl+enter` |
| `Alt+Down` | Open the path list | `sftp.path_menu_key` = `alt+down` |
| `Ctrl+C` | Copy the selected paths, one per line | `sftp.copy_selection_key` = `ctrl+c` |
| `Ctrl+V` | Transfer the clipboard's paths into the focused pane | `sftp.paste_key` = `ctrl+v` |

Pasting into the remote pane uploads; pasting into the local pane downloads. Names from a server or the clipboard are treated as data. Each pasted path keeps its last component as the file name. A name that is empty, `.` or `..`, holds control characters or is not a legal file name on this computer is refused with a reason.

## See also

- [The mouse and the menus](mouse.md)
- [Tabs, panes and the sidebar](tabs-and-panes.md)
- [Files and transfers](../file-transfer.md)
