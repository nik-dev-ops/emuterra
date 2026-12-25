# Maintenance

Version and diagnostic information, crash reports, updates, licences and history.

## Version

```console
$ emt version
emt 0.1.0-rc3 (sha <commit>, built unknown, russh 0.64.1, schema 3)
```

`emt --version` prints the same facts. Include it in bug reports. `sha` and `built` show `unknown` when the build did not record them. `schema` is the settings file format. `--json` adds `platform` and `arch`.

## The crash reports — `emt crash`

After a crash, a report is written to `crashes/` in the data directory, named by time. It holds the version, commit, operating system, error message and backtrace. Your home directory appears as `~` and host names as `«host»`; terminal content is not included. Nothing is sent.

| Command | Effect |
|---|---|
| `crash ls [--dir DIR]` | List reports |
| `crash show NAME\|PATH` | Print a report |
| `crash draft NAME\|PATH` | Print text to paste into an issue |

`--json` works with `ls`. See `telemetry.crash_reports` (`off` or `ask`) and `telemetry.enabled` in the [settings reference](../settings-reference.md).

## The doctor — `emt doctor`

Shows the build, settings in force and every file and directory the program uses, each `present` or `missing`. It only reads.

```console
$ emt doctor
emt 0.1.0-rc3 (…)
platform: linux/x86_64
renderer: auto
credential store: auto

paths
  config directory       ~/.config/emuterra                  present
  data directory         ~/.local/share/emuterra             missing
  ssh config             ~/.ssh/config                       missing
```

Paths are relative to your home (others show only the last two parts), and questionable setting values show as `«redacted»`, so the output is safe to paste. `--json` is available.

## The diagnostics bundle — `emt diagnostics bundle <file>`

```bash
emt diagnostics bundle ~/emuterra-diagnostics.zip
```

The zip holds only the doctor report, `emuterra-doctor.txt`: no file contents, secrets or home paths.

## The updater — `emt update check|install|rollback`

| Command | Effect |
|---|---|
| `update check` | Report whether a newer version is offered; downloads nothing |
| `update install` | Download, verify against the signed manifest and stage for the next start; does not ask for confirmation |
| `update rollback` | Restore the previous version |

`update.url` names the update server. It is empty by default, so nothing is contacted and `check` and `install` exit `8`. See `update.channel`, `update.check` and `update.check_interval_h`, and [updating](../updating.md). `--json` is available.

## The licences — `emt licenses`

Shows the path of `THIRD-PARTY-NOTICES.txt` and the number of entries. A missing or empty file is an error. `--notices PATH` reads another file.

## The commands you ran — `emt history`

Lists commands you ran, oldest first, from `history` beside the settings file. `cli.history_limit` caps it; `0` keeps none. Only commands run with output to a terminal are recorded. Secrets cannot appear, because they are never accepted on the command line.

## Limits

- `connect` works only with `--dry-run`; use `ssh` to connect.
- `ssh -J` does not combine with `-T` or `-N`.
- A host that sets `ProxyCommand`, `LocalCommand` or `PermitLocalCommand` is refused before connecting.
- `ControlPath` is accepted but has no effect.
- You cannot re-attach to a session.
- The AI cannot capture the screen; give `ai vision` an image file.

## See also

- [Troubleshooting](../troubleshooting.md)
- [Updating](../updating.md)
- [The command line](../cli.md)
