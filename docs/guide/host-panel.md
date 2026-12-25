# Edit a session (the host panel)

The **Edit session** panel shows everything about one host: its values and where each came from, the saved password, and the key in use. Most values can be edited here.

## Open it

- Right-click the host in the sidebar and choose **Edit session…**.
- Or choose **Sessions → Manage hosts…**, select a host and press **Details…**.

## Sections

| Section | Contents |
|---|---|
| **Basic** | Alias, hostname, port, user, authentication mode, password, whether to remember it, identity file, tags |
| **Advanced** | Jump host, host key checking, file transfer protocol, startup macro, legacy algorithms |
| **Terminal** | The session's syntax highlighting and a link to **Settings › Terminal** |
| **Keys** | A link to **Keyboard shortcuts (all hosts)…**. Shortcuts are the same for every host. Following the link closes the panel. |
| **Note** | Free text for this host. It is shown as a tooltip and never sent to the server. |

Each value shows its source: a `file:line` of the SSH config (the same as `emt show` prints), `bookmarks.toml`, or `default`.

`Ctrl+Tab`, `Ctrl+Shift+Tab`, `Ctrl+PageUp` and `Ctrl+PageDown` move between sections without switching window tabs.

## Save or discard changes

Edits are pending until you choose a button:

| Button | Result |
|---|---|
| **OK** | Writes the changes and closes |
| **Apply** | Writes the changes and keeps the panel open |
| **Cancel** | Writes nothing |

**Show**, **Copy** and **Forget** act immediately. If you change the address of a host with a saved password, the password is saved under the new address and the old one stays in the store.

A host that exists only in `~/.ssh/config` cannot be edited: Emuterra never writes to that file. Import it first; the panel offers this.

## Host key checking: the bookmark's own choice

**Host key checking** (under **Advanced**) sets how this host's key is checked, without editing `~/.ssh/config`. It takes effect at the next connect.

| Choice | Effect |
|---|---|
| **From SSH config (*value*)** | Default. The config's `StrictHostKeyChecking` applies (`ask` when unset). |
| **Ask** | An unknown key asks you; a changed key is refused |
| **Accept new** | An unknown key is stored without asking; a changed key is refused |
| **Yes (strict)** | Only a key already in `known_hosts` is accepted |
| **No (insecure)** | Keys are not checked. The sidebar shows a red flag badge. |

The bookmark stores it as `strict_host_key_checking`. **From SSH config** removes it. From the shell:

```sh
emt bookmark edit web-1 --strict-host-key-checking accept-new
emt bookmark edit web-1 --strict-host-key-checking inherit
```

`emt bookmark ls --json` shows the value (`inherit` when unset).

## Manage the password

The password is masked everywhere. It appears on screen only while **Show** is active.

| Control | Effect |
|---|---|
| **Show** / **Hide** | Shows the password for `ui.password_reveal_s` seconds, or masks it at once |
| **Copy** | Copies it; the clipboard is cleared after `terminal.clipboard_clear_s` seconds |
| Password field | Replaces the saved password. Type it again under **Confirm password**; it is saved only when both match. |
| **Forget** | Removes the password from the store |

| Setting | Default | Range |
|---|---|---|
| `ui.password_reveal_s` | 30 | 1–300 |
| `terminal.clipboard_clear_s` | 60 | 1–600 |

## Other buttons

- **Rotate key…** replaces the server's key; see [rotating a key](rotating-a-key.md). **Install key…** is offered when the host has no key.
- **Save as preset…** saves these settings as a [preset](session-presets.md).

## Key fingerprint

- With a `.pub` file beside the key, the fingerprint comes from it and the private key is not opened.
- Without it, an unencrypted private key gives the fingerprint.
- For an encrypted key without `.pub`, the panel says *encrypted — fingerprint unknown until unlocked*.

## From the shell

```console
$ emt show web-1
web-1
  hostname             192.0.2.10    ← /home/you/.ssh/config:12
  user                 deploy        ← /home/you/.ssh/config:13
  port                 2222          ← /home/you/.ssh/config:14
  key                      /home/you/.ssh/id_ed25519  ssh-ed25519  SHA256:5RiOrjW93SNOGqEQd6unApVBH6IOX2C4gxkZSeNKlpA
  password saved           yes
```

Set a password interactively, with typing hidden:

```sh
emt secret set web-1
emt secret ls                                 # keys only, never values
emt secret rm v1/deploy@192.0.2.10:2222
```

`password` and `pw` are aliases of `secret`. For safety, `secret set` refuses:

- a password given on the command line;
- a pipe on standard input, unless you pass `--stdin`;
- an empty password;
- a terminal that cannot hide typing.

## See also

- [Manage hosts](managing-hosts.md)
- [Rotating a key](rotating-a-key.md)
- [Session presets](session-presets.md)
- [Troubleshooting](troubleshooting.md)
