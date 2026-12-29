use super::*;

// There are **no `DEFAULT_*` constants in this file**, and that is the point.
//
// `ChromeConfig::from_settings` used to carry sixteen of them — `DEFAULT_SPACING_UNIT`,
// `DEFAULT_TREE_ROW_HEIGHT`, `DEFAULT_SIDE_TAB_WIDTH`, `DEFAULT_SCROLLBAR_W` and a dozen
// more — each the second copy of a value whose only home is
// `crates/emuterra-session/src/defaults/`. Their doc comments explained, at length, why a
// `const` "cannot ask the schema". That was true and irrelevant: a `ChromeConfig` is
// built from a `&Settings`, so a fallback that asks the schema costs a lookup in a table
// of 296 rows.
//
// What they cost instead was measured, and it was not theoretical: **four band heights
// were already wrong.** `ui.menu_bar_height` is `24` in the schema and the constant said
// `22`; `ui.quick_connect_height` `24` vs `22`; `ui.tab_bar_height` `28` vs `26`;
// `ui.status_bar_height` `20` vs `18`. A window built without a settings file therefore
// drew a content area **8 px shorter** than the schema describes, and every layout test
// in this crate passed — because every layout test in this crate builds a `ChromeConfig`
// **from the constants**.
//
// So every one of them is now `Settings::*_or_default("the.key")`, which asks `SPECS`.
// The one constant that remains is `UNRESOLVED` below, and it is not a setting.

/// The last link of the role chain, reached only when the **built-in theme table** holds
/// something `hex_to_rgba` cannot read.
///
/// A `const` and not an inline `[0.0, 0.0, 0.0, 1.0]`, for two reasons. It names itself,
/// so a reader can see what it is without counting arguments; and it lets
/// `tests/theme_contrast.rs::every_painter_holds_no_raw_colours` be a **strict** rule — "no
/// four float literals inline" — instead of the fuzzy one it had to be while this value was
/// written at the call site. That fuzzy rule missed the `[1.0, 1.0, 1.0, 1.0]` literals it
/// exists to catch: putting the literals in a named constant is what makes the strict rule
/// possible.
pub(super) const UNRESOLVED: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Everything the window's shape is made of, read from the schema.
#[derive(Debug, Clone, PartialEq)]
pub struct ChromeConfig {
    /// The **scale this chrome was built at** — `ui.ui_scale` × the window's own factor ×
    /// the interface's runtime zoom.
    ///
    /// ## Why the layout is scaled and not only the type
    ///
    /// The interface's zoom is a zoom of the **whole** interface: at 1.33× the menu bar, the
    /// toolbar, the quick-connect row, the tab bar, the status strip and the tree's rows grow
    /// with their labels, because grown type drawn into a band that did not grow is text that
    /// clips. So every band height, [`Self::tree_row_height`], [`Self::tree_indent`],
    /// [`Self::sidebar_width`] and the sidebar's drag bounds are multiplied by this number in
    /// [`ChromeConfig::build`] — **one** multiplier, applied where each value is read, and no
    /// second factor in the layout.
    ///
    /// `ui.ui_scale` therefore scales the layout as well as the type, which is the consistent
    /// reading of a setting named "the interface's scale".
    ///
    /// ## The unit conversion for a write-back
    ///
    /// A dragged sidebar's width is in **drawn pixels** and `ui.sidebar_width` is the
    /// setting: the window divides by this number when it writes the drag's result, so a
    /// drag at 2× persists the width the person set and not twice it.
    pub scale: f32,
    pub menu_bar_height: f32,
    pub toolbar_height: f32,
    pub quick_connect_height: f32,
    pub tab_bar_height: f32,
    /// The status strip's height in pixels — `ui.status_bar_height`.
    ///
    /// The height a person asked for, and **not** whether the strip is shown:
    /// [`Self::status_bar`] is the switch, and a false switch gives the band no
    /// height in [`layout`] without rewriting this number. Keeping the two
    /// apart is what lets the strip come back at the height it had.
    pub status_bar_height: f32,
    /// Whether the status strip is shown — `ui.status_bar`.
    ///
    /// ## This was the key nobody read
    ///
    /// The layout honoured `ui.status_bar_height` (`0` hides the band) and
    /// never looked at the switch. It is read by [`ChromeConfig::build`] from
    /// the schema like every other value — there is **no second default** in
    /// the layout, because `false` here is the only place the window decides.
    pub status_bar: bool,
    /// Whether closing the window asks first (`ui.confirm_quit`).
    pub confirm_quit: bool,
    /// Whether the status strip shows negotiated legacy algorithms.
    pub show_unsupported_algo_banner: bool,
    pub tree_row_height: f32,
    /// Maximum visible rows in the session tree; zero uses the available sidebar height.
    pub tree_visible_rows: usize,
    /// Maximum rows retained by the session tree filter.
    pub filter_max_rows: usize,
    /// The **vertical distance between two neighbouring rows** of the lists that
    /// share the tree's row metric — the tree, the sidebar's panels, the Files
    /// page, the quick-connect hits.
    ///
    /// It equals [`Self::tree_row_height`] in every density **except**
    /// `comfortable`, where it adds the density's own row gap
    /// ([`Density::gap_px`]) — one spacing unit, four pixels.
    ///
    /// ## Why
    ///
    /// A target shorter than 24 px is conformant when a 24-pixel circle centred
    /// on it misses every other target; stacked rows touch, so the exception
    /// cannot apply to them. The bands stay the row's own height, so nothing
    /// else about the row moves.
    pub tree_row_pitch: f32,
    pub tree_indent: f32,
    /// The sidebar's width in pixels — `ui.sidebar_width`.
    ///
    /// The **requested** width, not the drawn one: [`layout`] bounds it by
    /// [`Self::sidebar_max_fraction`] and then by its own "the sidebar gives way before the
    /// grid does" rule, and a collapsed sidebar is drawn at zero whatever this says.
    /// Keeping the request and the result apart is what lets a collapsed sidebar come back
    /// at exactly the width it had.
    pub sidebar_width: f32,
    /// The narrowest the sidebar may be dragged — the schema's own minimum for
    /// `ui.sidebar_width` (`160`).
    ///
    /// A `const` in this file would be a second number that changes when the schema's
    /// range changes and nobody looks here.
    pub sidebar_width_min: f32,
    /// The widest, from the same spec — `1200`.
    pub sidebar_width_max: f32,
    /// The largest **share of the window** the sidebar may take —
    /// `ui.sidebar_max_fraction`.
    ///
    /// ## What this replaced
    ///
    /// The number is now a key; the comment is now a field doc.
    ///
    /// ## Why a fraction and not a second pixel bound
    ///
    /// Because `ui.sidebar_width`'s maximum of 1200 is a statement about a screen nobody
    /// has. What matters while an edge is being dragged is "how much of **this** window may
    /// the sidebar take", and that is a ratio — and it is the only thing standing between a
    /// dragged sidebar and a terminal of one column.
    pub sidebar_max_fraction: f32,
    /// Whether the sidebar is collapsed — `ui.sidebar_collapsed`.
    ///
    /// A **bool and not a width of zero**, because `ui.sidebar_width`'s schema minimum is
    /// 160: "closed" is a state the schema would refuse to store as a width, and it is a
    /// state that has to survive the window closing. The side-tab strip stays either way —
    /// that is the whole of what makes the collapse recoverable without the mouse.
    pub sidebar_collapsed: bool,
    /// Whether the sidebar collapses **by itself** when the window is narrow —
    /// `ui.sidebar_auto_collapse`.
    ///
    /// The switch only; the threshold is the design's working width, a constant beside
    /// the rule that reads this, and the width to restore is what `ui.sidebar_width`
    /// holds. The window's own resize logic is what acts on it, not the layout.
    pub sidebar_auto_collapse: bool,
    /// Whether the tree's rows carry their **badges** — `ui.tree_badges`.
    ///
    /// A **bool and not a number**, because "no badges" and "one badge" are two
    /// different states, and a maximum of zero would have to mean the same thing as
    /// the switch being off.
    pub tree_badges: bool,
    /// How many badges one row **draws** — `ui.tree_badges_max`.
    ///
    /// The rest are summarised as `+N`, so a row with seven facts still fits in a
    /// 320 px sidebar.
    pub tree_badges_max: usize,
    /// The margin around the grid, in physical pixels — `terminal.padding_px`.
    ///
    /// Applied by [`layout`] to the **terminal band**, not drawn by the painter.
    /// That is the whole point of it: the band is what the grid's origin and the
    /// grid's size are both computed from, so an inset there moves the text off
    /// the chrome and shrinks the grid in one place. A painter that drew an empty
    /// rectangle would move nothing, and the first character would still touch the
    /// tab bar.
    pub terminal_padding: f32,
    /// Chrome text in **physical pixels** — the unit the painter works in.
    pub font_px: f32,
    /// Device pixels per point — `terminal.px_per_pt` (96/72 at 100 %).
    ///
    /// ## Why the config carries the conversion
    ///
    /// [`crate::type_scale::TypeScale`] states the three levels in **points**
    /// (`emuterra_session::design::TYPE_SCALE`), and a painter draws in pixels. The
    /// conversion is the same one [`Self::font_px`] is built with, and reading the key
    /// here — rather than inside the type-scale module — keeps the schema read in one
    /// place: a painter never asks `Settings` anything.
    pub px_per_pt: f32,
    /// The three chrome text sizes in points, small to large — `ui.type_scale`, or
    /// [`emuterra_session::design::TYPE_SCALE`] when the setting is invalid.
    /// [`crate::type_scale::TypeScale::from_chrome`] converts these to pixels.
    pub type_scale_pt: [f32; 3],

    /// The fourteen semantic roles of `emuterra_session::themes::Role`, **plus** the
    /// border.
    ///
    /// ## Why these and not sixteen per-element colours
    ///
    /// "**No** raw colours in the code — only semantic roles". What was here before was
    /// sixteen fields named after the elements that use them, each with its own hex
    /// default in `defaults.rs`, which is the rule written backwards: the element knows
    /// its colour, and a theme cannot change what it does not know about.
    ///
    /// The mapping, which is the whole of the change:
    ///
    /// | was | is |
    /// |-----|-----|
    /// | `chrome_bg`, `toolbar_bg`, `tab_inactive_bg` | `surface_2` |
    /// | `menu_bar_bg`, `quick_connect_bg`, `status_bar_bg` | `surface_3` |
    /// | `sidebar_bg` | `surface_1` |
    /// | `tab_bar_bg` | `surface_0` |
    /// | `tab_active_bg` | `sunken` |
    /// | `status_date_bg` | `accent_muted` |
    /// | `status_time_bg` | `success` |
    /// | `status_path_bg` | `warning` |
    /// | `text_primary`, `text_muted`, `text_on_accent`, `accent` | themselves |
    ///
    /// Three fields became one on purpose. "The toolbar's background" and "an inactive
    /// tab's background" were the same colour by coincidence, and a theme that wanted them
    /// apart had no way to say so — which is the inverse of the problem, and the reason
    /// the roles are the unit rather than the elements.
    pub surface_0: [f32; 4],
    pub surface_1: [f32; 4],
    pub surface_2: [f32; 4],
    pub surface_3: [f32; 4],
    pub sunken: [f32; 4],
    /// The **dim** — `Role::Scrim`, in the same linear RGBA as the fourteen above, with
    /// the theme's own **alpha** in the fourth channel.
    ///
    /// ## Why this is translucent and not another opaque role
    ///
    /// The measurement is in `crates/emuterra-termgpu/tests/chrome_alpha.rs`: a
    /// half-alpha white rectangle over a backdrop of `0.06` reads back `135`, and `0.5
    /// × 1.0 + 0.5 × 0.06 = 0.53` is `135` in 8 bits.
    ///
    /// ## Why the alpha is in the fourth channel and not a separate field
    ///
    /// Because every other role here is opaque and the painter's own type says so:
    /// one `[f32; 4]` per role, and the alpha is what the draw path already reads.
    /// A separate `scrim_alpha: f32` beside it would be a second answer to "how
    /// strong is the veil", and the two could disagree.
    pub scrim: [f32; 4],
    /// The **terminal's** background, from `terminal.background` — the well the
    /// grid sits in.
    ///
    /// A field of its own and not `sunken`, and the difference was measured in a
    /// Windows capture: the chrome filled the whole terminal band with
    /// `cfg.sunken` (`#0c0c0c`), so `RenderMetrics::background`.
    ///
    /// `sunken` stays for what its own role means: an active tab and the quick-
    /// connect field are **holes in the chrome**, and they are not the terminal.
    pub terminal_background: [f32; 4],
    pub border: [f32; 4],
    pub accent: [f32; 4],
    pub accent_muted: [f32; 4],
    pub success: [f32; 4],
    /// `warning` — back since: the folder checklist's **running** row is
    /// drawn in it (and `danger` is its **failed** row, `success` its
    /// **done** one). The role is audited as text on the panel's
    /// `surface-1` in every theme.
    pub warning: [f32; 4],
    pub danger: [f32; 4],
    pub text_primary: [f32; 4],
    pub text_muted: [f32; 4],
    pub text_on_accent: [f32; 4],

    /// The four **per-element** background colours — `ui.quick_connect_bg`,
    /// `ui.tab_bar_bg`, `ui.tab_inactive_bg`, `ui.status_bar_bg`.
    ///
    /// ## Why these four are fields and not roles
    ///
    /// They are the keys the colour picker opens on that name an **element**,
    /// not a role: the quick-connect row, the tab strip, an inactive tab, the
    /// status strip.
    ///
    /// ## The rule is the roles' own rule
    ///
    /// The person's value wins **only when it differs from the schema's
    /// default** — the same reading [`ChromeConfig::from_settings`] gives the
    /// roles' legacy keys, for the same reason: a `Settings` carries a value
    /// for every key, so honouring a key that was never chosen would make the
    /// theme unreadable again. The fallback is the element's **own current
    /// colour** — the role it was drawn with before this field existed — so a
    /// window with no settings file draws exactly what it drew then.
    pub quick_connect_bg: [f32; 4],
    pub tab_bar_bg: [f32; 4],
    pub tab_inactive_bg: [f32; 4],
    pub status_bar_bg: [f32; 4],

    /// The six **icon roles**, in the same linear RGBA as the fourteen above.
    ///
    /// ## Linear, even though icons are uploaded as bytes
    ///
    /// A role is a colour and a role has one representation, or `Role::Accent` would mean
    /// one thing in a rect and another in a texture. The conversion to sRGB bytes happens
    /// once, in [`crate::icons::tint_of`], on its way into the icon texture — and that
    /// function's doc is where the reason lives.
    ///
    /// ## Six, not twenty
    ///
    /// A theme says *what an icon is for*, not which picture it wears. `icon_blue` is
    /// "a thing you connect to", and `session`, `servers` and `host` all take it, so a
    /// person who wants a different palette changes six values.
    pub icon_blue: [f32; 4],
    pub icon_green: [f32; 4],
    pub icon_amber: [f32; 4],
    pub icon_red: [f32; 4],
    pub icon_violet: [f32; 4],
    pub icon_grey: [f32; 4],

    /// Which density the layout is in, and the paddings and gaps that follow from it.
    ///
    /// Read by [`ChromeConfig::tree_pad`] and the painter's band padding rather than
    /// multiplied in by hand, so that one setting moves the whole layout.
    pub density: Density,
    /// The design: "An always-visible focus ring (a 2 px accent)". "An
    /// always-visible focus ring (a 2 px accent)".
    pub focus_ring: FocusRing,
    /// The border's width in px — `ui.border_units × ui.spacing_unit`.
    pub border_px: f32,
    /// The design's grid — `ui.spacing_unit`, in pixels, **unscaled**.
    ///
    /// Carried as a field rather than multiplied into every distance, because two of the
    /// window's measurements are only meaningful *on* the grid: the tab strip's rounded
    /// height, and the quick-connect field's height, which is derived from the face's own
    /// line box and then **rounded up to this**.
    ///
    /// Unscaled where `border_px` is scaled: it is a **grid**, and a grid that scaled with
    /// `ui.ui_scale` would put the spacing off the grid the layout was measured on.
    pub spacing_unit: f32,
    /// The corner radius in **physical pixels** — `ui.corner_radius × ui.ui_scale`.
    ///
    /// Scaled like `font_px` and the row heights rather than left at the schema's
    /// value, because a radius that does not scale with the window is a radius that is
    /// invisible at 150 % and enormous at 200 %.
    pub corner_radius: f32,

    /// Separate fields and not one, for the reason `defaults.rs` writes out next to the
    /// keys: a toolbar button, a tree row and a side tab are three different pictures,
    /// and the label under the icon is type rather than a picture. Scaled like
    /// [`Self::font_px`] for the reason that field is.
    pub toolbar_icon_px: f32,
    pub small_icon_px: f32,
    pub side_tab_icon_px: f32,
    /// The session tree's own icon edge — `ui.tree_icon_px × ui.ui_scale`.
    ///
    /// It used to be `small_icon_px`, which the tabs and the fields wear too; the tree
    /// has a key of its own so the tree's picture can grow without moving the tab strip
    /// and every field in the window.
    pub tree_icon_px: f32,
    /// The size of a toolbar button's **label**, scaled the same way.
    ///
    /// It is the icon's companion: `ui.toolbar_icon_px` is the edge above it and this is
    /// the line below it, and the painter centres the pair as one block in the band, so
    /// the two are read together everywhere and never one without the other.
    pub toolbar_label_px: f32,

    /// The strip of side tabs at `x = 0` — `ui.side_tab_width` × `ui.ui_scale`.
    ///
    /// **Not clamped at one**, unlike the three icon edges above: `0` is a documented
    /// state meaning "no strip", and the window's left column is then the sidebar's
    /// alone. A `0.5` here would draw a strip too narrow for its own icons and claim
    /// that the icons were hidden.
    pub side_tab_width: f32,
    /// The sidebar splitter's **hit** zone — `ui.splitter_hit_px` × `ui.ui_scale`,
    /// centred on the sidebar's right edge.
    pub splitter_hit_px: f32,

    /// The narrowest the **terminal** may be, in pixels — one cell.
    ///
    /// ## Why a cell, and why the caller sets it
    ///
    /// "A window narrower than the side tabs plus the minimum sidebar plus one cell
    /// collapses the sidebar instead of giving the terminal zero columns". One cell is
    /// the width below which a grid cannot be built: `grid_size` clamps the column count
    /// at one, and a one-column terminal is a window that cannot be used — so the
    /// sidebar is what gives way.
    ///
    /// It is a **field rather than a key** because a cell is as wide as the face the
    /// terminal is drawn with, and that number is measured from the resolved font
    /// ([`TerminalApp`] sets it from `RenderMetrics::cell_width` at start-up and again
    /// after every zoom). A key would freeze a width that depends on a font the window
    /// resolves at run time. The value here is the schema's own answer for a config with
    /// no face in it, and it is `.max(0.0)` so a caller that measures nothing leaves the
    /// terminal free rather than demanding a cell that is not there.
    pub min_terminal_w: f32,

    /// Whether the tab strip carries the pinned **Home** tab — `ui.home_tab`.
    ///
    /// A **bool and not a width or a height**, because "off" does not mean a narrower
    /// strip: the Home tab owns no session, so turning it off removes a whole entry
    /// from the tab list and every tab index below it moves down one. That is the
    /// whole of what this flag changes, and it is why [`crate::tabs`] is written in
    /// terms of `home` rather than hard-coding one tab.
    ///
    /// It lives beside `focus_ring.enabled` for the same reason that one does: it is a
    /// window behaviour read out of the schema by `from_settings`, and a `bool` here is
    /// a resolved setting rather than a default this crate invented.
    pub home_tab: bool,

    /// The width of **both** scrollbars, `ui.scrollbar_width`.
    ///
    /// **Not multiplied by `ui.ui_scale`**, unlike `splitter_hit_px` beside it, and the
    /// difference is deliberate: the scale moves *type and icons*, and a scrollbar is a
    /// band of colour with a target. What stops the drawn bar covering the grid is not
    /// the scale but [`scrollbar_track`], which clamps it to `terminal.padding_px`.
    pub scrollbar_width: f32,

    /// The narrowest band the terminal's scrollbar can be **grabbed** by, in
    /// physical pixels. The bar is drawn no wider for it.
    ///
    /// macOS keeps the last few points inside a window's edge for resizing the
    /// window, and the bar stands in exactly those points: on a Retina screen it
    /// is 3 points wide and no press ever reached it. Elsewhere the resize border
    /// is outside the window, and the drawn bar is the band.
    pub scrollbar_grab: f32,

    /// `terminal.scrollbar` — `auto`, `always` or `never`.
    ///
    /// A `String` and not an enum, and the reason is the same as [`Self::density`]'s
    /// other half: the schema is a constrained enum and this reads it, and
    /// [`scrollbar_visible`] is the one place that turns the word into an answer. A
    /// second enum here would be a third copy of the list, and the copy that decides
    /// nothing is the one that goes out of date.
    pub scrollbar: String,

    /// `terminal.scrollbar_fade_ms`, in milliseconds.
    pub scrollbar_fade_ms: u64,

    /// How many rows one scrollback search reads — `ui.search_max_rows`.
    ///
    /// **A `usize` and not a number of pixels or lines of text**: the search reads
    /// *rows*, and the count is what bounds a keystroke. It is a field of the chrome
    /// configuration rather than one of the window's own for the reason
    /// [`Self::home_tab`] is: this struct is where `from_settings` puts everything a
    /// window needs that `main.rs` has already resolved, and the painter does not have
    /// to read it — the application does, through the same `chrome` field.
    pub search_max_rows: usize,

    /// `ui.search_regex` — whether the pattern is a **regular expression**.
    ///
    /// A **literal** is the default: a pattern syntax is a switch, and a switch nobody
    /// asked for turns a search for `1.2` into a search for something else.
    pub search_regex: bool,

    /// `ui.search_case_sensitive` — whether the search is case sensitive.
    ///
    /// **Case-insensitive** is the default, because a shell prints `ERROR` and a person
    /// searches for `error`.
    pub search_case_sensitive: bool,

    /// `ui.search_block_rows` — how many rows **one frame** of the search reads.
    ///
    /// A bigger block reads more per frame and a smaller one reads more frames.
    pub search_block_rows: usize,

    /// The two halves of a split, as **counts of cells** — `ui.split_min_cols` and
    /// `ui.split_min_rows`.
    ///
    /// In **cells and not pixels**, and that is the whole point of the two fields being
    /// separate: a side-by-side cut is bounded by how narrow a pane can be and a stacked
    /// one by how short, and one number for both would let a stacked split ask for eight
    /// rows. [`crate::split::minimum_px`] is what turns them into pixels for a drag —
    /// through the measured cell size, because a key cannot hold a width that depends on
    /// the face the terminal is drawn with.
    pub split_min_cols: u16,
    pub split_min_rows: u16,

    /// What was wrong with `ui.theme` or `ui.density`, if anything.
    ///
    /// `None` in the normal case. The status strip shows this in its ⚠ note, because a
    /// theme that silently did not apply is the same class of defect as the theme names
    /// `ui.theme` used to accept out of a file that did not exist.
    pub theme_problem: Option<String>,
}

/// The status strip's one note for several problems, joined; `None` when there are none.
pub(super) fn join_problems<const N: usize>(problems: [Option<String>; N]) -> Option<String> {
    let all: Vec<String> = problems.into_iter().flatten().collect();
    (!all.is_empty()).then(|| all.join(" · "))
}
impl ChromeConfig {
    /// Reads every value from the settings schema.
    ///
    /// A missing or unparseable value falls back to the mirror of the schema's
    /// default, for the reason `RenderMetrics::from_settings` gives: a window
    /// that refuses to appear over a bad config is worse than one drawn at the
    /// default size.
    ///
    /// ## The colours come from the theme, and the old keys still work
    ///
    /// `ui.theme` names one of the themes in `emuterra_session::themes`, and the roles
    /// come from there. A `settings.toml` written before this change still has
    /// `ui.chrome_bg = "#2b2b2b"` in it, and it is honoured — as an **override of the
    /// role** `ui.chrome_bg` maps onto, not as a replacement of it. That is what
    /// [`Role::legacy_key`] is for, and it is why this refactor does not change anyone's
    /// window.
    ///
    /// **What it does change** is the four colours that were failing WCAG AA, and it does
    /// so only for a person who had not overridden them: a `ui.status_path_bg` in a
    /// person's file still wins, and a person who wrote `#e6b450` there gets exactly that.
    pub fn from_settings(s: &Settings) -> Self {
        // The scale a window draws at when nothing says otherwise: the
        // person's own `ui.ui_scale`. The window's **surface** factor is not
        // known here (there is no window yet), and it is applied by
        // `from_settings_with_scale`.
        let hc = crate::high_contrast::active_cached(s);
        Self::build(s, s.num_or_default("ui.ui_scale"), hc.as_ref())
    }

    /// The chrome at a given **effective scale**.
    ///
    /// ## Why the scale is an argument and not read here
    ///
    /// The effective scale is the window's scale factor multiplied by
    /// `ui.ui_scale` (or `ui.ui_scale` alone when `ui.dpi_aware` is off), and
    /// it is computed in **one** place — `emuterra_termgpu::scale::effective_scale`.
    /// A chrome that multiplied the two itself would be a second place, and the
    /// two would disagree the first time a display's factor was not `1.0`.
    ///
    /// ## What it changes
    ///
    /// **Every** length the chrome draws in pixels: the font, the **five band heights**,
    /// the tree's row height and indent, the sidebar's width and its drag bounds, the icon
    /// sizes and the splitter's hit zone. They are the numbers below multiplied by the
    /// scale, so a window on a `1.0` display is drawn exactly as it was and a window on a
    /// `2.0` display is drawn twice as large throughout.
    ///
    /// The layout was **not** scaled (only the type and the icons were), and that was the
    /// limit the interface's zoom exposed: at 1.33× the labels grew inside bands that did
    /// not, so the grown text clipped. `ui.ui_scale` and the runtime zoom are the same
    /// number here, the whole interface, and the field docs on [`Self::scale`]
    /// say why.
    pub fn from_settings_with_scale(s: &Settings, scale: f32) -> Self {
        let hc = crate::high_contrast::active_cached(s);
        Self::build(s, scale, hc.as_ref())
    }

    /// The chrome with an explicit high-contrast palette: `Some` draws the
    /// chrome and dialogs in those system colours, `None` in the theme. Tests inject
    /// the palette here; the window reads it from `high_contrast::active_cached`.
    pub fn from_settings_with_high_contrast(
        s: &Settings,
        scale: f32,
        high_contrast: Option<&crate::high_contrast::SysPalette>,
    ) -> Self {
        Self::build(s, scale, high_contrast)
    }

    /// The colour this chrome **draws** for a theme role — the resolved field,
    /// the picture's own answer.
    ///
    /// ## Why this is here and not re-derived
    ///
    /// The row's swatch, its accessible name and value, and the colour picker's
    /// starting colour all ask "what does the window show for this role". The
    /// answer is the field the painter already draws (`build`'s `role` closure
    /// resolved the theme, the legacy override and the fallback chain into it),
    /// so this maps a [`Role`] onto the field that holds it and adds **no second
    /// resolution**. A role the config carries no field for — the icon roles and
    /// `Scrim`, `Border`, `Danger` among them — answers `None`, which is honest:
    /// there is no legacy key for a colour that is not a person's setting.
    pub fn role_colour(&self, role: emuterra_session::themes::Role) -> Option<[f32; 4]> {
        use emuterra_session::themes::Role;
        let colour = match role {
            Role::Surface0 => self.surface_0,
            Role::Surface1 => self.surface_1,
            Role::Surface2 => self.surface_2,
            Role::Surface3 => self.surface_3,
            Role::Sunken => self.sunken,
            Role::Accent => self.accent,
            Role::AccentMuted => self.accent_muted,
            Role::Success => self.success,
            Role::Warning => self.warning,
            Role::TextPrimary => self.text_primary,
            Role::TextMuted => self.text_muted,
            Role::TextOnAccent => self.text_on_accent,
            _ => return None,
        };
        Some(colour)
    }

    /// The chrome, at a scale the caller has already resolved.
    pub(super) fn build(
        s: &Settings,
        scale: f32,
        high_contrast: Option<&crate::high_contrast::SysPalette>,
    ) -> Self {
        // `get_num`, **not** `get(..).as_float()`: `toml`'s `as_float` is `None`
        // for an `Integer`, so every setting a person wrote without a decimal
        // point was silently ignored. See `Settings::get_num`.
        // `num` **is** the schema read, fallback included: `Settings::num_or_default`
        // asks `SPECS` for the default rather than being handed one. Every line below
        // used to end in `.unwrap_or(<literal>)`, and the two closures that took a
        // `fallback` argument now take only the key — there is no longer anywhere in
        // this function to put a second copy of a default.
        let num = |key: &str| s.num_or_default(key);
        let px_per_pt = num("terminal.px_per_pt");
        // **The one scale every length is multiplied by.** A value that is not a positive
        // finite number is held at one rather than let into the arithmetic: a band of NaN is
        // a band that draws nothing, and the caller that handed one over has a bug.
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        // A band of 0 px means "hide this band", so the heights clamp at **zero**
        // rather than at one, and never below it: a negative height here would
        // subtract from the window. `h` is the schema's number, `hs` the same number at
        // the interface's scale — the bands grow with the zoom, the grid's inset does not
        // (it is the *terminal's* margin, not the chrome's).
        let h = |key: &str| num(key).max(0.0);
        let hs = |key: &str| num(key).max(0.0) * scale;

        // The row height is the one value density moves, and it moves by a whole number
        // of spacing units so no mode is ever off the grid.
        let spacing_unit = num("ui.spacing_unit").max(1.0);
        let (density, density_problem) = match s.get_str("ui.density") {
            Some(v) => Density::parse(v),
            None => (Density::default(), None),
        };
        let base_row = num("ui.tree_row_height");

        // The roles, from the theme, with the legacy keys as overrides.
        //
        // ## The legacy key is an override only when the person **chose** it
        //
        // `Settings::default()` returns every key **filled with its schema default**, so
        // `s.get("ui.chrome_bg")` is `Some("#2b2b2b")` whether or not anybody has ever
        // opened the file. Reading that as "the person set it"
        // would mean the **theme is never read at all**: `ui.theme =
        // "dracula"` would validate, report no problem, and draw the same seventeen hexes as
        // every other theme.
        //
        // That is the same defect this whole refactor started from, rebuilt inside the fix
        // for it: five names that did nothing, now names that are honoured by an override
        // that is always on.
        //
        // So the rule is: a legacy key wins when it **differs from the schema's default**.
        // A person who wrote `#2b2b2b` into their own file, having been told it was the
        // default, gets the theme — which is the more useful reading — and a person who
        // wrote something else gets exactly what they wrote.
        let resolved = themes::resolve(s.str_or_default("ui.theme"));
        let type_scale = emuterra_session::design::type_scale_from(s);
        // **When a colour key is an override** — the one answer, read both by
        // a role's legacy key and by a per-element background key below: the
        // value counts when the person **chose** it, and they chose it when
        // it differs from the schema's default. Unparseable values are not an
        // override; they fall through to the theme, which is the behaviour
        // `tests/chrome_layout.rs::a_bad_colour_in_the_settings_falls_back_rather_than_blacking_out_the_window`
        // pins.
        let chosen = |key: &str| -> Option<[f32; 4]> {
            let value = s.get_str(key)?;
            let schema_default = emuterra_session::defaults::SPECS
                .iter()
                .find(|spec| spec.key == key)
                .map(|spec| spec.default)?;
            (value != schema_default)
                .then(|| hex_to_rgba(value))
                .flatten()
        };
        let element = |key: &str, base: [f32; 4]| -> [f32; 4] { chosen(key).unwrap_or(base) };
        let role = |r: Role| -> [f32; 4] {
            // High contrast wins over the theme and the legacy overrides.
            if let Some(system) = high_contrast.and_then(|p| p.rgba_of(r)) {
                return system;
            }
            let legacy = r.legacy_key().and_then(chosen);
            let themed = hex_to_rgba(resolved.theme.hex_of(r));
            // **Not** black. The chain is: the person's override, then the theme's role,
            // then the theme's `surface-0`. Only a built-in table that `hex_to_rgba`
            // itself cannot read reaches the last step, and `themes::audit` is the test
            // that would say so.
            legacy
                .or(themed)
                .or_else(|| hex_to_rgba(resolved.theme.hex_of(Role::Surface0)))
                .unwrap_or(UNRESOLVED)
        };

        // The tree's row and the lists that share its metric: the row's **height**
        // is the density's, and the **pitch** adds the comfortable density's row
        // gap so the stacked targets can use WCAG 2.5.8's spacing exception;
        // `compact` and `dense` keep the packed reference-measured pitch.
        let tree_row_height = (density.row_px(base_row, spacing_unit).max(1.0) * scale).max(1.0);
        let tree_row_gap = if density == Density::Comfortable {
            density.gap_px(spacing_unit) * scale
        } else {
            0.0
        };

        Self {
            // Four of these were **wrong** while they were literals: 22/22/26/18 against
            // the schema's 24/24/28/20. A window with no settings file drew eight pixels
            // less chrome than the schema describes, and every layout test passed because
            // the tests read the same four literals.
            scale,
            menu_bar_height: hs("ui.menu_bar_height"),
            toolbar_height: hs("ui.toolbar_height"),
            quick_connect_height: hs("ui.quick_connect_height"),
            tab_bar_height: hs("ui.tab_bar_height"),
            status_bar_height: hs("ui.status_bar_height"),
            // **The switch and the height are two keys**, and this is the one
            // that was read by nobody. `bool_or_default` asks the schema, so a
            // settings file that omits it gets the schema's `true` and the
            // layout does not carry a second copy.
            status_bar: s.bool_or_default("ui.status_bar"),
            confirm_quit: s.bool_or_default("ui.confirm_quit"),
            show_unsupported_algo_banner: s.bool_or_default("ui.show_unsupported_algo_banner"),
            tree_row_height,
            tree_visible_rows: s.int_or_default("ui.tree_visible_rows").max(0) as usize,
            filter_max_rows: s.int_or_default("ui.filter_max_rows").max(1) as usize,
            tree_row_pitch: tree_row_height + tree_row_gap,
            tree_indent: num("ui.tree_indent") * scale,
            sidebar_width: hs("ui.sidebar_width"),
            // A drag is clamped by what the schema says a person may set, so widening the
            // range in `defaults.rs` widens the drag with no second edit.
            //
            // **Both bounds are scaled too**, because the drag works in drawn pixels: a
            // range of 160..=1200 at 2× is 320..=2400 on screen, and a drag that kept the
            // unscaled maximum would refuse to move a sidebar that is already wider than it.
            //
            // The `unwrap_or` arm is unreachable while the key is in the schema — and it is
            // written with `*_` rather than a number so that if the key were ever removed,
            // a splitter would be clamped to a zero-width range and the drag would visibly
            // refuse rather than quietly allow anything.
            sidebar_width_min: emuterra_session::defaults::spec_for("ui.sidebar_width")
                .and_then(|spec| spec.min)
                .unwrap_or(f64::MAX) as f32
                * scale,
            sidebar_width_max: emuterra_session::defaults::spec_for("ui.sidebar_width")
                .and_then(|spec| spec.max)
                .unwrap_or(f64::MIN) as f32
                * scale,
            // `ui.sidebar_max_fraction`, which replaces the `const SIDEBAR_MAX_FRACTION`
            // this layout used to carry. `.clamp(0.0, 1.0)` because a fraction above 1 is a
            // person asking for a sidebar wider than the window, and the schema's own range
            // (0.2..=0.9) says that is not a value this program has.
            sidebar_max_fraction: num("ui.sidebar_max_fraction").clamp(0.0, 1.0),
            // `true` is the mirror of the schema's default, like `home_tab` below.
            sidebar_collapsed: s.bool_or_default("ui.sidebar_collapsed"),
            // The auto-collapse switch: the schema's default is `true`, so a window with
            // no settings file collapses its sidebar when narrow.
            sidebar_auto_collapse: s.bool_or_default("ui.sidebar_auto_collapse"),
            // The **badges** of the tree's rows: the switch, and the ceiling.
            // The ceiling is the schema's **own** number, read here and not
            // written out.
            tree_badges: s.bool_or_default("ui.tree_badges"),
            tree_badges_max: num("ui.tree_badges_max").max(0.0) as usize,
            // Clamped at zero, like the band heights: a negative margin would
            // widen the grid, which is the opposite of what a margin is.
            terminal_padding: h("terminal.padding_px"),
            font_px: (num("ui.chrome_font_pt") * px_per_pt * scale).max(4.0),
            // The **conversion**, not a size: `ui.chrome_font_pt` and the type scale are
            // both in points, so the same number turns either into pixels. Clamped at a
            // positive value for the reason every length here is: a zero would collapse
            // every point-sized label to nothing.
            px_per_pt: if px_per_pt.is_finite() && px_per_pt > 0.0 {
                px_per_pt
            } else {
                1.0
            },
            type_scale_pt: type_scale.0,

            surface_0: role(Role::Surface0),
            surface_1: role(Role::Surface1),
            surface_2: role(Role::Surface2),
            surface_3: role(Role::Surface3),
            sunken: role(Role::Sunken),
            // The **dim**: the theme's own `scrim` colour with the theme's own
            // alpha. The alpha is the one number of a theme that is not a
            // colour, and it lives in the theme because the theme is what a
            // person changes to make the window look like theirs.
            scrim: resolved.theme.scrim_rgba(),
            // `terminal.background` for the well the grid sits in, read like every other
            // colour here. The theme's `sunken` is the fallback, and it is the **only**
            // fallback: the key is always present in a `Settings`, so an override that
            // reached this point would be a `ui.theme` the theme table itself is broken for.
            //
            // No legacy-key dance, unlike the `ui.*_bg` roles above: those keys
            // predate the theme and have to keep working, and `terminal.background`
            // has no older name to be an override of.
            //
            // **Empty is the palette's background, not the theme's `sunken`.**
            // `Palette::rgba` is the shared hex → linear conversion, so this and
            // `RenderMetrics` cannot drift.
            terminal_background: s
                .get_str("terminal.background")
                .and_then(hex_to_rgba)
                .or_else(|| {
                    emuterra_session::themes::resolve_palette(s.str_or_default("terminal.palette"))
                        .palette
                        .rgba(emuterra_session::themes::PaletteSlot::Bg)
                })
                .unwrap_or_else(|| role(Role::Sunken)),
            border: role(Role::Border),
            accent: role(Role::Accent),
            accent_muted: role(Role::AccentMuted),
            success: role(Role::Success),
            // **No `warning`**, and the field is gone with the read. `Role::Warning`
            // stays in the themes and in `PAIRS` — a theme may still offer it, and
            // `warning` on `surface_2` is still audited — and `ui.status_path_bg` now
            // maps onto nothing a person can see, which is the same true statement as
            // "the path chip is gone". `warning` **is** read again: the folder
            // checklist's running row is drawn in it.
            warning: role(Role::Warning),
            danger: role(Role::Danger),
            // The four per-element backgrounds, each falling back to the
            // colour that element is drawn with today: the quick-connect row
            // sits on the **sidebar's** `surface_1`, the tab strip on the
            // chrome's `surface_0`, an inactive tab on `surface_2`, and the
            // status strip on its own `surface_2`.
            quick_connect_bg: element("ui.quick_connect_bg", role(Role::Surface1)),
            tab_bar_bg: element("ui.tab_bar_bg", role(Role::Surface0)),
            tab_inactive_bg: element("ui.tab_inactive_bg", role(Role::Surface2)),
            status_bar_bg: element("ui.status_bar_bg", role(Role::Surface2)),
            text_primary: role(Role::TextPrimary),
            text_muted: role(Role::TextMuted),
            text_on_accent: role(Role::TextOnAccent),

            icon_blue: role(Role::IconBlue),
            icon_green: role(Role::IconGreen),
            icon_amber: role(Role::IconAmber),
            icon_red: role(Role::IconRed),
            icon_violet: role(Role::IconViolet),
            icon_grey: role(Role::IconGrey),

            density,
            // `ui.focus_ring` is a bool and `ui.focus_ring_px` a number.
            focus_ring: FocusRing {
                // Read from the schema and **not** from `design::DEFAULT_ENABLED` /
                // `DEFAULT_WIDTH_PX`, which were the second copies of `ui.focus_ring`
                // and `ui.focus_ring_px` living in the crate that owns the schema.
                enabled: s.bool_or_default("ui.focus_ring"),
                width_px: num("ui.focus_ring_px").max(0.0),
            },
            border_px: (num("ui.border_units") * spacing_unit).max(0.0),
            spacing_unit,
            // `.max(0.0)` because a negative radius would take the fragment stage down
            // the rounded branch and draw a smaller quad than was asked for.
            corner_radius: (num("ui.corner_radius") * scale).max(0.0),
            // Clamped at **one** rather than zero: a `Pixmap` of size 0 is refused by
            // `resvg`'s `Pixmap::new`, so a `ui.toolbar_icon_px = 0` would be an icon that
            // cannot be rasterised at all — and the schema's own minimum is 16.
            toolbar_icon_px: (num("ui.toolbar_icon_px") * scale).max(1.0),
            small_icon_px: (num("ui.small_icon_px") * scale).max(1.0),
            side_tab_icon_px: (num("ui.side_tab_icon_px") * scale).max(1.0),
            tree_icon_px: (num("ui.tree_icon_px") * scale).max(1.0),
            // Clamped at one for the same reason as the edges above: `fontdue` takes
            // pixels per em and clamps nothing, so a zero would measure every advance
            // as zero and put every toolbar label at x = 0.
            toolbar_label_px: (num("ui.toolbar_label_px") * scale).max(1.0),
            // `0` is a **state** here, not a degenerate value, so nothing is clamped:
            // `tests/layout_shell.rs::side_tab_width_zero_hides_the_strip` is what says a
            // zero-width strip draws nothing and the sidebar takes its place.
            side_tab_width: (num("ui.side_tab_width") * scale).max(0.0),
            splitter_hit_px: (num("ui.splitter_hit_px") * scale).max(0.0),
            // One cell, from the same schema the renderer's cell size comes from, so a
            // `ChromeConfig` built with no settings and no font still knows what "one
            // cell" is. The caller replaces this with the **measured** width as soon as it
            // has a face (see the field's doc): `from_settings` answers with
            // `terminal.fallback_advance_em`, which is what a window with no face would
            // draw with, and the two differ by the ratio between the fallback and the
            // real advance.
            min_terminal_w: emuterra_termgpu::RenderMetrics::from_settings(s)
                .cell_width
                .max(0.0),
            // Its default is the schema's **false** value, matching the
            // session-first strip; a person can still enable it in settings. The value
            // itself is written down once in `defaults.rs`.
            home_tab: s.bool_or_default("ui.home_tab"),
            // The mode and the fade are the schema's own words; the width is a plain
            // number, clamped at zero like the band heights (a bar of zero width is a
            // bar that is not drawn, which is what `terminal.scrollbar = "never"` is for
            // and this is not).
            scrollbar_width: (num("ui.scrollbar_width") * scale).max(0.0),
            scrollbar_grab: if cfg!(target_os = "macos") {
                12.0 * scale
            } else {
                0.0
            },
            scrollbar: s.str_or_default("terminal.scrollbar").to_string(),
            scrollbar_fade_ms: num("terminal.scrollbar_fade_ms").max(0.0) as u64,
            // `get_int` and not `get_num(..) as usize`: a `f32` narrowed to a count of
            // rows is a rounding step, and `get_int` answers `None` for a float in a
            // person's file — which the schema refuses on write and which
            // `from_settings`'s own contract turns into the default rather than into a
            // search that reads a negative number of rows.
            search_max_rows: s.int_or_default("ui.search_max_rows").max(0) as usize,
            // The search's two switches. Both are **off** by default: a literal,
            // case-insensitive search is what a person gets without asking for
            // anything.
            search_regex: s.bool_or_default("ui.search_regex"),
            search_case_sensitive: s.bool_or_default("ui.search_case_sensitive"),
            // The rows one frame of the search reads. The schema's number is an
            // integer, and `get_int` refuses a float — the reason
            // `search_max_rows` gives.
            search_block_rows: s.int_or_default("ui.search_block_rows").max(1) as usize,
            // `get_int` rather than `get_num(..) as u16` for the reason
            // `search_max_rows` gives: a float in a person's file is refused on
            // write and answered here with the default rather than truncated.
            split_min_cols: s
                .int_or_default("ui.split_min_cols")
                .clamp(0, u16::MAX as i64) as u16,
            split_min_rows: s
                .int_or_default("ui.split_min_rows")
                .clamp(0, u16::MAX as i64) as u16,
            // Kept so the status strip can show it: `ui.theme = "typo"` draws the
            // default theme **and says which theme it drew**.
            theme_problem: join_problems([
                resolved.problem,
                density_problem,
                type_scale.1,
                emuterra_session::design::font_weights_from(s).1,
                themes::user_theme_notes_joined(),
            ]),
        }
    }

    /// Every full-width band above the content area.
    pub fn header_height(&self) -> f32 {
        self.menu_bar_height + self.toolbar_height + self.quick_connect_height
    }

    /// `n` whole spacing units, in pixels.
    ///
    /// The one way a painter turns a **derived** measurement into a distance that is still
    /// on the grid: `cfg.units(7.0)` is 28 px at `ui.spacing_unit = 4` and 21 px at 3.
    ///
    /// `.max(0.0)` because a unit count of zero is a real answer (`ui.spacing_unit = 0`
    /// is refused by the schema's minimum of 1, but a `ceil` of a negative measurement is
    /// not) and a negative distance in a rectangle is a rectangle drawn in the wrong place.
    pub fn units(&self, n: f32) -> f32 {
        (n * self.spacing_unit).max(0.0)
    }

    /// The status strip's legacy algorithm, when the warning is enabled.
    pub fn legacy_algorithm(&self, algorithm: Option<String>) -> Option<String> {
        self.show_unsupported_algo_banner
            .then_some(algorithm)
            .flatten()
    }

    /// `n` whole spacing units, **rounded up**.
    ///
    /// The rounding is up, for the reason `defaults.rs` gives when it moved 22 → 24: a
    /// band a hair too tall is easier to hit and easier to fit text in, and a band a hair
    /// too short clips.
    pub fn units_up(&self, n: f32) -> f32 {
        self.units(n.ceil())
    }
}
