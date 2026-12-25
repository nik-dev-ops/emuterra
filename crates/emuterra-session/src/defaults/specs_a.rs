//! Part 1 of 4 of the settings table `SPECS`, in table order.

use super::*;

pub(super) const PART_1: &[Spec] = &[
    // ── general ──────────────────────────────────────────────────────────────
    b(
        "general.confirm_close_with_sessions",
        "true",
        "Ask before the window closes while a connection is still open, so a stray click does not drop it.",
    ),
    b(
        "general.restore_layout_on_start",
        "true",
        "Reopen the tabs and panes the window had when it was closed.",
    ),
    e(
        "general.start_tab",
        "browser",
        &["browser", "last", "empty"],
        "The tab the window opens on.",
    ),
    e(
        "general.single_instance",
        "reuse",
        &["reuse", "spawn", "error"],
        "What a second instance of the program does.",
    ),
    // Whether a **restored** host pane connects by itself.
    //
    // `placeholder` is the default and the reason: a start that dialled twelve
    // hosts and popped twelve password panels is not what a person who closed
    // the window expects, and a host key may have changed in between. The
    // pane comes back as a placeholder and waits for a `Enter`.
    e(
        "general.restore_connect",
        "placeholder",
        &["placeholder", "connect"],
        "Whether a restored host pane connects by itself or waits to be asked.",
    ),
    // `general.locale` used to stand here <!-- named-keys: absent -->: an enum with **one** value
    // (`en`), read by **nothing** — a key that validates and does nothing. It is replaced by
    // `ui.language`, which the program really reads. A settings file that still names the old key
    // gets the schema's own "unknown key" warning, which is the honest answer: the key never did
    // anything. ── writing configuration files ────────────────────────────────────────── The lock
    // is held by `emuterra_fsutil::FileLock` (from this crate it is visible as `crate::FileLock`);
    // these two values are the **only** place from which it takes its behaviour. The section is
    // `general`, not `cli`, because both the GUI and the CLI do the same write.
    //
    // The number is **not** written here: the default value lives in `emuterra-fsutil`
    // (`SCHEMA_LOCK_WAIT_DEFAULT`), and `Spec::default` is `&'static str`, so the schema takes the
    // same token that `LockOptions::from_schema_defaults()` reads the number from.
    // `emuterra-secrets` must not depend on this crate (it would pull `emuterra-sshconf` into the
    // `emuterra-cli` closure), so that was the only place both consumers could read.
    i(
        "general.lock_wait_ms",
        // "5000" — the same value as in `SCHEMA_LOCK_WAIT_DEFAULT`; the comment
        // is here so that the reader of the schema sees the number without a
        // jump into another crate, and the source is still only one.
        emuterra_fsutil::SCHEMA_LOCK_WAIT_DEFAULT,
        Some(0.0),
        Some(600000.0),
        "How long \"config set\" waits for another writer before giving up; 0 = immediately.",
    ),
    i(
        "general.lock_stale_ms",
        // "30000" — the same value as in `SCHEMA_LOCK_STALE_DEFAULT`.
        emuterra_fsutil::SCHEMA_LOCK_STALE_DEFAULT,
        Some(0.0),
        Some(86400000.0),
        "Take over a lock older than this (abandoned after a process crash).",
    ),
    // ── bookmarks ────────────────────────────────────────────────────────────
    // How many rotated versions of `bookmarks.toml` are kept (`bookmarks.toml.1`
    // is the newest). The number is visible to the user (it takes up disk
    // space), so the default lives here.
    i(
        "bookmarks.backup_count",
        "5",
        Some(1.0),
        Some(64.0),
        "How many rotated versions of the bookmarks file are kept.",
    ),
    // ── export ───────────────────────────────────────────
    //
    // The seven names are **read out of `exporters::FORMAT_NAMES`**, a `const
    // fn` over `ExportFormat::ALL`, for the reason `ui.theme`'s are read out of
    // `themes.rs`: a format added to the enum and missed here would be a format
    // the dialog could not start on.
    e(
        "export.default_format",
        "emuterra",
        crate::exporters::FORMAT_NAMES,
        "The format the Export sessions dialog starts on.",
    ),
    // mRemoteNG writes the PBKDF2 iteration count into the file
    // (`KdfIterations="1000"`) and reads it back from there, so the number is
    // the file's and not a protocol constant. 1000 is mRemoteNG's own default;
    // its options dialog offers 1000 to 50 000.
    i(
        "export.mremoteng_kdf_iterations",
        "1000",
        Some(1000.0),
        Some(50000.0),
        "PBKDF2 iterations an mRemoteNG export declares and encrypts its passwords with.",
    ),
    // The shortest export passphrase a `.emtexport` accepts. The file carries
    // every password when it is asked to, and the passphrase is the only thing
    // between that file and whoever has a copy of it.
    i(
        "export.min_passphrase_len",
        "8",
        Some(1.0),
        Some(1024.0),
        "The shortest passphrase a native (.emtexport) export accepts.",
    ),
    // ── appearance ───────────────────────────────────────────────────────────
    //
    // The names and the default are **read out of `themes.rs`** (`ALL_THEME_NAMES`,
    // `DEFAULT_THEME`), not written here. They were written here, and the two lists were
    // kept in step only by a test in another crate: the doc said "theme name from
    // themes.toml", a file that has never existed in this repository, and the window fell
    // back to the dark theme with a note in the status strip for every other value.
    // `Spec::allowed` is a `&'static [&'static str]` and `SPECS` is a `const`, so the list
    // cannot be assembled at run time — hence the `const fn` in `themes.rs` rather than a
    // second copy of the names here.
    e(
        "ui.theme",
        crate::themes::DEFAULT_THEME,
        crate::themes::ALL_THEME_NAMES,
        "The window's colour theme; the values come from the window's own theme table.",
    ),
    // The **language** of the program's words.
    //
    // The list is read out of `i18n::LANGUAGE_CHOICES` — the one list of the
    // values — for the same reason `ui.theme`'s is read out of `themes.rs`: a
    // name the schema accepts and the program does not know is a setting that
    // validates and does nothing.
    //
    // `auto` follows the **environment** (`LC_ALL`, then `LC_MESSAGES`, then
    // `LANG`), not a guess about the machine. `en` and `sr-Latn` are the two
    // catalogues that ship; the English one is the fallback of every other.
    e(
        "ui.language",
        crate::i18n::DEFAULT_LANGUAGE,
        crate::i18n::LANGUAGE_CHOICES,
        "The language of the program's words: \"auto\" follows the OS locale, the other \
         values are the languages the program comes with.",
    ),
    // Dialog windows: where a panel is shown. `auto` picks a window of its own
    // where the platform has the parent relation (Windows, X11) and the
    // in-window sheet where it does not (Wayland); `windows` and `in_window`
    // override that.
    e(
        "ui.dialog_windows",
        "auto",
        &["auto", "windows", "in_window"],
        "Where dialogs and panels are shown: \"auto\" opens a window of its own on Windows and X11 and keeps the sheet inside the window on Wayland, \"windows\" always opens a window, \"in_window\" always keeps the sheet inside the window.",
    ),
    b(
        "ui.show_help",
        "true",
        "Whether popup panels show their explanatory help text by default.",
    ),
    // The **title bar** of the window is the OS's own chrome and cannot be drawn
    // by this program, so on Windows it is darkened through
    // `DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE)` and on every other
    // platform there is nothing to do.
    //
    // `auto` follows the **theme**: a dark theme wants a dark title bar, a light
    // theme a light one, and the decision is made from the theme's `surface-0`
    // luminance rather than from a list of theme names — so a theme added later
    // is right without a second edit. `on` and `off` are the two overrides, for
    // a person whose Windows is set to a mode this program cannot see.
    e(
        "ui.dark_title_bar",
        "auto",
        &["auto", "on", "off"],
        "The window's title bar on Windows: \"auto\" follows the theme's own darkness, \
         \"on\" and \"off\" override it; no other platform has a title bar to draw.",
    ),
    // Windows high contrast. When the OS is in a high-contrast theme the
    // chrome and dialogs are drawn from the system colours (`GetSysColor`); the
    // terminal keeps the user's palette. `false` ignores the OS setting.
    b(
        "ui.follow_high_contrast",
        "true",
        "Draw the window's chrome and dialogs in the system colours when Windows high contrast is on; the terminal keeps its own palette. \"false\" ignores the operating system's setting.",
    ),
    // The **screen reader** — whether the window publishes an accessibility tree.
    //
    // `auto` and `on` are the same answer for the window and different answers for
    // the person: the adapter is made in both, and the tree is published when a
    // screen reader asks for it — so the window costs nothing until somebody is
    // listening. `off` makes **no adapter at all**, and a person who does not
    // want a screen reader does not get one.
    //
    // The **list** is the schema's own, and the window's reader parses exactly
    // these three words — a value the schema accepts and the program does not
    // know is a setting that validates and does nothing.
    e(
        "ui.screen_reader",
        "auto",
        &["auto", "on", "off"],
        "Whether the window publishes an accessibility tree: \"auto\" and \"on\" let a \
         screen reader read the window, \"off\" publishes nothing.",
    ),
    f(
        "ui.ui_scale",
        "1.0",
        Some(0.5),
        Some(4.0),
        "The whole interface's scale: the chrome's type and icons and its layout — the \
         band heights, the tree's row and indent, the sidebar's width; 1.0 is the shipped \
         size, and the window's own display factor multiplies it when the display \
         scale is followed.",
    ),
    // The **surface's** scale factor (what the display server says the window's
    // pixels are worth) multiplied by `ui.ui_scale` — and this key is the one that
    // says whether the first factor is used at all.
    //
    // `false` is for the machine whose compositor reports a scale factor the
    // person did not ask for (a 1.5 on a 100 % panel, a 2 on a 1.25 one), and for
    // the person who wants the window at the size the schema says and no more.
    b(
        "ui.dpi_aware",
        "true",
        "Follow the display's scale factor; \"false\" draws at the interface's own \
         scale alone.",
    ),
    // Which renderer the window uses. `auto` is the GPU path, and the software
    // path when the machine has no adapter at all.
    e(
        "ui.renderer",
        "auto",
        RENDERER_CHOICES,
        "Which renderer draws the window: \"auto\", \"gpu\" or \"cpu\".",
    ),
    i(
        "ui.sidebar_width",
        "320",
        Some(160.0),
        Some(1200.0),
        "The width of the session tree, in pixels.",
    ),
    e(
        "ui.display_backend",
        "auto",
        &["auto", "x11", "wayland"],
        "Which display server the window uses.",
    ),
    b("ui.status_bar", "true", "The strip at the bottom of the window with the connection, size and transfer status."),
    // **A bool and not a width**, because turning it off removes a whole entry from the tab list
    // rather than narrowing the strip — every session tab's index moves down one — which is why
    // `emuterra_ui::tabs` is written in terms of `home` instead of assuming one tab is there.
    b(
        "ui.home_tab",
        "true",
        "Show the pinned Home tab as the first tab.",
    ),
    b(
        "ui.background_activity",
        "true",
        "Show a visible mark on background tabs that receive output or finish.",
    ),
    k(
        "ui.overlay_key",
        "f12",
        "The key that shows the frame-time / input->pixel / RSS overlay."),
    // A **grammar** and not a list of values: the value is a key sequence and the
    // schema refuses anything that is not one. As a constrained enum this key held
    // **two** values, and `ctrl+shift+q` for `terminal.quit_key` was refused — a
    // *Keybindings dialog* that recorded a key would refuse every sequence a person
    // actually presses.
    //
    // The **security** property survives the widening, and it is provable rather than
    // asserted: a sequence must hold a modifier's name or be a named key, so
    // `hunter2` is neither. `no_string_setting_can_hold_a_secret` names the binding
    // keys as its **one** exception and keeps its rule for every other key.
    k(
        "ui.session_browser_key",
        "ctrl+shift+s",
        "The sequence that focuses the session browser's filter; expands a collapsed \
         sidebar first."),
    // The sidebar's **toggle**, and the chord that collapses it and brings it back.
    //
    // ## Why the default is `ctrl+shift+j` and **not** `ctrl+shift+l`
    //
    // The alternates the schema used to offer (`ctrl+shift+g` and `ctrl+shift+k`) are not
    // used here either — a person who moved the session browser to `ctrl+shift+k` must
    // not find that the sidebar toggle had taken it.
    //
    // Two features that may be given one chord is the defect the rule above exists to
    // prevent, so the third alternate is `ctrl+alt+j` instead.
    //
    // A **grammar** and not a list of values — the reason `ui.session_browser_key` above
    // is one. A person whose shell already takes `Ctrl+Shift+J` has **every** sequence to
    // move to.
    k(
        "ui.sidebar_toggle_key",
        "ctrl+shift+j",
        "The sequence that collapses the sidebar and brings it back (View → Show sidebar)."),
    // How long the pointer has to rest on the sidebar's edge before its tooltip
    // appears.
    //
    // A **delay** and not "at once", because a tooltip that appears the moment the
    // pointer crosses the edge is a tooltip a person reads on the way past — and the
    // edge is a 6 px strip that the pointer crosses on its way to the terminal.
    //
    // `0` means "at once", which is a legitimate choice for a person who wants the
    // hint and does not mind it appearing under the pointer.
    i(
        "ui.tooltip_delay_ms",
        "500",
        Some(0.0),
        Some(5_000.0),
        "How long the pointer rests on the sidebar's edge before its tooltip appears; 0 shows it at once.",
    ),
    // A **grammar** and not a list of values — the reason `ui.session_browser_key` above
    // is one. A person whose shell already takes `Ctrl+Shift+F` has **every** sequence to
    // move to.
    k(
        "ui.search_key",
        "ctrl+shift+f",
        "The sequence that opens the scrollback search."),
    // The gap is the table's, not an exemption.
    k(
        "ui.help_key",
        "f1",
        "The key that opens the help panel; \"Esc\" closes it."),
    // ## Why `Ctrl+Shift+P` and **not** `Ctrl+P`
    //
    // A terminal that takes it removes a command from the line a person is halfway
    // through typing — the same reason `terminal.close_tab_key` left `Ctrl+W`, and
    // the same reason the plan writes the reason down rather than the chord.
    //
    // A **grammar** and not a list of values — the reason `ui.help_key` above is
    // one.
    k(
        "ui.quick_connect_key",
        "ctrl+shift+p",
        "The sequence that gives the sidebar's search box the keyboard."),
    // A **grammar** and not a list of values — the reason
    // `ui.quick_connect_key` above is one. A person whose shell already takes
    // `Ctrl+Shift+X` has **every** sequence to move to.
    k(
        "ui.parallel_key",
        "ctrl+shift+x",
        "The sequence that opens the parallel-execution dialog (Tools → Run on many \
         hosts…)."),
    // A **grammar** and not a list of values — the reason
    // `ui.quick_connect_key` above is one. A person whose shell already takes
    // `Ctrl+Shift+U` has **every** sequence to move to.
    k(
        "ui.tunnels_key",
        "ctrl+shift+u",
        "The sequence that opens the tunnels panel (Tools → Tunnels…)."),
    // The **command palette**. `Ctrl+Shift+P` is quick connect's and
    // `Ctrl+Shift+Space` is copy mode's, so the default is `Ctrl+Shift+Y`, which
    // no other default or plan table uses.
    k(
        "ui.command_palette_key",
        "ctrl+shift+y",
        "The sequence that opens the command palette (every built action, searchable)."),
    k(
        "ui.reload_ssh_config_key",
        "ctrl+shift+r",
        "The sequence that reads the ssh config and the bookmarks again and refreshes the sidebar."),
    // **Bare function keys belong to the program in the terminal**. Measured on this
    // machine and again: `mc` uses `F1`–`F10` (`man -P cat mc`), `htop` binds `F6`
    // (the sort column) and `F10` (quit) (`man -P cat htop`), `less` and `tmux` bind
    // neither (`tmux -f /dev/null list-keys -T prefix` and `-T root` have no
    // `F6`/`F10` row), and **`vim` binds neither either** — `:map <C-F6>`, `:map!
    // <C-F6>`, `:map <C-F10>` and `:map! <C-F10>` all answer *No mapping found*
    // under a real terminal. So none of the five binds a **Ctrl-modified** `F6` or
    // `F10`, and the three new keys carry the modifier: `ctrl+f10` for the menu bar,
    // `ctrl+f6` and `ctrl+shift+f6` for the focus regions.
    //
    // A **grammar** and not a list of values, for the reason `ui.tunnels_key` above
    // is one: a person whose program or desktop already takes one of them has
    // **every** sequence to move to.
    k(
        "ui.menu_bar_key",
        "ctrl+f10",
        "The sequence that opens the menu bar with its first enabled row highlighted.",
    ),
    k(
        "ui.focus_region_key",
        "ctrl+f6",
        "The sequence that moves the keyboard to the next focus region — Terminal, \
         Tree, Tabs.",
    ),
    k(
        "ui.focus_region_back_key",
        "ctrl+shift+f6",
        "The sequence that moves the keyboard to the previous focus region.",
    ),
    // How many rows one search reads — the **newest** `n`.
    //
    // `ui.search_max_rows` is the most rows a single `Enter` may read, and a match older
    // than that is not found — which the status strip says out loud rather than letting "no
    // match" stand for a search that never read the oldest lines.
    //
    // `0` — **the whole scrollback**: the default used to be 5000
    // and a line older than that was "no match" in a 50 000-line history. The engine reads
    // 50 000 lines in well under a second, so the bound is now a limit a person sets when a
    // very long history makes a search slow.
    i(
        "ui.search_max_rows",
        "0",
        Some(0.0),
        Some(1_000_000_000.0),
        "Search the newest rows only. 0 searches all history.",
    ),
    // Whether the scrollback search's pattern is a **regular expression**.
    //
    // **Off** by default, and the reason is the same as the one the old row-level
    // search gave: a pattern syntax is a switch, and a switch nobody asked for turns
    // a search for `1.2` into a search for something else. The bar shows the switch
    // (`.*`), so a person can see which of the two they are getting.
    b(
        "ui.search_regex",
        "false",
        "Whether the scrollback search's pattern is a regular expression.",
    ),
    // Whether the scrollback search is **case sensitive**.
    //
    // **Off** by default, because a shell prints `ERROR` and a person searches for
    // `error`. The bar shows the switch (`Aa`).
    b(
        "ui.search_case_sensitive",
        "false",
        "Whether the scrollback search is case sensitive.",
    ),
    // How many rows **one frame** of the scrollback search reads.
    //
    // The search reads the history in slices, and the slice is a frame: a step
    // that reads a thousand rows fits in a frame, so a history of a hundred
    // thousand lines is read over a hundred frames instead of freezing the window
    // for the length of the history.
    i(
        "ui.search_block_rows",
        "1000",
        Some(1.0),
        Some(1_000_000.0),
        "How many rows one frame of the scrollback search reads.",
    ),
    // How many rows the sidebar's **filter** builds.
    //
    // The filter is **not** bounded by this key on its own — `filter_rows` is a free
    // function with no settings, the shape the features block requires — so what the
    // bound is for is the window: this is how many rows the sidebar will draw after a
    // filter, and a person with a config that large can lower it so the tree stays
    // readable.
    //
    // `200` is roughly a tall window's worth of rows, which is what makes the bound
    // visible at all: above it, the tree scrolls and the count beside the folder says so.
    i(
        "ui.filter_max_rows",
        "200",
        Some(1.0),
        Some(100_000.0),
        "How many rows the session tree draws after a filter; the rest are counted, not \
         hidden (\"emt hosts\" still lists every host).",
    ),
    // Two keys and not one because a side-by-side split is bounded by columns and a
    // stacked one by rows, and a single number would let a vertical split ask for eight
    // columns.
    //
    // `20` columns is about 190 px of Cascadia Mono at the default size — enough for a
    // prompt and a path — and `4` rows is a header, three lines of output and a prompt.
    // Below them the split is **refused**, not clamped: a window that silently made the
    // half smaller than the person asked for would leave a shell nobody can read.
    i(
        "ui.split_min_cols",
        "20",
        Some(4.0),
        Some(400.0),
        "How many columns the smaller half of a side-by-side split may have; the split is refused below this.",
    ),
    i(
        "ui.split_min_rows",
        "4",
        Some(1.0),
        Some(200.0),
        "How many rows the smaller half of a stacked split may have; the split is refused below this.",
    ),
    // How long the window waits after a **structural change** before it writes the
    // layout file.
    //
    // The write is on every change and **debounced**, because a drag of a divider
    // is a change a frame at a time and a file written a hundred times a second
    // is a file that wears the disk down for nothing. The number is the **quiet
    // time** after the last change, so a person who keeps cutting panes has one
    // write at the end and not one per cut.
    //
    // A second is the schema's own default: a `kill -9` a moment after a cut
    // should still find the cut in the file, and a second is short enough for
    // that while being long enough to be one write for a burst of changes.
    i(
        "ui.layout_save_debounce_ms",
        "1000",
        Some(100.0),
        Some(60000.0),
        "How long the window waits after a change before it writes the layout file.",
    ),
    // How many items a panel's **list row** shows at once.
    //
    // A list is the one row kind that is **taller than one line**: it draws this
    // many items, one per line, and the panel's geometry counts them as lines and
    // not as rows. The number is a **default** and not a rule — a person who wants
    // a shorter list sets it and the row obeys — and the row that is built carries
    // the number it was given, so the painter and the panel cannot disagree about
    // how many items are on the screen.
    //
    // `8` is eight lines of a list, which is a list a person can read at a glance
    // and a panel that still fits a 639 px window with a row of text above it.
    i(
        "ui.dialog_list_rows",
        "8",
        Some(1.0),
        Some(100.0),
        "How many items a list row of a panel shows at once; the rest are reached with \
         the arrow keys.",
    ),
    // How long a **transient** message stays on the bottom bar — a zoom's new size, a "the font
    // is already at its 48 pt limit", a font fallback. The other notes are the ones an event
    // causes and the next event replaces, and they have no expiry; this is the lifetime of the
    // ones a person only needs once, so that the bar is not carrying last minute's zoom into the
    // next thing they do.
    //
    // `0` is a real answer (never expires), not an off switch for the note itself.
    i(
        "ui.note_ms",
        "1500",
        Some(0.0),
        Some(10000.0),
        "How long a transient message (a zoom, a refusal, a fallback) stays on the bottom \
         bar, in ms; 0 = until the next message.",
    ),
    i(
        "ui.rss_log_seconds",
        "60",
        Some(0.0),
        Some(3600.0),
        "How often RSS is written to the log; 0 turns the sampler off.",
    ),
    b("ui.animations", "false", "Whether the window plays short animations. The system's \"reduce motion\" setting always turns them off."),
    i(
        "ui.animation_ms",
        "150",
        Some(0.0),
        Some(2000.0),
        "How long interface transitions such as panel slides take, in milliseconds; 0 turns them off.",
    ),
    b("ui.confirm_quit", "true", "Whether the window asks before it closes."),
    b(
        "ui.show_unsupported_algo_banner",
        "true",
        "Whether the window warns that a host offers only legacy algorithms.",
    ),
    i(
        "ui.spacing_unit",
        "4",
        Some(2.0),
        Some(16.0),
        "The size of the window's spacing grid, in pixels.",
    ),
    e(
        "ui.density",
        "comfortable",
        &["comfortable", "compact", "dense"],
        "Changes the padding and the row height.",
    ),
    // Each of these existed as a **sentence in the plan** and nowhere else:
    // `ui.density` and `ui.spacing_unit` were in the schema with no implementation
    // reading them, and the type scale, the weights and the focus ring were not in the
    // schema at all.
    l(
        "ui.type_scale",
        r#"["11", "13", "15"]"#,
        "Three chrome text sizes in pt, small to large.",
    ),
    l(
        "ui.font_weights",
        r#"["400", "600"]"#,
        "Two chrome font weights; only the largest type step is bold.",
    ),
    b(
        "ui.focus_ring",
        "true",
        "Always-visible focus ring.",
    ),
    i(
        "ui.focus_ring_px",
        "2",
        Some(1.0),
        Some(8.0),
        "The width of the focus ring, in pixels.",
    ),
    i(
        "ui.border_units",
        "1",
        Some(1.0),
        Some(4.0),
        "Panel border width, in spacing units.",
    ),
    // `6` is the unified design system's radius for a **control**, and it is on the
    // 4 px grid; `0` is a window with square corners, which is a thing a person may
    // want on a machine whose driver makes a 1 px ramp visible at every edge.
    i(
        "ui.corner_radius",
        "6",
        Some(0.0),
        Some(16.0),
        "Corner radius in px for rounded chrome surfaces; 0 = square corners.",
    ),
    i(
        "ui.double_click_ms",
        "400",
        Some(100.0),
        Some(2000.0),
        "The window in which two clicks on the same target are one gesture.",
    ),
    // Four keys and not one, because the four are not the same picture: a toolbar
    // button sits in a 52 px band with a **16 px icon over a 10 px label**, a tree row
    // is 20 px tall and has 16 inside it, and a side tab is a 28 px-wide strip with a
    // 20 px icon in it. One key would make the tree's icons as big as the toolbar's,
    // and the toolbar's buttons would overflow their own labels.
    //
    // The toolbar's 64/32 pair became 52/26, and the icon became **16** with the
    // label's own `10` (F1): the owner read the twelve buttons as about a fifth too
    // large, and a classic toolbar is a 16 px icon over a one-line label. The range
    // still lets a person put 26 back, and 16 is that range's own lower bound rather
    // than a narrower one.
    //
    // The label's size is a **pixel** size and not points, like every other size in
    // this group: `ui.chrome_font_pt` is the one key in points, because it is the
    // window's type size and the menu, tabs and status strip all share it. The toolbar
    // label is the icon's companion, and a companion measured in points would change
    // shape with `terminal.px_per_pt`.
    //
    // Every one of them is multiplied by `ui.ui_scale` at the point of use, like
    // `ui.chrome_font_pt` and `ui.corner_radius`: an icon that does not scale with the
    // window is an icon that is 20 px on a 150 % display and 32 px on a 70 % one, while
    // the toolbar's own height would not move.
    i(
        "ui.toolbar_icon_px",
        "20",
        Some(16.0),
        Some(64.0),
        "Edge of a toolbar button's icon in px, before the interface's scale.",
    ),
    // The range is 8..16, and both ends are a judgement about the pair rather than a
    // measurement. 16 is the icon's own default: a label larger than the mark above it
    // reads as a heading. 8 is the smallest line still worth calling a label beside a
    // 16 px icon — the range exists so a person can choose inside it, not so that 8 is
    // recommended.
    i(
        "ui.toolbar_label_px",
        "12",
        Some(8.0),
        Some(16.0),
        "Size of a toolbar button's label in px, before the interface's scale.",
    ),
    // The **tree row's** icon.
    //
    // The rule the round measured: a picture must not read **smaller** than the row
    // text's **cap height × 1.3**. The chrome type is 9 pt (12 px at 96 dpi) and
    // Inter's cap height is 0.727 em, so the cap is **8.7 px** and the floor is **11.3
    // px** — and 16 px is well above it, in every density (the dense row is 12 px, and
    // the picture is clamped to the row, which is still above the floor). So the
    // number **stays 16**, and it is the number a tab and a field wear. The tree's own
    // picture has its own key (`ui.tree_icon_px`), so this doc no longer claims the
    // tree.
    i(
        "ui.small_icon_px",
        "16",
        Some(12.0),
        Some(32.0),
        "Edge of an icon in a tab or a field, in px, before the interface's scale.",
    ),
    // The **session tree row's** icon.
    //
    // It used to borrow `ui.small_icon_px` (16 px), which is shared with the tabs and
    // the fields: raising it there would have moved the tab strip and every field's
    // picture too, so the tree has a key of its own. **18 px** is the tree's own
    // number, and the picture is still clamped to the row (`ui.tree_row_height`, 20 px
    // in the comfortable density), so a bigger setting never paints over the
    // neighbouring rows.
    i(
        "ui.tree_icon_px",
        "18",
        Some(12.0),
        Some(32.0),
        "Edge of an icon in a session tree row, in px, before the interface's scale.",
    ),
    // The **side-tab strip's** icon.
    //
    // The icon is now **18 px** — the tree row's mark and a half — and `ui.side_tab_width` (32
    // px) leaves it **7 px of air on each side**, so the mark sits in its slot instead of
    // filling it.
    //
    // The range still starts at 12: a person who wants the old, small strip can set
    // it, and the range is not the recommendation.
    i(
        "ui.side_tab_icon_px",
        "18",
        Some(12.0),
        Some(32.0),
        "Edge of an icon in the sidebar's side-tab strip, in px, before the \
         interface's scale.",
    ),
    // The strip of side tabs at `x = 0`, and the splitter that will let a person drag
    // the sidebar's edge.
    //
    // `ui.side_tab_width` has a **zero** in its range on purpose and it is the one key
    // here whose zero means something specific: `0` hides the strip. A strip of zero
    // width is a strip with no icons in it, and the window's left column is then the
    // sidebar's — which is what somebody who wants the tree full-height and full-width
    // asks for. Every other height in this table treats 0 as "hide this band" too, but
    // for a band that already has a name. The strip is **32 px** wide: the icon (18 px)
    // and **7 px of air on each side**, so a mark never touches the strip's edge and
    // never touches the next tab's mark. The slot is a **square of the strip's width**,
    // so the row pitch grows with it and the four icons keep their air between them.
    //
    // The **zero** still hides the strip, and it is still the one key here whose zero
    // means something specific.
    i(
        "ui.side_tab_width",
        "32",
        Some(0.0),
        Some(64.0),
        "Width of the side-tab strip at the left edge in px; 0 hides the strip; 32 is the folded default.",
    ),
    // The **hit** zone of the splitter, not the line that is drawn: 6 px is half a
    // spacing unit either side of the edge, which is about the smallest distance a
    // pointer can be placed and still be said to be *on* something.
    i(
        "ui.splitter_hit_px",
        "6",
        Some(2.0),
        Some(16.0),
        "Width of the sidebar splitter's hit zone in px, centred on the edge.",
    ),
    // The width of **both** scrollbars — the session tree's and the terminal's. The
    // **drawn** width is this, clamped to the terminal's padding, so a bar cannot grow
    // into the grid's last column.
    //
    // The range starts at 2 rather than 1 because this is a **hit target** as well as a
    // picture — it is the same reasoning as `ui.splitter_hit_px` above, and the same
    // answer to the same question.
    i(
        "ui.scrollbar_width",
        "6",
        Some(2.0),
        Some(16.0),
        "Width of a scrollbar in px; the terminal's is clamped to the terminal's own \
         padding.",
    ),
    // A fraction rather than a second pixel bound because `ui.sidebar_width`'s own maximum
    // (1200) is a statement about a screen nobody has: the limit that matters is "how much
    // of *this* window may the sidebar take", and that is a ratio. It is the **only** thing
    // that stops a dragged sidebar from eating the terminal down to one column.
    f(
        "ui.sidebar_max_fraction",
        "0.6",
        Some(0.2),
        Some(0.9),
        "The widest the sidebar may be dragged, as a share of the window width (0.1 to 0.9).",
    ),
    // Whether the sidebar is **collapsed** — a bool and not a width of zero, because
    // "closed" and "0 px wide" are different states: 0 px is a width the schema's own
    // minimum (160) forbids, and the width the sidebar comes back to is exactly what
    // `ui.sidebar_width` still holds.
    //
    // Persisted the same way as the width, through `Settings::update` — the call
    // `emt config set` makes — so a window that closed the sidebar comes back closed.
    b(
        "ui.sidebar_collapsed",
        "false",
        "Collapse the sidebar to nothing; the side-tab strip stays.",
    ),
    // Whether the sidebar collapses **by itself** when the window is narrow. Below
    // the design's working width the window does it for them, and brings the sidebar
    // back at the width they left when the window grows past it again. A hand-open
    // while narrow is kept until the window crosses the threshold again — the auto
    // rule never fights the person.
    //
    // A **switch**, not a width: the threshold is the forms-and-dialogs design's own
    // working width, a constant beside the rule that reads this key, and the width to
    // come back to is what `ui.sidebar_width` already holds.
    b(
        "ui.sidebar_auto_collapse",
        "true",
        "Collapse the sidebar by itself when the window is narrow, and restore the \
         width you left when it grows back.",
    ),
    // What the sidebar **lists**.
    //
    // The sidebar showed every host of `~/.ssh/config`. So the default is
    // `bookmarks`: the sidebar lists the hosts the person chose, and Quick
    // connect still opens any config alias, so nothing becomes unreachable.
    //
    // `bookmarks+config` is the tree, one line away, so the change is reversible
    // without a new build.
    //
    // The two names are read out of `hosts::SidebarSource::ALL` — the **one**
    // list, so a name cannot be added to the schema and missed in the code (the
    // fault `themes::ALL_THEME_NAMES` exists to prevent).
    e(
        "ui.sidebar_source",
        "bookmarks",
        crate::hosts::SidebarSource::ALL,
        "What the sidebar lists: the bookmarks you chose, or the bookmarks and \
         every host of ~/.ssh/config.",
    ),
    // How the sidebar **orders** its rows.
    //
    // `manual` is the person's own order: the bookmark file's order for hosts
    // and the `[[folder]]` entries' order for folders, written by drag and
    // drop and by `emt bookmark mv` / `emt folder mv --before`.
    // The other three are views; nothing is written for them. The names are
    // read out of `tree_order::TreeSort::ALL`, the one list.
    e(
        "ui.sidebar_sort",
        "manual",
        crate::tree_order::TreeSort::ALL,
        "Manual | name | name-desc | host — how the sidebar orders hosts and \
         folders: your own order (drag and drop), by name A–Z or Z–A (natural, \
         case-insensitive), or hosts by host name.",
    ),
    // Whether a folder's sub-folders are listed **above** its hosts, in
    // every order.
    b(
        "ui.sidebar_folders_first",
        "true",
        "List a folder's sub-folders above its hosts in the sidebar.",
    ),
    // How the sidebar's filter matches.
    //
    // `fuzzy` is a **subsequence** of the alias, scored by contiguous runs and
    // a word-start bonus — `wb1` finds `web-1`. `substring` is the rule: a
    // case-insensitive substring of the alias.
    //
    // The two names are read out of `filter::FilterMode::ALL` — the **one**
    // list, so a name cannot be added to the schema and missed in the code.
    e(
        "ui.sidebar_filter_mode",
        "substring",
        crate::filter::FilterMode::ALL,
        "Fuzzy | substring — how the sidebar's search matches: \"substring\" is a \
         case-insensitive substring of the name or of the host address; \"fuzzy\" \
         also accepts a subsequence of the name, scored by contiguous runs and a \
         word-start bonus.",
    ),
    // Whether the one-time offer — *"Import the N hosts the sidebar showed
    // before?"* — has already been made.
    //
    // **A setting and not a flag in the window**, because the window is closed
    // and opened again: a flag lives in the process and the offer has to be made
    // **once**, across starts. The window writes it through `Settings::update`,
    // the same locked write `emt config set` makes, so the CLI and the
    // window cannot lose each other's change.
    //
    // `false` is the default, so a person who never had a config full of hosts
    // is never asked.
    b(
        "ui.sidebar_import_offered",
        "false",
        "Whether the one-time offer to import the hosts the sidebar used to show \
         has been made; the window writes it so the offer is made once.",
    ),
    // Whether the **first-run steps** on the Home tab have been dealt with.
    //
    // **A setting and not a flag in the window**, for the reason
    // `ui.sidebar_import_offered` is one: the window is closed and opened
    // again, and the steps have to be gone **across starts**. The window
    // writes it through `Settings::update`, the same locked write
    // `emt config set` makes.
    //
    // `false` is the default, so a person who has never run this build is
    // shown the three steps — import the hosts, choose the font size, and see
    // where the settings live — exactly once.
    b("ui.onboarding_started", "false", "Whether the optional first-run guide was started."),
    b("ui.onboarding_do_not_show", "false", "Whether the optional first-run guide is hidden automatically."),
    b("ui.onboarding_import_hosts_done", "false", "Whether the import-hosts first-run step was completed or skipped."),
    b("ui.onboarding_connect_done", "false", "Whether the connect first-run step was completed or skipped."),
    b("ui.onboarding_find_files_done", "false", "Whether the SFTP first-run step was completed or skipped."),
    b("ui.recent_connections", "true", "Whether recent connections appear on the Home page."),
    // How long the host panel's **Show** button shows the password before it
    // masks itself again.
    //
    // The range is `1..=300`: under a second is not a reveal anybody can
    // read, and over five minutes is not a reveal.
    i(
        "ui.password_reveal_s",
        "30",
        Some(1.0),
        Some(300.0),
        "How long the host panel shows a saved password before it masks it again. The \
         password is never copied by showing it — only the Copy button does that.",
    ),
    // "All distances are multiples of 4 px (`ui.spacing_unit`)".
    //
    // These four were 22, 22, 26 and 18. So 22 -> 24, 26 -> 28, 18 -> 20, and the window
    // is 8 px shorter than the screenshot in total.
    //
    // **The screenshot is the starting point, not the rule.** Where
    // a measured number and a written rule disagree, the rule is what the tree is
    // checked against — `tests/theme_contrast.rs::every_distance_is_a_whole_number_of_
    // spacing_units` is the test that made this change necessary.
];
