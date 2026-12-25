# IPC and automation

Scripts and agents reach Emuterra three ways: the `emt` CLI on its own, the CLI talking to a running window over local IPC, and an MCP server. `emuterra-ipc` holds the protocol and transport, `emuterra-cli` the commands, and `emuterra-ai` the MCP server.

## Command line

Product operations live in GUI-independent crates, so each has a CLI form. Standard output carries data and standard error carries notes and faults. `--json` output and exit codes are stable contracts. See the [command reference](../reference/cli.md).

Most commands work without a window. Commands such as `open`, `tabs`, `close`, `broadcast` and `session` need one and exit `9` when none is running. With `--window`, `put`, `get`, `transfer` and `tunnel` use the window's queue instead of this process's.

## Endpoint

| Platform | Endpoint | Access |
|---|---|---|
| Linux | Unix socket in the runtime directory, or the cache directory | Socket `0600` in a `0700` directory |
| Windows | Named pipe whose name includes the user's SID | That SID only; remote clients refused |

`cli.ipc_path` overrides the location. `EMUTERRA_IPC_NAMESPACE` separates test instances from a user's window and is not used by the product.

The server checks each peer's identity and closes the connection without a reply when it is another user. There is no network listener.

## Protocol

Messages are JSON with a 4-byte length prefix and a protocol version. A request has a version, an ID and one command. Frames larger than `cli.ipc_max_message_bytes` are refused before the body is read.

| Commands | Purpose |
|---|---|
| `OpenTab`, `NewWindow`, `CloseTab`, `ListTabs` | Tabs and windows |
| `Broadcast`, `PlayMacro`, `Exec`, `ParallelRun` | Send input and run commands |
| `ReadOutput`, `SearchOutput`, `ReadScreen`, `SendKey`, `RunInSession`, `WaitOutput` | Work with terminal sessions |
| `ListFiles`, `Transfer`, `Tunnel` | Files, transfers and tunnels |
| `SecretPrompt`, `Confirm` | Ask the person |
| `Status`, `Ping`, `Quit`, `McpActivity` | Lifecycle and reporting |

The protocol is not encrypted. A `SecretPrompt` answer crosses it in clear text, protected only by the access rules above. An optional frame recorder for auditing exists behind the `proof-audit` build feature, which is off in releases.

## Server rules

Keep these when you change the server.

- One request per connection. The accept loop only hands off; each connection runs on a worker from a bounded pool.
- A request ID is claimed before the handler runs. A repeated ID waits for and returns the first answer, so a retry never acts twice. `cli.ipc_dedup_entries` bounds the table.
- A panicking handler is reported as an internal fault and does not stop the accept loop.
- The window carries out commands in its own tick and never blocks on a client.
- A command takes the same code path as the equivalent click.
- A broadcast never sends `Ctrl+C` to every pane.

## Single instance

`general.single_instance` controls a second window process:

| Value | Behaviour |
|---|---|
| `reuse` | Hand the requested hosts to the running window and exit |
| `spawn` | Open an independent window without the socket |
| `error` | Print a message and exit `9` |

A lock file holds the process ID. Because IDs are reused, the socket is the authority: the window pings it before taking over a lock. A lock whose holder cannot be shown to be alive is taken over.

`emt ssh` opens its session in the CLI, in the window, or by asking, according to `cli.ssh_default`.

## MCP server

`emt mcp` speaks JSON-RPC 2.0. It uses standard input and output, or Streamable HTTP when `ai.mcp.transport` is `listen`, on `ai.mcp.listen` (loopback by default).

| Class | Tools |
|---|---|
| Names and states | `list_sessions`, `list_tunnels` |
| Reading | `list_hosts`, `read_output`, `search_output`, `wait_output`, `read_screen`, `list_files` |
| Changes | `open_session`, `close_session`, `download_file`, `upload_file` |
| Sends content to a model | `explain_output` |
| Executes | `send_input`, `send_key`, `run_command`, `run_in_session` |

The server also offers the resources `emuterra://sessions`, `emuterra://hosts` and `emuterra://tunnels`. Session tools need a running window and refuse without one.

Every call passes the same permission function, whatever the transport. A tool's class decides whether it runs, asks or is refused. A new tool must be given a class. The full rules, including the listener's token and origin checks, are in the [security model](security.md#assistant-and-mcp-gate).

## See also

- [Security model](security.md)
- [Command reference](../reference/cli.md)
- [Settings and bookmarks](settings.md)
