//! A failed title bar reaches the status strip.
//!
//! On Windows `theme::apply_title_bar` fails inside the event loop, after the
//! opening note was composed. It records the failure (`theme::record_title_bar_failure`)
//! and the window's tick puts it on the strip. This file hands a synthetic
//! failure in, so the platform-independent half is proved on Linux; the
//! `DwmSetWindowAttribute` call itself compiles only under the Windows clippy.

use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::session::Session;

#[test]
fn a_recorded_title_bar_failure_becomes_the_status_note() {
    let settings = emuterra_session::Settings::default();
    let session = Session::from_transport(Box::new(Quiet), 80, 24);
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::with_session(
        "hosts",
        session,
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font).expect("the font loads"),
        ),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    );
    app.tick();
    assert!(
        !app.note().contains("0x80070057"),
        "a note before any failure"
    );

    emuterra_ui::theme::record_title_bar_failure(
        "the title bar could not be made dark: HRESULT 0x80070057".to_string(),
    );
    assert!(app.tick(), "the tick did not report a frame to draw");
    assert!(
        app.note().contains("0x80070057"),
        "the failure did not reach the note: {:?}",
        app.note()
    );
    assert_eq!(
        emuterra_ui::theme::take_title_bar_failure(),
        None,
        "the failure was left behind and would be said twice"
    );
}

struct Quiet;

impl emuterra_ui::transport::Transport for Quiet {
    fn read(&mut self, _b: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::from(std::io::ErrorKind::WouldBlock))
    }
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        Ok(b.len())
    }
    fn resize(&mut self, _c: u16, _r: u16) -> std::io::Result<()> {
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
