# The running window

Control a running Emuterra window from the shell, over a local socket (a named pipe on Windows). These commands also manage macros.

## The window's own queue and tunnels — `--window`

`transfer ls|pause|resume|cancel` and `tunnel ls|start|stop` normally use this process's journal and tunnel file. With `--window` they ask the running window instead.

```bash
emt transfer ls --window
emt transfer cancel 7 --window
emt tunnel ls --window
emt tunnel stop db --window
emt put report.txt @3:/srv/in --window
emt get @:/srv/a.log /tmp --window
```

- `put` and `get` use a **Files** tab's connection. Write the remote side as `@TAB:PATH` (the ID from `emt tabs`) or `@:PATH` for the active Files tab. A host alias is refused.
- `tunnel stop` exists only with `--window`; a foreground tunnel stops with `Ctrl+C`.
- A tunnel that binds outside the loopback cannot be started this way. Use the **Tunnels** panel.
- Without a running window the exit code is `9`.

## Open a tab in the running window — `emt open`

```bash
emt open web-1          # alias from your SSH config
emt open --new-window   # new window with a local shell
```

| Flag | Meaning |
|---|---|
| `--wait` | Wait until the tab is closed |
| `--layout v\|h\|quad` | Split vertically, horizontally or 2×2 |
| `--title TITLE` | Title of the new tab |
| `--no-focus` | Keep the keyboard focus where it is |

If no window is running and `cli.open_spawns` is on (default), the command starts one. If it is off, the command prints `no emuterra window is running` and exits `9`.

`--wait` watches the tab list, so a tab closed within a split second of opening can be missed.

## The tabs of the running window — `emt tabs`

```console
$ emt tabs
    3     1  web-1
    4     1  db-1
```

The columns are the tab ID, the number of panes and the title.

## Close a tab — `emt close`

```bash
emt close 3
emt close --all
```

`--all` closes every session tab without asking and leaves the window open. An unknown ID exits `5`.

## Write into the panes — `emt broadcast`

```bash
emt broadcast --all $'uptime\n'
emt broadcast --tab 3 $'uptime\n'
```

`--all` writes into every pane; `--tab ID` into one tab's panes. An interrupt (`Ctrl+C`) goes only to the focused pane.

## Run a command in a session — `emt session`

```bash
emt session run 3 --timeout-ms 30000 -- make test
emt session wait 3 --pattern Done --timeout-ms 30000
emt session screen 3
emt session key 3 ctrl+c
```

The session is a tab or pane ID. `run` types the command in the visible session and waits for it to finish. `wait` waits for new output: `--pattern TEXT` for a text, `--quiet-ms MS` for silence. A timeout exits `1`.

`screen` prints what a full-screen program shows now. `key` presses one key by name: `enter`, `tab`, `escape`, `up`, `pagedown`, `f10`, or a character with `ctrl+` or `alt+`. The first `wait` after `key` or `broadcast` also counts the output that came since that input.

## Play a macro — `emt macro play`

```bash
emt macro play deploy --tab 2
```

The window plays the macro on the active tab, or on `--tab ID`. An unknown macro or tab exits `5`; no running window exits `9`.

## Start the window and detach it — `emt daemon`

```bash
emt daemon --background
```

`--background` is the only mode. For a foreground session use [`emt ssh`](sessions.md#open-a-session-on-a-host--emt-ssh).

## Your macros — `emt macro`

These commands manage the same macro files as the **Macros** tab. A macro is a list of steps: keystrokes, pauses, waits for text, calls to other macros and named folders of steps. Files are in `macro.directory`, or `macros/` beside `settings.toml` when the setting is empty.

| Command | Effect |
|---|---|
| `macro ls` | List macros |
| `macro show NAME` | Show the steps; control bytes appear as escapes |
| `macro check NAME` | Verify calls before playing |
| `macro import FILE [--force]` | Add a macro file; `--force` replaces an existing one |
| `macro export NAME FILE` | Write a macro to a file |
| `macro rm NAME` | Delete a macro |

`check` refuses a missing called macro, a circle of calls and a chain deeper than `macro.max_call_depth` (8). `import` parses the file before writing anything.

```console
$ emt macro show colour
colour — 2 steps
  1  keys      '\x1b[31mhello\r'
  2  sleep     250 ms
```

| Code | Meaning |
|---|---|
| `0` | Success |
| `2` | Bad name, missing or invalid file, or the macro already exists |
| `5` | No macro of that name |
| `8` | Broken macro, or the file cannot be written |

## See also

- [Macros](../macros.md)
- [Files on a host](files.md)
