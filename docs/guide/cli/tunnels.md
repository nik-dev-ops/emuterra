# Tunnels

Create, store and run port forwards from the command line.

## Forward a port — `emt tunnel`

A tunnel is a listener on one computer that forwards connections over SSH.

```bash
emt tunnel add --name pg -L 127.0.0.1:15432:localhost:5432 web-1
emt tunnel start pg
```

The argument after the specification is the host the tunnel connects through.

| Kind | Specification | Effect |
|---|---|---|
| `-L` | `[bind:]port:host:hostport` | Listens here; the server connects to `host:hostport` |
| `-R` | `[bind:]port:host:hostport` | The server listens; connections reach `host:hostport` from here |
| `-D` | `[bind:]port` | SOCKS5 proxy on this computer |

`tunnel add` needs exactly one of `-L`, `-R` or `-D`. Write an IPv6 bind in brackets: `[::1]:15432:localhost:5432`.

If the host is not in the SSH config, not a bookmark and not an address, you get a warning. The tunnel is stored, but `start` fails until the host exists.

Each tunnel uses its own connection, never the terminal's. Several tunnels to one host sign in once. If a password cannot be saved, `tunnel start` says so on standard error, and the next connection asks again. A local forward connects when its first client arrives.

### What is stored, and where

Tunnels live in `tunnels.toml`, beside `bookmarks.toml`, or in a bookmark's `[[bookmark.tunnels]]` table. `tunnel ls` shows both, with the source:

```console
$ emt tunnel ls
NAME  KIND    HOST   BIND       PORT   SOURCE
pg    local   web-1  127.0.0.1  15432  tunnels.toml
logs  remote  web-1  127.0.0.1  9090   web-1
```

`emt tunnel ls --json` returns the list under `tunnels`, with `name`, `kind` and `source` per entry.

`emt tunnel rm NAME` removes a tunnel from the file. To remove one that belongs to a bookmark, use `emt bookmark edit`.

### The port and the bind

- A bind outside the loopback, such as `0.0.0.0`, needs `--expose`, because it offers a service to the network.
- A SOCKS5 proxy outside the loopback is refused unless `tunnels.socks_auth = "password"`; then `--expose` is still required.
- A port already in use exits `7`: `the port 15432 is already in use`.
- `emt tunnel status NAME` checks the port without starting anything.

### Running one

`emt tunnel start NAME` runs in the foreground. `Ctrl+C` stops it (exit `130`); `SIGTERM` stops it with exit `0`. There is no background mode. To control tunnels of the running window, use [`--window`](window.md#the-windows-own-queue-and-tunnels----window).

### The exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `2` | Bad specification, or a bind outside the loopback without `--expose` |
| `5` | No tunnel of that name |
| `7` | The port is taken |
| `8` | The tunnels file cannot be written, or the tunnel cannot run |
| `130` | Interrupted |

## See also

- [Tunnels in the window](../tunnels.md)
- [Sessions and forwards](sessions.md)
