# Keys, secrets and host keys

Manage host keys, stored passwords, the vault and private keys. Global options and exit codes are in the [command reference](../cli.md).

## `emt known-hosts`

The host keys this machine knows — ls, rm, add.

```text
emt known-hosts [OPTIONS] <COMMAND>
```

## `emt known-hosts ls`

List the recorded host keys.

```text
emt known-hosts ls [OPTIONS] [ALIAS]
```

| Argument | Description |
|---|---|
| `[ALIAS]` | Host (an alias from the ssh config, or a host name) |

| Option | Description |
|---|---|
| `--file <PATH>` | The file to read (the user's `known_hosts` by default) |

Example:

```sh
emt known-hosts ls web-1
```

## `emt known-hosts rm`

Remove the entries of a host.

```text
emt known-hosts rm [OPTIONS] <HOST>
```

| Argument | Description |
|---|---|
| `<HOST>` | Host (an alias from the ssh config, or a host name) |

| Option | Description |
|---|---|
| `--port <PORT>` | The port (22 by default) |
| `--file <PATH>` | The file to remove from (the user's `known_hosts` by default) |

Example:

```sh
emt known-hosts rm web-1
```

## `emt known-hosts add`

Add the host key of a host, after comparing the fingerprint.

```text
emt known-hosts add [OPTIONS] --accept-fingerprint <SHA256:…> <ALIAS>
```

| Argument | Description |
|---|---|
| `<ALIAS>` | Host (an alias from the ssh config, or a host name) |

| Option | Description |
|---|---|
| `--accept-fingerprint <SHA256:…>` | The fingerprint to accept, in the form `ssh-keygen -l` prints: `SHA256:…` |
| `--file <PATH>` | The file to write to (the user's `known_hosts` by default) |
| `--replace` | Replace the entry the host already has with a key of the same type |

Example:

```sh
emt known-hosts add web-1 --accept-fingerprint SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA
```

`add` stores the offered key only when its fingerprint equals the one you pass. A mismatch is refused with exit `8`.

## `emt secret`

The stored secrets — ls, rm, set, unlock, get.

```text
emt secret [OPTIONS] <COMMAND>
```

## `emt secret ls`

List the stored secrets — the keys only, never the values.

```text
emt secret ls [OPTIONS]
```

| Option | Description |
|---|---|
| `--stdin` | Read the master password from standard input instead of the terminal |

Example:

```sh
emt secret ls
```

## `emt secret rm`

Remove one stored secret.

```text
emt secret rm [OPTIONS] <TARGET>
```

| Argument | Description |
|---|---|
| `<TARGET>` | An alias from the ssh config, or the key itself (`v1/user@host:port`) |

| Option | Description |
|---|---|
| `--stdin` | Read the master password from standard input instead of the terminal |

Example:

```sh
emt secret rm web-1
```

## `emt secret set`

Save the password of a host.

```text
emt secret set [OPTIONS] <TARGET>
```

| Argument | Description |
|---|---|
| `<TARGET>` | An alias from the ssh config, or the key itself (`v1/user@host:port`) |

| Option | Description |
|---|---|
| `--stdin` | Read the password from standard input instead of the terminal |

Example:

```sh
emt secret set web-1
```

## `emt secret unlock`

Open the store and report which backend it is.

```text
emt secret unlock [OPTIONS]
```

| Option | Description |
|---|---|
| `--stdin` | Read the master password from standard input instead of the terminal |

Example:

```sh
emt secret unlock
```

## `emt secret get`

Print the value of a stored secret — only with `--reveal`.

```text
emt secret get [OPTIONS] <TARGET>
```

| Argument | Description |
|---|---|
| `<TARGET>` | An alias from the ssh config, or the key itself (`v1/user@host:port`) |

| Option | Description |
|---|---|
| `--reveal` | Print the value |
| `--stdin` | Read the master password from standard input instead of the terminal |

Example:

```sh
emt secret get web-1 --reveal
```

## `emt vault`

The vault file — init, status, passwd, remember, forget.

Secrets saved by another running program, such as the window, are seen.

```text
emt vault [OPTIONS] <COMMAND>
```

## `emt vault init`

Create the vault.

```text
emt vault init [OPTIONS]
```

| Option | Description |
|---|---|
| `--stdin` | Read the master password from standard input instead of the terminal |

Example:

```sh
emt vault init
```

## `emt vault status`

Show the vault: where it is, whether it exists, and how many entries it holds.

```text
emt vault status [OPTIONS]
```

| Option | Description |
|---|---|
| `--stdin` | Read the master password from standard input instead of the terminal |

Example:

```sh
emt vault status
```

## `emt vault passwd`

Change the master password.

```text
emt vault passwd [OPTIONS]
```

| Option | Description |
|---|---|
| `--stdin` | Read the master passwords from standard input instead of the terminal |

Example:

```sh
emt vault passwd
```

## `emt vault remember`

Remember the master password on this computer.

```text
emt vault remember [OPTIONS]
```

| Option | Description |
|---|---|
| `--stdin` | Read the master password from standard input instead of the terminal |

Example:

```sh
emt vault remember
```

## `emt vault forget`

Forget the remembered master password.

```text
emt vault forget [OPTIONS]
```

Example:

```sh
emt vault forget
```

## `emt key`

The private key of a host — rotate, install, a folder's key and status.

```text
emt key [OPTIONS] <COMMAND>
```

## `emt key rotate`

Rotate the private key of a host.

```text
emt key rotate [OPTIONS] <ALIAS>
```

| Argument | Description |
|---|---|
| `<ALIAS>` | The host — an alias from the ssh config |

| Option | Description |
|---|---|
| `--keep-old` | Keep the old key on the server |
| `--type <TYPE>` | The kind of key to generate (`ssh.keygen_type` by default) |
| `--key <KEY>` | Which key the host moves to: `group`, `host`, or a key file |
| `--remember` | Remember the password the host asks for |
| `--stdin` | Read the secrets from standard input instead of the terminal |

Example:

```sh
emt key rotate web-1 --keep-old
```

After the old key is removed from the server, its private key file is renamed to `*.retired-<date>` only when nothing else can use it. It keeps its name while another saved host, a folder or the SSH config uses it. It also keeps it when it has a default name such as `id_ed25519`, or when this cannot be checked. The summary says why, and `--json` reports it in `old_key_still_used_by` and `old_key_kept_for` (`ssh-config`, `folder-key`, `default-name` or `unreadable`).

`authorized_keys` on the server is replaced only when the new file arrived whole.

## `emt key install`

Install a key on a host that uses a password.

```text
emt key install [OPTIONS] <ALIAS>
```

| Argument | Description |
|---|---|
| `<ALIAS>` | The host — an alias from the ssh config |

| Option | Description |
|---|---|
| `--type <TYPE>` | The kind of key to generate (`ssh.keygen_type` by default) |
| `--key <KEY>` | Which key: `group`, `host`, or a key file — as for `rotate` |
| `--remember` | Remember the password the host asks for |
| `--stdin` | Read the secrets from standard input instead of the terminal |

Example:

```sh
emt key install web-1 --key host
```

## `emt key status`

The hosts directly in one sidebar folder, and whether each is on the folder's key.

```text
emt key status [OPTIONS] --group <PATH>
```

| Option | Description |
|---|---|
| `--group <PATH>` | The folder's full path — `B/C` for the sub-folder `C` of `B` |
| `--stdin` | Read the master password of the vault from standard input |

Example:

```sh
emt key status --group PROD
```

## `emt key folder`

The key a sidebar folder chose for its hosts.

```text
emt key folder [OPTIONS] <PATH>
```

| Argument | Description |
|---|---|
| `<PATH>` | The folder's full path — `B/C` for the sub-folder `C` of `B` |

| Option | Description |
|---|---|
| `--set <FILE>` | Use this existing private key file for the folder's hosts |
| `--generate` | Generate one key for this folder |
| `--clear` | Forget the folder's choice |
| `--stdin` | Read the master password of the vault from standard input |

Example:

```sh
emt key folder PROD --generate
```

## `emt key generate`

Generate a key pair.

```text
emt key generate [OPTIONS] [PATH]
```

| Argument | Description |
|---|---|
| `[PATH]` | Where the private key is written |

| Option | Description |
|---|---|
| `--type <TYPE>` | The kind of key (`ssh.keygen_type` by default) |
| `--comment <COMMENT>` | The comment written into the public key |
| `--no-passphrase` | Write the key without a passphrase |
| `--stdin` | Read the passphrase from standard input |

Example:

```sh
emt key generate ./id_web --comment deploy@web-1
```

## `emt key remote`

The keys a server accepts — list, add, remove.

```text
emt key remote [OPTIONS] <COMMAND>
```

## `emt key remote list`

List the keys a host accepts.

```text
emt key remote list [OPTIONS] [HOST]
```

| Argument | Description |
|---|---|
| `[HOST]` | The host — an alias from the ssh config |

| Option | Description |
|---|---|
| `--group <PATH>` | A folder's full path: every host in it and its sub-folders |
| `--user <USER>` | Another account (needs a connection as root) |
| `--all-users` | Every account of the server (needs a connection as root) |
| `--stdin` | Read the secrets from standard input instead of the terminal |

Example:

```sh
emt key remote list web-1
```

## `emt key remote add`

Add a public key to a host.

```text
emt key remote add [OPTIONS] [HOST]
```

| Argument | Description |
|---|---|
| `[HOST]` | The host — an alias from the ssh config |

| Option | Description |
|---|---|
| `--group <PATH>` | A folder's full path: add to every host in it and its sub-folders |
| `--key <FILE>` | A public key file |
| `--vault <NAME>` | A key of this computer by name (`<name>.pub` beside the SSH config) |
| `--line <TEXT>` | The public key line itself |
| `--options <OPTIONS>` | Options for the key line, such as `from="192.0.2.0/24"` |
| `--user <USER>` | Another account (needs a connection as root) |
| `--dry-run` | Show what would happen and change nothing |
| `--stdin` | Read the secrets from standard input instead of the terminal |

Example:

```sh
emt key remote add web-1 --key id_web.pub
```

## `emt key remote remove`

Remove a key from a host, by fingerprint.

```text
emt key remote remove [OPTIONS] --fingerprint <SHA256:...> [HOST]
```

| Argument | Description |
|---|---|
| `[HOST]` | The host — an alias from the ssh config |

| Option | Description |
|---|---|
| `--group <PATH>` | A folder's full path: remove from every host in it and its sub-folders |
| `--fingerprint <SHA256:...>` | The key's fingerprint, `SHA256:...` (repeat it for several keys) |
| `--user <USER>` | Another account (needs a connection as root) |
| `--allow-empty` | Allow removing the last key of the account you are connected as |
| `--dry-run` | Show what would happen and change nothing |
| `--stdin` | Read the secrets from standard input instead of the terminal |

Example:

```sh
emt key remote remove web-1 --fingerprint SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA --dry-run
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | General failure |
| `2` | Usage error |
| `3` | Authentication failed |
| `4` | Connection failed |
| `5` | Item not found |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |
