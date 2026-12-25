# Session presets

A preset is a named set of session settings that new hosts start from.

## What a preset holds

| Field | Meaning |
|---|---|
| `auth_mode` | Password mode (`always`, `ask`, `never`) |
| `auth_remember` | Whether the password is remembered |
| `legacy_algorithms` | Whether legacy algorithms are allowed |
| `identity_file` | Private key |
| `syntax` | Syntax highlighting definition |

It never holds the host's identity (name, address, user, port, folder, note, tags or tunnels). A field left out means "no opinion": the global setting decides.

**Presets affect new bookmarks only.** Saving, changing or removing a preset never changes an existing bookmark.

Presets are stored in `presets.toml` beside `bookmarks.toml` (`%APPDATA%\emuterra\` on Windows, `~/.config/emuterra/` on Linux):

```toml
schema = 1
default = "web"

[[preset]]
name = "web"
auth_mode = "always"
auth_remember = true
legacy_algorithms = false
identity_file = "~/.ssh/id_ed25519"
syntax = "standard"
```

## In the window

**Save a preset:** open [Edit session](host-panel.md) for a host, press **Save as preset…** and enter a name. It saves the settings that host would use, including values from the SSH config and settings.

**Use a preset:** open the [host manager](managing-hosts.md), press **New…** and enter the preset name in **Preset**. Empty means the default preset, which the form names. An unknown name is refused.

There is no preset list in the window; use `preset ls`.

## From the shell

```sh
emt bookmark preset save web --from web-1
emt bookmark preset ls
emt bookmark preset apply web                     # make it the default
emt bookmark add new-host --hostname 192.0.2.50 --user ops
emt bookmark add other-host --hostname 192.0.2.51 --preset web
```

`--password-save` and `--no-password-save` override the preset. All preset commands accept `--json`.

| Exit code | Meaning |
|---|---|
| `0` | Success |
| `2` | The `--from` host does not exist |
| `5` | No preset of that name |
| `8` | The file could not be written (locked or damaged) |

## See also

- [Manage hosts](managing-hosts.md)
- [Edit a session](host-panel.md)
