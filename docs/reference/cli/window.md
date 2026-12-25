# The running window

Control an open Emuterra window. Global options and exit codes are in the [command reference](../cli.md).

## `emt open`

Open a tab in the running window — `emt open HOST…`.

```text
emt open [OPTIONS] [HOST]...
```

| Argument | Description |
|---|---|
| `[HOST]...` | The hosts — the ssh config's aliases |

| Option | Description |
|---|---|
| `--new-window` | Open a new window of the running program with a fresh local shell, instead of a tab |
| `--wait` | Wait until the tab is closed |
| `--layout <LAYOUT>` | The layout of the new tab: `v`, `h` or `quad` |
| `--title <TITLE>` | A title for the new tab |
| `--focus` | Give the new tab the focus (the default) |
| `--no-focus` | Leave the keyboard where it is |

Example:

```sh
emt open web-1 web-2 --layout v
```

## `emt tabs`

The tabs the running window has open.

```text
emt tabs [OPTIONS]
```

Example:

```sh
emt tabs
```

## `emt close`

Close a tab of the running window.

```text
emt close [OPTIONS] [ID]
```

| Argument | Description |
|---|---|
| `[ID]` | The id of the tab — the one `emt tabs` prints |

| Option | Description |
|---|---|
| `--all` | Close every session tab; the window stays open |

Example:

```sh
emt close 1
emt close --all
```

An unknown tab id is exit `5`.

## `emt broadcast`

Write text into the running window's panes.

```text
emt broadcast [OPTIONS] <TEXT>
```

| Argument | Description |
|---|---|
| `<TEXT>` | The text to write |

| Option | Description |
|---|---|
| `--all` | Write into every pane |
| `--tab <ID>` | Write into the panes of this tab |

Example:

```sh
emt broadcast "uptime" --all
```

## `emt session`

Run a command in a terminal session of the running window, or wait for its output.

```text
emt session [OPTIONS] <COMMAND>
```

## `emt session run`

Run a command in a visible session and wait for it to finish.

```text
emt session run [OPTIONS] <SESSION> -- <COMMAND>...
```

| Argument | Description |
|---|---|
| `<SESSION>` | The id of the session — a tab or pane id |
| `<COMMAND>...` | The command line — pass it after `--` |

| Option | Description |
|---|---|
| `--timeout-ms <MS>` | The longest to wait, in milliseconds |

Example:

```sh
emt session run 1 --timeout-ms 30000 -- make test
```

## `emt session screen`

Show the screen of a session as it is now.

```text
emt session screen [OPTIONS] <SESSION>
```

| Argument | Description |
|---|---|
| `<SESSION>` | The id of the session — a tab or pane id |

With `--json` the answer also has the cursor and the number of columns.

Example:

```sh
emt session screen 1
```

## `emt session key`

Press a key in a session.

```text
emt session key [OPTIONS] <SESSION> <KEY>
```

| Argument | Description |
|---|---|
| `<SESSION>` | The id of the session — a tab or pane id |
| `<KEY>` | The key: `enter`, `up`, `f10`, `ctrl+c` |

Example:

```sh
emt session key 1 ctrl+c
```

## `emt session wait`

Wait for new output in a session.

```text
emt session wait [OPTIONS] <SESSION>
```

| Argument | Description |
|---|---|
| `<SESSION>` | The id of the session — a tab or pane id |

| Option | Description |
|---|---|
| `--pattern <TEXT>` | The text to wait for |
| `--quiet-ms <MS>` | How long the output must stay quiet, in milliseconds |
| `--timeout-ms <MS>` | The longest to wait, in milliseconds |

Example:

```sh
emt session wait 1 --pattern "Done"
```

A session is identified by a tab or pane id from `emt tabs`. A timeout is exit `1`.

## `emt daemon`

Start the window and detach it.

```text
emt daemon [OPTIONS]
```

| Option | Description |
|---|---|
| `--background` | Start the window in the background |

Example:

```sh
emt daemon --background
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `5` | Item not found |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |
| `9` | No running window |
