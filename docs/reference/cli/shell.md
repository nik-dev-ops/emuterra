# Shell and keyboard

Key bindings, syntax definitions, shell integration and helpers. Global options and exit codes are in the [command reference](../cli.md).

## `emt keybinds`

The table of rebindable actions — list.

```text
emt keybinds [OPTIONS] <COMMAND>
```

## `emt keybinds list`

List every rebindable action, with the sequence in force.

```text
emt keybinds list [OPTIONS]
```

Example:

```sh
emt keybinds list
```

## `emt keybinds export`

Write the binding keys to a file, in `settings.toml`'s shape.

```text
emt keybinds export [OPTIONS] [FILE]
```

| Argument | Description |
|---|---|
| `[FILE]` | The file to write; stdout when it is not named |

Example:

```sh
emt keybinds export keys.toml
```

## `emt keybinds import`

Read the binding keys from a file, into the settings.

```text
emt keybinds import [OPTIONS] <FILE>
```

| Argument | Description |
|---|---|
| `<FILE>` | The file to read |

Example:

```sh
emt keybinds import keys.toml
```

## `emt syntax`

The user's own syntax definitions — ls, import, export.

```text
emt syntax [OPTIONS] <COMMAND>
```

## `emt syntax ls`

List the definitions — the built-in ones and the eight user slots.

```text
emt syntax ls [OPTIONS]
```

Example:

```sh
emt syntax ls
```

## `emt syntax import`

Import a `.msyn` file into a user slot.

```text
emt syntax import [OPTIONS] <FILE>
```

| Argument | Description |
|---|---|
| `<FILE>` | The `.msyn` file to import |

| Option | Description |
|---|---|
| `--slot <NAME>` | The slot to import into (the first empty one by default) |

Example:

```sh
emt syntax import rules.msyn --slot custom-1
```

## `emt syntax export`

Export a definition to a `.msyn` file.

```text
emt syntax export [OPTIONS] <NAME> <FILE>
```

| Argument | Description |
|---|---|
| `<NAME>` | The definition to export — a built-in preset or `custom-1`…`custom-8` |
| `<FILE>` | The file to write |

Example:

```sh
emt syntax export custom-1 rules.msyn
```

## `emt shell-integration`

The shell integration — status, print, install, uninstall.

```text
emt shell-integration [OPTIONS] <COMMAND>
```

## `emt shell-integration status`

What is installed, per shell.

```text
emt shell-integration status [OPTIONS]
```

Example:

```sh
emt shell-integration status
```

## `emt shell-integration print`

The snippet for a remote host.

```text
emt shell-integration print [OPTIONS] <SHELL>
```

| Argument | Description |
|---|---|
| `<SHELL>` | The shell: `bash`, `zsh` or `fish` |

Example:

```sh
emt shell-integration print bash
```

## `emt shell-integration install`

Install the block into a local rc file.

```text
emt shell-integration install [OPTIONS] <SHELL>
```

| Argument | Description |
|---|---|
| `<SHELL>` | The shell: `bash`, `zsh` or `fish` |

Example:

```sh
emt shell-integration install bash
```

## `emt shell-integration uninstall`

Remove the block from a local rc file.

```text
emt shell-integration uninstall [OPTIONS] <SHELL>
```

| Argument | Description |
|---|---|
| `<SHELL>` | The shell: `bash`, `zsh` or `fish` |

Example:

```sh
emt shell-integration uninstall bash
```

## `emt paste-check`

Analyse a paste — the same analysis the window makes before a risky paste is confirmed.

```text
emt paste-check [OPTIONS] [FILE]
```

| Argument | Description |
|---|---|
| `[FILE]` | The file to analyse — `-` or nothing means standard input |

Example:

```sh
emt paste-check snippet.sh
```

## `emt completions`

The shell completion script — bash, zsh, fish or PowerShell.

```text
emt completions [OPTIONS] <SHELL>
```

| Argument | Description |
|---|---|
| `<SHELL>` | `bash`, `zsh`, `fish` or `powershell` |

Example:

```sh
emt completions bash
```

## `emt shim`

The `ssh` wrapper — printed, never written.

```text
emt shim [OPTIONS] <SHELL>
```

| Argument | Description |
|---|---|
| `<SHELL>` | `bash`, `zsh`, `fish` or `powershell` |

Example:

```sh
emt shim bash
```

## `emt askpass`

Answer a question another program asks — the `SSH_ASKPASS` protocol.

```text
emt askpass [OPTIONS] <PROMPT>
```

| Argument | Description |
|---|---|
| `<PROMPT>` | The question, exactly as the program that asked it wrote it |

Example:

```sh
emt askpass "Password:"
```

## `emt history`

The **commands this program ran** — the history.

```text
emt history [OPTIONS]
```

Example:

```sh
emt history
```

## `emt docs`

The user guide, offline — `emt docs [TOPIC]`.

```text
emt docs [OPTIONS] [TOPIC]
```

| Argument | Description |
|---|---|
| `[TOPIC]` | The topic (a page's slug, as the list shows it) |

Example:

```sh
emt docs cli
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `5` | Item not found |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |

`paste-check` exits `1` when it finds something.
