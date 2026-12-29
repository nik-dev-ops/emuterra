# Export sessions

Save your sessions and folders to a file, in one of seven formats, with or without passwords.

## Export

In the window, choose **Sessions → Export sessions…**, then pick the format, file and folder scope. **Include passwords** is off by default.

From the shell:

```text
emt export --format emuterra|json|csv|xlsx|mxtsessions|mremoteng|putty <path>
                [--folder F] [--host NAME]… [--with-passwords [--plaintext]]
                [--passphrase-stdin] [--mremoteng-password-stdin] [--force] [--json]
```

A file that is already there is not replaced: `emt export` refuses unless you pass `--force`, and the window asks you to confirm.

## Formats

| Format | File | Passwords | Folders |
|---|---|---|---|
| `emuterra` (native) | `.emtexport` | Always included, encrypted | Full tree, including empty folders and folder keys |
| `json` | `.json` | Optional, plain text | Nested, including empty folders |
| `csv` | `.csv` | Optional, plain text | `folder` column with full path; empty folders lost |
| `xlsx` | `.xlsx` | Optional, plain text | Same as CSV |
| `mxtsessions` | `.mxtsessions` | Never | Folders kept, including empty; folder keys lost |
| `mremoteng` | `confCons.xml` | Optional, mRemoteNG encryption | Containers, including empty; folder keys lost |
| `putty` | `.reg` | Never | Flattened into a name prefix (`PROD/web-1`); empty folders lost |

Use the native format to move everything to another machine. The `.mxtsessions` and mRemoteNG files have not been verified in those programs, so check the result after import. The PuTTY `.reg` file is for you to import; Emuterra never writes the registry.

## Scope

| Option | Exports |
|---|---|
| (none) | Every bookmark and folder |
| `--folder PROD/db` | That folder and everything below (the window's **Folder** field) |
| `--host web-1 --host db-1` | Those hosts and their folders |

## Password safety

- Passwords are excluded unless you choose **Include passwords** or `--with-passwords`.
- Plain-text formats (JSON, CSV, Excel) need a second confirmation: **Write them in plain text** in the window, `--plaintext` in the shell. Without it, the command writes nothing.
- On Linux the file is created readable by you only (0600). Writes are atomic.
- Passwords are never printed or logged; the summary only counts them. Hosts without a stored password are exported without one.

## Native format

The file is encrypted (argon2id and XChaCha20-Poly1305) with an export passphrase you choose, at least `export.min_passphrase_len` characters (default 8). The shell asks for it on the terminal; the window has a masked field.

```sh
emt export --format emuterra sessions.emtexport
emt import --from emuterra sessions.emtexport
printf 'my passphrase\n' | emt import --from emuterra --passphrase-stdin sessions.emtexport
```

Import never overwrites an existing bookmark; it reports it as skipped. Passwords go into the credential store.

## mRemoteNG passwords

Without your own password, the file uses mRemoteNG's public default master password. **This is obfuscation, not protection.** To set your own:

```sh
printf 'my own master password\n' | emt export --format mremoteng --mremoteng-password-stdin confCons.xml
```

Encryption follows mRemoteNG's scheme (PBKDF2-HMAC-SHA1 with 1000 iterations, AES-256-GCM).

## Result summary

The command reports the format, host and password counts, how folders were handled, and the file written. `--json` returns `path`, `format`, `hosts`, `folders`, `with_passwords`, `with_password`, `without_password`, `tree` and `notes`.

## See also

- [Import from another program](importing-from-other-programs.md)
- [Manage hosts](managing-hosts.md)
- [Command line](cli.md)
