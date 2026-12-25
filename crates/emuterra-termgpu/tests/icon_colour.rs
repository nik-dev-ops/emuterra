//! Is an icon drawn on an **sRGB** surface the icon's own colour?
//!
//! ## Why this file exists
//!
//! The window's surface is an sRGB one, and the icons' bytes are sRGB (they are what
//! `resvg` wrote, and their tint is `icons::tint_of`'s sRGB triple). Two sRGBs in a
//! row is one too many: the sampler can decode the texture to linear and the surface
//! can encode it back — a round trip that returns the byte — or the sampler can hand
//! the shader the byte as if it were linear and the surface can encode **that**, which
//! brightens every icon by the transfer function. The difference is not subtle
//! (`182` comes out `220`) and no test in the tree asserted the byte, so nobody had
//! asked the question.
//!
//! The answer is a readback: one icon in the store, one [`IconQuad`] in the chrome,
//! an `Rgba8UnormSrgb` target, and the centre pixel against the bytes that went in.
//! Nothing else is in the frame — no grid text, no rect, no label — so the pixel can
//! only be the icon.
//!
//! ## This test is the **decisive** one, and the mutation proof
//!
//! Change [`emuterra_termgpu::image::ImageStore::FORMAT`] back to `Rgba8Unorm` and
//! this test fails with the double-encoded byte in the message. That is the whole
//! argument for the format, measured rather than read off the fragment shader.

use emuterra_session::Settings;
use emuterra_termcore::{Grid, Snapshot};
use emuterra_termgpu::atlas::load_font;
use emuterra_termgpu::device::{adapter_and_device, offscreen_target_in, PowerPreference};
use emuterra_termgpu::image::DecodedImage;
use emuterra_termgpu::pipeline::{Chrome, Faces, IconQuad, Renderer};
use emuterra_termgpu::RenderMetrics;

/// The icon's bytes.
///
/// Every channel is a **mid** value on purpose: `0` and `255` are the two bytes the
/// transfer function leaves alone, so an icon in white or black would pass whether
/// the texture were sRGB-tagged or not. `182 / 108 / 44` are three different points
/// on the curve, so a linear-as-sRGB mix-up moves all three by different amounts.
const ICON: [u8; 4] = [182, 108, 44, 255];

fn face() -> fontdue::Font {
    load_font(include_bytes!("../../../assets/fonts/mono-test.ttf")).expect("the bundled font")
}

fn metrics() -> RenderMetrics {
    RenderMetrics::from_settings(&Settings::default())
}

/// Render the icon, read the whole target back, and return the pixel at `(x, y)`.
fn icon_pixel_in(format: wgpu::TextureFormat, at: (u32, u32)) -> [u8; 4] {
    let (_i, _a, device, queue) =
        adapter_and_device(PowerPreference::LowPower).expect("a device (llvmpipe is enough)");
    let m = metrics();
    let (w, h) = (64u32, 64u32);
    let mut renderer = Renderer::new(&device, &queue, format, m, Faces::single(face()));
    let id = renderer
        .put_icon(&DecodedImage::solid(8, 8, ICON))
        .expect("the icon is inside the icon store's limits");
    let mut chrome = Chrome::plain([0.0, 0.0, 0.0, 1.0], m.cell_width, m.cell_height, 8, 8);
    chrome.size = (w as f32, h as f32);
    chrome.icons.push(IconQuad::new(24.0, 24.0, 16.0, 16.0, id));

    let target = offscreen_target_in(&device, w, h, format);
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    renderer.render_chrome(&view, &Snapshot::of(&Grid::new(8, 8)), &chrome);

    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("icon readback"),
        size: (w * h * 4) as u64,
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
                bytes_per_row: Some(w * 4),
                rows_per_image: Some(h),
            },
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |r| {
        r.expect("mapping the icon readback buffer");
    });
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = buf.slice(..).get_mapped_range().expect("the readback maps");
    // The centre of an `8 px` texel grid drawn at `16 px` may fall between two texels,
    // but the image is one colour, so the filter can only return that colour.
    let o = (((at.1 * w) + at.0) * 4) as usize;
    let pixel = [data[o], data[o + 1], data[o + 2], data[o + 3]];
    drop(data);
    buf.unmap();
    pixel
}

#[test]
fn an_icon_on_an_srgb_surface_is_the_colour_its_bytes_say() {
    let got = icon_pixel_in(wgpu::TextureFormat::Rgba8UnormSrgb, (31, 31));
    // The bound is **1**, and it is the adapter's own precision rather than a
    // tolerance for a wrong colour: the same file measures the adapter's sRGB
    // decode one unit from this crate's `f32` function at `182` (below), so a
    // byte-for-byte assertion here would be a per-adapter failure mode. The
    // fault this test exists for is **38** units away (`182` double-encoded is
    // `220`), and a texture that skipped the decode is 63 away, so one unit
    // cannot hide either.
    for (channel, (seen, want)) in got.iter().zip(ICON.iter()).enumerate() {
        assert!(
            seen.abs_diff(*want) <= 1,
            "channel {channel} of an icon drawn on the sRGB surface came out {seen} and the \
             icon's bytes say {want} (the whole pixel is {pixel:?}): the icon's bytes are \
             sRGB and the surface is sRGB, so the texture must be sRGB-tagged \
             (`Rgba8UnormSrgb`) — sampling sRGB bytes as linear and letting the surface \
             encode them again is a double encode, and `182` comes out as `220`",
            pixel = &got[..3]
        );
    }
}

/// The **linear** target is the other side of the same coin, and it is what the CPU
/// path is compared against.
///
/// An sRGB-tagged texture sampled into a linear target is the icon's **linear**
/// value, not its byte (`srgb_to_linear(182 / 255) × 255 ≈ 119`). This is asserted so
/// that the test above cannot pass for the wrong reason — a renderer that wrote the
/// icon's byte through untouched would satisfy the sRGB target and fail here.
///
/// The bound is **1** and it is measured: the adapter decodes `182` to `120` where
/// this crate's `f32` transfer function gives `119`, one unit at the bottom of the
/// encode. The bound cannot hide the fault it is for: an untextured byte would be
/// `182`, sixty-three units away.
#[test]
fn the_same_icon_on_a_linear_target_is_its_linear_value() {
    let got = icon_pixel_in(wgpu::TextureFormat::Rgba8Unorm, (31, 31));
    let expected: Vec<u8> = ICON[..3]
        .iter()
        .map(|b| {
            (emuterra_session::colour::srgb_to_linear(f32::from(*b) / 255.0) * 255.0).round() as u8
        })
        .collect();
    for (channel, (seen, want)) in got[..3].iter().zip(expected.iter()).enumerate() {
        assert!(
            seen.abs_diff(*want) <= 1,
            "channel {channel} of the icon on a linear target is {seen} and the transfer \
             function says {want}: an sRGB texture sampled into a linear target is the \
             icon's linear value, not its byte (the whole pixel is {pixel:?})",
            pixel = &got[..3]
        );
    }
    assert_eq!(got[3], ICON[3], "the alpha byte is not a colour");
}
