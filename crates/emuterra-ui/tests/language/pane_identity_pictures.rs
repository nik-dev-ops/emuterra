//! The split panes' **identity headers**, painted offscreen — both themes, both
//! catalogues, both window sizes.
//!
//! ## Why this file installs a catalogue
//!
//! The header's disconnected note is the catalogue's sentence, so a picture of the
//! Serbian quad needs the Serbian translator — one process-wide value. This module
//! therefore lives in the `language` binary and holds [`crate::language`]'s lock,
//! the rule that group's own header states.
//!
//! ## What a picture here is, and what it is not
//!
//! The frame is the **product's own description of the chrome**
//! ([`TerminalApp::paint_frame`], the same step a real frame takes on the way to the
//! surface) drawn by the **product's own CPU renderer**
//! ([`SoftwareRenderer::render_window_grids`], the door a quad of four panes uses) and
//! written with [`emuterra_ui::capture::write_ppm`].
//!
//! **It is not a swapchain readback of a live window.** A windowless frame has no
//! icon store, so the chrome's icons arrive as the painter's documented fallback
//! (the initial on a plate). Everything the claim is about is the real thing: the
//! four headers, their words, the active mark, and the grids below them.
//!
//! The hosts and the serial device are the **demo fixture's** (`pane-identity`):
//! the sessions are the window's own local shells, so no network is touched and no
//! device is opened. The tab's title is left at `Local` for all four panes, which
//! is the point of the finding — the header names the session, never the tab.
//!
//! ## How they are taken
//!
//! ```text
//! EMUTERRA_PANE_IDENTITY_CAPTURE_DIR=target/screenshots/pane-identity \
//!   cargo test -p emuterra-ui --test language pane_identity_pictures -- --exact
//! ```
//!
//! With the variable unset the same test still paints all eight scenes and asserts
//! what each one shows, so the gate runs the code path even where no picture is
//! owed, and a scene that stopped drawing fails instead of silently not being
//! written.

use emuterra_session::i18n::Translator;
use emuterra_session::Settings;
use emuterra_termgpu::pipeline::GridDraw;
use emuterra_termgpu::software::{Framebuffer, SoftwareFrame, SoftwareRenderer};
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::chrome;
use emuterra_ui::TerminalApp;

/// The size the no-scroll rule is written at.
const OWNER: (u32, u32) = (1169, 635);

/// The small one: what a quad leaves each pane when the window is 800×600.
const SMALL: (u32, u32) = (800, 600);

/// `(name, theme, language, size)`, one picture each.
const SCENES: [(&str, &str, &str, (u32, u32)); 8] = [
    ("quad-dark-en-1169x635", "emuterra-dark", "en", OWNER),
    ("quad-dark-sr-1169x635", "emuterra-dark", "sr-Latn", OWNER),
    ("quad-light-en-1169x635", "emuterra-light", "en", OWNER),
    ("quad-light-sr-1169x635", "emuterra-light", "sr-Latn", OWNER),
    ("quad-dark-en-800x600", "emuterra-dark", "en", SMALL),
    ("quad-dark-sr-800x600", "emuterra-dark", "sr-Latn", SMALL),
    ("quad-light-en-800x600", "emuterra-light", "en", SMALL),
    ("quad-light-sr-800x600", "emuterra-light", "sr-Latn", SMALL),
];

/// The quad the finding is about: one tab, four panes, four identities, the
/// sidebar collapsed so the whole width is the panes'.
fn a_quad(theme: &str, size: (u32, u32)) -> (Settings, TerminalApp) {
    let mut s = Settings::default();
    s.set("ui.theme", theme).expect("ui.theme is a choice");
    s.set("ui.sidebar_collapsed", "true")
        .expect("ui.sidebar_collapsed is a switch");
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(&s);
    let metrics = RenderMetrics::from_settings_and_font(&s, &faces.terminal);
    let mut app = TerminalApp::with_session(
        "pane-identity-pictures",
        emuterra_ui::session::Session::spawn_local_with(&s, None, 80, 24).expect("a local shell"),
        metrics,
        faces,
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        chrome::ChromeConfig::from_settings(&s),
    )
    .with_demo_state("pane-identity");
    // A frame at this size first: the cut is made in the geometry the window
    // actually has, and the four programs are resized to it.
    app.refresh_hits(size);
    app.perf.record_frame(std::time::Duration::from_millis(1));
    assert!(
        app.apply_pending_demo_state(),
        "the pane-identity demo state was not applied at {size:?}"
    );
    (s, app)
}

/// The scene as pixels: the window's own painted frame and its **four** grids
/// through the CPU renderer, the active pane first (the caret is its).
fn picture(s: &Settings, app: &mut TerminalApp, size: (u32, u32)) -> Vec<u8> {
    let painted = app.paint_frame(size);
    let drawings = app.pane_drawings(size);
    let active = app.active_pane_index();
    let mut ordered: Vec<&emuterra_ui::app::PaneDrawing> =
        drawings.iter().filter(|d| Some(d.pane) == active).collect();
    ordered.extend(drawings.iter().filter(|d| Some(d.pane) != active));
    let grids: Vec<GridDraw<'_>> = ordered
        .iter()
        .map(|d| GridDraw::plain(&d.snapshot, d.at))
        .collect();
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
    let fb = renderer.render_window_grids(&grids, &frame, &painted);
    fb.rgba.clone()
}

#[test]
fn pane_identity_pictures() {
    let _language = crate::language::hold();
    let out = std::env::var("EMUTERRA_PANE_IDENTITY_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .ok();
    if let Some(dir) = out.as_ref() {
        std::fs::create_dir_all(dir).expect("the capture directory can be made");
    }
    let mut report = String::from(
        "The split panes' identity headers, painted offscreen by the product's own\n\
         painter and CPU renderer, in both themes, both catalogues and both window\n\
         sizes, with the sidebar collapsed. The hosts and the serial device are the\n\
         demo fixture's; the sessions are local shells, so no network is touched.\n\
         `rows` is the grid the pane draws, `band rows` the rows its rectangle holds\n\
         without a header — the difference is the header's own row.\n\n",
    );
    for (name, theme, language, size) in SCENES {
        let _installed = _language.install(Translator::for_language(language));
        let (s, mut app) = a_quad(theme, size);
        let headers = app.pane_headers(size);
        let painted = app.paint_frame(size);
        let texts: Vec<&str> = painted.labels.iter().map(|l| l.text.as_str()).collect();
        let drawings = app.pane_drawings(size);
        let bands = app.pane_bands(size);
        let cfg = chrome::ChromeConfig::from_settings(&s);
        let (_, cell_h) = app.cell_size();
        let header_h = app.pane_header_height();

        assert_eq!(headers.len(), 4, "{name}: four panes, four headers");
        // Every header is **drawn**, and drawn above its own grid.
        for header in &headers {
            assert!(
                texts.contains(&header.text.as_str()),
                "{name}: the header {:?} is not drawn: {texts:?}",
                header.text
            );
            let drawn = drawings
                .iter()
                .find(|d| d.pane == header.pane)
                .expect("the pane is drawn");
            assert!(
                (header.band.y + header.band.h - drawn.at.1).abs() < 0.01,
                "{name}: the grid does not start below the header: {header:?}"
            );
            assert!(
                header.band.y
                    >= bands
                        .iter()
                        .find(|(p, _)| *p == header.pane)
                        .expect("the pane has a band")
                        .1
                        .y,
                "{name}: the header is inside its pane's band: {header:?}"
            );
        }
        // The identities: two hosts (one dropped), the shell, the device.
        let joined = headers
            .iter()
            .map(|h| h.text.as_str())
            .collect::<Vec<&str>>()
            .join(" | ");
        for wanted in ["admin@web-1", "db-1", "COM3"] {
            assert!(
                joined.contains(wanted),
                "{name}: no header names {wanted}: {joined}"
            );
        }
        assert!(
            joined.contains(&app.local_shell_name()),
            "{name}: no header names the local shell: {joined}"
        );
        // The dropped pane says so **in this catalogue's words**.
        let disconnected = emuterra_session::tr!("pane.disconnected");
        let dropped = headers
            .iter()
            .find(|h| h.disconnected)
            .expect("one pane is dropped");
        assert!(
            dropped.text.contains(&disconnected),
            "{name}: the dropped pane does not say {disconnected:?}: {:?}",
            dropped.text
        );
        // Exactly one active mark, and it is text.
        let marked: Vec<usize> = headers
            .iter()
            .filter(|h| h.text.starts_with(chrome::ACTIVE_MARKER))
            .map(|h| h.pane)
            .collect();
        assert_eq!(
            marked,
            vec![app.active_pane_index().expect("an active pane")],
            "{name}: the active mark is on the pane with the keyboard"
        );
        // The grid lost exactly the header's row.
        for (pane, band) in &bands {
            let drawn = drawings
                .iter()
                .find(|d| d.pane == *pane)
                .expect("the pane is drawn");
            let inner = (band.h - 2.0 * cfg.terminal_padding.max(0.0)).max(0.0);
            let with = (((inner - header_h).max(0.0) / cell_h).floor() as usize).max(1);
            let without = ((inner / cell_h).floor() as usize).max(1);
            assert_eq!(
                drawn.snapshot.lines.len(),
                with,
                "{name}: pane {pane}'s grid is not its band minus the header"
            );
            assert_eq!(
                without - with,
                1,
                "{name}: pane {pane}'s header did not cost exactly one row"
            );
        }

        report.push_str(&format!(
            "{name} — {theme}, {language}, {size:?}\n  header height {header_h:.1} px\n"
        ));
        for header in &headers {
            let drawn = drawings
                .iter()
                .find(|d| d.pane == header.pane)
                .expect("the pane is drawn");
            let band = bands
                .iter()
                .find(|(p, _)| *p == header.pane)
                .expect("the pane has a band")
                .1;
            let inner = (band.h - 2.0 * cfg.terminal_padding.max(0.0)).max(0.0);
            report.push_str(&format!(
                "  pane {} — {:?}\n    header x={:.1} y={:.1} w={:.1} h={:.1}\n    \
                 grid at ({:.1}, {:.1}), rows {} of {} ({} cols)\n",
                header.pane,
                header.text,
                header.band.x,
                header.band.y,
                header.band.w,
                header.band.h,
                drawn.at.0,
                drawn.at.1,
                drawn.snapshot.lines.len(),
                (inner / cell_h).floor() as usize,
                drawn.snapshot.cols,
            ));
        }
        report.push('\n');

        // The strip is **painted**, not only described: its plate is the chrome's
        // own surface and there is ink inside it — the words, and the active
        // pane's rule. A header that the painter described and the renderer never
        // drew would pass every assertion above and fail this one.
        let rgba = picture(&s, &mut app, size);
        let plate = Framebuffer::bytes_of(cfg.surface_1);
        for header in &headers {
            let (mut plates, mut ink) = (0usize, 0usize);
            let x0 = header.band.x.max(0.0) as u32;
            let y0 = header.band.y.max(0.0) as u32;
            let x1 = ((header.band.x + header.band.w) as u32).min(size.0);
            let y1 = ((header.band.y + header.band.h) as u32).min(size.1);
            for y in y0..y1 {
                for x in x0..x1 {
                    let at = ((y as usize) * (size.0 as usize) + x as usize) * 4;
                    let px = &rgba[at..at + 4];
                    if px == plate {
                        plates += 1;
                    } else {
                        ink += 1;
                    }
                }
            }
            assert!(
                plates > 0 && ink > 0,
                "{name}: pane {}'s header is not painted ({plates} plate pixels, {ink} ink pixels)",
                header.pane
            );
            report.push_str(&format!(
                "  pane {} painted: {plates} plate pixels, {ink} ink pixels\n",
                header.pane
            ));
        }

        if let Some(dir) = out.as_ref() {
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
        std::fs::write(dir.join("pane-identity-geometry.txt"), report.clone())
            .expect("the geometry record can be written");
    }
    println!("{report}");
}
