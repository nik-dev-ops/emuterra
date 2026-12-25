# Choose the interface language

Emuterra comes in English and Serbian (Latin). This page shows how to choose the language and how to correct a translation.

## Set the language

| Key | Values | Default |
|---|---|---|
| `ui.language` | `auto`, `en`, `sr-Latn` | `auto` |

The setting is in the **General** category of the settings page. From the shell:

```sh
emt config set ui.language sr-Latn
emt config get ui.language
```

An unknown value is refused with a warning, and the default stays in force.

A running window watches `settings.toml` and switches within a second: menus, toolbar, sidebar and status strip. **Apply** on the Settings page does the same. Most other settings apply live too. The settings page says which ones apply to new sessions or after a restart.

## How `auto` picks a language

`auto` reads the first of `LC_ALL`, `LC_MESSAGES` and `LANG` that is set and not empty. It does not ask the desktop or read the Windows registry.

| Locale value | Language |
|---|---|
| `en`, `en_GB.UTF-8`, `en_US.UTF-8` | English |
| `sr`, `sr_RS.UTF-8`, `sr-Latn`, `sr@latin` | Serbian (Latin) |
| `sr-Cyrl`, `sr@Cyrl`, `sr_RS.Cyrl` | English (there is no Cyrillic catalogue) |
| `C`, `POSIX`, anything else, or nothing set | English |

## Correct a translation

Put a catalogue file in an `i18n` directory beside `settings.toml`. It overrides only the lines it contains; the rest of the built-in catalogue stays.

| File | Overrides |
|---|---|
| `<settings directory>/i18n/sr-Latn.ftl` | The Serbian catalogue |
| `<settings directory>/i18n/en.ftl` | The English catalogue, which is also the fallback |

The settings directory is `%APPDATA%\emuterra` on Windows, `~/.config/emuterra` on Linux, and `data/config` inside the folder of a portable copy.

The files use the [Fluent](https://projectfluent.org/) format:

```text
# a comment
menu-sessions = Sessions
greet = hello { $name }
a-long-message =
    the first line
    the second line
```

In menu entries, `&` before a letter sets its keyboard mnemonic, as in `&New session…`.

If a line cannot be read, it is skipped and the rest of the file still applies. When it is the first line of an entry, the built-in sentence stays. The status strip and `emt doctor` name the file and line. A key missing from a catalogue is shown in English, and the status strip (or `stderr` on the command line) names the key.

## What is not translated

- Output from your shell and data output such as `emt hosts --json`.
- Some long `--help` descriptions. Where there is no translation, you see the short sentence.
- Some error messages passed through from internal components.
- Languages other than English and Serbian (Latin).

## See also

- [Configuration](configuration.md)
- [Settings reference](settings-reference.md)
