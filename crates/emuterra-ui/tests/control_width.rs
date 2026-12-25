//! The **proportionate control column** of a panel.
//!
//! ## What this file asks
//!
//! 1. a number's field is narrower than a text field's, and both come from the schema's
//!    own `Spec` and not from the value that happens to be in them;
//! 2. no field ever runs past the row it belongs to;
//! 3. a setting's **name** is primary text and its **description** is muted;
//! 4. **a field is clicked where it is drawn**: the painted
//!    plate and the hit map's target are the same rectangle, and every corner of the
//!    drawn field answers as that row;
//! 5. a `Select`'s width follows its **longest option** plus its arrows, so stepping the
//!    value neither moves the group nor cuts the widest option.
//!
//! ## Why the click is asked through the **real** hit map
//!
//! Because "where is the field" is a question two pieces of code answer: the painter and
//! the hit map. A test that compared `field_band` with itself would pass while the two
//! drifted apart, so the click test builds `chrome::hit_map` and `chrome::paint` from one
//! state and asserts the plate and the target agree.

use emuterra_session::defaults::{spec_for, Kind};
use emuterra_session::Settings;
use emuterra_termgpu::pipeline::Chrome;
use emuterra_ui::chrome::{
    self, Band, ChromeConfig, ChromeState, Hit, Measurer, ModalPanel, Scrollbar, SideTab,
    StatusStrip,
};
use emuterra_ui::control_width::{
    control_kind_of, field_band, field_width, kind_for_key, ControlKind,
};
use emuterra_ui::modal::{ModalRow, SelectOption};

/// The schema's defaults: the shape this project ships.
fn chrome_config() -> ChromeConfig {
    ChromeConfig::from_settings(&Settings::default())
}

/// The face the chrome's labels are measured with — Inter, the face the window draws.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/Inter-Regular.ttf"
    ))
    .expect("the bundled Inter");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// A state with **nothing open** — the window's own frame and nothing else.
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
        status: StatusStrip::default(),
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

/// A window's worth of chrome, painted from the state and its **real** hit map.
fn painted_state<'a>(
    l: &chrome::Layout,
    cfg: &ChromeConfig,
    state: &ChromeState<'a>,
) -> (Chrome, chrome::HitMap) {
    let map = chrome::hit_map(&a_font(), l, cfg, state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let chrome = chrome::paint(&a_font(), &mut no_icons, l, cfg, state, &map);
    (chrome, map)
}

fn same_color(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).all(|i| (a[i] - b[i]).abs() < 1e-6)
}

/// A band as a caller outside the crate has to build one: the fields are public, the
/// constructor is not.
fn a_band(x: f32, y: f32, w: f32, h: f32) -> Band {
    Band { x, y, w, h }
}

/// The rows of the panel every test below paints: a description, a number, an enum, a
/// text value and a path.
fn the_panel_rows() -> Vec<ModalRow> {
    vec![
        // The schema's own words for `ssh.max_auth_attempts`: the description row.
        ModalRow::Help(
            "How many times the server may ask before the connection is abandoned.".into(),
        ),
        ModalRow::Input {
            key: "ssh.max_auth_attempts".into(),
            label: "Maximum authentication attempts".into(),
            field: emuterra_ui::field::Field::with_text("3"),
        },
        ModalRow::Select {
            key: "ui.density".into(),
            label: "Density".into(),
            options: vec![
                SelectOption::new("compact", "Compact"),
                SelectOption::new("comfortable", "Comfortable with a lot of room around it"),
                SelectOption::new("dense", "Dense"),
            ],
            selected: 0,
        },
        ModalRow::Input {
            key: "ui.font_family".into(),
            label: "Font family".into(),
            field: emuterra_ui::field::Field::with_text("Inter"),
        },
        ModalRow::Input {
            key: "sftp.download_dir".into(),
            label: "Download folder".into(),
            field: emuterra_ui::field::Field::with_text("~/Downloads"),
        },
    ]
}

/// The panel's title, and the window it is centred in.
const TITLE: &str = "Settings — SSH";
const WINDOW: (u32, u32) = (1280, 800);

/// A number's field is **narrower** than a text field's, and the kind comes from the
/// schema's `Spec` rather than from the value the row happens to hold.
///
/// ## Why the kind is asked of the `Spec`
///
/// Because a numeric field showing `auto`, or an empty one showing nothing, is still a
/// number's field. A painter that guessed from the text would draw the same key two
/// widths on two days, and the second day would be the one with the caret in the wrong
/// place.
#[test]
fn a_numeric_field_is_narrower_than_a_text_field() {
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let number = field_width(&m, ControlKind::Number, &cfg);
    let text = field_width(&m, ControlKind::Text, &cfg);
    assert!(
        number < text,
        "a number's field ({number} px) must be narrower than a text field ({text} px)"
    );

    // ~8 characters and ~24 characters, plus the plate's own density padding.
    let pad = 2.0 * cfg.density.pad_px(cfg.spacing_unit);
    assert!(
        (number - (m.width("0") * 8.0 + pad)).abs() < 0.01,
        "a number's field is ~8 characters: {number}"
    );
    assert!(
        (text
            - (m.width("0") * 24.0 + pad)
                .max(emuterra_ui::look::FormTokens::from(&cfg).field_min_w))
        .abs()
            < 0.01,
        "a text field is ~24 characters: {text}"
    );

    // And the schema's own words decide which is which.
    assert_eq!(
        kind_for_key("ssh.max_auth_attempts"),
        ControlKind::Number,
        "an Int is a number"
    );
    assert_eq!(
        kind_for_key("ui.ui_scale"),
        ControlKind::Number,
        "a Float is a number"
    );
    assert_eq!(
        kind_for_key("ui.font_family"),
        ControlKind::Text,
        "a font family is text, not a path"
    );
    assert_eq!(
        kind_for_key("sftp.download_dir"),
        ControlKind::Path,
        "a key whose own name says `_dir` is a path"
    );
    assert_eq!(
        kind_for_key("transfer.journal_path"),
        ControlKind::Path,
        "a key whose own name says `_path` is a path"
    );
    // The conservative half: a **key sequence** or a **colour** whose name mentions a
    // path is still not a path, because the schema's own `grammar`/`Kind` says what it
    // holds.
    let binding = spec_for("sftp.path_key").expect("the key exists");
    assert!(binding.grammar.is_some(), "the fixture is a key sequence");
    assert_eq!(
        control_kind_of(binding),
        ControlKind::Text,
        "a key sequence is not a path, whatever its name says"
    );
    let colour = spec_for("ui.status_path_bg").expect("the key exists");
    assert_eq!(
        control_kind_of(colour),
        ControlKind::Text,
        "the status strip's path colour is a colour, not a path"
    );
    // An unknown key — every hand-built dialog's key — is text and not a panic.
    assert_eq!(kind_for_key("password"), ControlKind::Text);
    assert_eq!(
        spec_for("ssh.max_auth_attempts").map(|s| s.kind),
        Some(Kind::Int),
        "the fixture is an Int"
    );

    // A path takes the whole column, so on a row with room it is wider than a text
    // field.
    let row = a_band(100.0, 40.0, 600.0, 24.0);
    let path = field_band(&m, &row, ControlKind::Path, &cfg);
    let text_band = field_band(&m, &row, ControlKind::Text, &cfg);
    assert!(
        path.w > text_band.w,
        "a path grows to the column ({} px) past a text field ({} px)",
        path.w,
        text_band.w
    );
}

/// The popup's **label column** and its **field width** follow the form's rules.
///
/// * the column is the widest label of the panel plus the layout's own gap —
///   the shape of a `minmax(96px, 150px)` column (clamped to 168..240), which is the
///   widest label too — and the field stands at its edge;
/// * **every** field of a popup is the panel's **one** field width — the whole
///   column — so the controls of a form stand on one straight edge. The *Port*
///   field used to be a **number's** field (96 px) beside three text fields of
///   twenty-four, and the select beside them was as wide as its longest
///   option: three controls of three widths in one column.
#[test]
fn popup_label_column_and_field_width_follow_the_form_rules() {
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let rows = vec![ModalRow::Input {
        key: "ssh.port".into(),
        label: "Port".into(),
        field: emuterra_ui::field::Field::with_text("22"),
    }];
    let label_column = chrome::input_label_columns(&rows, &m, 400.0, &cfg)[0];
    let design = emuterra_ui::design::tokens(&cfg).metrics;
    let expected_label =
        (m.width("Port") + design.label_gap).clamp(design.label_col, design.label_col_max);
    assert!((label_column - expected_label).abs() < 0.01);
    let band = chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 400.0,
        h: 32.0,
    };
    let layout = chrome::input_layout_in_width_popup(
        &m,
        &cfg,
        &band,
        ControlKind::Number,
        "Port",
        label_column,
        None,
    );
    assert!(
        (layout.field.w - (band.w - label_column)).abs() < 0.01,
        "the number field is not the panel's one field width: {:?}",
        layout.field
    );
    assert!(
        (layout.field.x - label_column).abs() < 0.01,
        "the field does not stand at the label column: {:?}",
        layout.field
    );
}

/// The dialog unit table names **only** numbers that are counted in something,
/// and it re-reads the Settings page's own catalogue rows.
///
/// The unit text goes **after** a popup's 96 px numeric field; the
/// words are not a new invention of the dialogs but the `settings-page.unit-*`
/// rows the Settings page already reads from the schema's key-suffix convention.
/// The dialog keys carry no schema suffix, so the table says the unit key by
/// key — and a concurrency (a count of hosts) and an octal chmod mode (not
/// measured in anything) get **no** unit, exactly as the Settings page gives
/// none to a count or a ratio.
#[test]
fn the_dialog_unit_table_names_the_timeout_and_no_count() {
    use emuterra_ui::control_width::{dialog_unit_label, unit_for_dialog_key};

    assert_eq!(
        unit_for_dialog_key("parallel-timeout"),
        Some("settings-page.unit-ms"),
        "the timeout is parsed as milliseconds — the word now stands beside the field"
    );
    assert_eq!(
        unit_for_dialog_key("parallel-concurrency"),
        None,
        "a concurrency counts hosts; no fake unit"
    );
    assert_eq!(
        unit_for_dialog_key("mode"),
        None,
        "an octal chmod mode is not measured in anything; no fake unit"
    );
    assert_eq!(unit_for_dialog_key("port"), None, "a port is not a length");

    // The word a popup paints is the shipped English catalogue's for that row.
    assert_eq!(dialog_unit_label("parallel-timeout").as_deref(), Some("ms"));
    assert_eq!(dialog_unit_label("mode"), None);
}

/// The step editor's **delay** is a wait in milliseconds too, and the two tables
/// give it the same two answers the parallel timeout has: the value's **kind**
/// sizes its field, and the shared catalogue row names the unit painted **after**
/// it. The key and the value behind it do not move —
/// `step-ms` stays `step-ms` and the editor still parses the field as whole
/// milliseconds.
#[test]
fn the_dialog_kind_and_unit_tables_name_the_step_delay_as_a_millisecond_count() {
    use emuterra_ui::control_width::{dialog_unit_label, kind_for_dialog_key, unit_for_dialog_key};
    use emuterra_ui::macro_steps::{MS_KEY, TEXT_KEY};

    assert_eq!(
        kind_for_dialog_key(MS_KEY),
        Some(ControlKind::Number),
        "a delay is typed as digits and read as a number"
    );
    assert_eq!(
        unit_for_dialog_key(MS_KEY),
        Some("settings-page.unit-ms"),
        "the step's wait is counted in milliseconds — the word stands beside the field"
    );
    assert_eq!(dialog_unit_label(MS_KEY).as_deref(), Some("ms"));

    // The **sensitivity guard**: the two tables answer for the delay and not for
    // the step's text field beside it, which is a text value counted in nothing.
    // Without this the two assertions would hold for a table that named every key
    // a number with a unit.
    assert_eq!(
        kind_for_dialog_key(TEXT_KEY),
        None,
        "a step's text is not a number"
    );
    assert_eq!(
        unit_for_dialog_key(TEXT_KEY),
        None,
        "and it is counted in nothing"
    );
}

#[test]
fn popup_text_fields_share_one_edge_even_when_a_label_is_longer_than_its_column() {
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let band = a_band(20.0, 30.0, 420.0, 32.0);
    let folder_label = "An unusually long translated folder label";
    let rows = vec![
        ModalRow::Input {
            key: "host".into(),
            label: "Host".into(),
            field: emuterra_ui::field::Field::with_text(""),
        },
        ModalRow::Input {
            key: emuterra_ui::connect_dialog::FOLDER.into(),
            label: folder_label.into(),
            field: emuterra_ui::field::Field::with_text(""),
        },
    ];
    let columns = chrome::input_label_columns(&rows, &m, band.w, &cfg);
    assert_eq!(columns[0], columns[1], "the fields use one label column");
    let short = chrome::input_layout_in_width_popup(
        &m,
        &cfg,
        &band,
        ControlKind::Text,
        "Host",
        columns[0],
        None,
    );
    let long = chrome::input_layout_in_width_popup(
        &m,
        &cfg,
        &band,
        ControlKind::Text,
        folder_label,
        columns[1],
        None,
    );

    assert_eq!(
        long.field.x, short.field.x,
        "the fields share one left edge"
    );
    assert_eq!(long.field.w, short.field.w, "the fields share one width");
}

/// No field ever runs past the row it belongs to, and every field ends on the row's
/// **right edge** — the one straight edge the eye reads down.
#[test]
fn a_field_never_runs_past_the_row() {
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    for w in [0.0f32, 40.0, 120.0, 300.0, 900.0] {
        let row = a_band(37.0, 11.0, w, 24.0);
        for kind in [ControlKind::Number, ControlKind::Text, ControlKind::Path] {
            let field = field_band(&m, &row, kind, &cfg);
            assert!(
                field.w >= 0.0,
                "{kind:?} on a {w} px row has a negative width: {field:?}"
            );
            assert!(
                field.x >= row.x - 0.01,
                "{kind:?} starts left of the row: {} < {}",
                field.x,
                row.x
            );
            assert!(
                field.x + field.w <= row.x + row.w + 0.01,
                "{kind:?} runs past the row: {} > {}",
                field.x + field.w,
                row.x + row.w
            );
            // Nothing is drawn outside the row's vertical band either: the plate is the
            // row's own height.
            assert_eq!(field.y, row.y);
            assert_eq!(field.h, row.h);
            if w >= 1.0 {
                assert!(
                    (field.x + field.w - (row.x + row.w)).abs() < 0.01,
                    "{kind:?}'s field does not end on the column's edge: {} vs {}",
                    field.x + field.w,
                    row.x + row.w
                );
            }
        }
        // A path is the column and never the whole row: the name keeps a text column.
        let path = field_band(&m, &row, ControlKind::Path, &cfg);
        assert!(
            path.x >= row.x + row.w * 0.5 - 0.01,
            "a path leaves the name at least half the row: {} < {}",
            path.x,
            row.x + row.w * 0.5
        );
    }
}

/// A setting's **name** is primary text and its **description** is muted.
///
/// The two are the contrast the dialog is read in: the name is what a person scans for,
/// the description is what they read once they have found it.
#[test]
fn the_label_is_primary_text_and_the_description_is_muted() {
    let cfg = chrome_config();
    let l = chrome::layout(WINDOW, &cfg);
    let rows = the_panel_rows();
    let mut state = an_empty_state();
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: TITLE,
        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("settings"),
        focus: Some(1),
        select_popup: None,
    });
    let (chrome, _map) = painted_state(&l, &cfg, &state);

    let label = |text: &str| {
        chrome
            .labels
            .iter()
            .find(|l| l.text == text)
            .unwrap_or_else(|| panic!("the panel draws {text:?}"))
    };
    assert!(
        same_color(
            label("Maximum authentication attempts").color,
            cfg.text_primary
        ),
        "a setting's name is primary text, not muted: {:?}",
        label("Maximum authentication attempts").color
    );
    assert!(
        same_color(label("Density").color, cfg.text_primary),
        "and an enum's name is a setting's name too: {:?}",
        label("Density").color
    );
    assert!(
        same_color(
            label("How many times the server may ask before the connection is abandoned.").color,
            cfg.text_muted
        ),
        "the description is help text and stays muted"
    );
    // The value is in the **regular** face: the unified design system's own
    // field.
    //
    // The old rule asked for the **strong** face "so the name does not steal
    // the answer's weight" — and the name is already in the primary colour,
    // which is the weight that separates the two. A form whose every value is
    // bold reads as a form of headings.
    let value = label("3");
    assert_eq!(
        value.face,
        emuterra_termgpu::pipeline::FaceId::UI,
        "the value is the regular face"
    );
    assert!(
        same_color(value.color, cfg.text_primary),
        "and the primary colour"
    );
}

/// **A field is clicked where it is drawn**.
///
/// The painter and the hit map both ask [`field_band`] for the rectangle, so the plate
/// on the screen and the target a click finds are one band. The test builds the **real**
/// hit map and the **real** chrome from one state: the plate is found in the picture, the
/// target in the map, and every corner of the plate is clicked through `HitMap::hit_test`.
#[test]
fn a_field_is_clicked_where_it_is_drawn() {
    let cfg = chrome_config();
    let l = chrome::layout(WINDOW, &cfg);
    let rows = the_panel_rows();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let geo = chrome::modal_geometry(&l, &cfg, &m, TITLE, &rows, 0, None);
    let mut state = an_empty_state();
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: TITLE,

        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("settings"),
        focus: None,
        select_popup: None,
    });
    let (chrome, map) = painted_state(&l, &cfg, &state);

    let mut fields = 0usize;
    for (i, row) in rows.iter().enumerate() {
        let ModalRow::Input { key, label, .. } = row else {
            continue;
        };
        let band = chrome::modal_row_band(&geo, &cfg, &m, i).expect("the row is drawn");
        let kind = kind_for_key(key);
        let wrap = chrome::modal_wrap_width(&l, &cfg);
        let column = chrome::input_label_columns(&rows, &m, wrap, &cfg)[i];
        let field =
            chrome::input_layout_in_width_popup(&m, &cfg, &band, kind, label, column, None).field;
        assert!(!field.is_empty(), "a row with room has a field: {field:?}");

        // 1. The painter drew the plate **on this band**. The plate is the
        //    field's **sunken** fill: a field is a hole a person types
        //    into, and it carries one 1 px border.
        let plate = chrome
            .rects
            .iter()
            .find(|r| {
                same_color(r.color, cfg.sunken)
                    && (r.x - field.x).abs() < 0.6
                    && (r.w - field.w).abs() < 0.6
                    && (r.y - band.y).abs() < 0.6
                    && (r.h - band.h).abs() < 0.6
            })
            .unwrap_or_else(|| {
                panic!(
                    "row {i} ({kind:?}) draws no plate at the field's band {field:?}; the \
                     field plates are {:?}",
                    chrome
                        .rects
                        .iter()
                        .filter(|r| same_color(r.color, cfg.sunken))
                        .map(|r| (r.x, r.y, r.w, r.h))
                        .collect::<Vec<_>>()
                )
            });
        assert!(plate.border > 0.0, "the field is a plate, not a bare fill");

        // 2. The hit map's target is the row the field belongs to, and the field is
        // **inside** it: a field is a part of its row's band, never a target of its own.
        let target = map
            .modal_buttons
            .iter()
            .find(|s| s.hit == Hit::ModalRow(i))
            .unwrap_or_else(|| panic!("row {i} is not a click target"));
        for (x, y) in [
            (field.x + 0.5, field.y + 0.5),
            (field.x + field.w - 0.5, field.y + 0.5),
            (field.x + 0.5, field.y + field.h - 0.5),
            (field.x + field.w - 0.5, field.y + field.h - 0.5),
            (field.x + field.w * 0.5, field.y + field.h * 0.5),
        ] {
            assert!(
                target.band.contains((x, y)),
                "the drawn field {field:?} is not inside its clickable row {:?}",
                target.band
            );
            assert_eq!(
                map.hit_test(x, y),
                Hit::ModalRow(i),
                "a click at ({x}, {y}) inside the field of row {i} is not that row"
            );
        }
        // 3. And the label's side of the row still focuses it — the field is one part of
        // the row, not the only clickable part.
        if field.x - band.x > 2.0 {
            assert_eq!(
                map.hit_test(field.x - 1.0, field.y + field.h * 0.5),
                Hit::ModalRow(i),
                "a click on the name still focuses the row"
            );
        }
        fields += 1;
    }
    assert!(
        fields >= 3,
        "the fixture draws three fields, found {fields}"
    );

    // 4. The **select**: its group is the field band the painter drew and the hit map
    //    targeted, and the **one** target is the group itself — a click on it opens
    //    the shared list.
    let mut selects = 0usize;
    for (i, row) in rows.iter().enumerate() {
        let ModalRow::Select { options, .. } = row else {
            continue;
        };
        let band = chrome::modal_row_band(&geo, &cfg, &m, i).expect("the row is drawn");
        // The panel is measured with its own (body-size) measurer.
        let pm = chrome::modal_measurer(&m, &cfg);
        let widest = options
            .iter()
            .map(|o| pm.width(o.display()))
            .fold(0.0f32, f32::max);
        // The **same** layout the painter and the hit map use: the select
        // stands at the panel's label column and is as wide as the field
        // beside it.
        let column =
            chrome::input_label_columns(&rows, &m, chrome::modal_wrap_width(&l, &cfg), &cfg)[i];
        let layout = chrome::select_layout_in(&pm, &cfg, &band, widest, column);
        assert!(!layout.field.is_empty(), "the select has a field band");
        let tokens = emuterra_ui::look::FormTokens::from(&cfg);
        let chevron = chrome
            .rects
            .iter()
            .filter(|r| {
                r.x >= layout.arrow.x - 0.6
                    && r.x + r.w <= layout.arrow.x + layout.arrow.w + 0.6
                    && r.y >= layout.field.y - 0.6
                    && r.y + r.h <= layout.field.y + layout.field.h + 0.6
                    && r.w <= tokens.chevron_w + 0.6
                    && r.h <= 2.0
            })
            .count();
        assert!(
            chevron >= 2,
            "the drop-down chevron is not drawn in the group's right gutter: {chevron} \
         strokes there, and there should be two"
        );
        let spot = map
            .modal_buttons
            .iter()
            .find(|s| s.hit == Hit::ModalSelect { row: i })
            .unwrap_or_else(|| panic!("row {i} has no target"));
        assert!(
            layout.field.contains((spot.band.x, spot.band.y))
                && spot.band.x + spot.band.w <= layout.field.x + layout.field.w + 0.01,
            "the select's target is outside the drawn group {:?}: {:?}",
            layout.field,
            spot.band
        );
        let x = spot.band.x + spot.band.w * 0.5;
        let y = spot.band.y + spot.band.h * 0.5;
        assert_eq!(
            map.hit_test(x, y),
            Hit::ModalSelect { row: i },
            "a click inside the drawn group is answered by the select it is on"
        );
        selects += 1;
    }
    assert_eq!(selects, 1, "the fixture draws one select");
}

/// A `Select`'s width follows its **longest option** plus its arrows, so stepping the
/// value neither moves the group nor cuts the widest option.
///
/// A group sized by the *chosen* option would be as wide as the longest value today and
/// as wide as the shortest one tomorrow; the arrows under the pointer would move, and a
/// control that moves is a control that is sometimes missed.
#[test]
fn a_select_is_as_wide_as_its_longest_option_plus_its_arrows() {
    let cfg = chrome_config();
    let l = chrome::layout(WINDOW, &cfg);
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let rows = the_panel_rows();
    let geo = chrome::modal_geometry(&l, &cfg, &m, TITLE, &rows, 0, None);
    let select_row = rows
        .iter()
        .position(|r| matches!(r, ModalRow::Select { .. }))
        .expect("the fixture has a select");
    let band = chrome::modal_row_band(&geo, &cfg, &m, select_row).expect("the row is drawn");
    let ModalRow::Select { options, .. } = &rows[select_row] else {
        unreachable!("the row is a select")
    };
    let widest_text = "Comfortable with a lot of room around it";
    let widest = m.width(widest_text);

    let mut seen: Option<Band> = None;
    for option in options.iter() {
        let layout = chrome::select_layout(&m, &cfg, &band, widest);
        // The group is the same rectangle whatever is chosen...
        if let Some(first) = seen {
            assert_eq!(
                layout.field,
                first,
                "the group moved when the selection became {:?}",
                option.display()
            );
        }
        seen = Some(layout.field);
        // ... it ends on the column's straight edge ...
        assert!(
            (layout.field.x + layout.field.w - (band.x + band.w)).abs() < 0.01,
            "the select does not end on the row's edge: {} vs {}",
            layout.field.x + layout.field.w,
            band.x + band.w
        );
        // ... and it is the longest option plus the **one** gutter the
        // drop-down's arrow lives in and the gaps beside it. The gutter is
        // the width of the chevron's own target, and the layout is the
        // window's answer — the test reads it rather than writing the
        // number out.
        let gutter = layout.arrow_w;
        let slack = layout.field.w - widest - gutter;
        assert!(
            slack >= -0.01 && slack <= cfg.density.pad_px(cfg.spacing_unit) * 2.0 + 0.01,
            "the group is {} px for a {widest} px option and a {gutter} px gutter",
            layout.field.w
        );
        assert!(
            layout.value_w >= widest - 0.01,
            "the value's room ({}) is narrower than the longest option ({widest}); \
             selecting {:?} would cut it",
            layout.value_w,
            option.display()
        );
        // The room the value gets is inside the group: the **arrow's** gutter
        // cannot overlap it.
        assert!(
            layout.value_x >= layout.field.x - 0.01
                && layout.value_x + layout.value_w
                    <= layout.field.x + layout.field.w - gutter + 0.01,
            "the value's room {:?} runs under the arrow's gutter of the group {:?}",
            (layout.value_x, layout.value_w),
            layout.field
        );
    }

    // The painted widest option is whole, not ellipsized, and the drawn arrows sit on the
    // group's edges (the same geometry the test above clicks).
    let mut state = an_empty_state();
    let mut rows = rows;
    if let ModalRow::Select { selected, .. } = &mut rows[select_row] {
        *selected = 1;
    }
    state.modal = Some(ModalPanel {
        help_visible: true,
        close_focused: false,
        origin: None,
        title: TITLE,

        rows: &rows,
        scroll: 0,
        icon: emuterra_ui::icons::IconId("settings"),
        focus: None,
        select_popup: None,
    });
    let (chrome, _map) = painted_state(&l, &cfg, &state);
    assert!(
        chrome.labels.iter().any(|l| l.text == widest_text),
        "the longest option is drawn whole: {:?}",
        chrome
            .labels
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
    );
}

/// A select in a form follows the form's **label column**, in line with the
/// fields of the same group, and not the row's right edge — and it is as wide
/// as the fields beside it.
#[test]
fn a_select_follows_the_label_column_like_a_field() {
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let band = Band {
        x: 100.0,
        y: 0.0,
        w: 1000.0,
        h: 32.0,
    };
    let widest = m.width("always");
    let right = chrome::select_layout(&m, &cfg, &band, widest);
    let column = 140.0;
    let in_column = chrome::select_layout_in(&m, &cfg, &band, widest, column);
    assert!(
        (in_column.field.x - (band.x + column)).abs() < 0.01,
        "the select does not start at the label column: {:?}",
        in_column.field
    );
    assert!(
        in_column.field.x < right.field.x,
        "the select is as far right as the right-aligned one"
    );
    assert!(
        in_column.field.w > right.field.w,
        "the select keeps its own width instead of the panel's one field width: {:?}",
        in_column.field
    );
    assert!(
        (in_column.field.w - (band.w - column)).abs() < 0.01,
        "the select is not as wide as the field beside it: {:?}",
        in_column.field
    );
}
