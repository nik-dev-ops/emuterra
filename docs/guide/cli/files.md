# Files on a host

Copy files over SFTP, browse a server and edit remote files.

## Move a file — `emt put` and `emt get`

```bash
emt put ./app.log web-1:/srv/logs/
emt get web-1:/srv/logs/app.log ./
emt put ./project web-1:/srv/      # a folder is copied as a tree
```

The last argument is the destination; for `get` it is a directory. Remote paths are `HOST:REMOTE`:

| Written | Read as |
|---|---|
| `web-1:/srv/logs/app.log` | Alias `web-1`, path `/srv/logs/app.log` |
| `web-1:2222:/srv/logs/app.log` | Port `2222`, overriding the config |
| `C:\srv\logs` | A local Windows path |
| `fe80::1:/srv/logs` | Not a destination: IPv6 literals have several colons |

A host that is neither saved nor in the SSH config exits `5`. A `user@host` or IPv4 address is accepted.

Progress goes to standard error, the result to standard output. Each file is written to a part file and renamed at the end, so an interrupted transfer leaves the destination unchanged.

| Flag | Meaning |
|---|---|
| `--verify [LEVEL]` | `off`, `length`, `remote-hash`, `local` or `full`. Without a level, `transfer.verify` applies. A mismatch keeps the destination and exits `6` |
| `--parallel N` | Files in flight at once, for this run; replaces `transfer.parallel_files` and `transfer.max_files` |
| `--sudo` | Write or read through sudo on the host; the password is asked on the terminal and never stored |
| `--stdin` | Read the host password from a pipe |
| `--json` | Output `command`, `alias`, `files` (`name`, `state`, `done`, `total`, `verification`) and `notes` |

`Ctrl+C` stops the transfer (exit `130`). Run the same command again, or `emt transfer resume`, to continue from the `.emuterra-part-<hash>` file.

### The transfer queue — `emt transfer`

`transfer` works on the journal (`transfers.json`) of past and interrupted transfers, not on the window's live queue. For that, use [`--window`](window.md#the-windows-own-queue-and-tunnels----window).

| Command | Effect |
|---|---|
| `transfer ls` | List tasks |
| `transfer pause ID\|--all` | Mark tasks paused |
| `transfer resume ID\|--all` | Run marked tasks here, keeping finished chunks |
| `transfer cancel ID\|--all` | Mark tasks cancelled |
| `transfer rm ID` | Remove a done, failed or cancelled task; an active one exits `2` (cancel it first) |
| `transfer clear` | Remove all done and cancelled tasks; failed ones stay |
| `transfer sweep` | Delete leftover part files |

`sweep` deletes only part files named in the journal for tasks that will not resume. The other `transfer` commands and the window's start-up do the same.

## Browse a host — `emt sftp`

Without a command, `sftp` opens an interactive prompt. With a command, it runs it and exits.

```bash
emt sftp web-1
emt sftp web-1 ls -l /srv/logs
emt sftp --batch commands.txt web-1
```

Commands: `ls [-a] [-l]`, `cd`, `lcd`, `pwd`, `get`, `put`, `mkdir`, `touch`, `rm` (`-r --yes` for a folder), `rmdir`, `mv`, `cp`, `chmod MODE PATH`, `stat`, `ln -s`, `readlink`, `df`, `compare LOCAL REMOTE` and `help`.

| Flag | Meaning |
|---|---|
| `--batch FILE` | Run one command per line; stop at the first failure |
| `--stdin` | Read the host password from a pipe |
| `--scp` | Use SCP for this session; it cannot resume and checks the size only |
| `--sudo` | Run the SFTP server under sudo; put it before the host, not with `--scp` |
| `--json` | JSON output; names that are not valid UTF-8 are escaped |

- `get` and `put` behave like the standalone commands and reuse the session's sign-in.
- `cp SRC… DST` copies into an existing folder `DST`; folders are copied as trees.
- `cp SRC DST`, where `DST` is not a folder, copies one file to a new name. An existing file is left alone. The output says whether the server copied it or the data passed through your computer (`"way": "server"|"client"` in JSON).
- Names that are empty, `.`, `..` or contain a separator are refused.
- `chmod` accepts octal (`640`) and symbolic (`u+x`, `go-w`, `a=rwx`, `ug=rw`) modes.

## Edit a file on a host — `emt edit`

```bash
emt edit web-1:/srv/logs/app.log
emt edit --editor vim web-1:/srv/logs/app.log
```

The file is copied to a private directory (mode `0700`) in the cache directory. Each save is uploaded with an atomic replace. The copy is deleted when you finish.

The editor is `sftp.editor`; empty means the system's default application.

| Flag | Meaning |
|---|---|
| `--editor PROG` | Editor for this run |
| `--stdin` | Read the host password from a pipe |

### The file changed on the server

If the server copy changed since you fetched it, nothing is written and you are asked to `overwrite`, `save as` (written beside the original) or discard. Any other answer discards the save.

## See also

- [Moving files and folders](../file-transfer.md)
- [Editing a file on the server](../file-transfer.md#editing-a-file-on-the-server)
- [Compare and sync folders](compare-and-sync.md)
