# AI and the MCP server

Set up AI profiles, run AI actions on text or images, and serve Emuterra to MCP clients.

Prerequisites: a profile in `ai.toml` (`emt ai init`) and, for hosted providers, a key.

## The AI's key — `emt ai key`

Keys are kept in the system keyring or vault, never in `ai.toml`. The profile holds a reference:

```toml
[[profiles.default]]
provider = "anthropic"
model = "claude-opus-5-5"
api_key_ref = "emuterra.ai.default.anthropic"
```

| Command | Effect |
|---|---|
| `ai key set PROFILE FIELD` | Save a key, typed hidden on the terminal |
| `ai key ls` | List references, never values |
| `ai key rm PROFILE FIELD` | Delete a key |

A key cannot be given on the command line. A pipe needs `--stdin`, and an empty key is refused. Without a key, nothing is sent.

## The AI's setup — `emt ai test` and `emt ai models`

```console
$ emt ai test
profile:  default
provider: anthropic
model:    claude-opus-5-5
endpoint: https://api.anthropic.com
key:      in the credential store
answer:   the endpoint answered (claude-opus-5-5)
```

`ai test` sends one small request (timeout `ai.request_timeout_ms`). Without a key it says `no key` and asks nothing.

`ai models` lists the models of an OpenAI-compatible endpoint (Ollama, vLLM, LM Studio, llama.cpp, OpenRouter, Groq, Together). For Anthropic it shows only the profile's model.

Both accept `--ai-profile NAME` (default `ai.profile`) and `--json`, which reports the key only as `has_key`. `--ai-profile` is not the global `--profile`, which selects a settings profile.

| Code | Meaning |
|---|---|
| `0` | Success, or no key and nothing asked |
| `2` | Usage error |
| `3` | The endpoint refused the key (401, 403) |
| `4` | Connection failed |
| `5` | No such AI profile |
| `8` | Invalid configuration, or the endpoint may not receive the key |
| `10` | The endpoint answered with an error or unreadable data |

## Use the AI — `emt ai explain`, `fix`, `command`, `translate`, `summarise`

| Command | Asks for |
|---|---|
| `ai explain [PATH]` | What the output means |
| `ai fix [PATH]` | A fix for the error |
| `ai command "…"` | A command for a plain-language request |
| `ai translate [PATH]` | A translation |
| `ai summarise [PATH]` | A summary |
| `ai vision --image PATH [PROMPT]` | A question about a PNG, JPEG, GIF or WebP image (default `Describe this image.`) |

Text comes from `PATH`, `--file`, or standard input (no argument or `-`). Give only one. For `command`, the argument is the request itself.

```bash
emt ai explain nginx-check.txt
tail -40 deploy.log | emt ai summarise -
emt ai command "find the ten largest files under /var"
```

- Nothing is executed. A command that changes the system is marked `the command changes the system` on standard error, or `changes_system` in JSON.
- Before sending, `ai.redact` masks passwords, API keys, bearer tokens, JSON web tokens and PEM private keys as `«redacted»`.
- The text is limited by `ai.context_lines_default` and `ai.context_max_bytes`.
- `ai.enabled = false` refuses (exit `8`).
- An image over `ai.image_max_bytes` (5 MiB) or a non-image is refused before anything is sent (exit `2`).

Exit codes are as above; `2` also means nothing to send, and `8` an unreadable file or missing key.

### Try the command rules — `emt ai check-command`

```bash
emt ai check-command [--sql | --script EXT] TEXT|@FILE
```

Prints the verdict of your `ai.mcp.rules.*` lists: `safe`, `destructive (RULE)`, `deny (RULE)` or `unknown (WHY)`. `--sql` treats the text as SQL, `--script sql|sh` as a script file, `@FILE` reads a file. Nothing runs.

### The decisions — `emt ai audit`

Shows the permission decisions: time, profile, tool, a short summary and the answer (`allowed`, `asked`, `allowed after approval`, `refused`, `dismissed`). Content is never logged.

The file is `ai.audit_path`, or `logs/ai-audit.jsonl` in the config directory. `ai.audit = false` turns it off. An unreadable log exits `8`. `--json` returns `path`, `state` (`off`, `missing`, `records`, `unreadable`), `decisions` and `unreadable`.

### The profile file — `emt ai init`

Writes a template `ai.toml` (or `--file PATH`). An existing file is never replaced (exit `8`).

## The MCP server — `emt mcp --stdio`

An MCP client starts this process and exchanges JSON-RPC 2.0 messages, one per line. No port is opened.

```json
{
  "mcpServers": {
    "emuterra": { "command": "emt", "args": ["mcp", "--stdio"] }
  }
}
```

- `--stdio` or `--url` is required.
- `ai.mcp.enabled = false`, or `ai.mcp.transport` other than `stdio`, exits `8`.
- Every call passes the permission gate (`ai.permission`, `ai.mcp.deny`, `ai.mcp.allow_hosts`) and is logged.
- Tools that need a live session are refused when no window is running.

### The client — `emt mcp --url URL`

Sends one request to the window's listener (`ai.mcp.transport = "listen"`):

```bash
emt mcp --url http://127.0.0.1:7737
emt mcp --url http://127.0.0.1:7737 --method tools/call --params '{"name":"list_sessions"}'
```

`--method` defaults to `initialize`; `--params` is JSON. The bearer token comes from the credential store. Only plain HTTP is supported; `https` URLs are refused.

## See also

- [The AI assistant](../ai.md)
- [Settings reference](../settings-reference.md)
