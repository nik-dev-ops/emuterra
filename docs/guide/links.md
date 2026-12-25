# Links and the working directory

Programs on the far end can send clickable links (`OSC 8`) and report their working directory (`OSC 7`). Emuterra treats both as untrusted input and bounds them.

## Links

With `OSC 8`, the text shown can differ from the target, as with `ls --hyperlink=auto`. Hover to see the target on the status strip; `Ctrl`+click opens it under the same rules as a printed URL (see [URLs](using-the-terminal/display.md#urls)).

Two safety rules:

- If the text is itself a URL that differs from the target (`https://bank.example → https://evil.example`), both are shown and the link is not opened.
- A `file:` link is refused unless `terminal.url_allow_file = true`. Even then, it must name this session's host, or no host (`file:///var/log`).

The session's host name is the name you connected with. Emuterra does not learn the remote machine's real name.

Links are not underlined, and there is no menu entry for them.

## Working directory

A shell that sends `OSC 7` (for example through bash's `PROMPT_COMMAND`, zsh's `chpwd_functions` or fish's `fish_prompt`) updates the pane's working directory. The status line does not show the path.

- The SFTP side tab follows it (`sftp.follow_terminal_cwd`, on by default).
- Files you drop on a remote terminal are uploaded there.
- A local shell tab can show it in its title.

- The path is percent-decoded. Control characters and paths over 4096 bytes are refused.
- The path is used only when the sequence names no host (`file:///var/log`) or this session's own host: its alias, its host name or the short form of that name.
- Windows forms are accepted: `file:///C:/Users/user`, the backslash form, and UNC paths.

## Limits

| Limit | Behaviour |
|---|---|
| Link table | `terminal.hyperlink_table_max` links per session; the oldest is dropped |
| Sequence length | Sequences over `terminal.max_sequence_len` (4096 bytes) are dropped |
| Schemes | Only `http`, `https` and `ftp` open, plus `file` when you allow it. Others, such as `javascript:` or `data:`, are refused |
| Link length | Targets over 2048 characters are refused |

## Settings

| Key | Default | Effect |
|---|---|---|
| `terminal.hyperlinks` | `true` | Follow `OSC 8` links |
| `terminal.hyperlink_table_max` | `4096` | Links kept per session (16–1048576) |
| `terminal.cwd_tracking` | `true` | Track the directory reported by `OSC 7` |

```sh
emt config set terminal.hyperlinks false
```

## See also

- [Settings reference](settings-reference.md)
- [Display](using-the-terminal/display.md)
