# Accessibility and screen readers

Emuterra publishes an accessibility tree that screen readers on Windows and Linux can read. Screen-reader behaviour has not been verified with NVDA, Narrator or Orca.

## What screen readers can reach

The tree is built when a screen reader asks for it and follows what is on screen:

- menu bar, toolbar, side tabs, open tabs and their buttons;
- the sidebar search box and host tree, including badges and live-session markers;
- **Tools** tunnels and **Macros** rows and actions;
- the SFTP pane, Home page and empty states;
- the visible rows of the terminal (not the scrollback);
- the open dialog, with each row's name and role;
- context menus and the status strip.

Notices and connection state are announced as polite live regions.

## Keyboard use

`Ctrl+F6` (`ui.focus_region_key`) moves the keyboard between terminal, sidebar tree, tab strip, side strip and status strip. In the side strip, `Tab` enters the panel, so **Tools** and **Macros** work without a mouse.

## Turn the tree off

```toml
# settings.toml
[ui]
screen_reader = "off"
```

| `ui.screen_reader` | Effect |
|---|---|
| `auto` (default), `on` | Publish the tree when a screen reader asks |
| `off` | No tree at all |

The change applies after a restart.

## Pointer target size

`ui.density` affects the size of targets in lists:

| Density | Rows |
|---|---|
| `comfortable` (default) | 20 px rows with 4 px spacing in the session tree and file lists |
| `compact` | 16 px rows, no spacing |
| `dense` | 12 px rows, no spacing |

If you need larger targets, keep `comfortable`.

## Limits

- The tree is read-only: activating a control from a screen reader does nothing. Use the keyboard or mouse.

## See also

- [Settings reference](settings-reference.md)
- [Keyboard](using-the-terminal/keyboard.md)
