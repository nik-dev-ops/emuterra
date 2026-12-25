//! Semantic colour roles, six themes, and the WCAG AA audit.
//!
//! ## Why this file exists, and what it was costing
//!
//! What the code had instead was seventeen `ui.*_bg` keys each with its own hex default
//! written into `defaults.rs`, and two literals in the painter:
//!
//! ```text
//! segment(c, &status.date, cfg.status_date_bg, [1.0, 1.0, 1.0, 1.0], …);
//! segment(c, &status.time, cfg.status_time_bg, [1.0, 1.0, 1.0, 1.0], …);
//! segment(c, &status.path, cfg.status_path_bg, cfg.text_on_accent, …);
//! ```
//!
//! Three chips, three different rules: the date and the time drew **pure white**, written
//! as a linear triple, while the path drew the theme's `text_on_accent`. So the date and
//! the time could not be themed at all.
//!
//! ## And `ui.theme` named five themes out of a file that did not exist
//!
//! ```toml
//! ui.theme = "solarized"   # one of five the schema accepts
//! ```
//!
//! with no `themes.toml` anywhere in the repository. All five values validated, and every
//! one of them did nothing: the window painted the seventeen hard-coded hexes whatever the
//! file said. A schema that accepts a value it cannot honour is a lie with a type on it.
//!
//! The fix is here, plus the test that keeps the two in step: the schema's `ui.theme`
//! allowed values are [`ALL_THEME_NAMES`], which a `const fn` **reads out of this table**
//! rather than repeating, so a theme cannot be added to one place and missed in the other.
//! `tests/theme_contrast.rs` still compares the two lists — it is now a tautology rather
//! than a contract, and it is kept because it is the sentence that says so.
//!
//! ## The audit found four real defects in the shipped chrome
//!
//! The colours being shipped did not:
//!
//! ```text
//! text-muted    on surface-3     3.92:1   needs 4.5
//! text-primary  on accent-muted  4.02:1   needs 4.5
//! text-primary  on success       3.88:1   needs 4.5
//! text-primary  on warning       1.45:1   needs 4.5
//! ```
//!
//! 1.45:1 is the status strip's path chip: `#e0e0e0` on `#e6b450`, which is light grey on
//! amber — the chip was **barely legible**, and the accent/clock chips were failing too by
//! a smaller margin. Nothing about this was a matter of taste; it is arithmetic, and it is
//! now arithmetic that runs in the test suite.
//!
//! The default `emuterra-dark` keeps the shipped hexes wherever they already passed, so the
//! refactor changes no colour that was not a defect. Four values moved, and the changelog
//! says which four.

use std::fmt;

/// The semantic roles the design names, plus the ones the chrome actually needs.
///
/// **Every role is used by the painter.** A role nothing draws is a name for a colour
/// nobody sees, and `every_role_is_read_by_the_painter` checks this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// The window frame — the band around everything else.
    Surface0,
    /// A panel: the session tree's background.
    Surface1,
    /// A bar: the toolbar, the window chrome, an inactive tab.
    Surface2,
    /// Raised: the menu bar, the status strip, the quick-connect field.
    Surface3,
    /// The content well: an active tab, and the terminal's own background behind it.
    ///
    /// **A hole, and a hole can be cut either way.** Darker than [`Role::Surface0`] in
    /// the four dark themes — the shipped `#0c0c0c` under `#1e1e1e` — and **lighter** in
    /// the two light ones, where `#ffffff` is the well under a `#f0f0f0` frame. A tab
    /// that is active should read as a hole the content sits in, not as a raised tab,
    /// and which way a hole is cut depends on which way the chrome is lit.
    Sunken,
    /// The **dim**: what a panel lays over the window behind it.
    ///
    /// The twenty-first role, and the only one that is **translucent** — the theme
    /// carries its alpha in [`Theme::scrim_alpha`], because a dim that hid the window
    /// completely would be a second modal rather than a dim.
    ///
    /// ## Why the panel is *not* dimmed
    ///
    /// The scrim is drawn over every band **except** the panel's own rectangle, and the
    /// panel is drawn over the scrim. So the panel is the one thing in the window that
    /// is at full brightness, which is what makes it read as the thing being answered.
    ///
    /// ## Why the colour is nearly black in every theme
    ///
    /// A dim is a *darkening*. The tint is per theme so that the veil is not a foreign
    /// colour laid over the window — solarized's is its own `#00151a`, and the dark
    /// theme's is its own `#060608` — but the **value** is near black in all six,
    /// because a light veil would raise the window's brightness instead of lowering it.
    Scrim,
    /// A hairline between regions.
    Border,
    /// The one accent: the focus ring, the selected row, the folder mark.
    Accent,
    /// A tinted surface for a status chip, with [`Role::TextOnAccent`] text on it.
    AccentMuted,
    /// A tinted surface for a status chip, with [`Role::TextOnAccent`] text on it.
    Success,
    /// A tinted surface for a status chip, with [`Role::TextOnAccent`] text on it.
    Warning,
    /// A tinted surface for a status chip, with [`Role::TextOnAccent`] text on it.
    Danger,
    /// The chrome's normal text.
    TextPrimary,
    /// Secondary text: a host name, a path, a hint.
    TextMuted,
    /// Text on a tinted surface — an accent, a status chip.
    ///
    /// In a dark theme this is near-black, because the chips it sits on are light; in the
    /// light theme it is white. That inversion is the whole reason the chips are roles and
    /// not colours.
    TextOnAccent,

    // ── the icon roles ────────────────────────────────────────────
    //
    // Six roles, not thirty: a theme says *what an icon is for*, not which colour each
    // one wears. `icon_blue` is "this icon is a thing you connect to", and the toolbar's
    // eleven buttons take their colour from **which** one it is — so a person who wants
    // a different palette changes six values and not twenty SVGs.
    //
    // They are audited at **3:1** (WCAG 1.4.11, Non-text Contrast) against `surface-2`
    // and `surface-3`, which are the two surfaces a toolbar button can sit on. The
    // **Color** icons are not audited at all: their palette is the vendor's, and a theme
    // cannot change it, so no ratio here can be moved to fix them.
    /// A host, a server, a console: something one connects **to**.
    IconBlue,
    /// A split, a tunnel: something that **links** two things.
    IconGreen,
    /// A package, a window of many: something one **adds**.
    IconAmber,
    /// The power button, and the two things that end something.
    IconRed,
    /// Seeing something: the view, and anything that is only a reading.
    IconViolet,
    /// Everything with no colour of its own: a close cross, a search, a plus.
    ///
    /// Not `text-muted`, deliberately: an icon needs a **component** contrast of 3:1
    /// against the band behind it, and muted text is chosen to reach 4.5:1 on its own —
    /// using it here would make the two roles mean the same thing with two different
    /// thresholds behind them.
    IconGrey,
}

impl Role {
    /// Every role, in declaration order.
    pub const ALL: [Role; 21] = [
        Role::Surface0,
        Role::Surface1,
        Role::Surface2,
        Role::Surface3,
        Role::Sunken,
        Role::Scrim,
        Role::Border,
        Role::Accent,
        Role::AccentMuted,
        Role::Success,
        Role::Warning,
        Role::Danger,
        Role::TextPrimary,
        Role::TextMuted,
        Role::TextOnAccent,
        Role::IconBlue,
        Role::IconGreen,
        Role::IconAmber,
        Role::IconRed,
        Role::IconViolet,
        Role::IconGrey,
    ];

    /// The key this role is stored under in `themes.toml`.
    ///
    /// `surface-0`, not `Surface0`: the file is written and read by people, and TOML bare
    /// keys may not contain `-` in the position a bare key needs it, so they are quoted.
    pub const fn key(self) -> &'static str {
        match self {
            Role::Surface0 => "surface-0",
            Role::Surface1 => "surface-1",
            Role::Surface2 => "surface-2",
            Role::Surface3 => "surface-3",
            Role::Sunken => "sunken",
            Role::Scrim => "scrim",
            Role::Border => "border",
            Role::Accent => "accent",
            Role::AccentMuted => "accent-muted",
            Role::Success => "success",
            Role::Warning => "warning",
            Role::Danger => "danger",
            Role::TextPrimary => "text-primary",
            Role::TextMuted => "text-muted",
            Role::TextOnAccent => "text-on-accent",
            Role::IconBlue => "icon-blue",
            Role::IconGreen => "icon-green",
            Role::IconAmber => "icon-amber",
            Role::IconRed => "icon-red",
            Role::IconViolet => "icon-violet",
            Role::IconGrey => "icon-grey",
        }
    }

    /// The key this role had **before** it was a role, or `None` if it is new.
    ///
    /// Read from `settings.toml` as a per-element override. This is how the migration is
    /// done without breaking anyone's window: a `settings.toml` written by an older build
    /// still has `ui.chrome_bg = "#2b2b2b"` in it, and it is honoured — as an **override of
    /// the role**, not as a replacement of it. A key with no value falls back to the
    /// theme, which is where the colours live now.
    pub const fn legacy_key(self) -> Option<&'static str> {
        match self {
            Role::Surface0 => Some("ui.chrome_bg"),
            Role::Surface1 => Some("ui.sidebar_bg"),
            Role::Surface2 => Some("ui.toolbar_bg"),
            Role::Surface3 => Some("ui.menu_bar_bg"),
            Role::Sunken => Some("ui.tab_active_bg"),
            Role::Scrim => None,
            Role::Border => None,
            Role::Accent => Some("ui.accent"),
            Role::AccentMuted => Some("ui.status_date_bg"),
            Role::Success => Some("ui.status_time_bg"),
            Role::Warning => Some("ui.status_path_bg"),
            Role::Danger => None,
            Role::TextPrimary => Some("ui.text_primary"),
            Role::TextMuted => Some("ui.text_muted"),
            Role::TextOnAccent => Some("ui.text_on_accent"),
            Role::IconBlue
            | Role::IconGreen
            | Role::IconAmber
            | Role::IconRed
            | Role::IconViolet
            | Role::IconGrey => None,
        }
    }

    /// Parses a `themes.toml` key back into a role.
    pub fn from_key(key: &str) -> Option<Role> {
        Role::ALL.into_iter().find(|r| r.key() == key)
    }
}

impl fmt::Display for Theme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

/// One theme: twenty-one roles, as `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    /// Indexed by the position of the role in [`Role::ALL`].
    ///
    /// An array rather than a map so that a missing value is a **compile error** rather
    /// than a `None` at run time — a theme with twenty roles must not be constructible.
    pub hex: [&'static str; 21],
    /// The **scrim's** alpha, 0..=255 — how much of [`Role::Scrim`] is laid over the
    /// window behind a panel.
    ///
    /// ## Why the alpha is here and not in the hex
    ///
    /// Because the hex table is **opaque** — every role in it is a colour a surface is
    /// painted with, and the audit's contrast arithmetic is about two opaque colours.
    /// The scrim is the one role that is not: it is a **veil**, and a veil without an
    /// alpha is a fill. Keeping the alpha in a field of its own means the role stays
    /// an ordinary `#rrggbb` in the table, in `themes.toml` and in the audit, and the
    /// one thing that is different about the dim is the one thing that says so.
    ///
    /// ## Why `u8` and not `f32`
    ///
    /// Because the theme is `Eq` — a theme that compares equal to itself is a table a
    /// test can compare — and an `f32` would take that away.
    pub scrim_alpha: u8,
}

impl Theme {
    /// The role's hex, by role.
    pub const fn hex_of(&self, role: Role) -> &'static str {
        self.hex[role_index(role)]
    }

    /// The scrim's colour and alpha, in **linear** RGBA — the representation the
    /// painter draws with.
    ///
    /// The alpha is the theme's own [`Self::scrim_alpha`], and the colour is the
    /// ordinary [`Role::Scrim`] hex: the conversion to linear happens **here**, once,
    /// so the window's painter cannot draw the veil in sRGB bytes while the rest of
    /// the chrome is in linear (the mistake `crates/emuterra-session/src/colour.rs`
    /// exists to end).
    pub fn scrim_rgba(&self) -> [f32; 4] {
        let mut rgba =
            crate::colour::hex_to_rgba(self.hex_of(Role::Scrim)).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        rgba[3] = f32::from(self.scrim_alpha) / 255.0;
        rgba
    }
}

/// A role's position in [`Role::ALL`].
///
/// A `match` rather than a transmute: it is checked at compile time, and the array size is
/// written out twice in the same place so adding a role without growing the array is a
/// type error rather than a panic.
const fn role_index(role: Role) -> usize {
    match role {
        Role::Surface0 => 0,
        Role::Surface1 => 1,
        Role::Surface2 => 2,
        Role::Surface3 => 3,
        Role::Sunken => 4,
        Role::Scrim => 5,
        Role::Border => 6,
        Role::Accent => 7,
        Role::AccentMuted => 8,
        Role::Success => 9,
        Role::Warning => 10,
        Role::Danger => 11,
        Role::TextPrimary => 12,
        Role::TextMuted => 13,
        Role::TextOnAccent => 14,
        Role::IconBlue => 15,
        Role::IconGreen => 16,
        Role::IconAmber => 17,
        Role::IconRed => 18,
        Role::IconViolet => 19,
        Role::IconGrey => 20,
    }
}

const _: () = {
    // The array length and the match must agree, and a `const` assertion is the only way
    // to say that in a way the compiler checks.
    assert!(Role::ALL.len() == 21);
};

/// The default theme. Dark and light both exist from version 1.
///
/// The hexes are the shipped ones wherever they already passed WCAG AA, so the migration changes
/// **no colour that was not a defect**.
///
/// | role | was | now | why |
/// |------|-----|-----|-----|
/// | `surface-3` | `#3c3c3c` | `#333333` | the status strip's muted text was 3.92:1 on it |
/// | `accent-muted` | `#3a6ea5` | `#6aa9dc` | white text on it was 4.02:1 |
/// | `success` | `#2f7d32` | `#5cb85c` | white text on it was 3.88:1 |
/// | `warning` | `#e6b450` | `#e6b450` (kept) | but its **text** was 1.45:1 — the fix is the painter |
///
/// `text-muted` went `#9a9a9a` → `#a8a8a8` for the same reason as `surface-3`.
///
/// ## Why it lives in the code and not only in a data file
///
/// A theme with a missing role must not be constructible, and a file cannot be checked at
/// compile time. So the definitions are here — one place, like `defaults.rs` — and
/// [`Theme::write_themes_toml`] writes the file a person is invited to edit from the same
/// table. There is therefore no second copy to drift.
const DARK: Theme = Theme {
    name: "emuterra-dark",
    hex: [
        "#1e1e1e", // surface-0
        "#252526", // surface-1
        "#2b2b2b", // surface-2
        "#333333", // surface-3
        "#0c0c0c", // sunken
        "#060608", // scrim — the veil a panel lays over the window
        "#8a8a95", // border
        "#4fc3f7", // accent
        "#6aa9dc", // accent-muted
        "#5cb85c", // success
        "#e6b450", // warning
        "#e1706b", // danger
        "#e6e6e6", // text-primary
        "#a8a8a8", // text-muted
        "#101010", // text-on-accent
        "#4fa3f7", // icon-blue
        "#5cc98a", // icon-green
        "#f2b33d", // icon-amber
        "#ef6a5a", // icon-red
        "#b58cf2", // icon-violet
        "#a0a4ab", // icon-grey
    ],
    // Half: the veil darkens the window behind a panel by half, and the panel
    // itself is drawn over it at full brightness.
    scrim_alpha: 184,
};

/// The light theme. `text-on-accent` is **white** here, so the four chips are dark — the
/// inversion [`Role::TextOnAccent`]'s doc comment describes.
const LIGHT: Theme = Theme {
    name: "emuterra-light",
    hex: [
        "#f4f4f6", // surface-0
        "#ececf0", // surface-1
        "#e2e2e8", // surface-2
        "#d6d6de", // surface-3
        "#ffffff", // sunken
        "#101014", // scrim — the veil a panel lays over the window
        "#6b6b75", // border
        "#0b6ea8", // accent
        "#2a6ea8", // accent-muted
        "#287530", "#835f07", // warning
        "#b83629", // danger
        "#1b1b1f", // text-primary
        "#5c5c66", // text-muted
        "#ffffff", // text-on-accent
        "#1f6fcb", // icon-blue
        "#2e7d4f", // icon-green
        "#9a6412", // icon-amber
        "#c0392b", // icon-red
        "#6d46c1", // icon-violet
        "#5f6368", // icon-grey
    ],
    // Half, like every other theme: the veil's job is the same in all six, and
    // a value that differed per theme would be a number with no reason behind it.
    scrim_alpha: 184,
};

/// Solarized. Its own `muted` (`#93a1a1`) is **not** what is used here: it measures 3.51:1
/// on this theme's `surface-3`, so `text-muted` is lightened to `#b8c4c4` (4.6:1).
const SOLARIZED: Theme = Theme {
    name: "solarized",
    hex: [
        "#002b36", // surface-0
        "#073642", // surface-1
        "#0b4553", // surface-2
        "#0f4d5c", // surface-3
        "#001f27", // sunken
        "#00151a", // scrim — solarized's own near-black, so the veil is not a foreign colour
        "#8fa4ad", // border
        "#3b9fdd", // accent (canonical #268bd2 is 2.87:1 on surface-2)
        "#7fb2d4", // accent-muted
        "#a3b400", // success
        "#d9a520", // warning
        "#f18e8a", // danger
        "#eee8d5", // text-primary
        "#b8c4c4", // text-muted
        "#002b36", // text-on-accent
        // The canonical solarized `#268bd2`, `#859900`, `#b58900`, `#dc322f` and
        // `#6c71c4` all fail 3:1 on this theme's `surface-2`/`surface-3` — the darkest
        // four at 2.03–2.55:1. Each is lightened until it passes, and
        // `theme_contrast.rs::every_icon_role_reaches_3_to_1_…` is what says by how much.
        "#35a6dc", // icon-blue  (3.84 on surface-2, 3.42 on surface-3; canonical 2.87 / 2.55)
        "#8ca800", // icon-green (3.88 / 3.45; canonical 3.29 / 2.93)
        "#bf9800", // icon-amber (3.87 / 3.45; canonical 3.29 / 2.93)
        "#ff7050", // icon-red   (3.86 / 3.44; canonical 2.28 / 2.03)
        "#7ea0d0", // icon-violet(3.93 / 3.50; canonical 2.41 / 2.14)
        "#93a1a1", // icon-grey  (3.95 / 3.51; canonical passes)
    ],
    scrim_alpha: 184,
};

/// Dracula.
const DRACULA: Theme = Theme {
    name: "dracula",
    hex: [
        "#282a36", // surface-0
        "#21222c", // surface-1
        "#343746", // surface-2
        "#44475a", // surface-3
        "#1e1f29", // sunken
        "#0b0b12", // scrim — dracula's own near-black
        "#9aa5ce", // border
        "#bd93f9", // accent
        "#9aa8e8", // accent-muted
        "#50fa7b", // success
        "#f1fa8c", // warning
        "#ff7676", // danger
        "#f8f8f2", // text-primary
        "#c3cbe0", // text-muted (canonical #a8b0c8 is 4.23:1 on surface-3)
        "#282a36", // text-on-accent
        "#8be9fd", // icon-blue
        "#50fa7b", // icon-green
        "#f1fa8c", // icon-amber
        // The canonical `#ff5555` is 3.75:1 on `surface-2` but **2.91:1** on `surface-3`,
        // which is the plate a hovered button gets — legible until the pointer arrives.
        "#ff7270", // icon-red (4.43 / 3.44; canonical 3.75 / 2.91)
        "#bd93f9", // icon-violet
        "#a4adc9", // icon-grey
    ],
    scrim_alpha: 184,
};

/// One Dark.
const ONE_DARK: Theme = Theme {
    name: "one-dark",
    hex: [
        "#282c34", // surface-0
        "#21252b", // surface-1
        "#2c313a", // surface-2
        "#3e4451", // surface-3
        "#1b1d23", // sunken
        "#0b0d12", // scrim — one dark's own near-black
        "#9aa3b0", // border
        "#61afef", // accent
        "#7fb4e0", // accent-muted
        "#98c379", // success
        "#e5c07b", // warning
        "#e27981", // danger
        "#abb2bf", // text-primary
        "#b0b8c4", // text-muted (canonical #7a8290 is 2.52:1 on surface-3)
        "#1b1d23", // text-on-accent
        "#61afef", // icon-blue
        "#98c379", // icon-green
        "#e5c07b", // icon-amber
        "#e06c75", // icon-red
        "#c678dd", // icon-violet
        "#abb2bf", // icon-grey
    ],
    scrim_alpha: 184,
};

/// The **classic** chrome: a light window with the usual dark terminal inside it.
///
/// ## Why a sixth theme, and why it is a theme and not a role set in the others
///
/// The chrome and the terminal are two tables — a [`Theme`] and a [`Palette`] — and the well
/// the grid sits in is the **palette's** background (`emuterra-ui/src/chrome.rs`,
/// `terminal_background`), so the hybrid is one more **chrome** theme and `terminal.palette`
/// gains nothing. Five light chromes would have made `emuterra-dark` a lie and would have
/// doubled the contrast matrix.
///
/// It is **not** the default: [`DEFAULT_THEME`] stays `emuterra-dark`, so a fresh
/// install's chrome is the one that shipped, and a person selects this one by name.
///
/// ## The values, and the room they have
///
/// Neutral greys from the window's edge inwards — `surface-0` `#f0f0f0` is the lightest
/// of the four **surfaces** and `surface-3` `#cdcdcd` the darkest, the opposite of a dark
/// theme, and `sunken` is lighter still because it is the content well rather than a
/// surface the chrome is built from — with a classic navy for the accent. Every pair the
/// window draws clears its level; the six with the least room are measured here, and
/// `theme_contrast.rs` re-measures **all** of them against the same table every other
/// theme is audited by:
///
/// | pair | ratio | needs |
/// |------|-------|-------|
/// | `warning` on `surface-2` | 4.84:1 | 4.5 |
/// | `danger` on `surface-2` | 5.10:1 | 4.5 |
/// | `text-muted` on `surface-3` | 5.15:1 | 4.5 |
/// | `text-on-accent` on `accent-muted` | 5.25:1 | 4.5 |
/// | `success` on `surface-1` | 5.40:1 | 4.5 |
/// | `border` on `surface-2` | 3.61:1 | 3.0 |
///
/// The smallest margin is `warning` on `surface-2`: **0.34 above 4.5:1**. The next
/// tightest is `border` on the toolbar's own band at 0.61 above 3:1.
///
/// `border` is `#707070` and not a classic `#808080`: on `surface-2` (`#dcdcdc`) the
/// classic grey measures **2.88:1**, under the 3:1 a component boundary needs, and the
/// sidebar's edge is how the sidebar is found. `#707070` is the same grey one step
/// darker, and it measures 3.61:1.
pub const CLASSIC: Theme = Theme {
    name: "emuterra-classic",
    hex: [
        "#f0f0f0", // surface-0 — the window frame; the lightest surface
        "#e8e8e8", // surface-1 — a panel: the session tree's background
        "#dcdcdc", // surface-2 — a bar: the toolbar, the window chrome
        "#cdcdcd", // surface-3 — raised: the menu bar, a hovered button's plate
        "#ffffff", // sunken — the content well, the active tab, a pressed fill
        "#101010", // scrim — a light theme's veil still darkens the window
        "#707070", // border (3.61 on surface-2, 4.04 on surface-1; `#808080` is 2.88)
        "#0a246a", // accent — the classic navy: the focus ring, the selected row's bar
        "#316ac5", // accent-muted — the selected row's fill; white on it is 5.25:1
        "#176b2a", // success (5.40 on surface-1; the checklist's `done` word is text)
        "#7a5605", // warning (4.84 on surface-2, the tightest pair in the theme)
        "#a62c20", // danger (5.10 on surface-2, 6.14 on surface-0)
        "#1a1a1a", // text-primary (10.95 on surface-3, 17.40 on sunken)
        "#4f4f4f", // text-muted (5.15 on surface-3, 7.19 on surface-0)
        "#ffffff", // text-on-accent — white, because the tinted fills are dark
        "#0b4f9c", // icon-blue  (5.86 on surface-2, 5.06 on surface-3)
        "#1f6b3a", // icon-green (4.75 / 4.10)
        "#7a5209", // icon-amber (5.04 / 4.35)
        "#a32014", // icon-red   (5.52 / 4.76)
        "#5a3aa6", // icon-violet(5.91 / 5.10)
        "#4a4f55", // icon-grey  (6.03 / 5.20)
    ],
    // Half, like every other theme: the veil's job is the same in all six.
    scrim_alpha: 184,
};

/// Every theme, in the order the CLI lists them.
pub const ALL_THEMES: &[Theme] = &[DARK, LIGHT, SOLARIZED, DRACULA, ONE_DARK, CLASSIC];

/// How many themes [`ALL_THEMES`] holds.
///
/// The number is not a second source of truth in practice:
/// `the_names_are_read_out_of_the_theme_table` fails the build if it stops matching, and a
/// theme added *without* it fails to compile at all, because the loop writes past the end
/// of the array.
pub const THEME_COUNT: usize = 6;

/// The theme [`resolve`] falls back to, by name — `ui.theme`'s default in the schema.
///
/// The default is `DARK.name` and not the literal `"emuterra-dark"`, because the schema is
/// built in a `const` and this is the same fact written twice otherwise: a renamed theme
/// would leave `defaults.rs` accepting a name nothing defines, which is the failure this
/// whole file was written to end.
pub const DEFAULT_THEME: &str = DARK.name;

/// Every theme's name, in [`ALL_THEMES`]'s order.
///
/// **Read out of the table above, not typed beside it.** `Spec::allowed` for `ui.theme` is
/// a `&'static [&'static str]` and the schema is a `const`, so the list cannot be built at
/// run time; this is a `const fn` over [`ALL_THEMES`] instead of a second copy of the
/// names that a rename would leave behind. The five names were written out twice for
/// months — here and in `defaults.rs` — and the test that compares them
/// (`every_theme_the_schema_accepts_is_defined` in `tests/theme_contrast.rs`) was the only
/// thing standing between the two copies and a wrong value.
pub const ALL_THEME_NAMES: &[&str] = &names_in_order();

/// [`ALL_THEMES`]'s names, copied into a fixed-size array.
///
/// A `while` and not an iterator: iterator adapters are not usable in a `const fn`, and
/// this one has to be — `Spec::allowed` is a `&'static [&'static str]` built inside the
/// schema `const`.
const fn names_in_order() -> [&'static str; THEME_COUNT] {
    let mut out = [""; THEME_COUNT];
    let mut i = 0;
    while i < ALL_THEMES.len() {
        out[i] = ALL_THEMES[i].name;
        i += 1;
    }
    out
}

/// The theme used when the requested one is unknown: [`DEFAULT_THEME`].
///
/// A fallback rather than a panic, because a window that refuses to appear over a typo in a
/// config file is worse than one drawn at the default theme. The name that was asked for
/// is **not** lost: [`resolve`] returns it in [`Resolved::problem`], and the GUI shows that
/// in the status strip's ⚠ note.
pub fn fallback() -> &'static Theme {
    &DARK
}

/// A theme resolution: the themes chosen, and what was wrong with the request if anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub theme: &'static Theme,
    /// `None` when the request was honoured.
    ///
    /// A `Some` here is **not** a warning to be swallowed: the GUI turns it into the
    /// status strip's ⚠ note, because a theme that silently did not apply is the same class
    /// of defect as the names that named a file which did not exist.
    pub problem: Option<String>,
}

/// The theme `name` names, falling back to [`Role::Dark`] and saying why.
///
/// A theme the user's `themes.toml` defines wins over a built-in of the same name; see
/// [`refresh_user_themes`].
pub fn resolve(name: &str) -> Resolved {
    let user = user_theme(name);
    match user.or_else(|| ALL_THEMES.iter().find(|t| t.name == name)) {
        Some(t) => Resolved {
            theme: t,
            problem: None,
        },
        None => Resolved {
            theme: fallback(),
            problem: Some(format!(
                "theme `{name}` is not defined; {} are. Drawn with `{}`.",
                selectable_names().join(", "),
                fallback().name
            )),
        },
    }
}

/// The theme names, for an error message and for the CLI's list.
///
/// The same slice [`ALL_THEME_NAMES`] holds, returned as an owned `Vec` because every
/// caller wants to iterate it or print it and none of them wants to hand a `&'static`
/// around. It is a **copy** of the table, never a second list: `names()` and
/// `ALL_THEME_NAMES` cannot disagree.
pub fn names() -> Vec<&'static str> {
    ALL_THEME_NAMES.to_vec()
}

// ── user themes (`themes.toml`) ──────────────────────────────────────────────────

/// What a `themes.toml` gave: the themes that passed, and one sentence per refusal.
#[derive(Debug, Clone, Default)]
pub struct UserThemes {
    /// Themes that parsed and met the same contrast audit the built-ins meet.
    pub themes: Vec<&'static Theme>,
    /// Why a theme (or the whole file) was not applied, in the catalogue's words.
    pub notes: Vec<String>,
}

/// The one slot of user themes: the text it was parsed from, and the result. The
/// window has one config directory, and the last `themes.toml` read is the one in force.
static USER: std::sync::Mutex<Option<(String, UserThemes)>> = std::sync::Mutex::new(None);

fn user_slot() -> std::sync::MutexGuard<'static, Option<(String, UserThemes)>> {
    USER.lock().unwrap_or_else(|e| e.into_inner())
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

/// `#rrggbb`, exactly, lower-cased — the one spelling `themes.toml` is written in.
fn strict_hex(value: &str) -> Option<String> {
    let v = value.trim();
    let digits = v.strip_prefix('#')?;
    (digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit()))
        .then(|| v.to_ascii_lowercase())
}

/// Parses the text of a `themes.toml`: one `[name]` table per theme, `role = "#rrggbb"`
/// per role (the format [`write_themes_toml`] writes), plus `scrim-alpha`.
///
/// A role the table leaves out is inherited from the built-in of the same name, or from
/// the default theme for a new name. A theme with an unknown key, a bad colour or a pair
/// below the audit's level is **refused** — it is left out and the notes say why; the
/// other themes in the file are unaffected. A file that is not TOML gives no themes and
/// one note.
pub fn parse_user_themes(text: &str) -> UserThemes {
    let mut out = UserThemes::default();
    let doc: toml::Table = match toml::from_str(text) {
        Ok(d) => d,
        Err(e) => {
            out.notes.push(crate::tr!(
                "themes.malformed",
                "why" => e.message().lines().next().unwrap_or("")
            ));
            return out;
        }
    };
    'themes: for (name, body) in &doc {
        let Some(table) = body.as_table() else {
            out.notes
                .push(crate::tr!("themes.not-a-table", "theme" => name.as_str()));
            continue;
        };
        let base = ALL_THEMES
            .iter()
            .find(|t| t.name == name.as_str())
            .unwrap_or_else(fallback);
        let mut hex: Vec<String> = base.hex.iter().map(|h| (*h).to_string()).collect();
        let mut scrim_alpha = base.scrim_alpha;
        for (key, value) in table {
            if key == "scrim-alpha" {
                match value.as_integer().and_then(|n| u8::try_from(n).ok()) {
                    Some(a) => scrim_alpha = a,
                    None => {
                        out.notes.push(crate::tr!(
                            "themes.bad-value",
                            "theme" => name.as_str(),
                            "key" => key.as_str(),
                            "value" => value.to_string().as_str()
                        ));
                        continue 'themes;
                    }
                }
                continue;
            }
            let Some(role) = Role::from_key(key) else {
                out.notes.push(crate::tr!(
                    "themes.unknown-role",
                    "theme" => name.as_str(),
                    "key" => key.as_str()
                ));
                continue 'themes;
            };
            match value.as_str().and_then(strict_hex) {
                Some(h) => hex[role_index(role)] = h,
                None => {
                    out.notes.push(crate::tr!(
                        "themes.bad-value",
                        "theme" => name.as_str(),
                        "key" => key.as_str(),
                        "value" => value.as_str().map_or_else(|| value.to_string(), str::to_string).as_str()
                    ));
                    continue 'themes;
                }
            }
        }
        let mut fixed = [""; 21];
        for (slot, h) in fixed.iter_mut().zip(hex) {
            *slot = leak(h);
        }
        let theme = Theme {
            name: leak(name.clone()),
            hex: fixed,
            scrim_alpha,
        };
        if let Some(f) = audit(&theme).first() {
            out.notes.push(crate::tr!(
                "themes.contrast",
                "theme" => name.as_str(),
                "fg" => f.fg.key(),
                "bg" => f.bg.key(),
                "got" => f.ratio.map_or_else(|| "?".to_string(), |r| format!("{r:.2}")).as_str(),
                "need" => format!("{:.2}", f.level.need()).as_str()
            ));
            continue;
        }
        out.themes.push(Box::leak(Box::new(theme)));
    }
    out
}

/// Reads `file` (a `themes.toml`) into the user-theme slot. A missing file empties the
/// slot; unchanged text is not parsed again, so a reload does not allocate a second copy.
pub fn refresh_user_themes(file: &std::path::Path) {
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            *user_slot() = None;
            return;
        }
        Err(e) => {
            let mut parsed = UserThemes::default();
            parsed
                .notes
                .push(crate::tr!("themes.malformed", "why" => e.to_string().as_str()));
            *user_slot() = Some((format!("<unreadable: {e}>"), parsed));
            return;
        }
    };
    let mut slot = user_slot();
    if slot.as_ref().is_some_and(|(cached, _)| *cached == text) {
        return;
    }
    let parsed = parse_user_themes(&text);
    *slot = Some((text, parsed));
}

fn user_theme(name: &str) -> Option<&'static Theme> {
    user_slot()
        .as_ref()?
        .1
        .themes
        .iter()
        .find(|t| t.name == name)
        .copied()
}

/// The names of the user themes now in force.
pub fn user_theme_names() -> Vec<&'static str> {
    user_slot()
        .as_ref()
        .map(|(_, u)| u.themes.iter().map(|t| t.name).collect())
        .unwrap_or_default()
}

/// Every name `ui.theme` accepts: the built-ins, then the user's new names.
///
/// **The one function** the settings validator, the Settings page's select and
/// [`resolve`]'s message share; [`ALL_THEME_NAMES`] stays the schema's `const` list of
/// built-ins and the fallback when no `themes.toml` is read.
pub fn selectable_names() -> Vec<&'static str> {
    let mut names = names();
    for n in user_theme_names() {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    names
}

/// The refusals of the last `themes.toml`, joined for the status strip; `None` when
/// there are none.
pub fn user_theme_notes_joined() -> Option<String> {
    let slot = user_slot();
    let notes = &slot.as_ref()?.1.notes;
    (!notes.is_empty()).then(|| notes.join(" · "))
}

// ── WCAG 2.1 ────────────────────────────────────────────────────────────────────

/// The relative luminance below which a theme counts as **dark**.
///
/// ## Why it is here and not in the window
///
/// It is a fact about a **theme** — "how dark is this theme" — and the window is
/// one of its readers. It decides from the theme's `surface-0`, because that is
/// the colour the title bar sits against.
///
/// ## Why 0.5
///
/// The middle of the 0..=1 range, and a place where no theme of this table is
/// near: the four dark themes measure **0.013 – 0.025** and the light one
/// **0.90**. A threshold anywhere between 0.03 and 0.89 gives the same answer for
/// every theme of today; 0.5 is the middle of that band, so a theme added later is
/// classified the way a person would classify it and not by a number tuned to
/// today's table.
pub const DARK_SURFACE_LUMINANCE: f64 = 0.5;

/// AA for body text.
pub const AA_TEXT: f64 = 4.5;

/// AA for large text and for **UI components** (1.4.11 Non-text Contrast).
pub const AA_LARGE_OR_UI: f64 = 3.0;

/// What a decorative hairline needs.
///
/// **Not** a WCAG figure, and stated here so nobody has to guess which one it is. A
/// separator line carries no information on its own — the two regions it divides do — so
/// 1.4.11 does not apply to it. 1.5:1 is this project's own floor for "you can see it",
/// chosen because a hairline below that is invisible on a panel of its own colour, which
/// is the failure it exists to prevent.
pub const DECORATIVE: f64 = 1.5;

/// How strictly a pair must be separated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// Body text: [`AA_TEXT`].
    Text,
    /// Large text, a focus ring, a selected row, a component's boundary: [`AA_LARGE_OR_UI`].
    Ui,
    /// A hairline: [`DECORATIVE`].
    Hairline,
}

impl Level {
    /// The ratio this level requires.
    pub const fn need(self) -> f64 {
        match self {
            Level::Text => AA_TEXT,
            Level::Ui => AA_LARGE_OR_UI,
            Level::Hairline => DECORATIVE,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Level::Text => "AA text (4.5:1)",
            Level::Ui => "AA UI component (3:1)",
            Level::Hairline => "decorative hairline (1.5:1, this project's own floor)",
        }
    }
}

/// The sRGB relative luminance of one channel, 0..=1.
///
/// The WCAG formula verbatim: a channel at or below 0.04045 is `c / 12.92` and everything
/// above it is `((c + 0.055) / 1.055) ^ 2.4`. The 0.04045 boundary is the standard's, and
/// it is *not* the 0.04045 that a naive `c <= 0.03928` formula uses — a difference that
/// moves a ratio by a few thousandths, which is why it is written the way the standard
/// writes it.
pub fn channel_luminance(c: f64) -> f64 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// The relative luminance of `#rrggbb`, 0..=1.
///
/// `0.2126 R + 0.7152 G + 0.0722 B` — WCAG 2.1's coefficients, in that order, from the
/// standard.
pub fn relative_luminance(hex: &str) -> Option<f64> {
    let (r, g, b) = rgb(hex)?;
    Some(
        0.2126 * channel_luminance(r)
            + 0.7152 * channel_luminance(g)
            + 0.0722 * channel_luminance(b),
    )
}

/// `(r, g, b)` in 0..=1 from `#rgb` or `#rrggbb`.
pub fn rgb(hex: &str) -> Option<(f64, f64, f64)> {
    let digits: Vec<u32> = hex
        .trim()
        .strip_prefix('#')?
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_digit(16))
        .collect::<Option<Vec<u32>>>()?;
    let v = match digits.len() {
        3 => [digits[0] * 17, digits[1] * 17, digits[2] * 17],
        6 => [
            digits[0] * 16 + digits[1],
            digits[2] * 16 + digits[3],
            digits[4] * 16 + digits[5],
        ],
        // The same refusal `emuterra-ui`'s `hex_to_rgba` makes: guessing which half of an
        // `#rgba` is the alpha would be worse than not accepting it.
        _ => return None,
    };
    Some((
        f64::from(v[0]) / 255.0,
        f64::from(v[1]) / 255.0,
        f64::from(v[2]) / 255.0,
    ))
}

/// The WCAG contrast ratio between two colours, 1.0..=21.0.
///
/// `(L_lighter + 0.05) / (L_darker + 0.05)`. It is **symmetric** — the order of the
/// arguments does not matter — and it returns `None` rather than a wrong number when a
/// colour cannot be parsed, because a `0.0` here would make every theme pass.
pub fn contrast_ratio(a: &str, b: &str) -> Option<f64> {
    let (la, lb) = (relative_luminance(a)?, relative_luminance(b)?);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    Some((hi + 0.05) / (lo + 0.05))
}

/// A pair the chrome actually draws, and what it has to achieve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair {
    pub fg: Role,
    pub bg: Role,
    pub level: Level,
}

impl Pair {
    /// The sentence a failure prints: what is drawn where, and by how much it misses.
    pub fn failure(&self, theme: &Theme) -> String {
        let got = contrast_ratio(theme.hex_of(self.fg), theme.hex_of(self.bg)).unwrap_or(0.0);
        format!(
            "{theme} {} on {} is {got:.2}:1, needs {:.2}:1 ({})",
            self.fg,
            self.bg,
            self.level.need(),
            self.level.as_str(),
        )
    }
}

/// Every pair the chrome draws, with the level each one has to reach.
///
/// **This table is the definition of the rule, not an example of it.** A theme that passes
/// all 42 is accessible in every combination this application paints; one that adds a role
/// without adding its pairs is checked for completeness by
/// `every_role_appears_in_at_least_one_pair`.
pub const PAIRS: &[Pair] = &[
    // Body text on every surface it is drawn on. Five, because a window has five planes
    // and text that passes on one of them and not another is the normal outcome.
    Pair {
        fg: Role::TextPrimary,
        bg: Role::Surface0,
        level: Level::Text,
    },
    Pair {
        fg: Role::TextPrimary,
        bg: Role::Surface1,
        level: Level::Text,
    },
    Pair {
        fg: Role::TextPrimary,
        bg: Role::Surface2,
        level: Level::Text,
    },
    Pair {
        fg: Role::TextPrimary,
        bg: Role::Surface3,
        level: Level::Text,
    },
    Pair {
        fg: Role::TextPrimary,
        bg: Role::Sunken,
        level: Level::Text,
    },
    // Secondary text: the tree's host names, the status strip's session label. **Not** on
    // `sunken`, because nothing muted is drawn in the content well — a dim note in the
    // middle of a log is a bug, not a style.
    Pair {
        fg: Role::TextMuted,
        bg: Role::Surface0,
        level: Level::Text,
    },
    Pair {
        fg: Role::TextMuted,
        bg: Role::Surface1,
        level: Level::Text,
    },
    Pair {
        fg: Role::TextMuted,
        bg: Role::Surface2,
        level: Level::Text,
    },
    Pair {
        fg: Role::TextMuted,
        bg: Role::Surface3,
        level: Level::Text,
    },
    // Text on a tinted surface. **Three of these five were the status chips and are
    // gone**: the date chip on `accent_muted`, the time chip on `success` and the path
    // chip on `warning` are the three pairs that measured 3.88, 4.02 and **1.45**:1 — the
    // worst WCAG failures the audit ever found, in the part of the window a person reads
    // first. The bar is one `surface_2` strip now with an 8 px state dot, so there is no
    // chip left to fail and no chip left to audit.
    //
    // What is **kept** and why:
    //
    //  * `text_on_accent` on `accent` and on `danger` — the focus-ring label and the
    //    context menu's selected row, both drawn as text on a tinted plate.
    //  * `text_on_accent` on `accent_muted` — still drawn, by the **F12 overlay**
    //    (`paint_overlay` fills an `accent_muted` panel and writes `text_on_accent` on
    //    it). It is the same pair the date chip used to need and it is needed by
    //    something that still exists, so removing it would drop a check on a real
    //    combination rather than drop a dead one.
    Pair {
        fg: Role::TextOnAccent,
        bg: Role::Accent,
        level: Level::Text,
    },
    Pair {
        fg: Role::TextOnAccent,
        bg: Role::AccentMuted,
        level: Level::Text,
    },
    Pair {
        fg: Role::TextOnAccent,
        bg: Role::Danger,
        level: Level::Text,
    },
    // ── the state dot ──────────────────────────────────────────────────
    //
    // `success` is the bottom bar's dot **and** the 6 px dot over a connected host's icon,
    // so it is drawn on two surfaces and both are audited. `Level::Ui` (3:1), not
    // `Level::Text`: a dot that carries meaning beside a **label** is a graphical object
    // under WCAG 1.4.11, exactly as the icon roles are — and the tree's `success` on
    // `surface-1` is the pair with the least room in the table, at **3.97:1** in
    // `emuterra-light`, which is why it is measured here and not assumed.
    //
    // These two pairs are what replaced `text_on_accent` on `success`: the chip is gone
    // and the colour it carried is not.
    Pair {
        fg: Role::Success,
        bg: Role::Surface1,
        level: Level::Ui,
    },
    Pair {
        fg: Role::Success,
        bg: Role::Surface2,
        level: Level::Ui,
    },
    // The accent as a **component**: the 2 px focus ring, the selected row, the folder
    // mark. 3:1 is WCAG 1.4.11, and it applies because the focus ring is the only thing
    // that says where the keyboard is.
    Pair {
        fg: Role::Accent,
        bg: Role::Surface0,
        level: Level::Ui,
    },
    Pair {
        fg: Role::Accent,
        bg: Role::Surface2,
        level: Level::Ui,
    },
    Pair {
        fg: Role::Accent,
        bg: Role::Sunken,
        level: Level::Ui,
    },
    // ── the selected tree row ───────────────────────────────────────
    //
    // Two pairs, and both of them exist because a measurement **refused** the obvious
    // drawing. Written out here so the next person does not put them back.
    //
    // **`accent` on `surface-1`** is the selected row's 2 px bar. It is drawn on the
    // sidebar band and **not** on the row's own fill, because `accent` on `accent-muted`
    // measures 1.26:1 in `emuterra-dark`, 1.02 in `emuterra-light` and at most **2.71**
    // in the six — under the 3:1 a component has to reach. On `surface-1` it is
    // 4.45–11.63:1. The fill starts where the bar ends for the same reason.
    Pair {
        fg: Role::Accent,
        bg: Role::Surface1,
        level: Level::Ui,
    },
    // **`success` on `surface-0`** is the "connected" dot on a **selected** row. The dot
    // sits over the host icon, and on a selected row the icon gets a `surface-0` plate
    // under it: `success` on `accent-muted` measures 1.02–1.67:1 and an icon role on it
    // 1.01–2.06:1 across the six themes, so a selected row would otherwise lose both its
    // icon and the one state that says the session is live. On `surface-0` both clear 3:1
    // with room (5.20–10.38 for `success`).
    Pair {
        fg: Role::Success,
        bg: Role::Surface0,
        level: Level::Ui,
    },
    // A border between two panels is a **component boundary**, so 3:1, not the hairline
    // floor: the sidebar's edge is how you find the sidebar.
    Pair {
        fg: Role::Border,
        bg: Role::Surface1,
        level: Level::Ui,
    },
    Pair {
        fg: Role::Border,
        bg: Role::Surface2,
        level: Level::Ui,
    },
    // An error is text, so `danger` on a surface is Text; a warning used as a label is
    // the same.
    Pair {
        fg: Role::Danger,
        bg: Role::Surface0,
        level: Level::Text,
    },
    Pair {
        fg: Role::Danger,
        bg: Role::Surface2,
        level: Level::Text,
    },
    Pair {
        fg: Role::Warning,
        bg: Role::Surface2,
        level: Level::Text,
    },
    // The two decorative hairlines.
    Pair {
        fg: Role::Border,
        bg: Role::Surface0,
        level: Level::Hairline,
    },
    Pair {
        fg: Role::Border,
        bg: Role::Surface3,
        level: Level::Hairline,
    },
    // ## The scrim, and why the pair is the **border** and not the panel's surface
    //
    // The dim is the `scrim` role laid over every band except the panel's own
    // rectangle. What separates the panel from the dimmed window is the panel's
    // **hairline**, and that hairline is `border` — so the pair that has to reach
    // the decorative floor is `border` on `scrim`, and that is the pair the window
    // draws.
    //
    // The reason is the panel's own colour: the dark theme's `surface-1` is
    // `#252526`, whose relative luminance is 0.0185, and the best a darkening
    // scrim can do is pure black, which measures `(0.0185 + 0.05) / (0 + 0.05) =
    // 1.37:1` — short of the 1.5:1 floor. The other two dark themes measure 1.33:1
    // and 1.36:1.
    //
    // The choice made here is the one that can be drawn and that means something:
    // the veil is a **dark** colour, and the panel's hairline is what has to be
    // visible against it. `tests/theme_contrast.rs` measures all six themes'
    // `border`-on-`scrim` ratios, and it records the unreachable
    // `surface-1`-on-`scrim` ratios beside them.
    Pair {
        fg: Role::Border,
        bg: Role::Scrim,
        level: Level::Hairline,
    },
    // ── the icon roles ───────────────────────────────────────────────
    //
    // Twelve pairs, not six: a toolbar button sits on `surface-2` at rest and on the
    // `surface-3` hover plate under the pointer, and an icon that clears 3:1 on the band
    // and fails it on the plate is legible only when nothing is happening. Both are
    // drawn, so both are audited.
    //
    // **`Level::Ui` (3:1), not `Level::Text` (4.5:1).** WCAG 1.4.11 Non-text Contrast:
    // an icon beside a text label is a graphical object, and every icon here *is* beside
    // a label. The label itself is audited at `Level::Text` above, which is where 4.5:1
    // is enforced.
    Pair {
        fg: Role::IconBlue,
        bg: Role::Surface2,
        level: Level::Ui,
    },
    Pair {
        fg: Role::IconBlue,
        bg: Role::Surface3,
        level: Level::Ui,
    },
    Pair {
        fg: Role::IconGreen,
        bg: Role::Surface2,
        level: Level::Ui,
    },
    Pair {
        fg: Role::IconGreen,
        bg: Role::Surface3,
        level: Level::Ui,
    },
    Pair {
        fg: Role::IconAmber,
        bg: Role::Surface2,
        level: Level::Ui,
    },
    Pair {
        fg: Role::IconAmber,
        bg: Role::Surface3,
        level: Level::Ui,
    },
    Pair {
        fg: Role::IconRed,
        bg: Role::Surface2,
        level: Level::Ui,
    },
    Pair {
        fg: Role::IconRed,
        bg: Role::Surface3,
        level: Level::Ui,
    },
    Pair {
        fg: Role::IconViolet,
        bg: Role::Surface2,
        level: Level::Ui,
    },
    Pair {
        fg: Role::IconViolet,
        bg: Role::Surface3,
        level: Level::Ui,
    },
    Pair {
        fg: Role::IconGrey,
        bg: Role::Surface2,
        level: Level::Ui,
    },
    Pair {
        fg: Role::IconGrey,
        bg: Role::Surface3,
        level: Level::Ui,
    },
    // The folder checklist's rows: a host's state is a **word drawn in a colour**
    // on the panel's own `surface-1` — `warning` for running, `success` for done,
    // `danger` for failed — so each is text and has to reach the text level. The
    // word is there too: colour is never the only signal.
    Pair {
        fg: Role::Warning,
        bg: Role::Surface1,
        level: Level::Text,
    },
    Pair {
        fg: Role::Success,
        bg: Role::Surface1,
        level: Level::Text,
    },
    Pair {
        fg: Role::Danger,
        bg: Role::Surface1,
        level: Level::Text,
    },
];

/// One pair of one theme that missed its level.
#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub theme: &'static str,
    pub fg: Role,
    pub bg: Role,
    pub level: Level,
    /// `None` when a hex could not be parsed — which is itself a finding, not a pass.
    pub ratio: Option<f64>,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.ratio {
            Some(r) => write!(
                f,
                "{} {} on {} is {r:.2}:1, needs {:.2}:1 ({})",
                self.theme,
                self.fg,
                self.bg,
                self.level.need(),
                self.level.as_str()
            ),
            None => write!(
                f,
                "{} {} or {} is not a colour this file can read, so the pair cannot be \
                 checked at all",
                self.theme, self.fg, self.bg
            ),
        }
    }
}

/// Every way `theme` misses [`PAIRS`].
pub fn audit(theme: &Theme) -> Vec<Finding> {
    PAIRS
        .iter()
        .filter_map(|p| {
            let ratio = contrast_ratio(theme.hex_of(p.fg), theme.hex_of(p.bg));
            let ok = ratio.is_some_and(|r| r >= p.level.need());
            (!ok).then_some(Finding {
                theme: theme.name,
                fg: p.fg,
                bg: p.bg,
                level: p.level,
                ratio,
            })
        })
        .collect()
}

/// Every theme's findings, flattened.
pub fn audit_all() -> Vec<Finding> {
    ALL_THEMES.iter().flat_map(audit).collect()
}

// ── the terminal palette ──────────────────────────────────────────────────────────

/// A **terminal palette**: the sixteen ANSI colours, the default text colour, the
/// background and the cursor.
///
/// ## Why this is not a [`Theme`]
///
/// A theme is twenty **semantic roles** — "a bar", "a panel", "the accent" — and
/// the window's chrome is built out of those. A terminal palette is sixteen
/// **indices a remote program chose**: SGR 31 is index 1 whatever index 1 means
/// here, and there is nothing semantic about it. Forcing one into `Theme` would
/// have made all six chrome themes carry nineteen values nobody sets, and it
/// would have made `ui.theme` a switch for two unrelated decisions.
///
/// So: two tables, two keys, one per decision. `terminal.palette` names this one.
///
/// ## Why it lives in this file at all
///
/// The schema's `terminal.palette` enum reads [`ALL_PALETTE_NAMES`], a `const fn`
/// over this table, for the same reason `ui.theme`'s does — a second list of
/// names is a second thing to forget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub name: &'static str,
    /// Indices 0..=7: black, red, green, yellow, blue, magenta, cyan, white.
    pub normal: [&'static str; 8],
    /// Indices 8..=15: the bright column. `terminal.bold_is_bright` is how a
    /// program gets from one to the other.
    pub bright: [&'static str; 8],
    /// What `Color::Default` resolves to for text.
    pub fg: &'static str,
    /// The well behind the grid.
    pub bg: &'static str,
    /// The caret, and nothing else.
    pub cursor: &'static str,
}

impl Palette {
    /// The colour at an **xterm index** 0..=15.
    ///
    /// Indexed by the number a program sends, so SGR 30 and SGR 90 cannot be made
    /// to disagree about which column is which by a table written out twice.
    pub const fn hex_at(&self, index: u8) -> &'static str {
        if (index as usize) < 8 {
            self.normal[index as usize]
        } else {
            self.bright[(index as usize) - 8]
        }
    }

    /// The hex of a [`PaletteSlot`], whatever kind it is.
    pub const fn hex_of(&self, slot: PaletteSlot) -> &'static str {
        match slot {
            PaletteSlot::Ansi(i) => self.hex_at(i),
            PaletteSlot::Fg => self.fg,
            PaletteSlot::Bg => self.bg,
            PaletteSlot::Cursor => self.cursor,
        }
    }

    /// One slot as **linear** RGBA, the form a vertex buffer holds.
    ///
    /// ## Why it is here and not at the three call sites
    ///
    /// Three callers need it — the renderer's [`RenderMetrics`] background and
    /// foreground, the chrome's terminal well (`ChromeConfig::terminal_background`)
    /// and the caret — and a "parse this hex" written three times is three places
    /// for the **sRGB/linear** mistake to be made in one of them.
    ///
    /// `None` for a hex this file cannot read, rather than a colour nobody chose.
    pub fn rgba(&self, slot: PaletteSlot) -> Option<[f32; 4]> {
        crate::colour::hex_to_rgba(self.hex_of(slot))
    }
}

/// One thing a terminal draws, and therefore one thing the audit has a pair for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteSlot {
    /// An ANSI index, 0..=15.
    Ansi(u8),
    /// The default text colour.
    Fg,
    /// The background. It is a **background**, so it is never the foreground of a
    /// pair; the slot exists so the other pairs can name what they are drawn on.
    Bg,
    /// The caret.
    Cursor,
}

impl PaletteSlot {
    /// `(foreground, background)` for this slot on `palette`.
    ///
    /// [`PaletteSlot::Bg`] has no pair and returns `(bg, bg)` — a ratio of 1.00
    /// against itself, which is what makes it a no-op rather than a special case
    /// in the contrast check loop.
    pub const fn colours(self, palette: &Palette) -> (&'static str, &'static str) {
        (palette.hex_of(self), palette.bg)
    }

    /// The name a failure is printed under.
    pub const fn what(self) -> &'static str {
        match self {
            PaletteSlot::Ansi(0) => "black",
            PaletteSlot::Ansi(1) => "red",
            PaletteSlot::Ansi(2) => "green",
            PaletteSlot::Ansi(3) => "yellow",
            PaletteSlot::Ansi(4) => "blue",
            PaletteSlot::Ansi(5) => "magenta",
            PaletteSlot::Ansi(6) => "cyan",
            PaletteSlot::Ansi(7) => "white",
            PaletteSlot::Ansi(8) => "bright black",
            PaletteSlot::Ansi(9) => "bright red",
            PaletteSlot::Ansi(10) => "bright green",
            PaletteSlot::Ansi(11) => "bright yellow",
            PaletteSlot::Ansi(12) => "bright blue",
            PaletteSlot::Ansi(13) => "bright magenta",
            PaletteSlot::Ansi(14) => "bright cyan",
            PaletteSlot::Ansi(15) => "bright white",
            PaletteSlot::Fg => "default text",
            PaletteSlot::Bg => "background",
            PaletteSlot::Cursor => "cursor",
            // An index this file has no name for is still printable: a palette
            // table that grew a column would not be a mystery.
            PaletteSlot::Ansi(_) => "ansi",
        }
    }
}

/// The usual palette, the terminal's shipped default.
const CLASSIC_DARK: Palette = Palette {
    name: "classic-dark",
    normal: [
        "#1E1E1E", "#FF6060", // red     5.63:1
        "#0EB16C", // green   5.97:1
        "#BEBE12", // yellow  8.39:1
        "#1296BE", // blue    4.87:1
        "#FF4DFF", // magenta 6.16:1
        "#54CCEF", // cyan    8.94:1
        "#CCCCCC", // white  10.38:1
    ],
    bright: [
        "#808080", // bright black   4.22:1 — short of 4.5, above 3.0
        "#FF8080", // bright red     6.87:1
        "#18ED93", // bright green  10.78:1
        "#DEDC12", // bright yellow 11.39:1
        "#1BBAE9", // bright blue    7.34:1
        "#FF7DFF", // bright magenta 7.64:1
        "#8EDDF4", // bright cyan   10.95:1
        "#CCCCCC", // bright white  10.38:1 — the same value, not a copy
    ],
    fg: "#ECECEC", // 14.11:1 on the background
    bg: "#1E1E1E",
    cursor: "#B4B4C0", //  8.12:1 on the background
};

/// Every palette, in the order the CLI lists them.
///
/// **One palette today.** Not an oversight and not a placeholder: The table and the
/// key exist so that a second is a row and a name rather than a new mechanism.
pub const ALL_PALETTES: &[Palette] = &[CLASSIC_DARK];

/// How many palettes [`ALL_PALETTES`] holds. See [`ALL_THEME_COUNT`]'s twin.
pub const PALETTE_COUNT: usize = 1;

/// The palette `terminal.palette` falls back to.
pub const DEFAULT_PALETTE: &str = CLASSIC_DARK.name;

/// Every palette's name, read out of [`ALL_PALETTES`] rather than written beside it.
pub const ALL_PALETTE_NAMES: &[&str] = &palette_names_in_order();

const fn palette_names_in_order() -> [&'static str; PALETTE_COUNT] {
    let mut out = [""; PALETTE_COUNT];
    let mut i = 0;
    while i < ALL_PALETTES.len() {
        out[i] = ALL_PALETTES[i].name;
        i += 1;
    }
    out
}

/// The palette names, for an error message and for the CLI's list.
pub fn palette_names() -> Vec<&'static str> {
    ALL_PALETTE_NAMES.to_vec()
}

/// The palette used when the requested one is unknown: [`DEFAULT_PALETTE`].
pub fn palette_fallback() -> &'static Palette {
    &CLASSIC_DARK
}

/// A palette resolution: the palette chosen, and what was wrong with the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPalette {
    pub palette: &'static Palette,
    /// `None` when the request was honoured.
    ///
    /// A `Some` here is **not** a warning to be swallowed: the GUI shows it in the
    /// status strip, for the reason `themes::Resolved::problem` gives — a palette
    /// that silently did not apply is the same class of defect as the theme names that
    /// named a file which did not exist.
    pub problem: Option<String>,
}

/// The palette `name` names, falling back to [`DEFAULT_PALETTE`] and saying why.
pub fn resolve_palette(name: &str) -> ResolvedPalette {
    match ALL_PALETTES.iter().find(|p| p.name == name) {
        Some(p) => ResolvedPalette {
            palette: p,
            problem: None,
        },
        None => ResolvedPalette {
            palette: palette_fallback(),
            problem: Some(format!(
                "palette `{name}` is not defined; {} are. Drawn with `{}`.",
                ALL_PALETTES
                    .iter()
                    .map(|p| p.name)
                    .collect::<Vec<_>>()
                    .join(", "),
                palette_fallback().name
            )),
        },
    }
}

/// A pair the **terminal** draws: a slot against the background.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PalettePair {
    pub slot: PaletteSlot,
    pub level: Level,
    /// Why this pair is not held to `level`, when it is not.
    ///
    /// `None` for every audited pair. Present for the two greys, with the reason
    /// that was measured rather than asserted — and the pairs themselves are the
    /// only place a palette may be exempt, so an exemption is a **row somebody
    /// wrote down** rather than a value somebody picked.
    pub exempt: Option<&'static str>,
}

/// Every pair the terminal draws, with the level each one has to reach.
///
/// ## The table is the rule, not an example
///
/// Eighteen rows for a palette: the sixteen ANSI colours, the default text and the
/// cursor, all against the background. A second palette added later is audited by
/// this same table without being told anything.
///
/// ## Why two rows are exempt, and what the exemption is *not*
///
/// | row | hex | on `#1E1E1E` | why it is exempt |
/// |-----|-----|-------------|-----------------|
/// | SGR 30 `black` | `#1E1E1E` | **1.00:1** | the colour *is* the background |
/// | SGR 90 `bright black` | `#808080` | **4.22:1** | short of 4.5, above [`AA_LARGE_OR_UI`] |
///
/// Neither is a licence for anything else. `black` at 1.00:1 is the case every
/// terminal has and none escapes: a program that asks for SGR 30 is asking for its
/// output to *vanish*, so lightening the colour would repaint a program's own
/// choice — which is exactly what must not
/// happen by default. `bright black` misses AA by 0.28 and clears the
/// non-text threshold comfortably.
///
/// **The exemption is per-slot and named.** `tests/theme_contrast.rs`
/// (`the_two_greys_that_cannot_reach_text_level_are_named_and_measured`) asserts
/// that the exempt set is *exactly* these two and re-measures both ratios to two
/// decimals, so a palette that changed one of them fails a test rather than
/// leaving a stale sentence in a comment.
pub const PALETTE_PAIRS: &[PalettePair] = &[
    PalettePair {
        slot: PaletteSlot::Ansi(0),
        level: Level::Ui,
        exempt: Some(
            "the classic black is its background: 1.00:1, and a program asking \
                      for SGR 30 is asking for the output to vanish",
        ),
    },
    PalettePair {
        slot: PaletteSlot::Ansi(1),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(2),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(3),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(4),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(5),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(6),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(7),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(8),
        level: Level::Ui,
        exempt: Some(
            "4.22:1 on the background: short of AA text by 0.28, clear of the \
                      non-text threshold",
        ),
    },
    PalettePair {
        slot: PaletteSlot::Ansi(9),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(10),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(11),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(12),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(13),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(14),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Ansi(15),
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Fg,
        level: Level::Text,
        exempt: None,
    },
    PalettePair {
        slot: PaletteSlot::Cursor,
        // `Level::Ui`, and for the same reason `Role::Accent`'s focus ring is: the
        // caret is a graphical object under WCAG 1.4.11, not body text. It clears
        // 3:1 by a wide margin (8.12:1) either way.
        level: Level::Ui,
        exempt: None,
    },
];

/// One pair of one palette that missed its level.
#[derive(Debug, Clone, PartialEq)]
pub struct PaletteFinding {
    pub palette: &'static str,
    pub slot: PaletteSlot,
    pub level: Level,
    /// `None` when a hex could not be parsed — which is itself a finding, not a pass.
    pub ratio: Option<f64>,
}

impl fmt::Display for PaletteFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.ratio {
            Some(r) => write!(
                f,
                "{} {} on the background is {r:.2}:1, needs {:.2}:1 ({})",
                self.palette,
                self.slot.what(),
                self.level.need(),
                self.level.as_str()
            ),
            None => write!(
                f,
                "{} {} or the background is not a colour this file can read, so the pair \
                 cannot be checked at all",
                self.palette,
                self.slot.what()
            ),
        }
    }
}

/// Every way `palette` misses [`PALETTE_PAIRS`].
pub fn audit_palette(palette: &Palette) -> Vec<PaletteFinding> {
    PALETTE_PAIRS
        .iter()
        .filter(|p| p.exempt.is_none())
        .filter_map(|p| {
            let (fg, bg) = p.slot.colours(palette);
            let ratio = contrast_ratio(fg, bg);
            let ok = ratio.is_some_and(|r| r >= p.level.need());
            (!ok).then_some(PaletteFinding {
                palette: palette.name,
                slot: p.slot,
                level: p.level,
                ratio,
            })
        })
        .collect()
}

/// Every palette's findings, flattened.
pub fn audit_all_palettes() -> Vec<PaletteFinding> {
    ALL_PALETTES.iter().flat_map(audit_palette).collect()
}

// ── the file a person edits ──────────────────────────────────────────────────────

/// The `themes.toml` a person is invited to edit, written from [`ALL_THEMES`].
///
/// **Generated from the table above, not written beside it.** A hand-maintained copy is a
/// second source for the same fourteen colours and it would drift on the first theme edit —
/// which is precisely the failure that made `ui.theme` name five themes out of a file that
/// did not exist.
///
/// The generated file is a starting point, not the live configuration: an existing file is
/// never overwritten, because a person may have edited it.
pub fn write_themes_toml() -> String {
    let mut out = String::new();
    out.push_str(
        "# Themes for Emuterra. Generated by `emt config schema` from\n\
         # crates/emuterra-session/src/themes.rs — the definitions live in the code so that\n\
         # a theme with a missing role is a compile error rather than a surprise at run time.\n\
         #\n\
         # Every theme here is checked against WCAG 2.1 AA by\n\
         # `cargo test -p emuterra-session --test theme_contrast`. If you edit a value and\n\
         # that test fails, the sentence it prints names the pair and the ratio.\n\
         #\n\
         # Roles, not colours: `surface-2` is \"a bar\", so a role you did not think about\n\
         # (`sunken`, the content well behind an active tab) is already handled.\n\
         #\n\
         # `text-on-accent` is near-black in a dark theme because the chips it sits on are\n\
         # light, and white in the light theme because they are dark. That is deliberate.\n\
         #\n\
         # To try one:  emt config set ui.theme dracula\n\n",
    );
    for theme in ALL_THEMES {
        out.push_str(&format!("[{}]\n", theme.name));
        for role in Role::ALL {
            out.push_str(&format!(
                "\"{}\" = \"{}\"\n",
                role.key(),
                theme.hex_of(role)
            ));
        }
        // The scrim's **alpha**, the one number of a theme that is not a colour.
        // It is written beside the roles rather than in the role's hex, because
        // the hex table is opaque and the audit's arithmetic is about opaque
        // colours.
        out.push_str(&format!("\"scrim-alpha\" = {}\n", theme.scrim_alpha));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_array_length_matches_the_role_match() {
        // A `const` assertion in the module body already covers this at compile time;
        // this one says so in a test result a person reads.
        assert_eq!(Role::ALL.len(), 21);
        assert_eq!(ALL_THEMES.len(), 6);
        for (i, role) in Role::ALL.into_iter().enumerate() {
            assert_eq!(role_index(role), i, "{role} is in the wrong slot");
        }
    }

    /// The names the schema accepts are the names **here**, and the number written in
    /// `THEME_COUNT` is the number of themes in the table.
    ///
    /// `ALL_THEME_NAMES` is filled by a `const fn` over `ALL_THEMES`, so the two cannot
    /// disagree — unless the fixed-size array is the wrong size, which is the one thing
    /// the compiler cannot see. A theme added to the table without raising `THEME_COUNT`
    /// fails here; one added with it and forgotten in `defaults.rs` fails to compile.
    #[test]
    fn the_names_are_read_out_of_the_theme_table() {
        let from_the_table: Vec<&str> = ALL_THEMES.iter().map(|t| t.name).collect();
        assert_eq!(
            ALL_THEME_NAMES,
            from_the_table.as_slice(),
            "the schema would accept names no theme defines, or themes nobody can select"
        );
        assert_eq!(THEME_COUNT, ALL_THEMES.len());
        assert_eq!(names(), from_the_table);
        assert_eq!(DEFAULT_THEME, fallback().name);
        assert!(
            ALL_THEME_NAMES.contains(&DEFAULT_THEME),
            "the default is not one of the themes, so `ui.theme` would reject its own default"
        );
    }

    #[test]
    fn contrast_is_symmetric_and_bounded() {
        assert_eq!(contrast_ratio("#000000", "#ffffff"), Some(21.0));
        assert_eq!(
            contrast_ratio("#ffffff", "#000000"),
            contrast_ratio("#000000", "#ffffff")
        );
        for h in ["#000", "#fff", "#808080", "#1e1e1e", "#e6e6e6"] {
            let r = contrast_ratio(h, h).expect("parses");
            assert!((r - 1.0).abs() < 1e-9, "{h} against itself is {r}, not 1");
        }
    }

    #[test]
    fn a_colour_that_cannot_be_read_gives_none_and_not_a_number() {
        // The trap this guards: returning 0.0 would make a theme with a typo **pass**,
        // because 0.0 < every threshold.
        assert_eq!(contrast_ratio("nonsense", "#000000"), None);
        assert_eq!(contrast_ratio("#12345", "#000000"), None);
        assert_eq!(
            rgb("#rgba"),
            None,
            "`#rgba` has an alpha this table does not model"
        );
    }
}
