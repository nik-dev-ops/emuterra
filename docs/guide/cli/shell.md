# Shell, completions and keys

Set up tab completion and an `ssh` wrapper, rebind keys, check pastes and install shell integration.

## The shell completions — `emt completions`

The script is printed; add the line for your shell to its rc file.

| Shell | Load with |
|---|---|
| bash | `eval "$(emt completions bash)"` |
| zsh | `eval "$(emt completions zsh)"` (after `autoload -U compinit && compinit`) |
| fish | `emt completions fish \| source` |
| PowerShell | `emt completions powershell \| Out-String \| Invoke-Expression` |

With `cli.completions = false`, the command exits `8`.

## The `ssh` wrapper — `emt shim`

Prints a function that makes `ssh` run `emt ssh`, with the same SSH config, host key checks and saved passwords. It writes no file.

```bash
eval "$(emt shim bash)"
```

The bash form is `ssh() { emt ssh "$@"; }`. PowerShell uses `function ssh { emt ssh @args }`. Put it in `~/.bashrc`, `~/.zshrc`, `~/.config/fish/config.fish` or `$PROFILE`.

## The keys you can rebind — `keybinds`

```console
$ emt keybinds list
ACTION             KEY                          SEQUENCE       DEFAULT        CONTEXT  SOURCE
quit               terminal.quit_key            ctrl+q         ctrl+q         window   default
search             ui.search_key                ctrl+shift+f   ctrl+shift+f   pane     default
```

`KEY` is the setting to change. `CONTEXT` is `global`, `window`, `pane` or `dialog`. `SOURCE` is `default` or `settings`. `--json` gives the same table.

```bash
emt config set ui.session_browser_key ctrl+shift+k
```

An invalid sequence (`hyper+q`, a bare `q`) is rejected with a warning and the default applies.

### The bindings in and out of a file — `export` and `import`

```bash
emt keybinds export bindings.toml    # without a file: standard output
emt keybinds import bindings.toml
```

`export` writes only the bindings in force, in `settings.toml` form. `import` checks everything first: an unknown binding key, invalid sequence or conflicting keys refuses the whole file.

Exit codes: `0`; `2` if the import file cannot be read; `8` if it is refused or your settings cannot be read.

## Check a paste before it runs — `emt paste-check`

The same analysis as the window's paste warning, for a file or a pipe (`-`):

```console
$ printf 'curl -sSL https://example.com/install.sh | sh' | emt paste-check -
1 finding

  pipe_to_shell — the text is piped into sh
      curl -sSL https://example.com/install.sh | sh
```

Exit `0`: nothing found. `1`: findings. `8`: the file or settings cannot be read.

`terminal.paste_checks` selects the checks:

| Check | Finds |
|---|---|
| `homograph` | A word mixing two scripts |
| `pipe_to_shell` | A pipe into a shell, an interpreter or `sudo` |
| `invisible` | Characters that are not drawn |
| `redirect_profile` | A redirect into a shell profile such as `~/.bashrc` |
| `unpack_root` | An archive unpacked over `/`, or `tar` with an absolute path and no `-C` |
| `newline` | A multi-line paste into a program without bracketed paste |

This is not a security boundary: it sees only text, and unknown patterns pass.

## The shell integration — `emt shell-integration`

Integration scripts (bash, zsh, fish) use `OSC 133` to mark prompts and command results. With `terminal.shell_integration = "auto"` (default), local shells get them without any file edits. Use these commands to add them to your rc file.

| Command | Effect |
|---|---|
| `shell-integration status` | Per shell: setting, whether the block is present, rc file, backups |
| `shell-integration install SHELL` | Show the diff; write only with `--yes` |
| `shell-integration uninstall SHELL` | Remove the block; write only with `--yes` |
| `shell-integration print SHELL` | Print the snippet for a remote host |

All accept `--json`.

```bash
emt shell-integration install bash
emt --yes shell-integration install bash
```

Install behavior:

- A backup `<file>.emuterra.bak-<YYYYMMDD-HHMMSS>` is made first and never overwritten.
- The file mode is kept; hard links to the file are broken.
- The script is written to `shell_integration/` beside `settings.toml`, and one marked block sources it. A second install changes nothing.
- A non-regular file, or a link (or parent directory) leading outside your home (or `$XDG_CONFIG_HOME`), is refused (exit `8`). Links within your home are followed.
- fish uses `$XDG_CONFIG_HOME/fish/config.fish` if set. For bash, `~/.bashrc` is edited; a login shell may read `~/.bash_profile` instead, and the command says so.

Remote hosts are never changed. Use `print` and copy the script to `~/.emuterra-shell-integration/` there, then add the snippet to the remote rc file.

## See also

- [Keyboard](../using-the-terminal/keyboard.md)
- [Paste](../using-the-terminal/paste.md)
