# Sessions and forwards

Open interactive SSH sessions and forward ports from the command line.

## The forwards — `LocalForward`, `RemoteForward`, `DynamicForward`

These `ssh_config` directives run for the life of the session.

```text
Host web-1
    HostName 192.0.2.10
    LocalForward 8080 127.0.0.1:80
    RemoteForward 9090 127.0.0.1:80
    DynamicForward 1080
```

Values use OpenSSH syntax: `[bind:]port host:hostport`, or `[bind:]port` for the SOCKS5 proxy. Write an IPv6 bind in brackets.

Command-line forwards are added to the config's. `-o LocalForward=…` works like the file directive.

## Open a session on a host — `emt ssh`

`emt ssh` connects your terminal to a remote shell. It accepts the common OpenSSH flags.

```bash
emt ssh web-1
emt ssh web-1 -- uptime -p
```

With a command, only that command runs and the exit code is the remote's.

`user@web-1` or `web-1:2222` opens the saved host `web-1` with your user or port instead of its own.

| Flag | Meaning |
|---|---|
| `-p`, `--port PORT` | Port |
| `-l`, `--user USER` | User |
| `-i`, `--identity-file FILE` | Private key to offer |
| `-F`, `--config FILE` | SSH config to read |
| `-J`, `--jump-host HOP` | Jump host; see [jump hosts](hosts.md#a-session-through-a-jump-host--emt-ssh--j) |
| `-o`, `--option Key=Value` | One config directive |
| `-t`, `-tt` | Request a terminal, even if standard input is not one |
| `-T` | Request no terminal |
| `-N` | No shell; the forwards keep the session open. Needs at least one forward |
| `-L [bind:]port:host:hostport` | Forward a local port |
| `-R [bind:]port:host:hostport` | Ask the server to forward a port |
| `-D [bind:]port` | SOCKS5 proxy on this computer |
| `--expose` | Confirm a bind outside the loopback |
| `--record FILE` | Record the session's output (never your input) |
| `--headless` | Run the session in this program |
| `--gui` | Open the session as a tab in the running window |

Glued forms such as `-L8080:host:80` work too.

Without `--headless` or `--gui`, `cli.ssh_default` decides: `headless` (default), `gui`, or `auto` (the window if one is running).

## Behavior and limits

- The terminal is restored when the session ends, also after an internal error. A killed `emt` cannot restore it.
- The session ends when the remote side ends. A running shell is never closed by a timer.
- Resizing your terminal resizes the remote one.
- The exit code is the remote's status, or `0` for a clean end without one. A failed link exits `255`.
- A bind outside the loopback needs `--expose`. A SOCKS5 proxy without a password is always refused outside the loopback.
- A host whose config uses an unsupported directive, such as `ProxyCommand`, is refused before connecting. The message names the directive, file and line.

## See also

- [Tunnels](tunnels.md)
- [Run commands on hosts](run-and-exec.md)
- [Hosts](hosts.md)
