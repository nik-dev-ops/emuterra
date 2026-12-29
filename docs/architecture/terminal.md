# Terminal engine

How bytes from a shell become pixels. This page is for contributors who change the parser, the grid or the renderer.

## The pipeline

```text
PTY or SSH channel -> emuterra-termcore -> cells -> emuterra-termgpu -> window
   (emuterra-ptyx,      (parser, grid,               (wgpu or CPU,
    emuterra-sshcore)    scrollback)                  glyph atlas)
```

| Crate | Owns |
|---|---|
| `emuterra-termcore` | Parser, grid, scrollback, modes, selection, search, palette, highlighting |
| `emuterra-termgpu` | Glyph rasterisation and atlas, GPU and CPU renderers |
| `emuterra-ptyx` | Local processes: `forkpty` on Unix, ConPTY plus a job object on Windows |
| `emuterra-sshcore` | The SSH channel; `russh` is used only inside this crate |

`emuterra-termcore` has no GUI dependency and no `unsafe`. It can be tested by feeding it bytes and reading the grid.

## Parser

The `vte` crate tokenizes escape sequences. Everything they mean is implemented in `emuterra-termcore`, including:

- Damage tracking. It may report more cells than changed, never fewer.
- A scrollback viewport that holds its position while output arrives, unless `terminal.scroll_on_output` is on.
- A mode table of every supported mode number. Each mode with a state can be queried and round-trips; `1048` only saves and restores the cursor.
- Reflow on resize that never splits a wide character and loses no line.
- Kitty graphics and iTerm2 `OSC 1337` images. These are intercepted before `vte`, which does not dispatch APC sequences.

Clipboard writes (`OSC 52`), hyperlinks (`OSC 8`), working directory (`OSC 7`) and prompt marks (`OSC 133`) are bounded. A payload over its limit is never decoded or kept.

Paste handling is also in the engine: bracketed-paste wrapping, removal of the end marker from the payload, and a risk analysis that the window and `emt paste-check` share. A paste into several panes is judged as unbracketed if any of them is.

## Grid and scrollback

A wide character occupies two cells; the second has width 0. Combining marks join the previous cell's cluster, with an upper limit per cell. Full-screen programs use the alternate screen, which keeps no history.

On resize, the shell's screen is re-laid line by line, including a line that began in the history. Blank rows below the cursor and the last text go first; rows that still do not fit move to the history. This also happens while a full-screen program covers the screen.

The Windows console repaints its screen after a resize. There, no row moves from the history back to the screen, because the repaint would overwrite it, and behind a full-screen program the shell's screen is re-laid when that program ends.

Each screen has its own saved cursor, which can be restored more than once.

Scrollback has three tiers:

1. **Hot rows:** the newest `terminal.scrollback_hot_lines` lines, as plain rows.
2. **Blocks:** older lines in blocks of `terminal.scrollback_block_lines`, style-delta encoded and deflate-compressed.
3. **Spill file:** blocks beyond `terminal.scrollback_spill_lines`, written to disk and read back on demand.

`terminal.scrollback_lines` sets the total. The spill file is owner-only, is removed when the session closes, and leftovers from a killed process are removed when the window next starts. An advisory lock, not the process ID, decides whether its owner is alive.

History reflow is incremental. It works within `terminal.reflow_budget_ms` per frame and remembers the width it laid the history out at, so an unchanged width costs nothing. Blocks already spilled to disk keep their old width.

## Palette and colour

The 256 indexed colours and the default foreground, background and cursor form one `Palette` value owned by the terminal. The renderer reads it every frame.

- The configured palette is what `OSC 104` and `OSC 110` to `112` reset to.
- `OSC 4` changes indexed colours only. A truecolour cell is never repainted.
- Programs cannot change the colours of the window chrome.

The palette is assembled from the settings in `emuterra-termgpu`, which depends on both the settings schema and the engine. Keep it so: the engine must not depend on the schema, and the settings crate must not depend on the engine.

## Highlighting

The highlighter turns a row of text into coloured spans from a syntax definition. Five definitions are built in, and users can add eight of their own as `.msyn` files. Highlighting is a display overlay; it never changes the grid's content.

## Renderer

Text, backgrounds, cursor and chrome are instanced quads; images have their own pass. Selection and search results are colour overrides on text cells.

The chrome is a base layer plus overlay layers (panels, menus, tooltips). Each layer is drawn completely before the next starts, so nothing below an overlay shows through it. Push into the current layer, and open a new one only for a surface that must cover what is already drawn.

### Glyph atlas

The atlas is a bounded, single-page cache with a shelf allocator and LRU eviction. A glyph key is the face, the glyph, the size in quarter pixels, the subpixel phase and the coverage curve. Leaving size out of the key would return a glyph rasterised at another zoom level.

### Scale and subpixel position

The effective scale is the window's scale factor times `ui.ui_scale`, or `ui.ui_scale` alone when `ui.dpi_aware` is off. It is computed in one function; cells, chrome and icons all use it.

Cells snap to whole pixels. The horizontal remainder of the grid origin is quantised into `terminal.subpixel_steps` subpixel positions and applied inside the glyph bitmap. Chrome text always uses position 0.

### CPU path

Without a usable GPU adapter, the same window is drawn by `SoftwareRenderer` and presented with `softbuffer`. It takes the same chrome description as the GPU path, so there is no second painter. The status bar says why software rendering is active. A test compares the two outputs pixel by pixel within a small tolerance.

## Windows and the event loop

One process has one `winit` event loop and any number of windows, because a live session cannot move between processes. A router delivers each event to its window and drops events for unknown windows. Each window reports its next wake-up, and the loop sleeps until the earliest one.

## Rules for changes

- Parsing untrusted output must not panic. Fuzz targets and golden byte-stream fixtures cover it.
- Every size limit is a setting or a named protocol constant.
- Drawing tests read pixels back; "something was drawn" is not enough.
- Performance bounds are in [budgets](../budgets.md).

## Known limits

- Font fallback is limited: a character missing from the bundled and fallback faces draws a box.
- Text shaping (`harfrust`) is used for ligatures, which are off unless `terminal.font_ligatures` is on.
- A scroll redraws the whole screen.

## See also

- [User interface](user-interface.md)
- [Testing](testing.md)
- [Architecture overview](README.md)
