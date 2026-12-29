//! The search strip's **offscreen pictures** — both themes, both catalogues.
//!
//! ## Why this file installs a catalogue
//!
//! The strip's right-hand text is the count **and** the scope of the search, and both
//! are the catalogue's sentences. A picture of the Serbian strip therefore needs the
//! Serbian translator, which is one process-wide value — so this module lives in the
//! `language` binary and holds [`crate::language`]'s lock, the rule that group's own
//! header states.
//!
//! ## What a picture here is, and what it is not
//!
//! The frame is the **product's own description of the chrome**
//! ([`TerminalApp::paint_frame`], the same step a real frame takes on the way to the
//! surface) drawn by the **product's own CPU renderer**
//! ([`SoftwareRenderer::render_window`]), and written with
//! [`emuterra_ui::capture::write_ppm`].
//!
//! **It is not a swapchain readback of a live window.** A windowless frame has no icon
//! store, so the one icon in this strip — the magnifier at its left end — arrives as the
//! painter's documented fallback (the initial on a plate). Everything the claim is about
//! is the real thing: the field's room, the two chips and their pressed backgrounds, the
//! count and scope text, and the three buttons at the right-hand end.
//!
//! ## How they are taken
//!
//! ```text
//! EMUTERRA_SEARCH_STRIP_CAPTURE_DIR=/tmp/strip cargo test -p emuterra-ui \
//!   --test language search_strip_pictures -- --exact
//! ```
//!
//! With the variable unset the same test still paints all five scenes and asserts what
//! each one shows, so the gate runs the code path even where no picture is owed, and a
//! scene that stopped drawing fails instead of silently not being written.

use emuterra_session::i18n::Translator;
use emuterra_session::Settings;
use emuterra_termgpu::software::{SoftwareFrame, SoftwareRenderer};
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::chrome;
use emuterra_ui::TerminalApp;

/// The size the no-scroll rule is written at.
const SIZE: (u32, u32) = (1169, 635);

/// The narrow one: what a split leaves a pane.
const NARROW: (u32, u32) = (620, 500);

/// `(name, theme, language, narrow?)`, one picture each.
const SCENES: [(&str, &str, &str, bool); 5] = [
    ("search-strip-dark-en", "emuterra-dark", "en", false),
    ("search-strip-dark-sr", "emuterra-dark", "sr-Latn", false),
    ("search-strip-light-en", "emuterra-light", "en", false),
    ("search-strip-light-sr", "emuterra-light", "sr-Latn", false),
    ("search-strip-dark-en-narrow", "emuterra-dark", "en", true),
];

/// A window whose grid holds `rows` lines of `MARK-nnn`, its search open on `MARK`,
/// one match walked older, and **both** mode chips turned on — the state with the most
/// to show: a needle, a count, a scope, two pressed chips and three buttons.
fn a_searching_window(theme: &str, rows: usize) -> (Settings, TerminalApp) {
    let mut s = Settings::default();
    s.set("ui.theme", theme).expect("ui.theme is a choice");
    // A finite bound, because the scope sentence is part of what is pictured.
    s.set("ui.search_max_rows", "500")
        .expect("ui.search_max_rows is an integer");
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(&s);
    let metrics = RenderMetrics::from_settings_and_font(&s, &faces.terminal);
    let mut app = TerminalApp::with_session(
        "search-strip-pictures",
        emuterra_ui::session::Session::spawn_local_with(&s, None, 80, 24).expect("a local shell"),
        metrics,
        faces,
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        chrome::ChromeConfig::from_settings(&s),
    );
    {
        let terminal = app
            .active_session_mut()
            .expect("a pane with a session")
            .terminal_mut();
        for i in 0..rows {
            terminal.advance(format!("MARK-{i:03}\r\n").as_bytes());
        }
    }
    app.toggle_search();
    app.search_field_mut().set_text("MARK");
    assert!(app.run_search(), "the fixture's needle is found");
    assert!(
        app.advance_search(true),
        "and one match older is the current one"
    );
    app.toggle_search_regex();
    app.toggle_search_case();
    (s, app)
}

/// The scene as pixels: the window's own painted frame through the CPU renderer.
fn picture(s: &Settings, app: &mut TerminalApp, size: (u32, u32)) -> Vec<u8> {
    let painted = app.paint_frame(size);
    let snapshot = app
        .active_session()
        .map(|session| emuterra_termcore::Snapshot::of(session.terminal().grid()))
        .expect("the fixture has a pane");
    let metrics = RenderMetrics::from_settings(s);
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(s);
    let mut renderer = SoftwareRenderer::new(metrics, faces.clone());
    // The chrome's own two faces: the labels above are drawn with `FaceId::UI`, and a
    // renderer left on its terminal face would picture a window the product does not
    // draw — the defect `resolve_faces`'s own doc names for the gallery's binary.
    renderer.set_ui_faces(faces.ui.clone(), faces.ui_strong.clone());
    let frame = SoftwareFrame {
        size,
        origin: painted.origin,
        background: painted.background,
        cursor_rects: &[],
    };
    let fb = renderer.render_window(&snapshot, &frame, &painted);
    fb.rgba.clone()
}

/// The strip's slots at this size, for the written record beside the pictures.
fn record(
    s: &Settings,
    app: &mut TerminalApp,
    size: (u32, u32),
) -> (chrome::Band, chrome::SearchSlots, Option<String>) {
    let cfg = chrome::ChromeConfig::from_settings(s);
    let l = chrome::layout(size, &cfg);
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(s);
    let m = chrome::Measurer::new(&faces.ui, cfg.font_px);
    let count = chrome::search_bar_text(app.search_position(), cfg.search_max_rows);
    let bar = chrome::search_bar(&l, &cfg, &m, app.search_field().value(), count.as_deref())
        .expect("the strip is drawn");
    let slots = chrome::search_slots(chrome::search_inner(bar), &cfg, &m, count.as_deref());
    (bar, slots, count)
}

#[test]
fn search_strip_pictures() {
    let _language = crate::language::hold();
    let out = std::env::var("EMUTERRA_SEARCH_STRIP_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .ok();
    if let Some(dir) = out.as_ref() {
        std::fs::create_dir_all(dir).expect("the capture directory can be made");
    }
    let mut report = String::from(
        "The search strip, painted offscreen by the product's own painter and CPU\n\
         renderer, in both themes and both catalogues. The numbers are the frame's own\n\
         slots; `count` is the right-hand text the strip shows. The pictures are the\n\
         same frames at the sizes named.\n\n",
    );
    for (name, theme, language, narrow) in SCENES {
        let _installed = _language.install(Translator::for_language(language));
        let size = if narrow { NARROW } else { SIZE };
        let (s, mut app) = a_searching_window(theme, if narrow { 240 } else { 320 });
        let painted = app.paint_frame(size);
        let texts: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
        let map = app.hit_map();
        let (bar, slots, count) = record(&s, &mut app, size);
        // Both chips are drawn, in both themes, and the strip's buttons are targets
        // inside the plate.
        for mark in [".*", "Aa"] {
            assert!(
                texts.contains(&mark),
                "{name}: the `{mark}` chip is not drawn: {texts:?}"
            );
        }
        for (what, spot) in [
            ("previous", map.search_prev.as_ref()),
            ("next", map.search_next.as_ref()),
            ("close", map.search_close.as_ref()),
        ] {
            let band = spot
                .unwrap_or_else(|| panic!("{name}: no {what} target"))
                .band;
            assert!(
                !band.is_empty() && band.x >= bar.x && band.x + band.w <= bar.x + bar.w + 0.01,
                "{name}: {what} is outside the strip: {band:?} in {bar:?}"
            );
        }
        if narrow {
            assert!(
                slots.count_x.is_none(),
                "{name}: a narrow pane kept the status text and lost a control instead"
            );
        } else {
            assert!(
                slots.count_x.is_some(),
                "{name}: a wide pane shows the count and the scope: {count:?}"
            );
        }
        report.push_str(&format!(
            "{name} — {theme}, {language}, {size:?}\n  \
             strip x={:.1} y={:.1} w={:.1} h={:.1}\n  \
             field w={:.1}  chips .* [{:.1}..{:.1}] Aa [{:.1}..{:.1}]\n  \
             buttons prev [{:.1}..{:.1}] next [{:.1}..{:.1}] close [{:.1}..{:.1}]\n  \
             count: {:?}\n\n",
            bar.x,
            bar.y,
            bar.w,
            bar.h,
            slots.field_w,
            slots.regex.x,
            slots.regex.x + slots.regex.w,
            slots.case.x,
            slots.case.x + slots.case.w,
            slots.prev.x,
            slots.prev.x + slots.prev.w,
            slots.next.x,
            slots.next.x + slots.next.w,
            slots.close.x,
            slots.close.x + slots.close.w,
            count.as_deref().unwrap_or(""),
        ));
        if let Some(dir) = out.as_ref() {
            let rgba = picture(&s, &mut app, size);
            emuterra_ui::capture::write_ppm(
                &dir.join(format!("{name}.ppm")),
                size.0,
                size.1,
                &rgba,
            )
            .expect("the picture can be written");
        }
    }
    if let Some(dir) = out {
        // The report ends with **one** newline: a file with a blank line at its end
        // is a file `git diff --check` refuses.
        let trimmed = report.trim_end().to_string();
        std::fs::write(
            dir.join("search-strip-geometry.txt"),
            format!("{trimmed}\n"),
        )
        .expect("the geometry record can be written");
    }
    // The report is the test's own output, so a run without the capture variable still
    // says what the five scenes measured.
    println!("{report}");
}
