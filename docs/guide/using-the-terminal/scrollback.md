# Scrollback, search and copy mode

Read output that has scrolled by, search it, and select text with the keyboard.

← [Using the terminal](../using-the-terminal.md)

## Reading output that has already scrolled by

While you are scrolled back, new output does not move the text you are reading.

| Setting | Default | Effect |
|---|---|---|
| `terminal.scroll_on_output` | `false` | `true` follows new output. |
| `terminal.scroll_on_keystroke` | `true` | A key sent to the shell returns the view to the bottom. |

When output arrives while you are scrolled back, a **↓ N new lines** pill appears over the grid. To return to the bottom, click the pill, press `Shift+End`, or type. The status bar shows how far back you are, for example `history −40`.

### Synchronised scrolling

With broadcast on (`Ctrl+Shift+B`), the panes scroll together.

- The pane that had focus when you turned broadcast on is the source.
- Other panes follow its distance from the live bottom, limited to their own history.
- If you scroll another pane by hand, it leaves the group, and the status bar says which pane left.
- Turn broadcast off and on to bring all panes back into step.

### The scrollbar

`terminal.scrollbar` sets when the scrollbar is drawn:

| Value | Behavior |
|---|---|
| `auto` (default) | While scrolled back, and for `terminal.scrollbar_fade_ms` (1200 ms) after a scroll. With `0`, it is never shown at the bottom. |
| `always` | Always. |
| `never` | Never. |

`ui.scrollbar_width` (6 px) sets the width of the terminal and sidebar scrollbars. The terminal scrollbar is limited to `terminal.padding_px`, so `terminal.padding_px = 0` hides it.

### History size and storage

`terminal.scrollback_lines` (50,000 by default) limits the history. `0` removes the limit, and very large output can then exhaust memory.

| Setting | Default | Effect |
|---|---|---|
| `terminal.scrollback_hot_lines` | 2000 | Newest lines kept uncompressed. Lower it to save memory. |
| `terminal.scrollback_block_lines` | 256 | Lines per compressed block of older history. |
| `terminal.scrollback_spill_lines` | 200000 | Beyond this, history is written to a file and read back when you scroll to it. |
| `terminal.scrollback_spill_dir` | empty | Folder for that file. Empty means the program's state directory. |

The spill file is removed when the session closes. On Linux only your user can read it; on Windows it has the permissions of its folder. If the program is killed, the next start removes the file.

## The scrollback search

Press `Ctrl+Shift+F` to open the search strip over the grid.

| Key or button | Action |
|---|---|
| `Enter`, **Next** | Go to the next older match. |
| `Shift+Enter`, **Previous** | Go to the next newer match. |
| `Esc`, **Close** | Close the strip and remove highlights. |

- The newest match comes first, and the search wraps.
- The count appears in the status bar, for example `3 of 12 for "x"`.
- A wrapped line is searched as one line.
- All visible matches are highlighted: `terminal.search_current` for the current one, `terminal.search_match` for the others.
- Click `.*` for regular expressions and `Aa` for case sensitivity. Both are off by default. The click applies to this window only; the saved defaults are `ui.search_regex` and `ui.search_case_sensitive`.
- An invalid expression shows an error in the status bar and searches nothing.
- Long histories are searched in steps of `ui.search_block_rows` (1000 rows) per frame, so the window stays responsive.
- `ui.search_max_rows` (`0`, the whole history) limits the search to the newest rows. With a limit, the message is `no match for "x" in the last 5000 rows`.

## Copy mode

Press `Ctrl+Shift+Space` to move a keyboard cursor over the screen and the history. Keys do not reach the program while copy mode is on.

| Key | Action |
|---|---|
| `h` `j` `k` `l`, arrows | Move one character or line |
| `w` `b` `e` | Move by word (letters, digits and `_`) |
| `W` `B` `E` | Move by word (any non-space) |
| `0` `^` `$` | Line start, first character, line end |
| `H` `M` `L` | Top, middle, bottom of the screen |
| `g` `g`, `G` | Oldest and newest line |
| `Ctrl+u` `Ctrl+d` | Half a page up and down |
| `Ctrl+b` `Ctrl+f` | A page up and down |
| `v` | Select text |
| `V` | Select whole lines |
| `Ctrl+v` | Select a rectangle |
| `y` | Copy the selection and leave |
| `/` `?` | Search forward and backward |
| `n` `N` | Next and previous match |
| `q`, `Esc` | Leave without copying |

`y` copies like `Ctrl+Shift+C`, with the same size limit and confirmation. `/` and `?` use the scrollback search.

`terminal.copy_mode_key` changes the shortcut. `terminal.copy_mode_keys = false` turns copy mode off and gives the shortcut back to your program.

## See also

- [The mouse and the menus](mouse.md)
- [Tabs, panes and the sidebar](tabs-and-panes.md)
