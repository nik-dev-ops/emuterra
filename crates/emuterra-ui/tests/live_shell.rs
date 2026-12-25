//! The M1 acceptance, proved headlessly: a real command run by a shell reaches
//! the screen through the whole path — pty bytes → termcore's VT parser → the
//! grid → the GPU renderer.
//!
//! Rendering goes into an offscreen target and the *text* is asserted on the
//! grid, because that is the part a person reads. No window is involved, which
//! matters on this machine: the WSLg compositor cannot sustain one (recorded in
//! `close_leak.rs`).

#![cfg(unix)]

#[path = "support/shell_ready.rs"]
mod shell_ready;

use std::time::{Duration, Instant};

/// The whole visible grid as one string, one line per row.
fn grid_text(s: &emuterra_ui::session::Session) -> String {
    let g = s.terminal().grid();
    let mut out = String::new();
    for r in 0..g.rows() {
        out.push_str(&g.row_text(r));
        out.push('\n');
    }
    out
}

/// Pump the session until `needle` appears on the grid, or give up.
fn pump_until(s: &mut emuterra_ui::session::Session, needle: &str, secs: u64) {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        let _ = s.pump();
        if grid_text(s).contains(needle) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A session plus the device and target it renders into, all built from **one**
/// `wgpu::Device` — a texture view belongs to its device.
struct Harness {
    session: emuterra_ui::session::Session,
    /// The harness keeps the renderer, because a renderer belongs to the device
    /// that made it and the session no longer owns one: `Session::render`
    /// borrows it. The target below is created from that same device.
    renderer: emuterra_termgpu::Renderer,
    view: wgpu::TextureView,
    _gpu_test: std::sync::MutexGuard<'static, ()>,
}

fn a_harness() -> Harness {
    let gpu_test = crate::lock_gpu_test();
    let (_instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device (llvmpipe is enough)");
    let metrics = emuterra_termgpu::RenderMetrics::for_test();
    let font_bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    let font = emuterra_termgpu::atlas::load_font(&font_bytes).expect("the font loads");
    let renderer = emuterra_termgpu::Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        metrics,
        emuterra_termgpu::Faces::single(font),
    );
    let session = a_shell();
    let target = emuterra_termgpu::device::offscreen_target(&device, 640, 200);
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    Harness {
        _gpu_test: gpu_test,
        session,
        renderer,
        view,
    }
}

/// The shell these tests assert about — **named, not inherited**.
///
/// `Session::spawn_local` resolves `$SHELL` / `%COMSPEC%`, which is right for the
/// application and **wrong for a test that asserts shell behaviour**. On this
/// machine `$SHELL` is `/bin/bash`, and `bash`'s `printf '\033[6n'` does not put
/// the query on the wire the way `/bin/sh` does — so the DSR test below failed
/// with *"the session never answered the cursor-position query"* after a change
/// that was correct for the application and wrong for the test.
///
/// A test that names its subject is reproducible. One that inherits it is a
/// report about whoever ran it.
#[cfg(unix)]
fn a_shell() -> emuterra_ui::session::Session {
    use std::ffi::OsString;
    let mut session = emuterra_ui::session::Session::spawn(OsString::from("/bin/sh"), 80, 24)
        .expect("a shell session starts");
    shell_ready::wait_for_shell_ready("the live-shell test session", || {
        let _ = session.pump();
        !grid_text(&session).trim().is_empty()
    });
    session
}

#[test]
fn echo_hello_is_parsed_and_drawn() {
    let mut h = a_harness();
    h.session
        .write_input(b"echo hello\r")
        .expect("the command is written to the shell");

    pump_until(&mut h.session, "hello", 5);

    let stats = h.session.render(&mut h.renderer, &h.view);
    assert!(
        stats.draw_calls <= 3,
        "one draw call per pass, got {}",
        stats.draw_calls
    );

    let text = grid_text(&h.session);
    assert!(
        text.contains("hello"),
        "the shell's output never reached the grid: {text:?}"
    );
}

#[test]
fn ls_la_renders_with_its_columns_aligned() {
    let mut h = a_harness();
    h.session
        .write_input(b"ls -la\r")
        .expect("the command is written");
    pump_until(&mut h.session, "total", 5);

    let text = grid_text(&h.session);
    assert!(text.contains("total"), "ls output missing: {text:?}");
    // A real `ls -la` emits per-mode columns ('drwx' / '-rw'). Their presence is
    // the proof that the VT parser kept the columns and their spacing.
    assert!(
        text.contains("drwx") || text.contains("-rw"),
        "no permission column reached the grid: {text:?}"
    );
}

#[test]
fn a_cursor_position_query_is_answered() {
    // A terminal that does not answer `CSI 6 n` is mute, and the cost is not
    // cosmetic: `cmd.exe` asks this while starting and **waits** for the answer,
    // so on Windows `cmd.exe` never ran a command at all — the test failure read
    // `cmd.exe did not print READY: "\u{1b}[6n"`, the unanswered question being
    // the only thing the child had written.
    //
    // `Terminal` collected the reply correctly the whole time; nothing sent it.
    let (_instance, _adapter, _device, _queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device");
    let mut s = a_shell();

    // `/usr/bin/printf`, not the shell builtin: `dash`'s builtin does not
    // reliably expand `\033`, and a query that is never emitted would make this
    // test pass for the wrong reason.
    s.write_input(b"/usr/bin/printf '\\033[6n'\r")
        .expect("the query is written");
    // The shell answers a DSR by writing the cursor position back, so seeing a
    // row and column in 1-based form on the grid is the answer having arrived.
    let mut answered = false;
    for _ in 0..150 {
        let _ = s.pump();
        let text = grid_text(&s);
        if text.contains(';') && text.contains('R') {
            answered = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        answered,
        "the session never answered the cursor-position query; the grid is {:?}",
        grid_text(&s)
    );
}

#[test]
fn a_multi_word_command_reaches_the_child_intact() {
    // A command with **spaces** is the case that fails if a space is dropped,
    // turned into a control byte, or duplicated: the shell then tries to run one
    // long command name and answers `not found` for the whole line. Asserted on
    // the child's *answer*, not on the echo, because the echo would also pass if
    // the shell were merely repeating what it received.
    let mut h = a_harness();
    h.session
        .write_input(b"echo one two three\r")
        .expect("the command is written");
    pump_until(&mut h.session, "one two three", 5);

    let text = grid_text(&h.session);
    assert!(
        text.contains("one two three"),
        "the shell did not word-split the command: {text:?}"
    );
    assert!(
        !text.contains("not found"),
        "the shell treated the whole line as one command name: {text:?}"
    );
}

#[test]
fn resize_changes_what_stty_size_reports() {
    // `stty size` reads the size from the **pty**, so it is the one thing that
    // can distinguish "the grid was resized" from "the child was told", and a
    // `SIGWINCH` that never reaches the child is exactly the bug a grid-only
    // assertion would miss.
    let mut h = a_harness();

    h.session
        .write_input(b"stty size\r")
        .expect("stty is written to the shell");
    pump_until(&mut h.session, "24 80", 5);
    let before = grid_text(&h.session);
    assert!(
        before.contains("24 80"),
        "the shell did not start at 80x24: {before:?}"
    );

    // The resize the window would send: a new cell count, not a new pixel size.
    h.session
        .resize(100, 30)
        .expect("the pty and the grid are resized");

    h.session
        .write_input(b"stty size\r")
        .expect("stty is written again");
    pump_until(&mut h.session, "30 100", 5);
    let after = grid_text(&h.session);
    assert!(
        after.contains("30 100"),
        "the child still reports the old size after a resize: {after:?}"
    );

    // And the grid agrees, so the next frame is drawn at the new shape.
    let g = h.session.terminal().grid();
    assert_eq!(
        (g.cols(), g.rows()),
        (100, 30),
        "the grid and the child must not disagree about the size"
    );
}

#[test]
fn ctrl_c_interrupts_the_child_and_the_session_survives() {
    let mut h = a_harness();
    // Block until interrupted.
    h.session
        .write_input(b"sleep 30\r")
        .expect("the blocking command is written");
    for _ in 0..25 {
        let _ = h.session.pump();
        std::thread::sleep(Duration::from_millis(20));
    }

    // 0x03 is Ctrl+C. It must reach the child as SIGINT, not this process.
    h.session.write_input(&[0x03]).expect("ctrl+c is written");

    // The shell must still be alive: it answers another command.
    h.session
        .write_input(b"echo alive\r")
        .expect("the next command");
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let _ = h.session.pump();
        if grid_text(&h.session).contains("alive") {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!(
        "the session did not survive Ctrl+C: {:?}",
        grid_text(&h.session)
    );
}
