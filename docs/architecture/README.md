# Architecture

Emuterra is a Rust workspace with one GUI-independent core and two front ends:
a native window (`emuterra-gui`) and a command line (`emt`). This page gives the
layers, the crates and the rules between them.

## Layers

| Layer | Responsibility |
|---|---|
| Front ends | Window and command line: input, drawing, prompts |
| Application core | Connect orchestration, session model, parallel runs, transfers, tunnels |
| Engines and protocols | SSH, SFTP, terminal emulation, transfer scheduling, tunnel state |
| Platform and storage | Pseudo-terminals, serial ports, credential storage, settings, files |

## Crates

Dependencies are the internal, non-development ones. A trailing `?` marks an
optional dependency enabled by a cargo feature.

| Crate | Purpose | Depends on |
|---|---|---|
| `emuterra-sshconf` | Parser and resolver for OpenSSH client configuration | none |
| `emuterra-fsutil` | Atomic writes and owner-only permissions | none |
| `emuterra-ptyx` | Pseudo-terminal and ConPTY behind one API | none |
| `emuterra-termcore` | Cell grid, VT parser, widths and colours | none |
| `emuterra-secrets` | OS keyring and encrypted vault | `fsutil` |
| `emuterra-session` | Settings, profiles and bookmarks | `sshconf`, `fsutil` |
| `emuterra-ipc` | Versioned JSON frames over a peer-checked local socket | `fsutil` |
| `emuterra-sshcore` | SSH connection, authentication and channels | `fsutil` |
| `emuterra-transfer` | Transfer engine: chunks, memory budget, retries, journal | `session`, `fsutil` |
| `emuterra-sshfs` | SFTP protocol codec, client and file-manager model | `session`, `transfer`, `fsutil` |
| `emuterra-tunnels` | Tunnel model, state machine and SOCKS5 | `session` |
| `emuterra-parallel` | Target selection and scheduling for parallel runs | `session` |
| `emuterra-serial` | Serial port settings, enumeration and access | `session` |
| `emuterra-macro` | Macro playback | `session` |
| `emuterra-ai` | Assistant providers, redaction, budgets and the MCP server | `session`, `secrets`, `ipc`, `fsutil` |
| `emuterra-update` | Update manifest, signature verification and install rules | `fsutil` |
| `emuterra-update-http` | HTTP transport for the updater | `update` |
| `emuterra-core` | Connect orchestration and operations shared by the window and the command line | `sshconf`, `sshcore`, `sshfs`, `session`, `secrets`, `transfer`, `tunnels`, `parallel`, `fsutil` |
| `emuterra-viewmodel` | View models independent of the window toolkit | `core`, `session`, `termcore`, `transfer` |
| `emuterra-termgpu` | GPU drawing of the grid and the font atlas | `termcore`, `session` |
| `emuterra-ui` | The native window | `core`, `viewmodel`, `termgpu` and most of the above |
| `emuterra-cli` | The command line | `session`, `sshconf`, `ipc` and others; the SSH stack is optional |

## Dependency rules

- **Core operations are GUI-free.** Product operations live in crates without a
  window dependency and are reachable from the command line.
- **Protocol code is sans-IO** where it decides things: the transfer scheduler,
  the tunnel state machine and the parallel model take events and time as
  arguments. The SFTP codec works on bytes, and the SFTP client takes a byte
  stream, not an SSH session.
- **`emuterra-termcore` and `emuterra-fsutil` have no heavy dependencies.** The
  terminal core knows nothing about SSH or drawing.
- **The assistant crate has no GUI and no SSH.** It receives text and asks the
  running window over IPC for anything that needs a live session.
- **No system libraries.** No OpenSSL, libssh2 or vcpkg.
- **`unsafe` is limited** to platform calls with a `// SAFETY:` comment. The
  parser, terminal core, session and secrets code has none.
- **The CLI stays small.** Its SSH, credential and transfer commands are behind
  the `trust` feature, and AI commands behind `ai`.

## How a connection flows

1. The front end names a host: an SSH config alias, a bookmark or a typed target.
2. `emuterra-sshconf` resolves the configuration; bookmark settings are applied
   on top, and command-line options win.
3. `emuterra-core` prepares the target, including the `ProxyJump` chain. A
   directive the build cannot honour is refused before anything is dialled.
4. `emuterra-sshcore` connects hop by hop. Every hop has its own host-key check
   and its own credentials. A tunnel to the next hop carries the next connection.
5. Credentials come from the agent, key files, the credential store or a prompt.
   A password is saved only after the connection succeeded.
6. A channel with a pseudo-terminal is opened. Its bytes go to
   `emuterra-termcore`, which updates the grid.
7. The front end draws the grid (`emuterra-termgpu` in the native window) and
   sends input back on the same channel.

Local shells use `emuterra-ptyx`, and serial consoles use `emuterra-serial`, in
place of steps 2 to 6.

## Pages

| Page | Subject |
|---|---|
| [Security model](security.md) | Guarantees, secrets, host keys, IPC and the assistant gate |
| [SSH configuration](ssh-config.md) | Parsing and resolving `~/.ssh/config` |
| [Settings](settings.md) | Schema, profiles, bookmarks and files |
| [Terminal](terminal.md) | Emulation and rendering |
| [File transfer](file-transfer.md) | Transfer engine and SFTP |
| [Tunnels and parallel runs](tunnels-and-parallel.md) | Port forwards and many-host execution |
| [User interface](user-interface.md) | Window structure and dialogs |
| [IPC and automation](ipc-and-automation.md) | Controlling a running window |
| [Testing](testing.md) | Kinds of tests and how to run them |
| [Decisions](decisions.md) | Main technology choices |

See also the [command reference](../reference/cli.md) and the
[performance budgets](../budgets.md).
