# Tabs, panes and the sidebar

Manage the sidebar, tabs, split panes, the tile view, broadcast and extra windows.

← [Using the terminal](../using-the-terminal.md)

## The sidebar

- **Resize:** drag its right edge (`ui.splitter_hit_px`, 6 px). Width is `ui.sidebar_width` (320 px, 160–1200), at most `ui.sidebar_max_fraction` (0.6) of the window. The new width is saved when you release.
- **Collapse or show:** the **Sessions** side tab, `Ctrl+Shift+J` or **View → Show sidebar**. The state is remembered.
- A narrow window collapses the sidebar; the terminal keeps at least one column.
- Rest the pointer on the edge for `ui.tooltip_delay_ms` (500 ms) to see a resize hint.

Right-click a host for **Connect**, **Edit session…**, **Duplicate**, **Rename…**, **Move to folder…**, **Delete…** and key and password actions. See [the host panel](../host-panel.md) and [managing hosts](../managing-hosts.md#the-trees-right-click-menu).

### Host icons and open sessions

A green dot on a host icon means the host is open. Click it to go to its first tab; no new session starts.

Set an icon in `bookmarks.toml`:

```toml
[[bookmark]]
name = "web-1"
hostname = "192.0.2.10"
icon = "servers"
```

Useful icon names include `host`, `local`, `session`, `servers`, `tools`, `sessions`, `view`, `split`, `multiexec`, `tunneling`, `packages`, `settings`, `help`, `exit`, `macros`, `home`, `sftp`, `folder`, `folder_open`, `close`, `add` and `search`. An unknown name uses the default icon, and the status bar says so.

## Tabs

- **Home** is pinned at the left and has no session. `ui.home_tab = false` removes it.
- Close a tab with `Ctrl+Shift+W` or a middle click. Closing the last session tab shows Home.
- **Close all** on the toolbar closes every tab and page and leaves the window open. It is also in the **Terminal** menu and in a tab's right-click menu. If a tab holds a live connection, Emuterra asks once first.
- A tab title is the host alias, or for a local shell the title the shell reports (else `Local`, `Local 2`, …). Drag tabs to reorder them. Rest the pointer on a cut title, or a cut pane header, to see it whole. Renaming a host from the sidebar also renames its open tabs that still carry the old name.
- The shell selector beside `+` sets the shell that `+` and `Ctrl+Shift+T` open, until you change it. **New local shell** uses the default. The list starts with the default shell. Windows adds Command Prompt, PowerShell, PowerShell 7 and WSL, where installed; Linux adds the entries in `/etc/shells`.
- Right-click a tab (or `Shift+F10`) for **Broadcast to this tab**, **Rename tab…**, **Tab color** (eight colors or **None**), **Move to new window**, **Close tab**, **Close all tabs** and **Reopen closed tab**. Titles and colors are saved with the layout, and the tooltip still shows the destination.
- The window remembers up to ten closed tabs, with their splits. Remote panes reconnect; local panes start a new shell.
- A background tab with output or a finished command shows `!`. Turn it off with `ui.background_activity`.
- `Ctrl+Shift+R` (`ui.reload_ssh_config_key`) reloads the SSH configuration and bookmarks.

### When a session ends or a connect fails

- **Connection lost or closed:** the tab shows a warning icon and a tooltip with the reason. Output stays. Click **Reconnect**, or press `R`, `Enter` or `Space`. `Esc` dismisses the button.
- **Automatic reconnect** (`ssh.auto_reconnect`, off by default) retries with increasing delays from `ssh.reconnect_base_ms` (500) to `ssh.reconnect_max_ms` (8000). Reconnect reuses credentials from memory and checks the host key again. `Esc`, a cancelled question or a rejected host key stops the retries, and `R` or `Enter` starts them again. A shell that ended with an exit status (`exit`, `Ctrl+D`) is not reconnected by itself.
- **Silent server:** `ssh.keepalive_interval_secs` (30; `0` off) and `ssh.keepalive_retries` (3) end a dead connection.
- **Connect fails:** a new tab shows the reason and a **Retry** button (`R`, `Enter` or `Space`).
- **Closing the window** saves tabs and splits to `layout.toml`. The next start restores them (`general.restore_layout_on_start`, on by default). Remote panes wait for `Enter` or `R`, unless `general.restore_connect = "connect"`.

Each SSH tab keeps its own SFTP side tab location.

### Many tabs

Tabs shrink together from 220 px to 96 px. Beyond that, the strip scrolls with arrows (hold to repeat) or the wheel. The active tab is kept in view.

## The tile view and MultiExec

The tile view shows one tile per tab.

- **MultiExec** (toolbar) selects every connected tab, turns broadcast on and shows a grid: 1, 2 columns, 2×2, 3×3 or 4×4, with pages beyond 16.
- **View → Tile tabs — 2×2** and the other **Tile tabs** rows open a grid with broadcast off.
- A tile shows the tab's focused pane. Your splits come back when you leave.
- Click a tile to focus it. Its cross closes the tab.
- The **Exclude "title" from MultiExec mode** check box removes a tile from the broadcast without moving the keyboard.
- Change pages with the arrows or the wheel on the top bar.
- Keys go to the selected tiles, including `Ctrl+C` and `Ctrl+D`. `Ctrl+F10` (menu bar), `Ctrl+Shift+B`, and the copy and paste keys stay with the window.
- `Esc` first stops broadcast, then closes the grid. **Exit**, **View → Single view** and the **MultiExec** button also leave.
- Paste (keys, right or middle click, menu) reaches every selected tile. A risky paste asks once. Each program gets bracketed paste only if it asked.
- Each remote pane reports its new size to its server.

Leaving keeps your tab selection and restores the previous layout.

## Broadcasting across tabs

`Ctrl+Shift+B` sends what you type to every selected tab. `Esc` stops it.

- All tabs start selected. Deselect one from its right-click menu. Selected tabs show a dot.
- The tab you type in always receives input, even if deselected.
- A split tab receives input in all its panes. The status bar shows `BROADCAST: N tabs`.
- `Ctrl+C` also goes to every selected pane. Window shortcuts stay local.
- With no tab selected, broadcast does not turn on.
- The selection is not saved.

See also [synchronized scrolling](scrollback.md#synchronised-scrolling).

## Panes

A tab can hold several panes; the tab title names the focused pane and counts the others, such as `web-1 +3`.

| Action | How |
|---|---|
| Split side by side, stacked | `Ctrl+Shift+E`, `Ctrl+Shift+O` |
| Split the pane under the pointer | **Split here** |
| Four panes | **View → Split into four** (no shortcut) |
| Focus next or previous pane | `Ctrl+Alt+Right`, `Ctrl+Alt+Left` |
| Swap panes | `Ctrl+Shift+Right`, `Ctrl+Shift+Left` |
| Resize | Drag the divider |

Any pane can be split again. A closed pane's space goes to its neighbor. A split is refused below `ui.split_min_cols` or `ui.split_min_rows`.

The toolbar **Split** button offers **Single terminal mode** (closes the other panes), **Split vertically**, **Split horizontally** and **Split into four**. It also sets what new panes open: the same host (default), a local shell, or a bookmark you pick once.

## Moving a pane to another window

The session and its scrollback move with the pane.

- `Ctrl+Shift+D` or a tab's **Move to new window** moves the focused pane to a new window.
- **Move to window…** lists other windows and **New window**. The pane arrives as a new tab. Use it again to move it back.
- **Terminal → New window** (`Ctrl+Shift+N` or `emt open --new-window`) opens a window with a new local shell.
- A window with one pane has nothing to detach.

Closing a window with open sessions asks first (`general.confirm_close_with_sessions`, on by default). Other windows stay open.

Closing a tab, pane or window with unfinished transfers also asks, and says how many it will cancel. For a window or the program, `ui.confirm_quit = false` turns every question off.

## See also

- [The keyboard](keyboard.md)
- [The mouse and the menus](mouse.md)
