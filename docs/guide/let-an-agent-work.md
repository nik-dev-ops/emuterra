# Let an AI agent work in a session

The MCP server lets an AI agent drive a **visible** terminal session while you
watch. The agent connects to `emt mcp --stdio`, runs commands in a session
the window has open, and reads their output when they finish. By default it cannot type a
command without your click, and the window shows what it is doing.

## Add the server to an agent's MCP config

Most MCP clients take a small JSON block in their own configuration file. The
generic shape is:

```json
{
  "mcpServers": {
    "emuterra": {
      "command": "emt",
      "args": ["mcp", "--stdio"]
    }
  }
}
```

The agent's client speaks JSON-RPC 2.0 over standard input and output; the
server opens no port. Start the Emuterra window first, open the terminal session
the agent should use, and give the agent that session's id — `emt tabs`
prints every tab and its id. The tools for a visible session are:

| Tool | What it does |
|---|---|
| `run_in_session` | types `command` and Enter into the named session, waits for the command to finish, and returns its output and exit code when the shell reports one |
| `wait_output` | waits for new output in the named session: a pattern, quiet, or the timeout. The first wait after an input also counts what arrived since that input |
| `read_screen` | returns the screen as it is now, with the cursor; for editors, menus and other full-screen programs |
| `send_key` | presses one key, such as `ctrl+c`, `up` or `enter` |

The first two answer within a bound. `run_in_session` uses OSC 133 shell marks when
the shell emits them (the exit code comes from the finish mark); without the
marks it treats quiet output as the end of the command, and a timeout answers
with `completed: false` and what arrived. `ai.mcp.run_timeout_ms` is the
default wait and its ceiling is ten minutes; `ai.mcp.quiet_ms` is how long
output must stay quiet.

The same operations are on the command line:

```sh
emt session run 3 -- echo hello
emt session wait 3 --pattern READY
emt session screen 3
emt session key 3 ctrl+c
```

## What you see

Before anything reaches the session, the **confirmation panel** shows the
tool's name, the **exact** command and the session's host. *Refuse* is the
default button: a stray Enter, Escape or closing the panel refuses the command
and nothing is typed.

While the agent works, the session's **tab wears the AI agent badge** and the
**status strip** says `MCP: <tool> on <session>`. The badge stays for
`ai.mcp.badge_linger_ms` after the call (five seconds by default). Opening a
session for the agent does not take the focus away from the tab you are typing
in.

**View → AI agent activity** lists the last 200 calls of this window: the time,
the tool, the session or host, the outcome, and the exact text an Execute tool
was given. The list is redacted the same way the window's AI context is, so a
password or token in a command does not appear there.

## Answer once, or for longer

When the request is narrow enough, the panel shows what an answer would cover
(**Remember as**: `cargo test`) and offers two more buttons:

| Button | Effect |
|---|---|
| **Refuse** | nothing runs; this is the default |
| **Allow** | this one call |
| **Allow while connected** | the same rule on the same host, until the agent disconnects |
| **Always on this host** | the same, saved in `ai.mcp.grants` as `host=rule` |

A remembered command covers a longer line only when every part of it is covered:
after `cargo test`, `cargo test && rm -rf build` still asks. A destructive
command, a pipe, a script and a new host are asked about each time.

To take an answer back:

- **Allow while connected** is kept only by the running MCP server and is not
  listed in Settings. It ends when the agent disconnects; to end it earlier,
  disconnect the agent (quit it, or stop the MCP server in its settings).
- **Always on this host** is listed in Settings -> AI, *Allowed without asking
  again* (`ai.mcp.grants`). Remove the entry, and the next call asks again.

## Open hosts only

An agent may open more sessions on a host that has a **connected** session in the
window. Any other host is a new connection, and you are asked **at every level**,
also when a command connects onwards with `ssh`, `scp`, `sftp`, `rsync` or a
similar program. These questions cannot be remembered.

## Choose when the agent asks

By default the agent asks for nearly everything. `ai.permission` changes that:

| Level | A command that is... | Result |
|---|---|---|
| `ask` | anything | asks |
| `auto-nondestructive`, ask only for risky commands | safe (`ls`, `cat`, `git status`, `SELECT`...) | runs |
| | destructive (`rm`, `mv`, `DROP`, `> file`...) or unknown | asks, with the rule on the panel |
| | denied (`rm -rf /`, `mkfs`, `DROP DATABASE`, `reboot`...) | refused, no question |
| `auto-all`, do not ask | anything but denied | runs |
| | denied | refused, no question |

Three advanced levels remain: `auto-safe` asks for everything but reading, `auto`
asks only for commands and uploads, and `auto-all-destructive` ignores the deny list.

`auto-all` and `auto-all-destructive` warn at start-up. The tool list
`ai.mcp.deny` and the host list `ai.mcp.allow_hosts` always apply.

The rules are three lists you can edit in Settings -> AI, or with
`emt config set`: `ai.mcp.rules.deny`, `ai.mcp.rules.destructive` and
`ai.mcp.rules.safe`. A rule is words (`git push --force`); `a|b` inside one
rule are alternatives (`systemctl stop|restart`). Words match whole words:
`firmware` is not `rm`. `ai.mcp.host_permission` takes entries like
`web-1=auto-nondestructive`; the most specific match wins over
`ai.permission`.

Try a rule without running anything:

```sh
emt ai check-command "sudo rm -rf /tmp/x"       # destructive (rm)
emt ai check-command --sql "select 1; drop database x"   # deny (DROP DATABASE)
```

What the rules cannot see: they read the text of the command. A program that
deletes things by itself, a shell alias or function on the host, or a script
the agent did not upload in this session is **unknown**, never safe. A script
the agent uploads is read when it is uploaded; a command that runs it is
judged by that content.

## How to refuse

- Press **Refuse** (or Escape) in the confirmation panel.
- Name a tool in `ai.mcp.deny` to refuse it outright, without a question.
- Put only the hosts the agent may act on in `ai.mcp.allow_hosts`.
- Keep `ai.permission = "ask"` (the default) or `ai.permission = "auto-safe"`;
  an `Execute` tool is confirmed under `ask`, `auto-safe` and `auto`.
- Turn the server off with `ai.mcp.enabled = false`.

Every decision is written to the audit log; `emt ai audit` prints it.

## See also

- [AI assistant and MCP server](ai.md)
- [Settings reference](settings-reference.md)
