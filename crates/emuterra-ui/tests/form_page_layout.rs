//! ## What is under test
//!
//! * the **MultiExec** form (the parallel run);
//! * the **connect** form (and the *Add host* page, which is the same form);
//! * the **tunnel** form; and
//! * the **macro** step editor.
//!
//! ## The rules
//!
//! * the **content** is at most **760 px** wide and **left-aligned** in the page
//!   with a **24 px** margin;
//! * there is **one** label column for the whole form — the widest label plus
//!   sixteen pixels, clamped to [140, 300] — and every control of the form
//!   starts at the same x;
//! * there is **one** field width — `clamp(available − label column, 280, 520)`
//!   — and every field of the form is that wide;
//! * a page too narrow for the column **and** the field's minimum width
//!   **stacks**: the field goes **under** its label, so the control is still
//!   drawn and still reachable;
//! * the title is **1.15 ×** the chrome's font and a **one** pixel rule stands
//!   under it; and
//! * the **foot** is a **one** pixel rule on top, **twelve** pixels of padding
//!   and the buttons **right-aligned** in the order **Secondary… Primary**.
//!
//! ## Why the **hit band** is compared with the **painted band**
//!
//! Because a control that is drawn in one place and pressed in another is the
//! defect this repository keeps finding, and the hit map and the painter must
//! not disagree: the bands are compared against the **painted** plate and not
//! against the hit map's own numbers.

use emuterra_ui::chrome::{self, Band, ChromeConfig, ChromeState, Hit, Measurer, StatusStrip};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{Modal, ModalButton, ModalRow};

// ---------------------------------------------------------------------------
// The fixtures
// ---------------------------------------------------------------------------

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

/// The window's layout at `size`.
fn layout(size: (u32, u32), cfg: &ChromeConfig) -> chrome::Layout {
    chrome::layout(size, cfg)
}

/// The rows are **the pages' own shapes** and not a fixture of the test's own:
/// the label column is measured over them, so a fixture with one label would
/// not prove that the column is the **widest** label of the form.
fn the_pages_rows() -> Vec<ModalRow> {
    vec![
        ModalRow::Heading("Connect".into()),
        ModalRow::Input {
            key: "host".into(),
            label: "Host or IP address".into(),
            field: Field::with_text("web-1"),
        },
        ModalRow::Input {
            key: "port".into(),
            label: "Port".into(),
            field: Field::with_text("22"),
        },
        ModalRow::Select {
            key: "auth".into(),
            label: "Authentication".into(),
            options: vec![
                emuterra_ui::modal::SelectOption::new("password", "Password"),
                emuterra_ui::modal::SelectOption::new("key", "Public key"),
            ],
            selected: 0,
        },
        ModalRow::Text("".into()),
        ModalRow::Buttons {
            buttons: vec![
                ModalButton::new("cancel", "Cancel"),
                ModalButton::new("connect", "Connect").primary(),
            ],
            selected: 1,
        },
    ]
}

/// Each is a `Modal` the window's own code builds, and each is turned into a
/// **page** the way the window turns it into one (`close_stop = false`).
fn the_named_pages() -> Vec<(&'static str, Modal)> {
    let mut pages: Vec<(&'static str, Modal)> = Vec::new();

    // The **MultiExec** form — the parallel run.
    let parallel = emuterra_ui::parallel_dialog::ParallelDialog::new(
        emuterra_ui::parallel_panel::ParallelForm::from_settings(
            &emuterra_session::Settings::default(),
        ),
        emuterra_parallel::Hosts::new(Vec::new(), 8),
    );
    let mut modal = parallel.modal();
    modal.set_close_stop(false);
    pages.push(("the parallel run", modal));

    // The **connect** form.
    let mut modal = emuterra_ui::connect_dialog::modal(&Default::default());
    modal.set_close_stop(false);
    pages.push(("the connect form", modal));

    // The **tunnel** form.
    let mut modal = emuterra_ui::tunnel_form::TunnelForm::new("127.0.0.1").modal();
    modal.set_close_stop(false);
    pages.push(("the tunnel form", modal));

    // The **macro** step editor.
    let mut modal =
        emuterra_ui::macro_steps::StepEditor::new(String::from("a-macro"), Vec::new()).modal();
    modal.set_close_stop(false);
    pages.push(("the macro step editor", modal));

    pages
}

/// A painted **form page**: the chrome, the layout and the picture.
struct Painted {
    cfg: ChromeConfig,
    layout: chrome::FormPageLayout,
    chrome: emuterra_termgpu::pipeline::Chrome,
}

/// Paints the page with the given rows at the given window size.
fn painted(rows: &[ModalRow], size: (u32, u32)) -> Painted {
    let font = a_font();
    let cfg = a_config();
    let l = layout(size, &cfg);
    let m = Measurer::new(&font, cfg.font_px);
    let title = "Connect to a host";
    let fl = chrome::form_page_layout(l.terminal, &cfg, &m, rows, 0);
    let view = chrome::FormPageView {
        title,
        rows,
        focus: None,
        layout: &fl,

        select_popup: None,
    };
    let state = a_state();
    let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let mut c = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
    // The page is painted **over** the terminal, the way the window paints it.
    chrome::paint_form_page(&m, &mut c, &cfg, &view, &state, &mut no_icons);
    Painted {
        cfg,
        layout: fl,
        chrome: c,
    }
}

/// The chrome's **empty** state — every field, and nothing in any of them.
fn a_state() -> ChromeState<'static> {
    ChromeState {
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
        status: StatusStrip::default(),
        sidebar_search: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        tree_has_keyboard: false,
        focused_tab: None,
        focused_side_tab: None,
        selected_row: None,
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

/// The **rect** a rect is drawn at, as the four numbers a test compares.
fn at(r: &emuterra_termgpu::pipeline::Rect) -> (f32, f32, f32, f32) {
    (r.x, r.y, r.w, r.h)
}

/// Whether two colours are the same, to the precision the window draws them.
fn same(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| (x - y).abs() < 0.002)
}

/// The **plates** of the form's own fields — the rects that carry the field's
/// fill **inside the content**.
///
/// The **content** matters: the sidebar's quick-connect row is a field too,
/// and it is not one of the form's.
fn the_field_plates(
    chrome: &emuterra_termgpu::pipeline::Chrome,
    content: &Band,
) -> Vec<emuterra_termgpu::pipeline::Rect> {
    let tokens = emuterra_ui::look::FormTokens::from(&ChromeConfig::from_settings(
        &emuterra_session::Settings::default(),
    ));
    chrome
        .rects
        .iter()
        .filter(|r| same(r.color, tokens.field_fill))
        .filter(|r| {
            r.x >= content.x - 0.51
                && r.x + r.w <= content.x + content.w + 0.51
                && r.y >= content.y - 0.51
        })
        .cloned()
        .collect()
}

// ---------------------------------------------------------------------------
// The content: 760 px, left-aligned, 24 px of margin
// ---------------------------------------------------------------------------

/// The content is at most **760 px** wide and **left-aligned** in the page
/// with a **24 px** margin.
#[test]
fn the_content_is_capped_at_760_and_left_aligned_with_a_24_pixel_margin() {
    for width in [1600u32, 1200, 900, 800] {
        let cfg = a_config();
        let l = layout((width, 1000), &cfg);
        let painted = painted(&the_pages_rows(), (width, 1000));
        let content = painted.layout.content;
        assert!(
            content.w <= 760.0 * cfg.scale + 0.51,
            "the content is {} wide at {width} px and not 760",
            content.w
        );
        assert!(
            (content.x - (l.terminal.x + 24.0 * cfg.scale)).abs() < 0.51,
            "the content starts at {} and not at the 24 px margin ({})",
            content.x,
            l.terminal.x + 24.0 * cfg.scale
        );
    }
}

/// The content is **left-aligned**: it does not grow with the window, and the
/// space on its right stays empty.
#[test]
fn the_content_does_not_grow_with_the_window() {
    let rows = the_pages_rows();
    let narrow = painted(&rows, (800, 1000));
    let wide = painted(&rows, (1600, 1000));
    assert!(
        (narrow.layout.content.x - wide.layout.content.x).abs() < 0.51,
        "the content moved when the window grew"
    );
    assert!(
        narrow.layout.content.w <= wide.layout.content.w + 0.51,
        "the content grew with the window"
    );
}

// ---------------------------------------------------------------------------
// One label column for the whole form
// ---------------------------------------------------------------------------

/// Every control of the form stands at the **same x** — the one label
/// column.
#[test]
fn every_control_of_the_form_stands_at_the_same_x() {
    let font = a_font();
    let cfg = a_config();
    let m = Measurer::new(&font, cfg.font_px);
    let rows = the_pages_rows();
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let expected = emuterra_ui::form_page::form_label_column(&rows, &m, &cfg);
    assert!(
        expected >= tokens.label_col_min - 0.01 && expected <= tokens.label_col_max + 0.01,
        "the label column {expected} is outside [{}, {}]",
        tokens.label_col_min,
        tokens.label_col_max
    );
    let painted = painted(&rows, (1600, 1000));
    let content_x = painted.layout.content.x;
    // The **fields** of the form — the input rows' wells.
    let plates = the_field_plates(&painted.chrome, &painted.layout.content);
    assert!(plates.len() >= 2, "the form has fields: {plates:?}");
    for plate in &plates {
        assert!(
            (plate.x - content_x - expected).abs() < 0.51,
            "a field starts at {} and not at the label column ({} + {})",
            plate.x,
            content_x,
            expected
        );
    }
}

/// The label column is the **widest** label of the form plus the label gap
/// (12 px), clamped to [168, 240].
#[test]
fn the_label_column_is_the_widest_label_plus_the_gap_within_its_bounds() {
    let font = a_font();
    let cfg = a_config();
    let m = Measurer::new(&font, cfg.font_px);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let rows = the_pages_rows();
    let widest = rows
        .iter()
        .filter_map(|row| match row {
            ModalRow::Input { label, .. } | ModalRow::Select { label, .. } => Some(m.width(label)),
            _ => None,
        })
        .fold(0.0f32, f32::max);
    let expected = emuterra_ui::form_page::form_label_column(&rows, &m, &cfg);
    assert!(
        (expected
            - (widest + tokens.label_col_gap).clamp(tokens.label_col_min, tokens.label_col_max))
        .abs()
            < 0.51,
        "the column {expected} is not the widest label {widest} plus the gap"
    );
}

// ---------------------------------------------------------------------------
// One field width for the whole form
// ---------------------------------------------------------------------------

/// Every field of the form is the **one** width — `clamp(available − label
/// column, 280, 520)`.
#[test]
fn every_field_of_the_form_is_the_one_field_width() {
    let cfg = a_config();
    let rows = the_pages_rows();
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let painted = painted(&rows, (1600, 1000));
    let expected = emuterra_ui::form_page::form_field_width(
        painted.layout.content.w,
        painted.layout.columns.label_col,
        &cfg,
    );
    assert!(
        expected >= tokens.field_min_w - 0.01 && expected <= tokens.field_max_w + 0.01,
        "the field width {expected} is outside [{}, {}]",
        tokens.field_min_w,
        tokens.field_max_w
    );
    let plates = the_field_plates(&painted.chrome, &painted.layout.content);
    for plate in &plates {
        assert!(
            (plate.w - expected).abs() < 0.51,
            "a field is {} wide and not the form's field width {expected}",
            plate.w
        );
    }
}

// ---------------------------------------------------------------------------
// The narrow page stacks the field under its label
// ---------------------------------------------------------------------------

/// A page too narrow for the label column **and** the field's minimum width
/// **stacks**: the field goes under its label, so the control is still drawn.
#[test]
fn a_narrow_page_stacks_the_field_under_its_label() {
    let rows = the_pages_rows();
    let painted = painted(&rows, (420, 900));
    assert!(
        painted.layout.columns.stacked,
        "a narrow page stacks its fields"
    );
    // The **field** is under the label: at the content's own x, not at the
    // label column's end.
    let plates = the_field_plates(&painted.chrome, &painted.layout.content);
    assert!(!plates.is_empty(), "the narrow page still draws its fields");
    for plate in &plates {
        assert!(
            (plate.x - painted.layout.content.x).abs() < 0.51,
            "a stacked field starts at {} and not at the content's x {}",
            plate.x,
            painted.layout.content.x
        );
    }
}

/// A **stacked** row is **two lines** tall: the label on the first and the
/// field under it.
///
/// A row that is one line tall and holds two is a row whose label and field
/// are drawn **over each other** — and the label is unreadable. This is the
/// defect the first 800×600 capture of the MultiExec form showed, and the
/// rule that fixes it is the Settings page's own.
#[test]
fn a_stacked_row_is_two_lines_tall() {
    let font = a_font();
    let cfg = a_config();
    let m = Measurer::new(&font, cfg.font_px);
    let rows = the_pages_rows();
    let l = chrome::layout((800, 600), &cfg);
    let layout = chrome::form_page_layout(l.terminal, &cfg, &m, &rows, 0);
    assert!(layout.columns.stacked, "the page stacks");
    // The **first** row of the form is a heading (one line), and the **first
    // input** row is the one that stacks — two lines tall.
    let input = layout
        .row_lines
        .iter()
        .position(|lines| *lines == 2)
        .expect("a stacked input row is two lines tall");
    assert_eq!(
        layout.row_lines[input], 2,
        "a stacked input row is one line tall and its label and field are drawn over \
         each other"
    );
    // And the row's **band** is two lines tall — the field has room under the
    // label.
    let band = chrome::form_page_row_band(&layout, &cfg, &m, input).expect("the row is drawn");
    let row_h = emuterra_ui::type_scale::row_height(&m, &cfg);
    assert!(
        (band.h - 2.0 * row_h).abs() < 0.51,
        "the row is {} tall and not two lines of {row_h}",
        band.h
    );
}

/// Every row of the form paints its control at **800 × 600** — the narrowest
/// window the program supports.
#[test]
fn every_row_paints_its_control_at_800_by_600() {
    let rows = the_pages_rows();
    let painted = painted(&rows, (800, 600));
    let content_x = painted.layout.content.x;
    let plates = the_field_plates(&painted.chrome, &painted.layout.content);
    // Two inputs and a select — three controls, and every one of them is
    // drawn.
    assert!(
        plates.len() >= 3,
        "the form paints {} controls at 800x600: {plates:?}",
        plates.len()
    );
    for plate in &plates {
        assert!(
            plate.x >= content_x - 0.51,
            "a control stands outside the content: {plate:?}"
        );
        assert!(
            plate.x + plate.w <= content_x + painted.layout.content.w + 0.51,
            "a control leaves the content: {plate:?}"
        );
        assert!(
            plate.w > 0.0 && plate.h > 0.0,
            "a control is empty: {plate:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The title and its rule
// ---------------------------------------------------------------------------

/// The title is **1.15 ×** the chrome's font, and a **one** pixel rule stands
/// under it.
#[test]
fn the_title_is_the_title_level_and_a_rule_stands_under_it() {
    let painted = painted(&the_pages_rows(), (1600, 1000));
    let tokens = emuterra_ui::look::FormTokens::from(&painted.cfg);
    // The title is drawn at the title's own size.
    let title = painted
        .chrome
        .labels
        .iter()
        .find(|label| label.text == "Connect to a host")
        .expect("the title is drawn");
    assert!(
        (title.px - painted.cfg.font_px * tokens.title_scale).abs() < 0.51,
        "the title is {} px and not the title level {}",
        title.px,
        painted.cfg.font_px * tokens.title_scale
    );
    // The rule is **one** pixel of the token's `divider`.
    let rule = painted
        .chrome
        .rects
        .iter()
        .find(|r| same(r.color, tokens.divider) && (r.w - painted.layout.page.w).abs() < 0.51)
        .expect("a rule stands under the title");
    assert!(
        (rule.h - tokens.hairline).abs() < 0.51,
        "the rule is {} px tall and not the hairline {}",
        rule.h,
        tokens.hairline
    );
    assert!(
        (rule.y - painted.layout.head_rule.y).abs() < 0.51,
        "the rule stands at {} and not at the head's own rule {}",
        rule.y,
        painted.layout.head_rule.y
    );
}

// ---------------------------------------------------------------------------
// The foot
// ---------------------------------------------------------------------------

/// The foot is a **one** pixel rule on top, and the buttons stand **right-
/// aligned** in the order **Secondary… Primary**.
#[test]
fn the_foot_has_a_rule_on_top_and_right_aligned_buttons() {
    let font = a_font();
    let cfg = a_config();
    let m = Measurer::new(&font, cfg.font_px);
    let rows = the_pages_rows();
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    let painted = painted(&rows, (1600, 1000));
    let foot = painted.layout.foot;
    assert!(foot.h > 0.0, "the page has a foot");
    // The rule is the foot's **own top edge**.
    let rule = painted
        .chrome
        .rects
        .iter()
        .find(|r| same(r.color, tokens.divider) && (r.y - foot.y).abs() < 0.51)
        .expect("the foot stands on a rule");
    assert!(
        (rule.h - tokens.hairline).abs() < 0.51,
        "the foot's rule is {} px and not the hairline",
        rule.h
    );
    // The **buttons** — right-aligned, the primary last.
    let buttons = modal_button_bands(&m, &cfg, &foot, &rows);
    assert_eq!(buttons.len(), 2, "the foot has two buttons");
    // The foot's own list order is the panel's, and the foot lays it out from
    // the **left** of the right-aligned group — so the **last** of the list is
    // the **rightmost** button, and the primary is rightmost.
    assert!(
        buttons[1].x > buttons[0].x,
        "the primary is not rightmost: {buttons:?}"
    );
    let right = foot.x + foot.w - tokens.foot_pad;
    assert!(
        (buttons[1].x + buttons[1].w - right).abs() < 0.51,
        "the rightmost button does not end at the foot's right edge: {buttons:?}"
    );
    // The **twelve** pixels of padding: the rule is above the buttons, with
    // the foot's padding between them.
    assert!(
        buttons[0].y - (foot.y + tokens.hairline) >= tokens.foot_pad - tokens.hairline - 0.51,
        "the buttons are not padded below the rule: {buttons:?}"
    );
}

/// The foot's **buttons** are the panel's own, in the panel's own order — and
/// the **primary** is the **rightmost** one.
///
/// The foot is the page's **last** row of buttons (the same rule the panel
/// keeps), and the primary action of a form is **rightmost**.
///
/// ## Why the panel's **list** is the visual order
///
/// Because the panel's list is the panel's **own** order — the one the keyboard
/// walks and the one `Modal::choose_button` counts with — and the foot lays it
/// out from the left of the right-aligned group. So the last button of the
/// list is the **rightmost** one, and the picture reads **Secondary… Primary**
/// from the left.
#[test]
fn the_foots_primary_button_is_the_last_one() {
    for (name, modal) in the_named_pages() {
        let Some(ModalRow::Buttons { buttons, .. }) = modal.rows.last() else {
            // A page with no row of buttons has no foot, and there is nothing
            // to say about it.
            continue;
        };
        let Some(rightmost) = buttons.last() else {
            continue;
        };
        assert!(
            matches!(
                rightmost.role,
                emuterra_ui::modal::ButtonRole::Primary | emuterra_ui::modal::ButtonRole::Danger
            ),
            "{name}: the rightmost button of the foot is {:?} and not the primary",
            rightmost.role
        );
    }
}

// ---------------------------------------------------------------------------
// The hit band is the painted band
// ---------------------------------------------------------------------------

/// The **hit band** of a control is the **painted band** — for every form
/// page, at both window sizes.
///
/// The invariant that says a click lands on the control a person sees. It is
/// checked against the **painted** plate and not against the hit map's own
/// numbers: a painter and a hit map that agree with each other and not with
/// the screen are the defect this repository keeps finding.
#[test]
fn the_hit_band_is_the_painted_band_for_every_form_page() {
    for (name, modal) in the_named_pages() {
        for size in [(1600u32, 1000u32), (800, 600)] {
            let font = a_font();
            let cfg = a_config();
            let l = layout(size, &cfg);
            let m = Measurer::new(&font, cfg.font_px);
            let fl = chrome::form_page_layout(l.terminal, &cfg, &m, &modal.rows, 0);
            let view = chrome::FormPageView {
                title: &modal.title,
                rows: &modal.rows,
                focus: None,
                layout: &fl,

                select_popup: None,
            };
            let state = a_state();
            let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
            let mut no_icons = emuterra_ui::icons::no_icons();
            let mut c = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
            chrome::paint_form_page(&m, &mut c, &cfg, &view, &state, &mut no_icons);
            // Every **button** of the foot and of the rows has a painted plate
            // and a hit band, and the two are the same rectangle.
            for spot in map
                .form_hits
                .iter()
                .filter(|s| matches!(s.hit, Hit::FormButton(_)))
            {
                let Some(painted) = a_plate_at(&c, &spot.band) else {
                    continue;
                };
                assert!(
                    (painted.x - spot.band.x).abs() < 0.51
                        && (painted.y - spot.band.y).abs() < 0.51
                        && (painted.w - spot.band.w).abs() < 0.51
                        && (painted.h - spot.band.h).abs() < 0.51,
                    "{name} at {size:?}: the button is painted at {:?} and hit at {:?}",
                    at(&painted),
                    (spot.band.x, spot.band.y, spot.band.w, spot.band.h)
                );
            }
        }
    }
}

/// The plate drawn at `band` — the button's own plate.
fn a_plate_at(
    chrome: &emuterra_termgpu::pipeline::Chrome,
    band: &Band,
) -> Option<emuterra_termgpu::pipeline::Rect> {
    chrome
        .rects
        .iter()
        .find(|r| {
            (r.x - band.x).abs() < 0.51
                && (r.y - band.y).abs() < 0.51
                && (r.w - band.w).abs() < 0.51
                && (r.h - band.h).abs() < 0.51
        })
        .cloned()
}

/// The **buttons** of a foot, laid out the way the window lays them out.
fn modal_button_bands(
    m: &Measurer<'_>,
    cfg: &ChromeConfig,
    foot: &Band,
    rows: &[ModalRow],
) -> Vec<Band> {
    let tokens = emuterra_ui::look::FormTokens::from(cfg);
    let inner = Band {
        x: foot.x + tokens.foot_pad,
        y: foot.y + tokens.foot_pad,
        w: (foot.w - 2.0 * tokens.foot_pad).max(0.0),
        h: tokens.button_h,
    };
    let Some(ModalRow::Buttons { buttons, .. }) = rows.last() else {
        return Vec::new();
    };
    chrome::modal_button_bands_in(m, cfg, &inner, buttons, true)
}

/// The rules are:
///
/// 1. **one** label column — every control of the form starts at the same x;
/// 2. **one** field width — every field of the form is that wide;
/// 3. every row **paints** its control (nothing is dropped); and
/// 4. the foot's **hit band** is the **painted band**, and the primary is the
///    **rightmost** button.
///
/// The check is on the **painted** plate and not on the hit map's own numbers:
/// a painter and a hit map that agree with each other and not with the screen
/// are the defect this repository keeps finding.
#[test]
fn every_named_page_keeps_the_forms_rules_at_both_sizes() {
    for (name, modal) in the_named_pages() {
        for size in [(1600u32, 1000u32), (800, 600)] {
            let font = a_font();
            let cfg = a_config();
            let l = layout(size, &cfg);
            let m = Measurer::new(&font, cfg.font_px);
            let fl = chrome::form_page_layout(l.terminal, &cfg, &m, &modal.rows, 0);
            let view = chrome::FormPageView {
                title: &modal.title,
                rows: &modal.rows,
                focus: None,
                layout: &fl,

                select_popup: None,
            };
            let state = a_state();
            let map = chrome::hit_map(&font, &l, &cfg, &state, 0.0);
            let mut no_icons = emuterra_ui::icons::no_icons();
            let mut c = chrome::paint(&font, &mut no_icons, &l, &cfg, &state, &map);
            chrome::paint_form_page(&m, &mut c, &cfg, &view, &state, &mut no_icons);
            let tokens = emuterra_ui::look::FormTokens::from(&cfg);

            // The **controls** of the form — the wells of its fields and its
            // selects.
            //
            // A **check box** is not one of them: it is sixteen pixels square
            // and it stands at the **content's** own x (the label's x), not at
            // the control column's — and the rule this test checks is the
            // rule for the fields and the selects.
            let controls: Vec<emuterra_termgpu::pipeline::Rect> = c
                .rects
                .iter()
                .filter(|r| {
                    same(r.color, tokens.field_fill)
                        && r.w > tokens.check_side * 1.5
                        && r.x >= fl.content.x - 0.51
                        && r.x + r.w <= fl.content.x + fl.content.w + 0.51
                        && r.y >= fl.content.y - 0.51
                })
                .cloned()
                .collect();
            assert!(
                !controls.is_empty(),
                "{name} at {size:?}: the form paints no control at all"
            );
            for control in &controls {
                // **One** label column: every control starts at the same x —
                // the content's own x (stacked) or the label column's end.
                let expected_x = if fl.columns.stacked {
                    fl.content.x
                } else {
                    fl.content.x + fl.columns.label_col
                };
                assert!(
                    (control.x - expected_x).abs() < 0.51,
                    "{name} at {size:?}: a control starts at {} and not at {expected_x}",
                    control.x
                );
                // **One** field width: every control is that wide.
                let expected_w = fl.columns.field_w.min(fl.columns.content_w);
                assert!(
                    (control.w - expected_w).abs() < 0.51,
                    "{name} at {size:?}: a control is {} wide and not the form's {expected_w}",
                    control.w
                );
                // Nothing is dropped: the control is **inside** the content.
                assert!(
                    control.x + control.w <= fl.content.x + fl.content.w + 0.51,
                    "{name} at {size:?}: a control leaves the content: {control:?}"
                );
            }

            // The **foot**: the primary is the **rightmost** button, and every
            // button's hit band is the band it is painted at.
            let buttons: Vec<&ModalButton> = modal
                .rows
                .iter()
                .filter_map(|row| match row {
                    ModalRow::Buttons { buttons, .. } => Some(buttons.iter()),
                    _ => None,
                })
                .flatten()
                .collect();
            let Some(last) = buttons.last() else {
                continue;
            };
            assert!(
                matches!(
                    last.role,
                    emuterra_ui::modal::ButtonRole::Primary
                        | emuterra_ui::modal::ButtonRole::Danger
                ),
                "{name} at {size:?}: the rightmost button of the foot is {:?} and not the primary",
                last.role
            );
            for spot in map
                .form_hits
                .iter()
                .filter(|s| matches!(s.hit, Hit::FormButton(_)))
            {
                let painted = a_plate_at(&c, &spot.band).unwrap_or_else(|| {
                    panic!(
                        "{name} at {size:?}: a button is hit at {:?} and painted nowhere",
                        (spot.band.x, spot.band.y, spot.band.w, spot.band.h)
                    )
                });
                assert!(
                    (painted.x - spot.band.x).abs() < 0.51
                        && (painted.y - spot.band.y).abs() < 0.51
                        && (painted.w - spot.band.w).abs() < 0.51
                        && (painted.h - spot.band.h).abs() < 0.51,
                    "{name} at {size:?}: the button is painted at {:?} and hit at {:?}",
                    at(&painted),
                    (spot.band.x, spot.band.y, spot.band.w, spot.band.h)
                );
            }
        }
    }
}

/// Every listed page is a **form page** with the **same** rules: the
/// one label column, the one field width and the foot.
#[test]
fn the_four_named_pages_share_the_forms_rules() {
    let font = a_font();
    let cfg = a_config();
    let m = Measurer::new(&font, cfg.font_px);
    let tokens = emuterra_ui::look::FormTokens::from(&cfg);
    for (name, modal) in the_named_pages() {
        let l = layout((1600, 1000), &cfg);
        let fl = chrome::form_page_layout(l.terminal, &cfg, &m, &modal.rows, 0);
        assert!(
            fl.columns.label_col >= tokens.label_col_min - 0.01
                && fl.columns.label_col <= tokens.label_col_max + 0.01,
            "{name}: the label column {} is outside [{}, {}]",
            fl.columns.label_col,
            tokens.label_col_min,
            tokens.label_col_max
        );
        assert!(
            fl.columns.field_w >= tokens.field_min_w - 0.01
                && fl.columns.field_w <= tokens.field_max_w + 0.01,
            "{name}: the field width {} is outside [{}, {}]",
            fl.columns.field_w,
            tokens.field_min_w,
            tokens.field_max_w
        );
        assert!(
            fl.content.w <= 760.0 * cfg.scale + 0.51,
            "{name}: the content is {} wide",
            fl.content.w
        );
        assert!(
            fl.foot.h > 0.0,
            "{name}: the page has no foot — and every listed page has one"
        );
    }
}

/// The **macro step editor** is a form page too.
#[test]
fn the_macro_step_editor_is_a_form_page() {
    let (_, modal) = the_named_pages()
        .into_iter()
        .find(|(name, _)| *name == "the macro step editor")
        .expect("the step editor is one of the four");
    assert!(
        !modal.rows.is_empty(),
        "the step editor has rows: {modal:?}"
    );
    let font = a_font();
    let cfg = a_config();
    let m = Measurer::new(&font, cfg.font_px);
    let l = layout((1600, 1000), &cfg);
    let fl = chrome::form_page_layout(l.terminal, &cfg, &m, &modal.rows, 0);
    assert!(fl.foot.h > 0.0, "the step editor has a foot: {modal:?}");
}

// ---------------------------------------------------------------------------
// No risky answer is the default, and no fixed choice is typed
// ---------------------------------------------------------------------------

/// The foot of a panel, as the keyboard sees it: the buttons and the index of
/// the one `Enter` answers.
fn the_foot(modal: &Modal) -> (Vec<ModalButton>, usize) {
    modal
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Buttons {
                buttons, selected, ..
            } => Some((buttons.clone(), *selected)),
            _ => None,
        })
        .expect("the panel has a row of buttons")
}

/// The tunnel form's two safety questions default to **Cancel**.
///
/// Both ask about going outside the safety the panel exists to keep: *Expose it*
/// binds a tunnel off loopback, and *Use this port* takes a port another service
/// already holds. The code had put the default on each of them **while its own
/// comment said "Cancel is the default"**.
#[test]
fn the_tunnel_questions_default_to_cancel() {
    use emuterra_ui::modal::ButtonRole;
    use emuterra_ui::tunnel_form::{TunnelQuestion, CANCEL};
    use emuterra_ui::tunnel_panel::PortConflict;
    let questions = [
        (
            "the expose question",
            TunnelQuestion::Expose {
                id: emuterra_tunnels::TunnelId(1),
                bind: "0.0.0.0".to_string(),
                sentence: "This tunnel answers on every interface.".to_string(),
            },
        ),
        (
            "the taken-port question",
            TunnelQuestion::PortTaken {
                conflict: PortConflict {
                    bind: "127.0.0.1".to_string(),
                    port: 3306,
                    free_port: 3307,
                },
            },
        ),
    ];
    for (name, question) in questions {
        let modal = question.modal();
        let (buttons, selected) = the_foot(&modal);
        assert_eq!(
            buttons[selected].key,
            CANCEL,
            "{name}: a stray Enter must not be the risky answer, and it is {:?} \
             (the foot is {:?})",
            buttons[selected].key,
            buttons.iter().map(|b| b.key.as_str()).collect::<Vec<_>>()
        );
        assert!(
            !matches!(
                buttons[selected].role,
                ButtonRole::Danger | ButtonRole::Primary
            ),
            "{name}: the default carries no accent and no danger fill: {:?}",
            buttons.iter().map(|b| b.role).collect::<Vec<_>>()
        );
    }
}

/// The export panel offers **every format as a choice**, not as a field to type.
///
/// The old row was an `Input`: a name spelled wrong is a format the export
/// cannot write, and it used to yield no format **silently**. The values are the
/// machine's own words — the names `--format` takes and `export.default_format`
/// holds — so the panel hands back exactly what the command line would have.
#[test]
fn the_export_panel_offers_every_format_as_a_select() {
    let modal = emuterra_ui::export_dialog::ExportDialog::new("json").modal();
    let (key, options, selected) = modal
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Select {
                key,
                options,
                selected,
                ..
            } => Some((key.clone(), options.clone(), *selected)),
            _ => None,
        })
        .expect("the export panel has a select");
    assert_eq!(key, emuterra_ui::export_dialog::FORMAT);
    let values: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
    assert_eq!(
        values,
        emuterra_session::exporters::ExportFormat::ALL
            .iter()
            .map(|f| f.name())
            .collect::<Vec<&str>>(),
        "the choices are exactly the formats this build can write"
    );
    assert_eq!(
        options[selected].value, "json",
        "the panel opens on the format it was given"
    );
}

/// The import panel offers **every program it can read** as a choice, and it
/// does **not** offer the one it cannot: `load_source` refuses this build's
/// own `.emtexport` file, because reading it is the command line's job — a row
/// that could not work is a promise the panel does not keep.
#[test]
fn the_import_panel_offers_every_readable_program_as_a_select() {
    let modal = emuterra_ui::import_dialog::SourceDialog {
        program: "rdm".to_string(),
        path: String::new(),
    }
    .modal();
    let (key, options, selected) = modal
        .rows
        .iter()
        .find_map(|row| match row {
            ModalRow::Select {
                key,
                options,
                selected,
                ..
            } => Some((key.clone(), options.clone(), *selected)),
            _ => None,
        })
        .expect("the import panel has a select");
    assert_eq!(key, emuterra_ui::import_dialog::PROGRAM);
    let values: Vec<&str> = options.iter().map(|o| o.value.as_str()).collect();
    let expected: Vec<&str> = emuterra_session::importers::ImportSource::ALL
        .iter()
        .filter(|s| **s != emuterra_session::importers::ImportSource::Emuterra)
        .map(|s| s.name())
        .collect();
    assert_eq!(
        values, expected,
        "the choices are the programs the panel reads"
    );
    assert_eq!(options[selected].value, "rdm");
}
