# Paste and prompts

Jump between shell prompts, rerun a command, and paste text safely.

← [Using the terminal](../using-the-terminal.md)

## The prompts

| Key | Action | Setting |
|---|---|---|
| `Alt+Up` | Go to the previous prompt | `terminal.prev_prompt_key` |
| `Alt+Down` | Go to the next prompt | `terminal.next_prompt_key` |
| `Ctrl+Shift+M` | Mark the cursor's line as a prompt | `terminal.mark_prompt_key` |
| `F3` | Put the last command back on the line | `terminal.rerun_key` |

- The window takes these keys only when they can do something. Otherwise, and on the alternate screen, they go to your program.
- A prompt jump places the prompt at the top of the view. The cursor does not move.
- **Mark prompt** sends nothing to the shell, so it works without shell integration.
- `F3` types the command without `Enter`. Check it, then press `Enter`. Text in terminal output can imitate prompt marks, so the window never runs it for you.

### Shell integration

Local panes use a script that the window writes beside `settings.toml` and passes to the shell at start. Your own files are not changed. `terminal.shell_integration = "off"` turns this off.

| Shell | Marks |
|---|---|
| bash, zsh, fish | Prompts and commands |
| PowerShell 5.1 and 7 (Windows) | Prompt, command and exit status. Your profile loads first. |
| `cmd.exe` (Windows) | Prompts only, so the command list stays empty. |

Other shells start unchanged. You can still mark prompts with `Ctrl+Shift+M`.

## Paste

Paste with `Ctrl+Shift+V`, `Shift+Insert`, right-click, middle-click or the context menu.

### Bracketed paste

A program that enables bracketed paste (`CSI ? 2004 h`) receives the text wrapped in `ESC[200~` and `ESC[201~`. The window removes those markers from the pasted text, so it cannot end the paste early. Line breaks are sent as carriage returns. `terminal.bracketed_paste = false` disables bracketing.

### Risky pastes

The window checks the text before sending it.

| Check | Finds |
|---|---|
| `homograph` | A word that mixes two scripts |
| `pipe_to_shell` | A pipe into a shell or interpreter (`sh`, `bash`, `python` and others) or into `sudo`, such as `curl … \| sh` |
| `invisible` | Characters that are not drawn, such as zero-width spaces or bidirectional overrides |
| `redirect_profile` | A redirect into a shell startup file, such as `>> ~/.bashrc` |
| `unpack_root` | An archive unpacked over `/`, such as `tar xf a.tar -C /`, or `tar` with an absolute path and no `-C` |
| `newline` | A multi-line paste where any session it reaches (all of them in MultiExec or broadcast) is without bracketed paste, or bracketing is switched off |

A finding opens a panel with the reason and the matched text. Choose **Paste**, **Paste without the newlines** (for `newline` only) or **Cancel**, which is the default. `terminal.paste_default_button = "paste"` makes `Enter` paste instead. A paste larger than `keyboard.paste_warning_kb` (1024 KB) also asks, and shows its size.

The analysis reads text only and cannot tell what a command will do.

To run fewer checks, list the ones you want:

```toml
[terminal]
paste_checks = ["homograph", "pipe_to_shell", "invisible", "redirect_profile", "unpack_root"]
```

`terminal.paste_confirm_risky = false` pastes without asking. The status bar still reports findings. The same analysis is available as [`emt paste-check`](../cli/shell.md#check-a-paste-before-it-runs--emt-paste-check).

## See also

- [The mouse and the menus](mouse.md)
- [The settings reference](../settings-reference.md)
