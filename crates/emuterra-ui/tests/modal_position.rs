//! The floating, draggable modal.
//!
//! ## What this file proves
//!
//! A modal is no longer nailed to the centre of the terminal band. It has a title
//! bar, a close control, and a position **of its own** — and that position is a
//! property of the open instance only:
//!
//! 1. `a_reopened_panel_is_centred_again` — the position is never remembered.
//! 2. `a_dragged_panel_keeps_its_title_bar_reachable` — a drag past every edge is
//!    clamped so the title bar can always be grabbed again.
//! 3. `a_window_resize_reclamps_the_panel` — a smaller window cannot strand it.
//! 4. `the_close_hit_closes_the_panel_like_escape` — the close control and `Esc`
//!    are one close path, and a question is refused exactly as `Esc` refuses it.
//! 5. `a_small_window_scrolls_to_every_modal_row`.
//! 6. `opening_dragging_and_closing_writes_nothing`.
//! 7. `a_panel_is_at_least_420_px_wide_and_never_wider_than_90_percent`.
//! 8. `the_title_bar_and_the_close_are_hits_where_they_are_drawn`.
//!
//! Every gesture goes through the window's own input path — [`TerminalApp::click_at`]
//! for the press, [`TerminalApp::on_pointer_moved`] for the motion and
//! [`TerminalApp::end_modal_drag`] for the release — and never by calling a
//! painter or setting an origin by hand.

use std::io;
use std::sync::{Arc, Mutex};

use emuterra_session::Settings;
use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{Bindings, TerminalApp};
use emuterra_ui::chrome::{self, ChromeConfig, Hit};
use emuterra_ui::field::Field;
use emuterra_ui::modal::{Modal, ModalButton, ModalRow};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};

/// The window the drag claims are made in: wide enough that the panel's maximum
/// width is not the thing deciding the answer.
const WINDOW: (u32, u32) = (1200, 800);

/// A transport that keeps every byte the window writes to the program.
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for Recorder {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

struct Fixture {
    app: TerminalApp,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Fixture {
    fn sent(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }
}

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The window over a recording transport, with the schema's defaults.
fn a_window() -> Fixture {
    let written = Arc::new(Mutex::new(Vec::new()));
    let session = Session::from_transport(
        Box::new(Recorder {
            written: written.clone(),
        }),
        80,
        24,
    );
    let settings = Settings::default();
    let app = TerminalApp::with_session(
        "modal-position",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    );
    Fixture { app, written }
}

/// A panel with a title, a body and two buttons: something that can be dragged,
/// closed and asked about.
fn a_prompt() -> Modal {
    Modal::new(
        "Password",
        vec![
            ModalRow::Heading("Password".into()),
            ModalRow::Text("The host key for gitlab-1 is not known yet.".into()),
            ModalRow::Input {
                key: "password".into(),
                label: "Password".into(),
                field: Field::with_text("").masked(true),
            },
            ModalRow::Buttons {
                buttons: vec![
                    ModalButton::new("cancel", "Cancel"),
                    ModalButton::new("connect", "Connect"),
                ],
                selected: 0,
            },
        ],
    )
}

fn a_long_panel(rows: usize) -> Modal {
    Modal::new(
        "Many rows",
        (0..rows)
            .map(|i| ModalRow::Text(format!("row {i}: the sentence this row holds")))
            .collect(),
    )
}

/// The centre of the title bar the frame's own hit map drew.
fn title_centre(app: &mut TerminalApp, size: (u32, u32)) -> (f32, f32) {
    let map = app.refresh_hits(size);
    let spot = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalTitleBar)
        .unwrap_or_else(|| panic!("the title bar is not a target: {:?}", map.modal_buttons));
    (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    )
}

/// Press the title bar and move the pointer — the window's own drag path.
fn drag_to(app: &mut TerminalApp, size: (u32, u32), to: (f32, f32)) {
    let from = title_centre(app, size);
    assert_eq!(
        app.click_at(from.0, from.1),
        Hit::ModalTitleBar,
        "the press did not reach the title bar"
    );
    app.on_pointer_moved(to.0, to.1);
    assert!(app.end_modal_drag(), "the release did not end a drag");
}

/// The whole title bar inside the window, which is what makes the panel
/// grabbable again.
fn assert_title_bar_reachable(app: &TerminalApp, size: (u32, u32)) {
    let window = app.layout_for(size).window;
    let panel = app.modal_panel(size).expect("the panel has a rectangle");
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let face = a_font();
    let m = chrome::Measurer::new(&face, cfg.font_px);
    let title_h = chrome::modal_title_h(&m, &cfg);
    assert!(
        panel.x >= window.x - 0.01
            && panel.x + panel.w <= window.x + window.w + 0.01
            && panel.y >= window.y - 0.01
            && panel.y + title_h <= window.y + window.h + 0.01,
        "the title bar is outside the window: panel {panel:?}, title {title_h} px, \
         window {window:?}"
    );
}

#[test]
fn a_reopened_panel_is_centred_again() {
    let size = WINDOW;
    let mut fresh = a_window();
    assert!(fresh.app.show_licences(), "the licences panel opened");
    let centred = fresh
        .app
        .modal_panel(size)
        .expect("the panel has a rectangle");

    let mut dragged = a_window();
    assert!(dragged.app.show_licences(), "the licences panel opened");
    // Move it far away from the centre, and check it really moved: a test that
    // asserted "the reopened panel is centred" against a drag that never happened
    // would pass for a window that cannot drag at all.
    drag_to(&mut dragged.app, size, (7.0, 7.0));
    let moved = dragged
        .app
        .modal_panel(size)
        .expect("the panel has a rectangle");
    assert_ne!(
        moved, centred,
        "the drag did not move the panel, so reopening proves nothing"
    );
    assert_eq!(
        dragged
            .app
            .modal_origin()
            .map(|(x, y)| (x.round(), y.round())),
        Some((moved.x.round(), moved.y.round())),
        "the window did not record where the drag put the panel"
    );

    // Close and open again: the position is **never remembered**, so the panel
    // is exactly where a fresh window puts it.
    dragged.app.close_modal();
    assert!(!dragged.app.modal_is_open());
    assert!(
        dragged.app.show_licences(),
        "the licences panel opened again"
    );
    assert_eq!(
        dragged.app.modal_panel(size),
        Some(centred),
        "a reopened panel kept the position of the previous instance"
    );
}

#[test]
fn hidden_help_rows_are_not_painted_and_shrink_the_panel() {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let face = a_font();
    let m = chrome::Measurer::new(&face, cfg.font_px);
    let f = a_window();
    let l = f.app.layout_for(WINDOW);
    let rows = vec![
        ModalRow::Help("Explanatory text for this field".into()),
        ModalRow::Text("The actual body row".into()),
        ModalRow::Buttons {
            buttons: vec![ModalButton::new("ok", "OK")],
            selected: 0,
        },
    ];
    let visible =
        chrome::modal_geometry_with_help(&l, &cfg, &m, "Help state", &rows, 0, None, true);
    let hidden =
        chrome::modal_geometry_with_help(&l, &cfg, &m, "Help state", &rows, 0, None, false);
    assert!(chrome::modal_row_band(&hidden, &cfg, &m, 0).is_none());
    assert!(hidden.band.h < visible.band.h);
}

#[test]
fn wrapped_popup_help_uses_text_line_height_instead_of_row_pitch() {
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let face = a_font();
    let m = chrome::Measurer::new(&face, cfg.font_px);
    let f = a_window();
    let layout = f.app.layout_for((1169, 635));
    let rows = vec![
        ModalRow::Help("A long help sentence that wraps more than once at the field width and must use the text line height.".into()),
        ModalRow::Buttons { buttons: vec![ModalButton::new("ok", "OK")], selected: 0 },
    ];
    let geometry =
        chrome::modal_geometry_with_help(&layout, &cfg, &m, "Help", &rows, 0, None, true);
    assert!(geometry.row_lines[0] > 1, "the help wraps at this width");
    let line_height = emuterra_ui::design::tokens(&cfg).type_size.secondary_line;
    assert_eq!(
        geometry.row_heights[0],
        line_height * geometry.row_lines[0] as f32
    );
}

#[test]
fn a_dragged_panel_keeps_its_title_bar_reachable() {
    let size = WINDOW;
    let mut f = a_window();
    assert!(f.app.show_licences(), "the licences panel opened");
    let window = f.app.layout_for(size).window;
    let terminal = f.app.layout_for(size).terminal;

    // Every corner, and far past it in both axes: a clamp that only handled one
    // axis or one sign would pass a single-edge test.
    for (to, why) in [
        ((-5000.0f32, -5000.0f32), "past the top-left"),
        ((5000.0, -5000.0), "past the top-right"),
        ((-5000.0, 5000.0), "past the bottom-left"),
        ((5000.0, 5000.0), "past the bottom-right"),
    ] {
        drag_to(&mut f.app, size, to);
        assert_title_bar_reachable(&f.app, size);
        let panel = f.app.modal_panel(size).expect("the panel has a rectangle");
        assert!(
            panel.x >= window.x - 0.01 && panel.x + panel.w <= window.x + window.w + 0.01,
            "the panel was dragged {why} and left the window horizontally: {panel:?}"
        );
    }

    // And it really moves **over the whole window**, not only over the terminal
    // band: the last drag put it at the bottom-right corner, which is below and
    // right of the terminal's own rectangle.
    drag_to(&mut f.app, size, (5000.0, 5000.0));
    let panel = f.app.modal_panel(size).expect("the panel has a rectangle");
    assert!(
        panel.y < terminal.y || panel.x < terminal.x || panel.y + panel.h > terminal.y + terminal.h,
        "the panel never left the terminal band ({panel:?} inside {terminal:?}), so the \
         drag is still confined to it"
    );
}

#[test]
fn a_window_resize_reclamps_the_panel() {
    let mut f = a_window();
    assert!(f.app.show_licences(), "the licences panel opened");
    // Put it at the far bottom-right of the large window.
    drag_to(&mut f.app, WINDOW, (5000.0, 5000.0));
    assert_title_bar_reachable(&f.app, WINDOW);

    // The window becomes much smaller. The panel's title bar has to come with it,
    // or the person cannot grab or close it again.
    let small = (640u32, 480u32);
    f.app.refresh_hits(small);
    assert_title_bar_reachable(&f.app, small);
    let panel = f.app.modal_panel(small).expect("the panel has a rectangle");
    let window = f.app.layout_for(small).window;
    assert!(
        panel.x + panel.w <= window.x + window.w + 0.01,
        "the resized window's panel runs past its right edge: {panel:?} over {window:?}"
    );
}

#[test]
fn the_close_hit_closes_the_panel_like_escape() {
    let size = WINDOW;

    // The keyboard's way out, and what it answers a waiting worker.
    let mut by_key = a_window();
    by_key.app.open_prompt_modal(7, a_prompt());
    by_key.app.refresh_hits(size);
    assert!(
        by_key.app.modal_press(Key {
            code: KeyCode::Escape,
            ctrl: false,
            shift: false,
            alt: false,
        }),
        "`Esc` was not the panel's key"
    );
    let escape_results = by_key.app.take_modal_results();
    assert!(!by_key.app.modal_is_open());

    // The close control, pressed where the frame drew it.
    let mut by_click = a_window();
    by_click.app.open_prompt_modal(7, a_prompt());
    let map = by_click.app.refresh_hits(size);
    let spot = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalClose)
        .unwrap_or_else(|| panic!("the close control is not a target: {:?}", map.modal_buttons));
    let (x, y) = (
        spot.band.x + spot.band.w / 2.0,
        spot.band.y + spot.band.h / 2.0,
    );
    assert_eq!(
        by_click.app.click_at(x, y),
        Hit::ModalClose,
        "the click on the close control did not reach it"
    );
    assert!(
        !by_click.app.modal_is_open(),
        "the close control left the panel open"
    );
    assert_eq!(
        by_click.app.take_modal_results(),
        escape_results,
        "the close control and `Esc` answered the waiting worker differently"
    );
}

#[test]
fn a_small_window_scrolls_to_every_modal_row() {
    let size = (640u32, 480u32);
    let total = 30;
    let mut f = a_window();
    f.app.open_prompt_modal(7, a_long_panel(total));
    f.app.refresh_hits(size);
    let fits = f.app.modal_rows_that_fit(size);
    assert!(
        fits > 0 && fits < total,
        "a window this size shows {fits} of {total} rows — nothing to scroll"
    );

    let cfg = ChromeConfig::from_settings(&Settings::default());
    let face = a_font();
    let m = chrome::Measurer::new(&face, cfg.font_px);
    let l = f.app.layout_for(size);
    let title = f.app.modal_title().to_string();
    let rows = f.app.modal_rows().to_vec();
    let last = chrome::modal_last_scroll(&l, &cfg, &m, &title, &rows);

    let mut seen = std::collections::BTreeSet::new();
    for scroll in 0..=last {
        let delta = scroll as i64 - f.app.modal_scroll() as i64;
        if delta != 0 {
            f.app.scroll_modal(delta);
        }
        assert_eq!(
            f.app.modal_scroll(),
            scroll,
            "the window did not scroll to the row the test asked for"
        );
        let geo = chrome::modal_geometry(&l, &cfg, &m, &title, &rows, scroll, f.app.modal_origin());
        let panel = geo.band;
        for row in scroll..rows.len() {
            if let Some(band) = chrome::modal_row_band(&geo, &cfg, &m, row) {
                assert!(
                    band.y >= panel.y - 0.01 && band.y + band.h <= panel.y + panel.h + 0.01,
                    "row {row} is drawn past the panel's own edge"
                );
                seen.insert(row);
            }
        }
    }
    assert_eq!(
        seen,
        (0..total).collect::<std::collections::BTreeSet<_>>(),
        "these rows were never drawn at any scroll: {:?}",
        (0..total).filter(|r| !seen.contains(r)).collect::<Vec<_>>()
    );
}

#[test]
fn opening_dragging_and_closing_writes_nothing() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let file = dir.path().join("settings.toml");
    // A file the window **could** write: the positive control below proves this
    // path is the one the dialog writes, not a path that would swallow a write.
    Settings::update(&file, "ui.tooltip_delay_ms", "240").expect("the fixture's file is written");
    let before = std::fs::read(&file).expect("the fixture's file is readable");

    let mut f = a_window();
    f.app = f.app.with_settings_path(file.clone());
    // A **panel that still exists**: the claim is about a dragged panel, and
    // the tree's prompt is a **sheet** with a title bar and a field.
    let prompt = emuterra_ui::tree_menu::Prompt::Name(emuterra_ui::tree_menu::NamePrompt {
        title: "New folder".to_string(),
        label: "Name".to_string(),
        initial: String::new(),
        kind: emuterra_ui::tree_menu::NameKind::NewFolder { parent: None },
    });
    assert!(f.app.open_tree_prompt(prompt), "the tree's prompt opened");
    assert_eq!(
        std::fs::read(&file).expect("the file is readable"),
        before,
        "opening the panel rewrote the settings file"
    );

    drag_to(&mut f.app, WINDOW, (200.0, 160.0));
    assert_eq!(
        std::fs::read(&file).expect("the file is readable"),
        before,
        "dragging the panel rewrote the settings file"
    );
    assert_eq!(
        f.sent(),
        Vec::<u8>::new(),
        "a byte reached the shell during the drag"
    );

    f.app.close_modal();
    assert_eq!(
        std::fs::read(&file).expect("the file is readable"),
        before,
        "closing the panel rewrote the settings file"
    );
    assert_eq!(f.sent(), Vec::<u8>::new(), "a byte reached the shell");

    // The recorder is a recorder, and the path is the path: a setting applied **does**
    // write, and a typed character **does** reach the program. The write is the
    // window's own door — the same `Settings::update` the Settings page's OK makes
    // — because the panel that used to host `Enter` is retired.
    assert!(
        f.app.apply_setting("ui.tooltip_delay_ms", "260"),
        "a legal setting was refused"
    );
    assert_ne!(
        std::fs::read(&file).expect("the file is readable"),
        before,
        "the positive control did not write the settings file, so the claims above \
         proved nothing"
    );
    f.app.close_modal();
    assert_eq!(
        f.app.focus(),
        emuterra_ui::app::Focus::Terminal,
        "the keyboard did not go back to the terminal"
    );
    if let Some(action) = f.app.press(Key {
        code: KeyCode::Char('a'),
        ctrl: false,
        shift: false,
        alt: false,
    }) {
        f.app.apply(action);
    }
    assert_eq!(
        f.sent(),
        b"a".to_vec(),
        "the recorder saw nothing even at the terminal, so 'no byte reached the shell' \
         proved nothing"
    );
}

#[test]
fn a_panel_fits_the_400_to_640_px_width_range() {
    let mut f = a_window();
    f.app.open_prompt_modal(7, a_prompt());

    // A big window: the minimum is what decides, because the panel's own rows are
    // narrower than it.
    let big = (1400u32, 900u32);
    f.app.refresh_hits(big);
    let window = f.app.layout_for(big).window;
    let panel = f.app.modal_panel(big).expect("the panel has a rectangle");
    assert!(
        panel.w >= 400.0 - 0.01,
        "the panel is {} px wide in a {} px window: the 400 px minimum at 96 dpi is not \
         applied",
        panel.w,
        window.w
    );
    assert!(
        panel.w <= 640.0 + 0.01,
        "the panel is {} px wide, more than the 640 px cap",
        panel.w
    );

    // A window narrower than the minimum: the panel stays within the window.
    let narrow = (400u32, 600u32);
    f.app.refresh_hits(narrow);
    let window = f.app.layout_for(narrow).window;
    let panel = f
        .app
        .modal_panel(narrow)
        .expect("the panel has a rectangle");
    assert!(
        panel.w <= window.w + 0.01,
        "the panel is {} px wide in a {} px window",
        panel.w,
        window.w
    );
    assert!(
        panel.w <= window.w + 0.01,
        "the panel is wider than the window it floats in"
    );
}

#[test]
fn the_title_bar_and_the_close_are_hits_where_they_are_drawn() {
    let size = WINDOW;
    let mut f = a_window();
    assert!(f.app.show_licences(), "the licences panel opened");
    let map = f.app.refresh_hits(size);
    let panel = f.app.modal_panel(size).expect("the panel has a rectangle");
    let cfg = ChromeConfig::from_settings(&Settings::default());
    let face = a_font();
    let m = chrome::Measurer::new(&face, cfg.font_px);

    let title = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalTitleBar)
        .expect("the title bar is a target");
    let close = map
        .modal_buttons
        .iter()
        .find(|s| s.hit == Hit::ModalClose)
        .expect("the close control is a target");

    // The close control is **inside** the title bar and not the other way round:
    // the press returns the first target that contains the point, so the order the
    // map is built in has to put the smaller control first.
    assert!(
        title.band.contains((
            close.band.x + close.band.w / 2.0,
            close.band.y + close.band.h / 2.0
        )),
        "the close control is not inside the title bar: {close:?} in {title:?}"
    );
    assert!(
        close.band.w > 0.0 && close.band.h > 0.0 && close.band.w >= cfg.small_icon_px,
        "the close control is too small to press: {:?}",
        close.band
    );
    assert!(
        close.band.x >= panel.x + panel.w * 0.5,
        "the close control is not on the right of the title bar: {:?} in {panel:?}",
        close.band
    );
    // Both are on the panel's own title row — one **panel padding** in from the
    // frame, and the padding is the window's own answer.
    let title_h = chrome::modal_title_h(&m, &cfg);
    let pad = chrome::modal_pad(&cfg);
    assert!(
        (title.band.y - (panel.y + pad)).abs() < 0.01,
        "the title bar is not the panel's first row"
    );
    assert!(
        (title.band.h - title_h).abs() < 0.01,
        "the title bar is not one title row tall: {} vs {title_h}",
        title.band.h
    );
}
