//! Owner rule: a value written through the Settings page (Apply or OK) or
//! `emt config set` reaches the **running** window. Each test writes one
//! group of keys through `apply_setting` — the page's one-key door, which ends
//! in `after_settings_write`, the path the file watcher takes too — and asserts
//! the new behaviour on the same window, without building another.

use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::session::Session;
use emuterra_ui::TerminalApp;

/// A window over a placeholder pane, with a settings file in `dir`.
pub(crate) fn a_window(dir: &std::path::Path) -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    TerminalApp::with_session(
        "hosts",
        Session::placeholder(80, 24),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(
            emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads"),
        ),
        Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        ChromeConfig::from_settings(&settings),
    )
    .with_settings(&settings)
    .with_settings_path(dir.join("settings.toml"))
}

#[test]
fn the_cell_and_the_glyph_curve_follow_a_write() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = a_window(dir.path());
    assert!(app.apply_setting("terminal.line_height", "1.6"));
    assert_eq!(app.metrics.line_height, 1.6);
    let tall = app.metrics.cell_height;
    assert!(app.apply_setting("terminal.line_height", "1.0"));
    assert!(
        app.metrics.cell_height < tall,
        "a lower line is a shorter cell"
    );

    assert!(app.apply_setting("terminal.text_gamma", "1.7"));
    assert_eq!(app.metrics.text_gamma, 1.7);
    assert!(app.apply_setting("terminal.italic_slant", "0.1"));
    assert_eq!(app.metrics.italic_slant, 0.1);
    assert!(app.apply_setting("terminal.bold_is_bright", "true"));
    assert!(app.metrics.bold_is_bright);
    assert!(app.apply_setting("ui.text_gamma", "1.9"));
    assert_eq!(app.metrics.ui_text_gamma, 1.9);
}

#[test]
fn the_interface_scale_follows_a_write() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = a_window(dir.path());
    let before = app.metrics.scale;
    assert!(app.apply_setting("ui.ui_scale", "1.5"));
    assert!((app.metrics.scale - before * 1.5).abs() < 1e-4 || app.metrics.scale == 1.5);
    assert_ne!(app.metrics.scale, before);
}

#[test]
fn the_palette_reaches_the_open_pane_and_the_next_one() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = a_window(dir.path());
    assert!(app.apply_setting("terminal.foreground", "#123456"));
    let mut expected = emuterra_session::Settings::default();
    expected.set("terminal.foreground", "#123456").unwrap();
    let palette = emuterra_termgpu::palette::configured(&expected);
    assert_eq!(app.terminal_config.palette, palette);
    let pane = app.active_session_mut().expect("a pane").terminal_mut();
    assert_eq!(*pane.configured_palette(), palette);
    assert_eq!(*pane.palette(), palette);

    assert!(app.apply_setting("terminal.osc_colors", "off"));
    let pane = app.active_session_mut().expect("a pane").terminal_mut();
    assert_eq!(
        pane.osc_colors(),
        emuterra_termcore::palette::OscColors::Off
    );
}

#[test]
fn the_next_session_gets_the_new_bounds() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = a_window(dir.path());
    assert!(app.apply_setting("terminal.scrollback_lines", "1234"));
    assert_eq!(app.terminal_config.limits.scrollback, 1234);
    assert!(app.apply_setting("terminal.hyperlinks", "false"));
    assert!(!app.terminal_config.hyperlinks);
}

#[test]
fn frame_rate_and_motion_follow_a_write() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = a_window(dir.path());
    assert!(app.apply_setting("terminal.max_fps", "30"));
    assert_eq!(app.max_fps_now(), 30);

    assert!(app.apply_setting("ui.animations", "true"));
    assert!(app.apply_setting("ui.animation_ms", "250"));
    let mut s = emuterra_session::Settings::default();
    s.set("ui.animations", "true").unwrap();
    s.set("ui.animation_ms", "250").unwrap();
    let expected = emuterra_ui::motion::MotionConfig::from_settings(
        &s,
        &emuterra_ui::motion::SystemReducedMotion,
    );
    assert_eq!(app.motion_now(), expected);
    assert!(app.apply_setting("ui.animations", "false"));
    assert!(!app.motion_now().enabled);
}

#[test]
fn the_image_policy_and_limits_follow_a_write() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = a_window(dir.path());
    assert!(app.apply_setting("images.enabled", "false"));
    assert!(!app.image_config_now().enabled);
    assert!(app.apply_setting("images.max_concurrent", "3"));
    assert_eq!(app.image_limits_now().max_concurrent, 3);
    assert!(app.apply_setting("images.max_width_cols", "40"));
    assert_eq!(app.image_limits_now().max_width_cols, 40);
    assert_eq!(app.image_config_now().max_width_cols, 40);
}

#[test]
fn the_layout_save_follows_a_write() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = a_window(dir.path());
    assert!(app.apply_setting("ui.layout_save_debounce_ms", "900"));
    assert_eq!(
        app.layout_quiet_now(),
        std::time::Duration::from_millis(900)
    );
}

/// These were listed as "unverified": the chrome is re-derived on every write,
/// so each follows it. The test is what makes that a fact.
#[test]
fn the_chrome_keys_follow_a_write() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = a_window(dir.path());
    let density = app.chrome.density;
    let other = if format!("{density:?}").to_lowercase().contains("compact") {
        "comfortable"
    } else {
        "compact"
    };
    assert!(app.apply_setting("ui.density", other));
    assert_ne!(app.chrome.density, density);
    assert!(app.apply_setting("ui.split_min_cols", "17"));
    assert_eq!(app.chrome.split_min_cols, 17);
    let regex = app.chrome.search_regex;
    assert!(app.apply_setting("ui.search_regex", if regex { "false" } else { "true" }));
    assert_ne!(app.chrome.search_regex, regex);
    let width = app.chrome.sidebar_width;
    assert!(app.apply_setting("ui.sidebar_width", "333"));
    assert_ne!(app.chrome.sidebar_width, width);
    let bar = app.chrome.toolbar_height;
    assert!(app.apply_setting("ui.toolbar_height", "50"));
    assert_ne!(app.chrome.toolbar_height, bar);
    let row = app.chrome.tree_row_height;
    assert!(app.apply_setting("ui.tree_row_height", "30"));
    assert_ne!(app.chrome.tree_row_height, row);
    // The tree's own icon edge is a render value, so it follows a write like every
    // other chrome key.
    let icon = app.chrome.tree_icon_px;
    assert!(app.apply_setting("ui.tree_icon_px", "24"));
    assert_ne!(app.chrome.tree_icon_px, icon);
}

#[test]
fn the_tree_order_follows_a_write() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = a_window(dir.path());
    assert!(app.apply_setting("ui.sidebar_sort", "name"));
    assert_eq!(
        app.tree_sort(),
        emuterra_session::tree_order::TreeSort::Name
    );
}

#[test]
fn ssh_connection_settings_follow_a_write() {
    use emuterra_ui::app::LiveConnect;
    let dir = tempfile::tempdir().expect("a temp dir");
    let mut app = a_window(dir.path());
    let live = LiveConnect::new(
        &emuterra_session::Settings::default(),
        dir.path().join("bookmarks.toml"),
    );
    app = app.with_live_connect(live.clone());
    let before = live.current();
    assert_ne!(before.connect.max_auth_attempts, 2);

    assert!(app.apply_setting("ssh.max_auth_attempts", "2"));
    assert!(app.apply_setting("ssh.channel_window_size", "1048576"));
    assert!(app.apply_setting("ssh.keepalive_interval_secs", "17"));
    assert!(app.apply_setting("ssh.host_key_changed", "accept-and-log"));
    assert!(app.apply_setting("ssh.sftp_subsystem", "false"));
    assert!(app.apply_setting("sftp.mode", "scp"));
    assert!(app.apply_setting("ssh.control_master", "true"));

    // What the **next connector call** reads.
    let next = live.current();
    assert_eq!(next.connect.max_auth_attempts, 2);
    assert_eq!(
        next.connect.changed_key_policy,
        emuterra_session::host_key_audit::ChangedKeyPolicy::AcceptAndLog
    );
    assert!(!next.sftp_subsystem);
    assert_eq!(next.sftp_mode, "scp");
    assert!(next.control_master);
    // The process-wide values every connect path reads.
    assert_eq!(
        emuterra_core::connect::current_keepalive().0,
        Some(std::time::Duration::from_secs(17))
    );
    assert_eq!(
        emuterra_core::connect::current_connect_tuning().channel_window,
        1_048_576
    );
}

#[test]
fn the_new_key_dialog_starts_on_the_kind_the_setting_names() {
    let dir = tempfile::tempdir().expect("a temp dir");
    let defaults = emuterra_ui::keygen_dialog::Defaults {
        path: dir.path().join("id_ed25519").to_string_lossy().into_owned(),
        ..Default::default()
    };
    let mut settings = emuterra_session::Settings::default();
    settings.set("ssh.keygen_type", "rsa-4096").unwrap();
    // The setting the window starts with.
    let mut app = a_window(dir.path())
        .with_keygen_defaults(defaults)
        .with_settings(&settings);
    let dialog = |app: &mut TerminalApp| {
        assert!(app.open_keygen_dialog());
        app.modal_lines().join("\n")
    };
    let said = dialog(&mut app);
    assert!(said.contains("rsa-4096"), "{said}");
    assert!(
        said.contains("id_rsa-4096"),
        "the file does not fit: {said}"
    );
    // A change while the window runs.
    assert!(app.apply_setting("ssh.keygen_type", "ecdsa-p256"));
    let said = dialog(&mut app);
    assert!(said.contains("ecdsa-p256"), "{said}");
    assert!(
        said.contains("id_ecdsa-p256"),
        "the file does not fit: {said}"
    );
}
