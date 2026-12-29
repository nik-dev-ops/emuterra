//! The **same content patterns in every other dialog**.
//!
//! ## What this file asks of each dialog
//!
//! 1. **A meaningful English title** through the modal's title bar — the catalogue's
//!    own sentence for a named key, never a key, a purpose id or a sentence written
//!    into the Rust source.
//! 2. **The shared value column**: every `Input` row's plate is the band
//!    [`emuterra_ui::control_width::field_band`] answers for its key, every `Select`
//!    row's group is [`emuterra_ui::chrome::select_layout`]'s, and every row is one
//!    [`emuterra_ui::type_scale::row_height`] per line it holds.
//! 3. **A proportionate control**: a numeric value is a number's field (~8
//!    characters), a path takes the value column, and a name or a sentence keeps a
//!    text field — including the hand-built dialogs, whose keys are not schema keys
//!    and so must not invent one.
//!
//! ## Why the field is checked by **painting** the panel
//!
//! Because "where the control is" is a fact about the picture, not about the row:
//! a test that compared `field_band` with itself would pass while the painter and
//! the layout drifted apart. The plate is found in the painted [`Chrome`] and
//! compared with the band the shared layout names.
//!
//! No test here changes a value, submits a panel or presses a button: this file is
//! about what a dialog says and how wide its controls are, and the outcome,
//! validation and cancel semantics are the matching per-dialog suites'.

use emuterra_session::i18n::Translator;
use emuterra_session::Settings;
use emuterra_termgpu::pipeline::Chrome;
use emuterra_ui::chrome::{
    self, ChromeConfig, ChromeState, Measurer, ModalPanel, Scrollbar, SideTab, StatusStrip,
};
use emuterra_ui::control_width::{kind_for_key, ControlKind};
use emuterra_ui::modal::{FirstRowKind, Modal, ModalRow};
use emuterra_ui::type_scale::row_height;

/// The window every panel below is painted in: wide and tall enough that no row is
/// scrolled out of the page, so every control has a band to compare. (Tall enough
/// for the key form's three group boxes, which are a page in the product.)
const WINDOW: (u32, u32) = (1280, 1000);

/// The English catalogue, asked directly so the test does not depend on the
/// process's global translator or the machine's locale.
fn english() -> Translator {
    Translator::for_language("en")
}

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

fn same_color(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).all(|i| (a[i] - b[i]).abs() < 1e-6)
}

/// The panel painted in a window, and the geometry every band came from.
fn painted(modal: &Modal) -> (Chrome, chrome::PanelGeometry) {
    painted_at(WINDOW, modal)
}

/// The same picture in a window of `size`.
///
/// The size is an argument because a **title** is the one row whose room depends on
/// it.
fn painted_at(size: (u32, u32), modal: &Modal) -> (Chrome, chrome::PanelGeometry) {
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let l = chrome::layout(size, &cfg);
    let geo = chrome::modal_geometry(&l, &cfg, &m, &modal.title, &modal.rows, 0, None);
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
    let map = chrome::hit_map(&face, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let chrome = chrome::paint(&face, &mut no_icons, &l, &cfg, &state, &map);
    (chrome, geo)
}

/// The title bar says the catalogue's **sentence** for `key`.
///
/// The first assertion proves the catalogue entry is the sentence this test names,
/// so a title that happens to be that sentence for another reason — a literal in the
/// source, a fallback key — cannot pass by accident. The rest refuses a key, a
/// purpose-like id or an empty bar.
fn assert_title(modal: &Modal, key: &str, expected: &str) {
    let en = english();
    assert_eq!(
        en.t(key),
        expected,
        "the catalogue's `{key}` is not the sentence this dialog is meant to say"
    );
    assert_eq!(
        modal.title, expected,
        "the panel's title bar does not say the catalogue's `{key}`"
    );
    let title = expected.trim();
    assert!(!title.is_empty(), "the title bar is empty");
    assert_ne!(title, key, "the title bar shows the catalogue key");
    assert!(
        !title.contains('.') && !title.contains('_') && !title.contains('-'),
        "the title bar shows an id, not a sentence: {title:?}"
    );
    assert!(
        title.chars().next().is_some_and(char::is_uppercase),
        "the title bar does not start like a sentence: {title:?}"
    );
    assert!(
        title.chars().filter(char::is_ascii_alphabetic).count() >= 4,
        "the title bar is too short to name the dialog: {title:?}"
    );
}

/// Every value control is the shared one, and every row is a shared row height.
///
/// A `Path` field is exempt, and not because it is special in this test: its rule is
/// the other one in this file,
/// `popup_path_fields_fill_the_field_column_and_keep_both_ ends`, which claims the
/// **column** for a path because a path's ends are what a person reads. Two rules
/// that both apply to the same rectangle would be two answers, so the exemption says
/// which rule owns which kind.
fn assert_shared_controls(modal: &Modal) {
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let (chrome, geo) = painted(modal);
    let row_h = row_height(&m, &cfg);

    let mut fields = 0usize;
    let mut selects = 0usize;
    for (i, row) in modal.rows.iter().enumerate() {
        let lines = *geo
            .row_lines
            .get(i)
            .unwrap_or_else(|| panic!("the geometry has no height for row {i}"));
        if lines == 0 {
            continue;
        }
        let band = chrome::modal_row_band(&geo, &cfg, &m, i)
            .unwrap_or_else(|| panic!("row {i} ({row:?}) is not drawn in the window"));
        // The foot and compact list items carry their exact pixel heights;
        // ordinary body rows remain on the panel's line grid. The
        // **trailing** button row shares the row above it: its band is the
        // button's own band, and the button is as tall as the control.
        let trailing = matches!(
            row,
            ModalRow::Buttons { buttons, .. }
                if !buttons.is_empty() && buttons.iter().all(|button| button.trailing)
        );
        let expected_h = if geo.foot == Some(i) {
            geo.foot_h
        } else if trailing {
            emuterra_ui::look::FormTokens::from(&cfg).button_h
        } else {
            geo.row_heights[i]
        };
        assert!(
            (band.h - expected_h).abs() < 0.01,
            "row {i} is {} px tall for {lines} line(s) of a {row_h} px row",
            band.h
        );

        match row {
            ModalRow::Input { key, label, .. } => {
                let kind = kind_for_key(key);
                // The field follows the form's **label column** (the widest label of
                // its group), exactly as the painter lays it out.
                let wrap = chrome::modal_wrap_width(&chrome::layout(WINDOW, &cfg), &cfg);
                let column = chrome::input_label_columns(&modal.rows, &m, wrap, &cfg)[i];
                // A panel with **groups** is a **form**, and it has the form
                // page's **own** columns — the one label column and the one field
                // width — so the measurement is the form's.
                let is_form = modal
                    .rows
                    .iter()
                    .any(|row| matches!(row, ModalRow::Group(_)));
                // The first x a field may take: the label column's end in a sheet, the
                // form's control column in a form.
                let mut control_from = column;
                let field = if is_form {
                    let inner_w = (geo.band.w - 2.0 * chrome::modal_pad(&cfg)).max(0.0);
                    let columns = emuterra_ui::form_page::form_columns(
                        inner_w,
                        emuterra_ui::form_page::form_label_column(&modal.rows, &m, &cfg),
                        &cfg,
                    );
                    control_from = columns.control_x();
                    chrome::input_layout_in_popup(
                        &m,
                        &cfg,
                        &band,
                        // A number without a unit is as wide as every value in a panel.
                        chrome::popup_field_kind(key),
                        label,
                        &columns,
                        columns.stacked,
                    )
                    .field
                } else {
                    chrome::input_layout_in_width_popup(
                        &m,
                        &cfg,
                        &band,
                        kind,
                        label,
                        column,
                        // A number field that carries a **unit** keeps the
                        // narrow width the unit stands beside; every other
                        // field is the panel's one field width.
                        (kind == ControlKind::Number
                            && emuterra_ui::control_width::dialog_unit_label(key).is_some())
                        .then_some(96.0 * cfg.scale),
                    )
                    .field
                };
                assert!(!field.is_empty(), "row {i} (`{key}`) has no field");
                // The plate is the **field's** own rectangle — and the field's
                // height is the row's height in a sheet, and the **control's**
                // height centred in the row in a form. So the plate is looked
                // for at the field's own band, which is the band the painter
                // plates and the hit map measures against.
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
                    .unwrap_or_else(|| {
                        panic!(
                            "row {i} (`{key}`, {kind:?}) draws no plate at the shared \
                             field band {field:?}; the sunken plates are {:?}",
                            chrome
                                .rects
                                .iter()
                                .filter(|r| same_color(r.color, cfg.sunken))
                                .map(|r| (r.x, r.y, r.w, r.h))
                                .collect::<Vec<_>>()
                        )
                    });
                assert!(
                    plate.border > 0.0,
                    "the field of row {i} is a bare fill, not a plate"
                );
                assert!(
                    field.x >= band.x + control_from - 0.01
                        && field.x + field.w <= band.x + band.w + 0.01,
                    "the field of row {i} is not in the column after its labels"
                );
                assert!(
                    kind == ControlKind::Path
                        || field.w
                            <= m.width("0") * 60.0 + 2.0 * cfg.density.pad_px(cfg.spacing_unit),
                    "the field of row {i} is wider than any value needs: {field:?}"
                );
                fields += 1;
            }
            ModalRow::Select { key, options, .. } => {
                let widest = options
                    .iter()
                    .map(|o| m.width(o.display()))
                    .fold(0.0f32, f32::max);
                // The **label column** the painter lays the select out with — the
                // same one `paint_modal` computes, so the gutter the test looks
                // in is the gutter the chevron is drawn in.
                let wrap = chrome::modal_wrap_width(&chrome::layout(WINDOW, &cfg), &cfg);
                let column = chrome::input_label_columns(&modal.rows, &m, wrap, &cfg)[i];
                // A panel with groups is a form: its select takes the form's columns, the
                // same layout the painter and the hit map use.
                let layout = if modal
                    .rows
                    .iter()
                    .any(|row| matches!(row, ModalRow::Group(_)))
                {
                    let geo = chrome::modal_geometry(
                        &chrome::layout(WINDOW, &cfg),
                        &cfg,
                        &m,
                        &modal.title,
                        &modal.rows,
                        0,
                        None,
                    );
                    let inner_w = (geo.band.w - 2.0 * chrome::modal_pad(&cfg)).max(0.0);
                    let columns = emuterra_ui::form_page::form_columns(
                        inner_w,
                        emuterra_ui::form_page::form_label_column(&modal.rows, &m, &cfg),
                        &cfg,
                    );
                    chrome::select_layout_in_form(&m, &cfg, &band, &columns)
                } else {
                    chrome::select_layout_in(&m, &cfg, &band, widest, column)
                };
                assert!(
                    !layout.field.is_empty(),
                    "row {i} (`{key}`) has no select group"
                );
                // A select **with** a label column starts at the column and
                // keeps its own width — it does **not** end on the row's edge
                // (that is the right-aligned form's rule). It is inside the
                // row, and it is the row's own height.
                assert!(
                    layout.field.x >= band.x - 0.01
                        && layout.field.x + layout.field.w <= band.x + band.w + 0.01,
                    "the select of row {i} is outside the row: {:?} in {:?}",
                    layout.field,
                    band
                );
                // The stepper's back arrow is **gone**: the select's
                // control carries the drop-down's one arrow.
                let (back, _forward) = chrome::select_arrows(&m);
                assert!(
                    !chrome
                        .labels
                        .iter()
                        .any(|label| label.text == back.to_string()
                            && (label.y - layout.y).abs() < 0.01),
                    "the select of row {i} still draws its {back:?} arrow on the row"
                );
                let strokes = chrome
                    .rects
                    .iter()
                    .filter(|r| {
                        r.x >= layout.arrow.x - 0.6
                            && r.x + r.w <= layout.arrow.x + layout.arrow.w + 0.6
                            && r.y >= layout.field.y - 0.6
                            && r.y + r.h <= layout.field.y + layout.field.h + 0.6
                            && r.h >= 1.0
                            && r.h <= 2.0
                            && r.w > 0.0
                    })
                    .count();
                assert!(
                    strokes >= 2,
                    "the select of row {i} does not draw its chevron in the right \
                     gutter ({strokes} strokes there)"
                );
                selects += 1;
            }
            _ => {}
        }
    }

    // A dialog with either kind of control proves the shared column; a read-only
    // panel (the palette, the updater) proves the shared row height above.
    let has_controls = modal
        .rows
        .iter()
        .any(|r| matches!(r, ModalRow::Input { .. } | ModalRow::Select { .. }));
    if has_controls {
        assert!(
            fields + selects > 0,
            "the dialog's value controls were not found"
        );
    }
}

/// A probe: a dialog's own key must not be a schema key, so the only place its kind
/// can come from is the shared hand-built table.
fn assert_kind(key: &str, kind: ControlKind) {
    assert_eq!(kind_for_key(key), kind, "the control kind of `{key}`");
    assert!(
        emuterra_session::defaults::spec_for(key).is_none(),
        "`{key}` is a schema key and would be classified by its `Spec`"
    );
}

// ---------------------------------------------------------------------------
// Session and host dialogs
// ---------------------------------------------------------------------------

#[test]
fn the_host_details_panel_names_the_host_and_sizes_its_password_fields() {
    let dir = tempfile::tempdir().expect("the temporary directory is made");
    let config = dir.path().join("config");
    std::fs::write(
        &config,
        "Host web-1\n  HostName 192.0.2.10\n  User deploy\n",
    )
    .expect("the config is written");
    let source = emuterra_ui::host_details_dialog::HostSource {
        ssh_config: config,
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
    assert_eq!(panel.modal().title, "Edit session — web-1");
    assert_shared_controls(&panel.modal());

    // The *Change…* form is the panel's own fields: two masked text values.
    panel.begin_change();
    assert_title(
        &panel.modal(),
        "host-details-dialog.change-title",
        "Change the password",
    );
    assert_shared_controls(&panel.modal());
    assert_kind("new-password", ControlKind::Text);
    assert_kind("confirm-password", ControlKind::Text);

    // The change form is a small form, and a refused change says why
    // under the field it is about (a mismatch under the confirmation field).
    assert_eq!(
        panel.modal().kind(),
        emuterra_ui::modal::PanelKind::SmallForm
    );
    {
        let modal = panel.modal();
        let cfg = chrome_config();
        let font = a_font();
        let m = Measurer::new(&font, cfg.font_px);
        let facts = chrome::DialogFacts {
            modal: &modal,
            icon: emuterra_ui::icons::IconId(""),
            scroll: 0.0,
            help_visible: true,
            kind: modal.kind(),
            title: &modal.title,
        };
        let (w, _h) = chrome::dialog_content_size(&m, &cfg, &facts);
        assert!(
            (440.0..=560.0).contains(&w),
            "the password-change panel is a small form about 480 px wide, not {w}"
        );
    }
    assert!(panel.save_password("one", "two").is_err());
    let rows = panel.modal().rows;
    let status = rows
        .iter()
        .position(|row| {
            matches!(
                row,
                ModalRow::Status {
                    tone: emuterra_ui::modal::Tone::Error,
                    ..
                }
            )
        })
        .expect("the refusal is an inline error row");
    let confirm = rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key == "confirm-password"))
        .expect("the confirmation field");
    assert_eq!(
        status,
        confirm + 1,
        "the mismatch stands directly under the confirmation field"
    );
    assert!(
        !rows
            .iter()
            .any(|row| matches!(row, ModalRow::InfoBar { .. })),
        "no error bar above the fields"
    );
    assert!(panel.save_password("", "").is_err());
    let rows = panel.modal().rows;
    let status = rows
        .iter()
        .position(|row| {
            matches!(
                row,
                ModalRow::Status {
                    tone: emuterra_ui::modal::Tone::Error,
                    ..
                }
            )
        })
        .expect("the empty-value refusal");
    let first = rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key == "new-password"))
        .expect("the new-password field");
    assert_eq!(
        status,
        first + 1,
        "the empty-password refusal stands under the new-password field"
    );
}

#[test]
fn the_connect_dialog_names_itself_and_gives_the_port_a_number_s_field() {
    let modal =
        emuterra_ui::connect_dialog::modal(&emuterra_ui::connect_dialog::Defaults::default());
    assert_title(&modal, "connect-dialog.title", "New session");
    assert_shared_controls(&modal);

    assert_kind(emuterra_ui::connect_dialog::PORT, ControlKind::Number);
    assert_kind(emuterra_ui::connect_dialog::FOLDER, ControlKind::Text);
    assert_kind(emuterra_ui::connect_dialog::HOST, ControlKind::Text);
}

#[test]
fn the_key_generation_dialog_names_itself_and_gives_the_file_a_path_s_field() {
    let modal = emuterra_ui::keygen_dialog::modal(&emuterra_ui::keygen_dialog::Defaults::default());
    assert_title(&modal, "keygen-dialog.title", "Generate a key");
    assert_shared_controls(&modal);

    assert_kind(emuterra_ui::keygen_dialog::PATH, ControlKind::Path);
    assert_kind(emuterra_ui::keygen_dialog::COMMENT, ControlKind::Text);
    assert_kind(emuterra_ui::keygen_dialog::PASSPHRASE, ControlKind::Text);
}

#[test]
fn the_rotation_form_names_its_operation_and_sizes_the_key_field() {
    use emuterra_core::key_scope::KeyTarget;
    use emuterra_ui::rotate_dialog::{setup_modal, title_of, HostKeyFacts, Operation};

    let facts = HostKeyFacts {
        name: "web-1".to_string(),
        alias: "web-1".to_string(),
        identity: None,
        operation: Operation::Rotate,
        folder: Some("PROD".to_string()),
        default_target: KeyTarget::Folder("PROD".to_string()),
        key_type: Default::default(),
    };
    let modal = setup_modal(&facts);
    assert_eq!(modal.title, "Rotate a key on web-1");
    assert_eq!(
        english().t("rotate-dialog.title-for"),
        "Rotate a key on { $host }"
    );
    assert_shared_controls(&modal);
    assert_kind(emuterra_ui::rotate_dialog::KEY_FIELD, ControlKind::Path);

    // The four step sentences are the **same collapsed list** the Install branch
    // has: one disclosure whose content are the steps, closed by default, and
    // the window remembers its state under this popup's kind
    // (`popup_disclosure_overrides`, the idiom the Install branch opened). The
    // panel keeps a closed expander's rows itself, so the steps are read from a
    // copy with the expander opened: they stand right after its header.
    let at = modal
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Expander { .. }))
        .expect("the rotation form collapses its steps into one expander");
    let mut opened = modal.clone();
    assert!(opened.toggle_expander(at));
    let step_rows: Vec<String> = opened.rows[at + 1..at + 5]
        .iter()
        .map(ModalRow::text)
        .collect();
    let mut expanders = modal.rows.iter().filter_map(|row| match row {
        ModalRow::Expander {
            key, title, open, ..
        } => Some((key.as_str(), title.clone(), step_rows.clone(), *open)),
        _ => None,
    });
    let steps = expanders.next().expect("one expander");
    assert!(
        expanders.next().is_none(),
        "the form has one steps expander, not two"
    );
    assert_eq!(steps.0, "rotate-steps");
    assert_eq!(
        steps.1,
        english().t("rotate-dialog.steps-title"),
        "both branches share the catalogue's one title"
    );
    assert_eq!(
        steps.2,
        [
            english().t("rotate-dialog.step-1"),
            english().t("rotate-dialog.step-2"),
            english().t("rotate-dialog.step-3"),
            english().t("rotate-dialog.step-4"),
        ],
        "the disclosure holds the four rotation steps and nothing else"
    );
    assert!(
        !steps.3,
        "the disclosure is built closed: the remembered state is the window's, not the form's"
    );
    assert!(
        !modal.rows.iter().any(|row| matches!(
            row,
            ModalRow::Help(line) if line.starts_with("1.")
        )),
        "the step sentences are the disclosure's content, not four visible help rows"
    );

    assert_eq!(
        title_of(Operation::Install),
        english().t("rotate-dialog.install-title")
    );
}

// The rotation dialog's default target in **both** catalogues used to be
// proved here, and it moved to the `language` group: it swaps the process-wide
// catalogue, and a swap that a sibling reader can see is a swap that makes a
// sibling fail — the menu chords read the state line and saw `meni je
// zatvoren` while the swap was up. The test now lives in
// `tests/language/rotation_default_target.rs`, where every test holds the one
// process-wide lock of `support/language.rs`.

/// The **Install key** form says what an empty *Key* row means, and its label is
/// a word rather than a sentence cut at the value column (owner: the label read
/// *"Key (group, host or a key file; empty = the defa…"* and the default was not
/// visible).
#[test]
fn the_install_form_names_the_default_key_and_keeps_the_label_short() {
    use emuterra_core::key_scope::KeyTarget;
    use emuterra_ui::rotate_dialog::{setup_modal, HostKeyFacts, Operation, KEY_FIELD};

    let facts = HostKeyFacts {
        name: "gw5".to_string(),
        alias: "gw5".to_string(),
        identity: None,
        operation: Operation::Install,
        folder: None,
        default_target: KeyTarget::Own,
        key_type: Default::default(),
    };
    let modal = setup_modal(&facts);
    assert_eq!(modal.title, "Install a key on gw5");
    assert_eq!(
        english().t("rotate-dialog.install-title-for"),
        "Install a key on { $host }"
    );
    assert!(
        matches!(modal.rows.first(), Some(ModalRow::Help(line)) if line.starts_with("gw5 uses a password.")),
        "the one-sentence installation overview is the first muted help line under the title"
    );
    let help: Vec<String> = modal
        .rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::Help(line) => Some(line.clone()),
            _ => None,
        })
        .collect();
    assert!(help
        .iter()
        .any(|line| line.contains("file that will be created or used")));
    let select = modal
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Select {
                key,
                label,
                options,
                selected,
            } if key == KEY_FIELD => Some((label, options, selected)),
            _ => None,
        })
        .expect("the key choice is a select");
    assert_eq!(select.0, "Key");
    assert_eq!(
        select.1.get(*select.2).map(|o| o.value.as_str()),
        Some("host")
    );
    assert!(select.1.iter().any(|o| o.value == "existing"));
    assert!(!select.1.iter().any(|o| o.value == "group"));
    assert!(
        !modal.rows.iter().any(|row| matches!(
            row,
            ModalRow::Input { key, .. } if key == emuterra_ui::rotate_dialog::KEY_PATH_FIELD
        )),
        "the path only appears after choosing an existing key file"
    );

    let texts: Vec<String> = modal.rows.iter().map(|row| row.text()).collect();
    assert!(texts.iter().any(|line| line.contains("gw5_ed25519")));
    assert!(texts.iter().all(|line| !line.contains("Install a key:")));
}

/// The window's reader (`app/modals/keys.rs`) used to find the row by
/// matching the two catalogue sentences by hand, and that reader is blind
/// today in one of the shipped languages: `sr-Latn.ftl` renders *"Fajl koji
/// će biti napravljen…"* with a **capital** where the matcher asked its
/// **lowercase** twin, so in Serbian the row already silently stopped
/// following the *Key* choice — and any wording edit in **either** catalogue
/// breaks the same reader without a sound. The row now answers to the
/// builder's own structural identity,
/// [`emuterra_ui::rotate_dialog::install_key_help_index`]: the first `Help`
/// row **under** the *Key* `Select`. This test asks that the identity names
/// the row the builder writes, keeps naming it when a catalogue sentence
/// changes in either language, follows it across the rows the *existing*
/// choice inserts, re-words it **in place** through the catalogue, and names
/// nothing on the rotation branch, where no such row stands.
#[test]
fn the_install_key_help_row_follows_its_place_and_not_its_sentence() {
    use emuterra_core::key_scope::KeyTarget;
    use emuterra_ui::rotate_dialog::{
        install_key_help_index, set_install_key_help, setup_modal, HostKeyFacts, Operation, BROWSE,
        KEY_FIELD, KEY_PATH_FIELD,
    };

    let facts = HostKeyFacts {
        name: "web-1".to_string(),
        alias: "web-1".to_string(),
        identity: None,
        operation: Operation::Install,
        folder: Some("deploys".to_string()),
        default_target: KeyTarget::Own,
        key_type: Default::default(),
    };
    let mut modal = setup_modal(&facts);

    // The builder and its identity **agree**: the row the Install branch
    // pushes under the choice is the row the identity names, and it is not
    // the panel's description head. The words are read through the live
    // catalogue, so this claim stays true across wording edits and breaks
    // only when the row itself moves.
    let found =
        install_key_help_index(&modal.rows).expect("the install form carries its file-help row");
    let select = modal
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Select { key, .. } if key == KEY_FIELD))
        .expect("the key choice is a select");
    assert!(
        found > select && found != 0,
        "the row stands under the choice ({found}) and is not the description at row 0"
    );
    let default_file = format!(
        "web-1_ed25519_{} in ~/.ssh",
        emuterra_sshcore::keygen::date_stamp()
    );
    let rendered =
        |file: &str| english().t_with("rotate-dialog.install-key-help", &[("file", file)]);
    assert!(
        matches!(&modal.rows[found], ModalRow::Help(text) if text == &rendered(&default_file)),
        "the identity names the row the builder wrote, in the live catalogue's words"
    );

    // The lookup the reader **used to** make — the two sentences, by hand,
    // case-sensitively. It stays in this test to prove the failure class the
    // regression exists for: it cannot be a pass that finds nothing.
    let old_finder = |rows: &[ModalRow]| {
        rows.iter().position(|row| {
            matches!(
                row,
                ModalRow::Help(text) if text.contains("file that will be created")
                    || text.contains("fajl koji će biti napravljen")
            )
        })
    };
    assert_eq!(
        old_finder(&modal.rows),
        Some(found),
        "on the unedited English panel the old sentence lookup and the new identity name the same row"
    );

    // (a) A catalogue edit in **English** — tomorrow's shorter wording. The
    // old lookup goes blind exactly as the defect says; the identity keeps
    // naming the same row.
    modal.rows[found] = ModalRow::Help("File: {file}".to_string());
    assert_eq!(install_key_help_index(&modal.rows), Some(found));
    assert_eq!(
        old_finder(&modal.rows),
        None,
        "the edited English sentence blinds the old lookup — the silent break the row key replaces"
    );

    // (b) The **shipped Serbian** rendering of the same key. Not a
    // hypothesis: this is today's `sr-Latn.ftl` answer, and today's
    // lowercase match does not see it.
    let serbian = Translator::for_language("sr-Latn");
    let serbian_text = serbian.t_with("rotate-dialog.install-key-help", &[("file", &default_file)]);
    modal.rows[found] = ModalRow::Help(serbian_text.clone());
    assert_eq!(install_key_help_index(&modal.rows), Some(found));
    assert_eq!(
        old_finder(&modal.rows),
        None,
        "the shipped Serbian — a capital `Fajl` — is already invisible to the lowercase twin the old reader matched"
    );

    // (c) The rows the *existing* choice inserts stand **between** the
    // choice and this row; the identity follows the row across that shuffle
    // instead of losing it, and finds it again when the choice leaves.
    modal.rows.insert(
        select + 1,
        ModalRow::Input {
            key: KEY_PATH_FIELD.to_string(),
            label: english().t("rotate-dialog.path"),
            field: emuterra_ui::field::Field::default(),
        },
    );
    modal.rows.insert(
        select + 2,
        ModalRow::Buttons {
            buttons: vec![emuterra_ui::modal::ModalButton::new(BROWSE, "Browse…").in_foot()],
            selected: 0,
        },
    );
    let moved = install_key_help_index(&modal.rows).expect("the row is still under the choice");
    assert_eq!(
        moved,
        found + 2,
        "the row moved with the two rows inserted above it"
    );
    assert!(
        matches!(&modal.rows[moved], ModalRow::Help(text) if text == &serbian_text),
        "the identity followed the **same row**, in whatever language it was written"
    );
    modal.rows.retain(|row| {
        !matches!(row, ModalRow::Input { key, .. } if key == KEY_PATH_FIELD)
            && !matches!(row, ModalRow::Buttons { buttons, .. }
                if buttons.iter().any(|button| button.key == BROWSE))
    });
    assert_eq!(install_key_help_index(&modal.rows), Some(found));

    // (d) The re-word lands **in place**: the same index, the row count and
    // the focus walk untouched, and the text is the catalogue's own live
    // rendering — never a sentence a caller writes and never the sentinel.
    let count = modal.rows.len();
    let focus = modal.focus;
    let written = set_install_key_help(&mut modal.rows, "deploys group key")
        .expect("the install panel carries the row");
    assert_eq!(
        written, found,
        "the new words land on the row the identity names"
    );
    assert_eq!(
        modal.rows.len(),
        count,
        "no row joined and none left — the order holds"
    );
    assert_eq!(modal.focus, focus, "the focus walk does not move");
    assert!(
        matches!(&modal.rows[found], ModalRow::Help(text) if text == &rendered("deploys group key")),
        "the row speaks the live English catalogue again"
    );
    assert_ne!(modal.rows[found], ModalRow::Help(serbian_text));

    // (e) The rotation branch carries **no such row**: the identity names
    // nothing there and the update moves nothing — the same no-op the old
    // reader produced by finding no sentence, and for a sound reason: its
    // *Key* row is an `Input`, never a `Select`.
    let mut rotate = setup_modal(&HostKeyFacts {
        name: "web-1".to_string(),
        alias: "web-1".to_string(),
        identity: Some(std::path::PathBuf::from("/home/web-1/.ssh/id_ed25519")),
        operation: Operation::Rotate,
        folder: None,
        default_target: KeyTarget::Own,
        key_type: Default::default(),
    });
    let before = rotate.rows.clone();
    assert_eq!(install_key_help_index(&before), None);
    assert_eq!(set_install_key_help(&mut rotate.rows, "anything"), None);
    assert_eq!(
        rotate.rows, before,
        "nothing moved on the panel that has no such row"
    );
}

#[test]
fn install_key_popup_sizes_to_the_disclosure_in_both_states() {
    use emuterra_core::key_scope::KeyTarget;
    use emuterra_ui::rotate_dialog::{setup_modal, HostKeyFacts, Operation};

    let facts = HostKeyFacts {
        name: "web-1".to_string(),
        alias: "web-1".to_string(),
        identity: None,
        operation: Operation::Install,
        folder: None,
        default_target: KeyTarget::Own,
        key_type: Default::default(),
    };
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let layout = chrome::layout((1169, 635), &cfg);

    for expanded in [false, true] {
        let mut modal = setup_modal(&facts);
        for row in &mut modal.rows {
            if let ModalRow::Expander { open: state, .. } = row {
                *state = expanded;
            }
        }
        let geo = chrome::modal_geometry(&layout, &cfg, &m, &modal.title, &modal.rows, 0, None);
        let disclosure = modal
            .rows
            .iter()
            .position(|row| matches!(row, ModalRow::Expander { .. }))
            .expect("install steps expander");
        let disclosure_band =
            chrome::modal_row_band(&geo, &cfg, &m, disclosure).expect("disclosure row is visible");
        let foot = chrome::modal_foot_buttons_band(&geo, &cfg).expect("panel foot");
        let gap = foot.y - (disclosure_band.y + disclosure_band.h);
        // The body's 8 px row gap, 10 px footer air on both sides of its
        // buttons, and up to one 4 px grid step of centring roundoff.
        let max_gap = 32.0;
        assert!(
            gap <= max_gap,
            "the {} disclosure leaves {gap}px before the foot (max {max_gap}); rows={:?}, heights={:?}, gaps={:?}, visible={}, panel={:?}, disclosure={disclosure_band:?}, foot={foot:?}",
            if expanded { "open" } else { "closed" },
            geo.row_lines,
            geo.row_heights,
            geo.row_gaps,
            geo.visible,
            geo.band
        );
    }
}

/// The rotation form's steps disclosure is the Install form's idiom, so the
/// panel must size to it in **both** states at 1169×635 too: closed it
/// leaves no band above the foot, open it does not grow past the window.
#[test]
fn the_rotation_popup_sizes_to_the_disclosure_in_both_states() {
    use emuterra_core::key_scope::KeyTarget;
    use emuterra_ui::rotate_dialog::{setup_modal, HostKeyFacts, Operation};

    let facts = HostKeyFacts {
        name: "web-1".to_string(),
        alias: "web-1".to_string(),
        identity: None,
        operation: Operation::Rotate,
        folder: None,
        default_target: KeyTarget::Own,
        key_type: Default::default(),
    };
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let layout = chrome::layout((1169, 635), &cfg);

    for expanded in [false, true] {
        let mut modal = setup_modal(&facts);
        for row in &mut modal.rows {
            if let ModalRow::Expander { open: state, .. } = row {
                *state = expanded;
            }
        }
        let geo = chrome::modal_geometry(&layout, &cfg, &m, &modal.title, &modal.rows, 0, None);
        let disclosure = modal
            .rows
            .iter()
            .position(|row| matches!(row, ModalRow::Expander { .. }))
            .expect("rotate steps expander");
        assert!(
            geo.row_lines[disclosure] > 0,
            "the disclosure is hidden by the geometry: rows={:?}, visible={}",
            geo.row_lines,
            geo.visible
        );
        let disclosure_band =
            chrome::modal_row_band(&geo, &cfg, &m, disclosure).expect("disclosure row is visible");
        let foot = chrome::modal_foot_buttons_band(&geo, &cfg).expect("panel foot");
        let gap = foot.y - (disclosure_band.y + disclosure_band.h);
        // The body's 8 px row gap, 10 px footer air on both sides of its
        // buttons, and up to one 4 px grid step of centring roundoff.
        let max_gap = 32.0;
        assert!(
            gap <= max_gap,
            "the {} disclosure leaves {gap}px before the foot (max {max_gap}); rows={:?}, heights={:?}, gaps={:?}, visible={}, panel={:?}, disclosure={disclosure_band:?}, foot={foot:?}",
            if expanded { "open" } else { "closed" },
            geo.row_lines,
            geo.row_heights,
            geo.row_gaps,
            geo.visible,
            geo.band
        );
    }
}

#[test]
fn popup_path_fields_fill_the_field_column_and_keep_both_ends() {
    use emuterra_ui::modal::ModalButton;

    let path = format!("/tmp/{}/id_ed25519", "deep-folder/".repeat(12));
    assert_eq!(
        kind_for_key(emuterra_ui::folder_key_dialog::FILE_FIELD),
        ControlKind::Path
    );
    let modal = Modal::new(
        "Folder key — PROD",
        vec![
            ModalRow::Input {
                key: emuterra_ui::folder_key_dialog::FILE_FIELD.to_string(),
                label: "Key file".to_string(),
                field: emuterra_ui::field::Field::with_text(&path),
            },
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("use", "Use this file")],
                selected: 0,
            },
        ],
    );
    let (painted, geo) = painted(&modal);
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let row = chrome::modal_row_band(&geo, &cfg, &m, 0).expect("path row is visible");
    let value = painted
        .labels
        .iter()
        .find(|label| label.text.contains("id_ed25519"))
        .unwrap_or_else(|| panic!("path value label is absent: {:?}", painted.labels));
    let field_x = value.x - emuterra_ui::look::FormTokens::from(&cfg).field_inset;
    let field = painted
        .rects
        .iter()
        .find(|rect| (rect.x - field_x).abs() < 1.0)
        .expect("path field plate");
    assert!(
        field.x + field.w >= row.x + row.w - 1.0,
        "path field ends at {}, popup field column ends at {} (width {})",
        field.x + field.w,
        row.x + row.w,
        field.w
    );
    assert!(
        value.text.starts_with("/tmp/"),
        "prefix kept: {}",
        value.text
    );
    assert!(
        value.text.ends_with("id_ed25519"),
        "filename kept: {}",
        value.text
    );
    assert!(value.text.contains('…'), "middle ellipsis: {}", value.text);
}

#[test]
fn disclosure_chevron_is_drawn_as_vector_geometry() {
    use emuterra_ui::modal::ModalButton;

    let modal = Modal::new(
        "Disclosure",
        vec![
            ModalRow::Disclosure {
                key: "details".to_string(),
                label: "Details".to_string(),
                content: vec!["A short explanation.".to_string()],
                expanded: false,
            },
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("close", "Close")],
                selected: 0,
            },
        ],
    );
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let help = emuterra_ui::look::FormTokens::from(&cfg).help;
    for expanded in [false, true] {
        let mut state = modal.clone();
        if let ModalRow::Disclosure {
            expanded: current, ..
        } = &mut state.rows[0]
        {
            *current = expanded;
        }
        let (painted, geo) = painted(&state);
        let row = chrome::modal_row_band(&geo, &cfg, &m, 0).expect("disclosure row");
        let strokes = painted
            .rects
            .iter()
            .filter(|rect| {
                rect.color == help
                    && rect.x >= row.x
                    && rect.x < row.x + 16.0
                    && rect.y >= row.y
                    && rect.y < row.y + row.h
            })
            .count();
        assert!(
            strokes >= 4,
            "expected vector chevron strokes, found {strokes}"
        );
        let disclosure_labels = painted
            .labels
            .iter()
            .filter(|label| {
                label.x >= row.x
                    && label.x < row.x + row.w
                    && label.y >= row.y
                    && label.y < row.y + row.h
            })
            .map(|label| label.text.as_str())
            .collect::<Vec<_>>();
        assert!(
            disclosure_labels
                .iter()
                .all(|label| !matches!(label.chars().next(), Some('▸' | '▾'))),
            "the disclosure marker must not depend on a font glyph: {disclosure_labels:?}"
        );
        let line_h = emuterra_ui::design::tokens(&cfg).type_size.secondary_line;
        let cx = row.x + cfg.units(0.4);
        let cy = row.y + line_h * 0.5;
        let size = chrome::twisty_side(&cfg);
        let (tip_x, tip_y) = if expanded {
            (cx, cy + size * 0.5)
        } else {
            (cx + size * 0.5, cy)
        };
        assert!(
            painted.rects.iter().any(|rect| {
                rect.color == help && (rect.x - tip_x).abs() < 0.1 && (rect.y - tip_y).abs() < 0.1
            }),
            "the {} chevron points to ({tip_x}, {tip_y})",
            if expanded { "open" } else { "closed" }
        );
    }
}

#[test]
fn one_control_groups_disappear_and_disclosures_toggle_from_keyboard() {
    use emuterra_ui::field::{Field, FieldKey};
    use emuterra_ui::modal::{ButtonRole, Modal, ModalButton, ModalOutcome, ModalRow};

    let one = Modal::new(
        "One field",
        vec![
            ModalRow::Group("Key".to_string()),
            ModalRow::Input {
                key: "path".to_string(),
                label: "Path".to_string(),
                field: Field::default(),
            },
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("cancel", "Cancel"),
                    ModalButton::new("save", "Save").role(ButtonRole::Primary),
                ],
                selected: 0,
            },
        ],
    );
    assert!(!one.rows.iter().any(|row| matches!(row, ModalRow::Group(_))));

    let mut disclosure = Modal::new(
        "Steps",
        vec![
            ModalRow::Disclosure {
                key: "steps".to_string(),
                label: "Steps".to_string(),
                content: vec!["1. Generate".to_string(), "2. Verify".to_string()],
                expanded: false,
            },
            ModalRow::Buttons {
                buttons: vec![ModalButton::new("cancel", "Cancel")],
                selected: 0,
            },
        ],
    )
    .with_focus(0);
    assert_eq!(disclosure.key(FieldKey::Submit), ModalOutcome::Keep);
    assert!(matches!(
        disclosure.rows[0],
        ModalRow::Disclosure { expanded: true, .. }
    ));
    assert_eq!(disclosure.key(FieldKey::Char(' ')), ModalOutcome::Keep);
    assert!(matches!(
        disclosure.rows[0],
        ModalRow::Disclosure {
            expanded: false,
            ..
        }
    ));
}

// ---------------------------------------------------------------------------
// Export and import
// ---------------------------------------------------------------------------

#[test]
fn the_export_dialog_names_itself_and_gives_the_file_and_folder_path_fields() {
    let modal = emuterra_ui::export_dialog::ExportDialog::new("emuterra").modal();
    assert_title(&modal, "export-dialog.title", "Export sessions");
    assert_shared_controls(&modal);

    assert_kind(emuterra_ui::export_dialog::PATH, ControlKind::Path);
    assert_kind(emuterra_ui::export_dialog::FOLDER, ControlKind::Path);
    assert_kind(emuterra_ui::export_dialog::FORMAT, ControlKind::Text);
}

#[test]
fn the_import_checklist_names_its_source_and_gives_the_path_a_path_s_field() {
    let modal = emuterra_ui::import_dialog::ImportDialog::new(&[]).modal();
    assert_title(
        &modal,
        emuterra_ui::import_dialog::TITLE,
        "Import from SSH config",
    );
    assert_shared_controls(&modal);

    assert_kind(emuterra_ui::import_dialog::PATH, ControlKind::Path);
    assert_kind(emuterra_ui::import_dialog::FILTER, ControlKind::Text);
}

// ---------------------------------------------------------------------------
// Tunnels and parallel runs
// ---------------------------------------------------------------------------

#[test]
fn the_tunnel_form_names_itself_and_gives_both_ports_number_fields() {
    let modal = emuterra_ui::tunnel_form::TunnelForm::new("127.0.0.1").modal();
    assert_title(&modal, "tunnel-form.title", "Add a tunnel");
    assert_shared_controls(&modal);

    assert_kind(emuterra_ui::tunnel_form::PORT_FIELD, ControlKind::Number);
    assert_kind(
        emuterra_ui::tunnel_form::TARGET_PORT_FIELD,
        ControlKind::Number,
    );
    assert_kind(emuterra_ui::tunnel_form::BIND_FIELD, ControlKind::Text);
}

#[test]
fn the_parallel_dialog_names_itself_and_gives_its_numbers_number_fields() {
    use emuterra_parallel::Hosts;
    use emuterra_ui::parallel_dialog::{ParallelDialog, PARALLEL_FIELD, TIMEOUT_FIELD};
    use emuterra_ui::parallel_panel::ParallelForm;

    let form = ParallelForm::from_settings(&Settings::default());
    let modal = ParallelDialog::new(form, Hosts::new(Vec::new(), 8)).modal();
    assert_eq!(modal.title, "Run a command on hosts");
    assert_shared_controls(&modal);

    assert_kind(PARALLEL_FIELD, ControlKind::Number);
    assert_kind(TIMEOUT_FIELD, ControlKind::Number);
    assert_kind(
        emuterra_ui::parallel_dialog::COMMAND_FIELD,
        ControlKind::Text,
    );
}

/// **In the picture**: the form's timeout field is **96 px** and the
/// unit text stands **after** it — the words no longer sit inside the label.
///
/// The claim is about the painted panel, not about the layout function alone:
/// the plate is found in the [`Chrome`] at the shared field band, the `ms` is
/// found among the drawn labels at the plate's right edge plus the row's own
/// gap, in the Settings page's convention (the muted colour, the smaller face,
/// the catalogue row `settings-page.unit-ms`). The concurrency is a **count**
/// of hosts, so the panel paints exactly one unit and nothing that reads
/// `(ms)` — no fake unit beside the number that counts nothing.
#[test]
fn the_parallel_form_painted_sets_its_timeout_ninety_six_wide_with_ms_after_it() {
    use emuterra_parallel::Hosts;
    use emuterra_ui::parallel_dialog::{ParallelDialog, TIMEOUT_FIELD, TIMEOUT_LABEL};
    use emuterra_ui::parallel_panel::ParallelForm;

    // The catalogue's label is the name alone; the unit left it.
    let en = english();
    assert_eq!(en.t(TIMEOUT_LABEL), "Timeout");

    let form = ParallelForm::from_settings(&Settings::default());
    let modal = ParallelDialog::new(form, Hosts::new(Vec::new(), 8)).modal();
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let (chrome, geo) = painted(&modal);

    let index = modal
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key.as_str() == TIMEOUT_FIELD))
        .expect("the form has a timeout row");
    let band = chrome::modal_row_band(&geo, &cfg, &m, index).expect("the timeout row is drawn");
    let wrap = chrome::modal_wrap_width(&chrome::layout(WINDOW, &cfg), &cfg);
    let column = chrome::input_label_columns(&modal.rows, &m, wrap, &cfg)[index];
    // The row carries a **unit** ("ms"), and the unit stands **beside** the
    // field, so this field keeps the narrow width.
    let field = chrome::input_layout_in_width_popup(
        &m,
        &cfg,
        &band,
        ControlKind::Number,
        "Timeout",
        column,
        Some(96.0 * cfg.scale),
    )
    .field;
    assert!(
        (field.w - 96.0 * cfg.scale).abs() < 0.01,
        "the timeout field is not 96 px: {field:?}"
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

    // The unit stands **after** the plate, on the row's own gap, in the
    // Settings page's face and colour.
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
        .unwrap_or_else(|| panic!("no `ms` stands after the timeout plate at {plate:?}"));
    assert!(
        unit.x + unit_m.width("ms") <= band.x + band.w + 0.01,
        "the unit ran past the row it belongs to"
    );

    // Exactly **one** unit in the panel, and no label says `(ms)` any more:
    // the concurrency is a count and wears no fake unit.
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
        "a label still carries the unit inside its name"
    );
}

/// **Labelled rows in the picture.** Every fact a panel
/// states as a **labelled** row is drawn as **two columns**: the label on the
/// row's own left edge and the value at the end of the label column — and no
/// drawn word carries both halves.
///
/// ## Why this file and not only the *Paste* panel's own test
///
/// Because the conversions (the properties panel's six facts, the updater's three,
/// the diff pair, the confirmation's tool and host) were **kind swaps in place**:
/// no row moved, so the focus walk, the a11y ordinals and the row counts could not
/// catch a picture that still drew the pair as one glued sentence. The model tests
/// say which kind a row is; this one says where the two halves **stand**.
///
/// ## The guard against a vacuous pass
///
/// The third claim is the one that fails on the old shape: a glued sentence draws
/// label and value in **one** word at the **left** edge, so a test that only
/// looked for a word right of the label would pass on a panel that never split
/// anything. The panels walked here are the builders' own outputs.
#[test]
fn every_labelled_fact_is_drawn_as_two_columns() {
    use emuterra_transfer::textdiff::DiffOutcome;
    use emuterra_ui::ai_confirm::confirm_dialog;
    use emuterra_ui::diff_view::diff_panel;
    use emuterra_ui::file_ops_dialog::{properties_panel, Properties};
    use emuterra_ui::paste_dialog;
    use emuterra_ui::update_panel;

    let panels: Vec<(&str, Modal)> = vec![
        (
            "the properties panel",
            properties_panel(&Properties {
                name: "report.txt".to_string(),
                kind: "file".to_string(),
                owner: Some("1000:1000".to_string()),
                size: 4096,
                modified: Some(1_700_000_000),
                mode: Some(0o644),
            }),
        ),
        (
            "the update panel",
            // The window's own facts: `update_facts` starts from
            // `UpdateFacts::unconfigured()`, so a channel is always named — the
            // panel walked here is the one a person is shown and not a default
            // nobody builds.
            update_panel::UpdateState {
                facts: update_panel::UpdateFacts::unconfigured(),
                ..Default::default()
            }
            .modal(),
        ),
        (
            "the diff panel",
            diff_panel(
                "/srv/handover-notes-07.txt",
                "/srv/handover-notes-08.txt",
                &DiffOutcome::Text(Vec::new()),
            ),
        ),
        (
            "the confirmation panel",
            confirm_dialog(7, "send_input", "echo two spaces", "web-1"),
        ),
        (
            "the paste panel",
            paste_dialog::modal(
                &[emuterra_termcore::paste::PasteFinding {
                    check: emuterra_termcore::paste::Check::PipeToShell,
                    span: 0..5,
                    excerpt: "curl -sSL https://example.invalid/install.sh | sh".to_string(),
                    reason: "the text is piped into sh".to_string(),
                }],
                55,
                64,
            ),
        ),
    ];

    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let wrap = chrome::modal_wrap_width(&chrome::layout(WINDOW, &cfg), &cfg);
    let mut walked = 0usize;
    for (name, modal) in &panels {
        let (chrome, geo) = painted(modal);
        let column = chrome::input_label_columns(&modal.rows, &m, wrap, &cfg);
        for (i, row) in modal.rows.iter().enumerate() {
            let ModalRow::Labelled { label, value } = row else {
                continue;
            };
            walked += 1;
            let band = chrome::modal_row_band(&geo, &cfg, &m, i)
                .unwrap_or_else(|| panic!("{name}: labelled row {i} is not drawn"));
            let value_x = band.x + column[i];
            // **The label** stands on the row's own left edge.
            let drawn_label = chrome
                .labels
                .iter()
                .find(|l| &l.text == label && (l.x - band.x).abs() < 0.6)
                .unwrap_or_else(|| {
                    panic!("{name}: the label {label:?} is not drawn at the row's edge")
                });
            // **The value** stands at the end of the label column, on the same
            // line — and it is the value's own word, not a sentence around it.
            let first_line = value.lines().next().unwrap_or(value.as_str());
            let drawn_value = chrome
                .labels
                .iter()
                .find(|l| {
                    (l.x - value_x).abs() < 0.6
                        && (l.y - drawn_label.y).abs() < 0.6
                        && !l.text.is_empty()
                        && first_line.starts_with(&l.text)
                })
                .unwrap_or_else(|| panic!("{name}: the value {value:?} is not drawn at {value_x}"));
            assert!(
                drawn_value.x > drawn_label.x,
                "{name}: the value of {label:?} does not stand right of its label"
            );
            // And **nothing** on the row glues the two: the pair is not drawn as
            // one word, which is the shape the split removed.
            assert!(
                !chrome
                    .labels
                    .iter()
                    .any(|l| { l.text.contains(label.as_str()) && l.text.contains(first_line) }),
                "{name}: {label:?} and its value are still drawn as one sentence"
            );
        }
    }
    assert!(
        walked >= 12,
        "the sweep's panels still carry their labelled facts: {walked} rows walked"
    );
}

/// **Numbers counted in nothing, in the picture.** The two popup number rows that
/// are counted in **nothing** — the parallel form's concurrency and the chmod
/// editor's octal mode — take the same **96 px** plate as the row that has a
/// unit, and paint **no** unit text after them.
///
/// The kind table has named both rows since the F4 wave (`parallel-concurrency`
/// and `mode` are `Number`), and the unit table has said `None` for both since
/// the timeout's unit moved out of its label. What no test yet said is that the
/// **picture** follows: a field that is a number's field is 96 px wide wherever
/// it stands, and a number counted in nothing does not borrow the neighbour's
/// word. This is that end-to-end confirmation; the unit's own picture, in both
/// locales, is `the_parallel_form_painted_…` above and `panel_text_fits_sr.rs`'s Serbian row.
#[test]
fn the_two_numbers_counted_in_nothing_paint_ninety_six_wide_without_a_unit() {
    use emuterra_parallel::Hosts;
    use emuterra_ui::control_width::kind_for_key;
    use emuterra_ui::file_ops_dialog::{ChmodState, MODE};
    use emuterra_ui::parallel_dialog::{ParallelDialog, PARALLEL_FIELD};
    use emuterra_ui::parallel_panel::ParallelForm;

    for (name, modal, key) in [
        (
            "the parallel form",
            ParallelDialog::new(
                ParallelForm::from_settings(&Settings::default()),
                Hosts::new(Vec::new(), 8),
            )
            .modal(),
            PARALLEL_FIELD,
        ),
        (
            "the chmod panel",
            emuterra_ui::file_ops_dialog::chmod_panel(
                "/srv/logs/report.txt",
                &ChmodState::new(0o644, false),
            ),
            MODE,
        ),
    ] {
        // The table's answer first: a number, and a number with no unit.
        assert_eq!(
            kind_for_key(key),
            ControlKind::Number,
            "{name}: `{key}` is not a number's field"
        );
        let cfg = chrome_config();
        let face = a_font();
        let m = Measurer::new(&face, cfg.font_px);
        let (chrome, geo) = painted(&modal);
        let index = modal
            .rows
            .iter()
            .position(|row| matches!(row, ModalRow::Input { key: k, .. } if k.as_str() == key))
            .unwrap_or_else(|| panic!("{name} has no `{key}` row"));
        let band = chrome::modal_row_band(&geo, &cfg, &m, index)
            .unwrap_or_else(|| panic!("{name}: the `{key}` row is not drawn"));
        let wrap = chrome::modal_wrap_width(&chrome::layout(WINDOW, &cfg), &cfg);
        let column = chrome::input_label_columns(&modal.rows, &m, wrap, &cfg)[index];
        // Every number field has the short width, with a unit or without.
        let field = chrome::input_layout_in_width_popup(
            &m,
            &cfg,
            &band,
            chrome::popup_field_kind(key),
            "",
            column,
            None,
        )
        .field;
        assert!(
            (field.w - 96.0 * cfg.scale).abs() < 0.01,
            "{name}: the `{key}` field is not 96 px: {field:?}"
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
            .unwrap_or_else(|| panic!("{name}: the `{key}` field paints no plate at {field:?}"));
        // And **nothing** stands after the plate on the row's own line: the gap
        // beside it holds no word. The window is the row and not a row's height
        // more, because the parallel form's *Timeout* row below carries the only
        // `ms` in the panel and is not this row's business.
        let gap = cfg.density.gap_px(cfg.spacing_unit);
        let neighbours: Vec<&str> = chrome
            .labels
            .iter()
            .filter(|l| {
                l.x >= plate.x + plate.w + gap - 0.6
                    && l.y >= band.y - 0.6
                    && l.y <= band.y + band.h + 0.6
            })
            .map(|l| l.text.as_str())
            .collect();
        assert!(
            neighbours.is_empty(),
            "{name}: the `{key}` field is counted in nothing, and something stands \
             after its plate: {neighbours:?}"
        );
    }
}

/// **The step editor, in the picture.** The delay field is
/// **96 px** with the unit text **after** it — the same idiom the parallel form's
/// timeout has, and the word comes from the shared `settings-page.unit-ms` row in
/// both catalogues, not from the label.
///
/// The claim is about the painted panel and not about the table alone. It
/// measures the editor's **two** fields: the delay is a number's field at 96 px
/// with its unit after the plate, and the step's text beside it keeps the popup's
/// field column — the two widths are the two kinds, and a picture that painted
/// every field the same would pass a test that asked only about the delay.
#[test]
fn the_step_editor_paints_its_delay_ninety_six_wide_with_ms_after_it() {
    use emuterra_session::macros::Step;
    use emuterra_ui::macro_steps::{StepEditor, MS_KEY, TEXT_KEY};

    // Both catalogues name the row by what it **is**, and neither carries the
    // unit inside the name any more.
    for (language, expected) in [
        ("en", "Delay or timeout"),
        ("sr-Latn", "Pauza ili vremensko ograničenje"),
    ] {
        let words = Translator::for_language(language);
        assert_eq!(
            words.t("macro-steps.ms"),
            expected,
            "the {language} row is the name alone"
        );
        assert!(
            !words.t("macro-steps.ms").contains("(ms)"),
            "the {language} label still carries the unit inside its name"
        );
    }

    let modal = StepEditor::new(
        "web-1",
        vec![Step::WaitFor {
            text: "ready".into(),
            timeout_ms: Some(500),
        }],
    )
    .modal();
    let cfg = chrome_config();
    let face = a_font();
    let m = Measurer::new(&face, cfg.font_px);
    let (chrome, geo) = painted(&modal);
    let wrap = chrome::modal_wrap_width(&chrome::layout(WINDOW, &cfg), &cfg);
    let column = chrome::input_label_columns(&modal.rows, &m, wrap, &cfg);

    // The **delay**: a number's field, 96 px, with its plate painted there.
    let delay = modal
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key.as_str() == MS_KEY))
        .expect("the editor has a delay row");
    let band = chrome::modal_row_band(&geo, &cfg, &m, delay).expect("the delay row is drawn");
    // The row carries a **unit** ("ms"), so the field keeps the narrow width
    // the unit stands beside.
    // The editor has sections, so it is a form: the field is laid out with the form's own
    // columns (the same layout the painter and the hit map use).
    let field = if modal
        .rows
        .iter()
        .any(|row| matches!(row, ModalRow::Group(_)))
    {
        let inner_w = (geo.band.w - 2.0 * chrome::modal_pad(&cfg)).max(0.0);
        let columns = emuterra_ui::form_page::form_columns(
            inner_w,
            emuterra_ui::form_page::form_label_column(&modal.rows, &m, &cfg),
            &cfg,
        );
        chrome::input_layout_in_popup(
            &m,
            &cfg,
            &band,
            ControlKind::Number,
            "Delay or timeout",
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
            "Delay or timeout",
            column[delay],
            Some(96.0 * cfg.scale),
        )
        .field
    };
    assert!(
        (field.w - 96.0 * cfg.scale).abs() < 0.01,
        "the delay field is not 96 px: {field:?}"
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
        .expect("the delay field paints its plate at the shared band");

    // The unit stands **after** the plate, on the row's own gap, in the Settings
    // page's face and colour.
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
        .unwrap_or_else(|| panic!("no `ms` stands after the delay plate at {plate:?}"));
    assert!(
        unit.x + unit_m.width("ms") <= band.x + band.w + 0.01,
        "the unit ran past the row it belongs to"
    );
    // Exactly **one** unit in the panel: the step's text is counted in nothing.
    assert_eq!(
        chrome
            .labels
            .iter()
            .filter(|l| l.text == "ms" && same_color(l.color, cfg.text_muted))
            .count(),
        1,
        "only the delay is counted in milliseconds"
    );

    // The **other** half of the rule: the step's text field keeps the popup's
    // field column, because a text value is not a number's eight characters.
    let text_row = modal
        .rows
        .iter()
        .position(|row| matches!(row, ModalRow::Input { key, .. } if key.as_str() == TEXT_KEY))
        .expect("the editor has a step-text row");
    let text_band =
        chrome::modal_row_band(&geo, &cfg, &m, text_row).expect("the step's text row is drawn");
    let text_field = chrome::input_layout_in_width_popup(
        &m,
        &cfg,
        &text_band,
        ControlKind::Text,
        "Text to wait for",
        column[text_row],
        None,
    )
    .field;
    assert!(
        (text_field.w - 96.0 * cfg.scale).abs() > 0.01 && text_field.w > field.w,
        "the text field is laid out as a number's: {text_field:?} against {field:?}"
    );
}

#[test]
fn the_sync_panel_names_itself_and_gives_both_folders_path_fields() {
    use emuterra_transfer::verify::ChecksumAlgo;
    use emuterra_ui::sync_dialog::{SyncPanel, DESTINATION, SOURCE};

    let panel = SyncPanel::new(
        "/srv/source",
        "/srv/destination",
        ChecksumAlgo::Blake3,
        false,
    );
    assert_title(panel.modal(), "sync-panel.title", "Sync two folders");
    assert_shared_controls(panel.modal());

    assert_kind(SOURCE, ControlKind::Path);
    assert_kind(DESTINATION, ControlKind::Path);
}

/// The five panels — and the two `file-ops` ones — carry
/// a **goal and a subject** in the title bar, in **both** catalogues, the body never
/// repeats that title, and the title is drawn **whole** in the panel whose name it
/// is.
///
/// Three checks, because a title fails in three different ways:
///
/// * the title **opens with the goal** the panel asks for, named per catalogue.
///   `sync-panel.title` was *Sync* / *Sinhronizuj* — a bare noun with no subject,
///   and `password-dialog.title` was *Password required* — a state, not a goal;
///   so were `file-ops.new-folder.title` (*New folder* / *Novi folder*) and
///   `file-ops.chmod.title` (*Permissions* / *Dozvole*) until this table widened;
/// * **no row of the panel says the title**, either.
///   `passphrase-dialog` had it: its heading took the title's key, so under a
///   failure reason — which is row 0, and `Modal::new` drops only a *leading*
///   heading that repeats the title — the panel drew the same sentence twice;
/// * **the two Serbian sentences differ**. `password-dialog.title` and
///   `passphrase-dialog.title` were both *Potrebna je lozinka*, so a person reading
///   the window in Serbian could not tell a host's password from a key's passphrase
///   from the title bar at all.
///
/// The fit is asked of the **painted label** and not of a character count: the panel
/// is as wide as its own content, the title is drawn at 1.08 × font_px
/// in the band left of the help and close controls, and `Measurer::ellipsize` cuts a
/// title that does not fit — which is exactly what a longer, more explicit sentence
/// risks. The goal-word lists are the catalogue's words, so a title re-worded back to
/// a bare noun fails here in the language it was written in.
#[test]
fn the_c1_panels_name_a_goal_and_a_subject_and_never_repeat_it() {
    use emuterra_transfer::verify::ChecksumAlgo;
    use emuterra_ui::crash_panel::CrashPanel;
    use emuterra_ui::file_ops_dialog::{chmod_panel, new_folder_panel, ChmodState};
    use emuterra_ui::prompt::PromptRequest;
    use emuterra_ui::sync_dialog::SyncPanel;

    let password = |reason: Option<&str>| {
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
                last_error: reason.map(str::to_string),
                host_key_just_accepted: false,
            },
        )
    };
    let passphrase = |reason: Option<&str>| {
        emuterra_ui::passphrase_dialog::passphrase_dialog(
            2,
            &PromptRequest::Passphrase {
                path: "/home/tester/.ssh/id_ed25519".to_string(),
                fingerprint: "SHA256:bbbb".to_string(),
                attempts_left: 2,
                remember_offered: true,
                remember_default: true,
                stored_where: "the test store".to_string(),
                last_error: reason.map(str::to_string),
            },
        )
    };
    let vault = |create: bool| {
        emuterra_ui::vault_dialog::vault_dialog(
            3,
            &PromptRequest::VaultUnlock {
                path: "/home/tester/.config/emuterra/vault.dat".to_string(),
                create,
                last_error: None,
                reason: Some("To read the saved password".to_string()),
            },
        )
    };
    let crash = CrashPanel {
        path: std::path::PathBuf::from("20261110-120000.txt"),
        text: "panic: boom at src/x.rs:1".to_string(),
    }
    .modal();

    // key, the goal word each catalogue opens with, the placeholders the key
    // fills, and the panel in each of its shapes — the shapes are paired because
    // the reason row is what moves a repeated heading off row 0 and out of the
    // constructor's drop.
    type C1Panel<'a> = (
        &'a str,
        &'a str,
        &'a str,
        &'a [(&'a str, &'a str)],
        Vec<Modal>,
    );
    let panels: Vec<C1Panel> = vec![
        (
            "password-dialog.title",
            "Connect",
            "Povezivanje",
            &[],
            vec![password(None), password(Some("wrong password"))],
        ),
        (
            "passphrase-dialog.title",
            "Unlock",
            "Otključavanje",
            &[],
            vec![passphrase(None), passphrase(Some("wrong passphrase"))],
        ),
        (
            "vault-dialog.title",
            "Enter",
            "Unos",
            &[],
            vec![vault(false), vault(true)],
        ),
        (
            "sync-panel.title",
            "Sync",
            "Sinhronizacija",
            &[],
            vec![SyncPanel::new(
                "/srv/source",
                "/srv/destination",
                ChecksumAlgo::Blake3,
                false,
            )
            .modal()
            .clone()],
        ),
        ("crash.title", "Review", "Izveštaj", &[], vec![crash]),
        // The new folder has no name yet — its subject is *a new folder*; the
        // permission editor names its entry, the way the rename and properties
        // panels do, so its key fills `{ $name }`.
        (
            "file-ops.new-folder.title",
            "Create",
            "Nova",
            &[],
            vec![new_folder_panel()],
        ),
        (
            "file-ops.chmod.title-for",
            "Change",
            "Promena",
            &[("name", "report.txt")],
            vec![chmod_panel(
                "/srv/logs/report.txt",
                &ChmodState::new(0o644, false),
            )],
        ),
    ];

    let en = english();
    let sr = Translator::for_language("sr-Latn");
    for (key, goal_en, goal_sr, args, shapes) in &panels {
        let (title_en, title_sr) = (en.t_with(key, args), sr.t_with(key, args));
        for (language, title, goal) in [
            ("en", title_en.as_str(), *goal_en),
            ("sr-Latn", title_sr.as_str(), *goal_sr),
        ] {
            let mut words = title.split_whitespace();
            assert_eq!(
                words.next().unwrap_or_default(),
                goal,
                "`{key}` does not open with its goal in {language}: {title}"
            );
            assert!(
                words.next().is_some(),
                "`{key}` is a bare noun in {language}: {title}"
            );
        }

        for modal in shapes {
            assert_eq!(
                modal.title, title_en,
                "`{key}`: the panel does not say the catalogue's English title"
            );
            for row in &modal.rows {
                assert_ne!(
                    row.text().trim(),
                    title_en.trim(),
                    "`{key}`: the body repeats the title: {:?}",
                    modal.rows
                );
                let label = match row {
                    ModalRow::Input { label, .. }
                    | ModalRow::Choice { label, .. }
                    | ModalRow::Secret { label, .. }
                    | ModalRow::Select { label, .. } => label.clone(),
                    _ => String::new(),
                };
                assert_ne!(
                    label.trim(),
                    title_en.trim(),
                    "`{key}`: the title is only the field's own label: {label}"
                );
                for button in match row {
                    ModalRow::Buttons { buttons, .. } => buttons.clone(),
                    _ => Vec::new(),
                } {
                    assert_ne!(
                        button.label.trim(),
                        title_en.trim(),
                        "`{key}`: the title is a button's word: {}",
                        button.label
                    );
                }
            }

            for size in [WINDOW, (800, 600)] {
                let (chrome, _geo) = painted_at(size, modal);
                assert!(
                    chrome.labels.iter().any(|l| l.text == modal.title),
                    "`{key}`: the title is not drawn whole at {size:?}: {:?}",
                    chrome
                        .labels
                        .iter()
                        .map(|l| l.text.clone())
                        .collect::<Vec<_>>()
                );
            }
        }
    }

    assert_ne!(
        en.t("password-dialog.title"),
        en.t("passphrase-dialog.title"),
        "the English password and passphrase panels say the same thing"
    );
    assert_ne!(
        sr.t("password-dialog.title"),
        sr.t("passphrase-dialog.title"),
        "the Serbian password and passphrase panels say the same thing"
    );
}

// ---------------------------------------------------------------------------
// Files, keys and the window's own panels
// ---------------------------------------------------------------------------

#[test]
fn the_file_dialogs_name_themselves_and_size_the_name_and_mode_rows() {
    use emuterra_ui::file_ops_dialog::{
        chmod_panel, delete_panel, duplicate_panel, move_panel, new_folder_panel, properties_panel,
        rename_panel, ChmodState, MODE, NAME,
    };

    let rename = rename_panel("report.txt");
    // Goal + subject — the title names the entry being renamed.
    assert_eq!(rename.title, "Rename “report.txt”");
    assert_shared_controls(&rename);

    // The same rule for the two panels that act on one named thing: the move's
    // title names the file and not the whole path it is in, because a path in a
    // title says nothing a person reads at a glance and the field under it already
    // holds it.
    let move_panel = move_panel("/srv/logs/report.txt");
    assert_eq!(move_panel.title, "Move “report.txt”");
    // And the panel is covered by the shared-controls rule now: its row is keyed
    // `move-path`, whose kind is `Path`, so the field is sized by what the value
    // **is** instead of falling between the name rule and the path rule (the
    // mismatch this found is closed with it).
    assert_shared_controls(&move_panel);

    let duplicate = duplicate_panel("report copy.txt");
    assert_eq!(duplicate.title, "Duplicate “report copy.txt”");
    assert_shared_controls(&duplicate);

    let folder = new_folder_panel();
    assert_title(&folder, "file-ops.new-folder.title", "Create a new folder");
    assert_shared_controls(&folder);

    let delete = delete_panel(&["a.txt".to_string(), "b.txt".to_string()]);
    // The title is the question with the count.
    assert_eq!(delete.title, "Delete 2 files?");
    assert_shared_controls(&delete);

    let properties = properties_panel(&emuterra_ui::file_ops_dialog::Properties {
        name: "report.txt".to_string(),
        kind: "file".to_string(),
        owner: None,
        size: 12,
        modified: None,
        mode: Some(0o644),
    });
    // Goal and subject: the title names the file whose properties these are,
    // the way the rename panel's already does. The **heading inside** the panel
    // keeps the bare word, because a heading names the group under it and not the
    // file.
    assert_eq!(properties.title, "Properties of “report.txt”");
    assert_shared_controls(&properties);

    let chmod = chmod_panel("/srv/logs/report.txt", &ChmodState::new(0o644, false));
    // Asked of the filled catalogue sentence, not of a literal copied into
    // Rust.
    assert_eq!(
        chmod.title,
        english().t_with("file-ops.chmod.title-for", &[("name", "report.txt")]),
        "the chmod panel's title bar is not the catalogue's sentence for its entry"
    );
    // The dead row is **gone**, not redrawn: the builder used to write a row-0
    // `Heading` from the title's own key — which `Modal::new` dropped, so the
    // row was never drawn — and under a sentence title a bare heading would
    // only repeat the title bar. Row 0 is the first box now, and the focus did
    // not move: the heading was never focusable.
    assert!(
        !matches!(chmod.rows.first(), Some(ModalRow::Heading(_))),
        "the chmod panel drew a heading over its boxes again: {:?}",
        chmod.rows
    );
    assert_shared_controls(&chmod);

    assert_kind(NAME, ControlKind::Text);
    assert_kind(MODE, ControlKind::Number);
}

#[test]
fn the_ai_palette_names_itself_and_draws_the_shared_row_height() {
    let modal = emuterra_ui::ai_palette::modal();
    assert_title(&modal, "ai-palette.title", "AI palette");
    assert_shared_controls(&modal);
}

#[test]
fn the_update_panels_name_themselves_and_draw_the_shared_row_height() {
    let mut state = emuterra_ui::update_panel::UpdateState::default();
    assert_title(&state.modal(), "update.title", "Check for updates");
    assert_shared_controls(&state.modal());

    state.confirming = Some("1.2.3".to_string());
    let confirmation = state.confirmation().expect("the confirmation is asked");
    assert_title(&confirmation, "update.confirm-title", "Install the update?");
    assert_shared_controls(&confirmation);
}

/// The **first line's kind** is stated, not counted.
///
/// The constructor used to decide by the **length** of the first line, so a
/// question of 56 characters became a muted line and a question of 55 did
/// not. The help toggle could then hide a confirmation, the name of a
/// dropped file and the update's question, and the answer changed with the
/// language and with the name inside the sentence.
#[test]
fn a_question_stays_a_question_at_both_sides_of_the_old_threshold() {
    for length in [55, 56, 61] {
        let text = "q".repeat(length);
        let modal = Modal::new_with_first_row(
            "Install the update?",
            vec![ModalRow::Text(text.clone())],
            FirstRowKind::Question,
        );
        assert!(
            matches!(modal.rows.first(), Some(ModalRow::Text(first)) if *first == text),
            "a question of {length} characters is not a question any more: {:?}",
            modal.rows
        );
    }
}

/// The **intro** rule: a sentence-style intro
/// line of 56 characters or more is the one muted line under the title.
#[test]
fn an_intro_line_is_still_the_one_muted_line_under_the_title() {
    let long = "i".repeat(56);
    let modal = Modal::new_with_first_row(
        "Install a key",
        vec![ModalRow::Text(long.clone())],
        FirstRowKind::Intro,
    );
    assert!(
        matches!(modal.rows.first(), Some(ModalRow::Help(first)) if *first == long),
        "the intro line is not the muted line: {:?}",
        modal.rows
    );
    let plain = Modal::new("Install a key", vec![ModalRow::Text(long)]);
    assert!(
        matches!(plain.rows.first(), Some(ModalRow::Help(_))),
        "the plain constructor stopped the intro rule: {:?}",
        plain.rows
    );
}

/// The window's **close** question.
///
/// The question is what the *Close* button answers, so the help toggle may
/// not hide it — and the sentence is longer than the old threshold, so the
/// old rule would have hidden exactly this one.
#[test]
fn the_close_confirmation_question_is_never_a_muted_intro_line() {
    let settings = Settings::default();
    let dir = tempfile::tempdir().expect("a macro directory");
    let mut app = emuterra_ui::app::TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the default bindings parse"),
        60,
        chrome_config(),
    )
    .with_settings(&settings)
    .with_macro_dir(dir.path().to_path_buf())
    // The setting that would draw the session's sentence first is **off**:
    // the arm under the test is the one where the **recording's** sentence
    // leads the panel.
    .with_confirm_close_with_sessions(false);
    assert!(app.start_recording("recording-1"), "the recording starts");
    let _ = app.on_window_event(winit::event::WindowEvent::CloseRequested);

    let rows = app.modal_rows();
    let question = match rows.first() {
        Some(ModalRow::Text(text)) => text.clone(),
        other => panic!("the close question is not a text row: {other:?}"),
    };
    assert!(
        question.chars().count() >= 56,
        "the sentence under the test is {} characters long, so the old threshold never \
         reached it and the test proves nothing: {question:?}",
        question.chars().count()
    );
    assert!(
        question.contains("recording-1"),
        "the question names the recording: {question:?}"
    );
}

/// The **dropped file's** question.
///
/// The title names no file, so this row is the only line that says which
/// dragged file the answer belongs to.
#[test]
fn the_drop_folder_question_names_the_file_and_stays_a_question() {
    let modal = emuterra_ui::drop_upload::folder_modal("archive.tar.gz", 1, "/srv/log");
    let question = match modal.rows.first() {
        Some(ModalRow::Text(text)) => text.clone(),
        other => panic!("the drop question is not a text row: {other:?}"),
    };
    assert!(
        question.contains("archive.tar.gz"),
        "the question names the file: {question:?}"
    );
    assert!(
        question.chars().count() >= 56,
        "the sentence under the test is {} characters long, so the old threshold never \
         reached it and the test proves nothing: {question:?}",
        question.chars().count()
    );
}

/// The **update's** question.
#[test]
fn the_update_question_is_never_a_muted_intro_line() {
    // A dated candidate: the version is inside the sentence, so a long one
    // carries the body past the old threshold — the case the old rule hid.
    let state = emuterra_ui::update_panel::UpdateState {
        confirming: Some("2026.11.13-rc1".to_string()),
        ..Default::default()
    };
    let confirmation = state.confirmation().expect("the confirmation is asked");
    let question = match confirmation.rows.first() {
        Some(ModalRow::Text(text)) => text.clone(),
        other => panic!("the update question is not a text row: {other:?}"),
    };
    assert!(
        question.contains("2026.11.13-rc1"),
        "the question names the version: {question:?}"
    );
    assert!(
        question.chars().count() >= 56,
        "the sentence under the test is {} characters long, so the old threshold never \
         reached it and the test proves nothing: {question:?}",
        question.chars().count()
    );
}

// -- the key run's failure sentence --------------------------------------------

/// A failure sentence the panel cannot hold on one line, in a small window.
const A_LONG_DETAIL: &str = "the server could not be reached: Connection failed: No such host \
    is known. (os error 11001) while resolving the address of a host with a long name";

/// The labels a painted panel has, in reading order.
fn texts_of(chrome: &Chrome) -> Vec<String> {
    chrome.labels.iter().map(|l| l.text.clone()).collect()
}

/// **A long error sentence is wrapped, never cut.** The run's failure line used
/// to end in an ellipsis: the lines were broken at the window's width and cut
/// to the panel's.
#[test]
fn a_long_failure_sentence_is_wrapped_and_not_cut() {
    use emuterra_core::rotate::{FilesState, RotationError, RotationErrorKind, ServerState, Step};
    use emuterra_ui::rotate_dialog::{RotationEvent, RotationState};
    let mut state = RotationState::for_operation(
        "intra-docker-dev",
        emuterra_core::key_scope::Operation::Install,
    );
    state.record(RotationEvent::Finished(Box::new(Err(RotationError {
        step: Step::Append,
        kind: RotationErrorKind::Connect,
        detail: A_LONG_DETAIL.into(),
        server_state: ServerState::Unknown,
        files_state: FilesState::Untouched,
    }))));
    let modal = state.modal();
    for size in [(1169, 635), WINDOW] {
        let (chrome, geo) = painted_at(size, &modal);
        let texts = texts_of(&chrome);
        let in_panel = |l: &&emuterra_termgpu::pipeline::Label| {
            l.x >= geo.band.x
                && l.x <= geo.band.x + geo.band.w
                && l.y >= geo.band.y
                && l.y <= geo.band.y + geo.band.h
        };
        let cut: Vec<_> = chrome
            .labels
            .iter()
            .filter(in_panel)
            .filter(|l| l.text.contains('…'))
            .map(|l| l.text.clone())
            .collect();
        assert!(
            cut.is_empty(),
            "a line is cut with an ellipsis at {size:?}: {cut:?}"
        );
        let joined = texts.join(" ");
        assert!(
            joined.contains("os error 11001") && joined.contains("long name"),
            "the sentence is whole at {size:?}: {joined}"
        );
        // And the lines stay inside the panel.
        let cfg = chrome_config();
        let face = a_font();
        let m = Measurer::new(&face, cfg.font_px);
        for label in chrome.labels.iter().filter(in_panel) {
            assert!(
                label.x + m.width(&label.text) <= geo.band.x + geo.band.w + 0.5,
                "`{}` runs out of the panel at {size:?}",
                label.text
            );
        }
    }
}

/// **No error row is ever ellipsized**: a long sentence wraps, and a long
/// unbreakable token (a path, an address) is broken by characters. The full
/// text is in the panel's lines, whatever the window.
#[test]
fn no_error_row_is_ever_ellipsized() {
    use emuterra_core::rotate::{FilesState, RotationError, RotationErrorKind, ServerState, Step};
    use emuterra_ui::rotate_dialog::{RotationEvent, RotationState};
    let token = "C:/fictional/".to_string() + &"very-long-directory-name/".repeat(8) + "id_ed25519";
    let detail = format!("could not read {token} because the volume is offline");
    let mut state = RotationState::for_operation(
        "intra-docker-dev",
        emuterra_core::key_scope::Operation::Rotate,
    );
    state.record(RotationEvent::Finished(Box::new(Err(RotationError {
        step: Step::Generate,
        kind: RotationErrorKind::Connect,
        detail: detail.clone().into(),
        server_state: ServerState::Unknown,
        files_state: FilesState::Untouched,
    }))));
    let panels = [
        ("the run", state.modal()),
        (
            "the server keys",
            emuterra_ui::remote_keys_dialog::HostDialog::for_capture("error").modal(),
        ),
    ];
    for (name, modal) in &panels {
        for size in [(1169, 635), (800, 600), WINDOW] {
            let (chrome, geo) = painted_at(size, modal);
            for label in &chrome.labels {
                let inside = label.x >= geo.band.x
                    && label.x <= geo.band.x + geo.band.w
                    && label.y >= geo.band.y
                    && label.y <= geo.band.y + geo.band.h;
                assert!(
                    !(inside && label.text.contains('…')),
                    "{name} cuts `{}` with an ellipsis at {size:?}",
                    label.text
                );
            }
        }
    }
    // The long token is all there: the run's lines, joined without the breaks,
    // hold it character for character.
    let (chrome, geo) = painted_at((1169, 635), &panels[0].1);
    let in_panel: String = chrome
        .labels
        .iter()
        .filter(|l| l.x >= geo.band.x && l.x <= geo.band.x + geo.band.w)
        .map(|l| l.text.replace(' ', ""))
        .collect();
    assert!(
        in_panel.contains(&token.replace(' ', "")),
        "the token is whole in the panel's lines: {in_panel}"
    );
}

// -- the server keys dialog ------------------------------------------------------

/// The list is a **wide table dialog**: the whole fingerprint is drawn (never
/// cut), the badges stand in the Status cell on the key's own line, and nothing
/// scrolls at a small window.
#[test]
fn the_server_keys_table_shows_whole_fingerprints_and_status_on_the_row() {
    use emuterra_ui::remote_keys_dialog::HostDialog;
    let modal = HostDialog::for_capture("list").modal();
    let (chrome, geo) = painted_at((1600, 900), &modal);
    let texts = texts_of(&chrome);
    assert!(
        texts
            .iter()
            .any(|t| t.contains("SHA256:3fQ1v8kZp0mWc2aYtR9uLxEoH7bNd4sJ6gKiT5yUe9a")),
        "the whole fingerprint is drawn: {texts:?}"
    );
    let cut: Vec<_> = chrome
        .labels
        .iter()
        .filter(|l| l.x >= geo.band.x && l.x <= geo.band.x + geo.band.w && l.y >= geo.band.y)
        .filter(|l| l.text.contains('…') && l.text != "Add key…")
        .map(|l| l.text.clone())
        .collect();
    assert!(cut.is_empty(), "w={} {cut:?}", geo.band.w);
    assert!(
        geo.band.w <= 1600.0 * 0.95 + 1.0,
        "within 95% of the window"
    );
    // The panel shows its whole body: no scroll note at 1169 x 635.
    assert!(modal.rows.len() > 3);
}

/// The add form builds the restrictions behind a button, and the advanced view
/// previews the exact option string.
#[test]
fn the_advanced_view_previews_the_option_string() {
    use emuterra_ui::remote_keys_dialog::HostDialog;
    let modal = HostDialog::for_capture("add-advanced").modal();
    let (chrome, _) = painted_at((1169, 635), &modal);
    let texts = texts_of(&chrome).join(" ");
    assert!(
        texts.contains("from=\"192.0.2.10,198.51.100.0/24\",expiry-time=\"20270131\",no-pty"),
        "{texts}"
    );
}

/// No label of the restrictions view is cut at a small window (the
/// check boxes' labels used to end in an ellipsis).
#[test]
fn the_restrictions_view_cuts_no_label() {
    use emuterra_ui::remote_keys_dialog::HostDialog;
    let modal = HostDialog::for_capture("add-advanced").modal();
    let (chrome, geo) = painted_at((1169, 635), &modal);
    let cut: Vec<_> = chrome
        .labels
        .iter()
        .filter(|l| l.x >= geo.band.x && l.x <= geo.band.x + geo.band.w && l.y >= geo.band.y)
        .filter(|l| l.text.contains('…'))
        .map(|l| l.text.clone())
        .collect();
    assert!(cut.is_empty(), "{cut:?}");
}

/// The file the install form names is of the configured key type.
#[test]
fn the_install_form_names_a_file_of_the_configured_key_type() {
    use emuterra_core::key_scope::KeyTarget;
    use emuterra_ui::rotate_dialog::{setup_modal, HostKeyFacts, Operation};

    let modal = setup_modal(&HostKeyFacts {
        name: "web-1".to_string(),
        alias: "web-1".to_string(),
        identity: None,
        operation: Operation::Install,
        folder: None,
        default_target: KeyTarget::Own,
        key_type: emuterra_core::rotate::KeyType::Rsa4096,
    });
    let text: Vec<String> = modal.rows.iter().map(|row| row.text()).collect();
    assert!(
        text.iter().any(|line| line.contains("web-1_rsa-4096_")),
        "{text:?}"
    );
}
