# Limits

The limits of the terminal window that are worth knowing before you rely on a feature.

| Area | Limit |
|---|---|
| Inline images | The kitty graphics and iTerm2 (`OSC 1337`) protocols are supported. Sixel is not. You cannot save, copy or zoom an image. A window drawn by the CPU cannot draw images. |
| Tabs | You cannot drag a tab out of the window. Use **Move to new window**. |
| Latency in the status bar | Not shown for local shells, serial lines or sessions through a jump chain. |
| Command list | A history of more than 50,000 lines is refused. |
| Prompt integration | `cmd.exe` marks prompts only, so its command list stays empty. |
| URLs | Only `http`, `https` and `ftp`; `file` only with `terminal.url_allow_file`. A URL longer than 2048 characters is refused. |
| Paste analysis | A warning, not a security boundary. See [Paste](paste.md#paste). |

## Synchronized output

Between `CSI ? 2026 h` and its reset, the window keeps drawing the previous frame, so full-screen programs do not flicker. `terminal.sync_output_timeout_ms` (150 ms by default) ends the hold. `0` holds until the program resets the mode.

## See also

- [Paste and prompts](paste.md)
- [What the terminal shows](display.md)
