//! "The window opens and closes without a handle leak" — the window half, and
//! what this environment can measure.
//!
//! ## Why this file is small, and what it does not pretend to do
//!
//! The criterion's literal wording is many windows opened and closed. That is
//! **not measurable on this machine**, and the reason is an upstream bug rather
//! than a design choice:
//!
//! * winit allows exactly one event loop per process, and a window may only be
//!   created from a *running* loop, so "ten cycles" means ten windows in one
//!   loop.
//! * On this WSLg VM that loop **breaks the compositor connection** as soon as
//!   it is used repeatedly: `Io error: Broken pipe (os error 32)`, reproduced
//!   here at two windows, at four, at twenty-four frames. This is
//!   [winit#4306](https://github.com/rust-windowing/winit/issues/4306) —
//!   "WSL2 Wayland segmentation fault", reported as reproducible **only on WSL**
//!   with a basic windowed winit 0.30 app.
//! * Per [winit#4267](https://github.com/rust-windowing/winit/issues/4267) the
//!   event loop *is* the display connection, and recovering from a lost one "is
//!   not possible at all on X11/Wayland".
//!
//! So the many-windows claim is recorded as a **boundary with its reproduction**
//! rather than quietly dropped or asserted through a weakened tolerance. What
//! *is* asserted here is what is both true here and Emuterra's to keep.
//!
//! ## What is asserted here, and what it is worth
//!
//! 1. **a window opens, draws a frame and closes through the production
//!    `ApplicationHandler` path** — the lifecycle works, including the drop
//!    order that matters (surface before device);
//! 2. **the descriptor cost of that is at most winit's own memfd.** Those
//!    descriptors are `smithay-client-toolkit` / `wayland-cursor-rs` shared
//!    memory: the Wayland drawing model is memfd-based (the Smithay handbook
//!    states this and adds that "file descriptor leaks are a real thing"), and a
//!    plain winit program with no wgpu reproduces them.
//!
//! The renderer, the device, the queue and the atlas — everything this project
//! owns — are measured **deterministically and without a window** in
//! `crates/emuterra-termgpu/tests/device_leak.rs`: 200 offscreen frames, an
//! identical descriptor count, no compositor involved. Between the two files,
//! "no leak of our own" is measured rather than asserted.

#![cfg(target_os = "linux")]

use std::time::Duration;

fn fd_count() -> usize {
    std::fs::read_dir("/proc/self/fd")
        .expect("/proc/self/fd exists on Linux")
        .count()
}

fn test_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font is in assets/fonts");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the bundled font loads")
}

fn hello_grid() -> emuterra_termcore::Grid {
    let mut grid = emuterra_termcore::Grid::new(80, 24);
    for c in "Hello".chars() {
        grid.print(c);
    }
    grid
}

/// A window opens, draws and closes — and costs no more than winit's own memfd.
#[test]
fn the_window_opens_draws_and_closes() {
    let before = fd_count();

    // One window, one frame, closed: the smallest run that exercises the whole
    // path (loop → resumed → window → surface → device → present → drop).
    emuterra_ui::with_a_window_for_frames(
        emuterra_termgpu::RenderMetrics::for_test(),
        "emuterra",
        emuterra_termgpu::Faces::single(test_font()),
        hello_grid(),
        &mut |_frame, _count| {},
    )
    .expect("the window opens, draws and closes on this display");

    // Let the compositor finish releasing the window's buffers.
    std::thread::sleep(Duration::from_millis(300));
    let after = fd_count();

    // One memfd per window is winit's own cost and is expected here. The margin
    // of one absorbs a lazily-released descriptor without hiding a second leak.
    assert!(
        after <= before + 2,
        "emuterra leaked descriptors over one window: {before} before, {after} after"
    );
}
