# Hosts

List, import, export and inspect the hosts in your SSH config and bookmarks.

## List the hosts

```console
$ emt hosts
3 hosts from ~/.ssh/config (1 file)

  ALIAS                        HOSTNAME               PORT   USER           KEY
  db-1                         192.0.2.11              22     dba            id_ed25519
  old-box                      192.0.2.30              22     root           [legacy]
  web-1                        192.0.2.21              2222   deploy         —
```

- `[legacy]`: the config asks for a SHA-1 key exchange, `3des` or `ssh-rsa`. It follows the key name. `—`: no identity file.
- `Host db-1 db-2` lists two hosts. Patterns (`*`, `?`, `!`) are not listed.
- `emt validate` also counts templates such as `Host *`, so its number can be higher.
- The first line and the path of the bookmarks file shorten your home to `~`. The config's `file:line` is in full.

### Filter

The filter is the same query the sidebar uses, positional or with `--filter`.

```bash
emt hosts 'db-'
emt hosts --filter 'user:root'
```

A plain term matches part of the alias or host name. With `ui.sidebar_filter_mode = fuzzy` it also matches a subsequence of the alias.

| Prefix | Matches |
|---|---|
| `user:` | Resolved user |
| `group:` | The host's group |
| `port:` | Resolved port, exactly |
| `host:` | Resolved host name |
| `tag:` | A bookmark's tag |

An unknown prefix or a prefix without a value is a plain term. No match is not an error. See [the query language](../managing-hosts.md#the-query-language).

### `--all` — the config's hosts and the bookmarks

`emt hosts --all` adds bookmarks. Columns `SOURCE` (`config` or `bookmark`), `GROUP` and `ORIGIN` (the config's `file:line`, or the bookmarks file) are added. A host in both appears twice, because the values can differ.

## Import a host — `emt import`

The window's sidebar lists bookmarks. `import` turns a config host into one.

```bash
emt import web-1
emt import web-1 web-2 --group PROD
```

The bookmark refers to the alias and copies nothing, so later config edits apply. The default group is the config's own.

| Case | Exit | Result |
|---|---|---|
| Imported | `0` | `✓ imported N hosts into …` |
| Already imported | `0` | `nothing to import: web-1 already in …`; the file is untouched |
| Unknown alias | `2` | `no host named … in the ssh config`; nothing is written |

`--json` returns `path`, `imported` and `skipped`.

## Import from another program — `emt import --from`

`--from` reads PuTTY, Remote Desktop Manager, SecureCRT and CSV files, and Emuterra's own export.

```bash
emt import --from rdm ~/exports/hosts.rdm           # list only
emt import --from rdm ~/exports/hosts.rdm --all     # import everything
```

Nothing is written until you name hosts or pass `--all`. `--dry-run` never writes. `--map host=2,port=3,user=4` sets CSV columns; otherwise the header row is used. Non-SSH entries are skipped with a reason. These bookmarks hold their own values. See [importing from other programs](../importing-from-other-programs.md).

## Export the sessions — `emt export`

```bash
emt export --format csv sessions.csv
```

| `--format` | File | Passwords | Folders |
|---|---|---|---|
| `emuterra` | `.emtexport` | Always encrypted | Full tree, including empty folders |
| `json` | `.json` | Optional, plain text | Nested |
| `csv` | `.csv` | Optional, plain text | `folder` column with the full path |
| `xlsx` | `.xlsx` | Optional, plain text | `folder` column |
| `mxtsessions` | `.mxtsessions` | Never | Folders |
| `mremoteng` | `confCons.xml` | Optional, mRemoteNG encryption | Containers |
| `putty` | `.reg` | Never | Flattened into name prefixes |

| Flag | Meaning |
|---|---|
| `--with-passwords` | Include passwords (off by default) |
| `--plaintext` | Also required with `--with-passwords` for plain-text formats |
| `--folder PROD/db` | Only that folder and its subfolders |
| `--host web-1` | Only these hosts (repeatable) |
| `--passphrase-stdin` | Read the export passphrase from a pipe |
| `--mremoteng-password-stdin` | Read an mRemoteNG master password from a pipe. Without it, the file uses the mRemoteNG default, which does not protect the contents |
| `--force` | Replace a file that is already there; without it the export is refused (exit `2`) |
| `--json` | Print the summary as data |

Without `--plaintext`, a plain-text export with passwords is refused and nothing is written. The `emuterra` format asks for a passphrase on the terminal and is the one you can import again:

```bash
emt export --format emuterra sessions.emtexport
emt import --from emuterra sessions.emtexport
```

See [exporting sessions](../exporting-sessions.md).

## Show a host — and where every value came from

```console
$ emt show db-1
db-1
  hostname                 192.0.2.11  ← /home/user/.ssh/config:3
  port                     22  ← /home/user/.ssh/config:5
  user                     dba  ← /home/user/.ssh/config:4
  auth                     keythenpassword  ← default
  identity_files           ~/.ssh/id_ed25519  ← /home/user/.ssh/config:6
  host key checking        ask  ← default
  password prompts         3  ← default
  forward agent            no  ← default
  add keys to agent        no  ← default
  proxy jump               —  ← default
  key                      /home/user/.ssh/id_ed25519  ssh-ed25519  SHA256:…
  password saved           yes
  syntax                   standard  (default)
```

Each value shows its origin: `file:line` or `default`. Without a `User` directive, your local user name is used.

- The key fingerprint matches `ssh-keygen -l`. An encrypted key without a `.pub` shows `encrypted — fingerprint unknown until unlocked`.
- `password saved` is yes or no. The password is never printed.
- Legacy algorithms, ignored authentication methods (GSSAPI, host-based) and `ProxyCommand` are flagged.
- An unknown name exits `5` and suggests similar names or `emt hosts`.

## A host behind a jump host — `emt connect --dry-run`

```text
Host bastion
    HostName 192.0.2.10
    User deploy

Host k8s-1
    HostName 192.0.2.20
    User deploy
    ProxyJump bastion
```

`ProxyJump` takes a comma-separated list of `[user@]host[:port]` hops. `ProxyJump none` clears a chain set by an earlier block. The command prints the chain without connecting:

```console
$ emt connect --dry-run k8s-1
k8s-1
  hop      bastion          deploy@192.0.2.10:22
  target   k8s-1            deploy@192.0.2.20:22
```

| Code | Meaning |
|---|---|
| `0` | The chain is valid |
| `2` | Cycle, too deep, or an unresolvable hop |
| `5` | No such host |

The depth limit is `ssh.jump_max_depth` (5). `connect` requires `--dry-run`; use `emt ssh` to open a session.

## A session through a jump host — `emt ssh -J`

```bash
emt ssh -J bastion k8s-1
emt exec -J bastion k8s-1 -- kubectl get pods
emt run --group k8s -J bastion -- kubectl get nodes
```

`ProxyJump` in the config works without the flag. Every hop is a full connection with its own host key check and password; a changed key stops the chain and names the hop.

`-T` and `-N` are not supported with a jump host.

## A directive this build does not honour — the refusal

These `ssh_config` directives are not supported: `LocalCommand`, `PermitLocalCommand` and `ProxyCommand`. A host that uses one is refused before connecting, in the shell (exit `2`) and in the window. The message names the directive, file and line:

```text
web-1 is refused: the `ProxyCommand` directive at /home/user/.ssh/config:12 is not supported (a proxy command)
```

A directive above every `Host` line applies to all hosts; one in another host's block does not affect this host.

`ControlMaster yes|auto` is honoured by the window when `ssh.control_master` is on: see [sharing a connection](../new-session.md#share-one-connection-across-sessions). No OpenSSH control socket is created, so `ControlPath` has no effect.

## See also

- [Managing hosts](../managing-hosts.md)
- [Run commands on hosts](run-and-exec.md)
- [Keys, passwords and secrets](keys-and-secrets.md)
