//! The **CPU fallback** is said **once**, and the strip is free of it.
//!
//! ## Why this is its own test binary
//!
//! `winit` allows **one** event loop per process, and
//! `tests/software_fallback.rs` already runs one. A second test that opened a
//! window there would fail with `RecreationAttempt` whatever the product did,
//! so the display test lives in a process of its own — one loop, one claim.
//!
//! ## What is claimed
//!
//! The opening note is composed in `main.rs`, **before** the window exists, and
//! the surface's refusal is discovered when the window is created. The window
//! records the reason on a process-wide value; this drives the application's own
//! `open_window` — not a hand-made window — and asks three things:
//!
//! * the **status strip** does **not** carry the fallback sentence (it did for
//!   the whole session, and a strip that repeats one fact forever is a strip
//!   nobody reads);
//! * the window raises **one notice** with the full sentence and the driver's
//!   own detail; and
//! * the **Diagnostics page** carries the same sentence, in a row of its own.

use emuterra_ui::software;

#[path = "support/private_display.rs"]
mod private_display;

/// A file of the gallery, named from the repository root and not from the
/// working directory.
///
/// The paths this test names are **deliberately missing**, and a relative
/// screenshot path is missing only by accident: `cargo test` happens to start
/// the binary in the crate directory, but a hand-run binary, an IDE or a
/// different runner starts it anywhere, and the question "does this path exist
/// then?" is not this test's to leave open. `env!("CARGO_MANIFEST_DIR")` is
/// baked in at compile time, so the answer is the same in every directory — the
/// same anchoring `gallery_config()` of `emuterra-cli`'s `mcp.rs` and `ai.rs`
/// uses for the very same file.
fn gallery_path(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("ci")
        .join("fixtures")
        .join("demo")
        .join(name)
}

/// A session that says nothing: the test is about the window and the strip,
/// not about a program's output.
struct QuietTransport;

impl emuterra_ui::transport::Transport for QuietTransport {
    fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
    }

    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        Ok(0)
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

/// The bundled face.
fn face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// The application's own `open_window` says the fallback **once**, and the
/// strip does not say it at all.
#[test]
fn the_fallback_is_a_notice_and_a_diagnostics_row() {
    // The window is drawn by the CPU, as it is on the machine this fallback is
    // for. The refusal's record is what the window writes when it discovers
    // the surface cannot present; a machine whose surface presents cannot
    // produce that discovery on demand, so the test writes the same value the
    // window would and proves the half that used to be missing: the
    // application reads it and says it.
    software::force_cpu_path("the test asks for the CPU path");
    software::record_surface_refusal("the surface offers no presentable format");

    let metrics = emuterra_termgpu::RenderMetrics::for_test();
    let faces = emuterra_termgpu::Faces::single(face());
    let session = emuterra_ui::session::Session::from_transport(Box::new(QuietTransport), 40, 12);
    let settings = emuterra_session::Settings::default();
    let mut app = emuterra_ui::TerminalApp::with_session(
        "emuterra",
        session,
        metrics,
        faces,
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        30,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    );
    // The **Diagnostics page** needs to know where the ssh config is. The path
    // is the gallery's own "no such config" — a file that is not there, so the
    // page has no findings of its own and the renderer's row is the only one.
    app = app.with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: gallery_path("no-such-config"),
        bookmarks: gallery_path("no-such-bookmarks"),
        settings_path: None,
        store: std::sync::Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 0,
        clipboard_clear_s: 0,
        clock: std::sync::Arc::new(emuterra_ui::host_details_dialog::SystemClock::new()),
    });

    struct OpensOnce {
        app: Option<emuterra_ui::app::TerminalApp>,
        opened: bool,
        /// The **Diagnostics page**'s rows, read while the loop is still alive.
        rows: Vec<(String, String)>,
    }

    impl winit::application::ApplicationHandler for OpensOnce {
        fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
            let app = self.app.as_mut().expect("the application");
            self.opened = emuterra_ui::app::TerminalApp::open_window(app, event_loop).is_some();
            // The page is opened **here**, while the event loop is still alive:
            // the window asks the loop for a frame when the page opens, and a
            // loop that has already closed has no frame to give.
            if self.opened && app.open_diagnostics_page() {
                let page = app.diagnostics_page().expect("the page is open");
                self.rows = page
                    .rows()
                    .into_iter()
                    .map(|row| (row.location, row.message))
                    .collect();
            }
            event_loop.exit();
        }

        fn window_event(
            &mut self,
            _event_loop: &winit::event_loop::ActiveEventLoop,
            _id: winit::window::WindowId,
            _event: winit::event::WindowEvent,
        ) {
        }
    }

    let mut handler = OpensOnce {
        app: Some(app),
        opened: false,
        rows: Vec::new(),
    };
    // A private display: the test asks for X11, and a window manager is
    // entitled to re-place or lose a window on the person's own display.
    let _display = private_display::PrivateDisplay::start()
        .expect("the test needs an X server without a window manager: install Xvfb");
    let event_loop =
        emuterra_ui::window::build_event_loop_with(emuterra_ui::window::DisplayBackend::X11)
            .expect("the event loop");
    event_loop
        .run_app(&mut handler)
        .expect("the application runs on the CPU path");

    assert!(handler.opened, "the window was created");
    let app = handler.app.expect("the application");

    // **The strip is free of it.**
    let note = app.note().to_string();
    assert!(
        !note.contains("the GPU surface could not be configured"),
        "the strip still carries the fallback: {note}"
    );
    assert!(
        !note.contains("drawn by the CPU"),
        "the strip still carries the fallback: {note}"
    );
    assert!(
        !note.contains("the surface offers no presentable format"),
        "the strip still carries the fallback's detail: {note}"
    );

    // **One notice, with the short fact.**
    let fallback: Vec<String> = app
        .notices()
        .iter()
        .filter(|notice| notice.text.contains("drawn by the CPU"))
        .map(|notice| notice.text.clone())
        .collect();
    assert_eq!(
        fallback.len(),
        1,
        "the fallback is said once and not twice: {fallback:?}"
    );
    assert!(
        !fallback[0].contains("the surface offers no presentable format"),
        "the notice carries the short fact; the detail is on the Diagnostics \
         page: {}",
        fallback[0]
    );

    // **The Diagnostics page carries the full sentence and the detail.**
    let rows = &handler.rows;
    let renderer_row = rows
        .iter()
        .find(|(_, message)| message.contains("the GPU surface could not be configured"))
        .expect("the page has the renderer's row");
    assert!(
        renderer_row
            .1
            .contains("the surface offers no presentable format"),
        "the page's row has to carry the detail: {}",
        renderer_row.1
    );
    assert!(
        renderer_row.1.len() > fallback[0].len(),
        "the page carries the full sentence and the notice the short one: {}",
        renderer_row.1
    );
}

/// The Diagnostics page names the GPU adapter that draws the window, with a
/// fake adapter name; the CPU fallback's sentence still wins when it is there.
#[test]
fn the_diagnostics_renderer_row_says_the_gpu_draws_and_does_not_name_it() {
    use emuterra_ui::diagnostics_page::DiagnosticsPage;
    use emuterra_ui::software::renderer_row_sentence;
    let sentence = renderer_row_sentence(None, Some("Fake GPU 9000 (Vulkan)"));
    assert_eq!(sentence.as_deref(), Some("The GPU draws this window"));
    let page = DiagnosticsPage::new(Vec::new()).with_renderer(sentence);
    let rows = page.rows();
    assert_eq!(rows.len(), 1);
    assert!(
        !rows[0].message.contains("Fake GPU 9000"),
        "the adapter model is not printed"
    );
    // The fallback is the window's truth when it took it.
    assert_eq!(
        renderer_row_sentence(Some("cpu fallback"), Some("Fake")).as_deref(),
        Some("cpu fallback")
    );
    assert_eq!(renderer_row_sentence(None, None), None);
}
