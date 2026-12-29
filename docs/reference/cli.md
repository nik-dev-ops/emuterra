# Command reference

Every `emt` command, option and exit code. For task-oriented instructions, see [the command line guide](../guide/cli.md).

```text
emt [OPTIONS] <COMMAND>
```

Run `emt <command> --help` for the built-in help.

## Commands

| Page | Commands |
|---|---|
| [Hosts, bookmarks and folders](cli/sessions.md) | `hosts`, `show`, `connect`, `import`, `export`, `bookmark`, `folder` |
| [Settings and config checks](cli/configuration.md) | `config`, `validate` |
| [Keys, secrets and host keys](cli/keys-and-secrets.md) | `known-hosts`, `secret`, `vault`, `key` |
| [Files and transfers](cli/files.md) | `put`, `get`, `transfer`, `sftp`, `diff`, `sync`, `edit` |
| [Sessions, commands and macros](cli/run.md) | `ssh`, `exec`, `run`, `macro` |
| [Tunnels](cli/tunnels.md) | `tunnel` |
| [Serial console](cli/serial.md) | `serial` |
| [The running window](cli/window.md) | `open`, `tabs`, `close`, `broadcast`, `session`, `daemon` |
| [AI and MCP](cli/ai.md) | `ai`, `mcp` |
| [Shell and keyboard](cli/shell.md) | `keybinds`, `syntax`, `shell-integration`, `paste-check`, `completions`, `shim`, `askpass`, `history`, `docs` |
| [Installation and maintenance](cli/maintenance.md) | `version`, `doctor`, `diagnostics`, `licenses`, `update`, `launch`, `crash` |

## Global options

| Option | Environment variable | Description |
|---|---|---|
| `--json` | none | Output JSON, a stable format for scripts |
| `--window` | none | Send `transfer`, `put`, `get` and `tunnel` commands to the running window instead of acting in this process |
| `--config <PATH>` | none | Use this `settings.toml` |
| `--ssh-config <PATH>` | none | Use this SSH config instead of `~/.ssh/config` |
| `--bookmarks <PATH>` | none | Use this `bookmarks.toml` |
| `--vault <PATH>` | none | Use this vault file |
| `--profile <NAME>` | `EMUTERRA_PROFILE` | Apply `[profiles.NAME]` from the settings on top of the file; `config set` is refused |
| `--quiet` | `EMUTERRA_QUIET` | Suppress notes on standard error; errors are still reported |
| `--verbose` | `EMUTERRA_VERBOSE` | Say which settings file and profile are in use |
| `--yes` | `EMUTERRA_YES` | Do not ask for confirmation |
| `--timeout <MS>` | `EMUTERRA_TIMEOUT` | Timeout for window requests, `run` hosts and SSH connects |
| `--color <auto\|always\|never>` | `EMUTERRA_COLOR` | When to colour output (default `auto`) |
| `-h`, `--help` | none | Print help |
| `-V`, `--version` | none | Print the version |

A command-line option wins over its environment variable, which wins over the default.

Every command that connects uses the same connection settings, also through a jump host: the connect timeout (`ssh.connect_timeout_ms`, or `--timeout`), the number of sign-in attempts (`ssh.max_auth_attempts`) and each saved host's legacy algorithms. `user@name[:port]` with the name of a saved host reaches that host with that user and port.

## Exit codes

These codes are stable.

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `3` | Authentication failed |
| `4` | Connection failed |
| `5` | Item not found |
| `6` | Transfer or verification failed |
| `7` | Tunnel port already taken |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |
| `9` | No running window |
| `10` | The AI endpoint answered with an error or unreadable data |
| `130` | Interrupted |

`ssh` and `exec` with a remote command exit with that command's status.

## Build features

The released binaries include every command. When you build from source, host keys, secrets, keys, transfers, tunnels, `run` and macros need the `trust` feature; the AI commands need `ai`, which implies `trust`.

```sh
cargo build --profile dist -p emuterra-cli --features emuterra-cli/trust,emuterra-cli/ai
```

## Guarantees

- No command modifies your SSH config.
- Commands that change `settings.toml` take a file lock, so concurrent writers do not lose changes.
- Secret values are never printed, except by `secret get --reveal`.
