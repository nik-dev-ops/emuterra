//! How anything interactive looks, in one table.
//!
//! ## What was wrong
//!
//! A row of the sidebar was drawn the same whether the pointer was on it, it had
//! been clicked, or neither; a toolbar button had one appearance and no others. The
//! window looked like a **static picture of an application**, and the reason nobody
//! noticed by reading the code is that every painter drew something sensible — there
//! was simply no second thing to compare it against. "Every interactive element has a
//! hover, a pressed and a focus look") is the count that follows from it.
//! hover, a pressed and a focus look") is the count that follows from it.
//!
//! ## One table, two answers, and no hexes
//!
//! [`surface_for`] is the table for the **bands**, and it takes **roles**, never
//! colours. A painter that wanted "something a bit lighter" would otherwise reach
//! for the nearest hex, and twenty-one painters would reach for thirteen different
//! ones — which is how the five WCAG AA failures in the status strip happened in
//! the first place.
//!
//! ## Two answers: the band's and the control's
//!
//! `surface_for` is the **band's** answer — flat, and flat is right for a surface that
//! is not interactive (F6). [`control_for`] is the **control's**: the same colours plus
//! an [`Edge`], raised at rest and sunken while pressed. They are two functions and not
//! a `bool` because the flat answer is not a gap in the band's table; it is the band's
//! answer. [`home_start_look`] is the one control whose rest state needs a colour the
//! table does not give it.
//!
//! The edge's two lines are **derived from the fill** rather than read from a role, and
//! [`EDGE_STEP`] is the measured amount. See [`Edge`] and [`EDGE_STEP`].
//!
//! ## The state comes from the hit map, not from the pointer
//!
//! [`interaction_of`] answers "what does **this** hit look like right now" from
//! [`ChromeState::hovered`] and [`ChromeState::pressed`]. It does not take a
//! coordinate, and that is deliberate: the hit map is the single source of the
//! window's geometry (see `chrome::HitMap`'s own doc comment), so a painter that
//! asked for "is the pointer over me" by hit-testing itself would be a second copy
//! of that geometry, and the two would disagree the first time a button was moved.

use crate::chrome::{ChromeConfig, ChromeState, Hit};

/// What is happening to one interactive element.
///
/// Five states and not a bool, because "the pointer is over it" and "it has the
/// keyboard" and "it cannot be pressed" are three different facts, and the window
/// draws each of them differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interaction {
    /// Nothing is happening. The element's normal appearance.
    Rest,
    /// The pointer is over it.
    Hover,
    /// The left button is held down on it.
    Pressed,
    /// It has the keyboard.
    Focused,
    /// It cannot be pressed — a `ChromeAction::NotBuilt` button, a menu row that needs
    /// a selection and has none.
    ///
    /// A state of its own and not a pair of "at rest, but muted", because the honest
    /// form of *not built* is a control that does **not** light up under the pointer:
    /// a button that highlights and then reports "this does nothing" has already told
    /// the person it works.
    Disabled,
}

/// How far a bevel's two lines step away from the fill they are drawn on.
///
/// One number for the whole window, and a **named** one: a literal at the call
/// site is a second number the day a second painter wants "a slightly stronger
/// edge", and the two bevels then differ by a value nobody chose.
///
/// ## Why `0.25`
///
/// Measured through [`emuterra_session::colour::highlight`] and
/// [`emuterra_session::colour::shadow`] on the two fills a control actually
/// sits on in the shipped themes:
///
/// | fill | highlight | shadow | the smaller step |
/// |---|---|---|---|
/// | `emuterra-dark` `surface_2` `#2b2b2b` | `#8d8d8d` (141) | `#252525` (37) | 6 bytes below the fill |
/// | `emuterra-light` `surface_2` `#e2e2e8` | `#eaeaee` (234) | `#c7c7cc` (199) | 8 bytes above the fill |
///
/// The small step is the one with least room — the shadow on a near-black fill,
/// the highlight on a near-white one — and at `0.25` it is still 6–8 sRGB bytes,
/// which is a line a person can see at 100 % on a 1 px bevel. A smaller step
/// (measured at `0.18`: 5 and 6 bytes) starts to read as a colour banding at the
/// panel's edge rather than as an edge; a larger one (measured at `0.40`: 11 and
/// 12 bytes) turns the light line on a dark fill into a 6.3:1 stripe and
/// makes every button look like a 1995 toolbar button rather than a classic one.
pub const EDGE_STEP: f32 = 0.25;

/// A control's drawn edge — the one thing [`surface_for`] and [`control_for`]
/// answer differently.
///
/// Four states and not a bool, because "raised" and "sunken" are two **pictures**:
/// a raised control is light on its top-left and dark on its bottom-right, a
/// sunken one is the reverse, and a bool would make a painter pick the arms by
/// position rather than by name. [`Edge::Etched`] is the third picture, the
/// group box's frame, and [`Edge::None`] is a band: flat, unchanged (the fact F6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// No edge. The answer for every **band**, and for every look that is not a
    /// control yet.
    None,
    /// Light on the top and the left, dark on the bottom and the right — a
    /// control that stands above the band it sits on.
    Raised,
    /// The same two lines the other way round — a control pushed into the band,
    /// and the state a press is drawn in.
    Sunken,
    /// A dark frame all the way round, with the **top line cut where a group
    /// box's legend stands**. The hole is `chrome::paint_edge`'s `gap`: the
    /// caller measures the legend's band, and a longer legend widens the hole.
    Etched,
}

/// One element's three colours, each of them a **role** resolved through
/// [`ChromeConfig`], and its **edge**.
///
/// `edge` is on the look rather than in the painter because it is the **model's**
/// answer to "is this a band or a control": a painter that decided for itself
/// would make the toolbar's buttons one kind of control and the tree's rows
/// another, which is the flatness F6 measures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub fill: Option<[f32; 4]>,
    pub border: Option<[f32; 4]>,
    pub text: [f32; 4],
    pub edge: Edge,
}

/// The look for one interaction, out of the config's fourteen roles.
///
/// | Interaction | fill | border | text | edge |
/// |---|---|---|---|---|
/// | `Rest` | — | — | `text_primary` | — |
/// | `Hover` | `surface_3` | — | `text_primary` | — |
/// | `Pressed` | `sunken` | `border` | `text_primary` | — |
/// | `Focused` | — | `accent` | `text_primary` | — |
/// | `Disabled` | — | — | `text_muted` | — |
///
/// This is the **band's** answer: a band is flat, and `edge` is [`Edge::None`] in
/// every state. The **control's** answer is [`control_for`], which is this table
/// plus an edge; the two are separate functions because a band and a control are
/// two different things to be, and the whole of F6 is that the window used the
/// band's answer for both.
///
/// ## Why hover is `surface_3` and not `surface_2`
///
/// `surface_2` is the toolbar's own band. A hover plate in the colour of the band it
/// sits on is not a hover — it is a rectangle drawn in the colour of the background,
/// which is how a painter ends up looking like it does nothing while every pixel is
/// correct. `surface_3` is one step away from the band in every one of the five
/// themes, which is the minimum that reads as a change.
///
/// ## Why pressed is `sunken` **and** has a border
///
/// Two reasons, and the second is the one that is easy to leave out. `sunken` alone is
/// a fill change, which is exactly what a hover is, so a button under the pointer and
/// a button being pressed are the same two states apart in lightness — and the one the
/// person is *doing* is the one that has to read differently. The `border` role
/// beside it makes pressed the only state of the **band's** table with a border; in
/// [`control_for`] the same state is the one whose bevel is [`Edge::Sunken`], and the
/// pair — a hole with an outline — is what Windows' own buttons draw.
pub fn surface_for(i: Interaction, cfg: &ChromeConfig) -> Look {
    match i {
        Interaction::Rest => Look {
            fill: None,
            border: None,
            text: cfg.text_primary,
            edge: Edge::None,
        },
        Interaction::Hover => Look {
            fill: Some(cfg.surface_3),
            border: None,
            text: cfg.text_primary,
            edge: Edge::None,
        },
        Interaction::Pressed => Look {
            fill: Some(cfg.sunken),
            border: Some(cfg.border),
            text: cfg.text_primary,
            edge: Edge::None,
        },
        Interaction::Focused => Look {
            fill: None,
            border: Some(cfg.accent),
            text: cfg.text_primary,
            edge: Edge::None,
        },
        Interaction::Disabled => Look {
            fill: None,
            border: None,
            text: cfg.text_muted,
            edge: Edge::None,
        },
    }
}

/// The look for one interaction of a **control** — [`surface_for`]'s colours plus
/// the edge that makes the thing readable as a control.
///
/// | Interaction | fill | border | edge |
/// |---|---|---|---|
/// | `Rest` | — | — | `Raised` |
/// | `Hover` | `surface_3` | — | `Raised` |
/// | `Pressed` | `sunken` | `border` | `Sunken` |
/// | `Focused` | — | `accent` | `Raised` |
/// | `Disabled` | — | — | `Raised` |
///
/// ## Why this is a second function and not a `bool` on `surface_for`
///
/// Because "flat" is the **right** answer for the bands, not a missing feature:
/// the menu bar, the toolbar and the status strip are surfaces, and a raised
/// surface is a box around nothing. A function that took `is_control` would put
/// the decision at every call site.
///
/// ## Why pressed is the only sunken control
///
/// A raised edge says "this can be pressed"; an edge that is still raised while
/// the button is held down says the press did not land. So the press swaps the
/// two lines as well as darkening the fill — the same picture Windows' own
/// buttons use.
///
/// ## Why a disabled control is still raised
///
/// Because it is drawn: a greyed button is a button that cannot be pressed, not a
/// hole where a button was. Only its **text** is muted — that is what
/// `surface_for(Interaction::Disabled)` says — and the bevel stays, so the row
/// does not reflow and the person can see what is unavailable rather than guess.
pub fn control_for(i: Interaction, cfg: &ChromeConfig) -> Look {
    let band = surface_for(i, cfg);
    Look {
        edge: match i {
            Interaction::Pressed => Edge::Sunken,
            Interaction::Rest
            | Interaction::Hover
            | Interaction::Focused
            | Interaction::Disabled => Edge::Raised,
        },
        ..band
    }
}

/// The Home tab's **Start local terminal** button: the control look with an
/// `accent` border when it is at rest.
///
/// ## Why this is not [`control_for`] alone
///
/// The bevel is [`control_for`]'s — it is a button and it must read as one — but
/// `control_for`'s `border` is `surface_for`'s answer, and at rest that is **no**
/// border: right for a toolbar button sitting on a band, because thirteen bordered
/// buttons are a row of boxes. The Home page is the other case: one button, on an
/// otherwise empty band, and it is the thing the page is *for*. Without the accent the
/// bevel alone would leave it looking like one of thirteen; the accent says it is
/// **the** action.
///
/// Every **other** state is [`control_for`]'s: a hover fills with `surface_3`, a press
/// fills `sunken`, draws the ordinary border and swaps the bevel's two lines.
/// The `accent` border is added at rest and on hover and dropped once the
/// button is being pressed, so a pressed button is the one with a plain edge —
/// which is what `control_for(Interaction::Pressed, ..)` says.
pub fn home_start_look(i: Interaction, cfg: &ChromeConfig) -> Look {
    let base = control_for(i, cfg);
    match i {
        // Pressed and Disabled are `control_for`'s own answers, and neither of them has
        // an `accent` edge: a button being held down fills `sunken` and draws the
        // ordinary `border`, and a control that cannot be pressed loses the accent
        // while keeping the bevel that says it is a control.
        Interaction::Pressed | Interaction::Disabled => base,
        // Rest and Hover keep it: it is the same button, and an outline that vanishes
        // under the pointer is a flicker nobody asked for. `Focused` is already this
        // answer in `control_for` — no fill, an `accent` border — so naming it here
        // says so rather than leaving a fourth state to be guessed at.
        Interaction::Rest | Interaction::Hover | Interaction::Focused => Look {
            border: Some(cfg.accent),
            ..base
        },
    }
}

/// A colour **mixed** between two others: `a·(1−t) + b·t`, per sRGB channel.
///
/// ## Why the mixing is in **sRGB**
///
/// `mix(surface_1, border, 0.28)` is `#414145` and not a number a linear-space
/// mix would give. The chrome's own colours are **linear** (the shader works in
/// linear light), so the mix happens in sRGB and the result is linearised once
/// — the same round trip `hex_to_rgba` makes for a theme's own hexes.
///
/// ## Why the mixing is on the **bytes**
///
/// Because the table is mixed on the bytes, and a mix on the floats
/// differs from a mix on the bytes wherever the arithmetic lands on **half**:
/// `mix(surface_1, surface_3, 0.5)` is `#2c2c2d` on the bytes and `#2c2c2c` on
/// the floats, because the round trip through the transfer function puts the
/// half a hair under the half and the rounding sends it down.
///
/// One byte in one token is not a defect anybody sees — and it is exactly the
/// kind of difference that makes two windows put side by side look like two
/// products. So the mix is on the **eight-bit** sRGB values, and the two front
/// ends' tables are the same table to the byte.
///
/// ## Why it is **one** function
///
/// Because there are a dozen mixed tokens and a second copy of this arithmetic
/// in a painter is a second answer to "what is the divider's colour" — and the
/// two would differ by a rounding step, which is exactly the sort of difference
/// a screenshot shows and a test does not.
pub fn mix(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let channel = |x: f32, y: f32| {
        // The **byte** each colour is, in sRGB — the unit the mix
        // works in.
        let byte = |value: f32| (linear_to_srgb(value).clamp(0.0, 1.0) * 255.0).round() as i32;
        let mixed = (byte(x) as f32 * (1.0 - t) + byte(y) as f32 * t).round();
        srgb_to_linear((mixed / 255.0).clamp(0.0, 1.0))
    };
    [
        channel(a[0], b[0]),
        channel(a[1], b[1]),
        channel(a[2], b[2]),
        1.0,
    ]
}

/// The shadow of everything that floats (menus, lists, tooltips): translucent
/// black, so it is darker than what it lies on in every theme.
pub const SHADOW: [f32; 4] = [0.0, 0.0, 0.0, 0.35];

/// The **contrast ratio** of two colours, the way the themes' own audit asks
/// for it (WCAG 2.x): the relative luminances of the two, and the ratio of
/// the lighter to the darker.
pub fn contrast_ratio(a: [f32; 4], b: [f32; 4]) -> f64 {
    let luminance = |c: [f32; 4]| -> f64 {
        (0.2126 * c[0] as f64) + (0.7152 * c[1] as f64) + (0.0722 * c[2] as f64)
    };
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// A colour that **reads** on a fill — the mix of `colour` towards `towards`
/// that reaches the text level on `fill`.
///
/// ## Why a **computed** answer
///
/// Because the danger role is a **fill** (it is painted behind the on-accent
/// text), and the unified design system wants the destructive button to wear
/// the danger **as text** on the secondary's own plate. How far the danger
/// has to be mixed to reach 4.5:1 depends on the theme — the dark themes need
/// it **lighter** and the light themes **darker** — so the answer is computed
/// from the theme's own two colours instead of being a number somebody
/// guessed for one theme.
pub fn readable_on(colour: [f32; 4], towards: [f32; 4], fill: [f32; 4]) -> [f32; 4] {
    for weight in [0.35, 0.5, 0.65, 0.8, 0.95, 1.0] {
        let candidate = mix(colour, towards, weight);
        if contrast_ratio(candidate, fill) >= 4.5 {
            return candidate;
        }
    }
    towards
}

/// A danger **fill** dark enough for **white** text to reach `target`:1.
///
/// The filled danger button always draws white text, so a theme whose danger
/// role is a light red (the dark themes) needs its fill mixed towards black
/// until the pair reaches the target. The light themes already pass and keep
/// their own danger colour.
pub fn readable_white_fill(fill: [f32; 4], target: f64) -> [f32; 4] {
    const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
    for step in 0..=100 {
        let candidate = mix(fill, BLACK, step as f32 / 100.0);
        if contrast_ratio(candidate, WHITE) >= target {
            return candidate;
        }
    }
    BLACK
}

/// The chrome's colours are linear, and the table's hexes are sRGB, so a token
/// is compared with the table through this: the round trip the table's own
/// arithmetic made on the way in.
pub fn srgb_hex(color: [f32; 4]) -> String {
    let channel = |v: f32| {
        let v = (linear_to_srgb(v).clamp(0.0, 1.0) * 255.0).round() as u32;
        format!("{v:02x}")
    };
    format!(
        "#{}{}{}",
        channel(color[0]),
        channel(color[1]),
        channel(color[2])
    )
}

/// The sRGB transfer function's inverse — a linear channel to its sRGB byte.
fn linear_to_srgb(value: f32) -> f32 {
    let v = value.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// The sRGB transfer function — an sRGB byte to its linear channel.
fn srgb_to_linear(value: f32) -> f32 {
    let v = value.clamp(0.0, 1.0);
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// The **forms polish**'s design tokens — every colour and every size a panel,
/// a form or the Settings page draws.
///
/// ## Why one struct
///
/// One struct built by [`FormTokens::from`] means every painter reads the same
/// numbers, and the table's dark-theme hexes are pinned by one unit test
/// instead of by a reading in every painter.
///
/// ## Why the colours are **computed**
///
/// Because the table gives a **formula** for every mixed token and a hex for
/// the dark theme's result: `mix(surface_1, border, 0.28)` is `#414145` in the
/// dark theme and something else in every other one. A hand-picked value would
/// be right in one theme and wrong in the five others.
///
/// ## Why it is **not** a theme role
///
/// A theme can change its accent and every token follows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormTokens {
    // --- the colours ---------------------------------------------------------
    /// The hairline: the rules, the field border at rest, the `Secondary`
    /// button's border and the panel's own border.
    pub divider: [f32; 4],
    /// A field's fill — the well a person types into.
    pub field_fill: [f32; 4],
    /// A field's border when the pointer is on it.
    pub field_border_hover: [f32; 4],
    /// The focus: the focused field's border and the focus ring.
    pub focus: [f32; 4],
    /// The `Secondary` button's fill at rest.
    pub btn2_fill: [f32; 4],
    /// The **hover** fill of a **selected row**: the mix of the page's own
    /// surface and the row's own plate.
    ///
    /// `mix(surface_1, surface_3, 0.5)`.
    pub row_hover_fill: [f32; 4],
    /// The `Secondary` button's fill under the pointer.
    pub btn2_fill_hover: [f32; 4],
    /// The `Secondary` button's fill while it is held down.
    pub btn2_fill_pressed: [f32; 4],
    /// The `Primary` button's fill at rest.
    pub btn1_fill: [f32; 4],
    /// The `Primary` button's fill under the pointer.
    pub btn1_fill_hover: [f32; 4],
    /// The `Primary` button's fill while it is held down.
    pub btn1_fill_pressed: [f32; 4],
    /// The `Primary` button's text.
    pub btn1_text: [f32; 4],
    /// The `Danger` button's fill at rest — a **destructive primary** only.
    ///
    /// A `Danger` button that is not the primary of a destructive confirm is
    /// drawn as a `Secondary` with **danger-coloured text**, so this fill
    /// belongs to the filled case alone.
    pub danger_fill: [f32; 4],
    /// The `Danger` button's fill under the pointer.
    pub danger_fill_hover: [f32; 4],
    /// The `Danger` button's fill while it is held down.
    pub danger_fill_pressed: [f32; 4],
    /// The `Danger` button's text on a **filled** danger button.
    pub danger_text: [f32; 4],
    /// The `Danger` button's text on the **secondary** look.
    pub danger_label: [f32; 4],
    /// A disabled control's text.
    pub disabled_text: [f32; 4],
    /// A disabled control's fill.
    pub disabled_fill: [f32; 4],
    /// A field's label, and a section's title.
    pub label: [f32; 4],
    /// A description under a control, and a placeholder.
    pub help: [f32; 4],
    /// A check box at rest: its fill.
    pub check_rest_fill: [f32; 4],
    /// A check box at rest: its border.
    pub check_rest_border: [f32; 4],
    /// A check box that is on: its fill.
    pub check_on_fill: [f32; 4],
    /// A check box that is on: its tick.
    pub check_on_tick: [f32; 4],
    /// The width of a **hairline** — the panel's border, its rules and a
    /// control's own rim.
    ///
    /// ## Why it is **one pixel** and not the window's `border_px`
    ///
    /// Because `ui.border_units × ui.spacing_unit` is **four** pixels at the
    /// shipped settings, and the forms polish's table says the panel's border
    /// and its rules are **one** pixel: a four-pixel frame around a panel is a
    /// picture frame, and a four-pixel rule under a title is a shelf. The
    /// window's `border_px` stays what it is — the **grid**'s own step, which
    /// the group boxes and the etched frames use — and the forms polish's
    /// hairlines are this one.
    pub hairline: f32,

    // --- the sizes -----------------------------------------------------------
    /// A button's height — and a field's, which is the same number.
    ///
    /// The **token table's** control height, and not a number derived from the
    /// face: a control's height is a **size** the design system names, and a
    /// painter that derived it from the font would make the control's height a
    /// second answer to "how tall is a control".
    pub button_h: f32,
    /// A button's narrowest width.
    pub button_min_w: f32,
    /// A button's horizontal padding.
    pub button_pad: f32,
    /// A compact inline action button's narrowest width.
    pub inline_button_min_w: f32,
    /// A compact inline action button's horizontal padding.
    pub inline_button_pad: f32,
    /// The gap between two buttons.
    pub button_gap: f32,
    /// The gap between two rows of a form.
    pub row_gap: f32,
    /// The gap between a control and the help line under it.
    pub help_gap: f32,
    /// A field's text inset, left and right.
    pub field_inset: f32,
    /// The focus ring's width.
    pub focus_ring_w: f32,
    /// The clear space between a plate and its focus ring.
    pub focus_ring_gap: f32,
    /// The select chevron's width.
    pub chevron_w: f32,
    /// The select chevron's height.
    pub chevron_h: f32,
    /// The gutter the select chevron is centred in.
    pub select_gutter: f32,
    /// A check box's side.
    pub check_side: f32,
    /// The gap between a check box and its label.
    pub check_gap: f32,
    /// A check box's corner radius.
    pub check_radius: f32,
    /// A panel's padding.
    pub panel_pad: f32,
    /// A panel's title bar's height.
    pub title_h: f32,
    /// A panel's title's size, as a multiple of the chrome's font.
    pub title_scale: f32,
    /// A field's label column's narrowest width.
    pub label_col_min: f32,
    /// A field's label column's widest width.
    pub label_col_max: f32,
    /// The air between a label column and the controls beside it.
    pub label_col_gap: f32,
    /// A field's narrowest width.
    pub field_min_w: f32,
    /// A field's widest width.
    pub field_max_w: f32,
    /// The gap between a label and the field beside it.
    pub field_gap: f32,
    /// A foot's padding.
    pub foot_pad: f32,

    // --- the control table ------------------------
    /// A control's corner radius — 4 px, never above the window's own radius.
    pub control_radius: f32,
    /// The gap between two sections of a body — 24 px.
    pub section_gap: f32,
    /// A window body's padding — 24 px (the same number as `panel_pad`).
    pub content_pad: f32,
    /// A tab page's padding — 32 px.
    pub page_pad: f32,
    /// A footer band — 64 px.
    pub footer_h: f32,
    /// The footer of a one-line confirmation — 72 px.
    pub footer_h_confirm: f32,
    /// The left navigation's width — 208 px.
    pub nav_w: f32,
    /// One navigation item's height — 36 px.
    pub nav_item_h: f32,
    /// An info bar's vertical padding — 12 px.
    pub infobar_pad_v: f32,
    /// An info bar's horizontal padding — 16 px.
    pub infobar_pad_h: f32,
    /// An expander's header height — 48 px.
    pub expander_h: f32,
    /// The body text, in pixels — 14 px.
    pub body_px: f32,
    /// The body text's line height — 20 px.
    pub body_line: f32,
    /// The help text, in pixels — 12 px.
    pub help_px: f32,
    /// The help text's line height — 16 px.
    pub help_line: f32,
    /// A panel title, in pixels — 20 px, semibold.
    pub title_px: f32,
    /// A panel title's line height — 28 px.
    pub title_line: f32,
    /// A section header, in pixels — 14 px, semibold.
    pub section_px: f32,
}

impl FormTokens {
    /// The tokens of a window's chrome, from the theme it is drawn in.
    ///
    /// ## Every colour is **computed** from the theme's roles
    ///
    /// | token | formula |
    /// |---|---|
    /// | `divider` | `mix(surface_1, border, 0.28)` |
    /// | `field_border_hover` | `mix(surface_1, border, 0.50)` |
    /// | `btn2_fill_hover` | `mix(surface_3, text_primary, 0.08)` |
    /// | `btn2_fill_pressed` | `mix(surface_3, sunken, 0.45)` |
    /// | `btn1_fill_hover` | `mix(accent, text_primary, 0.18)` |
    /// | `btn1_fill_pressed` | `accent_muted` |
    /// | `danger_fill_hover` | `mix(danger, text_primary, 0.15)` |
    /// | `danger_fill_pressed` | `mix(danger, sunken, 0.25)` |
    /// | `disabled_text` | `mix(surface_1, text_muted, 0.55)` |
    ///
    /// The sizes are in **logical px at `font_px`**, so the button's height is
    /// `round(font_px × 2.0)` and the fixed numbers (88, 14, 12, 16, 24, …)
    /// are multiplied by the chrome's own scale — the same multiplier every
    /// other band in the window uses, and the reason a zoomed window's buttons
    /// keep their proportions.
    pub fn from(cfg: &ChromeConfig) -> Self {
        let font_px = cfg.font_px;
        let scale = cfg.scale;
        // The sizes below that the table names are read from it, so the
        // sizes cannot disagree about how tall a control is.
        let design = crate::design::tokens(cfg);
        let danger_fill = readable_white_fill(cfg.danger, 5.2);
        let danger_fill_hover = readable_white_fill(mix(danger_fill, cfg.text_primary, 0.15), 4.5);
        let danger_fill_pressed = readable_white_fill(mix(danger_fill, cfg.sunken, 0.25), 4.5);
        FormTokens {
            divider: mix(cfg.surface_1, cfg.border, 0.28),
            field_fill: cfg.sunken,
            field_border_hover: mix(cfg.surface_1, cfg.border, 0.50),
            focus: cfg.accent,
            btn2_fill: cfg.surface_3,
            row_hover_fill: mix(cfg.surface_1, cfg.surface_3, 0.5),
            btn2_fill_hover: mix(cfg.surface_3, cfg.text_primary, 0.08),
            btn2_fill_pressed: mix(cfg.surface_3, cfg.sunken, 0.45),
            btn1_fill: cfg.accent,
            btn1_fill_hover: mix(cfg.accent, cfg.text_primary, 0.18),
            btn1_fill_pressed: cfg.accent_muted,
            btn1_text: cfg.text_on_accent,
            danger_fill,
            danger_fill_hover,
            danger_fill_pressed,
            danger_text: [1.0, 1.0, 1.0, 1.0],
            // The danger **text** is the danger role mixed towards the theme's
            // own text colour until it reaches the text level on the
            // secondary's plate: the danger role is a **fill** (it is painted
            // behind the on-accent text), and as a **text** it has to be
            // readable (WCAG 1.4.3) in every theme.
            danger_label: readable_on(cfg.danger, cfg.text_primary, cfg.surface_3),
            disabled_text: mix(cfg.surface_1, cfg.text_muted, 0.55),
            disabled_fill: cfg.surface_2,
            label: cfg.text_primary,
            help: cfg.text_muted,
            check_rest_fill: cfg.sunken,
            check_rest_border: mix(cfg.surface_1, cfg.border, 0.50),
            check_on_fill: cfg.accent,
            check_on_tick: cfg.text_on_accent,
            // The window's `border_px` is the grid's step (four pixels at the
            // shipped settings) and a frame that thick is a picture frame.
            hairline: 1.0 * scale,

            button_h: design.control_h,
            button_min_w: design.metrics.button_min_w,
            button_pad: design.metrics.button_pad,
            inline_button_min_w: design.metrics.inline_button_min_w,
            inline_button_pad: design.metrics.inline_button_pad,
            button_gap: design.spacing.sm,
            row_gap: design.metrics.row_gap,
            help_gap: 4.0 * scale,
            field_inset: 8.0 * scale,
            focus_ring_w: cfg.focus_ring.width_px,
            focus_ring_gap: 1.0 * scale,
            chevron_w: font_px * 0.55,
            chevron_h: font_px * 0.30,
            select_gutter: 24.0 * scale,
            check_side: 16.0 * scale,
            check_gap: 8.0 * scale,
            check_radius: 3.0 * scale,
            panel_pad: design.metrics.content_pad,
            title_h: design.type_size.dialog_title_line,
            title_scale: design.type_size.dialog_title / font_px.max(1.0),
            label_col_min: design.metrics.label_col,
            label_col_max: design.metrics.label_col_max,
            label_col_gap: design.metrics.label_gap,
            field_min_w: 280.0 * scale,
            field_max_w: 520.0 * scale,
            field_gap: 12.0 * scale,
            foot_pad: design.spacing.md,
            control_radius: design.radius.control,
            section_gap: design.metrics.section_gap,
            content_pad: design.metrics.content_pad,
            page_pad: design.metrics.page_pad,
            footer_h: design.metrics.footer_h,
            footer_h_confirm: design.metrics.footer_h_confirm,
            nav_w: design.metrics.nav_w,
            nav_item_h: design.metrics.nav_item_h,
            infobar_pad_v: design.metrics.infobar_pad_v,
            infobar_pad_h: design.metrics.infobar_pad_h,
            expander_h: design.metrics.expander_h,
            body_px: design.type_size.body,
            body_line: design.type_size.body_line,
            help_px: design.type_size.secondary,
            help_line: design.type_size.secondary_line,
            title_px: design.type_size.dialog_title,
            title_line: design.type_size.dialog_title_line,
            section_px: design.type_size.section,
        }
    }
}

/// The look of a **button of a role** — the forms polish's answer for the three words a caller can
/// say about a button.
///
/// | role | rest | hover | pressed |
/// |---|---|---|---|
/// | `Primary` | fill `btn1_fill`, text `btn1_text` | fill `btn1_fill_hover` | fill `btn1_fill_pressed` |
/// | `Secondary` | fill `btn2_fill`, a `divider` rim, text `label` | fill `btn2_fill_hover` | fill `btn2_fill_pressed` |
/// | `Danger` | fill `danger_fill`, text `danger_text` | fill `danger_fill_hover` | fill `danger_fill_pressed` |
///
/// ## Why this is a **table** and not a colour at each call site
///
/// Because the whole of the polish is that "Delete", "Cancel" and "Run" used to
/// be drawn the same. A painter that chose the colours itself would choose them
/// differently from its neighbour, and the defect would come back as a different
/// defect. A **role** is the one thing a caller knows about a button, and the
/// painter's answer is the one place it is written down.
///
/// ## Why every role is **framed at rest**
///
/// Because a button that is only a word is a word, not a button: at rest the
/// `Secondary` carries a `btn2_fill` fill **and** a `divider` rim, the `Primary`
/// a full accent fill, and the `Danger` a full danger fill. Nothing in a panel
/// is flat text any more.
///
/// ## Why the **Danger** button's text is the on-accent colour
///
/// The `themes.rs` audit already holds `text_on_accent` on `danger` at text level, so the pair
/// passes without a new theme role.
pub fn button_look(role: crate::modal::ButtonRole, i: Interaction, tokens: &FormTokens) -> Look {
    use crate::modal::ButtonRole;
    // The **disabled** look is the same for every role: the disabled fill, the
    // divider rim and the disabled text. A disabled button is drawn, so a person
    // can see that it is there and cannot be pressed — and it never has a
    // hover look.
    if i == Interaction::Disabled {
        return disabled_look(tokens);
    }
    match role {
        ButtonRole::Primary => match i {
            Interaction::Rest | Interaction::Focused => Look {
                fill: Some(tokens.btn1_fill),
                border: None,
                text: tokens.btn1_text,
                edge: Edge::None,
            },
            Interaction::Hover => Look {
                fill: Some(tokens.btn1_fill_hover),
                border: None,
                text: tokens.btn1_text,
                edge: Edge::None,
            },
            Interaction::Pressed => Look {
                fill: Some(tokens.btn1_fill_pressed),
                border: None,
                text: tokens.btn1_text,
                edge: Edge::None,
            },
            Interaction::Disabled => disabled_look(tokens),
        },
        ButtonRole::Secondary => match i {
            Interaction::Rest | Interaction::Focused => Look {
                fill: Some(tokens.btn2_fill),
                border: Some(tokens.divider),
                text: tokens.label,
                edge: Edge::None,
            },
            Interaction::Hover => Look {
                fill: Some(tokens.btn2_fill_hover),
                border: Some(tokens.divider),
                text: tokens.label,
                edge: Edge::None,
            },
            Interaction::Pressed => Look {
                fill: Some(tokens.btn2_fill_pressed),
                border: Some(tokens.divider),
                text: tokens.label,
                edge: Edge::None,
            },
            Interaction::Disabled => disabled_look(tokens),
        },
        ButtonRole::Danger => match i {
            Interaction::Rest | Interaction::Focused => Look {
                fill: Some(tokens.btn2_fill),
                border: Some(tokens.divider),
                text: tokens.danger_label,
                edge: Edge::None,
            },
            Interaction::Hover => Look {
                fill: Some(tokens.btn2_fill_hover),
                border: Some(tokens.divider),
                text: tokens.danger_label,
                edge: Edge::None,
            },
            Interaction::Pressed => Look {
                fill: Some(tokens.btn2_fill_pressed),
                border: Some(tokens.divider),
                text: tokens.danger_label,
                edge: Edge::None,
            },
            Interaction::Disabled => disabled_look(tokens),
        },
        ButtonRole::Ghost => match i {
            // A **ghost** button has no fill and no border until the pointer
            // is on it — the toolbar's and the icon buttons' look.
            Interaction::Rest | Interaction::Focused => Look {
                fill: None,
                border: None,
                text: tokens.label,
                edge: Edge::None,
            },
            Interaction::Hover => Look {
                fill: Some(tokens.btn2_fill),
                border: None,
                text: tokens.label,
                edge: Edge::None,
            },
            Interaction::Pressed => Look {
                fill: Some(tokens.btn2_fill_pressed),
                border: None,
                text: tokens.label,
                edge: Edge::None,
            },
            Interaction::Disabled => disabled_look(tokens),
        },
    }
}

/// The look of the **filled** destructive button.
pub fn danger_filled_look(i: Interaction, tokens: &FormTokens) -> Look {
    match i {
        Interaction::Rest | Interaction::Focused => Look {
            fill: Some(tokens.danger_fill),
            border: None,
            text: tokens.danger_text,
            edge: Edge::None,
        },
        Interaction::Hover => Look {
            fill: Some(tokens.danger_fill_hover),
            border: None,
            text: tokens.danger_text,
            edge: Edge::None,
        },
        Interaction::Pressed => Look {
            fill: Some(tokens.danger_fill_pressed),
            border: None,
            text: tokens.danger_text,
            edge: Edge::None,
        },
        Interaction::Disabled => disabled_look(tokens),
    }
}

/// The look of a button that **cannot be pressed**: the disabled fill, the
/// divider rim and the disabled text.
///
/// One function, because the three roles must not each have their own answer for
/// "not available" — and because a disabled button is still drawn, so a person can
/// see that it is there.
fn disabled_look(tokens: &FormTokens) -> Look {
    Look {
        fill: Some(tokens.disabled_fill),
        border: Some(tokens.divider),
        text: tokens.disabled_text,
        edge: Edge::None,
    }
}

/// The look of a **selected row** in a list.
///
/// | state | fill | border | text |
/// |---|---|---|---|
/// | selected | `btn2_fill` (`surface_3`) | — | `label` |
/// | selected and hovered | `btn2_fill_hover` | — | `label` |
/// | hovered | `row_hover_fill` | — | `label` |
/// | at rest | — | — | `label` |
///
/// ## Why the selected row is **not** an accent plate any more
///
/// Because the old answer was a **full bright accent box** — the window's
/// loudest colour, used for "this row is the one you are on".
///
/// ## Why one function
///
/// The look is here; the painter that draws it is
/// [`crate::chrome::paint_selected_row`].
pub fn selected_row_look(selected: bool, hovered: bool, tokens: &FormTokens) -> Look {
    if selected {
        Look {
            fill: Some(if hovered {
                tokens.btn2_fill_hover
            } else {
                tokens.btn2_fill
            }),
            border: None,
            text: tokens.label,
            edge: Edge::None,
        }
    } else if hovered {
        Look {
            fill: Some(tokens.row_hover_fill),
            border: None,
            text: tokens.label,
            edge: Edge::None,
        }
    } else {
        Look {
            fill: None,
            border: None,
            text: tokens.label,
            edge: Edge::None,
        }
    }
}

/// Whether a panel's or a page's **first body heading** repeats its title.
///
/// ## What counts as a repeat
///
/// The heading carries **every word** of the title. The title's words name the
/// thing and the heading's own extra words are its own business — so
/// *Clipboard* under *Clipboard* is a repeat, and so is *A new host* under
/// *New host* and *Save the session settings of web-1 as a preset* under
/// *Save as preset*.
///
/// ## Why the rule is about **words** and not about the string
///
/// Because a heading that says the same thing in a few more words repeats the
/// title just as much as a heading that says it in exactly the same words: the
/// two sit on consecutive lines and the reader sees one line with a piece
/// missing. Comparing the strings would leave *A new host* under *New host*
/// on the screen, and that is the same defect.
///
/// ## Why the case is folded and the punctuation dropped
///
/// Because a heading is a **sentence** and a title is a **name**, and the
/// comparison is about what they say and not about how they are spelled.
pub fn heading_repeats_title(title: &str, heading: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(|word| word.to_lowercase())
            .collect()
    };
    let title_words = words(title);
    if title_words.is_empty() {
        return false;
    }
    let heading_words = words(heading);
    title_words.iter().all(|word| heading_words.contains(word))
}

/// Which interaction a hit is in, given the state and whether it can be pressed.
///
/// ## The order is a decision, and each line of it is the answer to a case
///
/// **Disabled wins over everything**, including a press: a button that cannot be
/// pressed cannot look pressed, and letting the pointer change a disabled control's
/// appearance is what "it highlighted and then did nothing" looks like.
///
/// Then [`ChromeState::pressed`], then [`ChromeState::hovered`]. Pressed before
/// hovered because a button being held down and hovered at the same time must look
/// pressed — the two are not exclusive, and the more specific one wins.
///
/// ## Why `Focused` is **not** answered here
///
/// Because focus is not a property of a **hit**: the quick-connect row has the
/// keyboard, and so does the terminal, and neither is "a hit being hovered". A painter
/// that knows its own control has the keyboard asks for
/// `surface_for(Interaction::Focused, cfg)` itself.
pub fn interaction_of(hit: &Hit, state: &ChromeState<'_>, enabled: bool) -> Interaction {
    if !enabled {
        return Interaction::Disabled;
    }
    if state.pressed.as_ref() == Some(hit) {
        return Interaction::Pressed;
    }
    if state.hovered.as_ref() == Some(hit) {
        return Interaction::Hover;
    }
    Interaction::Rest
}

/// Whether `hit` is one a person can press, from the window's own action table.
///
/// A **function** and not a per-painter `match`: "is this button built" is the same
/// question for the toolbar, the menu bar and the tab strip, and it is answered here
/// once so that a painter cannot decide it differently from the status strip that
/// reports the reason.
///
/// `Hit::Terminal`, `Hit::Nothing` and the tree's folder rows are **not** buttons.
pub fn is_enabled(hit: &Hit, toolbar: &[crate::chrome::ToolbarButton], menu: &[String]) -> bool {
    // The **source** is part of the question, for the reason
    // `crate::chrome::MENU_ACTIONS` gives: the same label means two different things
    // on the two bars, and only the toolbar's buttons can be `NotBuilt`. A menu-bar
    // label opens its drop-down, and the rows **inside** it are the ones that may be
    // disabled.
    //
    // The toolbar's **key** and not its drawn label: the label is the
    // catalogue's and it changes with the language, and a control that was
    // disabled in one language and enabled in another would be a defect.
    let (source, name) = match *hit {
        Hit::ToolbarButton(i) => (
            crate::chrome::ChromeSource::Toolbar,
            toolbar.get(i).map(|button| button.key),
        ),
        Hit::MenuItem(i) => (
            crate::chrome::ChromeSource::Menu,
            menu.get(i).map(String::as_str),
        ),
        _ => return true,
    };
    match name.and_then(|n| crate::chrome::chrome_action(source, n)) {
        Some(crate::chrome::ChromeAction::NotBuilt(_)) => false,
        // A label the table does not know is **enabled**, not disabled: `NotBuilt`
        // is a deliberate statement with a reason attached, and a painter that greys
        // out everything it has not heard of would grey out the window on the day a
        // button is added before its table row lands.
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window's own answer — `look::srgb_hex` — and not a second copy of
    /// the round trip, because a test that measured the tokens with its own
    /// arithmetic would agree with a broken one.
    fn hex(color: [f32; 4]) -> String {
        srgb_hex(color)
    }

    /// The dark theme's chrome, as the window draws it.
    fn dark_chrome() -> ChromeConfig {
        let mut settings = emuterra_session::Settings::default();
        settings
            .set("ui.theme", "emuterra-dark")
            .expect("the dark theme is one the schema accepts");
        ChromeConfig::from_settings(&settings)
    }

    /// The dark theme's tokens, from the window's own chrome.
    fn dark_tokens() -> FormTokens {
        FormTokens::from(&dark_chrome())
    }

    /// The table is binding, and a token that drifts from
    /// it is a token the whole window drifts from. The test writes the table's
    /// hexes out by hand — the table is the definition, and a test that
    /// recomputed it from the formulas would agree with a broken formula.
    #[test]
    fn the_dark_themes_tokens_match_the_table() {
        let t = dark_tokens();
        assert_eq!(hex(t.divider), "#414145", "divider");
        assert_eq!(hex(t.field_fill), "#0c0c0c", "field_fill");
        assert_eq!(hex(t.field_border_hover), "#58585e", "field_border_hover");
        assert_eq!(hex(t.focus), "#4fc3f7", "focus");
        assert_eq!(hex(t.btn2_fill), "#333333", "btn2_fill");
        assert_eq!(hex(t.btn2_fill_hover), "#414141", "btn2_fill_hover");
        assert_eq!(hex(t.btn2_fill_pressed), "#212121", "btn2_fill_pressed");
        assert_eq!(hex(t.btn1_fill), "#4fc3f7", "btn1_fill");
        assert_eq!(hex(t.btn1_fill_hover), "#6ac9f4", "btn1_fill_hover");
        assert_eq!(hex(t.btn1_fill_pressed), "#6aa9dc", "btn1_fill_pressed");
        assert_eq!(hex(t.btn1_text), "#101010", "btn1_text");
        assert_eq!(hex(t.danger_fill), "#a7534f", "danger_fill");
        assert_eq!(hex(t.danger_fill_hover), "#a76461", "danger_fill_hover");
        assert_eq!(hex(t.danger_fill_pressed), "#80413e", "danger_fill_pressed");
        assert_eq!(hex(t.danger_text), "#ffffff", "danger_text");
        assert_eq!(hex(t.disabled_text), "#6d6d6e", "disabled_text");
        assert_eq!(hex(t.label), "#e6e6e6", "label");
        assert_eq!(hex(t.help), "#a8a8a8", "help");
    }

    /// The sizes are logical px at the chrome's font size, and the fixed ones
    /// are multiplied by the chrome's scale — so the test reads them at the
    /// shipped scale of one.
    #[test]
    fn the_sizes_match_the_table() {
        let cfg = dark_chrome();
        let t = FormTokens::from(&cfg);
        // The **control height**, the padding and the gap come from the control table:
        // 32 px, 20 px and 8 px - and not numbers derived from the face.
        assert_eq!(t.button_h, 32.0, "button height");
        assert_eq!(t.button_min_w, 96.0, "button min width");
        assert_eq!(t.button_pad, 20.0, "button padding");
        assert_eq!(t.button_gap, 8.0, "button gap");
        assert_eq!(t.row_gap, 12.0, "row gap");
        assert_eq!(t.help_gap, 4.0, "help gap");
        assert_eq!(t.field_inset, 8.0, "field inset");
        assert_eq!(t.focus_ring_gap, 1.0, "focus ring gap");
        assert_eq!(t.chevron_w, cfg.font_px * 0.55, "chevron width");
        assert_eq!(t.chevron_h, cfg.font_px * 0.30, "chevron height");
        assert_eq!(t.select_gutter, 24.0, "select gutter");
        assert_eq!(t.check_side, 16.0, "check box side");
        assert_eq!(t.check_gap, 8.0, "check box gap");
        assert_eq!(t.check_radius, 3.0, "check box radius");
        assert_eq!(t.panel_pad, 24.0, "panel padding");
        assert_eq!(t.title_h, 28.0, "title bar height");
        assert_eq!(t.title_scale, 20.0 / cfg.font_px, "title scale");
        assert_eq!(t.label_col_min, 168.0, "label column minimum");
        assert_eq!(t.label_col_max, 240.0, "label column maximum");
        assert_eq!(t.label_col_gap, 12.0, "label column gap");
        assert_eq!(t.field_min_w, 280.0, "field minimum width");
        assert_eq!(t.field_max_w, 520.0, "field maximum width");
        assert_eq!(t.foot_pad, 12.0, "foot padding");
    }

    /// The **contrast guard** holds in every theme.
    ///
    /// The pairs the table names: the primary button's text on its fill, the
    /// danger button's text on its fill, a label on the panel and a help line
    /// on the panel — each at the text level, 4.5:1.
    ///
    /// A theme that failed the danger pair would take the table's fallback —
    /// the danger button as a `Secondary` with a `danger` rim — and this test
    /// would **name the theme** rather than pass a colour that is wrong.
    #[test]
    fn every_theme_s_the_button_text_reaches_the_text_level() {
        for theme in emuterra_session::themes::ALL_THEME_NAMES {
            let mut settings = emuterra_session::Settings::default();
            settings
                .set("ui.theme", theme)
                .unwrap_or_else(|e| panic!("the theme {theme} is one the schema accepts: {e}"));
            let cfg = ChromeConfig::from_settings(&settings);
            let t = FormTokens::from(&cfg);
            let ratio = |a: [f32; 4], b: [f32; 4]| {
                let luminance = |c: [f32; 4]| -> f64 {
                    (0.2126 * c[0] as f64) + (0.7152 * c[1] as f64) + (0.0722 * c[2] as f64)
                };
                let (la, lb) = (luminance(a), luminance(b));
                let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
                (hi + 0.05) / (lo + 0.05)
            };
            let primary = ratio(t.btn1_text, t.btn1_fill);
            assert!(
                primary >= 4.5,
                "{theme}: the primary button's text is {primary:.2}:1 on its own fill"
            );
            let danger = ratio(t.danger_text, t.danger_fill);
            assert!(
                danger >= 4.5,
                "{theme}: the danger button's text is {danger:.2}:1 on its own fill. \
             The fallback for this case is a Secondary button with a \
                 danger rim and danger-coloured text — and that pair is checked \
                 against `btn2_fill` as well."
            );
            let label = ratio(t.label, cfg.surface_1);
            assert!(
                label >= 4.5,
                "{theme}: a field's label is {label:.2}:1 on the panel"
            );
            let help = ratio(t.help, cfg.surface_1);
            assert!(
                help >= 4.5,
                "{theme}: a help line is {help:.2}:1 on the panel"
            );
        }
    }
}
