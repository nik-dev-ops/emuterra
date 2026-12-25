# The command line: the basics

Language and paging of the command line.

## The language of the command line

The command line speaks the same language as the window. `ui.language` decides, or your environment when it is `auto`. Help, errors and notes are translated; English and Serbian (Latin) are available.

```bash
emt config set ui.language sr-Latn
emt --help
```

A missing translation falls back to English. The long help text under `--help` is English only; Serbian shows the short sentence instead.

## The long output and the pager

Long output, such as a large host list, goes through `less` (`more` on Windows). This happens only when standard output is a terminal; pipes receive the plain output.

| Setting | Meaning |
|---|---|
| `cli.pager` | `auto`, `always` or `never` |
| `cli.pager_threshold_lines` | In `auto`, page output longer than this |

## See also

- [The command line](../cli.md)
- [Settings reference](../settings-reference.md)
