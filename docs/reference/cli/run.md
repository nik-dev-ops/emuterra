# Sessions, commands and macros

Open sessions, run commands on one or many hosts and manage macros. Global options and exit codes are in the [command reference](../cli.md).

## `emt ssh`

Open a session on a host — `emt ssh HOST [CMD…]`.

```text
emt ssh [OPTIONS] [ARG]...
```

| Argument | Description |
|---|---|
| `[ARG]...` | `ssh`-style flags, the host, and an optional command |

Example:

```sh
emt ssh web-1
```

OpenSSH-style flags are accepted before or after the host:

| Flag | Meaning |
|---|---|
| `-p <PORT>`, `-l <USER>`, `-i <FILE>` | Port, user and identity file |
| `-F <FILE>` | Read this SSH config instead |
| `-J <HOP>` | Jump host |
| `-o <Key=Value>` | Any SSH config option; it wins over the file |
| `-L`, `-R`, `-D <SPEC>` | Forward ports for the session |
| `--expose` | Allow a forward bind outside the loopback |

Set `cli.ssh_compat = false` to turn the short forms off; the long forms (`--port`, `--user`, `--identity-file`, `--config`, `--jump-host`, `--option`, `--expose`) remain.

`-t` requests a terminal and `-T` disables it. `-N` runs no shell and keeps the forwards open; it needs at least one forward. `-T` and `-N` do not work with a jump host. `--record <FILE>` saves the session output, never its input. `--headless` runs in this process, `--gui` opens a tab in the running window; `cli.ssh_default` sets the default (`headless`, `gui` or `auto`). When you pass a command, the exit status is the remote command's.

## `emt exec`

Run a command on a host — `emt exec HOST [-- CMD…]`.

```text
emt exec [OPTIONS] [ARG]...
```

| Argument | Description |
|---|---|
| `[ARG]...` | `ssh`-style flags, the host, and the command after `--` |

Example:

```sh
emt exec web-1 -- uptime
```

`exec` needs a command. It accepts the connection and forward flags of [`ssh`](#emt-ssh), but not `-t`, `-T` or `-N`, and exits with the remote command's status.

## `emt run`

Run one command on many hosts — a group, a query or a list.

```text
emt run [OPTIONS] [ALIAS]... [-- [CMD]...]
```

| Argument | Description |
|---|---|
| `[ALIAS]...` | The hosts, by alias |
| `[CMD]...` | The command, after `--` |

| Option | Description |
|---|---|
| `--group <GROUP>` | A folder of the sidebar, or a group of the SSH config, with its subfolders |
| `--filter <QUERY>` | The sidebar's query — `user:`, `group:`, `port:`, `host:` or a term |
| `--targets <FILE>` | A file of aliases, one per line (`#` starts a comment) |
| `-J, --jump-host <HOP>` | The jump host (`-J`) |
| `--parallel <N>` | How many hosts run at once |
| `--timeout <SECONDS>` | Limit per host, in seconds; `0` means no limit |
| `--kill-on-failure` | Stop the queued and the running hosts at the first failure |
| `--dry-run` | Print each host and the command it would run — and run nothing |
| `--stream` | The stream: one block per host (the default) |
| `--unified` | The unified transcript: every line prefixed `host: ` |
| `--csv` | The CSV record, for a spreadsheet |

Example:

```sh
emt run --group PROD --parallel 8 -- uptime
```

Each host, and each jump host, is offered the legacy algorithms only if its own saved host or `ssh.legacy_algorithms` asks for them.

## `emt macro`

The macros — ls, show, rm, import, export, check, play.

```text
emt macro [OPTIONS] <COMMAND>
```

## `emt macro ls`

List the macros that are there.

```text
emt macro ls [OPTIONS]
```

Example:

```sh
emt macro ls
```

## `emt macro show`

Show the steps of one macro.

```text
emt macro show [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name of the macro |

Example:

```sh
emt macro show deploy
```

## `emt macro rm`

Remove a macro.

```text
emt macro rm [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name of the macro |

Example:

```sh
emt macro rm deploy
```

## `emt macro import`

Import a macro file into the store.

```text
emt macro import [OPTIONS] <FILE>
```

| Argument | Description |
|---|---|
| `<FILE>` | The file to read |

| Option | Description |
|---|---|
| `--force` | Replace a macro of the same name that is already there |

Example:

```sh
emt macro import deploy.toml --force
```

## `emt macro export`

Export a macro to a file.

```text
emt macro export [OPTIONS] <NAME> <FILE>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name of the macro |
| `<FILE>` | The file to write |

Example:

```sh
emt macro export deploy deploy.toml
```

## `emt macro check`

Check the calls of a macro — a missing one, a circle, a chain too deep.

```text
emt macro check [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name of the macro |

Example:

```sh
emt macro check deploy
```

## `emt macro play`

Play a macro in the running window.

```text
emt macro play [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name of the macro |

| Option | Description |
|---|---|
| `--tab <ID>` | The tab to play it on (default: the active tab) |

Example:

```sh
emt macro play deploy --tab 1
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `3` | Authentication failed |
| `4` | Connection failed |
| `5` | Item not found |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |
| `9` | No running window |
| `130` | Interrupted |

`ssh` and `exec` with a command exit with the remote command's status.
