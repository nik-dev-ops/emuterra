# AI assistant and MCP server

Ask an AI model to explain, write or fix commands, and let AI agents work with your sessions through the MCP server. Nothing runs without your decision unless you choose a permissive `ai.permission` level.

## Prerequisites

- `ai.enabled = true`. When it is `false`, the palette and **Ask AI…** are unavailable.
- An AI profile (**Settings → AI**, or `ai.toml`, selected by `ai.profile`). The API key is kept in the credential store (`emt ai key set|ls|rm`). A profile with an empty `api_key_ref` is a local endpoint without a key.

## Use the palette

Press `Ctrl+Shift+I` (`ai.palette_key`; the other allowed value is `ctrl+alt+i`), or right-click selected text and choose **Ask AI…**. Press `1`–`7` or choose an action:

| # | Action | Command line |
|---|---|---|
| 1 | **Explain the last command** | `emt ai explain` |
| 2 | **Make a command** | `emt ai command` |
| 3 | **Fix an error** | `emt ai fix` |
| 4 | **Explain the selection** | `emt ai explain` |
| 5 | **Translate** | `emt ai translate` |
| 6 | **Summarise** | `emt ai summarise` |
| 7 | **Strengthen the prompt** | sends nothing |

Opening the palette sends nothing. Choosing an action sends the selection, the last command and the last `ai.context_lines_default` lines, redacted according to `ai.redact`, to your profile's endpoint. Errors appear in the status strip. With no profile, the panel offers a button to open **Settings → AI**.

**Ask AI…** needs a selection; it says whether none exists, it is no longer valid, or it has no text.

## The suggestion panel

The panel shows the command exactly as returned, a warning if it contains `sudo`, `rm`, `dd`, `mkfs` or `shutdown` as a whole word, and an optional reason (`Why:`).

| Button | Effect |
|---|---|
| **Reject** | default; types nothing |
| **Run here** | types the command into the session, without Enter |
| **Copy** | copies the command |
| **Edit…** | edit it first; **Run here** then types your text |

The command line's `emt ai` commands print a suggestion and run nothing.

`emt ai vision --image PATH [PROMPT]` sends a PNG, JPEG, GIF or WebP file (up to `ai.image_max_bytes`). Screen capture and picking images from the SFTP browser are not supported.

## The MCP server

`emt mcp --stdio` serves JSON-RPC 2.0 over standard input and output and opens no port. It offers these tools on the running window:

| Tool | What it does |
|---|---|
| `list_sessions`, `list_tunnels`, `list_hosts` | list sessions, tunnels, hosts |
| `read_output`, `search_output`, `wait_output` | read, search or wait for session output |
| `read_screen` | read the screen as it is now, for full-screen programs |
| `list_files` | list a session's files |
| `open_session`, `close_session` | open or close a session |
| `download_file`, `upload_file` | transfer files |
| `run_command` | run a command on a host, bounded by `parallel.default_timeout_ms` |
| `run_in_session` | type a command into a visible session and wait |
| `send_input` | type text into a session |
| `send_key` | press one key, such as `ctrl+c` or `up` |
| `explain_output` | explain output with a model |

Resources: `emuterra://sessions`, `emuterra://hosts`, `emuterra://tunnels`, each gated like its tool.

### Permissions

`ai.permission` decides which calls ask first. The default, `ask`, asks for everything except the lists of sessions and tunnels. The levels, the remembered answers and the command rules are in [Let an AI agent work in a session](let-an-agent-work.md).

- A host that is not open in the window is asked about at every level. Another session on an open host is not.
- `ai.mcp.deny` refuses tools, and `ai.mcp.allow_hosts` limits hosts.
- Credentials recognised in terminal output are masked before the agent gets it, unless `ai.redact` is off.

Changes to these settings apply to the next call; `ai.redact` applies when the server starts.

### The network transport

The window can also serve MCP over Streamable HTTP at `http://127.0.0.1:7737/mcp`. The status strip shows when it listens.

| Setting | Effect |
|---|---|
| `ai.mcp.transport` | `stdio` (default) or `listen` |
| `ai.mcp.listen` | `host:port`; default `127.0.0.1:7737`; empty means no listener |
| `ai.mcp.allow_remote` | required for a non-loopback address |
| `ai.mcp.allow_remote_cleartext` | also required, because the transport is plain HTTP; prefer an SSH tunnel to the loopback |

- Every bind, including loopback, requires a per-install bearer token kept in the credential store. A missing or wrong token gets `401`.
- Requests with an `Origin` header, or a `Host` that does not match the bound address, get `403`.
- The server streams nothing to the client and offers no sessions.

### The command line as a client

```sh
emt mcp --url http://127.0.0.1:7737
emt mcp --url http://127.0.0.1:7737 --method tools/call --params '{"name":"list_sessions"}'
```

It sends one message and prints the answer (`--method` defaults to `initialize`). The token comes from the credential store, never from the command line. `https` URLs are refused.

## Audit log

Every palette answer and gated call is recorded, readable with `emt ai audit`. A palette entry is `allowed` (**Run here**), `refused` (**Reject**) or `dismissed` (closed, or **Copy**). Entries record time, profile, tool, session and byte count, never the command, prompt or key. `ai.audit = false` turns it off. The file is `ai.audit_path`, or `<config>/logs/ai-audit.jsonl`.

## See also

- [Let an AI agent work in a session](let-an-agent-work.md)
- [Command line: AI](cli/ai.md)
- [Configuration: the AI's audit log](configuration.md#the-ais-audit-log)
- [Settings reference](settings-reference.md)
