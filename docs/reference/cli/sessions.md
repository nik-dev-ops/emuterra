# Hosts, bookmarks and folders

List, import, export and organise hosts. Global options and exit codes are in the [command reference](../cli.md).

## `emt hosts`

List the hosts from the SSH config; `--all` adds the bookmarks.

```text
emt hosts [OPTIONS] [QUERY]
```

| Argument | Description |
|---|---|
| `[QUERY]` | Filter the list by a query |

| Option | Description |
|---|---|
| `--filter <QUERY>` | The same filter, named |
| `--all` | Also list the bookmarks, each row saying which file it is from |

Example:

```sh
emt hosts web --all
```

## `emt show`

Show the resolved profile for a host — with the origin of every value.

```text
emt show [OPTIONS] <ALIAS>
```

| Argument | Description |
|---|---|
| `<ALIAS>` | The host alias |

Example:

```sh
emt show web-1
```

## `emt connect`

Validate a host's `ProxyJump` chain — without connecting.

```text
emt connect [OPTIONS] <ALIAS>
```

| Argument | Description |
|---|---|
| `<ALIAS>` | The host — an alias from the ssh config |

| Option | Description |
|---|---|
| `--dry-run` | Validate the chain and connect to nothing |

Example:

```sh
emt connect web-1 --dry-run
```

## `emt import`

Import hosts into the bookmark store.

```text
emt import [OPTIONS] [ALIAS]...
```

| Argument | Description |
|---|---|
| `[ALIAS]...` | The aliases to import — or, with `--from`, the path of the file to read and then the aliases to import |

| Option | Description |
|---|---|
| `--group <NAME>` | The group to put them in (the source's own group by default) |
| `--from <PROGRAM>` | The program to import from: `putty`, `rdm`, `securecrt`, `csv` or `emuterra` (its own encrypted export) |
| `--map <MAP>` | The column mapping for a CSV: `host=2,port=3,user=4` |
| `--all` | Import every host that was found |
| `--dry-run` | List the hosts that were found and write nothing |
| `--passphrase-stdin` | Read the export passphrase from standard input |

Example:

```sh
emt import --from putty --all --dry-run sessions.reg
```

## `emt export`

Export the sessions — the folder tree and, only when asked, the passwords.

```text
emt export [OPTIONS] --format <FORMAT> <PATH>
```

| Argument | Description |
|---|---|
| `<PATH>` | The file to write |

| Option | Description |
|---|---|
| `--format <FORMAT>` | The format: `emuterra`, `json`, `csv`, `xlsx`, `mxtsessions`, `mremoteng` or `putty` |
| `--folder <PATH>` | Only this folder — and everything below it |
| `--host <NAME>` | Only these hosts (repeat the flag) |
| `--with-passwords` | Include the passwords (off by default) |
| `--plaintext` | Confirm that a plain-text format may hold the passwords |
| `--passphrase-stdin` | Read the export passphrase from standard input |
| `--mremoteng-password-stdin` | Read mRemoteNG's master password from standard input |
| `--force` | Replace a file that is already there |

Example:

```sh
emt export --format json --folder PROD sessions.json
```

An existing file is not replaced: the command exits `2`. Pass `--force` to replace it.

## `emt bookmark`

Bookmarks: add, edit, list, move, remove and more.

```text
emt bookmark [OPTIONS] <COMMAND>
```

## `emt bookmark add`

Add a bookmark.

```text
emt bookmark add [OPTIONS] --hostname <HOST> <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | Bookmark name (this is `name` in `bookmarks.toml`, not an ssh alias) |

| Option | Description |
|---|---|
| `--hostname <HOST>` | Host address — mandatory, a bookmark without a host has nothing to open |
| `--user <USER>` | User to log in as |
| `--port <PORT>` | SSH port (22 by default) |
| `--group <NAME>` | Group in the browser tree |
| `--alias <ALIAS>` | Alias from `~/.ssh/config` that this bookmark overrides |
| `--note <TEXT>` | Free text |
| `--tag <TAG>` | Tag; repeat for more (`--tag a --tag b`) |
| `--password-save` | Save the password for this bookmark; the default comes from `ssh.password_policy` and `ssh.save_passwords` |
| `--no-password-save` | Do not save the password for this bookmark (overrides `--password-save`) |
| `--preset <NAME>` | The preset whose settings the new bookmark starts from |
| `--identity-file <PATH>` | The private-key file this host signs in with; `~/…` is stored as written and expanded at connect |
| `--legacy-algorithms` | Offer the legacy (weak) algorithms for this host — SHA-1, `3des-cbc` and the `ssh-rsa` host key. |
| `--strict-host-key-checking <yes\|no\|accept-new\|ask\|inherit>` | This host's own `StrictHostKeyChecking`, over the SSH config's; `inherit` removes it |
| `--startup-macro <NAME>` | The macro this host runs when it connects; same as **Startup macro** in the window |
| `--no-startup-macro` | Do not run a macro when this host connects — it clears the sealed one the bookmark carries |

Example:

```sh
emt bookmark add web-1 --hostname 192.0.2.10 --user deploy --group PROD
```

## `emt bookmark rm`

Remove a bookmark by name (exit 5 if it does not exist).

```text
emt bookmark rm [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | Bookmark name |

Example:

```sh
emt bookmark rm web-1
```

## `emt bookmark tag`

Manage one host's tags.

```text
emt bookmark tag [OPTIONS] <COMMAND>
```

## `emt bookmark tag add`

Add one normalized tag to a bookmark.

```text
emt bookmark tag add [OPTIONS] <ALIAS> <TAG>
```

| Argument | Description |
|---|---|
| `<ALIAS>` | The bookmark name |
| `<TAG>` | The tag |

Example:

```sh
emt bookmark tag add web-1 frontend
```

## `emt bookmark tag rm`

Remove one tag, or all tags when TAG is omitted.

```text
emt bookmark tag rm [OPTIONS] <ALIAS> [TAG]
```

| Argument | Description |
|---|---|
| `<ALIAS>` | The bookmark name |
| `[TAG]` | The tag; all tags when omitted |

Example:

```sh
emt bookmark tag rm web-1 frontend
```

## `emt bookmark tag ls`

List a bookmark's tags.

```text
emt bookmark tag ls [OPTIONS] <ALIAS>
```

| Argument | Description |
|---|---|
| `<ALIAS>` | The bookmark name |

Example:

```sh
emt bookmark tag ls web-1
```

## `emt bookmark mv`

Move a bookmark into a folder — or out of every folder.

```text
emt bookmark mv [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | Bookmark name |

| Option | Description |
|---|---|
| `--to <NAME>` | The folder to move it into (empty = no folder) |
| `--before <BOOKMARK>` | Put it just before this bookmark, in its folder |
| `--after <BOOKMARK>` | Put it just after this bookmark, in its folder |

Example:

```sh
emt bookmark mv web-1 --to PROD/web
```

## `emt bookmark rename`

Rename a bookmark.

```text
emt bookmark rename [OPTIONS] <FROM> <TO>
```

| Argument | Description |
|---|---|
| `<FROM>` | The bookmark's current name |
| `<TO>` | The bookmark's new name |

Example:

```sh
emt bookmark rename web-1 web-2
```

## `emt bookmark cp`

Copy a bookmark under another name.

```text
emt bookmark cp [OPTIONS] <NAME> <TO>
```

| Argument | Description |
|---|---|
| `<NAME>` | The bookmark to copy |
| `<TO>` | The name of the copy |

Example:

```sh
emt bookmark cp web-1 web-2
```

## `emt bookmark edit`

Change the fields of a bookmark — only the ones that are named.

```text
emt bookmark edit [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The bookmark's name |

| Option | Description |
|---|---|
| `--group <NAME>` | The folder it is in (empty = no folder) |
| `--port <PORT>` | The SSH port |
| `--user <USER>` | The user to log in as |
| `--note <TEXT>` | The free text |
| `--hostname <HOST>` | The host address |
| `--identity-file <PATH>` | The private-key file this host signs in with; `~/…` is stored as written and expanded at connect |
| `--no-identity-file` | Do not use a bookmark key file — clears the stored one |
| `--strict-host-key-checking <yes\|no\|accept-new\|ask\|inherit>` | This host's own `StrictHostKeyChecking`, over the SSH config's; `inherit` removes it |
| `--startup-macro <NAME>` | The macro this host runs when it connects; same as **Startup macro** in the window |
| `--no-startup-macro` | Do not run a macro when this host connects — it clears the sealed one the bookmark carries |

Example:

```sh
emt bookmark edit web-1 --port 2222
```

## `emt bookmark restore`

Restore `bookmarks.toml` from its newest backup that still parses.

```text
emt bookmark restore [OPTIONS]
```

| Option | Description |
|---|---|
| `--from <N>` | The backup slot to restore (`bookmarks.toml.N`); default: the newest one that parses |

Example:

```sh
emt bookmark restore
```

## `emt bookmark ls`

List bookmarks (optionally by group).

```text
emt bookmark ls [OPTIONS]
```

| Option | Description |
|---|---|
| `--group <NAME>` | Only bookmarks from this group |

Example:

```sh
emt bookmark ls --group PROD
```

## `emt bookmark preset`

The session presets — save, apply, ls, rm.

```text
emt bookmark preset [OPTIONS] <COMMAND>
```

## `emt bookmark preset save`

Save a session's settings as a preset.

```text
emt bookmark preset save [OPTIONS] --from <ALIAS> <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name of the preset |

| Option | Description |
|---|---|
| `--from <ALIAS>` | The host whose session settings are captured |

Example:

```sh
emt bookmark preset save --from web-1 servers
```

## `emt bookmark preset apply`

Use a preset for new sessions.

```text
emt bookmark preset apply [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name of the preset |

Example:

```sh
emt bookmark preset apply servers
```

## `emt bookmark preset ls`

List the presets, and which one new sessions get.

```text
emt bookmark preset ls [OPTIONS]
```

Example:

```sh
emt bookmark preset ls
```

## `emt bookmark preset rm`

Remove a preset (exit 5 if there is no such preset).

```text
emt bookmark preset rm [OPTIONS] <NAME>
```

| Argument | Description |
|---|---|
| `<NAME>` | The name of the preset |

Example:

```sh
emt bookmark preset rm servers
```

## `emt folder`

The folders of the bookmark tree — add, rm, rename, mv, ls.

```text
emt folder [OPTIONS] <COMMAND>
```

## `emt folder add`

Create a folder — even one that holds no host yet.

```text
emt folder add [OPTIONS] <PATH>
```

| Argument | Description |
|---|---|
| `<PATH>` | The folder's full path (`PROD/db`) |

Example:

```sh
emt folder add PROD/db
```

## `emt folder rm`

Remove a folder — and only an empty one.

```text
emt folder rm [OPTIONS] <PATH>
```

| Argument | Description |
|---|---|
| `<PATH>` | The folder's full path |

Example:

```sh
emt folder rm PROD/db
```

## `emt folder rename`

Rename a folder — and the hosts in it.

```text
emt folder rename [OPTIONS] <FROM> <TO>
```

| Argument | Description |
|---|---|
| `<FROM>` | The folder's current path |
| `<TO>` | The folder's new path |

Example:

```sh
emt folder rename PROD/db PROD/sql
```

## `emt folder mv`

Move a folder into another folder — with its hosts and sub-folders.

```text
emt folder mv [OPTIONS] <PATH>
```

| Argument | Description |
|---|---|
| `<PATH>` | The folder's full path |

| Option | Description |
|---|---|
| `--to <NAME>` | The folder to move it into (empty = the top of the tree) |
| `--before <FOLDER>` | Put it just before this folder (a full path), beside it |
| `--after <FOLDER>` | Put it just after this folder (a full path), beside it |

Example:

```sh
emt folder mv PROD/db --to TEST
```

## `emt folder ls`

List the folders.

```text
emt folder ls [OPTIONS]
```

Example:

```sh
emt folder ls
```

## Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `2` | Usage error |
| `5` | Item not found |
| `8` | Invalid configuration or setting, refused trust decision, unreadable credential store, or a feature missing from the build |
