//! The **persistent front texture**: partial frames drawn into it, then presented to a
//! target, are byte-identical to a full redraw of the final state.
//!
//! The GL swapchain cannot keep pixels between frames (undefined after present, no
//! `COPY_SRC`/`COPY_DST`, no buffer age), so partial redraw on the GPU path draws into a
//! texture of our own and blits it to the swapchain every presented frame
//! (`emuterra_termgpu::front::FrontBuffer`). This test is the contract: N random partial
//! updates + the blit == one full frame of the final state, on the backend the test runs
//! on.

use emuterra_session::Settings;
use emuterra_termcore::{DamageRegion, Rect as CellRect};
use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::front::FrontBuffer;
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::pipeline::{Chrome, ClipRect, Faces, Rect, Renderer};

const W: u32 = 320;
const H: u32 = 128;
const BAND: f32 = 24.0;
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn face() -> fontdue::Font {
    load_font(include_bytes!(
        "../../../assets/fonts/CascadiaMono-Regular.ttf"
    ))
    .expect("the bundled Cascadia Mono loads")
}

fn chrome(m: &RenderMetrics, band: [f32; 4]) -> Chrome {
    let mut c = Chrome::plain(m.background, m.cell_width, m.cell_height, 20, 4);
    c.size = (W as f32, H as f32);
    c.origin = (0.0, BAND);
    c.font_px = m.cell_height;
    c.rects.push(Rect::solid(0.0, 0.0, W as f32, BAND, band));
    c
}

fn next(state: &mut u64) -> u64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *state >> 33
}

fn read_back(device: &wgpu::Device, queue: &wgpu::Queue, tex: &wgpu::Texture) -> Vec<u8> {
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: u64::from(W * H * 4),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(W * 4),
                rows_per_image: Some(H),
            },
        },
        wgpu::Extent3d {
            width: W,
            height: H,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |r| {
        r.expect("mapping the readback buffer");
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = buf.slice(..).get_mapped_range().expect("mapped").to_vec();
    data
}

#[test]
fn partial_frames_into_the_front_texture_equal_a_full_redraw() {
    let (_i, adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device");
    eprintln!("adapter: {:?}", adapter.get_info());
    let m = RenderMetrics::from_settings_and_font(&Settings::default(), &face());
    let mut renderer = Renderer::new(&device, &queue, FORMAT, m, Faces::single(face()));
    let (cols, rows) = (20u16, 4u16);
    let target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let reference = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let reference_view = reference.create_view(&wgpu::TextureViewDescriptor::default());

    for seed in 1..=8u64 {
        let mut state = seed;
        let mut band = [0.15, 0.16, 0.18, 1.0];
        let mut ch = chrome(&m, band);
        let mut front = FrontBuffer::new(&device, FORMAT, (W, H));
        assert!(
            !front.is_drawn(),
            "a fresh front texture must not be partial-drawable"
        );
        let mut term = emuterra_termcore::Terminal::new(cols, rows);
        term.advance(b"seed text on both rows");
        // The first frame is a full one, into the front texture.
        renderer.set_frame_clip(None);
        renderer.render_chrome(front.view(), &term.snapshot(), &ch);
        front.mark_drawn();
        for step in 0..14 {
            renderer.set_frame_clip(None);
            if step == 7 {
                // A chrome change is a whole frame.
                band = [0.3, 0.1, 0.1, 1.0];
                ch = chrome(&m, band);
                renderer.render_chrome(front.view(), &term.snapshot(), &ch);
                continue;
            }
            let row = (next(&mut state) % u64::from(rows)) as u16;
            let len = 1 + (next(&mut state) % 14) as usize;
            let letter = b'a' + (next(&mut state) % 26) as u8;
            let mut line = vec![letter; len];
            line.extend(std::iter::repeat_n(b' ', usize::from(cols) - len));
            let mut bytes = format!("\x1b[{};1H", row + 1).into_bytes();
            bytes.extend(line);
            let old_caret = term.snapshot().cursor.row;
            term.advance(&bytes);
            let snap = term.snapshot();
            let lo = row.min(old_caret).min(snap.cursor.row);
            let hi = row.max(old_caret).max(snap.cursor.row);
            let first = ClipRect::of_cell(0, lo, &m, ch.origin);
            let last = ClipRect::of_cell(0, hi, &m, ch.origin);
            let margin = (m.cell_height / 2.0).ceil() as i64;
            let y0 = (first.y0 - margin).max(0);
            let y1 = (last.y1 + margin).min(i64::from(H));
            renderer.render_chrome_damaged_clipped(
                front.view(),
                &snap,
                // Every cell whose ink can reach the scissor is rebuilt: the scissor is
                // widened by half a cell, so the neighbouring rows are damaged too.
                &DamageRegion::Rect(CellRect::new(
                    0,
                    lo.saturating_sub(1),
                    cols,
                    (hi + 2).min(rows),
                )),
                &ch,
                Some((0.0, y0 as f32, W as f32, (y1 - y0) as f32)),
            );
            // Present every frame, as the window does: the front texture must survive it.
            front.present_to(&device, &queue, &target_view);
        }
        front.present_to(&device, &queue, &target_view);
        let incremental = read_back(&device, &queue, &target);

        renderer.set_frame_clip(None);
        renderer.render_chrome(&reference_view, &term.snapshot(), &ch);
        let full = read_back(&device, &queue, &reference);
        let bad = incremental
            .chunks(4)
            .zip(full.chunks(4))
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .collect::<Vec<_>>();
        assert!(
            bad.is_empty(),
            "seed {seed}: {} pixels differ from a full redraw, first at ({}, {}): {:?} vs {:?}",
            bad.len(),
            bad[0].0 % W as usize,
            bad[0].0 / W as usize,
            bad[0].1 .0,
            bad[0].1 .1
        );
    }
}

/// What the window's caret frame carries when the clock's second changed: the caret's
/// cell **and** the status strip, far apart. The GPU path used to scissor the **union**
/// of the two — the terminal from the caret's row down to the strip — clear it, and
/// rebuild only the caret's cell, so the cursor's row (and every row under it) went blank
/// once a second.
#[test]
fn a_two_region_clip_leaves_the_pixels_between_the_regions_alone() {
    let (_i, _adapter, device, queue) = emuterra_termgpu::device::adapter_and_device(
        emuterra_termgpu::device::PowerPreference::LowPower,
    )
    .expect("a device");
    let m = RenderMetrics::from_settings_and_font(&Settings::default(), &face());
    let mut renderer = Renderer::new(&device, &queue, FORMAT, m, Faces::single(face()));
    let (cols, rows) = (20u16, 4u16);
    let target = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let reference = emuterra_termgpu::device::offscreen_target_in(&device, W, H, FORMAT);
    let reference_view = reference.create_view(&wgpu::TextureViewDescriptor::default());

    let mut term = emuterra_termcore::Terminal::new(cols, rows);
    term.advance(b"gjpqy gjpqy\r\nHANDOVER.md git\r\n$ gjpqy");
    let snap = term.snapshot();
    let band = [0.15, 0.16, 0.18, 1.0];
    let ch = chrome(&m, band);
    let mut front = FrontBuffer::new(&device, FORMAT, (W, H));
    renderer.set_frame_clip(None);
    renderer.render_chrome(front.view(), &snap, &ch);
    front.mark_drawn();

    // The caret's frame: the cursor's cell and a strip at the bottom of the window.
    let (col, row) = (snap.cursor.col, snap.cursor.row);
    let strip = ClipRect::of_band(0.0, (H - 12) as f32, W as f32, 12.0);
    renderer.set_frame_clip(Some(emuterra_termgpu::pipeline::FrameClip {
        // The cells whose ink can reach the scissor: a row of descenders overhangs
        // the row below it, so the cells reach one row further than the pixels do.
        cells: DamageRegion::Rect(CellRect::new(
            col.saturating_sub(2),
            row.saturating_sub(2),
            (col + 3).min(cols),
            (row + 3).min(rows),
        )),
        pixels: vec![
            {
                let first =
                    ClipRect::of_cell(col.saturating_sub(1), row.saturating_sub(1), &m, ch.origin);
                let last = ClipRect::of_cell(
                    (col + 1).min(cols - 1),
                    (row + 1).min(rows - 1),
                    &m,
                    ch.origin,
                );
                ClipRect {
                    x0: first.x0,
                    y0: first.y0,
                    x1: last.x1,
                    y1: last.y1,
                }
            },
            strip,
        ],
    }));
    renderer.render_chrome(front.view(), &snap, &ch);
    front.present_to(&device, &queue, &target_view);
    let partial = read_back(&device, &queue, &target);

    renderer.set_frame_clip(None);
    renderer.render_chrome(&reference_view, &snap, &ch);
    let full = read_back(&device, &queue, &reference);
    let bad = partial
        .chunks(4)
        .zip(full.chunks(4))
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .count();
    let first: Vec<(usize, usize)> = partial
        .chunks(4)
        .zip(full.chunks(4))
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(i, _)| (i % W as usize, i / W as usize))
        .take(30)
        .collect();
    assert_eq!(
        bad, 0,
        "{bad} pixels differ from a full redraw, first at {first:?}"
    );
}
