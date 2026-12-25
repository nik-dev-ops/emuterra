# Installation and maintenance

Inspect, update and troubleshoot an installation. Global options and exit codes are in the [command reference](../cli.md).

## `emt version`

Version and build information.

```text
emt version [OPTIONS]
```

Example:

```sh
emt version --json
```

## `emt doctor`

Say what this installation is — the build, the paths and the settings.

```text
emt doctor [OPTIONS]
```

Example:

```sh
emt doctor
```

## `emt diagnostics`

The files a person can attach to a support request.

```text
emt diagnostics [OPTIONS] <COMMAND>
```

## `emt diagnostics bundle`

Write a diagnostics bundle — a zip with the report in it.

```text
emt diagnostics bundle [OPTIONS] <PATH>
```

| Argument | Description |
|---|---|
| `<PATH>` | The file to write |

Example:

```sh
emt diagnostics bundle report.zip
```

## `emt licenses`

The third-party notices — where they are and what is in them.

```text
emt licenses [OPTIONS]
```

| Option | Description |
|---|---|
| `--notices <PATH>` | The notices file to read — the one beside the program by default |

Example:

```sh
emt licenses
```

## `emt update`

The updater — check, install, rollback.

```text
emt update [OPTIONS] <COMMAND>
```

## `emt update check`

Check whether a newer version is on offer.

```text
emt update check [OPTIONS]
```

Example:

```sh
emt update check
```

## `emt update install`

Download the newer version and stage it for the next start.

```text
emt update install [OPTIONS]
```

Example:

```sh
emt update install
```

## `emt update rollback`

Put the previous version back.

```text
emt update rollback [OPTIONS]
```

Example:

```sh
emt update rollback
```

## `emt launch`

The launcher — start the window, swap a staged update in, roll back a build that never draws.

```text
emt launch [OPTIONS] [ARGS]...
```

| Argument | Description |
|---|---|
| `[ARGS]...` | The arguments for the window |

Example:

```sh
emt launch
```

## `emt crash`

The crash files — list, show, and the draft that sends one.

```text
emt crash [OPTIONS] <COMMAND>
```

## `emt crash ls`

List the crash files, oldest first.

```text
emt crash ls [OPTIONS]
```

| Option | Description |
|---|---|
| `--dir <DIR>` | The directory to list — the program's own by default |

Example:

```sh
emt crash ls
```

## `emt crash show`

Print one report.

```text
emt crash show [OPTIONS] <FILE>
```

| Argument | Description |
|---|---|
| `<FILE>` | The report to print — a path, or a name `crash ls` listed |

Example:

```sh
emt crash show REPORT
```

## `emt crash draft`

Print the draft that sends it.

```text
emt crash draft [OPTIONS] <FILE>
```

| Argument | Description |
|---|---|
| `<FILE>` | The report to draft — a path, or a name `crash ls` listed |

Example:

```sh
emt crash draft REPORT
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `5` | Item not found |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |
