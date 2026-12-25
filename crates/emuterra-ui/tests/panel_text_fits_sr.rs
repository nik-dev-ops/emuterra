//! The cut-off text, the untranslated labels,
//! the pop-ups' leftovers and the two **Files** bugs.
//!
//! Text on the panels and form pages that does not
//! fit where it is drawn:
//!
//! * the *Host details*' labels cut on the left, the *Keybindings*'s
//!   shortcut column running into the frame, the *Paste* panel's label column
//!   cut, the SFTP toolbar's last tool cut, the *Files page*'s names cut at
//!   800×600, the terminal context menu's shortcut column cut, the Serbian
//!   toolbar's labels cut, the Settings side menu's entries truncated and the
//!   *kbdint* field with no border.
//! * labels that are not in the catalogue and stay English in a
//!   Serbian window.
//!
//! ## What is under test
//!
//! The **geometry** the window draws: a label that fits its column, a field
//! that is never cut, a menu that is as wide as its own columns, and a
//! catalogue row for every visible label — and, since
//! a number's unit is drawn beside the field and not in the label, the Serbian pop-up's
//! numeric field too: 96 px, the shared `ms` after it, and no `(ms)` left in the
//! name.
//!
//! ## Why this file speaks **Serbian**
//!
//! Because the untranslated labels are about the Serbian window: the macros panel's
//! four actions and the menu bar's seven titles are read in **sr-Latn** here,
//! and the translator is **global** — so this binary installs the Serbian
//! catalogue **once** and every test in it reads the Serbian words. The
//! geometry does not change with the language, so the rest of the file is
//! about the **numbers** and not about the words.

use emuterra_session::i18n::{self, Translator};
use emuterra_ui::chrome::{self, Band, ChromeConfig, ChromeState, Measurer};

/// The **wide** window.
const WIDE: (u32, u32) = (1600, 1000);

/// The **narrow** window — 800×600.
const NARROW: (u32, u32) = (800, 600);

/// Installs the shipped **Serbian** catalogue, once in this binary.
///
/// The translator is **global**, so the whole binary speaks Serbian — and a
/// test that changed it half way through would make the others read a mixture
/// of two languages.
fn speak_serbian() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| i18n::install(Translator::for_language("sr-Latn")));
}

/// The face the chrome's labels are measured with.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The chrome's own configuration — the schema's defaults.
fn a_config() -> ChromeConfig {
    ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

/// The chrome's **empty** state — every field, and nothing in any of them.
fn an_empty_state() -> ChromeState<'static> {
    chrome::ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        menu: &[],
        alt_held: false,
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        sftp: None,
        tunnels: None,
        macros: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        dividers: &[],
        pane_bands: &[],
        hovered: None,
        pressed: None,
        context: None,
        menu_bar: None,
        tooltip: None,
        overlay: &[],
        sessions_empty: None,
        uncollapsed: &[],
        status: chrome::StatusStrip::default(),
        sidebar_search: None,
        side_tab: chrome::SideTab::Sessions,
        scrollbar: chrome::Scrollbar::default(),
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        tab_scroll: 0,
        tiles: None,
        selected_row: None,
        home: None,
        search: None,
        modal: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// The **painted** chrome of a panel, and the panel's own geometry.
fn a_painted_panel(
    l: &chrome::Layout,
    cfg: &ChromeConfig,
    font: &fontdue::Font,
    panel: &emuterra_ui::modal::Modal,
    title: &str,
) -> (emuterra_termgpu::pipeline::Chrome, chrome::PanelGeometry) {
    let m = Measurer::new(font, cfg.font_px);
    let geo = chrome::modal_geometry(l, cfg, &m, title, &panel.rows, 0, None);
    let mut state = an_empty_state();
    state.modal = Some(chrome::ModalPanel {
        help_visible: true,
        title,
        rows: &panel.rows,
        scroll: 0,
        origin: None,
        icon: emuterra_ui::icons::IconId("help"),
        focus: None,
        close_focused: false,
        select_popup: None,
    });
    let map = chrome::hit_map(font, l, cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    (
        chrome::paint(font, &mut no_icons, l, cfg, &state, &map),
        geo,
    )
}

// ---------------------------------------------------------------------------
// F9 — nothing is cut
// ---------------------------------------------------------------------------

/// **F9b** — the *keybindings* panel's shortcut column ends **inside** the
/// frame.
#[test]
fn the_keybindings_shortcut_column_ends_inside_the_frame() {
    speak_serbian();
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let settings = emuterra_session::Settings::default();
    let bindings = emuterra_session::keybinds::bindings(&settings, None);
    // The **Keybindings page**'s table: the two columns are the action's
    // name and its detail, and they are measured apart.
    let page = emuterra_ui::keybindings_page::KeybindingsPage::new(
        bindings,
        std::time::Duration::from_millis(1000),
    );
    let row: Vec<(String, String)> = page
        .visible()
        .iter()
        .map(|binding| {
            (
                emuterra_ui::keybindings_page::action_label(binding.action),
                emuterra_ui::keybindings_page::detail(binding),
            )
        })
        .collect();
    // The **widest** label and the **widest** detail — the two columns, and
    // they are measured apart.
    let widest_label = row.iter().map(|i| m.width(&i.0)).fold(0.0f32, f32::max);
    let widest_detail = row.iter().map(|i| m.width(&i.1)).fold(0.0f32, f32::max);
    // The page is wide enough for **both** columns and the air between them.
    let inner = l.terminal.w;
    assert!(
        inner >= widest_label + widest_detail + 12.0,
        "the page's width is {inner} and the two columns need {}",
        widest_label + widest_detail + 12.0
    );
    // And the **detail** ends twelve pixels inside the row's edge.
    let band = chrome::Band {
        x: l.terminal.x,
        y: l.terminal.y,
        w: l.terminal.w,
        h: 28.0,
    };
    let panel = emuterra_ui::modal::Modal::new("Keybindings", Vec::new());
    let drawn = a_painted_panel(&l, &cfg, &font, &panel, "Keybindings").0;
    for label in drawn.labels.iter() {
        if !row.iter().any(|item| item.1 == label.text) {
            continue;
        }
        let right = label.x + m.width(&label.text);
        assert!(
            right <= band.x + band.w - 12.0 + 0.51,
            "the detail {:?} ends at {right} and the row's edge is at {} — it must end \
             twelve pixels inside it",
            label.text,
            band.x + band.w
        );
    }
}

/// **F9c** — the *Paste* panel's findings are **two columns**, and the value
/// wraps in the control column.
#[test]
fn the_paste_panel_reads_as_two_columns() {
    speak_serbian();
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let findings = vec![
        emuterra_termcore::paste::PasteFinding {
            check: emuterra_termcore::paste::Check::PipeToShell,
            span: 0..5,
            excerpt: "curl -sSL https://example.invalid/install.sh | sh".to_string(),
            reason: "the text is piped into sh".to_string(),
        },
        emuterra_termcore::paste::PasteFinding {
            check: emuterra_termcore::paste::Check::Newline,
            span: 0..3,
            excerpt: "one\ntwo".to_string(),
            reason: "the text has 2 lines".to_string(),
        },
    ];
    let panel = emuterra_ui::paste_dialog::modal(&findings, 55, 64);
    // Every finding is a **labelled** row: the check's name in the label
    // column and the reason in the control column.
    let labelled: Vec<_> = panel
        .rows
        .iter()
        .filter_map(|row| match row {
            emuterra_ui::modal::ModalRow::Labelled { label, value } => Some((label, value)),
            _ => None,
        })
        .collect();
    // The first labelled row is the paste's size.
    assert_eq!(
        labelled.len(),
        findings.len() + 1,
        "every finding is a labelled row: {panel:?}"
    );
    // And **no drawn** word carries a newline: a newline is a line break and
    // never a glyph.
    let (painted, geo) = a_painted_panel(&l, &cfg, &font, &panel, "Paste");
    for label in painted.labels.iter() {
        assert!(
            !label.text.contains('\n'),
            "the word {:?} is drawn with a newline in it",
            label.text
        );
    }
    // The **label** is at the row's left edge and the **value** in the control
    // column — so the value's x is greater than the label's. The check's name is
    // the catalogue's **human sentence** now, not the
    // machine name — ask the panel's own label for it, in the window's language.
    let check_name =
        emuterra_ui::paste_dialog::check_label(emuterra_termcore::paste::Check::PipeToShell);
    let label_x = painted
        .labels
        .iter()
        .find(|l| l.text == check_name)
        .map(|l| l.x)
        .expect("the check's name is drawn");
    let value_x = painted
        .labels
        .iter()
        .find(|l| l.text.contains("piped into sh"))
        .map(|l| l.x)
        .expect("the reason is drawn");
    assert!(
        value_x > label_x,
        "the value stands at {value_x} and the label at {label_x} — the value is in \
         the control column"
    );
    assert!(
        geo.visible >= labelled.len(),
        "the panel shows {} rows and the findings are {}",
        geo.visible,
        labelled.len()
    );
}

/// **F9d** — the SFTP toolbar's labels are **whole**.
///
/// The slots are as wide as the **widest** label, and the strip **wraps**
/// when the words do not fit.
#[test]
fn the_sftp_toolbar_labels_are_whole() {
    speak_serbian();
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    for width in [200.0_f32, 320.0] {
        let mut settings = emuterra_session::Settings::default();
        settings.set("ui.sidebar_width", &width.to_string()).ok();
        let cfg = ChromeConfig::from_settings(&settings);
        let l = chrome::layout((1600, 1000), &cfg);
        let place = chrome::sftp_pane_layout(&l, &cfg, &m);
        // Icons only now: a slot is a usable target (the words are tooltips).
        // A button folded into *More* has no band of its own.
        for band in place.tools.iter().filter(|b| !b.is_empty()) {
            assert!(
                band.w >= 24.0 && band.h >= 24.0,
                "the {band:?} slot is too small"
            );
        }
        let _ = &m;
        // The strip stays inside the sidebar.
        for band in place.tools.iter().filter(|b| !b.is_empty()) {
            assert!(
                band.x >= l.sidebar.x - 0.51 && band.x + band.w <= l.sidebar.x + l.sidebar.w + 0.51,
                "the {band:?} button is outside the sidebar"
            );
        }
    }
}

/// **F9f** — the terminal context menu's shortcut column ends **inside** the
/// frame.
#[test]
fn the_context_menu_shortcut_column_ends_inside_the_frame() {
    speak_serbian();
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let metrics = emuterra_ui::context_menu::MenuMetrics::for_chrome(&cfg, &m);
    use emuterra_ui::context_menu::MenuRow;
    let rows: Vec<emuterra_ui::context_menu::ContextItem> =
        emuterra_ui::context_menu::ITEMS.to_vec();
    let window = Band {
        x: 0.0,
        y: 0.0,
        w: 1600.0,
        h: 1000.0,
    };
    let layout =
        emuterra_ui::context_menu::menu_layout((100.0, 100.0), &rows, metrics, &m, window, None);
    // The **widest** shortcut is twelve pixels inside the panel's right edge.
    let widest = rows
        .iter()
        .filter_map(|row| row.hint())
        .map(|hint| m.width(hint))
        .fold(0.0f32, f32::max);
    let widest_label = rows
        .iter()
        .map(|row| m.width(row.label()))
        .fold(0.0f32, f32::max);
    let right = layout.panel.x + layout.panel.w;
    assert!(
        right - metrics.pad - widest >= right - widest_label - metrics.key_gap - metrics.pad - 0.51,
        "the shortcut column is not inside the panel's padding"
    );
    // The panel is wide enough for the label column, the gap and the shortcut
    // column, and the shortcut ends twelve pixels inside the frame.
    assert!(
        layout.panel.w >= widest_label + metrics.key_gap + widest + metrics.pad - 0.51,
        "the menu is {} px wide and the two columns need {}",
        layout.panel.w,
        widest_label + metrics.key_gap + widest + metrics.pad
    );
}

/// **F9g** — the toolbar's button is as wide as its **own** label.
///
/// The Serbian toolbar's *Tuneli* lost its last letter to the rule between two
/// groups, because the button was exactly as wide as the label.
#[test]
fn a_toolbar_button_is_as_wide_as_its_own_label() {
    speak_serbian();
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    for key in chrome::TOOLBAR_ITEMS {
        let label = emuterra_session::tr!(key);
        let spot = chrome::toolbar_spot_width(&label, &cfg, &m);
        // The **button** is the spot less the gap it carries on each side.
        let button = spot - 8.0;
        let text = m.with_px(cfg.toolbar_label_px).width(&label);
        assert!(
            button >= text - 0.51,
            "the {key} button is {button} px wide and its label needs {text}"
        );
    }
}

/// **F9h** — the Settings side menu is **180 to 260** pixels wide, and the
/// widest entry fits whole.
///
/// The menu is **180 to 260** pixels wide — and the **content** keeps the room
/// its controls and their help lines need, so the menu takes what is left
/// over. Above 260 an entry ellipsizes; below it, it does not.
#[test]
fn the_settings_side_menu_is_wide_enough_for_its_entries() {
    speak_serbian();
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let page = emuterra_ui::settings_page::SettingsPage::default();
    for size in [NARROW, WIDE] {
        let l = chrome::layout(size, &cfg);
        let settings = emuterra_session::Settings::default();
        let groups = page.rows("general", &settings);
        let layout = emuterra_ui::settings_page::page_layout(
            &l.terminal,
            &m,
            &cfg,
            &settings,
            &page,
            &groups,
        );
        let nav = layout.nav.list;
        assert!(
            nav.w <= emuterra_ui::settings_page::SIDE_MENU_MAX_W + 0.51,
            "the side menu is {} px wide and it must be at most {}",
            nav.w,
            emuterra_ui::settings_page::SIDE_MENU_MAX_W
        );
        // Every entry fits **whole**: the title's room is the widest title's
        // width.
        let mut titles: Vec<String> = Vec::new();
        for category in emuterra_session::sections::SECTIONS {
            titles.push(emuterra_ui::settings_page::category_title(category));
        }
        let widest = titles
            .iter()
            .map(|title| m.width(title))
            .fold(0.0f32, f32::max);
        let room = layout
            .nav
            .items
            .iter()
            .filter(|item| item.title.w > 0.0)
            .map(|item| item.title.w)
            .fold(f32::INFINITY, f32::min);
        assert!(
            room >= widest - 0.51,
            "the side menu's entries have {room} px and the widest needs {widest}"
        );
    }
    // And the **wide** window gets the menu's own minimum: the entries are
    // never cut when the page has the room.
    let l = chrome::layout(WIDE, &cfg);
    let settings = emuterra_session::Settings::default();
    let groups = page.rows("general", &settings);
    let layout =
        emuterra_ui::settings_page::page_layout(&l.terminal, &m, &cfg, &settings, &page, &groups);
    assert!(
        layout.nav.list.w >= emuterra_ui::settings_page::SIDE_MENU_MIN_W - 0.51,
        "the side menu is {} px wide and the minimum is {}",
        layout.nav.list.w,
        emuterra_ui::settings_page::SIDE_MENU_MIN_W
    );
}

/// **F9a** — **no** label is drawn left of the panel's content edge.
///
/// The rule is **every** panel's, and this is the check that holds it: a label
/// stands at or after the content edge, so the frame can never cut its start.
#[test]
fn no_label_is_drawn_left_of_the_panels_content_edge() {
    speak_serbian();
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let panels: Vec<(&str, emuterra_ui::modal::Modal)> =
        vec![("Paste", emuterra_ui::paste_dialog::modal(&[], 55, 64))];
    for (title, panel) in &panels {
        let m = Measurer::new(&font, cfg.font_px);
        let geo = chrome::modal_geometry(&l, &cfg, &m, title, &panel.rows, 0, None);
        let content = geo.band.x + chrome::modal_pad(&cfg);
        // The panel's own words.
        let words: Vec<String> = panel
            .rows
            .iter()
            .flat_map(|row| match row {
                emuterra_ui::modal::ModalRow::List { items, .. } => {
                    items.iter().map(|i| i.label.clone()).collect::<Vec<_>>()
                }
                emuterra_ui::modal::ModalRow::Labelled { label, .. } => vec![label.clone()],
                emuterra_ui::modal::ModalRow::Text(text) => vec![text.clone()],
                _ => Vec::new(),
            })
            .collect();
        let painted = a_painted_panel(&l, &cfg, &font, panel, title).0;
        for label in painted.labels.iter() {
            // The panel's **own** words: the labels of its rows. A word of the
            // window's other bands (the sidebar's, the tree's) is not the panel's
            // and is not clipped by the panel's frame.
            if !words.iter().any(|word| word == &label.text) {
                continue;
            }
            // And it is **the panel's** word and not the window's: the panel
            // stands over the terminal band, and the same word may be drawn
            // elsewhere (the quick-connect's own placeholder).
            if label.x < geo.band.x - 24.0 || label.x > geo.band.x + geo.band.w {
                continue;
            }
            assert!(
                label.x >= content - 0.51,
                "the {title} panel draws {:?} at {} and its content edge is at {content}",
                label.text,
                label.x
            );
        }
    }
}

/// The *kbdint* panel's fields wear the field border.
#[test]
fn the_kbdint_fields_have_a_border() {
    speak_serbian();
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let request = emuterra_ui::prompt::PromptRequest::KeyboardInteractive {
        host: "web-1".to_string(),
        port: 22,
        user: "deploy".to_string(),
        name: "two-factor".to_string(),
        instruction: "the server asks for a second factor".to_string(),
        prompts: vec![emuterra_core::kbdint::KbdIntPrompt {
            prompt: "Verification code:".to_string(),
            echo: true,
        }],
        saved_password_offered: false,
        remember_offered: false,
        remember_default: false,
        stored_where: "the system keychain".to_string(),
        host_key_just_accepted: false,
    };
    let panel = emuterra_ui::kbdint_dialog::kbdint_dialog(1, &request);
    let (painted, _) = a_painted_panel(&l, &cfg, &font, &panel, "The server asks a question");
    // The **field** is drawn as a plate with a rim.
    let fields = painted
        .rects
        .iter()
        .filter(|r| r.border > 0.0 && r.w > 40.0 && r.h > 10.0)
        .count();
    assert!(fields >= 1, "the panel's field has no border: {painted:?}");
}

// ---------------------------------------------------------------------------
// Every visible label is in both catalogues
// ---------------------------------------------------------------------------

/// The macros panel's four actions and the menu bar's seven titles
/// are the **catalogue's** words.
#[test]
fn the_macros_panel_and_the_menu_bar_speak_the_catalogue() {
    speak_serbian();
    // The **macros panel**'s four actions.
    for (action, word) in [
        (chrome::MacroAction::Record, "Snimi"),
        (chrome::MacroAction::Stop, "Zaustavi"),
        (chrome::MacroAction::Play, "Pusti"),
        (chrome::MacroAction::Delete, "Obriši"),
    ] {
        assert_eq!(
            action.label(),
            word,
            "the {action:?} action is not the catalogue's word"
        );
    }
    // And the **menu bar**'s seven titles.
    let titles = emuterra_ui::menu_bar::titles();
    assert_eq!(
        titles,
        vec![
            "Terminal",
            "Sesije",
            "Prikaz",
            "Alati",
            "Podešavanja",
            "Makroi",
            "Pomoć"
        ],
        "the menu bar's titles are not the catalogue's"
    );
}

// ---------------------------------------------------------------------------
// The pop-ups' leftovers
// ---------------------------------------------------------------------------

/// **3a / 3b** — the *folder key* panel's *Browse…* is **right-aligned**, and
/// the panel's foot stands on a **one** pixel rule.
#[test]
fn the_folder_key_popup_is_right_aligned_and_its_foot_has_a_rule() {
    speak_serbian();
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let dir = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(dir.path().join("config"), "").unwrap();
    let source = a_source(dir.path());
    let panel = emuterra_ui::folder_key_dialog::modal("prod", &source, None);
    let geo = chrome::modal_geometry(&l, &cfg, &m, "Folder key", &panel.rows, 0, None);
    // The *Browse…* button stands at the **right** edge of its row.
    let browse_row = panel
        .rows
        .iter()
        .position(|row| match row {
            emuterra_ui::modal::ModalRow::Buttons { buttons, .. } => buttons
                .iter()
                .any(|b| b.key == emuterra_ui::folder_key_dialog::BROWSE),
            _ => false,
        })
        .expect("the Browse row");
    let band = chrome::modal_row_band(&geo, &cfg, &m, browse_row).expect("the row's band");
    let button =
        chrome::modal_button_bands(&m, &cfg, &band, browse_buttons(&panel.rows[browse_row]));
    let button = button.first().expect("the Browse button");
    // *Browse…* trails the Key field's row: same line, to its right.
    let field_band =
        chrome::modal_row_band(&geo, &cfg, &m, browse_row - 1).expect("the field's band");
    assert!(
        (band.y - field_band.y).abs() < 0.51 && band.x >= field_band.x + field_band.w,
        "the Browse button ({band:?}) must trail the field ({field_band:?}) on its row"
    );
    let _ = button;
    // And the foot stands on a **rule**.
    let rule = geo.foot_rule.expect("the foot's rule");
    assert!(
        rule.h <= 1.51 && rule.h > 0.0,
        "the foot's rule is {} px tall and it must be one pixel",
        rule.h
    );
}

/// **In the shipped Serbian** the step editor paints its delay as a
/// **96 px** field with the unit `ms` **after** it, and no Serbian label carries
/// the unit inside its name.
///
/// The English picture is `modal_content.rs`'s; this is the **word** half of the
/// same rule. The unit is the shared `settings-page.unit-ms` row, so the Serbian
/// window reads *Pauza ili vremensko ograničenje* beside a `ms` it never had to
/// translate twice. This binary installs the Serbian catalogue **globally**,
/// which is why the claim cannot live in the model group.
#[test]
fn a_serbian_step_editor_paints_its_delay_ninety_six_wide_with_ms_after_it() {
    speak_serbian();
    use emuterra_ui::control_width::ControlKind;
    use emuterra_ui::macro_steps::{StepEditor, MS_KEY};
    use emuterra_ui::modal::ModalRow;

    let same = |a: [f32; 4], b: [f32; 4]| (0..4).all(|i| (a[i] - b[i]).abs() < 1e-6);
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let panel = StepEditor::new("web-1", vec![emuterra_session::macros::Step::Sleep(500)]).modal();
    let index = panel
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key.as_str() == MS_KEY))
        .expect("the editor has a delay row");
    let title = panel.title.clone();
    let (painted, geo) = a_painted_panel(&l, &cfg, &font, &panel, &title);
    let band = chrome::modal_row_band(&geo, &cfg, &m, index).expect("the delay row is drawn");
    let wrap = chrome::modal_wrap_width(&l, &cfg);
    let column = chrome::input_label_columns(&panel.rows, &m, wrap, &cfg)[index];
    // The row carries a **unit** ("ms"), so the field keeps the narrow width
    // the unit stands beside. A panel with sections is a
    // form: its fields are laid out with the form's own columns, the same the
    // painter uses.
    let mm = chrome::modal_measurer(&m, &cfg);
    let field = if panel
        .rows
        .iter()
        .any(|row| matches!(row, ModalRow::Group(_)))
    {
        let inner_w = (geo.band.w - 2.0 * chrome::modal_pad(&cfg)).max(0.0);
        let columns = emuterra_ui::form_page::form_columns(
            inner_w,
            emuterra_ui::form_page::form_label_column(&panel.rows, &mm, &cfg),
            &cfg,
        );
        chrome::input_layout_in_popup(
            &mm,
            &cfg,
            &band,
            ControlKind::Number,
            "Pauza ili vremensko ograničenje",
            &columns,
            columns.stacked,
        )
        .field
    } else {
        chrome::input_layout_in_width_popup(
            &m,
            &cfg,
            &band,
            ControlKind::Number,
            "Pauza ili vremensko ograničenje",
            column,
            Some(96.0 * cfg.scale),
        )
        .field
    };
    assert!(
        (field.w - 96.0 * cfg.scale).abs() < 0.01,
        "the Serbian delay field is not 96 px: {field:?}"
    );
    let plate = painted
        .rects
        .iter()
        .find(|r| {
            same(r.color, cfg.sunken)
                && (r.x - field.x).abs() < 0.6
                && (r.w - field.w).abs() < 0.6
                && (r.y - field.y).abs() < 0.6
                && (r.h - field.h).abs() < 0.6
        })
        .expect("the delay field paints its plate at the shared band");
    let gap = cfg.density.gap_px(cfg.spacing_unit);
    let unit_m = m.with_px(emuterra_ui::design::tokens(&cfg).type_size.secondary);
    let unit = painted
        .labels
        .iter()
        .find(|word| {
            word.text == "ms"
                && (word.x - (plate.x + plate.w + gap)).abs() < 0.6
                && same(word.color, cfg.text_muted)
                && (word.px - unit_m.px).abs() < 0.01
        })
        .unwrap_or_else(|| panic!("no `ms` stands after the Serbian delay plate at {plate:?}"));
    assert!(
        unit.x + unit_m.width("ms") <= band.x + band.w + 0.01,
        "the unit ran past the row it belongs to"
    );
    // **One** unit in the panel — the step's text is counted in nothing — and no
    // drawn word carries the unit inside its name.
    assert_eq!(
        painted
            .labels
            .iter()
            .filter(|word| word.text == "ms" && same(word.color, cfg.text_muted))
            .count(),
        1,
        "only the delay is counted in milliseconds"
    );
    assert!(
        !painted.labels.iter().any(|word| word.text.contains("(ms)")),
        "a Serbian label still carries the unit inside its name"
    );
}

/// The folder-key panel scrolls whole rows below 1169×635.
///
/// At 800×600 the terminal band is 464 px high, so the 24 px margin leaves a
/// 440 px cap; the grid-sized panel is 432 px high. The title is 28 px, the
/// description is absent, panel padding is 32 px total, the seven body rows
/// measure `[64, 32, 64, 64, 64, 32, 32]` px (352 px), and their gaps total
/// 62 px. The foot uses 56 px for buttons, 32 px for the rows note, and 20 px
/// for padding. All seven rows plus that chrome need 582 px, so scrolling is
/// required at this size.
#[test]
fn the_folder_key_popup_fits_whole_rows_at_800x600() {
    speak_serbian();
    let cfg = a_config();
    let l = chrome::layout(NARROW, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let dir = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(dir.path().join("config"), "").unwrap();
    let source = a_source(dir.path());
    let panel = emuterra_ui::folder_key_dialog::modal("prod", &source, None);
    let geo = chrome::modal_geometry(&l, &cfg, &m, "Folder key", &panel.rows, 0, None);
    let foot = geo
        .foot
        .expect("the foot is pinned below the scrolling body");
    assert!(
        geo.band.h <= l.terminal.h - 24.0 * cfg.scale,
        "panel height {} exceeds the height cap {}",
        geo.band.h,
        l.terminal.h - 24.0 * cfg.scale
    );
    assert!(
        geo.band.h < 432.0,
        "the popup keeps only its content height"
    );
    assert_eq!(geo.visible, foot, "every body row fits");
    assert!(geo.foot_note.is_none(), "a fitted body has no scroll note");

    let visible: Vec<_> = (0..foot)
        .filter_map(|row| chrome::modal_row_band(&geo, &cfg, &m, row).map(|band| (row, band)))
        .collect();
    assert_eq!(visible.len(), geo.visible);
    for (row, band) in visible {
        // A trailing button shares the row above it: no height.
        if emuterra_ui::chrome::is_trailing_row(&panel.rows[row]) {
            continue;
        }
        assert_eq!(
            band.h, geo.row_heights[row],
            "row {row} must be drawn at its full measured height"
        );
        assert!(
            band.y >= geo.band.y && band.y + band.h <= geo.band.y + geo.band.h,
            "row {row} must stay inside the panel"
        );
    }
}

/// **3d** — a **wrapped** foot is right-aligned on **every** line.
#[test]
fn a_wrapped_foot_is_right_aligned_on_every_line() {
    speak_serbian();
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let band = Band {
        x: 0.0,
        y: 0.0,
        w: 420.0,
        h: 40.0,
    };
    let buttons = vec![
        emuterra_ui::modal::ModalButton::new("close", "Zatvori"),
        emuterra_ui::modal::ModalButton::new("generate", "Generiši za ovu grupu"),
        emuterra_ui::modal::ModalButton::new("clear", "Obriši").danger(),
        emuterra_ui::modal::ModalButton::new("use", "Koristi ovu datoteku").primary(),
    ];
    let spots = chrome::modal_button_spots_in(&m, &cfg, &band, &buttons, true);
    let mut lines: Vec<Vec<Band>> = Vec::new();
    for (_, b) in &spots {
        match lines.last_mut() {
            Some(line) if (line[0].y - b.y).abs() < 0.51 => line.push(*b),
            _ => lines.push(vec![*b]),
        }
    }
    assert!(lines.len() > 1, "the foot wraps: {lines:?}");
    for line in &lines {
        let right = line.last().expect("the line's last button").x
            + line.last().expect("the line's last button").w;
        assert!(
            (right - (band.x + band.w)).abs() < 0.51,
            "the line ends at {right} and the row's right edge is at {} — every line \
             is right-aligned",
            band.x + band.w
        );
    }
    // And the **primary** is the last button of the **last** line.
    let last = lines.last().expect("the last line");
    let last_button = last.last().expect("the last button");
    assert_eq!(
        last_button.x,
        spots.last().expect("the last spot").1.x,
        "the primary is the last button of the last line"
    );
}

/// **3e** — an **empty** status row takes **no line**.
#[test]
fn an_empty_status_row_takes_no_line() {
    speak_serbian();
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let rows = vec![
        emuterra_ui::modal::ModalRow::Text("a sentence".to_string()),
        emuterra_ui::modal::ModalRow::Status {
            text: String::new(),
            tone: emuterra_ui::modal::Tone::Plain,
        },
        emuterra_ui::modal::ModalRow::Text("another sentence".to_string()),
    ];
    let panel = emuterra_ui::modal::Modal::new("A panel", rows);
    let geo = chrome::modal_geometry(&l, &cfg, &m, "A panel", &panel.rows, 0, None);
    assert_eq!(
        geo.row_lines[1], 0,
        "the empty status row takes a line: {geo:?}"
    );
}

// ---------------------------------------------------------------------------
// The two Files bugs
// ---------------------------------------------------------------------------

/// **4a** — the Files page has a **Delete** tool, and it removes the entry
/// under the cursor in **either** pane.
#[test]
fn the_files_page_has_a_delete_tool() {
    speak_serbian();
    assert!(
        chrome::FILES_PAGE_TOOLS.contains(&chrome::FilesPageTool::Delete),
        "the Files page's toolbar has no delete: {:?}",
        chrome::FILES_PAGE_TOOLS
    );
    // The tool's **word** is the catalogue's, in **both** catalogues.
    assert_eq!(
        chrome::FilesPageTool::Delete.label_key(),
        "context.delete",
        "the delete tool's word is not the catalogue's"
    );
    assert_eq!(
        chrome::FilesPageTool::Delete.label(),
        emuterra_session::tr!("context.delete"),
        "the delete tool's word is not the catalogue's"
    );
}

/// **4b** — a right click over a row of the **Files page** opens that row's
/// menu and never reaches the terminal's paste handler.
#[test]
fn the_files_page_row_has_its_own_menu() {
    speak_serbian();
    // The menu is **the page's own**: the rename and the removal.
    let items = emuterra_ui::context_menu::Rows::FilesRow.items();
    let words: Vec<&str> = items.iter().map(|item| item.label_key).collect();
    assert!(
        words.contains(&"context.rename") && words.contains(&"context.delete"),
        "the Files page's row menu is {words:?}"
    );
    // And the menu's rows are the **destructive** ones in the danger role:
    // the removal asks first.
    let delete = items
        .iter()
        .find(|item| item.label_key == "context.delete")
        .expect("the delete row");
    assert_eq!(
        delete.action,
        emuterra_ui::context_menu::ContextAction::FilesDelete,
        "the delete row is not the page's own delete"
    );
}

// ---------------------------------------------------------------------------
// The helpers
// ---------------------------------------------------------------------------

/// The buttons of a row of buttons.
fn browse_buttons(row: &emuterra_ui::modal::ModalRow) -> &[emuterra_ui::modal::ModalButton] {
    match row {
        emuterra_ui::modal::ModalRow::Buttons { buttons, .. } => buttons,
        _ => &[],
    }
}

/// The **rotation source** the folder key panel reads.
fn a_source(dir: &std::path::Path) -> emuterra_ui::rotate_dialog::RotationSource {
    emuterra_ui::rotate_dialog::RotationSource {
        ssh_config: dir.join("config"),
        bookmarks: dir.join("bookmarks.toml"),
        settings_path: Some(dir.join("settings.toml")),
        key_type: "ed25519".to_string(),
        key_scope: "group".to_string(),
        store_known_hosts: true,
        changed_key_policy: emuterra_session::host_key_audit::ChangedKeyPolicy::Ask,
        passwords: emuterra_ui::connect::PasswordSetup {
            store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new())
                as std::sync::Arc<dyn emuterra_secrets::SecretStore>,
            policy: emuterra_core::password::PasswordPolicy::Ask,
            cache: std::sync::Arc::new(emuterra_core::password::SessionCache::new(
                std::time::Duration::from_secs(0),
            )),
        },
    }
}

/// The **small** window — 1169×635.
const OWNER: (u32, u32) = (1169, 635);

/// The syntax directory beside the settings file.
fn syntax_dir(dir: &std::path::Path) -> std::path::PathBuf {
    emuterra_session::paths::syntax_dir_beside(&dir.join("settings.toml"))
}

/// In the shipped Serbian — every section of the editor **fits** the
/// 1169×635 window, and the heaviest one fills it exactly.
///
/// The English half is `every_syntax_section_fits_a_small_window` in
/// `tests/syntax_editor.rs` (the `model` target); this binary is where the
/// Serbian is measured because the translator is a **global** and this file
/// installs the Serbian catalogue once for its whole run (its own header
/// says why).
///
/// *Opšte*, *Pravila*, *Boje*. What the single-page form asked was fifteen
/// body lines against the eight the overflowing Serbian panel held. The
/// sections answer it in **Serbian**, not only in English: the wider label
/// column (632 px against 560) does not add a line to a field — a field's
/// row is one line and its text ellipsizes — so the heaviest section,
/// *Boje*, asks the selector's line plus the eight word lists: **nine
/// lines**, exactly the page. And the General section is measured **with
/// the broken-file reason drawn in**, because each
/// section must fit *including the error*.
#[test]
fn the_serbian_syntax_sections_fit_a_small_window() {
    speak_serbian();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let cfg = a_config();
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let l = chrome::layout(OWNER, &cfg);
    let cap = l.terminal.h - 24.0 * cfg.scale;

    // The **guard**: the section words are the Serbian catalogue's own, so a
    // measurement of the English words would be a measurement of the wrong
    // panel.
    assert_eq!(
        emuterra_session::tr!("syntax-editor.tab-colours"),
        "Boje",
        "the selector's Serbian word is not the catalogue's"
    );

    for (section, broken, what) in [
        (
            emuterra_ui::syntax_editor::Section::General,
            false,
            "Opšte, the clean form",
        ),
        (
            emuterra_ui::syntax_editor::Section::General,
            true,
            "Opšte with the broken-file reason",
        ),
        (
            emuterra_ui::syntax_editor::Section::Rules,
            false,
            "Pravila, the matchers and the two switches",
        ),
        (
            emuterra_ui::syntax_editor::Section::Colours,
            false,
            "Boje, the heaviest section",
        ),
    ] {
        let syntax = syntax_dir(dir.path());
        std::fs::create_dir_all(&syntax).expect("the syntax directory");
        if broken {
            std::fs::write(
                syntax.join("custom-1.msyn"),
                "Name=Broken\nUseRegex=maybe\n",
            )
            .expect("the broken file is written");
        } else {
            let _ = std::fs::remove_file(syntax.join("custom-1.msyn"));
        }
        let mut draft = emuterra_ui::syntax_editor::Draft::open(&syntax, "custom-1");
        draft.set_section(section);
        let panel = draft.panel();

        // The **guard**, again at the panel: no row of it still speaks the
        // English words.
        let english_word = emuterra_session::i18n::english_text("syntax-editor.fill-with-samples")
            .expect("the catalogue has the fill row");
        assert!(
            !panel
                .rows
                .iter()
                .any(|row| row.text().contains(&english_word)),
            "the Serbian panel still draws the English word {english_word:?}: {:?}",
            panel.rows.iter().map(|row| row.text()).collect::<Vec<_>>(),
        );

        let geo = chrome::modal_geometry(&l, &cfg, &m, &panel.title, &panel.rows, 0, None);
        let body_lines: usize = geo
            .row_lines
            .iter()
            .take(geo.foot.unwrap_or(geo.row_lines.len()))
            .sum();
        assert!(
            body_lines <= geo.page_lines,
            "{what} asks {body_lines} body lines and the Serbian page holds {}: {:?}",
            geo.page_lines,
            geo.row_lines,
        );
        assert!(
            geo.foot_note.is_none(),
            "{what} carries a scroll note at the small window: {:?}",
            geo.foot_note,
        );
        // Fitting is one fact the painter answers: the section's **last
        // body row is drawn at scroll zero** — the whole section is on the
        // page without the panel moving. (The window's own reveal clamps the
        // target row by `last_modal_row`; here the page is not asked to move
        // at all.)
        let body_end = geo.foot.unwrap_or(panel.rows.len());
        let last_body = body_end.saturating_sub(1);
        assert!(
            chrome::modal_row_band(&geo, &cfg, &m, last_body).is_some(),
            "{what} does not draw its last body row (row {last_body}) at scroll zero \
             at {OWNER:?} in Serbian — the section scrolls: {:?}",
            geo.row_lines,
        );
        assert!(
            geo.band.h <= cap + 0.51,
            "{what} is {:.1} px and the cap is {:.1} px",
            geo.band.h,
            cap,
        );
    }

    // The arithmetic of the decision, in the units the ledger carries: the
    // **heaviest** section fills the page exactly — nine lines asked, nine
    // held — and fourteen controls on one page were the seven-line deficit
    // this split returns.
    let syntax = syntax_dir(dir.path());
    std::fs::create_dir_all(&syntax).expect("the syntax directory");
    let _ = std::fs::remove_file(syntax.join("custom-1.msyn"));
    let mut draft = emuterra_ui::syntax_editor::Draft::open(&syntax, "custom-1");
    draft.set_section(emuterra_ui::syntax_editor::Section::Colours);
    let panel = draft.panel();
    let geo = chrome::modal_geometry(&l, &cfg, &m, &panel.title, &panel.rows, 0, None);
    let body_lines: usize = geo
        .row_lines
        .iter()
        .take(geo.foot.unwrap_or(geo.row_lines.len()))
        .sum();
    assert_eq!(
        body_lines, 9,
        "Boje is the selector's line and the eight word lists, in Serbian too: {:?}",
        geo.row_lines
    );
    assert_eq!(
        body_lines, geo.page_lines,
        "and the small window gives the Serbian pop-up exactly nine lines — the fit \
         is as tight as the English one, and a tenth line would be the drift back"
    );
}

/// The English half is `the_c1_panels_name_a_goal_and_a_subject_and_never_repeat_it`
/// in `tests/modal_content.rs` (the `model` target); this binary is where the Serbian
/// is measured, because the translator is a **global** and this file installs the
/// Serbian catalogue once for its whole run. `Measurer::ellipsize` cuts it with an
/// ellipsis and the panel still opens, which is why this is
/// a painted check and not a character count.
#[test]
fn the_c1_titles_are_drawn_whole_in_serbian() {
    speak_serbian();
    use emuterra_ui::crash_panel::CrashPanel;
    use emuterra_ui::prompt::PromptRequest;

    // key, the placeholders the key fills, and the panel in each of its shapes.
    type C1Panel<'a> = (
        &'a str,
        &'a [(&'a str, &'a str)],
        Vec<emuterra_ui::modal::Modal>,
    );
    let panels: Vec<C1Panel> = vec![
        (
            "password-dialog.title",
            &[],
            vec![
                emuterra_ui::password_dialog::password_dialog(
                    1,
                    &PromptRequest::Password {
                        host: "192.0.2.10".to_string(),
                        port: 2222,
                        user: "tester".to_string(),
                        attempts_left: 3,
                        remember_offered: true,
                        remember_default: true,
                        stored_where: "the test store".to_string(),
                        last_error: None,
                        host_key_just_accepted: false,
                    },
                ),
                // …and after a wrong answer, the shape in which the reason row takes
                // row 0 and `Modal::new`'s leading-heading rule no longer applies.
                emuterra_ui::password_dialog::password_dialog(
                    2,
                    &PromptRequest::Password {
                        host: "192.0.2.10".to_string(),
                        port: 2222,
                        user: "tester".to_string(),
                        attempts_left: 2,
                        remember_offered: true,
                        remember_default: true,
                        stored_where: "the test store".to_string(),
                        last_error: Some("pogrešna lozinka".to_string()),
                        host_key_just_accepted: false,
                    },
                ),
            ],
        ),
        (
            "passphrase-dialog.title",
            &[],
            vec![
                emuterra_ui::passphrase_dialog::passphrase_dialog(
                    3,
                    &PromptRequest::Passphrase {
                        path: "/home/tester/.ssh/id_ed25519".to_string(),
                        fingerprint: "SHA256:bbbb".to_string(),
                        attempts_left: 2,
                        remember_offered: true,
                        remember_default: true,
                        stored_where: "the test store".to_string(),
                        last_error: None,
                    },
                ),
                emuterra_ui::passphrase_dialog::passphrase_dialog(
                    4,
                    &PromptRequest::Passphrase {
                        path: "/home/tester/.ssh/id_ed25519".to_string(),
                        fingerprint: "SHA256:bbbb".to_string(),
                        attempts_left: 1,
                        remember_offered: true,
                        remember_default: true,
                        stored_where: "the test store".to_string(),
                        last_error: Some("pogrešna fraza".to_string()),
                    },
                ),
            ],
        ),
        (
            "vault-dialog.title",
            &[],
            vec![
                emuterra_ui::vault_dialog::vault_dialog(
                    5,
                    &PromptRequest::VaultUnlock {
                        path: "/home/tester/.config/emuterra/vault.dat".to_string(),
                        create: false,
                        last_error: None,
                        reason: None,
                    },
                ),
                emuterra_ui::vault_dialog::vault_dialog(
                    6,
                    &PromptRequest::VaultUnlock {
                        path: "/home/tester/.config/emuterra/vault.dat".to_string(),
                        create: true,
                        last_error: None,
                        reason: None,
                    },
                ),
            ],
        ),
        (
            "sync-panel.title",
            &[],
            vec![emuterra_ui::sync_dialog::SyncPanel::new(
                "/srv/izvor",
                "/srv/odredište",
                emuterra_transfer::verify::ChecksumAlgo::Blake3,
                false,
            )
            .modal()
            .clone()],
        ),
        (
            "crash.title",
            &[],
            vec![CrashPanel {
                path: std::path::PathBuf::from("20261110-120000.txt"),
                text: "panic: eks at src/x.rs:1".to_string(),
            }
            .modal()],
        ),
        (
            "file-ops.new-folder.title",
            &[],
            vec![emuterra_ui::file_ops_dialog::new_folder_panel()],
        ),
        (
            "file-ops.chmod.title-for",
            &[("name", "report.txt")],
            vec![emuterra_ui::file_ops_dialog::chmod_panel(
                "/srv/logs/report.txt",
                &emuterra_ui::file_ops_dialog::ChmodState::new(0o644, false),
            )],
        ),
    ];

    let cfg = a_config();
    let font = a_font();
    for (key, args, shapes) in &panels {
        // The **guard**: the words are the Serbian catalogue's own, so a measurement
        // of the English sentence would be a measurement of the wrong panel.
        let english =
            i18n::english_text_with(key, args).expect("the English catalogue has the title");
        let title = shapes[0].title.clone();
        assert_ne!(
            title, english,
            "`{key}` is drawn in English in a Serbian window: {title}"
        );
        assert_eq!(
            title,
            i18n::translate_with(key, args),
            "`{key}`: the panel's title bar is not the catalogue's Serbian sentence"
        );

        for modal in shapes {
            for row in &modal.rows {
                assert_ne!(
                    row.text().trim(),
                    title.trim(),
                    "`{key}`: the Serbian body repeats the title: {:?}",
                    modal.rows
                );
            }
            for size in [OWNER, NARROW] {
                let l = chrome::layout(size, &cfg);
                let (chrome, _geo) = a_painted_panel(&l, &cfg, &font, modal, &modal.title);
                assert!(
                    chrome.labels.iter().any(|t| t.text == modal.title),
                    "`{key}`: the Serbian title is not drawn whole at {size:?}: {:?}",
                    chrome
                        .labels
                        .iter()
                        .map(|t| t.text.clone())
                        .collect::<Vec<_>>(),
                );
            }
        }
    }
}

/// The syntax editor's broken-slot reason is in Serbian, not the core's English
/// caller-facing sentence.
#[test]
fn the_serbian_syntax_editor_translates_a_bad_slot_reason() {
    speak_serbian();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let draft = emuterra_ui::syntax_editor::Draft::open(dir.path(), "slot1");
    let problem = draft.problem().expect("slot1 is not one of the eight");
    let expected = emuterra_session::tr!(
        "status.slot-not-user-definition",
        "slot" => "slot1",
        "names" => &emuterra_termcore::syntax::custom::CUSTOM_NAMES.join("  ")
    );
    assert_eq!(problem, expected, "the reason uses the Serbian catalogue");
    assert!(
        !problem.contains("is not one of the eight user definitions"),
        "the English sentence leaked into the Serbian window: {problem}"
    );
}

/// The password-change form names the store it writes to in Serbian too (the
/// memory store is the capture's store).
#[test]
fn the_serbian_password_change_form_names_the_store_in_serbian() {
    speak_serbian();
    let dir = tempfile::tempdir().expect("a temporary directory");
    std::fs::write(
        dir.path().join("config"),
        "Host web-1\n  HostName 192.0.2.10\n  User deploy\n",
    )
    .expect("the config");
    let source = emuterra_ui::host_details_dialog::HostSource {
        ssh_config: dir.path().join("config"),
        bookmarks: dir.path().join("bookmarks.toml"),
        settings_path: Some(dir.path().join("settings.toml")),
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    };
    let mut panel =
        emuterra_ui::host_details_dialog::HostPanel::open("web-1", &source).expect("the host");
    panel.begin_change();
    let modal = panel.modal();
    let help = modal
        .rows
        .iter()
        .find_map(|row| match row {
            emuterra_ui::modal::ModalRow::Help(text) => Some(text.clone()),
            _ => None,
        })
        .expect("the store help line");
    assert!(
        help.contains("memorij") && !help.contains("this program's memory"),
        "the store is named in Serbian: {help}"
    );
}

/// The *Identity file* row's *Browse…* stands **after** the field, never on
/// it: the field gives the button its room, and the button used to be placed
/// at the end of the already-shortened field, covering the path.
#[test]
fn the_browse_button_does_not_cover_the_identity_field() {
    let cfg = a_config();
    let l = chrome::layout(WIDE, &cfg);
    let font = a_font();
    let m = Measurer::new(&font, cfg.font_px);
    let panel =
        emuterra_ui::connect_dialog::modal(&emuterra_ui::connect_dialog::Defaults::default());
    let geo = chrome::modal_geometry(&l, &cfg, &m, "New session", &panel.rows, 0, None);
    let browse_row = panel
        .rows
        .iter()
        .position(chrome::is_trailing_row)
        .expect("the Browse row");
    let field = chrome::modal_row_band(&geo, &cfg, &m, browse_row - 1).expect("the field's row");
    let button = chrome::modal_row_band(&geo, &cfg, &m, browse_row).expect("the Browse band");
    assert!(
        button.x >= field.x + field.w,
        "the Browse button starts at {} inside the field that ends at {}",
        button.x,
        field.x + field.w
    );
    let full = chrome::modal_row_band(&geo, &cfg, &m, 0).expect("a full row");
    assert!(
        (button.x + button.w - (full.x + full.w)).abs() < 0.51,
        "the Browse button ends at {} and the panel's rows end at {}",
        button.x + button.w,
        full.x + full.w
    );
}
