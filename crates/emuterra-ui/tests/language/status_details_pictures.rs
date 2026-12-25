//! The **status details**, painted offscreen in both catalogues.
//!
//! ## What a picture here is
//!
//! The frame is the **product's own description of the chrome**
//! ([`TerminalApp::paint_frame`]) drawn by the **product's own CPU renderer**
//! ([`SoftwareRenderer::render_window`]) and written with
//! [`emuterra_ui::capture::write_ppm`].
//!
//! ## What the two scenes are
//!
//! * the **strip** — the summary, the `Details` cell and the clock, at the
//!   narrow width with the sidebar **collapsed** (the way a person
//!   reads a strip at 800 pixels);
//! * the **panel** — the whole text of the notes, with the *Copy* action.
//!
//! ## Why this file installs a catalogue
//!
//! The words are the catalogue's, so the Serbian picture needs the Serbian
//! translator, which is one process-wide value. So this module lives in the
//! `language` binary and holds [`crate::language`]'s lock.
//!
//! ## How they are taken
//!
//! ```text
//! EMUTERRA_STATUS_DETAILS_CAPTURE_DIR=target/screenshots/status-details \
//!   cargo test -p emuterra-ui --test language status_details_pictures -- --exact
//! ```

use emuterra_session::i18n::Translator;
use emuterra_session::Settings;
use emuterra_termgpu::software::{SoftwareFrame, SoftwareRenderer};
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::chrome;
use emuterra_ui::TerminalApp;

/// The narrow window the laptop makes.
const SIZE: (u32, u32) = (800, 600);

/// `(name, language)`, one picture each.
const SCENES: [(&str, &str); 2] = [
    ("status-details-en", "en"),
    ("status-details-sr", "sr-Latn"),
];

/// The window the strip belongs to — a headless one, with the bundled font.
///
/// The notes are the **scenes' own**: two refusals and a long notice with a
/// path, in the language of the picture.
fn a_window(language: &str) -> (Settings, TerminalApp) {
    let settings = Settings::default();
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = TerminalApp::new(
        "status-details",
        std::ffi::OsString::from("/bin/sh"),
        RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        chrome::ChromeConfig::from_settings(&settings),
    );
    // The narrow window: the sidebar is **collapsed** first, the way a person
    // reads a strip at 800 pixels — and only then are the notes said, so the
    // strip's own note is the last thing said.
    app.toggle_sidebar();
    let (refusal, keychain) = match language {
        "sr-Latn" => (
            "198.51.100.47: veza je odbijena — host nije odgovorio na portu 22",
            "nijedan sistemski ključenik (Secret Service) ne radi; koristi se trezor u \
             /home/person/.config/emuterra/vault.toml",
        ),
        _ => (
            "198.51.100.47: connection refused — the host did not answer on port 22",
            "no system keychain (Secret Service) is running; using the vault at \
             /home/person/.config/emuterra/vault.toml",
        ),
    };
    app.say_event(refusal);
    app.say_event(keychain);
    (settings, app)
}

/// The scene as pixels: the window's own painted frame through the CPU renderer.
fn picture(s: &Settings, app: &mut TerminalApp, size: (u32, u32)) -> Vec<u8> {
    let painted = app.paint_frame(size);
    let grid = emuterra_termcore::Grid::new(80, 24);
    let snapshot = emuterra_termcore::Snapshot::of(&grid);
    let metrics = RenderMetrics::from_settings(s);
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(s);
    let mut renderer = SoftwareRenderer::new(metrics, faces.clone());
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

/// The strip and the panel, in both catalogues.
#[test]
fn status_details_pictures() {
    let _language = crate::language::hold();
    let out = std::env::var("EMUTERRA_STATUS_DETAILS_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .ok();
    if let Some(dir) = out.as_ref() {
        std::fs::create_dir_all(dir).expect("the capture directory can be made");
    }
    let mut report = String::from(
        "The status details: the quiet strip without a Details cell, and the history panel\n\
         with the whole text, painted offscreen by the product's own painter and CPU\n\
         renderer at 800x600, in both catalogues. The words are the catalogue's own,\n\
         and the bands are the frame's own.\n\n",
    );
    for (name, language) in SCENES {
        let _installed = _language.install(Translator::for_language(language));
        let (s, mut app) = a_window(language);

        // --- the strip: the summary and the **Details** cell ----------------
        app.refresh_hits(SIZE);
        let painted = app.paint_frame(SIZE);
        let texts: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
        let map = app.hit_map();
        assert!(
            map.status_cells
                .iter()
                .all(|spot| spot.hit != chrome::Hit::StatusDetails),
            "{name}: the strip still has a Details cell"
        );
        let label = Translator::for_language(language).t("status.details");
        assert!(
            texts.iter().all(|text| *text != label),
            "{name}: the Details cell is still drawn: {texts:?}"
        );
        report.push_str(&format!(
            "{name} — {language}, {SIZE:?}\n  \
             the strip says: {:?}\n  \
             no Details cell is drawn; history remains available through its panel route.\n\n",
            texts,
        ));
        if let Some(dir) = out.as_ref() {
            let rgba = picture(&s, &mut app, SIZE);
            emuterra_ui::capture::write_ppm(
                &dir.join(format!("{name}-strip.ppm")),
                SIZE.0,
                SIZE.1,
                &rgba,
            )
            .expect("the picture is written");
        }

        // --- the panel: the whole text and the **Copy** action -------------
        app.open_status_details();
        assert!(app.modal_is_open(), "{name}: the details did not open");
        let painted = app.paint_frame(SIZE);
        let texts: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
        assert!(
            texts.iter().any(|text| text.contains("198.51.100.47")),
            "{name}: the panel does not carry the whole message: {texts:?}"
        );
        let copy = Translator::for_language(language).t("button-copy");
        assert!(
            texts.iter().any(|text| *text == copy),
            "{name}: the Copy action is not drawn: {texts:?}"
        );
        report.push_str(&format!(
            "{name} — the panel\n  \
             the whole text: {:?}\n\n",
            texts,
        ));
        if let Some(dir) = out.as_ref() {
            let rgba = picture(&s, &mut app, SIZE);
            emuterra_ui::capture::write_ppm(
                &dir.join(format!("{name}-panel.ppm")),
                SIZE.0,
                SIZE.1,
                &rgba,
            )
            .expect("the picture is written");
        }
    }
    if let Some(dir) = out.as_ref() {
        // One trailing newline: the record is a tracked file, and `git diff
        // --check` refuses a blank line at its end.
        let record = format!("{}\n", report.trim_end());
        std::fs::write(dir.join("labels.txt"), record).expect("the record is written");
    } else {
        println!("{report}");
    }
}
