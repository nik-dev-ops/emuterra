# Compare and sync folders

Compare two folders, or make a destination match a source. One side is a local folder and the other `HOST:PATH`. Two remote sides are not supported.

## Compare two folders — `emt diff`

Nothing is written. The exit code is `0` when the sides match and `1` when they differ.

```console
$ emt diff ./logs web-1:/srv/logs
the size differs: app.log (4096 and 5120 bytes)
only in the left: yesterday.log (file)
only in the right: today.log (file)
```

| Flag | Meaning |
|---|---|
| `--checksum` | Compare contents, not only size and time |
| `--text` | Compare two files and print a unified diff |
| `--json` | Output `left`, `right`, `equal`, `differences` (`path`, `kind`, values) and `notes` |

```bash
emt diff --checksum ./logs web-1:/srv/logs
emt diff --text ./app.log web-1:/srv/logs/app.log
```

Limits of `--text`:

- A file larger than `sftp.diff_text_max_kb` is refused without being read.
- Files more than 1000 edit steps apart are refused: `the two files are too different to compare`. A replaced line counts as two steps.

## Copy a folder — `emt sync`

`sync` copies one way: the source is the truth.

```console
$ emt sync ./logs web-1:/srv/logs
✓ sync — 2 copied, 0 removed
  + app.log
  + today.log
```

| Flag | Meaning |
|---|---|
| `--dry-run` | Print the plan and write nothing |
| `--delete` | Remove files and folders that exist only on the destination |
| `--checksum` | Compare contents |
| `--stdin` | Read the host password from a pipe |

Safety rules:

- Nothing is deleted without `--delete`. No setting turns it on.
- A symbolic link in the source is not copied. It is named in the output, and `--delete` leaves what the destination holds at that path.
- On Windows and macOS, `--delete` keeps a local file whose path differs from a source path only by letter case: it is the same file.
- A missing source exits `5` and changes nothing.
- A destination that contains the source exits `2`.
- A server file name that contains a separator or NUL, or is `..`, is refused with a note; the rest continues. `--delete` leaves what the destination holds at a refused name.

Transfers work like [`put` and `get`](files.md#move-a-file--emt-put-and-emt-get), with one sign-in.

## See also

- [Files on a host](files.md)
- [Files and transfers](../file-transfer.md)
