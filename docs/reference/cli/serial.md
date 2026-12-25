# Serial console

Use serial ports. Global options and exit codes are in the [command reference](../cli.md).

## `emt serial`

The serial console — `ls`, `open`, `send`, `recv`.

```text
emt serial [OPTIONS] <COMMAND>
```

## `emt serial ls`

List the serial ports of this machine.

```text
emt serial ls [OPTIONS]
```

Example:

```sh
emt serial ls
```

## `emt serial open`

Attach the terminal to a port, or to a saved serial profile.

```text
emt serial open [OPTIONS] <PORT|PROFILE>
```

| Argument | Description |
|---|---|
| `<PORT\|PROFILE>` | The port path, or the name of a serial profile |

Example:

```sh
emt serial open COM3
```

## `emt serial send`

Write a file's bytes to a port, as they are.

```text
emt serial send [OPTIONS] <PORT> <FILE>
```

| Argument | Description |
|---|---|
| `<PORT>` | The port path, or the name of a saved profile |
| `<FILE>` | The file whose bytes are written |

Example:

```sh
emt serial send COM3 config.txt
```

## `emt serial recv`

Read from a port and write the bytes to standard output.

```text
emt serial recv [OPTIONS] <PORT>
```

| Argument | Description |
|---|---|
| `<PORT>` | The port path, or the name of a saved profile |

| Option | Description |
|---|---|
| `--until <TEXT>` | Stop when this text has arrived — and print it with the bytes before it |
| `--timeout <S>` | Stop after this many seconds (not the global `--timeout`, which is in milliseconds) |

Example:

```sh
emt serial recv COM3 --until "login:"
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `5` | Item not found |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |
