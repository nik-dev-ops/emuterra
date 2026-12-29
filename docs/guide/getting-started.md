# Getting started

In this tutorial you start Emuterra, open a local shell, add a host, connect to it and browse its files.

You need Emuterra installed ([Installing](installing.md)) and, for the remote steps, an SSH server you can sign in to.

There are two programs: `emuterra-gui` is the window and `emt` is the command line.

## Build from source

Skip this if you installed a release. You need the stable Rust toolchain.

On Linux, nothing else is required:

```bash
cargo build --release
```

On Windows, install the Visual Studio C++ build tools. Set `AWS_LC_SYS_PREBUILT_NASM` unless NASM is installed:

```powershell
winget install Rustlang.Rustup
winget install Microsoft.VisualStudio.2022.BuildTools `
  --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools"
$env:AWS_LC_SYS_PREBUILT_NASM = "1"
cargo build --release
```

The programs are written to `target/release`.

## Start the window

Run `emuterra-gui`.

| Argument | Effect |
|---|---|
| a host name | Open that host in a tab |
| `--ssh-config <PATH>` | Read this file instead of `~/.ssh/config` |
| `--profile <NAME>` | Use the settings table `[profiles.NAME]`; same as `EMUTERRA_PROFILE` |
| `--help`, `-h` | Print usage |

Only one window runs by default. A second `emuterra-gui web-1` opens `web-1` in the running window and exits. Change this with `general.single_instance`: `reuse` (default), `spawn` (new window) or `error` (exit with code 9).

The window has, from top to bottom:

| Area | Contents |
|---|---|
| Menu bar | **Terminal**, **Sessions**, **View**, **Tools**, **Settings**, **Macros**, **Help** |
| Toolbar | **Session**, **Sessions**, **View**, **Split**, **MultiExec**, **Tunnels**, **Close all**, **Settings**, **Help** |
| Sidebar | Side tabs for **Sessions**, **Tools**, **Macros** and **SFTP**, with a search box |
| Tabs and terminal | The **Home** tab and one tab per session; middle-click closes a tab |
| Status bar | Connection state, host and user, messages and the clock |

On a new installation the **Home** tab offers a three-step guide: add hosts, connect, find remote files. Skip any step or choose **Do not show again**. **Help → Getting started** brings it back.

## Your first local shell

Choose **Start local terminal** on the **Home** tab, or **Session** on the toolbar. A shell opens in a new tab. Set `terminal.default_shell` to choose which one.

## Your first host

Emuterra reads `~/.ssh/config`, but the sidebar lists only the hosts you choose.

1. Choose **Sessions → Import from SSH config…** and select hosts. Or run:

   ```bash
   emt import web-1
   emt import web-1 db-1 --group PROD
   ```

2. Double-click the host in the sidebar to connect.

An imported host is a bookmark that points at the config entry, so later edits to the config still apply. `emt hosts` lists every host in the config, and the search box finds any of them. To list them all in the sidebar, set `ui.sidebar_source = "bookmarks+config"` and restart.

Comments at the start of a line in all capitals, such as `# PROD`, become groups. `Include` and `Host *` behave as in OpenSSH.

To add a host that is not in the config, choose **Sessions → New session…**.

- **Legacy algorithms** enables weak algorithms (SHA-1, `3des-cbc`, `ssh-rsa`) for old servers. It is off unless you ask (`ssh.legacy_algorithms`, `ssh.allow_legacy_algorithms_per_host`).
- **Save as bookmark** keeps the session. An existing name is never overwritten.

### A host that is in no file

Type an address in the sidebar search box and press `Enter`:

```text
deploy@192.0.2.10:2222
```

The box accepts a bookmark name, a config alias, `user@host`, `user@host:port` or `host:port`, or an `ssh` command such as `ssh deploy@192.0.2.10 -p 2222`. `user@web-1` opens the saved host `web-1` as that user. Include the user when the server expects a particular one. Anything else is refused and nothing is dialled.

The arrow and page keys move through the matches, and `Enter` opens the chosen one. For a host that is not saved, Emuterra [offers to save it](new-session.md#save-a-connection-you-typed).

### The first time you connect: the window asks about the host key

Emuterra shows the key type and fingerprint and waits.

1. Compare the fingerprint with the server's own. On the server, run `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`, or ask its administrator.
2. Choose an answer:

| Button | Effect |
|---|---|
| **Accept and save** | Save the key to `known_hosts` and connect |
| **Accept this time only** | Connect without saving |
| **Reject** | Do not connect; the default, also `Esc` |

**Accept and save** is missing when the key cannot be saved: `ssh.store_known_hosts = false`, or `UserKnownHostsFile` is `/dev/null` or not writable.

If a saved key no longer matches, the **Trust the changed host key?** dialog shows the saved and new fingerprints. **Reject** is the default. Verify the new key with the administrator before you choose **Replace the key**. See [The host key has changed](troubleshooting.md#the-host-key-has-changed).

### A host that asks for a password

Type the password and choose **Connect**. The number of attempts follows `NumberOfPasswordPrompts` (3).

**Remember the password** stores it in the system keychain, or in the encrypted vault if there is no keychain. The vault asks for a master password only when it has to read or save a password; cancel to connect without saving.

| `ssh.password_policy` | **Remember the password** |
|---|---|
| `always` (default) | Checked |
| `ask` | Unchecked |
| `never` | Hidden; nothing is stored |

- A stored password is used without asking.
- If you do not save it, it is kept in memory until you close the program.
- A password you type when asked is not stored on the connection where you first confirm the host key. The next connection can save it. A password typed in the [New session form](new-session.md#password) is saved at once if you accept and save the key. With `StrictHostKeyChecking no`, the first connection always behaves this way.
- If saving fails, the status bar and the command line say why.

Servers that use keyboard-interactive sign-in can ask several questions. A saved password is entered only when you press **Use the saved password**. One-time codes are never saved.

## Browse the files

Click the `SFTP` icon at the left edge. Double-click a folder to open it, or right-click a file and choose **Download…**. See [Files and transfers](file-transfer.md).

## Come back later

Emuterra restores tabs and splits after a restart or crash. Local shells start again. Hosts wait until you press `Enter` or click the pane.

| Setting | Effect |
|---|---|
| `general.restore_connect = "connect"` | Reconnect hosts automatically |
| `general.restore_layout_on_start = false` | Start without restoring |
| `general.start_tab` | `browser` (Home, default), `last` (last tab) or `empty` (restore nothing) |

The layout file holds no passwords. An unreadable one is renamed `layout.toml.bad-<timestamp>`, not deleted. See [the layout file](configuration.md#the-layout-file).

## A host behind a bastion

Use `ProxyJump` in `~/.ssh/config`:

```text
Host bastion
    HostName 192.0.2.10
    User deploy

Host k8s-1
    HostName 192.0.2.20
    User deploy
    ProxyJump bastion
```

Connect to `k8s-1` as usual. The status bar shows `bastion → k8s-1`. Each hop has its own host key and authentication. List several hops in order, separated by commas.

A loop, or a chain deeper than `ssh.jump_max_depth` (5), is refused before connecting. `ProxyJump none` cancels an inherited jump. To check a chain without connecting:

```bash
emt connect --dry-run k8s-1
```

## Next

- [Using the terminal](using-the-terminal.md)
- [Configuration](configuration.md)
- [Command line](cli.md)
- [Troubleshooting](troubleshooting.md)
