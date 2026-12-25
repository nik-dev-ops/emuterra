# Configuration and bookmarks

Check your SSH config, change settings, use profiles and edit bookmarks.

## Validate the config

```console
$ emt validate
✗ /home/user/.ssh/config — 1 problem in 1 file

  {"file":"/home/user/.ssh/config","kind":"unknown-directive","line":37,"message":"unknown directive `Hosttypo`"}
```

Each problem has `file`, `kind`, `line` and `message`. Exit `0` means clean, `8` means problems. If the default config does not exist, the command says so and exits `0`; a missing file that you named exits `8`.

`emt validate FILE` checks another file, such as one `Include`. `EMUTERRA_SSH_CONFIG` replaces the default path for every command; `--ssh-config` wins over it.

## JSON

`--json` is a stable format for scripts and carries more than the text output. Paths are full, not `~`.

A failed command that printed nothing returns one object, with the usual exit code:

```console
$ emt --json show ghost
{"error":{"code":5,"message":"no host named `ghost`\n  list available hosts: emt hosts"}}
```

- `validate` returns `config`, `diagnostics`, `files_loaded` and `hosts`.
- `show` adds the algorithm lists (`kex`, `ciphers`, `macs`, `host_keys`), `known_hosts` files and `origins` (file, line and block of each value).
- `exec`, `ssh`, `edit` and `launch` have no JSON form and say `--json is ignored`.
- `diff` returns its document with exit `1`, without an error wrapper.
- Interactive and long-running commands, such as `sftp`, `mcp`, `serial` and `tunnel start`, print errors as plain text.

```bash
emt --json hosts 'db-' | jq -r '.[] | "\(.alias) \(.user)@\(.hostname):\(.port)"'
```

## Settings

```bash
emt config get ui.theme
emt config set ui.theme solarized
emt config list
emt config dump-schema      # key | type | default | range | description
```

All keys are in the [settings reference](../settings-reference.md).

| Input | Result |
|---|---|
| Unknown key | Refused, exit `8` |
| Wrong type, or a value not in the list | Refused, exit `8` |
| Number outside its range, or not finite (`1e400`, `nan`) | Refused, exit `8`; the message shows the range |

Put `--` before a negative number: `emt config set terminal.scrollback_lines -- -5`. A refused value writes nothing. An out-of-range value already in the file is clamped with a warning when read.

## A profile — `emt --profile`

A profile overrides some settings from the same file:

```toml
terminal.font_size = 14.0

[profiles.wan]
terminal.font_size = 18.0
```

```console
$ emt --profile wan config get terminal.font_size
18.0
(profile wan: this value is the profile's)
```

- `EMUTERRA_PROFILE` does the same; the flag wins.
- `config list` marks overridden keys with `(profile: wan)`.
- An unknown profile exits `8` and lists the existing ones.
- `config set` is refused under a profile (exit `2`): edit `[profiles.wan]` or drop `--profile`.
- `--quiet` hides notes, not errors; standard output is unchanged.
- The window accepts `emuterra-gui --profile NAME` or `EMUTERRA_PROFILE`. It reports an unknown profile before opening.

## Bookmarks

```bash
emt bookmark add "Web tier" --hostname 192.0.2.21 --user deploy --port 2222 --group PROD
emt bookmark ls --group PROD
emt bookmark rm "Web tier"
```

The command is `ls`, not `list`, and the group is a flag. Names are positional arguments, so they appear in shell history and `ps`.

| Case | Exit |
|---|---|
| Blank name | `2` |
| `add` of an existing name (never overwrites) | `8` |
| `rm` of an unknown name | `5` |
| `folder add` of an existing folder | `0`, nothing written |
| `folder rm` of an unknown folder | `5` |

### Change a bookmark — `emt bookmark edit`

Only the fields you name change.

```bash
emt bookmark edit "Web tier" --port 2222
```

| Flag | Field |
|---|---|
| `--group NAME` | Folder; an empty name removes it from all folders |
| `--port PORT` | Port |
| `--user USER` | Login user |
| `--note TEXT` | Note |
| `--hostname HOST` | Host address |

No field named exits `2`; an unknown bookmark exits `5`.

### Restore the bookmarks from a backup — `emt bookmark restore`

If `bookmarks.toml` cannot be read, commands exit `8` and point here.

```bash
emt bookmark restore
emt bookmark restore --from 2
```

This restores the newest backup that parses (`bookmarks.toml.1` to `.5`), or slot `N`. The replaced file is kept beside it with a `.broken-<time>` suffix. With no readable backup it exits `8` and changes nothing. The sidebar's **Restore from backup** does the same.

## Session presets — `bookmark preset`

A preset holds the authentication mode, password saving, legacy algorithms, private key and syntax definition for new bookmarks. Existing bookmarks never change. Presets are stored in `presets.toml` beside `bookmarks.toml`.

```bash
emt bookmark preset save web --from web-1
emt bookmark preset ls
emt bookmark preset apply web                 # default for new bookmarks
emt bookmark add "Web tier 3" --hostname 192.0.2.23 --preset web
```

`preset rm NAME` deletes one. An unknown host exits `2`; an unknown preset exits `5`.

### The legacy algorithms — `--legacy-algorithms`

For old hosts that need SHA-1, `3des-cbc` or `ssh-rsa`:

```bash
emt bookmark add "Old box" --hostname 192.0.2.30 --legacy-algorithms
```

`ssh.legacy_algorithms` controls this: `auto` (the host's choice), `off` (never) or `always`. With `auto`, `ssh.allow_legacy_algorithms_per_host` decides whether a host may ask.

## See also

- [Session presets](../session-presets.md)
- [Configuration](../configuration.md)
- [Settings reference](../settings-reference.md)
