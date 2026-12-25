//! The window's own wiring of the motion rules.
//!
//! ## What is tested here, and what is not
//!
//! The **rules** are tested in `tests/motion.rs`: the 200 ms ceiling, the
//! reduced-motion door and the injected clock. This file is about the **wiring**
//! — the three places the window touches the animator:
//!
//! 1. the panel's **fade**, which the painter draws with (the dim's alpha and
//!    the panel's own alpha, and nothing else),
//! 2. the **frame**: a frame is asked for **only** while something is moving,
//! 3. the **two doors** — the person's own `ui.animations` and the operating
//!    system's own answer — producing the **same** drawing.
//!
//! ## The claim that matters most
//!
//! **A window with the animation off draws the same picture as before the
//! wiring.** `ui.animations` defaults to `false`, so the gallery's pictures
//! must not move. That is a claim about the **chrome's description** — the
//! rectangles and the labels the painter produces — and not a hope: the fade
//! multiplies an alpha, so a fade of 1.0 has to leave every alpha exactly as
//! the theme wrote it.

use std::time::{Duration, Instant};

use emuterra_session::Settings;
use emuterra_ui::chrome::{ChromeConfig, ChromeState, ModalPanel, StatusStrip};
use emuterra_ui::modal::ModalRow;

/// The window the gallery's capture was taken in, so the numbers here describe
/// that picture rather than a convenient rectangle.
const WINDOW: (u32, u32) = (816, 639);

/// The chrome's own face — the one the window's labels are measured with.
const INTER: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

fn ui_font() -> fontdue::Font {
    emuterra_termgpu::atlas::load_font(INTER).expect("Inter loads")
}

/// The schema's defaults: the shape this project ships.
fn chrome_config() -> ChromeConfig {
    ChromeConfig::from_settings(&Settings::default())
}

/// A window with **one panel open**, and nothing else.
///
/// The panel is the one thing the fade touches, so a window without a panel
/// would answer every question about the fade with "nothing changed" — which
/// is a pass that proves nothing.
fn a_state_with_a_panel<'a>(rows: &'a [ModalRow]) -> ChromeState<'a> {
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
        // The SFTP pane is **not** drawn in this test — the fade is measured
        // on the panel, and the pane is a band of its own that is empty here.
        sftp: None,
        tunnels: None,
        macros: None,
        status: StatusStrip {
            has_details: false,
            latency_ms: None,
            legacy: None,
            tunnels: 0,
            recording: None,
            focused: false,
            serial: None,
            connected: None,
            endpoint: "emuterra".into(),
            user: String::new(),
            history: None,
            note: String::new(),
            broadcast: None,
            mcp_call: None,
            time: "12:00:00".into(),
            path: None,
            hover_url: None,
        },
        sidebar_search: None,
        home: None,
        overlay: &[],
        context: None,
        menu_bar: None,
        tooltip: None,
        hovered: None,
        pressed: None,
        side_tab: emuterra_ui::chrome::SideTab::Sessions,
        dividers: &[],
        pane_bands: &[],
        scrollbar: emuterra_ui::chrome::Scrollbar {
            history: 0,
            rows: 24,
            viewport_top: 0,
            unseen: 0,
            visible: false,
        },
        search: None,
        modal: Some(ModalPanel {
            help_visible: true,
            close_focused: false,
            origin: None,
            title: "Password",
            rows,
            scroll: 0,
            icon: emuterra_ui::icons::IconId("help"),
            focus: None,
            select_popup: None,
        }),
        tab_scroll: 0,
        tiles: None,
        settings_page: None,
        files_page: None,
        sidebar_filter: None,
        transfer_line: None,
    }
}

/// The panel's own rows — a heading, a field and a buttons row.
fn a_dialog() -> Vec<ModalRow> {
    vec![
        ModalRow::Heading("Password".into()),
        ModalRow::Input {
            key: "password".into(),
            label: "Password".into(),
            field: emuterra_ui::field::Field::with_text("").masked(true),
        },
        ModalRow::Buttons {
            buttons: vec![
                emuterra_ui::modal::ModalButton::new("cancel", "Cancel"),
                emuterra_ui::modal::ModalButton::new("connect", "Connect"),
            ],
            selected: 0,
        },
    ]
}

/// The chrome the painter produces, with the given fade.
fn painted(fade: f32) -> emuterra_termgpu::pipeline::Chrome {
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let rows = a_dialog();
    let state = a_state_with_a_panel(&rows);
    let map = emuterra_ui::chrome::hit_map(&ui_font(), &l, &cfg, &state, 0.0);
    let mut no_icons = emuterra_ui::icons::no_icons();
    emuterra_ui::chrome::paint_with_motion(&ui_font(), &mut no_icons, &l, &cfg, &state, &map, fade)
}

/// The alpha of every rectangle that is the **dim**'s own.
///
/// The dim is the `scrim` role, and the theme's `scrim` is the only colour
/// the window draws with a translucency of its own — so a rectangle that
/// carries the scrim's **colour** is the dim and nothing else. The **alpha**
/// is what the fade changes, so it is compared apart.
fn dim_alphas(chrome: &emuterra_termgpu::pipeline::Chrome, cfg: &ChromeConfig) -> Vec<f32> {
    chrome
        .rects
        .iter()
        .filter(|r| r.color[..3] == cfg.scrim[..3])
        .map(|r| r.color[3])
        .collect()
}

/// The **panel's plate**: the rectangle that is the panel's own surface.
///
/// The plate is drawn at the panel's own rectangle, so the test asks for the
/// rectangle that is **there** — the sidebar and the side tabs are `surface_1`
/// as well, and they are somewhere else.
fn plate_alpha(
    chrome: &emuterra_termgpu::pipeline::Chrome,
    cfg: &ChromeConfig,
    panel: &emuterra_ui::chrome::Band,
) -> Option<f32> {
    chrome
        .rects
        .iter()
        .find(|r| {
            r.color[..3] == cfg.surface_1[..3]
                && (r.x - panel.x).abs() < 1.0
                && (r.y - panel.y).abs() < 1.0
                && (r.w - panel.w).abs() < 1.0
                && (r.h - panel.h).abs() < 1.0
        })
        .map(|r| r.color[3])
}

/// The panel's own rectangle, in the layout the painter used.
fn the_panel(cfg: &ChromeConfig) -> emuterra_ui::chrome::Band {
    let font = ui_font();
    let l = emuterra_ui::chrome::layout(WINDOW, cfg);
    let rows = a_dialog();
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    emuterra_ui::chrome::modal_geometry(&l, cfg, &m, "Password", &rows, 0, None).band
}

/// **A window with the animation off draws the same picture.**
///
/// The fade is a multiplier on an alpha, so a fade of **1.0** has to leave
/// every alpha exactly as the theme wrote it — the dim's own alpha and the
/// panel's own alpha. This is the claim the gallery's pictures rest on:
/// `ui.animations` defaults to `false`, so the window that takes them draws
/// the panel at once, exactly as it did before the wiring.
#[test]
fn a_window_with_the_animation_off_draws_the_same_picture() {
    let cfg = chrome_config();
    let panel = the_panel(&cfg);
    let chrome = painted(1.0);

    let dim = dim_alphas(&chrome, &cfg);
    assert!(
        !dim.is_empty(),
        "the panel drew no dim at all, so the picture is not the one this test is about"
    );
    for alpha in &dim {
        assert!(
            (alpha - cfg.scrim[3]).abs() < 1e-6,
            "the dim's own alpha changed with no animation in force: {alpha} against {}",
            cfg.scrim[3]
        );
    }

    let plate = plate_alpha(&chrome, &cfg, &panel).expect("the panel's plate");
    assert!(
        (plate - cfg.surface_1[3]).abs() < 1e-6,
        "the panel's own alpha changed with no animation in force: {plate} against {}",
        cfg.surface_1[3]
    );
}

/// **The paint with no fade is the paint with a fade of one.**
///
/// The door every other caller uses is [`emuterra_ui::chrome::paint`], and the
/// window uses [`emuterra_ui::chrome::paint_with_motion`]. The two must draw
/// the same picture when the fade is 1.0 — otherwise the window's picture and
/// the picture every other test measures are two pictures.
#[test]
fn the_paint_with_no_fade_is_the_paint_with_a_fade_of_one() {
    let cfg = chrome_config();
    let l = emuterra_ui::chrome::layout(WINDOW, &cfg);
    let rows = a_dialog();
    let state = a_state_with_a_panel(&rows);
    let map = emuterra_ui::chrome::hit_map(&ui_font(), &l, &cfg, &state, 0.0);

    let mut no_icons = emuterra_ui::icons::no_icons();
    let plain = emuterra_ui::chrome::paint(&ui_font(), &mut no_icons, &l, &cfg, &state, &map);
    let mut no_icons = emuterra_ui::icons::no_icons();
    let faded = emuterra_ui::chrome::paint_with_motion(
        &ui_font(),
        &mut no_icons,
        &l,
        &cfg,
        &state,
        &map,
        1.0,
    );

    assert_eq!(
        plain.rects.len(),
        faded.rects.len(),
        "a different number of rectangles"
    );
    for (a, b) in plain.rects.iter().zip(faded.rects.iter()) {
        assert_eq!(a.color, b.color, "a rectangle's colour changed");
        assert_eq!(
            (a.x, a.y, a.w, a.h),
            (b.x, b.y, b.w, b.h),
            "a rectangle moved"
        );
    }
    assert_eq!(
        plain.labels.len(),
        faded.labels.len(),
        "a different number of labels"
    );
}

/// **The fade moves the dim and the panel, and nothing else.**
///
/// The two values that change are the dim's alpha and the panel's own alpha
/// (the rule for these fades). A fade that moved a rectangle, or
/// a word, would be a different animation.
#[test]
fn the_fade_moves_the_dim_and_the_panel_and_nothing_else() {
    let cfg = chrome_config();
    let panel = the_panel(&cfg);
    let whole = painted(1.0);
    let half = painted(0.5);

    assert_eq!(
        whole.rects.len(),
        half.rects.len(),
        "the fade changed the number of rectangles"
    );
    for (a, b) in whole.rects.iter().zip(half.rects.iter()) {
        assert_eq!(
            (a.x, a.y, a.w, a.h),
            (b.x, b.y, b.w, b.h),
            "the fade moved a rectangle"
        );
        assert_eq!(a.color[..3], b.color[..3], "the fade changed a colour");
    }
    assert_eq!(
        whole.labels.len(),
        half.labels.len(),
        "the fade changed the words"
    );

    // The dim: its alpha is halved, and it is still the dim.
    let dim = dim_alphas(&half, &cfg);
    assert!(!dim.is_empty(), "the panel drew no dim at all");
    for alpha in &dim {
        assert!(
            (alpha - cfg.scrim[3] * 0.5).abs() < 1e-6,
            "the dim's alpha is not half of its own: {alpha} against {}",
            cfg.scrim[3] * 0.5
        );
    }

    // The panel: its own alpha is halved too.
    let plate = plate_alpha(&half, &cfg, &panel).expect("the panel's plate");
    assert!(
        (plate - cfg.surface_1[3] * 0.5).abs() < 1e-6,
        "the panel's alpha is not half of its own: {plate} against {}",
        cfg.surface_1[3] * 0.5
    );

    // And the panel's **words** come up with the panel: a panel whose plate is
    // invisible while its words are at full strength is a panel whose words
    // float over the window. The panel's own layer is the **last** one here (the
    // fixture has no context menu and no tooltip), and the window's own words
    // are in the layer below it.
    let layers = half.layers();
    let panel_layer = layers.last().expect("the panel's layer");
    let words = &half.labels[panel_layer.labels.clone()];
    assert!(
        !words.is_empty(),
        "the panel drew no words at all, so the fade is not being measured"
    );
    let whole_layers = whole.layers();
    let whole_layer = whole_layers.last().expect("the panel's layer");
    for (i, w) in words.iter().enumerate() {
        let before = whole.labels[whole_layer.labels.clone()][i].color[3];
        assert!(
            (w.color[3] - before * 0.5).abs() < 1e-6,
            "a word of the panel did not fade with the panel: {} against {}",
            w.color[3],
            before * 0.5
        );
    }
}

/// A window with the motion off, built the way the product builds it.
fn an_app(motion: emuterra_ui::motion::MotionConfig) -> emuterra_ui::app::TerminalApp {
    let settings = Settings::default();
    emuterra_ui::app::TerminalApp::new(
        "emuterra",
        std::ffi::OsString::from("/bin/sh"),
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(ui_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the default bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_motion(motion)
}

/// **The frame is asked for only while something is moving.**
///
/// With the motion **off** the window asks for **no** frame: an animation that
/// is not happening must not keep the window awake — which is what the polish
/// bar's criterion 6 (input→pixel under 16 ms) is measured against.
#[test]
fn a_window_with_the_motion_off_asks_for_no_frame() {
    let mut app = an_app(emuterra_ui::motion::MotionConfig::none());
    app.show_licences();

    let now = Instant::now();
    assert!(
        app.motion_next_frame(now).is_none(),
        "a window with the motion off asked for a frame"
    );
    assert_eq!(
        app.motion_progress(now),
        1.0,
        "a window with the motion off did not draw the final state"
    );
}

/// **A window with the motion on asks for a frame — and stops asking.**
///
/// The frame is asked for while the panel is fading and **not** one tick
/// later: the answer is `None` once the animation is over, so a window that
/// asked for a frame every tick would repaint for ever.
#[test]
fn a_window_asks_for_a_frame_while_the_panel_is_fading_and_stops_after() {
    let mut app = an_app(emuterra_ui::motion::MotionConfig {
        enabled: true,
        duration: Duration::from_millis(100),
    });
    app.show_licences();

    let now = Instant::now();
    assert!(
        app.motion_next_frame(now).is_some(),
        "a window with the motion on asked for no frame while the panel was fading"
    );
    assert!(
        app.motion_progress(now) < 1.0,
        "the panel was already at its final state on the first frame"
    );

    // **After** the animation: no frame, and the final state.
    let later = now + Duration::from_millis(200);
    assert!(
        app.motion_next_frame(later).is_none(),
        "the window still asked for a frame after the animation was over"
    );
    assert_eq!(
        app.motion_progress(later),
        1.0,
        "the panel did not reach its final state"
    );
}

/// **The two doors produce the same drawing.**
///
/// The person's own key (`ui.animations = false`) and the operating system's own
/// answer (`prefers-reduced-motion`) are two doors onto the same rule, and the
/// rule says *nothing moves*. So the two configurations must be the **same
/// configuration** — and the window must draw the **same picture** with them.
#[test]
fn the_reduced_motion_door_and_the_setting_produce_the_same_drawing() {
    // The person's own key: the animation is off.
    let off = Settings::default();
    // The operating system's own answer: the animation is off, whatever the
    // person's key says.
    let mut on = Settings::default();
    on.set("ui.animations", "true").expect("the key is written");

    let by_setting = emuterra_ui::motion::MotionConfig::from_settings(&off, &false);
    let by_platform = emuterra_ui::motion::MotionConfig::from_settings(&on, &true);

    assert!(
        !by_setting.is_enabled(),
        "the person's own key did not turn the animation off"
    );
    assert!(
        !by_platform.is_enabled(),
        "the operating system's own answer did not turn the animation off"
    );
    assert_eq!(
        by_setting.duration, by_platform.duration,
        "the two doors answered with two different durations"
    );

    // And the **drawing**: two windows, one built from each door, and the
    // panel is at its final state in both.
    let mut a = an_app(by_setting);
    let mut b = an_app(by_platform);
    a.show_licences();
    b.show_licences();
    let now = Instant::now();
    assert_eq!(a.motion_progress(now), b.motion_progress(now));
    assert_eq!(a.motion_progress(now), 1.0);
    assert!(a.motion_next_frame(now).is_none());
    assert!(b.motion_next_frame(now).is_none());
}

/// **The window is given the motion by the caller, and the caller reads it out
/// of the schema.**
///
/// The window owns no settings, so the configuration is built by the caller
/// that has the settings — and the shipped binary and the `shell` example
/// build it the **same** way, from the same function, so a gallery picture is
/// a picture of the product.
#[test]
fn the_motion_is_built_by_the_caller_out_of_the_schema() {
    let settings = Settings::default();
    let motion = emuterra_ui::motion::MotionConfig::from_settings(
        &settings,
        &emuterra_ui::motion::SystemReducedMotion,
    );

    // `ui.animations` defaults to **false**, so the shipped window animates
    // nothing unless a person asked for it.
    assert!(
        !motion.is_enabled(),
        "the shipped window animates although `ui.animations` defaults to false"
    );
    assert_eq!(
        motion.duration_ms(),
        0,
        "a window with the motion off still has a duration"
    );
}
