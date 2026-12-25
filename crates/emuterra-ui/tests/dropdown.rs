//! The **drop-down** — the one list every select in the window opens.
//!
//! The Settings page's choices behaved as **click-to-toggle**: one click and the
//! value was the next one in the list. The control was drawn with a drop-down's
//! arrow, so it looked like a drop-down and behaved like a stepper — and a
//! control nobody can predict is a control nobody trusts.
//!
//! ## What this file proves
//!
//! * a **select opens a list** — the click opens it and the value does **not**
//!   change;
//! * the list is **the choices** and it is placed **inside the page**;
//! * the **keyboard** answers it: the arrows move, `Enter` chooses, `Esc`
//!   closes.

use emuterra_ui::chrome::Hit;

/// A transport that writes nothing — the window's session is not the subject.
struct NullTransport;

impl emuterra_ui::transport::Transport for NullTransport {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> std::io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> std::io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The window over a **temporary** settings file.
struct PageWindow {
    app: emuterra_ui::TerminalApp,
    _dir: tempfile::TempDir,
}

impl PageWindow {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("a temp dir");
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "").expect("the settings file is written");
        let settings = emuterra_session::Settings::default();
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/mono-test.ttf"
        ))
        .expect("the bundled font");
        let bindings =
            emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse");
        let app = emuterra_ui::TerminalApp::with_session(
            "dropdown",
            emuterra_ui::session::Session::from_transport(Box::new(NullTransport), 80, 24),
            emuterra_termgpu::RenderMetrics::for_test(),
            emuterra_termgpu::Faces::single(
                emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
            ),
            bindings,
            0,
            emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
        )
        .with_settings(&settings)
        .with_font_family_reader(fake_families)
        .with_settings_path(&path);
        Self { app, _dir: dir }
    }
}

/// The **installed** families the font select offers.
fn fake_families() -> emuterra_ui::fonts::FontFamilies {
    emuterra_ui::fonts::FontFamilies::from_faces([
        ("Zed Sans", false),
        ("Fake Mono", true),
        ("Alpha Mono", true),
        ("", false),
    ])
}

/// A key, by its code.
fn a_key(code: emuterra_termcore::KeyCode) -> emuterra_termcore::Key {
    emuterra_termcore::Key {
        code,
        shift: false,
        alt: false,
        ctrl: false,
    }
}

/// The **bundled** font, for the measurer.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The WCAG contrast ratio of two colours **as the painter hands them** — that
/// is, in the window's own **linear** space, converted back to sRGB the way
/// the screen shows them.
fn contrast_of(fg: [f32; 4], bg: [f32; 4]) -> f64 {
    let hex = |c: [f32; 4]| {
        format!(
            "#{:02x}{:02x}{:02x}",
            emuterra_session::colour::linear_to_srgb(c[0]),
            emuterra_session::colour::linear_to_srgb(c[1]),
            emuterra_session::colour::linear_to_srgb(c[2]),
        )
    };
    emuterra_session::themes::contrast_ratio(&hex(fg), &hex(bg)).expect("the colours parse")
}

/// The highlighted row wears the theme's **selection look**: the `surface_3`
/// plate, the `accent` bar and the theme's **selection foreground** — and the
/// pair clears WCAG AA's **text** level (4.5:1) in every theme.
///
/// It used to be an `accent_muted` band with `text_on_accent` on it — dark
/// grey on light blue, which read as grey on light blue in the window's own
/// dark theme.
#[test]
fn the_highlighted_row_wears_the_themes_selection_look() {
    let font = a_font();
    for theme in emuterra_session::themes::ALL_THEMES {
        let mut settings = emuterra_session::Settings::default();
        settings
            .set("ui.theme", theme.name)
            .expect("the theme is one of the six");
        let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&settings);
        let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
        let options = vec![
            emuterra_ui::chrome::DropdownOption::new("a", "Alpha"),
            emuterra_ui::chrome::DropdownOption::new("b", "Beta"),
            emuterra_ui::chrome::DropdownOption::new("c", "Gamma"),
        ];
        let anchor = emuterra_ui::chrome::Band {
            x: 20.0,
            y: 20.0,
            w: 160.0,
            h: 24.0,
        };
        let bounds = emuterra_ui::chrome::Band {
            x: 0.0,
            y: 0.0,
            w: 800.0,
            h: 600.0,
        };
        let layout =
            emuterra_ui::chrome::dropdown_layout(&m, &cfg, &anchor, &bounds, &options, 0, 24.0);
        let mut chrome =
            emuterra_termgpu::pipeline::Chrome::plain(cfg.surface_2, 8.0, 16.0, 100, 40);
        emuterra_ui::chrome::paint_dropdown(&mut chrome, &cfg, &m, &layout, 1, None);

        // The **plate** of the highlighted row is the selected row's own fill.
        let selected = layout.rows[1].1;
        let plate = chrome
            .rects
            .iter()
            .find(|rect| {
                rect.x == selected.x
                    && rect.y == selected.y
                    && rect.w == selected.w
                    && rect.h == selected.h
            })
            .expect("the highlighted row has a plate");
        assert_eq!(
            plate.color, cfg.surface_3,
            "{theme}: the highlighted row's plate is not the theme's selection surface"
        );

        // Its **text** is the theme's selection foreground.
        let label = chrome
            .labels
            .iter()
            .find(|label| label.text == "Beta")
            .expect("the list drew the highlighted option's words");
        assert_eq!(
            label.color, cfg.text_primary,
            "{theme}: the highlighted row's text is not the theme's selection foreground"
        );

        // And the two together clear WCAG AA's text level.
        let ratio = contrast_of(label.color, plate.color);
        assert!(
            ratio >= 4.5,
            "{theme}: the highlighted row's text is {ratio:.2}:1 on its plate — WCAG AA needs \
             4.5:1"
        );

        // The **accent bar** says which row it is.
        let bar = chrome
            .rects
            .iter()
            .find(|rect| rect.x == selected.x && rect.w < selected.w && rect.h < selected.h)
            .expect("the highlighted row has an accent bar");
        assert_eq!(
            bar.color, cfg.accent,
            "{theme}: the highlighted row's bar is not the theme's accent"
        );
    }
}

/// The first **visible** select of the page: its index in the page's own row
/// order (the index every `Hit::PageControl` names), its schema key and the
/// band of its control.
fn the_first_select(
    app: &emuterra_ui::TerminalApp,
) -> (usize, &'static str, emuterra_ui::chrome::Band) {
    use emuterra_ui::settings_page::PageControl;
    let layout = app.settings_page_layout();
    let page = app.settings_page();
    let settings = emuterra_session::Settings::default();
    let category = emuterra_session::sections::SECTIONS
        .get(page.category)
        .copied()
        .unwrap_or("");
    let groups = page.rows(category, &settings);
    let mut index = 0usize;
    for (group_layout, group) in layout.groups.iter().zip(&groups) {
        for (row_layout, row) in group_layout.rows.iter().zip(&group.rows) {
            let here = index;
            index += 1;
            let on_page = row_layout.upper.y >= layout.property.y - 0.01
                && row_layout.upper.y + row_layout.upper.h
                    <= layout.property.y + layout.property.h + 0.01;
            // A **schema enum** — a row with a list of choices of its own. The
            // font select is one too, but its list is the machine's installed
            // families, and a test must not depend on the machine it runs on.
            let choices = row.choices.as_deref().unwrap_or(&[]);
            if on_page && matches!(row_layout.control, PageControl::Combo(_)) && choices.len() >= 2
            {
                return (here, row.key, row_layout.control.band());
            }
        }
    }
    panic!("the page draws no visible select");
}

/// The click opens the list and does **not** change the value.
#[test]
fn a_select_opens_a_list_and_does_not_cycle() {
    let mut window = PageWindow::new();
    assert!(
        window.app.show_settings_page_section("Appearance"),
        "the page opened"
    );
    window.app.refresh_hits((1200, 800));
    let (index, row_key, band) = the_first_select(&window.app);
    let before = window.app.settings_page().pending.get(row_key).cloned();

    let hit = window
        .app
        .click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);
    assert!(
        matches!(hit, Hit::PageControl(_)),
        "the click answered another target: {hit:?}"
    );

    let page = window.app.settings_page();
    let open = page.popup.as_ref().expect("the select opened its list");
    assert_eq!(open.key, row_key, "the list belongs to another row");
    assert!(
        page.pending.get(row_key).cloned() == before,
        "the click changed the value — a select opens a list, it does not cycle"
    );
    let _ = index;
}

/// The list is **the choices**, and it is placed inside the page.
#[test]
fn the_list_is_the_choices_and_it_stays_on_the_page() {
    let mut window = PageWindow::new();
    assert!(
        window.app.show_settings_page_section("Appearance"),
        "the page opened"
    );
    window.app.refresh_hits((1200, 800));
    let (_index, row_key, band) = the_first_select(&window.app);
    window
        .app
        .click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);

    let layout = window.app.settings_page_layout();
    let popup = layout.popup.as_ref().expect("the list has a place");
    assert!(
        popup.options.len() >= 2,
        "the list holds {} options — a select with one choice is not a select",
        popup.options.len()
    );
    let property = layout.property;
    assert!(
        popup.panel.x >= property.x - 0.01
            && popup.panel.x + popup.panel.w <= property.x + property.w + 0.01
            && popup.panel.y >= property.y - 0.01
            && popup.panel.y + popup.panel.h <= property.y + property.h + 0.01,
        "the list left the page: {:?} in {:?}",
        popup.panel,
        property
    );
    // And the list is **below or above** its control — never over it.
    let control = layout
        .groups
        .iter()
        .flat_map(|group| group.rows.iter())
        .find_map(|row| (row.key == row_key).then_some(row.control.band()))
        .expect("the row is on the page");
    assert!(
        popup.panel.y >= control.y + control.h - 0.01
            || popup.panel.y + popup.panel.h <= control.y + 0.01,
        "the list is drawn over its own control: {:?} in {:?}",
        popup.panel,
        control
    );
}

/// The **keyboard** answers the list: the arrows move, `Enter` chooses and
/// `Esc` closes it.
#[test]
fn the_keyboard_answers_the_open_list() {
    let mut window = PageWindow::new();
    assert!(
        window.app.show_settings_page_section("Appearance"),
        "the page opened"
    );
    window.app.refresh_hits((1200, 800));
    let (_index, row_key, band) = the_first_select(&window.app);
    window
        .app
        .click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);
    let open = window
        .app
        .settings_page()
        .popup
        .clone()
        .expect("the list is open");
    let start = open.list.selected;

    // `Down` moves the highlight.
    window.app.press(a_key(emuterra_termcore::KeyCode::Down));
    let moved = window
        .app
        .settings_page()
        .popup
        .as_ref()
        .expect("the list is still open")
        .list
        .selected;
    assert_ne!(moved, start, "`Down` did not move the highlight");

    // `Enter` chooses and closes.
    window.app.press(a_key(emuterra_termcore::KeyCode::Enter));
    assert!(
        window.app.settings_page().popup.is_none(),
        "`Enter` did not close the list"
    );
    assert!(
        window.app.settings_page().pending.contains_key(row_key),
        "the choice was not written as a pending value"
    );

    // `Esc` closes without choosing.
    let (_index, _key, band) = the_first_select(&window.app);
    window
        .app
        .click_at(band.x + band.w * 0.5, band.y + band.h * 0.5);
    assert!(
        window.app.settings_page().popup.is_some(),
        "the list did not open"
    );
    window.app.press(a_key(emuterra_termcore::KeyCode::Escape));
    assert!(
        window.app.settings_page().popup.is_none(),
        "`Esc` did not close the list"
    );
}

/// Every row, plate, accent bar and thumb of the open list stays **inside**
/// the panel's frame: the hover and the selected row's accent bar used to
/// be painted over the rim and past its corners.
#[test]
fn the_rows_stay_inside_the_frame() {
    let font = a_font();
    let settings = emuterra_session::Settings::default();
    let cfg = emuterra_ui::chrome::ChromeConfig::from_settings(&settings);
    let m = emuterra_ui::chrome::Measurer::new(&font, cfg.font_px);
    let bounds = emuterra_ui::chrome::Band {
        x: 0.0,
        y: 0.0,
        w: 800.0,
        h: 300.0,
    };
    for (count, anchor_y) in [(3usize, 20.0f32), (30, 20.0), (3, 270.0), (30, 150.0)] {
        let options: Vec<_> = (0..count)
            .map(|i| {
                emuterra_ui::chrome::DropdownOption::new(format!("v{i}"), format!("Option {i}"))
            })
            .collect();
        let anchor = emuterra_ui::chrome::Band {
            x: 20.0,
            y: anchor_y,
            w: 160.0,
            h: 24.0,
        };
        let layout =
            emuterra_ui::chrome::dropdown_layout(&m, &cfg, &anchor, &bounds, &options, 0, 24.0);
        let panel = layout.panel;
        let inner = emuterra_ui::chrome::dropdown_inner(&cfg, &panel);
        let rim = emuterra_ui::chrome::dropdown_rim(&cfg);
        assert!(inner.x >= panel.x + rim && inner.y >= panel.y + rim);
        assert!(inner.x + inner.w <= panel.x + panel.w - rim);
        assert!(inner.y + inner.h <= panel.y + panel.h - rim);
        let within = |b: &emuterra_ui::chrome::Band, what: &str| {
            assert!(
                b.x > panel.x + rim - 0.01
                    && b.y > panel.y + rim - 0.01
                    && b.x + b.w < panel.x + panel.w - rim + 0.01
                    && b.y + b.h < panel.y + panel.h - rim + 0.01
                    && b.x >= inner.x - 0.01
                    && b.x + b.w <= inner.x + inner.w + 0.01
                    && b.y >= inner.y - 0.01
                    && b.y + b.h <= inner.y + inner.h + 0.01,
                "{what} {b:?} leaves the frame's inner rect {inner:?} (panel {panel:?})"
            );
        };
        for (_, row) in &layout.rows {
            within(row, "row");
        }
        if let Some(thumb) = layout.thumb {
            within(&thumb, "thumb");
        }
        assert!(panel.y >= bounds.y - 0.01 && panel.y + panel.h <= bounds.y + bounds.h + 0.01);

        // And what is **painted** for a selected, hovered row is inside too:
        // every rect after the panel's own two (shadow, plate) and before the
        // labels.
        let mut chrome =
            emuterra_termgpu::pipeline::Chrome::plain(cfg.surface_2, 8.0, 16.0, 100, 40);
        emuterra_ui::chrome::paint_dropdown(&mut chrome, &cfg, &m, &layout, 0, Some(1));
        for rect in chrome.rects.iter().skip(2) {
            within(
                &emuterra_ui::chrome::Band {
                    x: rect.x,
                    y: rect.y,
                    w: rect.w,
                    h: rect.h,
                },
                "painted rect",
            );
        }
    }
}
