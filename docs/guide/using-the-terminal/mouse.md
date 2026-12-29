# The mouse and the menus

Menus, mouse gestures, selecting and copying, the status bar and the command list.

← [Using the terminal](../using-the-terminal.md)

## The menu bar

| Menu | Items |
|---|---|
| **Terminal** | **New local shell**, **New window**, **Commands…**, **Shell integration…**, **Close tab**, **Close all tabs**, **Exit** |
| **Sessions** | **New session…**, **Manage hosts…**, **Import from SSH config…**, **Import from another program…**, **Session browser**, **Export sessions…**, **Files…** |
| **View** | **Show sidebar**, **Clear scrollback**, splits, **Tile tabs** layouts, **Multi-execution mode**, **Single view**, **AI agent activity** |
| **Tools** | **Generate key…**, **SSH config diagnostics…**, **Tunnels…**, **Run on many hosts…**, **Command palette…** |
| **Settings** | **Preferences…**, **Keybindings…**, **Show technical names**, **Copy key** |
| **Macros** | **Record macro…**, **Macro library…**, **Stop recording** |
| **Help** | **Help**, **Getting started**, **About Emuterra**, **Check for updates…**, **Licenses** |

See [managing hosts](../managing-hosts.md), [importing hosts](../importing-hosts.md), [new session](../new-session.md) and [macros](../macros.md).

- Click a title to open its menu. While a menu is open, move the pointer along the bar to switch menus. Click the title again to close it; a menu you reached by moving stays open on the first click.
- With a menu open, `Up`/`Down` move, `Left`/`Right` change menus, `Enter` chooses, `Esc` closes, and an underlined letter highlights its row. Other keys close the menu and reach neither the window nor your shell.
- `Alt` plus a menu's underlined letter opens it: `Alt`+`T`, then `n`, opens a local shell. `Ctrl+Alt` is not used, because it is `AltGr` on many layouts.
- The shortcut shown beside a row is your configured one.

## The mouse

### Right click

| Gesture | Action |
|---|---|
| Right click | `terminal.right_click_action`: `paste` (default), `menu` or `none` |
| `Ctrl`+right click | Always opens the context menu |
| `Shift`+right click | Always pastes |

On the tab strip, a right click opens the tab's menu. Right and middle clicks on a page such as Files or Settings never paste into the session behind it.

### Middle click

| Gesture | Action |
|---|---|
| Middle click on the grid | `terminal.middle_click`: `paste` (default), `copy` or `none`. Press and release must both be over the grid. |
| `Alt`+middle click | Always copies |

### Selecting

| Gesture | Action |
|---|---|
| Drag | Select text. `terminal.selection_drag`: `stream` (default) or `block`. |
| `Alt`+drag | Use the other mode |
| Double click | Select a word. `terminal.double_click_word_chars` lists characters that belong to words. |
| Triple click | Select a line, including wrapped rows |

`web-1.example.com` and `/usr/local/bin` select whole. The selection is painted with `terminal.selection_color`.

A selection is cleared by a new click in the terminal, `Escape`, entering copy mode, a change of the terminal's width, its lines leaving the history (also when you clear the scrollback), switching to or from the alternate screen, or closing the pane. Typing other keys does not clear it.

While a program such as `vim` or `htop` uses the mouse, hold `terminal.mouse_bypass_modifier` (`Shift`) to select.

### Copying

| Gesture | Copies |
|---|---|
| `Ctrl+Shift+C`, **Copy**, `Alt`+middle click | Plain text |
| **Copy with colors** | HTML and plain text |
| **Copy as HTML** | HTML source as text |

- Wrapped lines are copied as one line, and trailing blanks are removed.
- Colors are those currently in the pane.
- `terminal.copy_on_select` (on by default) copies when you finish dragging. Selecting also sets the primary selection on Linux, for middle-click paste.
- With nothing selected, you see `copy: nothing is selected`.
- A copy over `terminal.copy_max_bytes` (10 MiB; `0` for no limit) asks first. The limit applies to text and HTML separately, and the panel says which one passed it.
- If the selected rows are gone, the copy is refused and the clipboard is unchanged.

To select and copy with the keyboard, use [copy mode](scrollback.md#copy-mode).

### The context menu

Open it with `Ctrl`+right click, or right click when `terminal.right_click_action = "menu"`.

| Item | Shortcut | Action |
|---|---|---|
| **Copy**, **Copy with colors**, **Copy as HTML** | `Ctrl+Shift+C` (Copy) | See [Copying](#copying) |
| **Paste**, **Paste and import** | `Ctrl+Shift+V` | Both paste. The status bar reports the number of bytes or the reason it failed. |
| **Select all** | `Ctrl+Shift+A` | All history and screen |
| **Select word**, **Select line** | | At the pointer |
| **Select to line start**, **Select to line end** | `Ctrl+Shift+Home`, `Ctrl+Shift+End` | From the cursor |
| **Clear scrollback** | `Ctrl+Shift+L` | |
| **Find…** | `Ctrl+Shift+F` | [Search](scrollback.md#the-scrollback-search) |
| **Split here** | | Split the pane under the pointer along its longer side |
| **Split vertically**, **Split horizontally** | `Ctrl+Shift+E`, `Ctrl+Shift+O` | Split. An SSH pane opens a new session to the same host; a local pane opens a local shell. |
| **Mark prompt** | `Ctrl+Shift+M` | [Prompts](paste.md#the-prompts) |
| **Re-run last command** | `F3` | Types it without `Enter` |
| **Ask AI…** | `Ctrl+Shift+I` | [AI palette](../ai.md) with the selection as context; needs a selection with text |
| **Syntax highlighting**, **Syntax definitions…** | | [Highlighting](display.md#syntax-highlighting) |
| **Move to window…** | | Move the pane to another window |

Change shortcuts with the `terminal.select_all_key`, `terminal.select_to_line_start_key`, `terminal.select_to_line_end_key`, `terminal.clear_scrollback_key`, `terminal.broadcast_key`, `ui.search_key` and related settings. `emt keybinds list` prints them all.

A split is refused if either half would be smaller than `ui.split_min_cols` or `ui.split_min_rows`.

In the menu, arrows move, `Enter` chooses, `Esc` closes, and a row's underlined letter highlights it. Other keys close the menu and are not sent to the shell. The menu opens above the pointer when there is no room below.

### The wheel

| Gesture | Action |
|---|---|
| Wheel | Scroll the scrollback: `terminal.wheel_lines` (3) lines per notch × `terminal.wheel_multiplier` (1.0) |
| `Shift`+wheel | Scroll the history a page at a time |
| `Ctrl`+wheel | Zoom the part of the window you clicked last. See [Zoom](display.md#zoom). |
| Wheel over the sidebar | Scroll the session tree |
| Wheel over the tab strip | Move the strip by one tab |

If the terminal has nothing to scroll, the wheel over it scrolls the sidebar tree.

### What a program can ask the mouse for

Programs can request mouse events (modes `9`, `1000`, `1002`, `1003`; encodings X10, `1005`, `1006`, `1015`, `1016`). Positions that an encoding cannot represent (beyond column or row 223 in X10) are not reported.

| Setting | Default | Effect |
|---|---|---|
| `terminal.mouse_reporting` | `true` | `false` ignores all mouse requests. |
| `terminal.mouse_bypass_modifier` | `shift` | Hold to keep the pointer for the window: `shift`, `alt` or `none`. |
| `terminal.mouse_motion_max_hz` | `120` | Maximum motion reports per second. |
| `terminal.alt_scroll` | `true` | On the alternate screen without mouse reporting, the wheel sends cursor keys. |
| `terminal.focus_reporting` | `true` | Report window focus changes to programs that ask (mode `1004`). |

Only the terminal area belongs to programs; the sidebar, tab strip and menus stay with the window.

## The status bar

From left to right: a status dot (green connected, red failed, grey local), the session name, messages (notes, history position, hovered URL), then indicators and the clock.

| Indicator | Meaning |
|---|---|
| `23 ms` | SSH round-trip time, measured every five seconds. `<1 ms` under one millisecond. Not shown for local shells, serial lines or jump chains. |
| `tunnels: 2` | Number of running tunnels. Click to open the Tunnels panel. |
| `⚠ legacy` | The session uses a legacy algorithm (such as `ssh-rsa`, `3des-cbc`, `aes128-cbc`, `hmac-sha1` or SHA-1 key exchange). Hover to see which. |

## The command list

**Terminal → Commands…** lists the commands run in the focused pane, newest first, with exit status (or **running**) and how many lines ago. Press `Enter` to jump to the prompt; `Home` and `End` go to the newest and the oldest command. Rest the pointer on a cut cell to see the whole text.

The list needs [shell integration](paste.md#shell-integration). A history over 50,000 lines is refused with a message.

## See also

- [The keyboard](keyboard.md)
- [Scrollback, search and copy mode](scrollback.md)
- [Tabs, panes and the sidebar](tabs-and-panes.md)
