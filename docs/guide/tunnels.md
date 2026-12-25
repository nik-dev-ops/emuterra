# Tunnels

A tunnel is a port forward carried over an SSH connection. You manage tunnels in the **Tools** side tab, in `tunnels.toml` or with `emt tunnel`.

## Kinds

| Kind | OpenSSH flag | Behaviour |
|---|---|---|
| `local` | `-L` | listens on this machine; traffic goes through the server to the target |
| `remote` | `-R` | the server listens; traffic comes back to this side |
| `dynamic` | `-D` | a SOCKS5 proxy on this machine; the client names the target |

## The panel in the Tools tab

Open the panel with the **Tools** side tab, `Ctrl+Shift+U` (`ui.tunnels_key`) or **Tools → Tunnels…**.

Each row shows the kind (`L`, `R`, `D`), name, bind address and port, target and state: *pending*, *starting*, *running*, *backoff*, *stopped* or *failed* (with the reason). The row's button says **Start** or **Stop**, and a traffic sparkline shows the tunnel's activity.

The panel lists every tunnel in `tunnels.toml` (stopped until you start it), plus those raised by a session or bookmark.

| Action | How |
|---|---|
| Add | **Add a tunnel…** under the list, or `emt tunnel add` |
| Start or stop | the row button, the row menu, or `Enter` on a focused row |
| Edit | row menu **Edit tunnel…**; a running tunnel restarts after you confirm **Restart this tunnel?** |
| Delete | row menu **Delete tunnel…**; a running tunnel stops first; **Undo** or `Ctrl+Z` for about 8 seconds |
| Duplicate | row menu **Duplicate** |
| Reorder | drag a row, or `Alt+Up`/`Alt+Down` (also `Ctrl+Up`/`Ctrl+Down`); the order is saved in `tunnels.toml` |
| Reach it by keyboard | `Ctrl+F6` to the side strip, arrows, `Tab` into the panel |

**Edit** and **Delete** apply to entries in `tunnels.toml`. A tunnel that belongs to a bookmark is changed with the bookmark.

The add form asks for kind, name, host, bind address, port and target (a SOCKS5 proxy has no target). It writes the same file as `emt tunnel add`.

### Safety questions

- A bind outside the loopback asks **Expose NAME to the network?** before starting; **Cancel** is the default. `tunnels.expose_bind_warning = false` hides the explanation, not the question.
- A port already in use shows **That port is taken** and offers **Use port N** (a free one that was found), **Pick a free port** or **Cancel**. Nothing is written until you answer.

## The forwards of a configuration

Forwards in `~/.ssh/config` run with the session:

```
Host web-1
    LocalForward 8080 db.internal:5432
    RemoteForward 9000 127.0.0.1:9000
    DynamicForward 1080
```

They appear in the Tools tab and stop when the session or pane closes. `emt ssh` behaves the same, and its `-L`, `-R` and `-D` add to the configured forwards. A forward whose bind is outside the loopback is not started; the status strip says so and you can start it from the Tools tab. A forward that cannot run is reported, and the session still opens.

## Tunnels of a bookmark

A bookmark can carry its own `[[bookmark.tunnels]]`. Those with `autostart = true` start with the bookmark's session and stop with it. With `tunnels.auto_start_on_session` off, they are listed but not started. A tunnel that cannot run is reported on the status strip.

## The tunnels file

`tunnels.toml` sits beside `bookmarks.toml`: `%APPDATA%\emuterra\` on Windows, `~/.config/emuterra/` on Linux. With `--bookmarks <path>`, it is read from that folder.

```toml
schema = 1

[[tunnel]]
name = "postgres"
host = "db-1"
kind = "local"
bind = "127.0.0.1"
local_port = 15432
remote_host = "localhost"
remote_port = 5432
autostart = false
label = "postgres"
gateway_ports = false
socks_user = ""
```

| Field | Meaning |
|---|---|
| `name` | your name for the tunnel |
| `host` | the alias of the session the tunnel uses |
| `kind` | `local`, `remote` or `dynamic` |
| `bind`, `local_port` | where the listener binds |
| `remote_host`, `remote_port` | where the far end connects |
| `autostart` | start when the session opens |
| `label` | free text |
| `gateway_ports` | let the server listen outside its loopback |
| `socks_user` | user name SOCKS5 clients give when `tunnels.socks_auth` is `password` (default `none`) |

`gateway_ports` and `socks_user` are optional. Unknown keys are preserved. Writes are atomic with mode `0600` on Linux.

### Rules and errors

- Port `0` is refused for `local` and `dynamic`; for `remote` the server picks a port and reports it.
- An empty `remote_host` is refused. An unknown `kind` is refused and the field is named.
- A missing file means no tunnels. A file that does not parse, or has no `schema` line, is renamed with a `.bad-<timestamp>` suffix, never deleted. A file with another schema number is refused and left in place.

## Command line

`emt tunnel ls|add|rm|start|status` manages the file and runs a tunnel in the foreground (`Ctrl+C` stops it). `add` and `start` need `--expose` for a bind outside the loopback. `emt tunnel stop NAME --window` stops a tunnel of the running window; without `--window` it is refused.

## See also

- [Command line: tunnels](cli/tunnels.md#forward-a-port--emt-tunnel)
- [Settings reference](settings-reference.md)
- [Configuration](configuration.md)
