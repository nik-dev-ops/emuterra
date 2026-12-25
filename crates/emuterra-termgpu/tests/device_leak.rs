//! The renderer must not leak: hundreds of offscreen frames, identical
//! descriptor count.
//!
//! It covers everything this crate owns: the wgpu device, the pipeline, the
//! atlas and the per-frame instance buffers.
//!
//! The window half of the criterion lives in
//! `crates/emuterra-ui/tests/close_leak.rs`, and why it is measured differently
//! is written down there: on this machine (WSLg + Wayland) sustained drawing
//! through a winit event loop breaks the compositor connection
//! ([winit#4306](https://github.com/rust-windowing/winit/issues/4306)), so a
//! frame-loop claim is not measurable through a window here. Measuring the
//! renderer offscreen is both deterministic and strictly about our own code.

#![cfg(target_os = "linux")]

fn fd_count() -> usize {
    std::fs::read_dir("/proc/self/fd")
        .expect("/proc/self/fd exists on Linux")
        .count()
}

#[test]
fn two_hundred_offscreen_frames_leak_nothing() {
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

    let target = emuterra_termgpu::device::offscreen_target(&device, 640, 200);
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = emuterra_termgpu::Renderer::new(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8Unorm,
        metrics,
        emuterra_termgpu::Faces::single(font),
    );

    let mut grid = emuterra_termcore::Grid::new(80, 24);
    for c in "Hello from the first frame of emuterra".chars() {
        grid.print(c);
    }
    let snapshot = emuterra_termcore::Snapshot::of(&grid);

    // Warm up: the swapchain-equivalent allocations happen on the first frames.
    for _ in 0..8 {
        renderer.render(&view, &snapshot);
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
    }
    let before = fd_count();

    for _ in 0..200 {
        renderer.render(&view, &snapshot);
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
    }
    let after = fd_count();

    assert_eq!(
        after, before,
        "200 offscreen frames changed the descriptor count from {before} to {after}"
    );
}
