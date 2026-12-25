# Emuterra icon family

These original SVG icons are drawn for the Emuterra window. They use a 24×24 optical grid, a consistent 1.8 px rounded stroke,
and open negative space so the same geometry remains clear at 16, 20, and 24 pixels.
The app mark uses a 64×64 grid and a compact, high contrast palette for operating-system
surfaces.

`MANIFEST.toml` maps semantic icon uses to the source SVGs. Native Emuterra rasterises
the embedded SVG source at the requested device scale and applies semantic theme tints.
Source files are
the design authority, so no size-specific raster copies can drift from them.

## Licence

All SVGs in this directory are original work for Emuterra, licensed under the MIT
License in [`LICENSE`](LICENSE). There are no third-party icon assets in this set.

## Design inventory

| Family | Uses | Source |
|---|---|---|
| Navigation | Home, sessions, tools, settings, help, exit | `home.svg`, `star.svg`, `tools.svg`, `settings.svg`, `help.svg`, `exit.svg` |
| Connection | Terminal, server, split, multi-exec, tunnels, package | terminal (SVG), server (SVG), split (SVG), multi-exec (SVG), tunnels (SVG), package (SVG) |
| Files | File, folder, new folder, search, upload, download, move, sync, copy, edit, rename, delete | `files.svg`, `folder.svg`, `folder-open.svg`, `folder-add.svg`, `file-add.svg`, `folder-upload.svg`, `search.svg`, `upload.svg`, `download.svg`, `move.svg`, `sync.svg`, `copy.svg`, `edit.svg`, `rename.svg`, `delete.svg` |
| Host facts | Key, lock, warning, link, tag, shield | `key.svg`, `lock.svg`, `warning.svg`, `link.svg`, `tag.svg`, `shield.svg` |
| Controls | Add, close, refresh, info, diagnostics, view, tab navigation | `add.svg`, `close.svg`, `refresh.svg`, `info.svg`, `diagnostics.svg`, `view.svg`, `chevron-left.svg`, `chevron-right.svg` |

The app mark is embedded through the native manifest for the title bar and taskbar.
`cargo run -p emuterra-ui --example export_app_icon -- assets/icons` derives `app.png`
and a multi-resolution `app.ico` from that SVG; the Windows installer uses the ICO.
The SVG remains the design source for both files.
