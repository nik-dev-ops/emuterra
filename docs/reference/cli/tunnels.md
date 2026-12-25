# Tunnels

Store, run and inspect port forwards. Global options and exit codes are in the [command reference](../cli.md).

## `emt tunnel`

The tunnels — ls, add, rm, start, status.

```text
emt tunnel [OPTIONS] <COMMAND>
```

## `emt tunnel ls`

List the tunnels that are stored — of the file and of the bookmarks.

```text
emt tunnel ls [OPTIONS]
```

Example:

```sh
emt tunnel ls
```

## `emt tunnel add`

Store a tunnel.

```text
emt tunnel add --name <NAME> (-L | -R | -D) [--expose] <SPEC> <HOST>
```

| Argument | Description |
|---|---|
| `<SPEC>` | The specification — `[bind:]port:host:hostport` (`[bind:]port` for `-D`) |
| `<HOST>` | The host the tunnel rides — the alias of the session |

| Option | Description |
|---|---|
| `--name <NAME>` | The name of the tunnel |
| `-L` | A local forward (`-L`): a listener here, a channel there |
| `-R` | A remote forward (`-R`): the server listens, this program carries |
| `-D` | A SOCKS5 proxy (`-D`): the client names its own target |
| `--expose` | The bind is outside the loopback and that is what is wanted |

Exactly one of `-L`, `-R` or `-D` is required.

Example:

```sh
emt tunnel add --name db -L 15432:localhost:5432 web-1
```

## `emt tunnel rm`

Remove a stored tunnel.

```text
emt tunnel rm [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name of the tunnel |

Example:

```sh
emt tunnel rm db
```

## `emt tunnel start`

Run a tunnel in the foreground, until it is interrupted.

```text
emt tunnel start [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name of the tunnel |

| Option | Description |
|---|---|
| `--expose` | The bind is outside the loopback and that is what is wanted |

Example:

```sh
emt tunnel start db
```

## `emt tunnel stop`

Stop a tunnel of the running window (only with `--window`).

```text
emt tunnel stop [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name or the id of the tunnel |

Example:

```sh
emt tunnel stop db --window
```

## `emt tunnel status`

Show a stored tunnel and whether its port is free now.

```text
emt tunnel status [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name of the tunnel |

Example:

```sh
emt tunnel status db
```

A bind address outside the loopback is refused without `--expose` (exit `2`). A taken port is detected before the tunnel opens (exit `7`).

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `3` | Authentication failed |
| `4` | Connection failed |
| `5` | Item not found |
| `7` | Tunnel port already taken |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |
| `9` | No running window |
| `130` | Interrupted |
