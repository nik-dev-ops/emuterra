//! The **colour picker** on the Settings page — the settings-input plan's
//! **T4**.
//!
//! ## What is proved here
//!
//! 1. the **swatch** is a target of its own, and the picker opens from the
//!    **value** as well as from the swatch;
//! 2. the picker starts from the colour the window **draws** now — the theme's
//!    own colour for an inherited key — and not from the row's string;
//! 3. **OK** writes a **pending** value: the file is untouched until *Apply*;
//! 4. **Cancel** writes nothing at all;
//! 5. **Reset** on an inherited theme key leaves the **drawn** colour
//!    unchanged;
//! 6. the sheet's own keys reach it: `Esc` closes it, the arrows drive the hue
//!    band and the square, and the hex field takes the typing;
//! 7. *Reset* is **labelled** with what the key inherits from;
//! 8. the sheet holds every control — and the square stays a pressable target —
//!    at the smallest supported window **in both catalogues**, with no scroll.
//!
//! ## Why the proofs go through the pointer
//!
//! Because the pointer is the door a person uses, and a model that answers a
//! test but not a click is a model nobody can reach: every proof here opens
//! the sheet, presses its buttons and reads the **file** afterwards.

use emuterra_session::i18n;
use emuterra_session::Settings;
use emuterra_ui::chrome::{Band, Hit};
use emuterra_ui::settings_page::{
    ColourFocus, ColourFoot, ColourInherit, RowColour, SETTINGS_COLOUR_SQUARE_PX,
};

/// The **smallest supported window** — the size at which a popup must hold every
/// control without a scroll.
const FLOOR: (u32, u32) = (1169, 635);

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

/// The window over a recording transport whose **settings file** says `body`.
///
/// The file is a person's file: it may hold the *inherit* spelling of a
/// colour (`ui.accent = ""`), and the window then draws the **theme's** own
/// colour for that role.
struct ColourWindow {
    app: emuterra_ui::TerminalApp,
    _dir: tempfile::TempDir,
    /// The size the hits and the layout are measured at. The interaction proofs
    /// use a comfortable window; the **forms** proof uses the design's floor.
    size: (u32, u32),
}

impl ColourWindow {
    fn new(body: &str) -> Self {
        Self::scaled(body, None)
    }

    /// The same window with its chrome built at `scale`.
    fn scaled(body: &str, scale: Option<f32>) -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, body).expect("the settings file is written");
        let settings = Settings::load(&path).expect("the settings file loads");
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        let bindings =
            emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse");
        let app = emuterra_ui::TerminalApp::new(
            "settings-colour",
            std::ffi::OsString::from("/bin/sh"),
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(
                emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
            ),
            bindings,
            0,
            match scale {
                Some(scale) => {
                    emuterra_ui::chrome::ChromeConfig::from_settings_with_scale(&settings, scale)
                }
                None => emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
            },
        )
        .with_settings(&settings)
        .with_settings_path(&path);
        Self {
            app,
            _dir: dir,
            size: (1200, 800),
        }
    }

    /// Measures the window at the design's **floor** size (1169 × 635) — the
    /// size every popup is proved not to scroll at.
    fn at_floor(&mut self) {
        self.size = FLOOR;
        self.app.refresh_hits(FLOOR);
    }

    /// The window over the demo file: the theme is *solarized*, so the theme's
    /// own accent differs from the schema's default hex and the two can be
    /// told apart.
    fn themed() -> Self {
        Self::new("[ui]\ntheme = \"solarized\"\n")
    }

    /// The page is open on the **Appearance** section, where the chrome's own
    /// colours live, and the hits are measured.
    fn open(&mut self) {
        assert!(
            self.app.show_settings_page_section("Appearance"),
            "the Appearance section did not open"
        );
        // The swatches are the subject, not the help: collapsed, the colour rows
        // stay on the floor-size window's first screen (the help opens expanded).
        self.app.settings_page_mut().help_expanded = false;
        self.app.refresh_hits(self.size);
    }

    /// The band of the target `hit` names, from the window's **own** map.
    fn band_of(&self, hit: Hit) -> Band {
        self.app
            .hit_map()
            .settings_hits
            .iter()
            .find(|spot| spot.hit == hit)
            .map(|spot| spot.band)
            .unwrap_or_else(|| panic!("{hit:?} is not a target of the page"))
    }

    /// Clicks the middle of the target `hit` names.
    fn click(&mut self, hit: Hit) {
        let band = self.band_of(hit);
        self.app
            .click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);
        self.app.refresh_hits(self.size);
    }

    /// The sheet that is open, or the test's own failure.
    fn sheet(&self) -> &RowColour {
        self.app
            .settings_page()
            .colour
            .as_ref()
            .expect("the colour sheet is not open")
    }

    /// The file's own text — the only honest answer to "what was written".
    fn file(&self) -> String {
        std::fs::read_to_string(self._dir.path().join("settings.toml")).expect("the file reads")
    }

    /// The colour the row `key` **draws** — the effective one, read from
    /// the layout the painter and the a11y tree read.
    fn drawn(&self, key: &str) -> Option<String> {
        let layout = self.app.settings_page_layout();
        layout
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .enumerate()
            .find(|(_, row)| row.key == key)
            .and_then(|(index, _)| layout.row_colour_hex.get(index).cloned().flatten())
    }

    /// The key of the page's row at `index` — the index space every
    /// `Hit::PageRow`, `Hit::PageControl` and `Hit::PageColourChip` names.
    fn row_key(&self, index: usize) -> &'static str {
        self.app
            .settings_page_layout()
            .groups
            .iter()
            .flat_map(|group| group.rows.iter())
            .nth(index)
            .map(|row| row.key)
            .expect("the row is there")
    }

    /// The **first** colour row's swatch — the target the picker opens from.
    ///
    /// The chip's index is the **row's** place in the drawn order, and the
    /// first colour row is not the first row of the page, so the chip is
    /// looked up and not assumed.
    fn first_chip(&self) -> Hit {
        self.app
            .hit_map()
            .settings_hits
            .iter()
            .map(|spot| spot.hit)
            .find(|hit| matches!(hit, Hit::PageColourChip(_)))
            .expect("a colour row has a swatch")
    }
}

fn a_plain_key(code: emuterra_termcore::KeyCode) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        ctrl: false,
        alt: false,
    }
}

// ---------------------------------------------------------------------------
// The proofs
// ---------------------------------------------------------------------------

/// **The swatch is a target of its own**, and the picker opens from it.
#[test]
fn the_swatch_is_a_target_and_the_picker_opens_from_it() {
    let mut window = ColourWindow::themed();
    window.open();
    // The chip is a target of its own: a row's colour, beside the row.
    let chips: Vec<Hit> = window
        .app
        .hit_map()
        .settings_hits
        .iter()
        .map(|spot| spot.hit)
        .filter(|hit| matches!(hit, Hit::PageColourChip(_)))
        .collect();
    assert!(
        !chips.is_empty(),
        "no colour row has a swatch target on the Appearance page"
    );
    // And it opens the picker.
    window.click(chips[0]);
    let sheet = window.sheet();
    assert!(
        emuterra_ui::settings_page::is_colour_key(sheet.key),
        "the chip opened a sheet for `{}`, which is not a colour key",
        sheet.key
    );
}

/// **The picker opens from the value as well as from the swatch** — the
#[test]
fn the_picker_opens_from_the_value_too() {
    let mut window = ColourWindow::themed();
    window.open();
    let chip = window
        .app
        .hit_map()
        .settings_hits
        .iter()
        .map(|spot| spot.hit)
        .find(|hit| matches!(hit, Hit::PageColourChip(_)))
        .expect("a colour row has a swatch");
    let index = match chip {
        Hit::PageColourChip(index) => index,
        _ => unreachable!("the chip is a chip"),
    };
    let key = window.row_key(index);
    // The row's own **value** opens the same sheet the chip opens.
    window.click(Hit::PageControl(index));
    assert_eq!(
        window.sheet().key,
        key,
        "the value opened a sheet for another row"
    );
}

/// **The picker starts from the colour the window draws now** — the theme's
/// own colour for an inherited key, and not the row's string.
#[test]
fn the_picker_starts_from_the_colour_the_window_draws() {
    let mut window = ColourWindow::themed();
    window.open();
    window.click(window.first_chip());
    let sheet = window.sheet();
    // The drawn colour of that row, from the **layout** — the one answer the
    // chip paints and the a11y value reads.
    let drawn = window.drawn(sheet.key).expect("the row draws a colour");
    assert_eq!(
        sheet.hex.value(),
        drawn,
        "the picker started from `{}` and the window draws `{}`",
        sheet.hex.value(),
        drawn
    );
    // And for an inherited theme key the two are **not** the schema's default
    // hex: the default is the *inheritance*, the theme's colour is what the
    // window draws. If they were the same, the proof could not tell the two
    // apart.
    let default = emuterra_session::defaults::spec_for(sheet.key)
        .map(|spec| spec.default)
        .unwrap_or_default();
    assert_ne!(
        default, drawn,
        "the theme's colour and the schema's default are the same, so the \
         proof cannot tell them apart — pick another theme"
    );
}

/// **OK writes a pending value, and the file waits for *Apply***.
#[test]
fn the_pickers_ok_writes_a_pending_value_and_the_file_waits_for_apply() {
    let mut window = ColourWindow::themed();
    window.open();
    window.click(window.first_chip());
    let key = window.sheet().key;
    let before = window.file();
    // The sheet's **OK** — clicked where it is drawn.
    window.click(Hit::PageColourButton(ColourFoot::Ok));
    // The sheet closed and the page holds a **pending** value.
    assert!(
        window.app.settings_page().colour.is_none(),
        "OK left the sheet open"
    );
    let pending = window
        .app
        .settings_page()
        .pending
        .get(key)
        .cloned()
        .unwrap_or_else(|| panic!("{key} holds no pending value"));
    assert!(
        emuterra_session::colour::is_colour(&pending),
        "the pending value `{pending}` is not a colour"
    );
    // And the **file** is untouched: the pending value is the page's, and it
    // waits for *Apply*.
    assert_eq!(window.file(), before, "OK wrote the file before Apply");
}

/// ***Cancel* writes nothing**.
#[test]
fn the_pickers_cancel_writes_nothing() {
    let mut window = ColourWindow::themed();
    window.open();
    window.click(window.first_chip());
    let before = window.file();
    window.click(Hit::PageColourButton(ColourFoot::Cancel));
    assert!(
        window.app.settings_page().colour.is_none(),
        "Cancel left the sheet open"
    );
    assert!(
        window.app.settings_page().pending.is_empty(),
        "Cancel left a pending value: {:?}",
        window.app.settings_page().pending
    );
    assert_eq!(window.file(), before, "Cancel wrote the file");
}

/// **Reset on an inherited theme key leaves the drawn colour unchanged**:
/// the file holds the *inherit* spelling, the window draws the **theme's**
/// colour, and Reset writes the schema's own default — which the theme still
/// overrides, so the picture does not move.
#[test]
fn the_reset_on_an_inherited_theme_key_leaves_the_drawn_colour_unchanged() {
    let mut window = ColourWindow::new("[ui]\naccent = \"\"\ntheme = \"solarized\"\n");
    window.open();
    let before = window.drawn("ui.accent").expect("the row draws a colour");
    // Open the sheet on that very row.
    let index = window
        .app
        .settings_page_layout()
        .groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .position(|row| row.key == "ui.accent")
        .expect("the row is on the page");
    window.click(Hit::PageColourChip(index));
    assert_eq!(window.sheet().key, "ui.accent");
    // **Reset** — the one control for "inherit".
    window.click(Hit::PageColourButton(ColourFoot::Reset));
    // The pending value is the schema's own default ...
    let pending = window
        .app
        .settings_page()
        .pending
        .get("ui.accent")
        .cloned()
        .expect("Reset wrote no pending value");
    let default = emuterra_session::defaults::spec_for("ui.accent")
        .map(|spec| spec.default)
        .unwrap_or_default();
    assert_eq!(
        pending, default,
        "Reset wrote `{pending}` and the schema's default is `{default}`"
    );
    // ... and the **drawn** colour has not moved: the default is what the
    // theme overrides, so the picture is the theme's colour still.
    assert_eq!(
        window.drawn("ui.accent"),
        Some(before.clone()),
        "Reset moved the drawn colour from `{before}`"
    );
}

/// **The sheet's own keys reach it**: `Esc` closes it, the arrows drive the
/// band and the square, and the hex field takes the typing.
#[test]
fn the_sheets_own_keys_reach_it() {
    let mut window = ColourWindow::themed();
    window.open();
    window.click(window.first_chip());
    let start = window.sheet().hex.value().to_string();

    // `Tab` walks the sheet's stops: the band, the square, the field and the
    // foot's three buttons.
    window
        .app
        .press(a_plain_key(emuterra_termcore::KeyCode::Tab));
    assert_eq!(
        window.sheet().focus,
        ColourFocus::Square,
        "Tab did not move to the square"
    );
    // The arrow **nudges** the square, and the hex field says the same colour.
    window
        .app
        .press(a_plain_key(emuterra_termcore::KeyCode::Right));
    let nudged = window.sheet().hex.value().to_string();
    assert_ne!(nudged, start, "the arrow did not move the colour");

    // The **hex field** takes the typing: `Tab` twice more and a key.
    window
        .app
        .press(a_plain_key(emuterra_termcore::KeyCode::Tab));
    assert_eq!(window.sheet().focus, ColourFocus::Hex);
    window
        .app
        .press(a_plain_key(emuterra_termcore::KeyCode::Char('#')));
    assert!(
        window.sheet().hex.value().ends_with('#'),
        "the typed key did not reach the field: `{}`",
        window.sheet().hex.value()
    );

    // `Esc` closes the sheet and writes nothing.
    window
        .app
        .press(a_plain_key(emuterra_termcore::KeyCode::Escape));
    assert!(
        window.app.settings_page().colour.is_none(),
        "Esc left the sheet open"
    );
    assert!(
        window.app.settings_page().pending.is_empty(),
        "Esc left a pending value: {:?}",
        window.app.settings_page().pending
    );
}

/// **One control for "inherit", and its label says what it writes**: a chrome
/// role's default is a hex the **theme** overrides, a palette key's default
/// **is** the empty string, and a plain colour key's default is the schema's own
/// value. Three different sentences for three different things — a button
/// labelled *Reset* that writes the theme's colour is a button a person cannot
/// predict.
#[test]
fn the_reset_button_names_what_the_key_inherits_from() {
    use emuterra_ui::settings_page::colour_inherits_from;
    let cases = [
        (
            "ui.accent",
            ColourInherit::Theme,
            "colour-picker.inherit-theme",
        ),
        (
            "terminal.foreground",
            ColourInherit::Palette,
            "colour-picker.inherit-palette",
        ),
        (
            "terminal.selection_color",
            ColourInherit::Schema,
            "colour-picker.inherit-default",
        ),
    ];
    for (key, class, id) in cases {
        assert_eq!(colour_inherits_from(key), class, "{key} inherits wrongly");
        assert_eq!(
            ColourFoot::Reset.label(key),
            i18n::translate(id),
            "the Reset button under `{key}` does not name what it writes"
        );
    }
}

/// **The sheet holds every control at the design's floor window — with no
/// scroll — in both catalogues**.
///
/// The square is the control that could break the rule: it is the only one with
/// a preferred edge of its own, and the design lets it give room to the band it
/// stands in. So the proof asks both halves of the promise — everything is
/// **inside**, and what the square gave up still leaves it a target.
#[test]
fn the_sheet_holds_every_control_at_the_design_floor_window() {
    // The proof reads both catalogues, and the translator is process-wide: the
    // page target's own lock, held for the whole walk.
    let _serial = super::one_at_a_time();
    for language in ["en", "sr-Latn"] {
        in_language(language, || {
            let mut window = ColourWindow::themed();
            window.at_floor();
            window.open();
            window.click(window.first_chip());
            // The sheet as it opens: the help line's slot is reserved whether
            // the field reads or not, but the **word** in it is only there when
            // the value is unreadable — so both states are measured.
            assert_sheet_holds(&window, language, "as it opened");
            // Now the invalid state: the field is the third stop, two `Tab`s
            // from the band, and typing a non-colour makes the sheet say so.
            window
                .app
                .press(a_plain_key(emuterra_termcore::KeyCode::Tab));
            window
                .app
                .press(a_plain_key(emuterra_termcore::KeyCode::Tab));
            window
                .app
                .press(a_plain_key(emuterra_termcore::KeyCode::Char('z')));
            window
                .app
                .press(a_plain_key(emuterra_termcore::KeyCode::Char('z')));
            assert!(
                window.sheet().invalid,
                "typing `zz` into the hex field did not make it invalid ({language})"
            );
            assert_sheet_holds(&window, language, "with an unreadable field");
        });
    }
}

/// Runs `body` with the window's words in `language`, and puts the translator
/// back the way it was — the page target's own idiom for the process-wide one.
fn in_language<T>(language: &str, body: impl FnOnce() -> T) -> T {
    let previous = i18n::current();
    i18n::install(i18n::Translator::for_language(language));
    struct Restore(i18n::Translator);
    impl Drop for Restore {
        fn drop(&mut self) {
            i18n::install(self.0.clone());
        }
    }
    let _restore = Restore(previous);
    body()
}

/// Is `inner` wholly inside `outer`? A control outside its own plate is a
/// control drawn under the plate's edge, or not drawn at all.
fn inside(outer: &Band, inner: &Band) -> bool {
    inner.x >= outer.x - 0.5
        && inner.y >= outer.y - 0.5
        && inner.x + inner.w <= outer.x + outer.w + 0.5
        && inner.y + inner.h <= outer.y + outer.h + 0.5
}

/// **The square is not a sliver**: at the floor window the design lets the
/// square give up room to the band it stands in (`colour_sheet_layout`'s own
/// rule — "the square is what gives when the band is short"), and the edge
/// measured here is **191 px** in English. The bound this proof keeps is the one
/// a person would still call a target — at least **half** the design edge — so
/// that a change which ate the band is a failing test and not a square nobody
/// can press.
const SQUARE_FLOOR_RATIO: f32 = 0.5;

/// The floor-window measurement itself, in the state the sheet is in.
fn assert_sheet_holds(window: &ColourWindow, language: &str, state: &str) {
    let layout = window.app.settings_page_layout();
    let sheet = layout
        .colour
        .as_ref()
        .expect("the sheet is not drawn at the floor window");
    assert!(
        inside(&layout.content, &sheet.panel),
        "the sheet's plate leaves the page's content band at {FLOOR:?} ({language}, {state}): {:?} in {:?}",
        sheet.panel,
        layout.content
    );
    for (name, band) in [
        ("title", &sheet.title),
        ("description", &sheet.description),
        ("hue band", &sheet.hue),
        ("square", &sheet.square),
        ("hex field", &sheet.hex.text),
        ("help", &sheet.help),
    ] {
        assert!(
            inside(&sheet.panel, band),
            "the {name} is outside the sheet's plate at {FLOOR:?} ({language}, {state}): {band:?} in {:?}",
            sheet.panel
        );
    }
    let buttons: Vec<&Band> = sheet.foot.iter().flatten().collect();
    assert_eq!(
        buttons.len(),
        3,
        "the floor window lost a foot button ({language}, {state}): {:?}",
        sheet.foot
    );
    for band in buttons {
        assert!(
            inside(&sheet.panel, band),
            "a foot button is outside the plate at {FLOOR:?} ({language}, {state}): {band:?}"
        );
    }
    // **The square is still a target.** It is a square, and the band gave it
    // room to give up (the design's own rule, recorded above); what it kept is
    // still something a person presses.
    assert!(
        (sheet.square.w - sheet.square.h).abs() < 0.5,
        "the square is not a square at {FLOOR:?} ({language}, {state}): {sheet:?}"
    );
    assert!(
        sheet.square.w >= SETTINGS_COLOUR_SQUARE_PX * SQUARE_FLOOR_RATIO,
        "the square gave up its pressable size at {FLOOR:?} ({language}, {state}): {} against the design edge of {SETTINGS_COLOUR_SQUARE_PX}",
        sheet.square.w
    );
    // **And nothing scrolls**: the plate is no bigger than the band it was
    // measured against, and it holds every control (asserted above).
    assert!(
        sheet.panel.w <= layout.content.w + 0.5 && sheet.panel.h <= layout.content.h + 0.5,
        "the sheet outgrew its band at {FLOOR:?} ({language}, {state}): {:?} in {:?}",
        sheet.panel,
        layout.content
    );
}

/// **Cancel restores the row's prior draft**. *Reset* is an **immediate**
/// draft write — that is what makes it the one control for "inherit" — so a
/// person who presses it and then changes their mind has to find the row
/// exactly where they left it. A *Cancel* that leaves the Reset's value
/// pending would write a colour the person just refused.
#[test]
fn cancel_after_reset_restores_the_prior_draft() {
    let mut window = ColourWindow::new("[ui]\naccent = \"#123456\"\ntheme = \"solarized\"\n");
    window.open();
    let index = window
        .app
        .settings_page_layout()
        .groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .position(|row| row.key == "ui.accent")
        .expect("the row is on the page");
    window.click(Hit::PageColourChip(index));
    assert_eq!(window.sheet().key, "ui.accent");
    // **Reset** writes the inherit.
    window.click(Hit::PageColourButton(ColourFoot::Reset));
    assert!(
        window.app.settings_page().pending.contains_key("ui.accent"),
        "Reset wrote nothing to the draft"
    );
    // **Cancel** takes it back.
    window.click(Hit::PageColourButton(ColourFoot::Cancel));
    assert!(
        window.app.settings_page().pending.is_empty(),
        "Cancel left the Reset's value pending: {:?}",
        window.app.settings_page().pending
    );
    // `Esc` is the same door, and so is a click outside the plate.
    window.click(Hit::PageColourChip(index));
    window.click(Hit::PageColourButton(ColourFoot::Reset));
    window
        .app
        .press(a_plain_key(emuterra_termcore::KeyCode::Escape));
    assert!(
        window.app.settings_page().pending.is_empty(),
        "Esc left the Reset's value pending: {:?}",
        window.app.settings_page().pending
    );
    // And the file is still the person's own value, untouched by the sheet.
    assert!(
        window.file().contains("#123456"),
        "the sheet wrote the file: {}",
        window.file()
    );
}

/// **An unreadable hex is named and not committed**: *OK* with a field that does
/// not read keeps the sheet **open**, says the sentence under the field, and
/// leaves the draft and the file exactly as they were. A picker that quietly
/// wrote the last colour it knew would tell the person their typing did nothing,
/// and the typing is the value they asked for.
#[test]
fn an_unreadable_hex_is_named_and_not_committed() {
    let mut window = ColourWindow::themed();
    window.open();
    window.click(window.first_chip());
    let before = window.file();
    // `Tab` to the hex field and type what the colour grammar refuses.
    window
        .app
        .press(a_plain_key(emuterra_termcore::KeyCode::Tab));
    window
        .app
        .press(a_plain_key(emuterra_termcore::KeyCode::Tab));
    assert_eq!(window.sheet().focus, ColourFocus::Hex);
    for ch in "hunter2".chars() {
        window
            .app
            .press(a_plain_key(emuterra_termcore::KeyCode::Char(ch)));
    }
    assert!(
        window.sheet().invalid,
        "the field does not say the value is unreadable: `{}`",
        window.sheet().hex.value()
    );
    window.click(Hit::PageColourButton(ColourFoot::Ok));
    assert!(
        window.app.settings_page().colour.is_some(),
        "OK committed a value the field cannot read"
    );
    assert!(
        window.app.settings_page().pending.is_empty(),
        "OK put an unreadable value in the draft: {:?}",
        window.app.settings_page().pending
    );
    assert_eq!(
        window.file(),
        before,
        "an unreadable value reached the file"
    );
    assert_eq!(
        window.app.note(),
        i18n::translate("colour-picker.invalid-hex"),
        "the strip does not say why nothing was written"
    );
}

/// **The open sheet owns the pointer** — found by the Linux XTEST leg of the
/// settings-input controls.
///
/// The open sheet owns the pointer. The page layout does not guarantee that a
/// row intersects the square's centre at every window size, so this proof
/// exercises the real square hit and checks that the open sheet removes page
/// targets from the map rather than relying on incidental geometry.
#[test]
fn a_press_in_the_middle_of_the_square_moves_the_draft_and_ok_writes_it() {
    let mut window = ColourWindow::themed();
    window.open();
    window.click(window.first_chip());
    let square = window.band_of(Hit::PageColourSquare);
    let centre = (square.x + square.w * 0.5, square.y + square.h * 0.5);
    let key = window.sheet().key;
    let before = window.sheet().hex.value().to_string();
    window.app.click_at(centre.0, centre.1);
    window.app.refresh_hits(window.size);
    let after = window.sheet().hex.value().to_string();
    assert_ne!(
        before, after,
        "a press at the square's centre left the draft at `{before}` — the page's \
         row under the sheet took the click"
    );
    // The map says what the pointer answers: while the sheet is open the page's
    // rows are not targets at all, so no driver can be pointed at a band the
    // sheet has covered.
    let stolen = window
        .app
        .hit_map()
        .settings_hits
        .iter()
        .filter(|spot| {
            matches!(
                spot.hit,
                Hit::PageRow(_) | Hit::PageControl(_) | Hit::PageColourChip(_) | Hit::PageReset(_)
            )
        })
        .map(|spot| spot.hit)
        .collect::<Vec<_>>();
    assert!(
        stolen.is_empty(),
        "the open sheet left {} page target(s) in the map: {:?}",
        stolen.len(),
        stolen
    );
    // And *OK* writes the draft the press moved.
    window.click(Hit::PageColourButton(ColourFoot::Ok));
    let pending = window
        .app
        .settings_page()
        .pending
        .get(key)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        pending, after,
        "OK wrote `{pending}` and the sheet held `{after}`"
    );
}

/// A window colour nobody changed says the colour that is drawn, muted, and
/// the edit starts from it; leaving it alone writes nothing.
#[test]
fn an_unmodified_window_colour_shows_and_edits_the_drawn_colour() {
    for theme in emuterra_session::themes::names() {
        let mut window = ColourWindow::new(&format!("[ui]\ntheme = \"{theme}\"\n"));
        window.open();
        let key = "ui.accent";
        let drawn = window.drawn(key).expect("the accent row draws a colour");
        let muted = emuterra_ui::chrome::ChromeConfig::from_settings(&{
            let mut s = Settings::default();
            s.set("ui.theme", theme).expect("a theme");
            s
        })
        .text_muted;
        let painted = window.app.paint_frame(window.size);
        assert!(
            painted
                .labels
                .iter()
                .any(|l| l.text == drawn && l.color == muted),
            "{theme}: the {key} field does not say {drawn} as muted text"
        );
        window.app.settings_page_mut().selected_row = Some(key);
        window.app.settings_page_mut().focus = emuterra_ui::settings_page::PageFocus::Rows;
        window.app.refresh_hits(window.size);
        window
            .app
            .press(a_plain_key(emuterra_termcore::KeyCode::Enter));
        let edit = window
            .app
            .settings_page()
            .edit
            .as_ref()
            .expect("Enter opens the field");
        assert_eq!(
            edit.field.value(),
            drawn,
            "{theme}: the edit starts elsewhere"
        );
        window
            .app
            .press(a_plain_key(emuterra_termcore::KeyCode::Enter));
        assert!(
            window.app.settings_page().pending.is_empty(),
            "{theme}: leaving the colour alone made a change"
        );
    }
}

/// The side menu grows with the interface, so its names are whole at twice the
/// scale; where a name is hidden, the row says it on hover.
#[test]
fn the_side_menu_scales_and_a_hidden_name_has_a_tooltip() {
    use emuterra_ui::chrome::{ChromeConfig, Measurer};
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads");
    let title = |index: usize| {
        emuterra_ui::settings_page::category_title(emuterra_session::sections::SECTIONS[index])
    };
    for scale in [1.0f32, 1.5, 2.0] {
        let cfg = ChromeConfig::from_settings_with_scale(&Settings::default(), scale);
        let mut window = ColourWindow::scaled("", Some(scale));
        window.size = ((1600.0 * scale) as u32, (900.0 * scale) as u32);
        window.app.set_window_size(window.size);
        window.open();
        let m = Measurer::new(&font, cfg.font_px);
        for item in window.app.settings_page_layout().nav.items {
            assert!(
                m.width(&title(item.index)) <= item.title.w + 0.5,
                "{:?} is cut at {scale}: {} px",
                title(item.index),
                item.title.w
            );
        }
        // Narrow: icons only, and the pointer asks for the name.
        window.size = ((700.0 * scale) as u32, (900.0 * scale) as u32);
        window.app.set_window_size(window.size);
        window.app.refresh_hits(window.size);
        let layout = window.app.settings_page_layout();
        assert!(layout.nav.icons_only, "{scale}: a narrow page shows icons");
        let item = &layout.nav.items[1];
        window.app.on_pointer_moved(
            item.band.x + item.band.w * 0.5,
            item.band.y + item.band.h * 0.5,
        );
        assert_eq!(
            window.app.tooltip().map(|t| t.text),
            Some(title(item.index)),
            "{scale}: a hidden name has no tooltip"
        );
    }
}
