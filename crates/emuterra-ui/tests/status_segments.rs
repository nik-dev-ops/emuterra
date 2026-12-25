//! The status strip's session segments: latency, tunnel count, `legacy`.

use emuterra_ui::chrome::{
    bottom_bar_texts, hit_map, layout, paint, ChromeConfig, ChromeState, SideTab, StatusStrip,
};

fn font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn chrome_state<'a>(status: StatusStrip) -> ChromeState<'a> {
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
        status,
        sidebar_search: None,
        side_tab: SideTab::Sessions,
        scrollbar: emuterra_ui::chrome::Scrollbar::default(),
        overlay: &[],
        context: None,
        menu_bar: None,
        tooltip: None,
        hovered: None,
        pressed: None,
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

fn strip_paint(status: StatusStrip) -> emuterra_termgpu::pipeline::Chrome {
    let settings = emuterra_session::Settings::default();
    let font = font();
    let cfg = ChromeConfig::from_settings(&settings);
    let l = layout((1400, 800), &cfg);
    let state = chrome_state(status);
    let map = hit_map(&font, &l, &cfg, &state, 0.0);
    let mut icons = emuterra_ui::icons::no_icons();
    paint(&font, &mut icons, &l, &cfg, &state, &map)
}

/// The strip's painted labels for `status`, left to right.
fn strip_labels(status: StatusStrip) -> Vec<String> {
    let c = strip_paint(status);
    let settings = emuterra_session::Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let l = layout((1400, 800), &cfg);
    let bar = l.status_bar;
    let mut inside: Vec<_> = c
        .labels
        .iter()
        .filter(|label| label.y >= bar.y - 1.0 && label.y <= bar.y + bar.h)
        .collect();
    inside.sort_by(|a, b| a.x.total_cmp(&b.x));
    inside.into_iter().map(|label| label.text.clone()).collect()
}

fn ssh_strip() -> StatusStrip {
    StatusStrip {
        connected: Some(true),
        endpoint: "web-1".into(),
        time: "12:04".into(),
        ..StatusStrip::default()
    }
}

#[test]
fn the_latency_is_a_cell_between_the_messages_and_the_clock() {
    let strip = StatusStrip {
        latency_ms: Some(23),
        ..ssh_strip()
    };
    let (_, right) = bottom_bar_texts(&strip);
    assert_eq!(right, vec!["23 ms".to_string(), "12:04".to_string()]);
    let labels = strip_labels(strip);
    assert_eq!(labels, vec!["web-1", "23 ms", "12:04"]);
}

#[test]
fn no_measurement_draws_no_latency_cell_and_never_zero_ms() {
    let strip = ssh_strip();
    let (_, right) = bottom_bar_texts(&strip);
    assert_eq!(right, vec!["12:04".to_string()]);
    let labels = strip_labels(strip);
    assert!(
        !labels.iter().any(|l| l.contains("ms")),
        "a latency cell without a measurement: {labels:?}"
    );
}

#[test]
fn renderer_is_the_rightmost_status_fact_when_no_clock_is_requested() {
    let strip = StatusStrip {
        endpoint: "Local".into(),
        time: "Renderer: GPU".into(),
        ..StatusStrip::default()
    };
    let (_, right) = bottom_bar_texts(&strip);
    assert_eq!(right, vec!["Renderer: GPU"]);
    assert_eq!(strip_labels(strip), vec!["Local", "Renderer: GPU"]);
}

#[test]
fn a_reply_under_a_millisecond_is_a_measurement_and_says_so() {
    let (_, right) = bottom_bar_texts(&StatusStrip {
        latency_ms: Some(0),
        ..ssh_strip()
    });
    assert_eq!(right[0], "<1 ms");
}

/// The painted bands of the strip's cells, with the hit map's answer over each.
fn hit_over_label(status: StatusStrip, text: &str) -> (emuterra_ui::chrome::Hit, bool) {
    let settings = emuterra_session::Settings::default();
    let font = font();
    let cfg = ChromeConfig::from_settings(&settings);
    let l = layout((1400, 800), &cfg);
    let state = chrome_state(status);
    let map = hit_map(&font, &l, &cfg, &state, 0.0);
    let mut icons = emuterra_ui::icons::no_icons();
    let c = paint(&font, &mut icons, &l, &cfg, &state, &map);
    let label = c
        .labels
        .iter()
        .find(|label| label.text == text)
        .unwrap_or_else(|| panic!("`{text}` was not painted"));
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let x = label.x + m.width(text) * 0.5;
    let y = l.status_bar.y + l.status_bar.h * 0.5;
    (map.hit_test(x, y), y >= l.status_bar.y)
}

#[test]
fn a_legacy_session_shows_the_warning_cell_before_the_latency() {
    let strip = StatusStrip {
        latency_ms: Some(23),
        legacy: Some("ssh-rsa".into()),
        ..ssh_strip()
    };
    let (_, right) = bottom_bar_texts(&strip);
    assert_eq!(
        right,
        vec![
            "\u{26a0} legacy".to_string(),
            "23 ms".to_string(),
            "12:04".to_string()
        ]
    );
    assert_eq!(
        strip_labels(strip),
        vec!["web-1", "\u{26a0} legacy", "23 ms", "12:04"]
    );
}

#[test]
fn a_modern_session_shows_no_warning() {
    let labels = strip_labels(ssh_strip());
    assert!(
        !labels.iter().any(|l| l.contains("legacy")),
        "a warning on a modern session: {labels:?}"
    );
}

#[test]
fn folder_disclosure_marks_are_small_chevrons() {
    for (expanded, expected) in [(false, "›"), (true, "⌄")] {
        let rows = [emuterra_ui::chrome::TreeRow {
            depth: 0,
            label: "Demo".into(),
            kind: emuterra_ui::chrome::RowKind::Folder { expanded },
            connected: false,
            icon: None,
            badges: Vec::new(),
            tags: Vec::new(),
        }];
        let settings = emuterra_session::Settings::default();
        let font = font();
        let cfg = ChromeConfig::from_settings(&settings);
        let l = layout((1400, 800), &cfg);
        let mut state = chrome_state(StatusStrip::default());
        state.tree = &rows;
        state.uncollapsed = &rows;
        let map = hit_map(&font, &l, &cfg, &state, 0.0);
        let mut icons = emuterra_ui::icons::no_icons();
        let painted = paint(&font, &mut icons, &l, &cfg, &state, &map);
        assert!(
            painted.labels.iter().any(|label| label.text == expected),
            "expanded={expanded} should draw {expected}"
        );
    }
}

#[test]
fn opening_notice_stays_in_details_instead_of_filling_the_status_line() {
    let settings = emuterra_session::Settings::default();
    let app = emuterra_ui::app::TerminalApp::with_session(
        "demo",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("local shell starts"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_note("Portable demo profile");
    let status = app.status_strip("12:04");

    assert!(
        status.note.is_empty(),
        "the opening notice does not occupy the strip"
    );
    assert!(
        status.has_details,
        "the notice remains in the details history"
    );
    let (_, right) = bottom_bar_texts(&status);
    assert!(
        !right
            .iter()
            .any(|text| text == &emuterra_session::tr!("status.details")),
        "the status line has no Details cell"
    );
}

#[test]
fn local_status_and_renderer_have_no_separator_after_the_session_name() {
    let settings = emuterra_session::Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let bar = layout((1400, 800), &cfg).status_bar;
    let chrome = strip_paint(StatusStrip {
        endpoint: "Local".into(),
        time: "Renderer: GPU".into(),
        ..StatusStrip::default()
    });

    assert!(
        chrome
            .rects
            .iter()
            .filter(|rect| {
                rect.x >= bar.x
                    && rect.y >= bar.y
                    && rect.x + rect.w <= bar.x + bar.w
                    && rect.y + rect.h <= bar.y + bar.h
            })
            .all(|rect| {
                rect.x == bar.x && rect.y == bar.y && rect.w == bar.w && rect.h == bar.h
            }),
        "the status bar has its background only, with no divider after Local"
    );
}

#[test]
fn shell_dropdown_uses_a_rounded_hairline_and_a_real_chevron_icon() {
    use emuterra_termgpu::image::ImageId;

    let settings = emuterra_session::Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let font = font();
    let l = layout((1400, 800), &cfg);
    let choices = vec!["PowerShell".to_owned()];
    let mut state = chrome_state(StatusStrip::default());
    state.shell_choice_labels = &choices;
    let map = hit_map(&font, &l, &cfg, &state, 0.0);
    let shell = map.shell_choice.as_ref().expect("shell dropdown").band;
    let chevron = emuterra_ui::icons::IconId("chevron_down");
    let mut resolve = |id: emuterra_ui::icons::IconId, _px: u32| {
        ImageId::from_slot(if id == chevron { 1 } else { 0 })
    };
    let chrome = paint(&font, &mut resolve, &l, &cfg, &state, &map);

    assert!(
        !chrome
            .labels
            .iter()
            .any(|label| label.text == "▾" || label.text == "|"),
        "the dropdown indicator is an icon, not a font glyph that can become a stray bar"
    );
    let entry = emuterra_ui::icons::manifest()
        .get(chevron)
        .expect("the dropdown chevron has a manifest entry");
    assert!(
        emuterra_ui::icons::svg_bytes(entry.file).is_some(),
        "the dropdown chevron's SVG is embedded in the build"
    );
    assert!(
        chrome.icons.iter().any(|icon| {
            icon.id == ImageId::from_slot(1).expect("the semantic chevron slot")
                && icon.x >= shell.x
                && icon.y >= shell.y
                && icon.x + icon.w <= shell.x + shell.w
                && icon.y + icon.h <= shell.y + shell.h
        }),
        "the shell control paints its chevron inside its hit band"
    );
    let plate = chrome
        .rects
        .iter()
        .find(|rect| {
            rect.x == shell.x && rect.y == shell.y && rect.w == shell.w && rect.h == shell.h
        })
        .expect("the shell control has its own plate");
    assert!(plate.radius > 0.0, "the dropdown plate has rounded corners");
    assert!(
        (plate.border - 1.0).abs() < 0.01,
        "the dropdown border is a 1 px hairline, got {}",
        plate.border
    );
}

#[test]
fn status_line_has_no_state_box_or_details_cell() {
    let status = StatusStrip {
        connected: Some(true),
        has_details: true,
        endpoint: "web-1".into(),
        ..StatusStrip::default()
    };
    let settings = emuterra_session::Settings::default();
    let cfg = ChromeConfig::from_settings(&settings);
    let bar = layout((1400, 800), &cfg).status_bar;
    let chrome = strip_paint(status);
    assert!(
        !chrome.rects.iter().any(|rect| {
            rect.y >= bar.y
                && rect.y < bar.y + bar.h
                && (rect.color == cfg.success || rect.color == cfg.danger)
        }),
        "connection state is not drawn as a box at the status line's left edge"
    );
    assert!(
        !chrome
            .labels
            .iter()
            .any(|label| label.text == emuterra_session::tr!("status.details")),
        "Details is absent from the status line"
    );
}

#[test]
fn active_session_status_omits_working_directory_and_reports_renderer() {
    let settings = emuterra_session::Settings::default();
    let app = emuterra_ui::app::TerminalApp::with_session(
        "demo",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("local shell starts"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    );
    let status = app.status_strip("12:04");

    assert!(
        status.path.is_none(),
        "the default strip does not expose a working directory"
    );
    let renderer = if emuterra_ui::software::forced_cpu_path().is_some()
        || emuterra_ui::software::gpu_adapter().is_none()
    {
        "CPU"
    } else {
        "GPU"
    };
    assert_eq!(
        status.time,
        emuterra_session::tr!("status.renderer", "name" => renderer),
        "the right edge names the renderer concisely, not a ticking clock or device model"
    );
}

#[test]
fn the_legacy_cell_names_the_algorithm_and_the_pointer_over_it_hits_it() {
    let strip = StatusStrip {
        legacy: Some("3des-cbc".into()),
        ..ssh_strip()
    };
    assert_eq!(
        emuterra_ui::chrome::status_cell_name(&strip, emuterra_ui::chrome::StatusCellKind::Legacy),
        Some("legacy algorithm in use: 3des-cbc".to_string())
    );
    let (hit, _) = hit_over_label(strip, "\u{26a0} legacy");
    assert_eq!(hit, emuterra_ui::chrome::Hit::StatusLegacy);
}

#[test]
fn running_tunnels_are_a_cell_only_when_there_is_at_least_one() {
    let (_, none) = bottom_bar_texts(&ssh_strip());
    assert_eq!(none, vec!["12:04".to_string()]);

    let strip = StatusStrip {
        tunnels: 2,
        recording: None,
        latency_ms: Some(23),
        legacy: Some("ssh-rsa".into()),
        ..ssh_strip()
    };
    // Reading order: the warning, the tunnels, the latency, the clock.
    assert_eq!(
        strip_labels(strip.clone()),
        vec!["web-1", "\u{26a0} legacy", "tunnels: 2", "23 ms", "12:04"]
    );
    assert_eq!(
        emuterra_ui::chrome::status_cell_name(&strip, emuterra_ui::chrome::StatusCellKind::Tunnels),
        Some("2 running tunnels; click to open the Tunnels panel".to_string())
    );
    let (hit, _) = hit_over_label(strip, "tunnels: 2");
    assert_eq!(hit, emuterra_ui::chrome::Hit::StatusTunnels);
}
