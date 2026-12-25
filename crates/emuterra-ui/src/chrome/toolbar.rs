use super::*;

/// A **toolbar button**: the key that identifies it and the sentence it draws.
///
/// ## Why the two are one value
///
/// Because the button's **identity** is its key and its **label** is the
/// catalogue's, and a painter that had only the label could not answer *"which
/// button is this?"* — the label is *Pomoć* in Serbian and *Help* in English.
///
/// So the two travel together: the painter measures the **label** (the button
/// is as wide as the word under its icon) and looks the **icon** up by the
/// **key**.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolbarButton {
    /// The button's **key** — the identity the tables key on.
    pub key: &'static str,
    /// The sentence the button **draws**, in the person's language.
    pub label: String,
}

/// The usual menu bar, in its order — **without** its `X server` entry.
///
/// The seven are the bar's **identity**: the hit map, `MENU_ACTIONS`,
/// `menu_bar::menu` and the keyboard name a menu by them. The **text** the bar
/// draws is the catalogue's ([`crate::menu_bar::titles`], `menu-terminal` …
/// `menu-help`), so a Serbian window reads *Prikaz* over this `View`.
///
/// ## Why the entry is not here
///
/// *A button that does nothing is a promise*.
pub const MENU_ITEMS: [&str; 7] = [
    "Terminal", "Sessions", "View", "Tools", "Settings", "Macros", "Help",
];

/// The usual toolbar, in its order. The one at the right-hand end is
/// [`TOOLBAR_RIGHT`]; the rest are the session tools.
///
/// ## The entries are **keys**, and the key is the button's **identity**
///
/// A toolbar button's label is a sentence a person reads, and a sentence a
/// person reads in Serbian has to come from the **catalogue** — so the table
/// holds the catalogue's **key** and the sentence is read out of the catalogue
/// where the button is drawn ([`crate::app::toolbar_buttons`]).
///
/// The key is also the button's **identity**, the way [`MENU_ITEMS`]'s English
/// words are the menu bar's: the hit map, the action table and the icon table
/// all key on it, and none of them can drift from the label a person sees. It
/// is a **key** and not the English word because the word can be reworded in
/// the catalogue without moving the identity.
pub const TOOLBAR_ITEMS: [&str; 9] = [
    "toolbar.session",
    "toolbar.sessions",
    "toolbar.view",
    "toolbar.split",
    "toolbar.multi-exec",
    "toolbar.tunneling",
    "toolbar.close-all-tabs",
    "toolbar.settings",
    "toolbar.help",
];

/// The toolbar button other clients puts at the right-hand end.
pub const TOOLBAR_RIGHT: [&str; 0] = [];

/// What every **toolbar** button does, and which group it is drawn in, in one table.
///
/// **Keyed by the label that is drawn**, and that is deliberate: the map already
/// carries the labels, so a table keyed by index would need a second list that has to
/// agree with the first, and a swapped pair is exactly the sort of bug a table
/// removes.
///
/// Every entry in [`TOOLBAR_ITEMS`] and [`TOOLBAR_RIGHT`] must appear here, and
/// `every_button_in_the_window_has_an_entry` is what checks it.
///
/// ## The first column is the **key**
///
/// The same key the two lists above carry, so a button's identity and its
/// action are one fact and not two that have to agree.
pub const TOOLBAR_ACTIONS: &[(&str, ChromeAction, ToolbarGroup)] = &[
    // --- the toolbar, left to right ----------------------------------------
    // The first group: a session and the host it goes to.
    (
        "toolbar.session",
        ChromeAction::NewLocalSession,
        ToolbarGroup::Connect,
    ),
    // The second group: what the window shows and how it is arranged.
    //
    // *Servers*, *Tools* and *Packages* are gone: the first repeated *Sessions*, the
    // second repeated *Tunneling*, the third opened About (*Help → About*).
    (
        "toolbar.sessions",
        ChromeAction::ToggleFilter,
        ToolbarGroup::Workspace,
    ),
    (
        "toolbar.view",
        ChromeAction::OpenMenu,
        ToolbarGroup::Workspace,
    ),
    (
        "toolbar.split",
        ChromeAction::OpenSplitMenu,
        ToolbarGroup::Workspace,
    ),
    // The broadcast **alone** is `terminal.broadcast_key`, the tab's right-click row
    // and the status strip's chip — there is no second toolbar button for it.
    (
        "toolbar.multi-exec",
        ChromeAction::ToggleMultiExec,
        ToolbarGroup::Workspace,
    ),
    (
        "toolbar.tunneling",
        ChromeAction::OpenTunnels,
        ToolbarGroup::Workspace,
    ),
    (
        "toolbar.close-all-tabs",
        ChromeAction::CloseAllTabs,
        ToolbarGroup::Workspace,
    ),
    // The third group: the program itself.
    (
        "toolbar.settings",
        ChromeAction::ShowSettings,
        ToolbarGroup::Application,
    ),
    (
        "toolbar.help",
        ChromeAction::ShowHelp,
        ToolbarGroup::Application,
    ),
];

/// What every **menu-bar** label does, in one table.
///
/// Every entry is [`ChromeAction::OpenMenu`], and that is not a placeholder: a
/// menu bar's labels **are** menus, and each one opens the drop-down that
/// [`crate::menu_bar::MENUS`] describes.
///
/// ## Why this is a table of its own and not a second half of one
///
/// Because five labels are on **both** bars — `Sessions`, `View`, `Tools`,
/// `Settings`, `Help` — and they are **different controls**. The menu bar's `View`
/// opens a menu; the toolbar's `View` clears the scrollback. One table keyed by the
/// label could hold only one of the two, and whichever it held would be a lie about
/// the other.
/// The *View* menu's own name — the key [`MENU_ACTIONS`] is keyed by.
///
/// A name and not a sentence: the menu bar's table is keyed by the menus'
/// English names, and the window's own code names the menu it means.
pub const VIEW_MENU: &str = "View";

pub const MENU_ACTIONS: &[(&str, ChromeAction)] = &[
    ("Terminal", ChromeAction::OpenMenu),
    ("Sessions", ChromeAction::OpenMenu),
    (VIEW_MENU, ChromeAction::OpenMenu),
    ("Tools", ChromeAction::OpenMenu),
    ("Settings", ChromeAction::OpenMenu),
    ("Macros", ChromeAction::OpenMenu),
    ("Help", ChromeAction::OpenMenu),
];

/// What the button called `name` does, in the given bar, or `None` when the table
/// has no entry.
///
/// `None` is a **defect**, not an outcome: `every_button_in_the_window_has_an_entry`
/// is what says so, and the caller reports it rather than doing nothing.
///
/// The **source** is an argument and not a guess, for the reason
/// [`MENU_ACTIONS`] gives: the same label means two different things on the two
/// bars.
pub fn chrome_action(source: ChromeSource, name: &str) -> Option<ChromeAction> {
    match source {
        ChromeSource::Menu => MENU_ACTIONS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, a)| *a),
        // The toolbar's row carries its group as a third column, so the two tables
        // cannot share one `find`: the pair is the menu's shape and the triple is this
        // one's, and a tuple of two is not a prefix of a tuple of three.
        ChromeSource::Toolbar => toolbar_row(name).map(|(_, action, _)| action),
    }
}

/// The **toolbar table's row** for `key`, with its action and its group.
///
/// One lookup for the two questions the window asks of a toolbar button — what it does
/// and which group it is drawn in — so `chrome_action` and the painter cannot answer
/// from two lists that disagree.
///
/// `key` is the button's **key** — the identity [`TOOLBAR_ITEMS`] carries — and
/// not the sentence the button draws: the sentence is the catalogue's and it
/// changes with the language, and an identity that changed with the language
/// would be an identity nobody could key on.
pub fn toolbar_row(key: &str) -> Option<(&'static str, ChromeAction, ToolbarGroup)> {
    TOOLBAR_ACTIONS.iter().find(|(n, _, _)| *n == key).copied()
}

/// The **key** of the `i`-th toolbar button, in the order the window draws them.
///
/// The order is [`TOOLBAR_ITEMS`] and then [`TOOLBAR_RIGHT`], and it is the
/// order the hit map uses — so an index from the map and a key from here cannot
/// be off by one.
pub fn toolbar_key(index: usize) -> Option<&'static str> {
    TOOLBAR_ITEMS
        .get(index)
        .or_else(|| TOOLBAR_RIGHT.get(index - TOOLBAR_ITEMS.len()))
        .copied()
}

/// The localized explanation shown when a pointer rests on a toolbar icon.
/// The visible label remains its accessible name; the tooltip tells what the
/// action does, so labels such as “View” and “Split” do not have to carry a
/// long description in the toolbar itself.
pub fn toolbar_tooltip(key: &str) -> Option<String> {
    let catalogue_key = match key {
        "toolbar.session" => "toolbar.session-tooltip",
        "toolbar.sessions" => "toolbar.sessions-tooltip",
        "toolbar.view" => "toolbar.view-tooltip",
        "toolbar.split" => "toolbar.split-tooltip",
        "toolbar.multi-exec" => "toolbar.multi-exec-tooltip",
        "toolbar.tunneling" => "toolbar.tunneling-tooltip",
        "toolbar.close-all-tabs" => "toolbar.close-all-tabs-tooltip",
        "toolbar.settings" => "toolbar.settings-tooltip",
        "toolbar.help" => "toolbar.help-tooltip",
        _ => return None,
    };
    Some(emuterra_session::tr!(catalogue_key))
}

/// Every toolbar button's **key**, in the order the window draws them.
pub fn toolbar_keys() -> impl Iterator<Item = &'static str> {
    TOOLBAR_ITEMS.iter().chain(TOOLBAR_RIGHT.iter()).copied()
}

/// The toolbar's buttons, with their **keys** and their **labels**.
///
/// The door the window and the tests build their state from: the label is the
/// **catalogue's**, so it is the person's language, and the key is the
/// identity the tables key on.
pub fn toolbar_buttons() -> Vec<ToolbarButton> {
    toolbar_keys()
        .map(|key| ToolbarButton {
            key,
            label: emuterra_session::tr!(key),
        })
        .collect()
}

/// Padding to the left and right of a menu item, in pixels.
pub(super) const MENU_PAD: f32 = 10.0;
/// The thickness of a menu mnemonic's underline, in pixels.
///
/// The underline is a **hairline under a glyph**, not a laid-out distance between
/// two things: it marks the letter the way a print menu does, and a hairline
/// scaled with `ui.spacing_unit` would turn into a bar under a glyph that has not
/// grown. Its **position** is not a constant either — it is the text's baseline
/// plus this one pixel, and the char's own measured advance is its width. The
/// repository's distance rule (`crates/emuterra-session/tests/theme_contrast.rs`,
/// `every_distance_is_a_whole_number_of_spacing_units`) covers the **configured
/// heights** and not painter constants, so this stays a pixel without weakening
/// it.
pub(super) const MNEMONIC_UNDERLINE_PX: f32 = 1.0;
/// The visible gap between adjacent, equal-width toolbar buttons, in pixels.
pub(super) const TOOL_GAP: f32 = 10.0;
/// The **air** between a toolbar button's label and the button's own edge, in pixels.
///
/// Four pixels on **each** side keep the widest translated toolbar label inside the
/// shared slot without changing the icon-to-label centring.
pub(super) const TOOL_LABEL_AIR: f32 = 4.0;
/// The gap between an icon and the label under it, in pixels.
pub(super) const TOOL_ICON_GAP: f32 = 4.0;
/// The radius of a row's marker, in pixels.
///
/// Now also the radius of the **connected** dot drawn over a host's icon, so the dot
/// is 6 px across: an icon's bottom-right corner, which is where a marker that means
/// "this one is live" belongs.
pub(super) const TREE_DOT: f32 = 3.0;
/// The left padding inside the quick-connect field, in pixels, and **also** its top and
/// bottom: the field is the band's own rectangle inset on all four sides, so a band of
/// 24 px gives a 16 px field and a `ui.small_icon_px` of 16 fills it exactly.
pub(super) const QUICK_PAD: f32 = 4.0;
/// The air between the search bar's rim and its controls, in pixels.
pub(super) const SEARCH_BAR_PAD: f32 = 5.0;
/// The left padding of the tab strip, in pixels.
pub(super) const TAB_PAD: f32 = 8.0;
/// The gap between a tab's kind icon and its title, in pixels.
pub(super) const TAB_ICON_GAP: f32 = 4.0;
/// The width of the `+` button at the right-hand end of the tab strip, in pixels.
pub(super) const NEW_TAB_W: f32 = 28.0;
/// The **stroke width** of the open tab's mark, in pixels.
///
/// The mark is the 2 px `accent` line along the open tab's **bottom** edge — the one
/// element of the strip that says *this one* in **every** theme. The raised frame alone
/// cannot: in `emuterra-light` and `emuterra-classic` `sunken` is `#ffffff`, the highlight
/// `paint_edge` derives from it is the fill's own colour (1.00:1), the open tab is
/// **1.10** and **1.14:1** against the strip's band, and the base covers its bottom shadow —
/// so only the one vertical shadow line survives, at **1.31:1**. `accent` on that band
/// measures **5.02 – 12.51:1** across the six themes, clear of the **3:1** a component
/// needs (WCAG 1.4.11).
///
/// ## A stroke width, not a laid-out distance
///
/// Its **length** is the tab's width and its **position** the tab's band, both the hit
/// map's; what is left here is how thick a line is, and a line's thickness is a stroke — the
/// same class as `MNEMONIC_UNDERLINE_PX` beside it.
/// A hairline stroke is a stroke width and not a laid-out distance, so it does not
/// scale with `ui.spacing_unit`.
///
/// ## Why not `design::DEFAULT_WIDTH_PX`
///
/// That 2 is `ui.focus_ring_px`'s default — the **keyboard's** ring, which this mark is not.
/// A strip whose mark moved when a person changed the ring's width would change for a reason
/// that has nothing to do with the strip, and the two marks have to stay tellable apart: the
/// ring is around the tab the cursor is on and the underline is under the tab the terminal
/// shows.
pub(super) const TAB_UNDERLINE_STROKE_PX: f32 = 2.0;
/// Draws a mnemonic's **hairline** under `letter` in `text`, if the drawn text
/// carries it.
///
/// ## One drawing for the bar and for a drop-down's rows
///
/// The bar's own seven and the open menu's rows mark their letter the same way,
/// so the arithmetic lives here once: the `x` is the label's own `x` plus the
/// face's advance over the prefix, the `y` is the label's line top plus the
/// face's `ascent` plus the hairline, the width is the glyph's own advance, and
/// `MNEMONIC_UNDERLINE_PX` is the height. A constant `x` would pass on `Terminal`
/// and be wrong on `Tools`, whose letter is its second — and on a row, whose
/// letter is wherever the table put it.
///
/// `text` is the text **as drawn**: a row whose label was ellipsized before its
/// letter shows no underline, because the letter is not on the screen.
///
/// `mark` is the letter and **where it stands** in `text`: `mark.1` is the
/// catalogue marker's position
/// ([`emuterra_session::i18n::Marked::letter_byte`]) — and not
/// `text.find(mark.0)`. A translated label may carry the same character earlier
/// in its sentence (`Zatvori &tab` marks the `t` of *tab*), and the line belongs
/// under the glyph the marker chose. An offset past the drawn text, or one at
/// which the letter does not stand, draws nothing.
pub(super) fn underline_mnemonic(
    c: &mut Chrome,
    m: &Measurer,
    text_x: f32,
    line_y: f32,
    text: &str,
    mark: (char, usize),
    color: [f32; 4],
) {
    let (letter, byte) = mark;
    if !text
        .get(byte..)
        .is_some_and(|rest| rest.starts_with(letter))
    {
        return;
    }
    let glyph = &text[byte..byte + letter.len_utf8()];
    fill(
        c,
        &Band::at(
            text_x + m.width(&text[..byte]),
            line_y + m.ascent() + MNEMONIC_UNDERLINE_PX,
            m.width(glyph),
            MNEMONIC_UNDERLINE_PX,
        ),
        color,
    );
}

pub(super) fn paint_menu_bar(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &HitMap,
) {
    fill(c, &l.menu_bar, cfg.surface_3);
    if l.menu_bar.is_empty() {
        return;
    }
    let y = text_y(&l.menu_bar, m);
    for spot in &map.menu {
        let Hit::MenuItem(i) = spot.hit else {
            continue;
        };
        // The STATE is the source of the text and the map only of the geometry, so a
        // map that names more items than the state has is SKIPPED, not indexed past.
        // This was `state.menu[i]` and it panicked with "index out of bounds: the len
        // is 0 but the index is 0" the moment a caller built the two from different
        // lists - which a test does by accident and an application does the day one of
        // them grows a field.
        //
        // `paint_tabs` two functions below already had this guard. It is here now for
        // the same reason it is there: a painter that can be made to panic by its own
        // inputs takes the window down.
        let Some(text) = state.menu.get(i) else {
            continue;
        };
        // The spot is wider than the text - half a padding either side, because the
        // gap between two items has to be clickable too - so the label goes back
        // inside by exactly that half. Every label in this module is `FaceId::UI` at
        // `m.px`: the chrome has one typeface and one size (`ui.chrome_font_pt`), and
        // a label drawn in another face reads as a fault rather than as emphasis.
        //
        // The plate covers the **click target**, not the text: the whole point of the
        // half-padding is that the gap between two menu entries is as clickable as
        // the entries, and a hover that stops at the last glyph makes a third of the
        // target look dead. At rest the look carries no fill and nothing is drawn, so
        // a menu bar nobody is pointing at is the picture it always was.
        let look =
            crate::look::surface_for(crate::look::interaction_of(&spot.hit, state, true), cfg);
        plate(c, &spot.band, &look, cfg);
        let label_x = spot.band.x + MENU_PAD * 0.5;
        c.labels.push(Label {
            x: label_x,
            y,
            text: text.clone(),
            color: look.text,

            face: FaceId::UI,
            px: m.px,
        });
        // The mnemonic's underline: one hairline under the one letter `Alt`
        // makes this menu answer to. It is drawn **while `Alt` is held** and not
        // always, because the bar is otherwise the ordinary desktop menu bar a
        // person reads without a keyboard, and seven permanent underlines would
        // read as links.
        //
        // The x is the **measured** prefix width and not a per-letter offset:
        // `Tools` answers to its second letter, and a constant `0` or an average
        // advance would put the line under the wrong glyph the moment the font
        // or the label changed. The offset is the **marker's** position in the
        // catalogue, so a letter the title also carries earlier is underlined
        // where the marker put it.
        if state.alt_held {
            if let Some(mark) = crate::menu_bar::mnemonic_mark_at(i) {
                underline_mnemonic(c, m, label_x, y, text, mark, look.text);
            }
        }
    }
}

/// The toolbar's **label face**: the window's own face at `ui.toolbar_label_px`.
///
/// One function because three places ask for the same two answers: the painter draws the
/// line at this size, the painter asks it for the **line box** it centres the icon and the
/// label with, and the hit map measures a button's width with it. A second `with_px`
/// spelling at any of those would be a second size with the same name.
pub(super) fn toolbar_label_measurer<'f>(m: &Measurer<'f>, cfg: &ChromeConfig) -> Measurer<'f> {
    m.with_px(cfg.toolbar_label_px)
}

/// The shared slot width for every toolbar button, in pixels. The widest translated
/// label determines the slot, so icon centres stay evenly spaced in every language.
///
/// `label` is included for custom toolbar states; the normal toolbar also measures all
/// catalogue labels so every button receives the same width. The map and painter use this
/// one result, and no group separator consumes part of a label.
pub fn toolbar_spot_width(label: &str, cfg: &ChromeConfig, m: &Measurer) -> f32 {
    let label_m = toolbar_label_measurer(m, cfg);
    let widest = toolbar_buttons()
        .iter()
        .map(|button| label_m.width(&button.label))
        .fold(label_m.width(label), f32::max);
    (cfg.toolbar_icon_px.max(1.0) + TOOL_GAP * 2.0).max(widest + TOOL_LABEL_AIR * 2.0) + TOOL_GAP
}

pub(super) fn paint_toolbar(
    m: &Measurer,
    c: &mut Chrome,
    l: &Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'_>,
    map: &HitMap,
    icons: crate::icons::IconResolver<'_>,
) {
    fill(c, &l.toolbar, cfg.surface_2);
    if l.toolbar.is_empty() {
        return;
    }
    // The icon's edge and the label's size come from `ui.toolbar_icon_px` and
    // `ui.toolbar_label_px`, both × `ui.ui_scale`, never from a constant: the twelve
    // 26 px squares this replaced were the other half of that rule (a size in the code
    // and nowhere else), and `tests/icons.rs` is what checks that changing either key
    // moves what is drawn.
    let edge = cfg.toolbar_icon_px;
    let label_m = toolbar_label_measurer(m, cfg);
    // The **line box**, not `px`: the block centred in the band is the icon, the gap and
    // the box a line of the label's face actually occupies (`Measurer::line_height`).
    // Centring the em instead leaves the label's descenders outside the box and gives a
    // hover plate a pad above the icon that is not the pad below the text.
    let line = label_m.line_height();
    let content = edge + TOOL_ICON_GAP + line;
    let top = l.toolbar.y + (l.toolbar.h - content).max(0.0) * 0.5;
    let label_y = top + edge + TOOL_ICON_GAP;

    for spot in &map.toolbar {
        let Hit::ToolbarButton(i) = spot.hit else {
            continue;
        };
        // Same as the menu: the spot carries a half-gap either side, and the button
        // itself is the spot without it.
        //
        // And the same bound: the **state** names the labels and the map only the
        // geometry, so a map with more buttons than the state has labels skips them
        // rather than indexing past it. This was `&state.toolbar[i]` and it panicked
        // the same way `state.menu[i]` did — found by the same test run, one function
        // later. `grep -n 'state\.[a-z_]*\['` is the check that would have found both
        // at once; it is written down here so the third one has to be looked for.
        let Some(toolbar_button) = state.toolbar.get(i) else {
            continue;
        };
        // The plate the button gets, from the same table every other control uses. **At
        // rest the look carries no fill, so no plate is pushed at all**.
        let interaction = crate::look::interaction_of(
            &spot.hit,
            state,
            crate::look::is_enabled(&spot.hit, state.toolbar, state.menu),
        );
        let look = crate::look::surface_for(interaction, cfg);
        let button = Band {
            x: spot.band.x + TOOL_GAP * 0.5,
            y: top,
            w: spot.band.w - TOOL_GAP,
            h: content,
        };
        // The whole button, not just the icon: a hover that lights the icon and not
        // the label is a hover on a square in the middle of a band, and the words under
        // it would look like a caption rather than part of the control.
        plate(c, &button, &look, cfg);
        tool_button(
            m,
            &label_m,
            c,
            icons,
            button.x,
            top,
            label_y,
            button.w,
            edge,
            &toolbar_button.label,
            toolbar_button.key,
            cfg,
            &look,
        );
    }
}

/// One toolbar button: the usual icon **over** a one-line label.
///
/// ## What changed, and what it was
///
/// The gallery's first Windows capture has **220** distinct colours and the toolbar is
/// still the region a person notices first, because twelve identical cyan squares read as
/// a rendering fault rather than as a design.
///
/// Now: one Fluent icon, rasterised from SVG and tinted by the theme's `icon_*` role, and
/// **no plate at rest**. A hover pushes a rounded `surface_3` plate, and the icon stays
/// visible on it.
///
/// ## Why the label's first letter is the fallback and not a hole
///
/// An icon that cannot be rasterised — a broken SVG, a full store, a size the rasteriser
/// refuses — must leave something a person can read. That is drawn here rather than in the
/// resolver because the resolver knows nothing about labels: it is handed an `IconId` and
/// a size, and answering "what is this called" from inside it would mean the resolver
/// carries the toolbar's labels too.
///
/// ## `Exit` gets the red power icon because the manifest says so
///
/// Not because of a special case here. `exit` is tinted `icon_red` in `MANIFEST.toml` and
/// `power_red()`.
#[allow(
    clippy::too_many_arguments,
    reason = "a painter is handed the frame's state explicitly instead of reading a struct of globals; the signature is the state"
)]
pub(super) fn tool_button(
    m: &Measurer,
    label_m: &Measurer,
    c: &mut Chrome,
    icons: crate::icons::IconResolver<'_>,
    x: f32,
    top: f32,
    label_y: f32,
    button_w: f32,
    edge: f32,
    label: &str,
    key: &str,
    cfg: &ChromeConfig,
    look: &crate::look::Look,
) {
    let ix = x + (button_w - edge) * 0.5;
    // The **icon** is looked up by the button's **key**, and not by the label it
    // draws: the label is the catalogue's, so in Serbian it is *Pomoć* and an
    // icon table keyed by the English word would draw nothing.
    if let Some(id) = crate::icons::icon_for_key(key) {
        // `.round()`: the resolver's cache key is a `u32`, and `32.0 * 1.275 = 40.8`
        // would otherwise be two cache entries — and two rasterisations — for one size.
        let px = edge.round().max(1.0) as u32;
        if let Some(image) = icons(id, px) {
            c.icons.push(emuterra_termgpu::pipeline::IconQuad::new(
                ix, top, edge, edge, image,
            ));
        } else {
            fallback_initial(c, cfg, m, ix, top, edge, label);
        }
    } else {
        fallback_initial(c, cfg, m, ix, top, edge, label);
    }

    // Measured, centred and drawn at the **label's** own size (`ui.toolbar_label_px`),
    // from the one measurer `paint_toolbar` also takes the line box from: a label
    // measured at the window's type size and drawn at this one would be off-centre by
    // half the difference, and a label drawn at the type size would overflow the button
    // the map reserved for it.
    let text_w = label_m.width(label);
    c.labels.push(Label {
        x: x + (button_w - text_w) * 0.5,
        y: label_y,
        text: label.to_string(),
        // The look's **text** colour, so a `NotBuilt` button's label is muted and
        // nothing else in this function needs to know what `Interaction::Disabled`
        // means.
        color: look.text,

        face: FaceId::UI,
        px: label_m.px,
    });
}

/// The label's first letter on a neutral rounded plate, in place of an icon.
///
/// ## Why the plate and not bare text
///
/// "Draws the icon's **label initial** on a neutral plate". The plate is what makes it
/// read as *a placeholder for an icon* rather than as a button whose label is one letter
/// long — which is what bare text on the toolbar's background would look like, and which
/// is the shape of defect this repository keeps finding.
///
/// ## Why this cannot make `the_toolbar_pushes_no_plate_at_rest` fail
///
/// Because it only runs when the icon is **missing**, and the criterion is about a
/// toolbar whose icons are all present. A criterion that also forbade the fallback would
/// be a criterion that says "a missing icon may be invisible".
pub(super) fn fallback_initial(
    c: &mut Chrome,
    cfg: &ChromeConfig,
    m: &Measurer,
    ix: f32,
    top: f32,
    edge: f32,
    label: &str,
) {
    let mut chars = label.chars();
    let Some(first) = chars.next() else {
        // An empty label has no initial. Nothing is drawn, which is right: there is no
        // button, and an empty plate where a button was would be the fault.
        return;
    };
    let upper: String = first.to_uppercase().collect();
    c.rects
        .push(Rect::solid(ix, top, edge, edge, cfg.surface_3).rounded(cfg.corner_radius));
    let text_w = m.width(&upper);
    c.labels.push(Label {
        x: ix + (edge - text_w) * 0.5,
        y: top + (edge - m.px) * 0.5,
        text: upper,
        color: cfg.text_primary,
        face: FaceId::UI,
        px: m.px,
    });
}
