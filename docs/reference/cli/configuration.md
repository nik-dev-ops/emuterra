# Settings and config checks

Read and change settings and check your SSH config. Global options and exit codes are in the [command reference](../cli.md).

## `emt config`

Settings: read, set, list, generate the schema.

```text
emt config [OPTIONS] <COMMAND>
```

## `emt config get`

The value of one key.

```text
emt config get [OPTIONS] <KEY>
```

| Argument | Description |
|---|---|
| `<KEY>` | A settings key, such as `terminal.font_size` |

Example:

```sh
emt config get terminal.font_size
```

## `emt config set`

Set a value and save.

```text
emt config set [OPTIONS] <KEY> <VALUE>
```

| Argument | Description |
|---|---|
| `<KEY>` | A settings key |
| `<VALUE>` | The new value |

Example:

```sh
emt config set terminal.font_size 14
```

## `emt config list`

All the keys with their current values.

```text
emt config list [OPTIONS]
```

| Option | Description |
|---|---|
| `--section <NAME>` | List only this section |

Example:

```sh
emt config list --section ssh
```

## `emt config dump-schema`

The whole schema with type, default value and range.

```text
emt config dump-schema [OPTIONS]
```

Example:

```sh
emt config dump-schema --json
```

## `emt validate`

Check the ssh config and show the diagnostics.

```text
emt validate [OPTIONS] [FILE]
```

| Argument | Description |
|---|---|
| `[FILE]` | File to check (`~/.ssh/config` by default) |

Example:

```sh
emt validate
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |
