//! An inline image is anchored to its text, scrolls with it, goes when the terminal
//! erases the screen, and is never drawn while a page covers the terminal.

use emuterra_termgpu::image::ImageId;
use emuterra_ui::app::TerminalApp;

fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

fn an_app() -> TerminalApp {
    let settings = emuterra_session::Settings::default();
    let session = emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell");
    TerminalApp::with_session(
        "anchor",
        session,
        emuterra_termgpu::RenderMetrics::from_settings(&settings),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings).expect("the bindings parse"),
        60,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings),
    )
}

fn id() -> ImageId {
    ImageId::from_slot(0).unwrap()
}

#[test]
fn the_image_stays_on_its_line_while_the_text_scrolls_and_leaves_with_a_clear() {
    let mut a = an_app();
    // The real shell is not what is under test: its prompt may have scrolled already, so the
    // terminal is reset first and then fed by hand.
    a.active_session_mut()
        .unwrap()
        .terminal_mut()
        .advance(b"\x1bc");
    a.active_session_mut()
        .unwrap()
        .terminal_mut()
        .advance(b"a\r\nb\r\nc\r\n");
    a.anchor_image_for_test(id(), 0, 3, 10.0, 4.0);
    let q = a.image_quads_for_test();
    assert_eq!(q.len(), 1);
    assert_eq!((q[0].col, q[0].row, q[0].rows), (0.0, 3.0, 4.0));
    // More lines scroll the screen; the image moves up by exactly that.
    for _ in 0..24 {
        a.active_session_mut()
            .unwrap()
            .terminal_mut()
            .advance(b"x\r\n");
    }
    let scrolled = a
        .active_session()
        .unwrap()
        .terminal()
        .grid()
        .scrolled_total() as f32;
    assert!(scrolled > 0.0);
    let q = a.image_quads_for_test();
    // Scrolled off the top entirely or clipped: either way, nowhere below its own line.
    if let Some(q) = q.first() {
        assert!(q.row >= 0.0);
        assert!(q.row <= 3.0 - scrolled + 0.001 || q.row == 0.0);
    }
    // And an erase of the screen removes it for good, even after scrolling back.
    a.active_session_mut()
        .unwrap()
        .terminal_mut()
        .advance(b"\x1b[H\x1b[2J");
    assert!(
        a.image_quads_for_test().is_empty(),
        "the image survived `clear`"
    );
    a.active_session_mut()
        .unwrap()
        .terminal_mut()
        .advance(b"\x1bc");
    assert!(a.image_quads_for_test().is_empty(), "the image came back");
}

#[test]
fn an_image_scrolled_half_off_the_top_is_clipped_not_drawn_over_the_chrome() {
    let mut a = an_app();
    a.active_session_mut()
        .unwrap()
        .terminal_mut()
        .advance(b"\x1bc");
    a.anchor_image_for_test(id(), 0, 0, 10.0, 10.0);
    for _ in 0..28 {
        a.active_session_mut()
            .unwrap()
            .terminal_mut()
            .advance(b"x\r\n");
    }
    let scrolled = a
        .active_session()
        .unwrap()
        .terminal()
        .grid()
        .scrolled_total();
    assert!((5..10).contains(&scrolled), "{scrolled}");
    let q = a.image_quads_for_test();
    assert_eq!(q.len(), 1);
    assert_eq!(q[0].row, 0.0);
    assert!((q[0].rows - (10.0 - scrolled as f32)).abs() < 0.001);
    assert!(
        q[0].uv[1] > 0.0,
        "the texture is cropped to the visible part"
    );
}

#[test]
fn a_page_over_the_terminal_hides_every_image() {
    let mut a = an_app();
    a.active_session_mut()
        .unwrap()
        .terminal_mut()
        .advance(b"\x1bc");
    a.anchor_image_for_test(id(), 0, 0, 10.0, 4.0);
    assert_eq!(a.image_quads_for_test().len(), 1);
    assert!(a.show_settings_page());
    assert!(
        a.image_quads_for_test().is_empty(),
        "an image covered the Settings page"
    );
}
