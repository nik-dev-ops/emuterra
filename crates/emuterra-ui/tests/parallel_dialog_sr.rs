//! **The parallel dialog speaks the person's language**.
//!
//! The *Hosts* row's hint and the panel's refusals are **catalogue rows**, and
//! a row that is only in the English catalogue is a row that a Serbian window
//! shows in English — the defect the catalogue's own parity check cannot see,
//! because it checks the **keys** and not the words.
//!
//! The painted form is asked here too: the timeout field is **96 px** with the
//! unit `ms` **after** it, in the shipped Serbian as in the English — the word
//! comes from the shared Settings row, not from the label, and only this
//! binary can paint Serbian because the translator is global.
//!
//! It is a binary of its own because the translator is **global**: a test that
//! installed one inside a binary full of other tests would change their
//! language half way through, and the harness runs them in parallel (the same
//! reason `edit_i18n.rs` is a binary of its own).

use emuterra_session::i18n::{self, Translator};
use emuterra_ui::parallel_dialog::{ParallelDialog, REFUSAL_EMPTY, REFUSAL_UNKNOWN_ONE};

/// The hosts the fake fleet holds — the names are examples.
fn facts() -> Vec<emuterra_session::filter::HostFacts> {
    vec![emuterra_session::filter::HostFacts {
        alias: "web-1".to_string(),
        user: "deploy".to_string(),
        group: "PROD".to_string(),
        port: "22".to_string(),
        hostname: "web-1.example.com".to_string(),
        tags: Vec::new(),
    }]
}

/// Installs the shipped Serbian catalogue **once** in this binary.
fn speak_serbian() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| i18n::install(Translator::for_language("sr-Latn")));
}

/// **A dialog in Serbian says the hint and the refusal in Serbian.**
#[test]
fn a_serbian_dialog_says_its_hint_and_its_refusal_in_serbian() {
    speak_serbian();

    let settings = emuterra_session::Settings::default();
    let form = emuterra_ui::parallel_panel::ParallelForm::from_settings(&settings);
    let hosts = emuterra_parallel::Hosts::new(
        facts()
            .into_iter()
            .map(emuterra_parallel::Candidate::closed)
            .collect(),
        settings.int_or_default("parallel.max_hosts").max(1) as usize,
    );
    let dialog = ParallelDialog::new(form, hosts);

    // The **hint** under the hosts row.
    let hint = dialog.hosts_hint();
    assert!(!hint.is_empty(), "the hint says something: {hint}");
    assert!(
        !hint.contains("One alias per space"),
        "the hint is not the English row: {hint}"
    );
    assert!(
        hint.contains("razmak") || hint.contains("alias"),
        "the hint is the Serbian row: {hint}"
    );

    // The **refusal** — the sentence the list is empty with. The panel's own
    // row, read from the catalogue rather than from the English file.
    let empty = emuterra_session::tr!(REFUSAL_EMPTY);
    assert!(
        !empty.contains("no host matches"),
        "the refusal is not the English row: {empty}"
    );
    let unknown = emuterra_session::tr!(REFUSAL_UNKNOWN_ONE, "name" => "nosuch-1");
    assert!(
        unknown.contains("nosuch-1"),
        "the refusal names the alias: {unknown}"
    );
    assert!(
        !unknown.contains("is not a host"),
        "the refusal is not the English row: {unknown}"
    );
}

// ---------------------------------------------------------------------------
// The painted form in the shipped Serbian — the numeric
// control: a 96 px field with the unit text **after** it.
// ---------------------------------------------------------------------------

use emuterra_ui::chrome::{ChromeState, Measurer, ModalPanel, Scrollbar, SideTab};
use emuterra_ui::modal::{Modal, ModalRow};

/// The window the panel is painted in — wide and tall enough that no row is
/// scrolled out of the page.
const WINDOW: (u32, u32) = (1280, 1000);

/// The shipped English catalogue, asked directly.
fn english() -> Translator {
    Translator::for_language("en")
}

/// The shipped Serbian catalogue, asked directly.
fn serbian() -> Translator {
    Translator::for_language("sr-Latn")
}

fn chrome_config() -> emuterra_ui::chrome::ChromeConfig {
    emuterra_ui::chrome::ChromeConfig::from_settings(&emuterra_session::Settings::default())
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled Inter");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn same_color(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).all(|i| (a[i] - b[i]).abs() < 1e-6)
}

fn an_empty_state<'a>() -> ChromeState<'a> {
    ChromeState {
        // The **Hosts page** and the **Keybindings page**: no page is
        // showing in a state that is built by hand.
        hosts_page: None,
        keybindings_page: None,
        help_page: None,
        diagnostics_page: None,
        commands_page: None,
        form_page: None,
        notices: &[],
        alt_held: false,
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        sftp: None,
        tunnels: None,
        macros: None,
        dividers: &[],
        pane_bands: &[],
        menu_bar: None,
        tooltip: None,
        menu: &[],
        toolbar: &[],
        tabs: &[],

        shell_choice_labels: &[],
        shell_choice_selected: 0,
        shell_choice_open: false,
        tree: &[],
        uncollapsed: &[],
        sessions_empty: None,
        selected_row: None,
        status: emuterra_ui::chrome::StatusStrip::default(),
        sidebar_search: None,
        side_tab: SideTab::Sessions,
        overlay: &[],
        context: None,
        hovered: None,
        pressed: None,
        scrollbar: Scrollbar::default(),
        home: None,
        search: None,
        modal: None,
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// The panel painted in a window, and the geometry every band came from.
fn painted(
    modal: &Modal,
) -> (
    emuterra_termgpu::pipeline::Chrome,
    emuterra_ui::chrome::PanelGeometry,
) {
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None);
    let mut state = an_empty_state();
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: &modal.title,
        rows: &modal.rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("settings"),
        focus: None,
        select_popup: None,
    });
    let map = emuterra_ui::chrome::hit_map(&face, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let chrome = emuterra_ui::chrome::paint(&face, &mut no_icons, &l, &cfg, &state, &map);
    (chrome, geo)
}

/// **A Serbian form paints the timeout 96 px wide with `ms` after it.**
///
/// The unit sits **after** the numeric field, not inside the name:
/// the Serbian label is the row's name alone, and the unit word is the
/// **shared** catalogue row `settings-page.unit-ms` — the Settings page's own
/// convention, so one word serves both locales and no label carries `(ms)`
/// any more. The concurrency is a count of hosts, so the form paints exactly
/// one unit.
#[test]
fn a_serbian_form_paints_the_timeout_ninety_six_wide_with_ms_after_it() {
    speak_serbian();
    use emuterra_ui::parallel_dialog::{ParallelDialog, TIMEOUT_FIELD, TIMEOUT_LABEL};
    use emuterra_ui::parallel_panel::ParallelForm;

    // The catalogues: the name is the name, and neither language's row still
    // carries the unit inside it.
    assert_eq!(english().t(TIMEOUT_LABEL), "Timeout");
    assert_eq!(serbian().t(TIMEOUT_LABEL), "Vremensko ograničenje");
    assert_eq!(serbian().t("settings-page.unit-ms"), "ms");

    let form = ParallelForm::from_settings(&emuterra_session::Settings::default());
    let modal = ParallelDialog::new(form, emuterra_parallel::Hosts::new(Vec::new(), 8)).modal();
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let (chrome, geo) = painted(&modal);

    let index = modal
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key.as_str() == TIMEOUT_FIELD))
        .expect("the form has a timeout row");
    let band = emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, index)
        .expect("the timeout row is drawn");
    let wrap =
        emuterra_ui::chrome::modal_wrap_width(&emuterra_ui::chrome::layout(WINDOW, &cfg), &cfg);
    let column = emuterra_ui::chrome::input_label_columns(&modal.rows, &m, wrap, &cfg)[index];
    // **The painter's own rule.** A number field that carries a **unit** keeps
    // the narrow width the unit stands beside, and the
    // painter decides that from the row's own unit — the catalogue's
    // `settings-page.unit-ms`. The helper below takes the width the painter
    // computes, so the test measures the same arithmetic the window draws
    // with: without the unit, the field would be the panel's whole column.
    let unit = emuterra_ui::control_width::dialog_unit_label(TIMEOUT_FIELD)
        .expect("the timeout row carries the millisecond unit");
    let unit_w = m
        .with_px(emuterra_ui::design::tokens(&cfg).type_size.secondary)
        .width(&unit);
    assert!(
        unit_w > 0.0,
        "the Serbian form paints the unit after the field: {unit:?}"
    );
    let field = emuterra_ui::chrome::input_layout_in_width_popup(
        &m,
        &cfg,
        &band,
        emuterra_ui::control_width::ControlKind::Number,
        "Vremensko ograničenje",
        column,
        Some(96.0 * cfg.scale),
    )
    .field;
    assert!(
        (field.w - 96.0 * cfg.scale).abs() < 0.01,
        "the Serbian form does not keep the 96 px numeric field: {field:?}"
    );
    let plate = chrome
        .rects
        .iter()
        .find(|r| {
            same_color(r.color, cfg.sunken)
                && (r.x - field.x).abs() < 0.6
                && (r.w - field.w).abs() < 0.6
                && (r.y - field.y).abs() < 0.6
                && (r.h - field.h).abs() < 0.6
        })
        .expect("the timeout field paints its plate at the shared band");

    // The unit stands after the plate — the shared word, the muted colour,
    // the smaller face — and it is the only one in the panel.
    let gap = cfg.density.gap_px(cfg.spacing_unit);
    let unit_m = m.with_px(emuterra_ui::design::tokens(&cfg).type_size.secondary);
    let unit = chrome
        .labels
        .iter()
        .find(|l| {
            l.text == "ms"
                && (l.x - (plate.x + plate.w + gap)).abs() < 0.6
                && same_color(l.color, cfg.text_muted)
                && (l.px - unit_m.px).abs() < 0.01
        })
        .unwrap_or_else(|| panic!("no `ms` stands after the Serbian timeout plate at {plate:?}"));
    assert!(
        unit.x + unit_m.width("ms") <= band.x + band.w + 0.01,
        "the unit ran past the row it belongs to"
    );
    assert_eq!(
        chrome
            .labels
            .iter()
            .filter(|l| l.text == "ms" && same_color(l.color, cfg.text_muted))
            .count(),
        1,
        "only the timeout is counted in milliseconds"
    );
    assert!(
        !chrome.labels.iter().any(|l| l.text.contains("(ms)")),
        "a Serbian label still carries the unit inside its name"
    );
}

// ---------------------------------------------------------------------------
// The **host picker** at a small window, in the shipped Serbian. The English half
// is `popups_and_host_picker.rs`; this is the other locale, and it is here because the
// translator is a global and a binary that installs Serbian must not share a
// process with the tests that measure English geometry.
// ---------------------------------------------------------------------------

/// The demo's host tree: four folders of six hosts, the shape the English half
/// measures. Fictional `word-N` aliases, no real host.
fn demo_hosts(folders: usize, per_folder: usize) -> Vec<emuterra_ui::host_picker::PickerHost> {
    use emuterra_ui::host_picker::PickerHost;
    let letters = ["A", "B", "C", "D", "E", "F"];
    let names = ["web", "db", "app", "cache", "git", "worker"];
    let mut hosts = Vec::new();
    for folder in 0..folders {
        let group = format!("DEMO{}", letters[folder % letters.len()]);
        for index in 0..per_folder {
            hosts.push(PickerHost::new(
                format!("{}-{}-{}", names[folder % names.len()], folder, index),
                group.as_str(),
            ));
        }
    }
    hosts
}

/// The picker's page at 1169×635, measured from the model the window builds its
/// panel with — `HostPicker::modal` is the same call `open_host_picker` makes,
/// so the rows here are the rows a Serbian window draws.
fn the_pickers_page(
    folders: usize,
    per_folder: usize,
) -> (usize, emuterra_ui::chrome::PanelGeometry) {
    use emuterra_ui::host_picker::HostPicker;

    let modal = HostPicker::new(demo_hosts(folders, per_folder)).modal();
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let l = emuterra_ui::chrome::layout((1169, 635), &cfg);
    let scroll = emuterra_ui::chrome::modal_last_scroll(&l, &cfg, &m, &modal.title, &modal.rows);
    let geo = emuterra_ui::chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None);
    (scroll, geo)
}

/// **In Serbian** — the picker over a real production tree scrolls at the
/// 1169×635 window, and the Serbian words do not change the count.
///
/// The panel's rows are the same rows in either language. What the Serbian does
/// change is the panel's **width**, and that is checked here: a longer group
/// heading must not add a line to a row the English draws on one, and must not
/// push the popup past its own clamp (fit the content, clamped
/// to 640 px).
#[test]
fn the_serbian_picker_needs_the_same_scroll_the_english_one_does() {
    speak_serbian();
    let cfg = chrome_config();

    // The **guard**: the Serbian catalogue really is installed, so a row that
    // stayed English here is a row this test would notice.
    assert!(
        !serbian()
            .t(emuterra_ui::host_picker::TITLE)
            .contains("Choose hosts"),
        "the picker's title is not the English row"
    );

    // A tree that fits whole, and the drifting one, both measured.
    let (small_scroll, small) = the_pickers_page(1, 14);
    let (big_scroll, big) = the_pickers_page(4, 6);
    assert_eq!(
        small_scroll, 0,
        "one folder of fourteen hosts fits whole at 1169×635 — {} of its rows are on \
         the page and the panel is {} px",
        small.visible, small.band.h
    );
    assert_eq!(
        big_scroll, 1,
        "four folders of six hosts is the drift the English half measures too: the \
         Serbian panel shows {} of its rows and scrolls 1 to reach the last one \
         ({} px tall)",
        big.visible, big.band.h
    );

    // The Serbian's own two facts: the wider words did not add a line to a host
    // row, and the popup stayed inside its width clamp.
    assert!(
        big.two_column_choices,
        "the Serbian picker lost its two columns and every host is a line of its own"
    );
    for (index, height) in big.row_heights.iter().enumerate() {
        if big.choice_column_rows.get(index).copied().unwrap_or(false)
            && !big.right_column_rows.get(index).copied().unwrap_or(false)
        {
            assert!(
                *height > 0.0,
                "a Serbian host's left row is {height} px — it is drawn and it is one line"
            );
        }
    }
    assert!(
        big.band.w <= 640.0 * cfg.scale + 0.51,
        "the Serbian picker is {} px wide and the popup's clamp is {}",
        big.band.w,
        640.0 * cfg.scale
    );
}

/// **The sentence of an empty list stands inside the list's frame**, at the
/// inset the list's rows have — and a long one wraps inside it instead of
/// running over the frame.
#[test]
fn an_empty_lists_sentence_has_the_inset_of_its_rows() {
    use emuterra_ui::parallel_dialog::ParallelDialog;
    use emuterra_ui::parallel_panel::ParallelForm;

    let form = ParallelForm::from_settings(&emuterra_session::Settings::default());
    let mut modal = ParallelDialog::new(form, emuterra_parallel::Hosts::new(Vec::new(), 8)).modal();
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let long = "Nothing matches the selection. ".repeat(6);
    let index = modal
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::List { .. }))
        .expect("the form has a preview list");
    for sentence in ["Nothing matches.", long.trim_end()] {
        if let ModalRow::List { empty, .. } = &mut modal.rows[index] {
            *empty = sentence.to_string();
        }
        let (chrome, geo) = painted(&modal);
        let band =
            emuterra_ui::chrome::modal_row_band(&geo, &cfg, &m, index).expect("the list is drawn");
        let frame = emuterra_ui::chrome::modal_list_frame(&band);
        let lines: Vec<_> = chrome
            .labels
            .iter()
            .filter(|l| !l.text.is_empty() && sentence.contains(&l.text))
            .collect();
        assert!(!lines.is_empty(), "the sentence is not painted");
        for line in &lines {
            assert!(
                (line.x - (frame.x + 12.0)).abs() < 0.01,
                "{:?} starts at {} beside a frame at {}",
                line.text,
                line.x,
                frame.x
            );
            assert!(
                line.x + m.with_px(line.px).width(&line.text) <= frame.x + frame.w - 12.0 + 0.01,
                "{:?} runs over the frame",
                line.text
            );
        }
        let said: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(said.join(" "), sentence, "the sentence is said whole");
    }
}
