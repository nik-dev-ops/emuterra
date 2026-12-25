//! Closing a window stops what it started (CODE-A-6).
//!
//! The detach feature makes a second `TerminalApp` in the same process. Closing
//! one of them used to clear its panes and hand the whole app to the router,
//! which kept it until the loop ended: its tunnel thread, runtime and listener
//! stayed alive while the other window ran. The driver here is a fake whose
//! "listener" is a guard held by a task on the tunnel runtime; the guard is
//! dropped only when that runtime goes.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use emuterra_core::tunnel_runtime::{Reporter, TunnelDriver};
use emuterra_core::tunnels::TunnelFailure;
use emuterra_session::bookmarks::{Bookmark, BookmarkStore, TunnelSpec as StoredTunnel};
use emuterra_session::Settings;
use emuterra_termgpu::RenderMetrics;
use emuterra_tunnels::{BoxFuture, TunnelId, TunnelSpec};
use emuterra_ui::app::{TerminalApp, TunnelSetup};
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::tunnel_form::TunnelStorePaths;

/// The listener: alive while the guard is.
struct Listener(Arc<AtomicBool>);

impl Drop for Listener {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// A driver whose tunnels each hold a [`Listener`] on the runtime that opened them.
#[derive(Default)]
struct HoldingDriver {
    opened: AtomicUsize,
    released: Arc<AtomicBool>,
}

impl TunnelDriver for HoldingDriver {
    fn start(
        self: Arc<Self>,
        _id: TunnelId,
        _spec: TunnelSpec,
        _report: Reporter,
    ) -> BoxFuture<'static, Result<(), TunnelFailure>> {
        let released = Arc::clone(&self.released);
        self.opened.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            tokio::spawn(async move {
                let _listener = Listener(released);
                std::future::pending::<()>().await;
            });
            Ok(())
        })
    }

    fn stop(self: Arc<Self>, _id: TunnelId) {}
}

fn a_window(dir: &std::path::Path, driver: Arc<HoldingDriver>) -> TerminalApp {
    let settings = Settings::default();
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let paths = TunnelStorePaths {
        tunnels_file: dir.join("tunnels.toml"),
        settings_file: dir.join("settings.toml"),
    };
    let bookmarks = dir.join("bookmarks.toml");
    BookmarkStore::with_settings(bookmarks.clone(), paths.settings_file.clone())
        .upsert(Bookmark {
            name: "web-1".to_string(),
            hostname: "192.0.2.10".to_string(),
            tunnels: vec![StoredTunnel {
                name: "logs".to_string(),
                kind: "local".to_string(),
                bind: "127.0.0.1".to_string(),
                local_port: 8080,
                remote_host: "127.0.0.1".to_string(),
                remote_port: 5432,
                autostart: true,
                label: "logs".to_string(),
                exit_on_failure: false,
                gateway_ports: false,
                socks_user: String::new(),
                passthrough: Default::default(),
            }],
            ..Bookmark::default()
        })
        .expect("the bookmark is written");
    TerminalApp::with_session(
        "shutdown",
        emuterra_ui::session::Session::placeholder(80, 24),
        RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads"),
        ),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        0,
        ChromeConfig::from_settings(&settings),
    )
    .with_tunnel_setup(TunnelSetup {
        settings,
        driver,
        store: Some(paths.clone()),
    })
    .with_host_source(emuterra_ui::host_details_dialog::HostSource {
        ssh_config: dir.join("ssh_config"),
        bookmarks,
        settings_path: Some(paths.settings_file),
        store: Arc::new(emuterra_secrets::MemoryStore::new()),
        agent: None,
        reveal_s: 30,
        clipboard_clear_s: 60,
        clock: Arc::new(emuterra_ui::host_details_dialog::TestClock::new()),
    })
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    for _ in 0..400 {
        if done() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn closing_a_window_stops_its_workers_and_releases_tunnels() {
    let dir_a = tempfile::tempdir().expect("a temp dir");
    let dir_b = tempfile::tempdir().expect("a temp dir");
    let driver_a = Arc::new(HoldingDriver::default());
    let driver_b = Arc::new(HoldingDriver::default());
    let mut window_a = a_window(dir_a.path(), Arc::clone(&driver_a));
    let mut window_b = a_window(dir_b.path(), Arc::clone(&driver_b));
    assert!(window_a.start_bookmark_tunnels("web-1", 0));
    assert!(window_b.start_bookmark_tunnels("web-1", 0));
    wait_for("both tunnels to open", || {
        driver_a.opened.load(Ordering::SeqCst) == 1 && driver_b.opened.load(Ordering::SeqCst) == 1
    });

    // Close window B; the router keeps nothing alive on purpose here — the app
    // value stays in scope, as it did in `Windows.closed`.
    let outcome = window_b.on_window_event(winit::event::WindowEvent::CloseRequested);
    assert!(matches!(
        outcome,
        emuterra_ui::windows::RoutedOutcome::Close
    ));

    wait_for("window B's tunnel listener to be released", || {
        driver_b.released.load(Ordering::SeqCst)
    });
    assert!(
        !driver_a.released.load(Ordering::SeqCst),
        "the other window's tunnel is untouched"
    );
    drop(window_b);
    drop(window_a);
}
