//! The syntax highlighting, **in the pixels**.
//!
//! ## What this file is, and what it is not
//!
//! Every other test of the feature asks whether the **spans** are right: which
//! columns a word covers and which slot it is in. That is the right question for
//! the engine, and it says **nothing** about what a person sees.
//!
//! This file goes the whole way: bytes → the window's own spans → the real
//! pipeline → the framebuffer → the bytes a person would see. `llvmpipe` is a
//! software adapter and that is enough: the question is which colour reaches
//! the texture, not how fast it gets there.
//!
//! ## Why the claims are made by **comparing two frames**
//!
//! Because a cell's pixels cannot be indexed: the test face's `#` does not sit
//! inside its 10-px cell, so "the pixels of cell 3" is not a question this
//! framebuffer can answer. What **can** be answered is "which pixels changed
//! between the frame without spans and the frame with them" — and that is
//! exactly the claim being made: the highlighting changed these pixels, and it
//! changed them **towards the palette's red**.
//!
//! ## The three claims
//!
//! 1. with `standard`, the word `error` is drawn in the palette's **red**;
//! 2. with `none`, **nothing** changes — the two frames are identical;
//! 3. a pane on the **alternate screen** is not coloured at all.
//!
//! `vim`, `htop` and `less` draw the alternate screen, and a highlighter that
//! coloured them would repaint a program that has drawn its own picture.

use emuterra_termcore::syntax::Span;
use emuterra_termcore::Snapshot;

/// A frame read back from the real pipeline: `pixels[y][x]` as `[r, g, b, a]`.
type Frame = Vec<Vec<[u8; 4]>>;

/// The text the tests draw. `error` is the word the `standard` preset puts in
/// its **Red** slot; the rest of the line is ordinary text.
const THE_LINE: &str = "error: connection refused\r\n";

/// The number of columns the grid has.
///
/// **Wide enough** for the line and **narrow enough** to be one row: the frame
/// is one row of text, and the readback's arithmetic is per row.
const COLUMNS: u16 = 40;

/// The application's settings — the schema's own, at a **pinned** font size.
///
/// The claims below count pixels, and at the product's default (10 pt) a
/// five-letter word is mostly antialiased edge: half of its changed pixels
/// are edge pixels whose redness is rounding. The size is pinned so the test
/// asks about the colour and not about the default.
fn settings() -> emuterra_session::Settings {
    let mut s = emuterra_session::Settings::default();
    s.set("terminal.font_size", "13.0")
        .expect("13.0 is a valid font size");
    s
}

/// An application whose terminal already holds `text`, with `definition`
/// installed.
///
/// The bytes go **into the grid**, not into a shell: the test is about what the
/// window does with a screen, and a shell's prompt would make every row depend
/// on what the machine answers.
fn an_app_holding(
    text: &str,
    definition: emuterra_ui::syntax::Definition,
) -> emuterra_ui::TerminalApp {
    let mut app = emuterra_ui::TerminalApp::with_session(
        "pixels",
        emuterra_ui::session::Session::spawn_local(80, 24).expect("a local shell"),
        emuterra_termgpu::RenderMetrics::for_test(),
        emuterra_termgpu::Faces::single(a_font()),
        emuterra_ui::app::Bindings::from_settings(&settings()).expect("the bindings parse"),
        0,
        emuterra_ui::chrome::ChromeConfig::from_settings(&settings()),
    );
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(text.as_bytes());
    // `skip_first_line` **off**: the line the test draws is row 0, and the
    // switch exists to leave a person's *prompt* alone.
    app.set_syntax(
        definition,
        emuterra_termcore::syntax::HighlightOptions {
            on_alt_screen: false,
            overrides_colors: false,
            skip_first_line: false,
        },
    )
}

/// The bundled test face.
fn a_font() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// Draw the grid twice through **one** renderer — once plain and once with the
/// spans — and read both frames back.
///
/// One renderer and not two: the only question that needs two frames is a
/// question about state that survives a frame, and a renderer built fresh for
/// each cannot answer it.
fn two_frames(snapshot: &Snapshot, spans: Option<&[Vec<Span>]>) -> (Frame, Frame) {
    use emuterra_termgpu::metrics::RenderMetrics;
    use emuterra_termgpu::pipeline::{Faces, Renderer};

    let _gpu_test = crate::lock_gpu_test();
    let metrics = RenderMetrics::from_settings(&settings());
    let cw = metrics.cell_width;
    let ch = metrics.cell_height;
    let raw_w = (cw * COLUMNS as f32).ceil() as u32;
    let padded_w = raw_w.div_ceil(64) * 64;
    let h = ch.ceil() as u32;

    let (_i, _a, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a Vulkan adapter (llvmpipe is enough)");
    let target = emuterra_termgpu::device::offscreen_target(&device, padded_w, h);
    let mut renderer = Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        metrics,
        Faces::single(a_font()),
    );
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    let mut frames = Vec::new();
    for spans in [None, spans] {
        match spans {
            Some(s) => renderer.render_with_syntax(&view, snapshot, s),
            None => renderer.render(&view, snapshot),
        };
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("syntax readback"),
            size: u64::from(padded_w * h) * 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_w * 4),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: padded_w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        crate::wait_for_map(&device, &slice, "mapping a syntax pixel frame")
            .expect("the readback map completes within five seconds");
        let data = slice
            .get_mapped_range()
            .expect("the readback buffer is mapped");

        let mut out = Vec::with_capacity(h as usize);
        for y in 0..h as usize {
            let row = &data[y * (padded_w as usize) * 4..][..(raw_w as usize) * 4];
            let mut line = Vec::with_capacity(raw_w as usize);
            for x in 0..raw_w as usize {
                let px = &row[x * 4..x * 4 + 4];
                line.push([px[0], px[1], px[2], px[3]]);
            }
            out.push(line);
        }
        drop(data);
        buf.unmap();
        frames.push(out);
    }
    (frames.remove(0), frames.remove(0))
}

/// How many pixels differ between the two frames, and how many of them became
/// **redder**.
///
/// "Redder" is `r - b`: the palette's red is `#FF6060` and the default text is
/// `#ECECEC`, so a red pixel has a **large** `r - b` and the text has none.
/// The measure is the difference of the two frames' `r - b`, which is the same
/// thing without the round trip through a colour space.
fn redness_change(plain: &Frame, lit: &Frame) -> (usize, usize) {
    let mut changed = 0usize;
    let mut redder = 0usize;
    for (p_row, l_row) in plain.iter().zip(lit.iter()) {
        for (p, l) in p_row.iter().zip(l_row.iter()) {
            if p == l {
                continue;
            }
            changed += 1;
            let before = i32::from(p[0]) - i32::from(p[2]);
            let after = i32::from(l[0]) - i32::from(l[2]);
            if after - before > 60 {
                redder += 1;
            }
        }
    }
    (changed, redder)
}

/// **With `standard`, the word `error` is drawn in the palette's red.**
///
/// The whole claim in one test: the window's own spans, the real pipeline and
/// the pixels. A highlighter that computed the right spans and a renderer that
/// ignored them would both leave this test green — so the second half (the
/// pixels) is what makes it a proof.
#[test]
fn with_standard_the_word_error_is_drawn_in_the_palettes_red() {
    let definition = emuterra_ui::syntax::Definition::by_name("standard")
        .expect("the standard preset is a definition this build has");
    let mut app = an_app_holding(THE_LINE, definition);

    let snapshot = app.pane_snapshot(0).expect("the pane is there");
    let spans = app
        .syntax_spans(0, &snapshot)
        .expect("a definition is installed");
    // The word is covered and it is the **Red** slot — the two facts the
    // pixels are then asked to confirm.
    assert!(
        spans[0]
            .iter()
            .any(|s| s.slot == emuterra_termcore::syntax::Slot::Red),
        "the line has no red span: {:?}",
        spans[0]
    );

    let (plain, lit) = two_frames(&snapshot, Some(&spans));
    let (changed, redder) = redness_change(&plain, &lit);
    assert!(
        changed > 20,
        "the highlighting changed {changed} pixels — a five-letter word is more than that"
    );
    assert!(
        redder > 20,
        "and only {redder} of them became redder: the word was not painted in the palette's red"
    );
}

/// **With `none`, nothing is coloured at all** — the two frames are the same
/// picture.
#[test]
fn with_none_nothing_is_coloured() {
    let definition = emuterra_ui::syntax::Definition::none();
    let mut app = an_app_holding(THE_LINE, definition);

    let snapshot = app.pane_snapshot(0).expect("the pane is there");
    // The window has **no** definition, so it passes no spans at all.
    assert_eq!(
        app.syntax_spans(0, &snapshot),
        None,
        "a window with no definition must not compute spans"
    );
    let (plain, lit) = two_frames(&snapshot, None);
    let (changed, _) = redness_change(&plain, &lit);
    assert_eq!(
        changed, 0,
        "{changed} pixels changed between two draws of the same grid: the frames are not the \\
         same picture"
    );
}

/// **A pane on the alternate screen is not coloured**.
///
/// `vim`, `htop` and `less` draw it, and a highlighter that coloured them
/// would repaint a program that has drawn its own picture. The claim is made
/// twice: the window computes **no** spans, and the pixels are the same as the
/// ones without them.
#[test]
fn a_pane_on_the_alternate_screen_is_not_coloured() {
    let definition = emuterra_ui::syntax::Definition::by_name("standard")
        .expect("the standard preset is a definition this build has");
    let mut app = an_app_holding(THE_LINE, definition);
    // The program takes the alternate screen — `ESC[?1049h`, the sequence
    // `vim` sends.
    app.active_session_mut()
        .expect("a pane with a session")
        .terminal_mut()
        .advance(b"\x1b[?1049h");
    assert!(
        app.pane_is_alt_screen(0),
        "the pane did not take the alternate screen, so the test is about nothing"
    );

    let snapshot = app.pane_snapshot(0).expect("the pane is there");
    let spans = app
        .syntax_spans(0, &snapshot)
        .expect("a definition is installed");
    assert!(
        spans.iter().all(|row| row.is_empty()),
        "the alternate screen was highlighted: {:?}",
        spans.iter().filter(|r| !r.is_empty()).collect::<Vec<_>>()
    );

    // And the pixels: the same picture as a draw with no spans.
    let (plain, lit) = two_frames(&snapshot, Some(&spans));
    let (changed, _) = redness_change(&plain, &lit);
    assert_eq!(
        changed, 0,
        "{changed} pixels changed on the alternate screen: it was coloured"
    );
}
