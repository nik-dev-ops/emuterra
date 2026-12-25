# Syntax definitions

Manage your own terminal highlighting definitions.

## Your own syntax definitions — `syntax`

There are eight user slots, `custom-1` to `custom-8`. Each is a `.msyn` file in the `syntax/` directory beside `settings.toml`.

```console
$ emt syntax ls
/home/user/.config/emuterra/syntax
NAME         KIND      DEFINITION
none         built-in  None
standard     built-in  Standard keywords
unix-shell   built-in  Unix shell script
cisco        built-in  Cisco (network configuration)
perl         built-in  Perl syntax
sql          built-in  SQL syntax
custom-1     custom    My logs
                         /home/user/.config/emuterra/syntax/custom-1.msyn
custom-2     custom
```

The `DEFINITION` column is the file's `Name=`, matching the names in the window. A broken file is listed with the reason on the next line, starting with `!`.

### Import and export

```bash
emt syntax import ~/mine.msyn                   # first empty slot
emt syntax import ~/mine.msyn --slot custom-3   # replaces that slot
emt syntax export standard ~/standard.msyn      # built-in or your own
```

A file that does not parse, or whose patterns do not compile, is refused and nothing is written. When all eight slots are used, you must name one with `--slot`. Exported files include one extra key, `EmuterraMatchers=`.

| Code | Meaning |
|---|---|
| `0` | Success |
| `2` | Unknown name, missing file, invalid file, or no free slot |
| `5` | The slot is empty |
| `8` | The file cannot be written |

## See also

- [The command line](../cli.md)
