# Troubleshooting

Messages Emuterra prints, what they mean and what to do.

The bottom status line shows short messages for `ui.note_ms` (default 1500 ms; `0` keeps one until another replaces it). Startup notices and fallback explanations stay in **Details**.

## A font is not what you asked for

Emuterra reports every fallback in **Details**.

| Message | Cause |
|---|---|
| `terminal.font_family "Ubuntu Mono" is not installed; using JetBrains Mono` | no such family in the scanned folders |
| `… could not be read (<error>); using JetBrains Mono` | the file could not be parsed |
| `terminal.font_family "Inter" is not monospaced; using JetBrains Mono` | the terminal grid needs a monospaced font |
| `ui.font_family "Iosevka" is not installed; using Inter` | the same, for the interface |
| ``palette `no-such-palette` is not defined; <names> are. Drawn with `classic-dark`.`` | unknown `terminal.palette` |

Fonts are read from the system's and your user's font folders. An empty family means the bundled default. A family without a bold face uses synthetic bold (`terminal.bold_offset_px`).

## A settings value was refused or clamped

```text
✗ unknown setting `ui.nosuchkey` — see: emt config list    → nothing written, exit 8  <!-- named-keys: absent -->
✗ <set>: `terminal.font_size` must be float, got abc            → nothing written, exit 8
✗ <set>: `ui.theme` = `chartreuse` is not allowed; expected …   → nothing written, exit 8
✗ `ui.sidebar_width` = 10 is out of range (allowed: 160 to 1200) — nothing was written   → exit 8
warning: <file>: `ui.sidebar_width` = 10 is out of range, using 160   → a value in the file, clamped at load
```

See [bad values](configuration.md#what-happens-to-a-bad-value).

| Message in the window | Meaning |
|---|---|
| `settings not saved: no settings file` | no settings path is available |
| `settings not saved: <key> — <error>` | the write failed, usually because another process holds the lock. `general.lock_wait_ms` (5000) bounds the wait; `general.lock_stale_ms` (30000) decides when a lock is considered abandoned |

## The SSH config has problems

```sh
emt validate
```

It lists every problem in the config and its included files (`--json` for data). Exit `8` means problems, `0` none. In the window, **Tools → SSH config diagnostics…** lists them with the host, and the host's row has a warning badge. `Enter` opens the file; **Copy location** copies `file:line`. For the kinds, see [sshconf diagnostics](../architecture/ssh-config.md#diagnostics).

## Connecting to a host

| You see | What to do |
|---|---|
| `connecting to db-1 …` and nothing more | still trying. `ssh.connect_timeout_ms` limits the network part (not the time you spend in dialogs) |
| `db-1: <reason>` | read the reason after the colon (missing identity file, connection refused, changed host key, wrong password); check host, port and user with `emt show db-1` |
| *Could not connect to …* or *The session to db-1 stopped.* | press `R` or `Enter` to retry. A silent drop is detected after `ssh.keepalive_interval_secs` × `ssh.keepalive_retries` |
| `db-1: no thread could be started (<error>)` | the operating system refused a thread |
| `db-1: internal error while connecting (<words>)` | a bug; report the words |
| `` `name` is not a bookmark, not a host of the SSH config, and not an address `` | use a bookmark, an alias (`emt hosts` lists them) or `user@host[:port]` |

## The password is wrong, or the window does not ask

| You see | Meaning |
|---|---|
| `wrong password` | the server refused it; you are asked again, with the attempts left (`NumberOfPasswordPrompts`, default 3) |
| no dialog, and it connects | the password was in the system keychain |
| `wrong password` before you typed anything | the stored password is wrong; type the new one |
| no **Remember the password** | `ssh.password_policy = never` or `ssh.save_passwords = false` |
| *This host's key was confirmed in this session, so the password is kept for this session only and is not stored.* | the next connection can store it. With `StrictHostKeyChecking` set to `no` or `accept-new`, every first connection to a new host does this |
| password used but not remembered | you did not tick **Remember the password** or the policy is `never` (nothing is said); or the host key was new or the store refused the write (the status strip says so, and the CLI prints it on stderr) |
| a multi-question login asks every time | Emuterra never types a saved answer. Tick **Remember the password**, then press **Use the saved password**. One-time code prompts (`Code:`, `Verification code:`, `OTP:`, `Security code:`, `Token:`, `PIN:`, `Passcode:`) are never stored |

### A remembered password changed on the server

The window asks once with `wrong password` and keeps the old entry until a new one succeeds. Type the new password with **Remember the password** ticked.

### "It never asks me"

The store is asked first. Forget the stored password:

```sh
emt secret rm web        # alias, or v1/<user>@<host>:<port>
```

`emt secret ls` lists the keys. You can also remove the entry `v1/<user>@<host>:<port>` under `emuterra.ssh` in your system's credential manager. Or set `ssh.save_passwords = false` to be asked every time.

### A password is never remembered

Either you unticked the box (`ssh.password_policy = always` ticks it by default), or you just confirmed the host key in this connection.

## Keyboard-interactive questions

A server that asks its own questions (for example a one-time code) opens **The server asks a question**, with one field per prompt. Fields the server marks secret are masked. **Use the saved password** appears when one exists and `ssh.kbdint.reuse_saved_password` is true. Closing the panel ends the connection (`The keyboard-interactive question was not answered`).

| Message | Setting (default) |
|---|---|
| `the server asked for more than 10 keyboard-interactive exchanges` | `ssh.kbdint.max_exchanges` (10) |
| `the server asked for 9 prompts in one exchange, and the limit is 8` | `ssh.kbdint.max_prompts` (8) |
| `the server sent a prompt of 2000 characters, and the limit is 1024` | `ssh.kbdint.max_prompt_len` (1024) |
| `the keyboard-interactive exchange took longer than 120 s` | `ssh.kbdint.total_timeout_s` (120) |

A server that exceeds these limits deserves suspicion. Methods are tried in the order publickey, keyboard-interactive, password, unless `PreferredAuthentications` says otherwise. `KbdInteractiveDevices` is ignored. GSSAPI and host-based authentication are not supported; `emt validate`, `show` and diagnostics say so.

## The host key has changed

| You see | Meaning |
|---|---|
| **Trust the changed host key?**, with *Saved fingerprint* and *New fingerprint* | the server presented a different key from `known_hosts`. **Details** gives the file, line and other forms |
| `db-1: connection failed (host key changed, refused)` | you cancelled |
| `… has changed (recorded in /home/you/.ssh/known_hosts:12)` | refused without a dialog |
| `the host key for <host>:<port> is not known` | unknown host, refused |
| only **Accept this time only** and **Reject** | nothing can be written: `ssh.store_known_hosts = false`, or `UserKnownHostsFile /dev/null` |

A key changes when a server is reinstalled or you reach a different machine, and also when someone intercepts the connection. Check the new fingerprint through another channel first, on the server itself:

```sh
ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub
```

| Button | Effect |
|---|---|
| **Replace the key** | rewrites the recorded line and connects |
| **Connect anyway** | connects and adds the new key beside the old line (only offered with `StrictHostKeyChecking no`) |
| **Reject** (default) | does not connect |

When in doubt, reject.

### Accept changed keys automatically

`ssh.host_key_changed` (**Settings → SSH → Security**) is `ask` by default. `accept-and-log` affects only the hosts listed in `ssh.accept_and_log_hosts`. It connects to them without any warning, leaves `known_hosts` unchanged, sends no password or keyboard-interactive answer (only public-key sign-in works), and logs each change to `<config>/logs/host-key-audit.jsonl`:

```text
{"time":"…","host":"web-1","port":22,"recorded_fingerprint_sha256":"SHA256:…","offered_fingerprint_sha256":"SHA256:…","decision":"accept-and-log"}
```

This turns off protection against interception for the listed hosts. Use it only when you know why keys change and you control the network. If the log cannot be written, you are asked instead.

### Edit the store by hand

```sh
emt known-hosts ls
emt known-hosts rm 192.0.2.10
emt known-hosts add web --accept-fingerprint SHA256:…
```

`rm` takes a host or alias and keeps the rest of the file. Global files are written only with `--file`. `add` fetches the key and writes it only if it matches the fingerprint you give; no credentials are sent. `ssh-keygen -R 192.0.2.10` also works.

## Edited files that did not reach the server

Emuterra keeps your copy of an edited file when the change is not on the server.

| Message | What to do |
|---|---|
| `The save did not reach the server: <reason> Your copy is kept at <path>` | fix the reason, then save again in the editor or copy the file to the server yourself |
| `The change is not on the server. Your copy is kept at <path>` | open the copy at that path and upload it |
| `The last change of <file> is not on the server. Your copy is kept at <path>` | the same, after the tab or window closed |
| `Copies of edited files are still here (N): <path> Nothing was deleted.` | shown at start, for example after the program was killed. Check the copies, then delete the ones you do not need |

See [files and transfers](file-transfer.md).

## Pasting and the clipboard

| Message | Meaning |
|---|---|
| `paste: no clipboard here: <why>` | the clipboard could not be opened |
| `paste: <error>` | reading failed; on X11 see `terminal.clipboard_timeout_ms` |
| `pasted 42 bytes` | success |
| `paste: the clipboard holds no text` | empty clipboard |
| `paste: cancelled` | you dismissed the dialog; nothing was sent |
| `pasted 42 bytes — the analyser found 1 and was not asked about` | `terminal.paste_confirm_risky = false` |
| `paste: no session to paste into` | the Home tab or a page tab is shown |
| `paste: the session refused it: <error>` | the session rejected the data |
| `copy: nothing is selected` / `copy: no session to copy from` | select text first, or open a session |

A risky paste opens a dialog that shows the matched text; **Cancel** is the default. The check is a warning, not a security boundary. `emt paste-check` runs it from the shell.

## A program on the server wants your clipboard

Programs can request clipboard access (OSC 52). Setting the clipboard asks first; reading it is refused.

| Message | Meaning |
|---|---|
| `The server asked to set the clipboard (42 bytes) — confirm or cancel.` | **Cancel** is the default; **Accept** sets it |
| `The clipboard was set from the server (42 bytes)` / `The server's clipboard request was cancelled` | the result |
| `The server's clipboard request was refused: 200000 bytes is over the limit of 102400.` | over `terminal.osc52_max_bytes`, measured on the base64 text |
| `The server asked for the clipboard's text and was refused.` | reads are refused by default |
| `The server was given the clipboard's text.` | allowed by `terminal.osc52_allow_read`, only while the window has focus |
| `The server asked for a clipboard selection this terminal does not have.` | unsupported selection |
| `The server's clipboard request was not base64 and was ignored.` | bad payload |

```sh
emt config set terminal.osc52_max_bytes 1048576
emt config set terminal.osc52_require_confirm false
emt config set terminal.osc52_allow_read true
```

## Terminal modes and long sequences

A program that asks about an unsupported mode (for example `2028`, `1145`, `1146`) is answered `0`; it is expected to fall back. Synchronised output (`2026`) is supported: the screen holds until the program ends it, or for `terminal.sync_output_timeout_ms` (150 ms).

Escape sequences (OSC, DCS) longer than `terminal.max_sequence_len` bytes (default 4096) are dropped. If a program cannot set the title or colours, raise it:

```sh
emt config set terminal.max_sequence_len 16384
```

## The window

| Message | Meaning |
|---|---|
| `<name>: no action is defined for this button` | a bug; report it |
| `the Home tab cannot be closed` | it is pinned |
| `an image arrived before the window existed and was dropped` | an inline image arrived during startup |
| `a font size of <n> pt was asked for, which is not a size` | a bug; report it |

A narrow window collapses the sidebar; `Ctrl+Shift+S` brings it back.

### A virtual machine draws slowly

Emuterra prefers a real GPU over a software adapter, which on many VMs means OpenGL. Set `EMUTERRA_GPU_DIAG=1` to print the adapters and the one used. Force a backend with `WGPU_BACKEND=gl` or `vulkan`, or pick an adapter with `WGPU_ADAPTER_NAME=<part of name>`.

### The window is drawn by the CPU

| Message | Cause |
|---|---|
| `software rendering — no GPU adapter: the renderer was set to "cpu" ("ui.renderer")` | you set `ui.renderer = "cpu"`; set `auto` |
| `there is no GPU adapter on this machine` | no usable GPU |
| `the GPU surface could not be configured, so the window is drawn by the CPU. (<reason>)` | the GPU cannot present to this window; details also in diagnostics |

The CPU renderer draws the whole window but not inline images, which show a placeholder.

### The size is wrong or the text is soft

Set `ui.ui_scale` (for example `1.25`), or `ui.dpi_aware = false` to ignore the display's scale factor.

### Linux: the window looks blank in screenshots

Screen capture cannot see a GPU surface without a compositor. Check what the window drew:

```sh
emuterra-gui --verify 240
```

It draws 240 frames, prints how many pixels are not background and exits `0` if there are any.

## A tab closed with "session ended"

`Session ended: it panicked: …` means reading that session failed; other tabs continue. Report the words. A program that ends normally leaves its tab open. If the message names a program, check [the shell your local tabs run](configuration.md#the-shell-your-local-tabs-run).

## Search finds nothing

`ui.search_max_rows = 0` (default) searches the whole scrollback. With a limit set, the message says *not in the last N rows*. `Enter` steps through matches, newest first.

## A crash report appears

A crash writes `<data>/crashes/<time>.txt` with version, operating system, error and backtrace; your home path, the host names in your SSH config, IP addresses and values that look like credentials are replaced. With `telemetry.crash_reports = ask` the next start shows the oldest report not shown yet, once, with **Copy**, **Open folder**, **Save as draft…** and **Dismiss**. With `off` (default) nothing is shown. Nothing is sent. `emt crash ls|show|draft` lists, prints and drafts reports.

## Still stuck

```sh
emt validate         # SSH config diagnostics
emt show <alias>     # resolved settings and where each comes from
emt --json version
```

See [Support](../../SUPPORT.md).
