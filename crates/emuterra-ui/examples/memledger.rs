//! What the **window's own heap** holds at rest, stage by stage.
//!
//! ## Why this exists
//!
//! `ci/win-idle-breakdown.sh` reads the idle window's working set apart into
//! *image* (the modules mapped into the process) and *non-image* (the heap, the
//! stacks and the driver's private pages), and it says the **software** path — no
//! device, no driver, no swapchain — already holds 86 MiB, of which 63 MiB is
//! non-image.
//!
//! The window cannot answer that: by the time it is on screen every stage has
//! run and the working set is one number. This example runs the **same stages,
//! in the same order,** in a headless process and prints the process's resident
//! size before and after each — so each stage gets its own line, and a cut has a
//! before and an after that takes seconds instead of a 60-second window sample:
//!
//! | stage | what the real window does at it |
//!|---|---|
//!| `settings` | `Settings::default()` — every key of the schema with its default |
//!| `i18n en` | the first catalogue parse, the fallback of every language |
//!| `i18n sr` | the second language, parsed only when a person chose it |
//!| `faces` | `fonts::resolve_faces` — the faces fontdue keeps |
//!| `atlas cpu` | the glyph atlas's host copy, `terminal.atlas_dim` squared |
//!| `grid` | one `termcore` grid with the default scrollback limit |
//!| `framebuffer` | the software path's RGBA framebuffer at a real window size |
//!
//! ## What it is **not**
//!
//! It is not the window's number. The real window also holds winit, the chrome,
//! the IPC server, the installed-family list, the syntax tables and whatever the
//! driver maps, and on the GPU path the device's pages are the larger half. What
//! this example gives is the part that is **ours**, with a name per line, on any
//! machine, quietly.
//!
//! ```text
//! cargo run -p emuterra-ui --example memledger
//! ```
//!
//! Each line is `rss_mib`, `delta_kib` from the previous stage, and what the
//! stage's own value says about its size where it can say it — a catalogue counts
//! its keys, the atlas and the framebuffer state their bytes. The rest is the
//! delta, and the delta is what a cut moves.

use emuterra_session::{
    i18n::{self, Translator},
    Settings,
};
use emuterra_termgpu::{atlas::Atlas, software::Framebuffer};

/// The process's resident size in MiB, or `0.0` where the platform cannot say.
fn rss() -> f64 {
    emuterra_ui::instrument::rss_bytes()
        .map(|b| b as f64 / 1048576.0)
        .unwrap_or(0.0)
}

fn main() {
    let mut prev = rss();
    let mut stage = |name: &str, note: String| {
        let now = rss();
        println!(
            "{name:<12} rss_mib={now:.3} delta_kib={:>9.1}  {note}",
            (now - prev) * 1024.0
        );
        prev = now;
    };

    // Everything built here is kept alive: a stage whose product is dropped
    // returns its memory to the allocator, and the next line would read as a
    // saving that never happened in the window.
    let mut keep: Vec<Box<dyn std::any::Any>> = Vec::new();

    stage("start", String::new());

    // 1. The settings: every key of the schema, with its default value.
    let settings = Settings::default();
    let keys = settings.list().len();
    let file = Settings::dump_schema_static();
    stage(
        "settings",
        format!(
            "{keys} keys, the generated reference is {} KiB",
            file.len() / 1024
        ),
    );
    keep.push(Box::new(settings));
    keep.push(Box::new(file));

    // The entry counts are read from the **text**, not from `builtin()`: that
    // door hands back a cloned catalogue, and a clone of four thousand entries
    // would show up as the next stage's delta and be read as the parse.
    let entries = |language: &str| -> (usize, usize) {
        i18n::builtin_text(language)
            .map(|text| {
                let keys = text
                    .lines()
                    .filter(|l| {
                        let t = l.trim_start();
                        !t.is_empty() && !t.starts_with('#') && t.contains(" = ")
                    })
                    .count();
                (keys, text.len())
            })
            .unwrap_or((0, 0))
    };

    // 2. The English catalogue — always parsed, because it is every language's
    //    fallback.
    let en = Translator::for_language("en");
    let (en_keys, en_text) = entries("en");
    stage(
        "i18n en",
        format!("{en_keys} entries, the source is {} KiB", en_text / 1024),
    );
    keep.push(Box::new(en));

    // 3. The second language: the window parses this one **only** when a person
    //    chose it, and the line is what that choice costs.
    let sr = Translator::for_language("sr-Latn");
    let (sr_keys, sr_text) = entries("sr-Latn");
    stage(
        "i18n sr",
        format!("{sr_keys} entries, the source is {} KiB", sr_text / 1024),
    );
    keep.push(Box::new(sr));

    // 4. The faces fontdue keeps. The **bytes** of a bundled face are in the
    //    executable's image, not the heap; what the heap holds is the parsed
    //    face, which is what this line moves.
    let (faces, _notes) = emuterra_ui::fonts::resolve_faces(&Settings::default());
    stage(
        "faces",
        "the terminal's and the UI's parsed faces".to_string(),
    );
    keep.push(Box::new(faces));

    // 5. The glyph atlas's host copy at the shipped edge: `dim × dim` bytes of
    //    R8 coverage.
    let dim = 2048u32;
    let atlas = Atlas::new(dim);
    stage(
        "atlas cpu",
        format!(
            "dim {dim}, {} KiB of coverage",
            (dim as usize * dim as usize) / 1024
        ),
    );
    keep.push(Box::new(atlas));

    // 6. One terminal grid with the default scrollback limit — what a pane's
    //    history costs before a session has written anything into it.
    let grid = emuterra_termcore::Grid::new(80, 24);
    stage("grid", "80 x 24 with the default scrollback".to_string());
    keep.push(Box::new(grid));

    // 7. The software path's framebuffer at the size a window opens at.
    let (w, h) = (1200u32, 800u32);
    let fb = Framebuffer::filled(w, h, [0.0; 4]);
    stage(
        "framebuffer",
        format!("{w} x {h} RGBA = {} KiB", fb.rgba.len() / 1024),
    );
    keep.push(Box::new(fb));

    stage("end", format!("{} stages held", keep.len()));
}
