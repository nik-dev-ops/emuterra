# The command line

`emt` is the command-line program. It manages hosts, keys, files, sessions and tunnels without opening a window, and it can drive a running window.

```bash
emt --help
emt <command> --help
```

## Global flags

Every subcommand accepts these flags.

| Flag | Environment | Meaning |
|---|---|---|
| `--json` | | Machine-readable output |
| `--window` | | Send `transfer`, `put`, `get` and `tunnel` to the [running window](cli/window.md) |
| `--config <PATH>` | | `settings.toml` to use |
| `--ssh-config <PATH>` | `EMUTERRA_SSH_CONFIG` | SSH config instead of `~/.ssh/config` |
| `--bookmarks <PATH>` | | Bookmarks file |
| `--vault <PATH>` | | Vault file |
| `--profile <NAME>` | `EMUTERRA_PROFILE` | Settings profile |
| `--quiet` | `EMUTERRA_QUIET` | Suppress notes |
| `--verbose` | `EMUTERRA_VERBOSE` | More detail |
| `--yes` | `EMUTERRA_YES` | Confirm without asking |
| `--timeout <MS>` | `EMUTERRA_TIMEOUT` | Timeout in milliseconds |
| `--color auto\|always\|never` | `EMUTERRA_COLOR` | Colored output |

A flag wins over its environment variable, and the variable wins over the default. The boolean flags take a value (`--quiet=false`; also `yes`, `no`, `on`, `off`, `1`, `0`). A bare flag means `true`. An empty `EMUTERRA_SSH_CONFIG` is ignored. The window reads it too.

## Timeouts and keepalive

`--timeout` bounds a call to the running window and one host of `run`. Without it, window calls use `cli.ipc_timeout_ms` (2000).

An SSH connection attempt gives up after `ssh.connect_timeout_ms` (15000). `--timeout` overrides it for one command.

Every command that connects uses this limit, `ssh.max_auth_attempts` and the host's legacy algorithms setting, also through a jump host. A jump host gets legacy algorithms only by its own setting.

An open connection sends a keepalive every `ssh.keepalive_interval_secs` (30; `0` turns it off). It closes after `ssh.keepalive_retries` (3) unanswered probes.

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `3` | The server refused the credential |
| `4` | The connection failed |
| `5` | Not found |
| `6` | A transfer failed |
| `7` | Port conflict |
| `8` | Invalid configuration |
| `9` | No window is running |
| `130` | Interrupted |

Some commands add codes of their own; each page lists them. `exec`, `ssh HOST CMD` and `run` report a remote command killed by a signal as `128` plus the signal number (`KILL` is 137, `TERM` is 143). They print `remote command killed by signal KILL` on standard error. A closed pipe (`emt hosts | head -1`) ends the command quietly.

## Command pages

- [The basics](cli/basics.md): language and paging
- [Hosts](cli/hosts.md): list, import, export, show, jump hosts
- [Keys, passwords and secrets](cli/keys-and-secrets.md)
- [Sessions and forwards](cli/sessions.md)
- [The running window](cli/window.md)
- [Run commands on hosts](cli/run-and-exec.md)
- [Tunnels](cli/tunnels.md)
- [Configuration and bookmarks](cli/configuration.md)
- [Shell, completions and keys](cli/shell.md)
- [AI and the MCP server](cli/ai.md)
- [Syntax definitions](cli/terminal.md)
- [Files on a host](cli/files.md)
- [Serial console](cli/serial.md)
- [Compare and sync folders](cli/compare-and-sync.md)
- [Maintenance](cli/maintenance.md)
- [The guide, offline](cli/offline-docs.md)

## See also

- [Command reference](../reference/cli.md): every command, exit code and `--json` shape
