//! The measurement tool of the terminal text weight: `text_weight`.
//!
//! ## What it does
//!
//! One job: **measure how much ink a line of text puts down**, on either side
//! of the comparison.
//!
//! * `native` — rasterise a line with this crate's own rasterizer (`fontdue`,
//!   the coverage curve, and the blend the glyph pass does), print the ink,
//!   and optionally write the picture out as a PNG.
//! * `png` — read a picture of **reference** text (hinted
//!   rendering) and print the same measurement of it.
//! * `sweep` — walk the curve's `gamma` and print the ink of each step, so
//!   the value that matches the reference is **read off the table** rather than
//!   guessed.
//!
//! ## Why it is an example and not a test
//!
//! A test asserts; this **measures** and prints. The numbers it prints are
//! the numbers the evidence page quotes, and the way to get them again is to
//! run the same command. The *assertions* live in `tests/text_weight.rs`.
//!
//! ## The line
//!
//! The default line is `The quick brown fox 0123 {}[]`
//! — letters, digits and the two kinds of bracket, at the size the schema
//! ships (`terminal.font_size` × `terminal.px_per_pt`).
//!
//! ```text
//! cargo run --release --example text_weight -- native --font <face.ttf> --gamma 1.0
//! cargo run --release --example text_weight -- sweep --font <face.ttf>
//! cargo run --release --example text_weight -- png <reference.png>
//! ```

use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::ink::{self, Ink, InkColours, Raster};
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::pipeline::{Chrome, Faces};
use emuterra_termgpu::software::{SoftwareFrame, SoftwareRenderer};

/// The sample line.
const LINE: &str = "The quick brown fox 0123 {}[]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
        std::process::exit(2);
    }
    match args[0].as_str() {
        "native" => native(&args[1..]),
        "grid" => grid(&args[1..]),
        "png" => png(&args[1..]),
        "sweep" => sweep(&args[1..]),
        other => {
            eprintln!("unknown command '{other}'");
            usage();
            std::process::exit(2);
        }
    }
}

fn usage() {
    eprintln!(
        "usage:\n  \
         text_weight native --font <face.ttf> [--px 13] [--gamma 1] [--contrast 0] \
         [--bg #1E1E1E] [--fg #ECECEC] [--text <line>] [--png <out.png>]\n  \
         text_weight sweep  --font <face.ttf> [--px 13] [--bg ..] [--fg ..]\n  \
         text_weight png    <picture.png> [--bg #1E1E1E] [--fg #ECECEC]"
    );
}

/// One command's options.
struct Opts {
    font: Option<String>,
    px: f32,
    gamma: Option<f32>,
    gamma2x: Option<f32>,
    contrast: f32,
    bg: String,
    fg: String,
    text: String,
    png: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    scale: f32,
    positional: Vec<String>,
}

fn opts(args: &[String]) -> Opts {
    let mut o = Opts {
        font: None,
        px: 13.0,
        gamma: None,
        gamma2x: None,
        contrast: 0.0,
        bg: "#1E1E1E".to_string(),
        fg: "#ECECEC".to_string(),
        text: LINE.to_string(),
        png: None,
        width: None,
        height: None,
        scale: 1.0,
        positional: Vec::new(),
    };
    let mut i = 0;
    while i < args.len() {
        let key = args[i].clone();
        let mut value = String::new();
        if key.starts_with("--") {
            i += 1;
            value = args.get(i).cloned().unwrap_or_default();
        }
        match key.as_str() {
            "--font" => o.font = Some(value),
            "--px" => o.px = value.parse().unwrap_or(o.px),
            "--gamma" => o.gamma = value.parse().ok(),
            "--gamma2x" => o.gamma2x = value.parse().ok(),
            "--contrast" => o.contrast = value.parse().unwrap_or(o.contrast),
            "--bg" => o.bg = value,
            "--fg" => o.fg = value,
            "--text" => o.text = value,
            "--png" => o.png = Some(value),
            "--width" => o.width = value.parse().ok(),
            "--height" => o.height = value.parse().ok(),
            "--scale" => o.scale = value.parse().unwrap_or(o.scale),
            _ => o.positional.push(args[i].clone()),
        }
        i += 1;
    }
    o
}

fn colours(o: &Opts) -> InkColours {
    InkColours::from_hex(&o.bg, &o.fg).expect("the colours are #rrggbb")
}

/// The face the command names, and the face's own cell at the size.
fn face(o: &Opts) -> (fontdue::Font, f32, f32) {
    let path = o.font.clone().expect("--font is required");
    let bytes = std::fs::read(&path).expect("the font file reads");
    let font = load_font(&bytes).expect("the font loads");
    let (advance, line_height) = ink::cell_of(&font, o.px);
    (font, advance, line_height)
}

/// The box both sides of the comparison are measured over.
fn box_of(o: &Opts, advance: f32, line_height: f32, chars: usize) -> (u32, u32) {
    (
        o.width
            .unwrap_or_else(|| (advance * chars as f32).ceil() as u32 + 2),
        o.height.unwrap_or_else(|| line_height.ceil() as u32 + 2),
    )
}

fn native(args: &[String]) {
    let o = opts(args);
    let (font, advance, line_height) = face(&o);
    let c = colours(&o);
    let (width, height) = box_of(&o, advance, line_height, o.text.chars().count());
    let raster = ink::rasterise_line(
        &font,
        &o.text,
        o.px,
        o.gamma.unwrap_or(1.0),
        o.contrast,
        c,
        width,
        height,
    );
    let stem = ink::stem_width_of(&raster, c);
    let measured = Ink::of(&raster, c, stem);
    print_measured(
        "native",
        &measured,
        Some((o.gamma.unwrap_or(1.0), o.contrast)),
    );
    let (ascent, descent, gap) = ink::line_metrics(&font, o.px);
    println!(
        "box {width}x{height} advance {advance:.3} line {line_height:.3} \
         ascent {ascent:.3} descent {descent:.3} gap {gap:.3}"
    );
    if let Some(path) = &o.png {
        write_png(&raster, path);
        println!("wrote {path}");
    }
}

/// The **real** native rendering: the CPU path's own picture of the line.
///
/// The `native` command rasterises a line with the crate's rasterizer; this
/// one draws it the way the **window** draws it — through
/// [`SoftwareRenderer`], with the schema's cell metrics, the whole-pixel
/// placement and the subpixel phases — and measures the framebuffer it
/// produced. The two commands answer different questions, and the second one
/// is the one the reference is compared with.
fn grid(args: &[String]) {
    let o = opts(args);
    let path = o.font.clone().expect("--font is required");
    let bytes = std::fs::read(&path).expect("the font file reads");
    let font = load_font(&bytes).expect("the font loads");
    let mut settings = emuterra_session::Settings::default();
    settings.set("terminal.font_family", &path).ok();
    // The **palette overrides**: the terminal's own background and foreground.
    // The shipped palette is the dark one, so the default pair is what the
    // palette says anyway; a light pair measures a person who has overridden
    // them.
    settings.set("terminal.background", &o.bg).ok();
    settings.set("terminal.foreground", &o.fg).ok();
    // The curve: `--gamma` and `--contrast` when they are given, and the
    // **schema's own default** when they are not — so the pictures a run
    // writes are the ones the product draws.
    if let Some(gamma) = o.gamma {
        settings.set("terminal.text_gamma", &gamma.to_string()).ok();
    }
    if let Some(gamma2x) = o.gamma2x {
        settings
            .set("terminal.text_gamma_2x", &gamma2x.to_string())
            .ok();
    }
    if o.contrast != 0.0 {
        settings
            .set("terminal.text_contrast", &o.contrast.to_string())
            .ok();
    }
    if o.scale != 1.0 {
        settings.set("ui.ui_scale", &o.scale.to_string()).ok();
    }
    let m = RenderMetrics::from_settings_and_font(&settings, &font);
    let m = if o.scale != 1.0 {
        m.with_scale(o.scale)
    } else {
        m
    };
    let (ascent, _descent, _gap) = ink::line_metrics(&font, m.font_px());
    let pal = emuterra_termgpu::palette::configured(&settings);
    println!(
        "palette bg {:?} fg {:?} metrics background {:?}",
        pal.bg(),
        pal.fg(),
        m.background
    );
    let cols = o.text.chars().count() as u16 + 1;
    let mut g = emuterra_termcore::Grid::new(cols, 1);
    // The **live palette**: the snapshot carries the grid's palette, and the
    // renderer draws the grid's text in it. The palette a person configured
    // (`terminal.background`, `terminal.foreground`) is the one the window
    // puts into the grid, so the measurement puts it there too.
    {
        let pal = g.palette_mut();
        pal.set_bg(emuterra_termcore::palette::parse_colour_spec(&o.bg).expect("a colour"));
        pal.set_fg(emuterra_termcore::palette::parse_colour_spec(&o.fg).expect("a colour"));
    }
    for ch in o.text.chars() {
        g.print(ch);
    }
    let snap = emuterra_termcore::Snapshot::of(&g);
    let chrome = Chrome::plain(m.background, m.cell_width, m.cell_height, cols, 1);
    let frame = SoftwareFrame {
        size: (chrome.size.0 as u32, chrome.size.1 as u32),
        origin: chrome.origin,
        background: m.background,
        cursor_rects: &[],
    };
    let renderer = SoftwareRenderer::new(m, Faces::single(font));
    let fb = renderer.render_window(&snap, &frame, &chrome);
    let encoded = fb.encoded();
    let mut raster = Raster::blank(fb.width, fb.height, [0, 0, 0]);
    for y in 0..fb.height {
        for x in 0..fb.width {
            let at = ((y * fb.width + x) * 4) as usize;
            raster.rgb[((y * fb.width + x) * 3) as usize] = encoded[at];
            raster.rgb[((y * fb.width + x) * 3) as usize + 1] = encoded[at + 1];
            raster.rgb[((y * fb.width + x) * 3) as usize + 2] = encoded[at + 2];
        }
    }
    let c = colours(&o);
    let stem = ink::stem_width_of(&raster, c);
    let measured = Ink::of(&raster, c, stem);
    print_measured(
        "grid",
        &measured,
        Some((o.gamma.unwrap_or(1.0), o.contrast)),
    );
    println!(
        "box {}x{} cell {:.3}x{:.3} font {:.3} px glyph {:.3} ascent {ascent:.3}",
        raster.width,
        raster.height,
        m.cell_width,
        m.cell_height,
        m.font_px(),
        m.glyph_px()
    );
    if let Some(path) = &o.png {
        write_png(&raster, path);
        println!("wrote {path}");
    }
}

fn sweep(args: &[String]) {
    let o = opts(args);
    let (font, advance, line_height) = face(&o);
    let c = colours(&o);
    let (width, height) = box_of(&o, advance, line_height, o.text.chars().count());
    let px = o.px;
    let text = o.text.clone();
    println!("-- the line, gamma by gamma (px {px}, box {width}x{height})");
    let mut gamma = 0.30f32;
    while gamma <= 2.000_1 {
        let raster = ink::rasterise_line(&font, &text, px, gamma, 0.0, c, width, height);
        let stem = ink::stem_width_of(&raster, c);
        let measured = Ink::of(&raster, c, stem);
        println!(
            "   gamma {gamma:.3} -> total {:.4}, mean {:.5}, stem {:.2}",
            measured.total, measured.mean, measured.stem
        );
        gamma += 0.05;
    }
}

fn png(args: &[String]) {
    let o = opts(args);
    let path = o
        .positional
        .first()
        .cloned()
        .or_else(|| o.png.clone())
        .expect("the picture path is required");
    let bytes = std::fs::read(&path).expect("the picture reads");
    let raster = read_png(&bytes);
    let c = colours(&o);
    let stem = ink::stem_width_of(&raster, c);
    let measured = Ink::of(&raster, c, stem);
    print_measured("reference", &measured, None);
    println!("box {}x{}", raster.width, raster.height);
}

fn print_measured(what: &str, m: &Ink, curve: Option<(f32, f32)>) {
    println!(
        "{what}: total {:.4}, mean {:.5}, stem {:.2}, box {}x{}",
        m.total, m.mean, m.stem, m.width, m.height
    );
    if let Some((gamma, contrast)) = curve {
        println!("   gamma {gamma:.3} contrast {contrast:.3}");
    }
}

/// Write a picture out, so that a measurement can be looked at.
fn write_png(raster: &Raster, path: &str) {
    let mut img = image::RgbImage::new(raster.width, raster.height);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = image::Rgb(raster.pixel(x, y).expect("the pixel is inside the box"));
    }
    img.save(path).expect("the picture is written");
}

/// Read a picture in — the reference side of the comparison.
fn read_png(bytes: &[u8]) -> Raster {
    let img = image::load_from_memory(bytes)
        .expect("the picture decodes")
        .to_rgb8();
    let (w, h) = img.dimensions();
    let mut raster = Raster::blank(w, h, [0, 0, 0]);
    for (x, y, px) in img.enumerate_pixels() {
        let at = ((y * w + x) * 3) as usize;
        raster.rgb[at] = px[0];
        raster.rgb[at + 1] = px[1];
        raster.rgb[at + 2] = px[2];
    }
    raster
}
