# Security model

This page states what Emuterra guarantees and where those guarantees stop. It is for contributors who change code that handles credentials, host trust, IPC or automation. To report a vulnerability, see [SECURITY.md](../../SECURITY.md).

## Secrets never leave the process by accident

Stored and typed passwords and passphrases travel as `Secret`, from `emuterra-secrets`.

- `Debug` and `Display` print `«redacted»`, whatever the value.
- It does not implement `Serialize`, so it cannot be written to JSON or TOML.
- `expose()` is the only way to read the value.

Keep these properties. A test suite pushes a marker through every output path, including panics and `tracing`, and fails if the marker appears.

Secret values are stored in the operating system credential store or in the vault. Settings and bookmarks hold references and paths, never values. Secret prompts read the terminal with echo off and refuse to read if echo cannot be disabled. The exception is `emt askpass`, which then reads in the clear.

A password is offered to the store only when you choose to remember it and `ssh.password_policy` allows it. A password is never stored for a host whose key was accepted during the same session. A refused password is not resent.

## File permissions

| Files | Protection |
|---|---|
| Vault, key index, settings, bookmarks and their backups | Owner-only |
| Transfer journal, private edit directory, audit log | Owner-only directory and files |
| Generated private keys and exports | Owner-only |

On Unix, files are created with mode `0600` (directories `0700`) instead of being changed afterwards. On Windows, each file gets a protected access list for the current user and the system, so inherited entries do not apply.

Writes go to a temporary file that is synced and renamed over the target. A failed write leaves the old file untouched. Directory syncing is a no-op on Windows, so a power failure there can lose the rename.

Key generation never overwrites an existing private or public key file. The check is not locked against a concurrent run.

## Vault

The vault is the credential store used where no operating system keyring exists, in a portable copy, or when `secrets.backend = "vault"` selects it.

| Property | Value |
|---|---|
| Key derivation | argon2id, 64 MiB, parameters read from the file header |
| Encryption | XChaCha20-Poly1305, fresh nonce on every write |
| Integrity | One tag for the manifest, one per entry |
| Entry identifiers | Encrypted, and bound to each entry's authentication data |
| Writing | Atomic, under a file lock; a change made on an older copy is applied to the newer file |

A damaged entry fails on its own and names itself. Swapping two valid entries fails. A file with another format version is refused, never read as empty. There is no vault backup.

Another process may write the vault while this one holds it open. The next use reads the newer file with the key already held. If that key no longer opens it, the vault locks and asks for the master password again.

`secrets.vault.remember` (off by default) seals the master password beside the vault using DPAPI on Windows or the Secret Service on Linux. Any process running as the same user can unseal it. With this option on, the idle lock does not protect an unattended session.

## Host keys and server trust

Unknown and changed host keys follow `StrictHostKeyChecking` from the SSH config, from the command line, or from the bookmark.

### A bookmark can change its host's key checking

A bookmark may set `strict_host_key_checking` (`yes`, `no`, `accept-new`, `ask`). It overrides `~/.ssh/config` for connections through that bookmark and never edits the config. A host with checking off is flagged in the sidebar and in `emt hosts --json`. Treat `bookmarks.toml` as being as sensitive as the SSH config.

### Legacy algorithms

Each host of a jump chain is decided by itself. A jump host is never offered the legacy algorithms because the target asks for them.

### Directives that are not honoured

`ProxyCommand`, `LocalCommand` and `PermitLocalCommand` are parsed but not implemented. A connection to a host that sets one is refused before dialing, so a session is never opened around a line you wrote.

### What a server may not do

- It cannot open forwarded channels you did not request. A `forwarded-tcpip` channel is accepted only for the exact address and port of a registered remote forward.
- It cannot prompt forever. Keyboard-interactive login is bounded by `ssh.kbdint.*` limits on exchanges, prompts, length and total time.
- It cannot collect a saved password by asking for it. A password-shaped prompt is filled only when you press the button for the saved password.
- It cannot use your agent unless both the SSH config and `ssh.forward_agent` allow it. Forwarding lets the remote side sign with your keys while you are connected.

Links and working directories sent by the remote are treated as input. Only `http`, `https` and `ftp` links open; `file` links open only when `terminal.url_allow_file` is on. A link whose text names another host than its target is not opened.

## SOCKS proxy

A dynamic (`-D`) forward listens on the loopback by default. Outside the loopback it requires a password and confirmation; a proxy without authentication on a non-loopback address is refused outright. Host names are passed to the remote side and are not resolved locally.

## Askpass: a password another program asked for

`emt askpass` answers a password prompt for another program, such as OpenSSH.

- The answer goes to standard output only. A terminal on standard output is refused.
- A stored password is never used without a person choosing it.
- The running window is asked first, then the controlling terminal, with echo off where the terminal allows it.

The answer crosses the local IPC socket in clear text; see [IPC](ipc-and-automation.md).

## Local IPC

The window accepts commands over a Unix socket or a Windows named pipe that only the current user can open. Each connection's peer identity is checked, and requests are size-limited. There is no network listener on this channel. The traffic is not encrypted. See [IPC and automation](ipc-and-automation.md).

A portable copy (`portable.flag` beside the executable) keeps its files under its own `data` directory and never touches the OS credential store. It still reads `~/.ssh/known_hosts`, and may append to it when you trust a new host key.

## Assistant and MCP gate

Terminal output is untrusted input. It is wrapped in labelled data blocks before it reaches a model, and forged block markers inside it are neutralised. The built-in assistant redacts credentials it recognises before sending, unless `ai.redact` is off. Output returned to an MCP client is redacted by the same rules.

Every tool call passes one permission function:

1. A tool in `ai.mcp.deny` is refused.
2. A host outside a non-empty `ai.mcp.allow_hosts` is refused. An unresolvable host is refused too.
3. `ai.permission`, or `ai.mcp.host_permission` for a matching host, decides whether to ask. The default, `ask`, asks for everything but names and states.
4. A new connection always asks, at every level: `open_session` or `run_command` on a host with no connected session in the window, and a command that connects onwards (`ssh`, `scp`, `rsync`...). Another session on an open host does not ask.
5. An answer remembered for the host and the rule (`ai.mcp.grants`, or until the agent disconnects) replaces the question of step 3, never that of step 4. Two answers remembered at the same moment are both kept.
6. A question that nobody can answer is a refusal.

Command execution asks for confirmation under `ask`, `auto-safe` and `auto`. Three higher levels let command rules (`ai.mcp.rules.*`) decide:

| Level | Runs without asking | Asks | Refuses |
|---|---|---|---|
| `auto-nondestructive` | Commands classified as safe | Destructive or unreadable commands | Denied commands |
| `auto-all` | Every command not denied | Nothing | Denied commands |
| `auto-all-destructive` | Every command, denied ones included | Nothing | Nothing |

The rules classify text; they are not a sandbox. An alias, or a program that connects by itself, is not seen.

The confirmation shows the exact text, and its default is to refuse. The audit log records each decision, not the terminal content.

The MCP listener speaks plain HTTP. Every bind, the loopback included, requires a bearer token, and requests from a browser are refused. A non-loopback address also needs `ai.mcp.allow_remote` and `ai.mcp.allow_remote_cleartext`. Prefer an SSH tunnel to the loopback.

## Editing authorized keys

The server keys feature changes only the lines you pick, refuses if the file changed since you saw it, keeps a backup, replaces the file atomically and verifies the result. Removing the last key, or the key that authenticated the connection, needs extra proof or confirmation. It never uses `sudo`.

Key install and rotation also write `authorized_keys` through a temporary file. It replaces the old file only when it arrived complete, so a lost connection leaves the old one unchanged.

## Edit copies

A copy of a remote file is deleted when the edit ends. It is kept, and its path shown, when it holds a change that did not reach the server.

## Exports and crash reports

Exports omit passwords unless you ask. Plain-text formats with passwords need a second confirmation; the native format is always encrypted with a passphrase. mRemoteNG's default master password is obfuscation, not protection.

Emuterra sends no telemetry and no crash reports. A crash writes a local report with the home directory, host names and addresses redacted.

## Known limits

- The screen, screenshots and clipboard history are not protected when you reveal or copy a password.
- The paste check inspects text for a few risky shapes. It is not a security boundary.
- The macro recorder pauses only on prompts that contain a word it knows, in English, Serbian, German, Spanish or French.
- Settings, bookmark and vault locks are tested within one process, not across processes.
- The IPC single-instance lock relies on a process ID and the socket; process IDs can be reused.
- There is no log of credential access.
- Exports to other programs' formats are not tested against those programs, which may not accept them.
