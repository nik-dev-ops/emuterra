//! `ui.dialog_list_rows` written while the window runs sizes the next dialog
//! list. The value is process-wide — dialog builders take no settings — so
//! this lives in the one-thread `serial` group and puts the default back.

use emuterra_ui::app::Bindings;
use emuterra_ui::chrome::ChromeConfig;
use emuterra_ui::session::Session;

#[test]
fn a_written_list_height_sizes_the_next_dialog_list() {
    let _rows = crate::list_rows_lock();
    let dir = tempfile::tempdir().expect("a temp dir");
    let settings = emuterra_session::Settings::default();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let mut app = emuterra_ui::TerminalApp::with_session(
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
    .with_settings_path(dir.path().join("settings.toml"));
    let default = emuterra_ui::modal::list_rows();
    assert!(app.apply_setting("ui.dialog_list_rows", "4"));
    assert_eq!(emuterra_ui::modal::list_rows(), 4);
    emuterra_ui::modal::install_list_rows(&settings);
    assert_eq!(emuterra_ui::modal::list_rows(), default);
}
