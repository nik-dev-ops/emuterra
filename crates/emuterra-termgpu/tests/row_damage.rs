use emuterra_termcore::DamageRegion;

#[test]
fn frame_clips_are_clamped_to_the_render_target() {
    let clip = emuterra_termgpu::pipeline::FrameClip {
        cells: DamageRegion::Rows { from: 119, to: 121 },
        pixels: vec![emuterra_termgpu::pipeline::ClipRect {
            x0: 1_247,
            y0: 1_217,
            x1: 1_271,
            y1: 1_218,
        }],
    }
    .clamped_to_surface(1_920, 1_129);

    assert!(
        clip.pixels.is_empty(),
        "an off-surface damage row is not drawn"
    );
    assert!(
        clip.cells.is_empty(),
        "empty pixel damage must skip its grid draw"
    );
}

/// An **ordinary** frame's clip has no pixel rectangle: it says "the whole
/// surface". Clamping it to the surface must not take the cell damage with it.
///
/// The rule "an empty pixel list clears the cell damage" is about a
/// **partial** frame whose pixels were clipped away — it must not turn into an
/// unscissored draw. An ordinary frame never had pixels to clip away, and
/// clearing its damage makes the pass draw **nothing**: the window keeps the
/// frame before it, and the grid of a MultiExec window never appears.
#[test]
fn an_ordinary_frame_keeps_its_cell_damage_when_the_clip_is_clamped() {
    let clip = emuterra_termgpu::pipeline::FrameClip {
        cells: DamageRegion::Full,
        pixels: Vec::new(),
    }
    .clamped_to_surface(1_920, 1_129);

    assert!(
        matches!(clip.cells, DamageRegion::Full),
        "an ordinary frame must keep its full cell damage, got {:?}",
        clip.cells
    );
}

#[test]
fn clamped_frame_clips_never_leave_the_surface() {
    for width in 1..=37 {
        for height in 1..=29 {
            for x0 in -9..=width as i64 + 9 {
                for y0 in -9..=height as i64 + 9 {
                    let clip = emuterra_termgpu::pipeline::FrameClip {
                        cells: DamageRegion::Rows { from: 0, to: 4 },
                        pixels: vec![emuterra_termgpu::pipeline::ClipRect {
                            x0,
                            y0,
                            x1: x0 + 3,
                            y1: y0 + 2,
                        }],
                    }
                    .clamped_to_surface(width, height);

                    for rect in clip.pixels {
                        assert!(rect.x0 >= 0 && rect.y0 >= 0);
                        assert!(rect.x1 <= i64::from(width));
                        assert!(rect.y1 <= i64::from(height));
                        assert!(rect.x0 < rect.x1 && rect.y0 < rect.y1);
                    }
                }
            }
        }
    }
}
use emuterra_termgpu::front::FrontBuffer;
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::pipeline::{CellHighlight, Chrome, DamageClip, Faces, Rect, Renderer};

const W: u32 = 320;
const H: u32 = 128;
const BAND: f32 = 24.0;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn face() -> fontdue::Font {
    emuterra_termgpu::atlas::load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads")
}

fn chrome(metrics: &RenderMetrics) -> Chrome {
    let mut chrome = Chrome::plain(
        metrics.background,
        metrics.cell_width,
        metrics.cell_height,
        20,
        4,
    );
    chrome.size = (W as f32, H as f32);
    chrome.origin = (0.0, BAND);
    chrome.font_px = metrics.cell_height;
    chrome.rects.push(Rect::solid(
        0.0,
        0.0,
        W as f32,
        BAND,
        [0.15, 0.16, 0.18, 1.0],
    ));
    chrome
}

fn read_back(device: &wgpu::Device, queue: &wgpu::Queue, tex: &wgpu::Texture) -> Vec<u8> {
    let padded =
        (W * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("row damage readback"),
        size: u64::from(padded) * u64::from(H),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("row damage readback"),
    });
    encoder.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(H),
            },
        },
        wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .expect("readback completes");
    let mapped = buf
        .slice(..)
        .get_mapped_range()
        .expect("readback is mapped");
    let mut pixels = Vec::with_capacity((W * H * 4) as usize);
    for row in mapped.chunks(padded as usize).take(H as usize) {
        pixels.extend_from_slice(&row[..(W * 4) as usize]);
    }
    drop(mapped);
    buf.unmap();
    pixels
}

struct DamageCase {
    damage: DamageRegion,
    scissor: (f32, f32, f32, f32),
    highlight: Option<CellHighlight>,
}

#[allow(clippy::too_many_arguments)] // Test fixture inputs are kept explicit at the call sites.
fn assert_incremental_matches_full(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut Renderer,
    front: &FrontBuffer,
    front_target: &wgpu::Texture,
    reference: &wgpu::Texture,
    snapshot: &emuterra_termcore::Snapshot,
    chrome: &Chrome,
    case: DamageCase,
) {
    let highlights = case.highlight.into_iter().collect::<Vec<_>>();
    renderer.set_frame_clip(None);
    if highlights.is_empty() {
        renderer.render_chrome_damaged_clipped(
            front.view(),
            snapshot,
            &case.damage,
            chrome,
            Some(case.scissor),
        );
    } else {
        renderer.render_chrome_damaged_clipped_with_overlays(
            front.view(),
            snapshot,
            DamageClip {
                region: case.damage,
                scissor: case.scissor,
            },
            chrome,
            &[],
            &highlights,
        );
    }
    let front_target_view = front_target.create_view(&wgpu::TextureViewDescriptor::default());
    front.present_to(device, queue, &front_target_view);
    let incremental = read_back(device, queue, front_target);

    renderer.set_frame_clip(None);
    if highlights.is_empty() {
        let reference_view = reference.create_view(&wgpu::TextureViewDescriptor::default());
        renderer.render_chrome(&reference_view, snapshot, chrome);
    } else {
        let reference_view = reference.create_view(&wgpu::TextureViewDescriptor::default());
        renderer.render_chrome_with_overlays(&reference_view, snapshot, chrome, &[], &highlights);
    }
    let full = read_back(device, queue, reference);
    assert_eq!(incremental, full);
}

fn capture_ppm_if_requested(name: &str, pixels: &[u8]) {
    let Ok(directory) = std::env::var("EMUTERRA_DAMAGE_CAPTURE_DIR") else {
        return;
    };
    let mut ppm = format!("P6\n{W} {H}\n255\n").into_bytes();
    for pixel in pixels.as_chunks::<4>().0 {
        ppm.extend_from_slice(&pixel[..3]);
    }
    std::fs::create_dir_all(&directory).expect("capture directory can be created");
    std::fs::write(std::path::Path::new(&directory).join(name), ppm)
        .expect("pixel capture can be written");
}

#[test]
fn changed_rows_caret_and_selection_match_full_redraw() {
    let (_instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a GPU adapter (llvmpipe is enough)");
    let metrics =
        RenderMetrics::from_settings_and_font(&emuterra_session::Settings::default(), &face());
    let mut renderer = Renderer::new(&device, &queue, FORMAT, metrics, Faces::single(face()));
    let chrome = chrome(&metrics);
    let front_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let reference_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let mut front = FrontBuffer::new(&device, FORMAT, (W, H));
    let mut term = emuterra_termcore::Terminal::new(20, 4);
    term.advance(b"\x1b[2;1Hbefore");
    let mut snapshot = term.snapshot();

    renderer.render_chrome(front.view(), &snapshot, &chrome);
    front.mark_drawn();

    // A one-row text edit; adjacent rows are included to restore any glyph
    // overhang inside the widened pixel clip.
    term.advance(b"\x1b[2;1Hafter!");
    snapshot = term.snapshot();
    let row_y = BAND + metrics.cell_height;
    let margin = (metrics.cell_height / 2.0).ceil();
    assert_incremental_matches_full(
        &device,
        &queue,
        &mut renderer,
        &front,
        &front_target,
        &reference_target,
        &snapshot,
        &chrome,
        DamageCase {
            damage: DamageRegion::Rows { from: 0, to: 3 },
            scissor: (
                0.0,
                row_y - margin,
                W as f32,
                metrics.cell_height + 2.0 * margin,
            ),
            highlight: None,
        },
    );

    // Moving the caret from row 1 to row 3 redraws both old and new caret
    // rows, plus their neighbours for glyph overhang.
    term.advance(b"\x1b[4;1H");
    snapshot = term.snapshot();
    assert_incremental_matches_full(
        &device,
        &queue,
        &mut renderer,
        &front,
        &front_target,
        &reference_target,
        &snapshot,
        &chrome,
        DamageCase {
            damage: DamageRegion::Rows { from: 0, to: 4 },
            scissor: (
                0.0,
                row_y - margin,
                W as f32,
                3.0 * metrics.cell_height + 2.0 * margin,
            ),
            highlight: None,
        },
    );

    // Selecting cells changes only one row's overlay; compare the clipped
    // incremental overlay with a clean full frame containing that selection.
    let highlight = CellHighlight::background(1, 0, 6, [0.2, 0.35, 0.65, 1.0]);
    assert_incremental_matches_full(
        &device,
        &queue,
        &mut renderer,
        &front,
        &front_target,
        &reference_target,
        &snapshot,
        &chrome,
        DamageCase {
            damage: DamageRegion::Rows { from: 0, to: 3 },
            scissor: (
                0.0,
                row_y - margin,
                W as f32,
                metrics.cell_height + 2.0 * margin,
            ),
            highlight: Some(highlight),
        },
    );
}

/// The window's ordinary (unscissored) damage path must preserve unchanged
/// rows in the front texture and produce the same pixels as rebuilding all rows.
#[test]
fn ordinary_window_row_damage_matches_a_full_redraw() {
    let (_instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a GPU adapter (llvmpipe is enough)");
    let metrics =
        RenderMetrics::from_settings_and_font(&emuterra_session::Settings::default(), &face());
    let mut renderer = Renderer::new(&device, &queue, FORMAT, metrics, Faces::single(face()));
    let chrome = chrome(&metrics);
    let front_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let reference_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let mut front = FrontBuffer::new(&device, FORMAT, (W, H));
    let mut term = emuterra_termcore::Terminal::new(20, 4);
    term.advance(b"row zero\r\nold row\r\nrow two\r\nrow three");
    term.advance(b"\x1b[2;1H");
    let initial = term.snapshot();

    renderer.render_chrome(front.view(), &initial, &chrome);
    front.mark_drawn();

    term.advance(b"\x1b[2;1Hnew row");
    let changed = term.snapshot();
    let margin = (metrics.cell_height / 2.0).ceil();
    renderer.set_frame_clip(Some(emuterra_termgpu::pipeline::FrameClip {
        cells: DamageRegion::Rows { from: 0, to: 3 },
        pixels: vec![emuterra_termgpu::pipeline::ClipRect {
            x0: 0,
            y0: (BAND + metrics.cell_height - margin).floor() as i64,
            x1: W as i64,
            y1: (BAND + 2.0 * metrics.cell_height + margin).ceil() as i64,
        }],
    }));
    renderer.render_chrome_damaged(
        front.view(),
        &changed,
        &DamageRegion::Rows { from: 1, to: 2 },
        &chrome,
    );
    let front_target_view = front_target.create_view(&wgpu::TextureViewDescriptor::default());
    front.present_to(&device, &queue, &front_target_view);
    let incremental = read_back(&device, &queue, &front_target);

    renderer.set_frame_clip(None);
    let reference_view = reference_target.create_view(&wgpu::TextureViewDescriptor::default());
    renderer.render_chrome(&reference_view, &changed, &chrome);
    let full = read_back(&device, &queue, &reference_target);
    let first = incremental
        .as_chunks::<4>()
        .0
        .iter()
        .zip(full.as_chunks::<4>().0.iter())
        .position(|(a, b)| a != b);
    assert!(
        first.is_none(),
        "pixel buffers differ at {:?}: {:?} vs {:?}",
        first.map(|i| (i % W as usize, i / W as usize)),
        first.map(|i| &incremental[i * 4..i * 4 + 4]),
        first.map(|i| &full[i * 4..i * 4 + 4]),
    );
}

/// The window's **ordinary** frame: the clip names no pixel rectangle, so the
/// frame is a whole one — the surface is cleared and everything is drawn.
///
/// The clip is clamped the way the window clamps it, and the damage is the
/// whole grid, because that is what an ordinary frame is.
#[test]
fn an_ordinary_frame_draws_the_new_text_and_keeps_the_rest() {
    let (_instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a GPU adapter (llvmpipe is enough)");
    let metrics =
        RenderMetrics::from_settings_and_font(&emuterra_session::Settings::default(), &face());
    let mut renderer = Renderer::new(&device, &queue, FORMAT, metrics, Faces::single(face()));
    let chrome = chrome(&metrics);
    let front_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let reference_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let mut front = FrontBuffer::new(&device, FORMAT, (W, H));
    let mut term = emuterra_termcore::Terminal::new(20, 4);
    term.advance(b"row zero\r\nold row\r\nrow two\r\nrow three");
    term.advance(b"\x1b[2;1H");
    let initial = term.snapshot();

    renderer.render_chrome(front.view(), &initial, &chrome);
    front.mark_drawn();

    // The program prints, and the window asks for an ordinary frame.
    term.advance(b"\x1b[2;1Hnew row");
    let changed = term.snapshot();
    let clip = emuterra_termgpu::pipeline::FrameClip {
        cells: DamageRegion::Full,
        pixels: Vec::new(),
    }
    .clamped_to_surface(W, H);
    renderer.set_frame_clip(Some(clip));
    renderer.render_chrome_damaged(front.view(), &changed, &DamageRegion::Full, &chrome);
    let front_target_view = front_target.create_view(&wgpu::TextureViewDescriptor::default());
    front.present_to(&device, &queue, &front_target_view);
    let incremental = read_back(&device, &queue, &front_target);

    renderer.set_frame_clip(None);
    let reference_view = reference_target.create_view(&wgpu::TextureViewDescriptor::default());
    renderer.render_chrome(&reference_view, &changed, &chrome);
    let full = read_back(&device, &queue, &reference_target);
    assert_eq!(
        incremental, full,
        "the ordinary frame was not drawn: the surface kept the frame before it"
    );
}

/// Four independently placed terminal grids redraw byte-for-byte like a fresh
/// frame after a broadcast interrupt/resize transition. MultiExec uses a full
/// frame while its grids do not yet have independent damage clips.
#[test]
fn four_grid_multi_exec_frame_matches_a_full_redraw() {
    let (_instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a GPU adapter (llvmpipe is enough)");
    let metrics =
        RenderMetrics::from_settings_and_font(&emuterra_session::Settings::default(), &face());
    let mut renderer = Renderer::new(&device, &queue, FORMAT, metrics, Faces::single(face()));
    let mut chrome = chrome(&metrics);
    chrome.size = (W as f32, H as f32);
    let front_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let reference_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let mut front = FrontBuffer::new(&device, FORMAT, (W, H));
    let mut terminals: Vec<_> = (0..4)
        .map(|_| {
            let mut term = emuterra_termcore::Terminal::new(16, 3);
            term.advance(b"root@web-1:~# ");
            term
        })
        .collect();
    let origins = [(4.0, 28.0), (164.0, 28.0), (4.0, 80.0), (164.0, 80.0)];
    let snapshots: Vec<_> = terminals.iter().map(|term| term.snapshot()).collect();
    let grids: Vec<_> = snapshots.iter().zip(origins).collect();
    renderer.render_chrome_grids(front.view(), &grids, &chrome);
    front.mark_drawn();

    for term in &mut terminals {
        term.resize(14, 3);
        term.advance(b"\x03^C\r\nroot@web-1:~# ");
    }
    let snapshots: Vec<_> = terminals.iter().map(|term| term.snapshot()).collect();
    let grids: Vec<_> = snapshots.iter().zip(origins).collect();
    renderer.set_frame_clip(Some(emuterra_termgpu::pipeline::FrameClip {
        cells: DamageRegion::Full,
        pixels: Vec::new(),
    }));
    renderer.render_chrome_grids(front.view(), &grids, &chrome);
    let front_view = front_target.create_view(&wgpu::TextureViewDescriptor::default());
    front.present_to(&device, &queue, &front_view);
    let incremental = read_back(&device, &queue, &front_target);

    renderer.set_frame_clip(None);
    let reference_view = reference_target.create_view(&wgpu::TextureViewDescriptor::default());
    renderer.render_chrome_grids(&reference_view, &grids, &chrome);
    let full = read_back(&device, &queue, &reference_target);
    assert_eq!(
        incremental, full,
        "the tiled frame differs from a full redraw"
    );
}

/// The **window's own** path to a tiled frame, and the reason the grid stayed
/// away.
///
/// The window clamps the frame's clip to the surface before the frame is drawn
/// ([`FrameClip::clamped_to_surface`]), and the clamp used to take the cell
/// damage with it: an ordinary frame has no pixel rectangle, so the clamp
/// emptied the damage, the pass drew nothing, and the surface kept the frame
/// before it — the ordinary view, with its tab strip and its one terminal.
///
/// This is the frame the window draws when **MultiExec** is on, through the
/// door the tiles use.
#[test]
fn a_tiled_frame_through_the_windows_clip_is_drawn() {
    let (_instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a GPU adapter (llvmpipe is enough)");
    let metrics =
        RenderMetrics::from_settings_and_font(&emuterra_session::Settings::default(), &face());
    let mut renderer = Renderer::new(&device, &queue, FORMAT, metrics, Faces::single(face()));
    let mut chrome = chrome(&metrics);
    chrome.size = (W as f32, H as f32);
    let front_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let reference_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let mut front = FrontBuffer::new(&device, FORMAT, (W, H));
    let mut terminals: Vec<_> = (0..4)
        .map(|_| {
            let mut term = emuterra_termcore::Terminal::new(16, 3);
            term.advance(b"root@web-1:~# ");
            term
        })
        .collect();
    let origins = [(4.0, 28.0), (164.0, 28.0), (4.0, 80.0), (164.0, 80.0)];
    let snapshots: Vec<_> = terminals.iter().map(|term| term.snapshot()).collect();
    let grids: Vec<_> = snapshots.iter().zip(origins).collect();
    renderer.render_chrome_grids(front.view(), &grids, &chrome);
    front.mark_drawn();

    // The grid changes, and the window draws the frame the way it always does:
    // the clip is clamped to the surface first.
    for term in &mut terminals {
        term.resize(14, 3);
        term.advance(b"\x03^C\r\nroot@web-1:~# ");
    }
    let snapshots: Vec<_> = terminals.iter().map(|term| term.snapshot()).collect();
    let grids: Vec<_> = snapshots.iter().zip(origins).collect();
    let clip = emuterra_termgpu::pipeline::FrameClip {
        cells: DamageRegion::Full,
        pixels: Vec::new(),
    }
    .clamped_to_surface(W, H);
    renderer.set_frame_clip(Some(clip));
    renderer.render_chrome_grids(front.view(), &grids, &chrome);
    let front_view = front_target.create_view(&wgpu::TextureViewDescriptor::default());
    front.present_to(&device, &queue, &front_view);
    let incremental = read_back(&device, &queue, &front_target);

    renderer.set_frame_clip(None);
    let reference_view = reference_target.create_view(&wgpu::TextureViewDescriptor::default());
    renderer.render_chrome_grids(&reference_view, &grids, &chrome);
    let full = read_back(&device, &queue, &reference_target);
    assert_eq!(
        incremental, full,
        "the tiled frame was not drawn: the surface kept the frame before it"
    );
}

#[test]
fn vt_mode_and_screen_changes_match_a_full_redraw() {
    let (_instance, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a GPU adapter (llvmpipe is enough)");
    let metrics =
        RenderMetrics::from_settings_and_font(&emuterra_session::Settings::default(), &face());
    let mut renderer = Renderer::new(&device, &queue, FORMAT, metrics, Faces::single(face()));
    let chrome = chrome(&metrics);
    let front_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let reference_target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let mut front = FrontBuffer::new(&device, FORMAT, (W, H));
    let mut term = emuterra_termcore::Terminal::new(20, 4);
    term.advance(b"primary row zero\r\nprimary row one\r\nprimary row two\r\nprimary row three");
    let mut snapshot = term.snapshot();

    renderer.render_chrome(front.view(), &snapshot, &chrome);
    front.mark_drawn();
    let front_target_view = front_target.create_view(&wgpu::TextureViewDescriptor::default());
    front.present_to(&device, &queue, &front_target_view);
    capture_ppm_if_requested("before.ppm", &read_back(&device, &queue, &front_target));
    term.grid_mut().take_damage();

    for sequence in [
        b"\x1b[?5h".as_slice(),
        b"\x1b[?5l",
        b"\x1b[?1049hALT SCREEN",
        b"\x1b[?1049l",
        b"\x1b[2J",
        b"\x1b[1;1Hzero\r\none\r\ntwo\r\nthree\x1b[2;4r\x1b[3;1H\x1b[S",
        b"\x1bc",
        b"\x1b[31mred text\x1b]4;1;rgb:ffff/0000/0000\x07\x1b]12;rgb:ffff/ffff/ffff\x07",
    ] {
        term.advance(sequence);
        let damage = term.grid_mut().take_damage();
        assert!(
            !damage.is_empty(),
            "sequence had no screen damage: {sequence:?}"
        );
        snapshot = term.snapshot();
        let case = DamageCase {
            damage,
            scissor: (0.0, 0.0, W as f32, H as f32),
            highlight: None,
        };
        assert_incremental_matches_full(
            &device,
            &queue,
            &mut renderer,
            &front,
            &front_target,
            &reference_target,
            &snapshot,
            &chrome,
            case,
        );
        front.mark_drawn();
    }
    let front_target_view = front_target.create_view(&wgpu::TextureViewDescriptor::default());
    front.present_to(&device, &queue, &front_target_view);
    capture_ppm_if_requested("after.ppm", &read_back(&device, &queue, &front_target));
}
