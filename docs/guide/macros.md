# Record and play macros

A macro is a file of steps: the bytes a terminal would receive, mouse gestures at a cell, pauses, waits for text and calls to other macros. You can record one, edit it, play it, or run it automatically when a host connects.

## Record a macro

1. Open the **Macros** side tab and press **Record**, or choose **Macros → Record macro…**.
2. Type a name and press `Enter`. A name that is not a valid file name, or that already exists, is refused.
3. Type in the terminal. Keystrokes, pastes and clicks are recorded. Mouse gestures are left out when `macro.record_mouse` is off.
4. Stop with the panel's **Stop**, **Macros → Stop recording**, or a click on the **● REC name** cell in the status strip.

The macro is then saved and listed. If the name was taken while you recorded, **Stop** keeps the recording and leaves the existing file untouched: free the name and stop again.

### What is recorded

- The bytes the terminal would receive, after terminal-mode encoding (for example application cursor keys and bracketed-paste markers when active). Input method commits are stored as UTF-8.
- Mouse gestures as terminal cells, not pixels, including drags, wheel steps and held Shift, Ctrl or Alt.
- Held keys keep their repeats. A pause of more than one second between inputs becomes a timed wait. The time before the first input is not recorded.

### What is never recorded

- Input to any password, passphrase or master-password dialog.
- Input while the cursor's row looks like a password prompt. The recording pauses, the macro gets a `paused` marker and the status strip shows *recording: paused at a password prompt*. The check applies to the live bottom row, even when you have scrolled back, and to pastes.

The check looks for words such as `password`, `passphrase`, `PIN`, `token`, `OTP` and `verification code`, plus a few Serbian, German, Spanish and French ones. A program that asks for a secret in other words, or without a prompt line, is recorded like any other input.

### Quit while recording

`Ctrl+Q`, **Quit** and closing the window ask first while a recording runs, even when `general.confirm_close_with_sessions` is off. Only `ui.confirm_quit = false` stops the question. **Cancel** is the default. Closing saves the macro, under `NAME-2`, `NAME-3` and so on if the name was taken meanwhile.

## Play a macro

Select a macro and press **Play**, or right-click it and choose **Play macro**. It plays into the pane it was recorded in, if it was recorded since the program started and that pane is still open. Otherwise, and for a macro that was imported or saved in an earlier run, it plays into the focused pane. **Play macro** is unavailable while a recording or playback runs.

From the shell, with the window running:

```sh
emt macro play NAME [--tab ID]
```

`--tab` takes an ID from `emt tabs` and overrides the recorded pane. An unknown macro or tab exits `5`.

Playback stops with a reason if the pane's session ends, the pane is gone or a recorded cell is outside the pane's grid. Missing calls, call cycles and chains deeper than `macro.max_call_depth` are refused before anything is sent. A click behaves as a real click, including mouse reporting.

## Manage macros

| Row menu item | Effect | Command line |
|---|---|---|
| **Play macro** | plays the macro | `emt macro play NAME` |
| **Edit macro…** (`F2` or `E`) | opens the step editor | `macro export`, edit, `macro import --force` |
| **Rename macro…** | moves the file | `macro export`, `import`, `rm` |
| **Duplicate macro** | saves `NAME-copy` | none |
| **Export macro…** | writes the file (default `<macros>/exported/NAME.toml`) | `emt macro export NAME FILE` |
| **Delete macro…** | removes the file; **Undo** or `Ctrl+Z` restores it for about 8 seconds | `emt macro rm NAME` |

Open the row menu with `Shift+F10` or the Menu key. Also available: `emt macro ls`, `show NAME`, `check NAME` (reports missing calls, cycles and depth) and `import FILE`.

Keyboard: press `Ctrl+F6` until the side strip has the keyboard, choose **Macros** with `Left`/`Right`, and press `Tab` to enter the panel. `Up`/`Down` move between rows, `Tab` switches between rows and buttons, `Left`/`Right` move between buttons, `Enter` acts and `Esc` goes back.

## Edit the steps

The editor lists the steps: text, key, paste, wait, wait for, call, folder, mouse gesture and pause markers. Special keys appear as chips such as `{Enter}` and `{Esc}`. **Step content** and **Delay or timeout** (in milliseconds) apply to the selected step.

- Choose a kind under **Add step…** to add a step after the selected one: **Text**, **Key**, **Paste**, **Wait**, **Wait for**, **Call macro** or **Folder**.
- **Move up**, **Move down** and **Delete step** act on the selected step. **Record key** captures the next key chord as a new step.
- In a text step you can type `\n`, `\r`, `\t`, `\0`, `\\`, `{Enter}`, `{Tab}`, `{Esc}`, `{Backspace}`, `{Up}`, `{Down}`, `{Left}`, `{Right}`, `{Home}`, `{End}`, `{PgUp}`, `{PgDn}` and byte escapes such as `\x1b`. Write non-ASCII characters as byte escapes.
- The **Key** list offers Enter, Tab, Esc, Backspace, the arrows, Home, End, PgUp, PgDn, F1–F12, Ctrl+letter and Alt+letter.
- A **Wait for** step takes the text to wait for and a timeout; an empty timeout uses `macro.wait_timeout_ms`. A **Call macro** step takes a macro name, and a **Folder** takes a group name.
- Invalid escapes or delays are refused and the step keeps its old value.
- Mouse gestures can be moved or deleted but not edited. A folder shows as one row.
- **Save** writes the file; **Cancel** or `Esc` discards all changes.

## The macro files

Files are in `macro.directory`, or `<config>/macros` when that setting is empty, one `<name>.toml` each:

```toml
schema = 1
name = "deploy"

[[steps]]
kind = "keys"
bytes = 'ls -la\r'

[[steps]]
kind = "sleep"
ms = 250

[[steps]]
kind = "wait_for"
text = "ready"
timeout_ms = 5000
```

`bytes` uses escapes (`\r`, `\x1b`, `\\`), so any byte can be stored. Writes are atomic with mode `0600`. A file that does not parse is renamed `<name>.toml.bad-<moment>`, never deleted. A `pane = N` entry names the pane a macro was recorded in.

## The sealed startup macro

A bookmark can run a macro as soon as its session authenticates.

In the window, open the host, select the **Advanced** tab, choose a macro under **Startup macro** and press **Save**. Choose **None** to remove it. From the shell:

```sh
emt bookmark edit web-1 --startup-macro deploy
emt bookmark edit web-1 --no-startup-macro
```

The bookmarks file holds the macro only in encrypted form (XChaCha20-Poly1305). The key is in the credential store (service `emuterra.macro-seal`, name `v1/macro-seal`) and is created the first time you seal a macro.

- If the store cannot be read, for example a locked vault, the macro does not run and the status strip says why. The row then shows a redacted value that you cannot edit.
- Duplicating a bookmark keeps the macro.
- The sealed macro opens only where its key is: this computer's credential store, or a portable copy's vault. To move a session, use the native [export](exporting-sessions.md).

## See also

- [Session presets](session-presets.md)
- [Settings reference](settings-reference.md)
