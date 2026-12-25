# What the terminal shows

Zoom, the cursor, images, syntax highlighting, links, the clipboard and colors.

← [Using the terminal](../using-the-terminal.md)

## Zoom

| Keys | Action |
|---|---|
| `Ctrl+plus`, `Ctrl+minus` | Terminal font larger or smaller |
| `Ctrl+0` | Back to `terminal.font_size` |
| `Ctrl`+wheel | Zoom the part clicked last: the terminal font, or the whole interface if you last clicked outside the terminal |

Font steps multiply by `terminal.font_zoom_step` (1.1), within `terminal.min_font_size` (8) and `terminal.max_font_size` (48). Interface zoom scales text, icons, bars and dialogs, within 0.5 to 4.

Zoom is not saved. To keep a size, set `terminal.font_size` or `ui.ui_scale`. At a limit, the status bar says so, for example `the font is already at its 48 pt limit`.

## Font and cursor

| Setting | Default | Effect |
|---|---|---|
| `terminal.font_family` | `Consolas` | Any installed monospace font. Empty uses the bundled JetBrains Mono. |
| `terminal.font_size` | 9.75 | Points, 4 to 96. |
| `terminal.cursor_style` | `block` | `block`, `bar`, `underline` or `hollow`. |
| `terminal.cursor_blink` | `true` | With `terminal.cursor_blink_ms` (530). |
| `terminal.bell` | `visual` | `off`, `visual`, `sound` or `both`. |

An unfocused window always shows a hollow cursor. Typing restarts the blink.

## Inline images

With `images.actions = "click"` (default), you can click an image to select it. `Enter` then shows a status note that names image actions. The actions are not available yet: you cannot save, copy or zoom an image. With `none`, you cannot select images.

A window drawn by the CPU cannot draw inline images and shows a placeholder.

`images.protocols` lists the protocols and their priority; the default is `["kitty", "iterm2"]`.

| Value | Effect |
|---|---|
| `["kitty", "iterm2"]` | Each image uses its own protocol's cursor placement. |
| `["iterm2", "kitty"]` | Every image follows iTerm2 rules. |
| `["kitty"]` | iTerm2 images are refused, and the status bar says why. |
| `["iterm2"]` | Every image follows iTerm2 rules. |

Unknown names are ignored. With no known name, no image is shown.

## Syntax highlighting

Highlighting is on by default. It colors keywords, addresses and other patterns in output with your palette colors.

`terminal.syntax` takes `none`, `standard` (default), `unix-shell`, `cisco`, `perl`, `sql` or `custom-1` to `custom-8`.

The `standard` definition:

| Style | Highlights |
|---|---|
| Underline | URLs |
| Red | Errors and refusals (`error`, `failed`, `denied`) |
| Green | Success (`success`, `accepted`, `enabled`) |
| Yellow | Warnings and stops (`warning`, `not found`, `refused`) |
| Blue | Paths such as `/dev/null` and bracketed numbers |
| Magenta | Hosts, IP and MAC addresses, port names such as `Vlan10` |
| Cyan | Information (`info`, `notice`) and `-x` options |

It also colors comment lines (`#`, `!`), shell keywords, `$VAR`, `$(cmd)`, value words such as `yes` or `no` after `=` or `:`, and `up`/`down` in table columns.

| Definition | For |
|---|---|
| `unix-shell` | Shell keywords, builtins, variables, comments and URLs only; case-sensitive |
| `cisco` | Network interfaces, addresses, `shutdown` states and configuration keywords |
| `perl` | Perl keywords, operators, built-ins, variables and comments |
| `sql` | SQL statements, functions and values |

Rules:

- Colors set by the program win, unless `terminal.syntax_overrides_colors` is on.
- Full-screen programs are not highlighted, unless `terminal.syntax_on_alt_screen` is on.
- The first visible line is skipped (`terminal.syntax_skip_first_line`).
- Wrapped rows are matched separately.
- Words match whole. Letters, `_` and `-` are word characters; digits are not.

### Change the definition

The last setting wins:

1. Globally: **Settings → Preferences…**, **Terminal**, **Syntax highlighting**; or `emt config set terminal.syntax cisco`. It applies without a restart.
2. Per host: `syntax = "cisco"` in the bookmark in `bookmarks.toml`.
3. Per pane: right-click → **Syntax highlighting**. It is not saved.

`emt show web-1` reports the host's definition and its source (`default`, `settings` or `bookmark`).

### Your own definitions

There are eight slots, `custom-1` to `custom-8`. Each is a `.msyn` file in the `syntax/` folder beside `settings.toml`:

| Platform | Folder |
|---|---|
| Windows | `%APPDATA%\emuterra\syntax\` |
| Linux | `~/.config/emuterra/syntax/` |

A `.msyn` file is plain text, one `Key=value` per line:

```text
Name=My logs
UseRegex=0
Underline=http://example.com
Red=error,failed,denied
Green=ok,success
Yellow=warning,cannot
Blue=/dev/null
Magenta=192.0.2.1
Cyan=-v
Blinking=
CaseSensitive=0
```

`EmuterraMatchers=` adds built-in matchers (addresses, URLs, variables). `¨` anchors an entry: `¨error` at line start, `error¨` at line end, `¨error¨` as the whole line.

**In the window:** right-click → **Syntax definitions…**. Pick a slot in **Definition**, then fill the **General**, **Rules** and **Colours** sections. **Fill with samples** fills empty fields only. You can also **Import**, **Export**, **Save** or **Cancel**. **Save** writes the whole definition and applies it to the pane. `Enter` saves. A file that does not parse shows the reason.

**From the shell:**

```sh
emt syntax ls
emt syntax import mine.msyn --slot custom-3
emt syntax export standard out.msyn
```

Import checks the file first and writes nothing if it is invalid. Without `--slot`, it uses the first empty slot and fails if all are full. A broken definition is reported in the status bar, `standard` is used, and `emt syntax ls` shows the reason.

## URLs

URLs are underlined, the pointer turns into a hand and the status bar shows the target. `Ctrl`+click opens it with the system opener. A plain click only selects.

| Setting | Default | Effect |
|---|---|---|
| `terminal.url_underline` | `true` | Underline URLs. |
| `terminal.url_open_modifier` | `ctrl` | `ctrl`, or `none` to never open URLs. |

- Only `http`, `https` and `ftp` open. `file` opens only with `terminal.url_allow_file = true` (default `false`), because a link in remote output could start a local program.
- Trailing punctuation is removed.
- URLs over 2048 characters are refused.
- Wrapped URLs open whole.

Programs can also create links (`OSC 8`). See [links and the working directory](../links.md).

## The clipboard, from the other end

A remote program can ask to set your clipboard (`OSC 52`). The window shows the size and the first 80 characters of its first line, with invisible characters written as `<U+XXXX>`. **Cancel** is the default. The status bar reports every outcome.

A request to read your clipboard is refused by default.

| Setting | Default | Effect |
|---|---|---|
| `terminal.osc52_max_bytes` | `102400` | Maximum size of the base64 payload. |
| `terminal.osc52_require_confirm` | `true` | `false` sets the clipboard without asking. |
| `terminal.osc52_allow_read` | `false` | `true` allows reading, only while the window has focus. |

## Program-controlled colors

Programs can change the 256 indexed colors (`OSC 4`), and the text, background and cursor colors (`OSC 10`–`12`); `OSC 104` and `OSC 110`–`112` reset them to your `terminal.palette` and overrides. Indexed colors change on screen, including highlighting. Explicit true colors and the window's menus and bars do not change.

`terminal.osc_colors` sets what is allowed:

| Value | Programs may |
|---|---|
| `set` (default) | Change and query colors |
| `query` | Query only |
| `off` | Neither |

Use `query` or `off` for machines you do not trust. Colors are written as `rgb:RRRR/GGGG/BBBB`, `#RGB` to `#RRRRGGGGBBBB`, or the names `black`, `red`, `green`, `yellow`, `blue`, `magenta`, `cyan`, `white`, `gray` and `grey`. Other values are ignored.

## See also

- [Scrollback, search and copy mode](scrollback.md)
- [The mouse and the menus](mouse.md)
- [The settings reference](../settings-reference.md)
