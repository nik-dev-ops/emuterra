# File transfer

How copying, browsing and syncing files works. This page is for contributors who change the transfer engine, the SFTP client or SCP mode.

## Layers

```text
window / CLI  ->  emuterra-transfer (decides)  ->  Backend trait  ->  emuterra-sshfs (does)
                  sans-IO state machine                              SFTP + local files
```

| Crate | Owns |
|---|---|
| `emuterra-transfer` | Scheduler, chunking, memory budget, retry, rate limit, journal, verification, compare and sync plans, text diff |
| `emuterra-sshfs` | SFTP v3 codec and client, the SFTP backend, SCP protocol parsers, remote path type |
| `emuterra-core` | Opens the SSH channels the backend runs on; runs SCP transfers |

The engine has no I/O, clock or runtime. It takes events and the current time and returns actions; the backend carries them out. `emuterra-sshfs` takes a byte stream and does not depend on the SSH crate, so tests run over an in-memory pipe.

## Scheduling

A file task moves from queued through a first check of the source, transferring, a final check, verifying and replacing, and ends done, failed or cancelled. It can be paused, and a paused task always carries a reason.

- Files are split into chunks of `transfer.chunk_size_kb`. A zero-byte file is one empty chunk. Offsets are `u64`.
- A memory budget of `transfer.max_memory_mb` is granted per chunk and returned when the grant is dropped.
- Parallelism works at three levels: files, chunks within a file, and requests in flight on a channel.
- The adaptive controller sets how many files are in flight. It adds streams while throughput rises, and cuts them on a plateau, rising latency or an error.
- Retries use exponential backoff with jitter and a cap; `max_attempts` counts all attempts.
- `transfer.rate_limit_bps` bounds throughput.

Priority 0 is the most urgent.

**Pause and Cancel do not wait for the chunk.** The engine decides what they mean. A chunk already with a channel reads a shared stop flag before every request, so no further request is sent. A stopped chunk is neither done nor failed, and is sent again from its start.

**Watching a large queue is cheap.** The engine marks each task with a number that changes when its view would. Build a view only for a task whose mark changed; a view copies the task's strings and chunk list.

## Safety rules

**The destination is replaced only at the end.** With `transfer.atomic_replace` (on by default), data goes to `<name>.emuterra-part-<id>` and is renamed over the destination after verification. A failed or cancelled transfer then leaves the destination unchanged.

- The client uses `posix-rename@openssh.com` when the server offers it. Otherwise it moves the old file aside before renaming, and logs that step.
- On a server with no usable rename, the part file is copied over the destination, and this is logged.
- A file larger than `transfer.atomic_replace_space_threshold_mb` is written straight over the destination, as is every file when `transfer.atomic_replace` is off.

**Incomplete is a failure.** A source folder that cannot be read completely is reported as failed, and the readable part is copied. A folder is refused when the conflict rule keeps existing files and the destination cannot be listed.

**A move removes originals only when all of them arrived.** Otherwise nothing is removed, and the report names what was not copied or has changed since.

**A remote name is bytes.** `RemotePath` holds exactly what the server sent. Display escapes non-UTF-8 bytes; requests send the original bytes. A remote name is never interpreted as a command: SCP mode quotes every shell argument.

**Local names are checked.** A name from a server cannot write outside the chosen folder.

**Unknown is not zero.** Every SFTP attribute is optional; a server that omits the file owner does not report user 0.

**Replies match by request ID**, never by arrival order. The client honours the server's `limits@openssh.com` values, with `transfer.request_kb` as its own ceiling.

## Verification

`transfer.verify` selects the level:

| Level | Check |
|---|---|
| `off` | Nothing |
| `length` | Destination size (default) |
| `remote-hash` | A hash computed by the server, when it supports the extension |
| `local` | For a download, hash of the bytes received against the local file; for an upload, size only |
| `full` | As `local`, and the destination is read back completely |

`transfer.checksum_algo` is `blake3` or `crc32`. A mismatch fails the task and keeps the old destination.

## Journal and resume

The journal records each task with its chunk bitmap. It is written atomically, at most once per `transfer.journal_interval_ms`. On resume only missing chunks are requested. A task whose source changed or disappeared is not resumed. `emt transfer sweep` removes part files that no resumable task needs.

## Directory listing, compare and sync

Listings are cached per session and path in an LRU with a time to live, including "not found" answers. Writes invalidate the affected paths.

Compare produces a sorted list of differences by size, time and optionally content. A sync plan is computed from it and shown before anything changes. Sync copies one way and removes files only when you ask for it. A removal never takes what the source holds as a symbolic link or a refused name, or, on a local disk that ignores letter case, under another case. The text diff is bounded and reports files that differ too much.

## SCP mode

`sftp.mode` is `auto`, `sftp` or `scp`; `auto` falls back to SCP when SFTP is unavailable. Listing and file operations then run as quoted commands over the session's connection. Copies do not use the engine or the `Backend` trait: `emuterra-core` sends each file as one SCP stream and then checks its size. A failed or cancelled transfer removes its part file, if the server can still be asked. A pipe that does not move for `transfer.timeout.stall_ms` fails the transfer. SCP transfers cannot be resumed, and the other verification levels need SFTP.

## Testing

`emuterra-sshfs` has an in-process SFTP server behind the `test-support` feature. It serves only a temporary directory, rejects paths that escape it and can inject faults. A loopback SSH server example, `sftp-server`, is used for benchmarks. Fuzz targets cover the SFTP and SCP parsers and the listing parser.

## See also

- [File transfer guide](../guide/file-transfer.md)
- [Command reference: files](../reference/cli/files.md)
- [Architecture overview](README.md)
