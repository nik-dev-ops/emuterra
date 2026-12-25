# Tunnels, parallel runs, macros and serial

The subsystems that act on a connection or a port without being a terminal. Each has a model crate without I/O and a driver elsewhere.

## Crates

| Crate | Owns | Driver |
|---|---|---|
| `emuterra-tunnels` | Tunnel model, state machine, SOCKS5, byte pump, retry, metrics | `emuterra-core` |
| `emuterra-parallel` | Target selection, scheduler, output capture, views, export | `emuterra-core`, window, CLI |
| `emuterra-serial` | Port trait, Unix and Windows ports, session model | Window, CLI |
| `emuterra-macro` | Macro playback: calls, waits and effects | Window |

The macro model and file format are in `emuterra-session`; the recorder is in `emuterra-ui`. The `emt macro` commands manage the files and ask a running window to play.

`emuterra-tunnels`, `emuterra-parallel` and `emuterra-serial` have no SSH and no GUI dependency. Tests check the dependency lists.

## Tunnels

A tunnel is local (`-L`), remote (`-R`) or dynamic (`-D`, a SOCKS5 proxy). The stored form in the bookmarks or tunnel file is converted into the model; a value that cannot be honoured, such as an unknown kind or a listener on port 0, is refused.

The sans-IO crate names the doors it needs (open a channel, request a remote forward, accept a client). `emuterra-core` implements them over SSH, with one connection per host.

### States and reconnect

A tunnel is pending, starting, running, stopped, failed, or waiting to reconnect. Failures are transient or permanent. A permanent failure, such as a refused password, is not retried. Transient failures retry with exponential backoff, jitter and a cap (`tunnels.reconnect`, `tunnels.reconnect_backoff_ms`, `tunnels.reconnect_max_backoff_ms`).

### Rules

- The default bind address is `127.0.0.1`. A bind outside the loopback needs explicit confirmation (`--expose`), whether it comes from the CLI or the window.
- For a remote forward, the server cannot choose the local target. The channel goes only to the configured address.
- The byte pump propagates a half-close and ends both sides on an error.
- The SOCKS5 codec follows RFC 1928 and RFC 1929 and is pure.

## Parallel runs

`emt run` and **Run on many hosts…** use the same model and SSH runner.

- **Selection:** aliases, open sessions, a folder with its sub-folders, a name pattern or a filter query.
- **Tokens:** `%h`, `%u`, `%p`, `%n`, `%d` and `%%` are substituted per host; a token with no value is reported.
- **Scheduler:** a pure state machine that hands out tasks up to the concurrency limit, applies per-host timeouts and the stop-on-first-failure switch, and handles cancel.
- **Runner:** one runtime for the whole run; one connection and one exec channel per host, no PTY, no interactive prompts.
- **Output:** captured per host up to `parallel.output_limit_bytes`; omitted bytes are counted.
- **Views:** table, one block per host, or a prefixed transcript; export to CSV or JSON.

A run over more than `parallel.confirm_above` hosts needs a second confirmation in the window.

## Macros

A macro is a list of steps with waits, sleeps and calls to other macros. Calls are resolved when macros load, so a cycle or a chain deeper than `macro.max_call_depth` is refused before anything runs. Playback is a pure state machine; the window performs the key and pointer effects.

The recorder records the bytes sent, not the keys. It never records input typed into a dialog, and pauses at a line that looks like a password prompt. A startup macro on a bookmark is sealed with a key held in the credential store; if the store cannot be read, it is skipped with a reason.

## Serial console

The port trait covers reading, writing and line settings, with a Unix (`termios`) and a Windows (`DCB`) implementation. The `DCB` conversion is pure and tested on every platform. The session model is generic over the port, takes time as an argument, and handles line mode, echo, reconnect and logging. The window uses this model. `emt serial` drives the port itself, with a non-blocking read so that detaching is noticed, and writes the same log format.

## See also

- [Tunnels guide](../guide/tunnels.md)
- [Run on many hosts](../guide/run-on-many-hosts.md)
- [Serial console](../guide/serial-console.md)
- [Macros](../guide/macros.md)
