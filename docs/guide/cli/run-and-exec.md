# Run commands on hosts

Run one command on one host or on many at once.

## Run a command on a host — `emt exec`

```bash
emt exec web-1 -- uptime -p
emt exec web-1 ls -la
```

`exec` always needs a command; for a shell, use `emt ssh`. Standard input goes to the command. Its output and error output come back unchanged on the matching streams. `--` is needed only if the command starts with a dash.

| Code | Meaning |
|---|---|
| Remote status | The command's own exit code |
| `2` | Usage error or unsupported directive |
| `3` | Credentials refused |
| `4` | Connection failed |
| `5` | No such host |
| `8` | Broken configuration |

Remote codes can collide with these. With `cli.exit_codes = legacy`, every Emuterra failure exits `255`, as with `ssh`.

### The flags

| Flag | Long form | Meaning |
|---|---|---|
| `-p PORT` | `--port` | Port |
| `-l USER` | `--user` | User |
| `-i FILE` | `--identity-file` | Private key |
| `-F FILE` | `--config` | SSH config |
| `-J HOP` | `--jump-host` | Jump host |
| `-o Key=Value` | `--option` | One config directive |
| `-L`, `-R`, `-D` | | Forwards that run while the command runs |

Command-line values win over the config. With `cli.ssh_compat = false`, the short flags are refused. `exec` has no `-N`.

An invalid forward is refused, for example `` `eighty` is not a port `` (exit `2`). A host whose config uses an unsupported directive is refused before connecting.

### The host key is asked on the terminal

An unknown host key prompts you, as OpenSSH does:

```text
The authenticity of host 'web-1 (192.0.2.10)' can't be established.
ssh-ed25519 key fingerprint is SHA256:… .
Are you sure you want to continue connecting (yes/no/[fingerprint])?
```

`yes` connects and records the key. A changed key shows both fingerprints and the recorded file and line. Without a terminal, the key is refused.

## Run one command on many hosts — `emt run`

```bash
emt run web-1 web-2 -- 'systemctl restart nginx'
emt run --group prod -J bastion -- 'uptime -p'
```

Each host follows its own `ProxyJump`, signing in at every hop. A failed hop fails that host's row and names the hop. `-J` replaces the hop for every host. [Legacy algorithms](../cli.md#timeouts-and-keepalive) are decided for each host and hop by itself.

### Naming the hosts

Use exactly one of these:

| Selection | Hosts |
|---|---|
| `web-1 web-2 …` | The listed aliases |
| `--group PATH` | Every host in that folder of the sidebar, or that group of the SSH config, with its subfolders |
| `--filter QUERY` | Hosts matching a [`emt hosts` query](hosts.md#filter) |
| `--targets FILE` | One alias per line; `#` starts a comment |

An unknown name stops the whole run before connecting (exit `5`). One run takes at most `parallel.max_hosts` hosts.

### The dry run

`--dry-run` prints each host and its command without connecting.

```console
$ emt run web-1 web-2 --dry-run -- 'systemctl restart nginx'
web-1: systemctl restart nginx
web-2: systemctl restart nginx
```

### The tokens

| Token | Value |
|---|---|
| `%h` | Host name |
| `%u` | User |
| `%p` | Port |
| `%n` | Alias |
| `%d` | Group path |
| `%%` | A literal `%` |

A token without a value stays in the command and is reported in the host's row. Other `%` sequences, such as `date +%Z`, are unchanged.

### The result

Progress goes to standard error and results to standard output. Use one display flag:

| Flag | Output |
|---|---|
| `--stream` | One block per host, in completion order (default) |
| `--unified` | All lines in one stream, prefixed with the host |
| `--json` | `command` and `hosts`, each with `host`, `state`, `exit`, `duration_ms`, `omitted_bytes`, `reason`, `stdout`, `stderr` |
| `--csv` | The same fields as a table |

| Code | Meaning |
|---|---|
| `0` | Every host succeeded |
| `1` | A host failed, timed out or was unreachable |
| `2` | Usage error |
| `5` | No hosts selected, or an unknown name |
| `130` | Interrupted |

### The flags of the run

| Flag | Meaning |
|---|---|
| `--parallel N` | Hosts at once; default `parallel.default_parallel` |
| `--timeout S` | Limit per host in **seconds**; default `parallel.default_timeout_ms` |
| `--kill-on-failure` | Stop at the first failure |
| `-J HOP`, `--jump-host HOP` | Jump host for every host |
| `--dry-run` | Print, do not run |

Flags win over settings. Note that the global `--timeout` is in milliseconds.

```bash
emt run --group web --parallel 8 --timeout 60 --json -- 'systemctl restart nginx' > restart.json
jq -r '.hosts[] | select(.exit != 0) | .host' restart.json
```

### Limits

- `run` never prompts. An unknown host key or unsaved password becomes a row with a reason.
- `Ctrl+C` ends the program (exit `130`). Results of an interrupted run are not saved.

## See also

- [Hosts](hosts.md)
- [Sessions and forwards](sessions.md)
