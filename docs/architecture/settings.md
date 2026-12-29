# Settings and bookmarks

`emuterra-session` owns the session model, the settings schema and the files the program writes. The window and the CLI read and write them through this crate only.

## One schema

`settings.toml` is validated against a schema written in code. The default value of a key exists only there, so validation, the Settings page, `emt config` and the generated [settings reference](../guide/settings-reference.md) cannot disagree.

Adding a setting means adding one schema entry with its type, default, range or allowed values, and description.

| Case | Behaviour |
|---|---|
| Number outside its range | Clamped to the bound, with a warning |
| Value outside an enum | `emt config set` refuses it and lists the allowed values; in the file, it is reported and the default applies |
| Value of the wrong type or grammar | `emt config set` refuses it; in the file, it is reported and the default applies |
| Unknown key | In the file, kept, written back and reported; `emt config set` refuses it |
| File that cannot be read | Never overwritten; the command exits `8` |

Unknown keys and fields are preserved in bookmarks too, so an older build does not erase what a newer one wrote.

The default lock policy (`general.lock_wait_ms`, `general.lock_stale_ms`) is defined in `emuterra-fsutil` and reused by the schema. This is the one exception, made so that the secrets crate can share the policy without depending on the session crate.

Profiles (`[profiles.NAME]`) are a layer over the file, selected with `--profile`.

## Key bindings

One table lists every rebindable action with its settings key and the context in which it fires (global, window, pane or dialog). It lives in `emuterra-session` so that the CLI can use it without the UI crate.

A binding is a key sequence checked by a grammar rather than a list of allowed values:

- one or two steps separated by a space, such as `ctrl+k t`;
- each step has at most one each of `ctrl`, `shift` and `alt`, and exactly one key;
- a sequence has at least one modifier or one named key, so it can never spell a password.

## Files

Paths come from the platform's standard directories. A portable copy (a `portable.flag` file beside the executable) keeps everything under its own `data` directory instead.

| File | Contents |
|---|---|
| `settings.toml` | Settings |
| `bookmarks.toml` | Saved sessions and folders |
| `presets.toml` | Named session settings for new bookmarks |
| `tunnels.toml` | Saved tunnels |
| Serial profiles and macro files | Saved serial settings and macros |
| `vault.dat` | Encrypted secrets |
| `keyring_index.toml` | Names of the entries kept in the OS keyring |
| `ai.toml` | Assistant provider profiles |
| Layout and file browser state | Restored window and browser state |

Which files hold secrets and how they are protected is described in the [security model](security.md).

## Writing without losing changes

Settings, bookmarks and presets are changed by read, modify and write under a lock file held for the whole cycle. The rule is: read under the lock or do not write. Public writers take the lock themselves; a batch of changes is one locked write. A change that depends on what the file holds, such as adding one entry to a list, loads and saves under one lock.

Writes are atomic. Bookmarks and presets keep numbered backups, `bookmarks.backup_count` of them. `emt bookmark restore` recovers from the newest backup that parses.

Known limits: locking is tested within one process only. On Windows another process can delete a live lock file. A lock held longer than `general.lock_stale_ms` can be taken over by another writer.

## Bookmarks

The sidebar lists bookmarks. `ui.sidebar_source` can add the hosts from the SSH config.

A bookmark that names an alias and sets no host, user or port is a pointer: the SSH config stays the source of those values, so editing the config changes the session. `emt import` writes this form and skips aliases already covered, so running it twice changes nothing.

Secrets are never stored in bookmarks. A bookmark may hold a key file path, a password preference and a sealed startup macro.

## Presets

A preset holds session settings (authentication mode, password preference, legacy algorithms, key file, syntax) and never a host's identity. An absent field means no opinion. Presets live in their own file, so saving or removing one never rewrites existing bookmarks.

## Import and export

Importers read sessions from other programs into bookmarks. Exporters write the folder tree and, only when asked, passwords. See [importing](../guide/importing-from-other-programs.md) and [exporting](../guide/exporting-sessions.md).

## See also

- [SSH config handling](ssh-config.md)
- [Security model](security.md)
- [Command reference](../reference/cli.md)
