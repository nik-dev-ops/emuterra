//! The **software** window: the fallback for a machine with no GPU adapter.
//!
//! ## What this proves
//!
//! Three things, in one program and in the order they matter:
//!
//! 1. A `softbuffer` surface **can** be created on a `winit` window and can present
//!    into it.
//! 2. the **software renderer** draws the same grid the GPU path draws — and
//!    `crates/emuterra-termgpu/tests/software.rs` is the test that compares
//!    the two in pixels;
//! 3. the **chrome** is drawn too — the menu bar's band, its label and the
//!    **status strip**, with the sentence the fallback says on it.
//!
//! The proof line has the **same shape** as the GPU path's, because
//! `ci/gui-demo.sh` reads one format:
//!
//! ```text
//! drawn on the software surface: 2179 non-background pixels of 460800 total
//! ```
//!
//! ## The chrome here is a **description**, not a painter
//!
//! The product's chrome is painted by `emuterra-ui`'s painter, and the CPU
//! path draws **that** description — the same [`emuterra_termgpu::pipeline::Chrome`]
//! the GPU path is handed. This example builds a **small description of its
//! own** (a band, two labels and a status strip) because it has no
//! application state to paint the real chrome from; it is data, not a second
//! painter, and the pixels it produces are compared against the GPU path's in
//! `crates/emuterra-termgpu/tests/software.rs`.
//!
//! ## It is the **same function** the shipped binary uses
//!
//! `emuterra_ui::software::run_software_window` opens the window, draws the
//! grid and returns the proof. The shipped binary's **fallback** opens the
//! *same* window through `crate::window::Window`'s CPU backing, and this
//! example calls the function directly to prove the path works — so the proof
//! and the product are one path and not two.

use std::process::ExitCode;

use emuterra_termgpu::pipeline::{Chrome, FaceId, Label, Rect};

/// The text the window shows.
const TEXT: &str = "Hello from the software renderer";

/// The sentence the fallback says, and the one the status strip carries.
const SENTENCE: &str = "software rendering — no GPU adapter: this machine has no GPU";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let verify = args.iter().any(|a| a == "--verify");

    // The grid, the metrics and the faces: the same three the GPU path is
    // given, read from the schema.
    let mut grid = emuterra_termcore::Grid::new(60, 20);
    for c in TEXT.chars() {
        grid.print(c);
    }

    let settings = emuterra_session::Settings::default();
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(&settings);
    let metrics =
        emuterra_termgpu::RenderMetrics::from_settings_and_font(&settings, &faces.terminal);

    let snap = emuterra_termcore::Snapshot::of(&grid);

    // The **description of the chrome**: a band at the top, a label in it and
    // the status strip at the bottom. Data, and not a painter — the painting
    // is the CPU renderer's job and it is the same one the GPU path uses.
    let chrome = chrome(&metrics);

    match emuterra_ui::software::run_software_window(&snap, metrics, faces, Some(&chrome), verify) {
        Ok(proof) => {
            println!(
                "drawn on the software surface: {} non-background pixels of {} total",
                proof.non_background_pixels, proof.total_pixels
            );
            if proof.non_background_pixels == 0 {
                eprintln!("nothing was drawn on the software surface");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("the software window could not run here: {e}");
            ExitCode::FAILURE
        }
    }
}

/// A small window around the grid: the menu bar's band, its label and the
/// status strip.
fn chrome(metrics: &emuterra_termgpu::RenderMetrics) -> Chrome {
    let cell_height = metrics.cell_height;
    let mut c = Chrome::plain(metrics.background, metrics.cell_width, cell_height, 60, 20);
    c.size = (960.0, 480.0);
    c.origin = (0.0, cell_height);
    c.font_px = 13.0;
    // The **menu bar's band**.
    c.rects.push(Rect::solid(
        0.0,
        0.0,
        960.0,
        cell_height,
        [0.16, 0.17, 0.19, 1.0],
    ));
    c.labels.push(Label::new(
        8.0,
        2.0,
        "Terminal   Sessions   View   Tools   Settings   Help",
        [0.86, 0.88, 0.91, 1.0],
        FaceId::UI,
        13.0,
    ));
    // The **status strip**, with the sentence the fallback says.
    c.rects.push(Rect::solid(
        0.0,
        480.0 - cell_height,
        960.0,
        cell_height,
        [0.13, 0.14, 0.16, 1.0],
    ));
    c.labels.push(Label::new(
        8.0,
        480.0 - cell_height + 2.0,
        SENTENCE,
        [0.95, 0.78, 0.35, 1.0],
        FaceId::UI,
        13.0,
    ));
    c
}
