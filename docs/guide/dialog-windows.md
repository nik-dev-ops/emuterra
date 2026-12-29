# Dialog windows

Panels that ask a question or show a list (new session, server keys, paste confirmation, key rotation, **Move to window** and so on) open as their own windows, owned by the terminal window. Settings, Files, Help, Hosts, Keybindings, Diagnostics, Commands and Home are tab pages.

## Where dialogs open

`ui.dialog_windows` controls this:

| Value | Behaviour |
|---|---|
| `auto` (default) | Separate window on Windows and X11; sheet inside the window on Wayland |
| `windows` | Always a separate window |
| `in_window` | Always a sheet inside the window |

On Windows, a separate window stays above the terminal window and has no taskbar button. On X11 it is marked as a dialog, and your window manager decides where it goes. It closes with the terminal window. While it is open, the terminal window does not take keys.

## Size and position

- A dialog opens at the size of its content, centred on the terminal window and kept on screen.
- Confirmations, prompts and small forms have a fixed size.
- Dialogs with a table, list or multi-line field (such as **Edit session**, **Server keys**, **Move to window**, **Rotate the keys in this folder** and the crash report) can be resized. They have a minimum size at which all controls stay reachable.
- Long table cells are shortened in the middle (fingerprints) or at the end (comments).

For resizable dialogs, size and position are remembered per kind of panel in `ui-state.json` beside `settings.toml`. The size follows the scale of the display the dialog opens on. Fixed dialogs remember only their position.

## Buttons and keys

Buttons are at the bottom right: the main action first, then other actions, then **Cancel** or **Close**. `Enter` runs the main action; when it destroys something, **Cancel** is the default. `Esc`, the close button and `Alt+F4` cancel. A `?` button and a status line are on the left, and some dialogs put extra commands there.

The Settings tab has **OK** and **Cancel**.

## See also

- [Settings reference](settings-reference.md)
- [Configuration](configuration.md)
