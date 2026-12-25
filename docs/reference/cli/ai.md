# AI and MCP

Configure the assistant, run its actions and serve MCP. Global options and exit codes are in the [command reference](../cli.md).

## `emt ai`

The AI — its key, its setup, its actions, its log and its profile file.

```text
emt ai [OPTIONS] <COMMAND>
```

## `emt ai key`

The AI's key in the credential store — set, ls, rm.

```text
emt ai key [OPTIONS] <COMMAND>
```

## `emt ai key set`

Save the key of one field of one profile.

```text
emt ai key set [OPTIONS] <PROFILE> <FIELD>
```

| Argument | Description |
|---|---|
| `<PROFILE>` | The profile the key belongs to — `default` |
| `<FIELD>` | The field the key belongs to — `anthropic` |

| Option | Description |
|---|---|
| `--stdin` | Read the key from standard input instead of the terminal |

Example:

```sh
emt ai key set default anthropic
```

## `emt ai key ls`

List the AI's keys — the references only, never the values.

```text
emt ai key ls [OPTIONS]
```

| Option | Description |
|---|---|
| `--stdin` | Read the master password from standard input instead of the terminal |

Example:

```sh
emt ai key ls
```

## `emt ai key rm`

Remove one key of the AI.

```text
emt ai key rm [OPTIONS] <PROFILE> <FIELD>
```

| Argument | Description |
|---|---|
| `<PROFILE>` | The profile the key belongs to — `default` |
| `<FIELD>` | The field the key belongs to — `anthropic` |

| Option | Description |
|---|---|
| `--stdin` | Read the master password from standard input instead of the terminal |

Example:

```sh
emt ai key rm default anthropic
```

## `emt ai check-command`

Say what the MCP command rules make of a command, an SQL text or a script.

```text
emt ai check-command [OPTIONS] <TEXT>
```

| Argument | Description |
|---|---|
| `<TEXT>` | The text, or `@FILE` to read it from a file |

| Option | Description |
|---|---|
| `--sql` | Read the text as SQL |
| `--script <EXT>` | Read the text as the content of a script with this extension |

Example:

```sh
emt ai check-command "rm -rf /tmp/build"
```

## `emt ai test`

Check the AI's own setup — the profile, the model, the key and the endpoint.

```text
emt ai test [OPTIONS]
```

| Option | Description |
|---|---|
| `--ai-profile <NAME>` | The profile of `ai.toml` to check — `default` |

Example:

```sh
emt ai test
```

## `emt ai models`

List the models the endpoint lists.

```text
emt ai models [OPTIONS]
```

| Option | Description |
|---|---|
| `--ai-profile <NAME>` | The profile of `ai.toml` to list the models of — `default` |

Example:

```sh
emt ai models
```

## `emt ai explain`

Explain the text of a file or of standard input.

```text
emt ai explain [OPTIONS] [PATH]
```

| Argument | Description |
|---|---|
| `[PATH]` | The file to read, or `-` for standard input (standard input by default) |

| Option | Description |
|---|---|
| `--file <PATH>` | The file to read — the same as giving the path as the argument |
| `--ai-profile <NAME>` | The profile of `ai.toml` to use — the settings' `ai.profile` by default |

Example:

```sh
emt ai explain error.log
```

## `emt ai fix`

Suggest a fix for the error in a file or in standard input.

```text
emt ai fix [OPTIONS] [PATH]
```

| Argument | Description |
|---|---|
| `[PATH]` | The file to read, or `-` for standard input (standard input by default) |

| Option | Description |
|---|---|
| `--file <PATH>` | The file to read — the same as giving the path as the argument |
| `--ai-profile <NAME>` | The profile of `ai.toml` to use — the settings' `ai.profile` by default |

Example:

```sh
emt ai fix build.log
```

## `emt ai command`

Turn a request in plain language into a command and print it.

```text
emt ai command [OPTIONS] [REQUEST]
```

| Argument | Description |
|---|---|
| `[REQUEST]` | The request, in plain language — `-` reads it from standard input |

| Option | Description |
|---|---|
| `--file <PATH>` | Read the request from this file instead of from the argument |
| `--ai-profile <NAME>` | The profile of `ai.toml` to use — the settings' `ai.profile` by default |

Example:

```sh
emt ai command "find files larger than 1 GB"
```

## `emt ai translate`

Translate the text of a file or of standard input.

```text
emt ai translate [OPTIONS] [PATH]
```

| Argument | Description |
|---|---|
| `[PATH]` | The file to read, or `-` for standard input (standard input by default) |

| Option | Description |
|---|---|
| `--file <PATH>` | The file to read — the same as giving the path as the argument |
| `--ai-profile <NAME>` | The profile of `ai.toml` to use — the settings' `ai.profile` by default |

Example:

```sh
emt ai translate notes.txt
```

## `emt ai summarise`

Summarise the text of a file or of standard input.

```text
emt ai summarise [OPTIONS] [PATH]
```

| Argument | Description |
|---|---|
| `[PATH]` | The file to read, or `-` for standard input (standard input by default) |

| Option | Description |
|---|---|
| `--file <PATH>` | The file to read — the same as giving the path as the argument |
| `--ai-profile <NAME>` | The profile of `ai.toml` to use — the settings' `ai.profile` by default |

Example:

```sh
emt ai summarise session.log
```

## `emt ai vision`

Ask the model about an image file.

```text
emt ai vision [OPTIONS] --image <PATH> [PROMPT]
```

| Argument | Description |
|---|---|
| `[PROMPT]` | The question about the picture (a description by default) |

| Option | Description |
|---|---|
| `--image <PATH>` | The image file to send |
| `--ai-profile <NAME>` | The profile of `ai.toml` to use — the settings' `ai.profile` by default |

Example:

```sh
emt ai vision --image screen.png "what failed?"
```

## `emt ai audit`

The decisions in the audit log — and never the content.

```text
emt ai audit [OPTIONS]
```

Example:

```sh
emt ai audit
```

## `emt ai init`

Write the default `ai.toml` — and never over a file that is there.

```text
emt ai init [OPTIONS]
```

| Option | Description |
|---|---|
| `--file <PATH>` | Write the profile file here instead of `<config>/ai.toml` |

Example:

```sh
emt ai init
```

## `emt mcp`

The MCP server and client — JSON-RPC 2.0 over standard input, standard output or the network.

```text
emt mcp [OPTIONS]
```

| Option | Description |
|---|---|
| `--stdio` | Speak on standard input and standard output — the server's transport |
| `--url <URL>` | Talk to the MCP server **over the network** — the listener's URL |
| `--method <METHOD>` | The JSON-RPC method the client sends — `initialize` by default |
| `--params <JSON>` | The parameters of the client's call, as JSON |
| `--stdin` | Read the vault's master password from standard input |

Example:

```sh
emt mcp --stdio
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `3` | The AI endpoint refused the key |
| `4` | Connection failed |
| `5` | Item not found |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |
| `10` | The AI endpoint answered with an error or unreadable data |
