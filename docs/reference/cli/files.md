# Files and transfers

Copy, browse, compare and edit files over SFTP or SCP. Global options and exit codes are in the [command reference](../cli.md).

## `emt put`

Upload files to a host — `emt put LOCAL... HOST:REMOTE`.

```text
emt put [OPTIONS] [LOCAL]...
```

| Argument | Description |
|---|---|
| `[LOCAL]...` | The local files or folders — and the last one is `HOST:REMOTE` |

| Option | Description |
|---|---|
| `--verify [<LEVEL>]` | How far a file is verified |
| `--parallel <N>` | How many files are in flight at once |
| `--stdin` | Read the password of the host from standard input |
| `--sudo` | Write through sudo on the host |

Example:

```sh
emt put ./site web-1:/var/www --verify full
```

`--verify` takes `off`, `length`, `remote-hash`, `local` or `full`; without a value, `transfer.verify` applies.

## `emt get`

Download files from a host — `emt get HOST:REMOTE... LOCAL`.

```text
emt get [OPTIONS] [HOST:REMOTE]...
```

| Argument | Description |
|---|---|
| `[HOST:REMOTE]...` | The remote files — and the last one is the local directory |

| Option | Description |
|---|---|
| `--verify [<LEVEL>]` | How far a file is verified |
| `--parallel <N>` | How many files are in flight at once |
| `--stdin` | Read the password of the host from standard input |
| `--sudo` | Read through sudo on the host (see `emt put --sudo`) |

Example:

```sh
emt get web-1:/var/log/syslog ./logs
```

## Incomplete folders

`put`, `get` and `sftp` report a folder that was not copied completely and exit `6`. This happens when part of the source cannot be read. A folder set to skip existing files is refused when the destination cannot be listed. `--json` output lists these folders in `refused_folders`.

## `emt transfer`

The queue — ls, pause, resume, cancel.

```text
emt transfer [OPTIONS] <COMMAND>
```

## `emt transfer ls`

List the transfers the journal knows about.

```text
emt transfer ls [OPTIONS]
```

Example:

```sh
emt transfer ls --json
```

## `emt transfer pause`

Pause a transfer.

```text
emt transfer pause [OPTIONS] [ID]
```

| Argument | Description |
|---|---|
| `[ID]` | The task — the path of the file |

| Option | Description |
|---|---|
| `--all` | Every task in the journal |

Example:

```sh
emt transfer pause --all
```

## `emt transfer resume`

Run the paused transfers here.

```text
emt transfer resume [OPTIONS] [ID]
```

| Argument | Description |
|---|---|
| `[ID]` | The task — the path of the file |

| Option | Description |
|---|---|
| `--all` | Every task that can be resumed |

Example:

```sh
emt transfer resume --all
```

## `emt transfer cancel`

Cancel a transfer.

```text
emt transfer cancel [OPTIONS] [ID]
```

| Argument | Description |
|---|---|
| `[ID]` | The task — the path of the file |

| Option | Description |
|---|---|
| `--all` | Every task in the journal |

Example:

```sh
emt transfer cancel --all
```

## `emt transfer rm`

Remove a finished transfer from the journal.

```text
emt transfer rm [OPTIONS] <ID>
```

| Argument | Description |
|---|---|
| `<ID>` | The task — the path of the file |

Example:

```sh
emt transfer rm /var/www/site.tar
```

## `emt transfer clear`

Remove every done and cancelled transfer from the journal.

```text
emt transfer clear [OPTIONS]
```

Example:

```sh
emt transfer clear
```

## `emt transfer sweep`

Remove the part files the transfers left behind.

```text
emt transfer sweep [OPTIONS]
```

Example:

```sh
emt transfer sweep
```

## `emt sftp`

Browse a host over SFTP — a REPL, or one command.

```text
emt sftp [OPTIONS] <HOST> [CMD]...
```

| Argument | Description |
|---|---|
| `<HOST>` | The host — a saved host, an SSH config alias or `user@host` |
| `[CMD]...` | The command to run, and its arguments |

| Option | Description |
|---|---|
| `--batch <FILE>` | Run the commands of a file, one per line |
| `--stdin` | Read the password of the host from standard input |
| `--scp` | Use SCP instead of SFTP for this session |
| `--sudo` | Run the SFTP server under sudo on the host |

Example:

```sh
emt sftp web-1 ls /var/log
```

Without `CMD`, `sftp` opens a prompt with these commands:

| Command | Description |
|---|---|
| `ls [-a] [-l] [PATH]` | List a directory; `-a` shows hidden files, `-l` details |
| `cd PATH`, `lcd PATH`, `pwd` | Change or print the remote and local directory |
| `get REMOTE [LOCAL]`, `put LOCAL [REMOTE]` | Transfer a file |
| `mkdir PATH`, `rmdir PATH` | Create or remove a directory |
| `touch PATH` | Create an empty file; refused if the name is taken |
| `cp SRC... DST` | Copy files or folders on the host |
| `rm PATH` | Remove a file |
| `rm -r --yes PATH` | Remove a folder and everything in it; links are not followed |
| `mv OLD NEW` | Move or rename |
| `chmod MODE PATH` | Change permissions, octal or symbolic |
| `stat PATH`, `df [PATH]` | Show file details or free space |
| `ln -s TARGET LINK`, `readlink PATH` | Create or read a symbolic link |
| `compare LOCAL REMOTE` | List differences between a local and a remote folder |
| `help` | List the commands |

## `emt diff`

Compare two folders — and, with `--text`, two files.

```text
emt diff [OPTIONS] <A> <B>
```

| Argument | Description |
|---|---|
| `<A>` | The left-hand side — a folder, or `HOST:PATH` |
| `<B>` | The right-hand side — a folder, or `HOST:PATH` |

| Option | Description |
|---|---|
| `--checksum` | Compare the content, and not only the size and the time |
| `--text` | Compare two files as text, in the unified form `diff -u` prints |
| `--stdin` | Read the password of the host from standard input |

Example:

```sh
emt diff ./conf web-1:/etc/app --checksum
```

## `emt sync`

Copy a folder — one way, from the source to the destination.

```text
emt sync [OPTIONS] <SRC> <DST>
```

| Argument | Description |
|---|---|
| `<SRC>` | The source folder — the truth |
| `<DST>` | The destination folder — what is made to match |

| Option | Description |
|---|---|
| `--delete` | Remove what is only on the destination |
| `--dry-run` | Print the plan and write nothing |
| `--checksum` | Compare the content, and not only the size and the time |
| `--stdin` | Read the password of the host from standard input |

Example:

```sh
emt sync ./site web-1:/var/www --dry-run
```

Nothing is removed from the destination unless you pass `--delete`. Even then, what the source holds as a symbolic link is kept. So is a file whose name differs only by letter case, where the destination ignores case.

## `emt edit`

Edit a file on a host — `emt edit HOST:PATH [--editor PROG]`.

```text
emt edit [OPTIONS] <HOST:PATH>
```

| Argument | Description |
|---|---|
| `<HOST:PATH>` | The file — `HOST:PATH` |

| Option | Description |
|---|---|
| `--editor <PROG>` | The editor's program — for this run only |
| `--stdin` | Read the password of the host from standard input |

Example:

```sh
emt edit web-1:/etc/hosts --editor vim
```

If the file changed on the server since it was fetched, `edit` asks *overwrite*, *save as* or *discard*. Your copy is discarded only when you answer `discard`. With no answer, or when the change does not reach the server, the copy is kept and its path is printed, and the command exits `6`.

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `3` | Authentication failed |
| `4` | Connection failed |
| `5` | Item not found |
| `6` | Transfer or verification failed |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |
| `9` | No running window |
| `130` | Interrupted |

`diff` exits `1` when the two sides differ.
