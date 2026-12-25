//! Two modes, and the second is the one that proves anything:
//!
//! * `cargo run -p emuterra-ui --example hello` opens a window and draws
//!   `Hello` until it is closed.
//! * `cargo run -p emuterra-ui --example hello -- --verify` draws a few frames,
//!   **reads its own swapchain back**, prints how many pixels are not the
//!   background, and exits.
//!
//! The second mode exists because this machine has no screenshot tool, and
//! because "the window opened" is a much weaker claim than "something is drawn
//! on the surface". The readback counts pixels on the **real swapchain**, not on
//! an offscreen texture, so it exercises the whole path: window → surface →
//! pipeline → screen.
//!
//! Environment note, measured: this machine's **Wayland** compositor (WSLg)
//! breaks the connection under a sustained run — `Io error: Broken pipe`,
//! [winit#4306](https://github.com/rust-windowing/winit/issues/4306) — so a
//! window is demonstrated over **X11** instead. `ci/gui-demo.sh` does exactly
//! that: it starts a virtual X server and runs this example against it.

use std::process::ExitCode;

/// Frames drawn before the readback, so the swapchain has settled.
const VERIFY_WARMUP_FRAMES: u32 = 4;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verify = args.iter().any(|a| a == "--verify");
    let quiet = args.iter().any(|a| a == "--quiet");

    let mut grid = emuterra_termcore::Grid::new(80, 24);
    for c in "Hello".chars() {
        grid.print(c);
    }

    // The metrics and the frame cap both come from the settings schema:
    // nothing here is a literal that a user could not change in settings.toml.
    let settings = emuterra_session::Settings::default();
    let metrics = emuterra_termgpu::RenderMetrics::from_settings(&settings);
    let max_fps = settings
        .get("terminal.max_fps")
        .and_then(|v| v.as_float())
        .unwrap_or(60.0) as u16;

    // The display server comes from `ui.display_backend`. On this machine it
    // must be `x11`: the Wayland compositor is the winit#4306 failure.
    let backend = settings
        .get("ui.display_backend")
        .and_then(|v| v.as_str())
        .map(emuterra_ui::window::DisplayBackend::from_setting)
        .unwrap_or_default();

    let result = emuterra_ui::run_with_grid_verified(
        backend,
        metrics,
        "emuterra",
        &grid,
        max_fps,
        if verify {
            Some(VERIFY_WARMUP_FRAMES)
        } else {
            None
        },
    );

    match result {
        Ok(Some(proof)) => {
            if !quiet {
                println!(
                    "drawn on the real surface: {} non-background pixels of {} total \
                     after {} frame(s)",
                    proof.non_background_pixels, proof.total_pixels, proof.frames
                );
            }
            if proof.non_background_pixels == 0 {
                eprintln!("nothing was drawn on the surface");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Ok(None) => {
            // No proof was requested: the window ran until it was closed.
            if !quiet {
                println!("the window closed");
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("emuterra could not run the window here: {e}");
            eprintln!(
                "this machine's Wayland compositor cannot sustain a window \
                 (winit#4306); use X11 — see ci/gui-demo.sh"
            );
            ExitCode::FAILURE
        }
    }
}
