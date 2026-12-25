# User interface

How the native window is built. This page is for contributors who change anything visible.

## Crates

| Crate | Owns |
|---|---|
| `emuterra-ui` | The native window: layout, painting, hit testing, input, dialogs, the IPC server |
| `emuterra-termgpu` | Drawing the chrome and the grid |
| `emuterra-viewmodel` | Window-independent view models: session tree, file list, transfer queue, server keys, status texts |

Product operations belong in the core crates, not in a front end. Logic that does not need the window belongs in `emuterra-viewmodel`.

## The chrome

The window draws its own controls; there is no widget toolkit. A frame is a pure description (`Chrome`: rectangles, icons, labels, in layers) built from the window state and handed to the renderer, GPU or CPU.

Invariants:

- **Painter and hit map share geometry.** A control's band comes from one function used by both, so what you see is what you click.
- **Overlays are layers.** Panels, context menus, drop-downs and tooltips draw above everything before them. A dimmed scrim separates a modal panel from the window.
- **Layout is computed from metrics and settings**, never from fixed window sizes.
- **Animations are short** (at most 200 ms), run only when `ui.animations` is on, and end so that an idle window does not repaint.

## Dialogs

A panel is a list of rows: headings, text, inputs, choices, buttons. It is not a widget tree. Every key press returns an outcome, so `Enter` and `Esc` cannot be swallowed, and the answer is queued for whoever opened the panel.

Some panels open as separate OS windows. A dialog window paints a snapshot its owner gives it and reports input back; it never decides what a key or click means. Its geometry is remembered in `ui-state.json`.

When you add or change a dialog:

- Name it after the goal, and label the primary button with the action.
- Use a choice control for a fixed set of values, not a text field with instructions.
- Put advanced settings behind a disclosure.
- Make every row reachable by keyboard.
- Fit a 1169 × 635 window without scrolling, and stay usable when narrower.
- Check long values and both themes.

Never echo a password, and never put a secret into a log, title or accessibility node.

## Input

Keys pass through the rebindable action table before they reach the terminal. Mouse events go to the program when it has grabbed the mouse; `Shift` keeps them in the window. A positive scroll delta means "show what is above".

## Themes, language and accessibility

- Colours and type sizes come from theme and design tables, not from drawing code.
- Every visible string comes from the Fluent catalogues `assets/i18n/en.ftl` and `sr-Latn.ftl`. English is the fallback.
- Icons are vendored SVGs.
- The accessibility tree is a pure function of the same state the painter reads, so it cannot drift from the picture.

## Parity with the command line

Every action the window offers has a CLI command, or a recorded reason why it is purely visual (splits, search, focus). A test reads the window's menus, panels and buttons and fails when a new one has neither. Run the CLI tests after adding a control.

## IPC

The running window serves `open`, `tabs`, `close`, `broadcast`, `session` and the `--window` transfer and tunnel commands. See [IPC and automation](ipc-and-automation.md).

## See also

- [Terminal engine](terminal.md)
- [Testing](testing.md)
- [Settings](settings.md)
