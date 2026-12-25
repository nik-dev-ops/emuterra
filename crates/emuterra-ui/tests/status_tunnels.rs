//! The status strip's tunnel count, through the window: the number is the panel's
//! count of **running** tunnels, and a click on the cell opens the panel.

use std::sync::{Arc, Mutex};

use emuterra_core::tunnel_runtime::{Reporter, TunnelDriver};
use emuterra_core::tunnels::TunnelFailure;
use emuterra_session::Settings;
use emuterra_termgpu::RenderMetrics;
use emuterra_tunnels::{BoxFuture, TunnelId, TunnelKind, TunnelSpec};
use emuterra_ui::app::{TerminalApp, TunnelSetup};
use emuterra_ui::chrome::{bottom_bar_texts, ChromeConfig, Hit, SideTab};

const SIZE: (u32, u32) = (1200, 800);

#[derive(Default)]
struct FakeDriver {
    starts: Mutex<Vec<TunnelId>>,
}

impl TunnelDriver for FakeDriver {
    fn start(
        self: Arc<Self>,
        id: TunnelId,
        _spec: TunnelSpec,
        _report: Reporter,
    ) -> BoxFuture<'static, Result<(), TunnelFailure>> {
        self.starts.lock().expect("the driver's lock").push(id);
        Box::pin(async move { Ok(()) })
    }

    fn stop(self: Arc<Self>, _id: TunnelId) {}
}

fn an_app() -> TerminalApp {
    let s = Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "tunnels",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_tunnel_setup(TunnelSetup {
        settings: s,
        driver: Arc::new(FakeDriver::default()),
        store: None,
    })
}

fn pump_until(app: &mut TerminalApp, what: impl Fn(&TerminalApp) -> bool, wanted: &str) {
    for _ in 0..400 {
        app.refresh_hits(SIZE);
        if what(app) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the window did not reach {wanted}");
}

#[test]
fn the_strip_counts_running_tunnels_and_a_click_opens_the_panel() {
    let mut app = an_app();
    let spec = TunnelSpec::new("logs", TunnelKind::Local, "web-1")
        .with_bind("127.0.0.1")
        .with_port(8080)
        .with_target("127.0.0.1", 5432);
    assert!(app.add_tunnel(spec));
    pump_until(&mut app, |a| a.tunnel_rows().len() == 1, "the panel's row");

    // Added is not running: no cell.
    assert_eq!(app.status_strip("12:00").tunnels, 0);
    let (_, right) = bottom_bar_texts(&app.status_strip("12:00"));
    assert!(!right.iter().any(|t| t.contains("tunnels")), "{right:?}");

    // Open the Tools tab and press the row's Start.
    let map = app.refresh_hits(SIZE);
    let tab = map
        .side_tabs
        .iter()
        .find(|spot| spot.hit == Hit::SideTab(SideTab::Tools))
        .expect("the Tools tab")
        .band;
    app.click_at(tab.x + tab.w / 2.0, tab.y + tab.h / 2.0);
    let map = app.refresh_hits(SIZE);
    let start = map.tunnel_rows[0].action.band;
    app.click_at(start.x + start.w / 2.0, start.y + start.h / 2.0);
    pump_until(
        &mut app,
        |a| a.status_strip("12:00").tunnels == 1,
        "one running tunnel",
    );
    let (_, right) = bottom_bar_texts(&app.status_strip("12:00"));
    assert!(right.contains(&"tunnels: 1".to_string()), "{right:?}");

    // Go back to the Sessions tab, then click the cell: the Tools tab is open again.
    let map = app.refresh_hits(SIZE);
    let sessions = map
        .side_tabs
        .iter()
        .find(|spot| spot.hit == Hit::SideTab(SideTab::Sessions))
        .expect("the Sessions tab")
        .band;
    app.click_at(sessions.x + sessions.w / 2.0, sessions.y + sessions.h / 2.0);
    assert_eq!(app.side_tab(), SideTab::Sessions);

    let map = app.refresh_hits(SIZE);
    let cell = map
        .status_cells
        .iter()
        .find(|spot| spot.hit == Hit::StatusTunnels)
        .expect("the strip's tunnel cell is a target")
        .band;
    let hit = app.click_at(cell.x + cell.w / 2.0, cell.y + cell.h / 2.0);
    assert_eq!(hit, Hit::StatusTunnels);
    assert_eq!(app.side_tab(), SideTab::Tools, "the click opened the panel");
}

/// The design: **a tunnel's store that refuses the write is said out loud**.
/// **A tunnel's store that refuses the write is said out loud**.
///
/// The tunnel's connection is opened on the tunnels' own worker — not by the
/// terminal's session — so the report of the session's connect says nothing
/// about a tunnel's, and a password that was asked to be remembered and was
/// not is the same news in either place.
#[derive(Default)]
struct ReportingDriver {
    reports: Mutex<Vec<emuterra_core::password::PasswordSaveReport>>,
}

impl TunnelDriver for ReportingDriver {
    fn start(
        self: Arc<Self>,
        _id: TunnelId,
        _spec: TunnelSpec,
        _report: Reporter,
    ) -> BoxFuture<'static, Result<(), TunnelFailure>> {
        Box::pin(async move { Ok(()) })
    }

    fn stop(self: Arc<Self>, _id: TunnelId) {}

    fn password_reports(&self) -> Vec<emuterra_core::password::PasswordSaveReport> {
        std::mem::take(&mut *self.reports.lock().expect("the driver's lock"))
    }
}

/// The window, over a driver that has a verdict to give.
fn an_app_over(driver: Arc<dyn TunnelDriver>) -> TerminalApp {
    let s = Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "tunnels",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&s),
    )
    .with_tunnel_setup(TunnelSetup {
        settings: s,
        driver,
        store: None,
    })
}

#[test]
fn a_tunnel_whose_store_refused_the_write_says_it_on_the_strip() {
    let driver = Arc::new(ReportingDriver::default());
    let mut app = an_app_over(driver.clone() as Arc<dyn TunnelDriver>);

    // The tunnels' own worker committed the password and the store refused.
    driver.reports.lock().expect("the driver's lock").push(
        emuterra_core::password::PasswordSaveReport::StoreFailed {
            target: "tester@192.0.2.10:22".to_string(),
            store: "the encrypted vault file".to_string(),
            reason: "the master password was declined".to_string(),
        },
    );

    assert!(app.tick(), "the frame that says it is drawn");

    // **The strip says it**, in the catalogue's own words and with the
    // store's reason in it — the sentence a person can act on.
    let expected = emuterra_session::i18n::Translator::for_language("en").t_with(
        "status.password-store-failed",
        &[
            ("target", "tester@192.0.2.10:22"),
            ("store", "the encrypted vault file"),
            ("reason", "the master password was declined"),
        ],
    );
    assert_eq!(
        app.note(),
        expected,
        "the status strip does not carry the store's refusal"
    );
    assert!(
        app.notices().iter().any(|notice| notice.text == expected),
        "and neither does the notice that outlives the strip: {:?}",
        app.notices()
    );

    // **Said once**: the report is taken once, so the next frame is quiet.
    app.tick();
    assert_eq!(
        app.note(),
        expected,
        "the sentence stays until something else takes the strip"
    );
}
