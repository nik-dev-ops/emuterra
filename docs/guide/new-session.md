# Start a new session

Use the Connect dialog for a host that is not in the tree, or when you need a different port, user, key or jump host.

## Connect

1. Choose **Sessions → New session…**, or right-click the sidebar's empty space or a folder ([tree menu](managing-hosts.md#the-trees-right-click-menu)).
2. Fill in the fields.
3. Press **Connect** (`Enter`).

| Field | Meaning |
|---|---|
| **Host** | Alias or host name; titles the tab |
| **Port** | Empty: the config's value, otherwise 22 |
| **User** | Empty: the config's user |
| **Password** | Empty: you are asked when the server wants one |
| **Save password** | **Always save**, **Ask each time** or **Never save**; see [Password](#password) |
| **Identity file** | Private key path, such as `~/.ssh/id_ed25519`. If you pick a `.pub` file, the private key beside it is used; without one it is refused. |
| **Jump host (ProxyJump)** | Such as `deploy@jump.example:2222,backup.example` |
| **Save as bookmark** | Also writes the session to `bookmarks.toml` |
| **Bookmark name** | Empty: the host name |
| **Folder** | Sidebar folder; empty: top level |

Keys: `Up`/`Down` move between fields, `Space` toggles the check box, `Enter` connects, `Esc` cancels. An invalid value keeps the dialog open and the status strip says why.

Values you enter override the SSH config; empty fields leave it in control. Host key checking follows the config and `known_hosts`. To change it for a saved host, see [Edit a session](host-panel.md). The Quick-connect field at the top of the sidebar is the short form.

## Password

A password you type in the form is used once, for this host only. A jump host is asked for its own. If the server refuses it, you are asked again. It is never written to `bookmarks.toml`; a saved one goes to the system keychain, or to the encrypted vault.

| Save password | Mode | A password from the form | When you are asked |
|---|---|---|---|
| **Always save** | `always` | Saved after the sign-in | "Remember" starts on |
| **Ask each time** | `ask` | Used, not saved | "Remember" starts off |
| **Never save** | `never` | Used, not saved | Nothing is stored |

On the first connection to a host, a password from the form is saved only if you choose **Accept and save** for its key. To change the password of a saved host, see [Edit a session](host-panel.md).

The mode applies to this session. `ssh.save_passwords = false` or `ssh.password_policy = never` always wins: a session cannot store more than the settings allow, only less.

## Share one connection across sessions

By default each session opens its own SSH connection. Set `ssh.control_master = true`, or `ControlMaster yes` / `auto` for a host in `ssh_config`, to let terminals, SFTP and tunnels reuse one authenticated connection.

- Sharing requires the same host, user, port, identity and jump chain.
- It is per window; separate processes authenticate separately.
- The connection closes with its last channel, unless `ControlPersist` sets an idle time in seconds.
- Tabs that share say so in their tooltip.
- No OpenSSH control socket is created, so `ControlPath` is not supported.

## Save as a bookmark

The bookmark stores every value in the dialog, including key and jump chain. A taken name is refused and the existing bookmark is left unchanged.

From the shell:

```sh
emt bookmark add web-1 --hostname 192.0.2.10 --port 2222 --user deploy
emt bookmark ls
emt bookmark edit web-1 --user deploy
emt bookmark rm web-1
```

## Save a connection you typed

When you connect from the sidebar search box to a target that is not saved (`deploy@web-1`, or `ssh deploy@web-1 -p 2222` as in a shell), or type an interactive `ssh` command in a local shell, Emuterra offers to save it. From the box the offer appears once the session opens; in a local shell, after the remote prompt. Choose:

- **Save**: opens an editable form with host, user, port, identity file and `-J`/`ProxyJump` filled in. **Save** there stores the host and connects nothing; a tab opened from the search box takes the saved name;
- **Not now**: dismisses it;
- **Never for this host**: stops future offers.

The offer is made once per host per window, and not for a host already bookmarked with the same user and port. Turn it off with `ssh.offer_save_typed`. The typed command itself is not saved.

The window can keep the password you type at `ssh`'s prompt, and the offer says so. It goes only into the encrypted vault, and only if you choose **Save** and save the host. Closing the form discards it. It is dropped if you change host, user or port, and nothing is captured when `ssh.save_passwords` is off.

A host with no key of its own tries the default keys (`~/.ssh/id_rsa`, `id_ecdsa`, `id_ecdsa_sk`, `id_ed25519`, `id_ed25519_sk`). After the first connect, the working key is written to the bookmark; an existing one is never overwritten.

To find your command, the window uses the shell integration (`OSC 133`), the local shell's foreground process, or (on Windows) the echoed command line in the scrollback, up to 400 rows. Keep the command on one line: a wrapped line is not recognized.

## See also

- [Manage hosts](managing-hosts.md)
- [Edit a session](host-panel.md)
- [Session presets](session-presets.md)
