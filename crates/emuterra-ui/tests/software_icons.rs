//! The **CPU-drawn window rasterises its icons** and caches them.
//!
//! ## The gap this file closes
//!
//! `Window::icon_resolver` answered `None` on the CPU path, because an icon was
//! a texture in the renderer's icon store and the CPU path has no device to hold
//! one. The painter's fallback is the label's first letter on a plate, so the
//! window was not broken — it was a window whose every toolbar button, tree row
//! and tab said its first letter instead of drawing its icon.
//!
//! The CPU path now has its own store (`emuterra_termgpu::software::SoftwareRenderer::put_icon`),
//! and this file proves the **window** uses it: the resolver hands back a
//! handle, the frame drawn from that handle differs from the frame without it,
//! and the icon's tint is in the picture.
//!
//! ## The rasterisation counter
//!
//! The tint closure is called **only** when an icon is rasterised: on a cache
//! hit the resolver returns the stored handle and never looks at the manifest.
//! So counting the closure's calls counts rasterisations — and that is the only
//! way to see the cache from outside the window, since a re-rasterisation into a
//! released slot returns the same numeric handle.

use emuterra_termgpu::image::ImageId;
use emuterra_termgpu::pipeline::{Chrome, Faces, IconQuad};
use emuterra_termgpu::RenderMetrics;
use emuterra_ui::icons::IconId;
use emuterra_ui::window::Window;

/// The tint this test hands every icon: mid-tone, so the picture's colour is a
/// claim and not a `255` that the encode leaves alone.
const TINT: [u8; 4] = [182, 108, 44, 255];

#[path = "support/private_display.rs"]
mod private_display;

fn face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// What the probe saw, carried out of the event loop.
struct Answer {
    first: Option<ImageId>,
    second: Option<ImageId>,
    after_clear: Option<ImageId>,
    rasterisations: u8,
    /// Pixels in the icon's rectangle that differ from the frame without it,
    /// **before** `clear_icons`.
    changed: usize,
    /// Pixels in the rectangle that are the tint the resolver was given,
    /// before `clear_icons`.
    tinted: usize,
    /// The same count for the handle from **before** `clear_icons`, drawn
    /// **after** it. Zero is the claim: the CPU store was emptied.
    stale_changed: usize,
    /// The same count for the handle the resolver gave after the clear.
    refreshed_changed: usize,
}

struct Probe {
    metrics: RenderMetrics,
    faces: Faces,
    answer: Option<Answer>,
}

impl winit::application::ApplicationHandler for Probe {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        let mut window = Window::new(event_loop, "emuterra", self.metrics, self.faces.clone())
            .expect("the CPU-drawn window opens");

        // The tint closure counts rasterisations. `Cell` because the resolver
        // takes an `Fn` and this has to be readable after the resolver is
        // dropped — and because the count is a side effect of a hit or a miss,
        // not part of the colour.
        let rasterisations = std::cell::Cell::new(0u8);
        let mut resolver = window.icon_resolver(|_role| {
            rasterisations.set(rasterisations.get() + 1);
            Some(TINT)
        });
        let first = resolver(IconId("session"), 16);
        let second = resolver(IconId("session"), 16);
        drop(resolver);

        // One frame with `handle`'s icon in the chrome, and the same frame with
        // no icon: how many pixels of the 16 x 16 rectangle changed, and how
        // many of them are the tint.
        let size = window.window().inner_size();
        let (cw, ch) = window.cell_size();
        let snapshot = emuterra_termcore::Snapshot::of(&emuterra_termcore::Grid::new(20, 5));
        let frame = |window: &mut Window, handle: ImageId| -> (usize, usize) {
            let mut with = Chrome::plain([0.0, 0.0, 0.0, 1.0], cw, ch, 20, 5);
            with.size = (size.width as f32, size.height as f32);
            with.icons
                .push(IconQuad::new(10.0, 10.0, 16.0, 16.0, handle));
            let without = Chrome {
                icons: Vec::new(),
                ..with.clone()
            };
            // The CPU path's readback is the framebuffer **encoded** the way
            // the sRGB surface holds it, so the tint's sRGB bytes are what the
            // picture has.
            let a = window.read_snapshot(&snapshot, &with).expect("the frame");
            let b = window
                .read_snapshot(&snapshot, &without)
                .expect("the frame");
            let w = size.width.max(1) as usize;
            let at = |pixels: &[u8], x: usize, y: usize| -> [u8; 4] {
                let o = (y * w + x) * 4;
                [pixels[o], pixels[o + 1], pixels[o + 2], pixels[o + 3]]
            };
            let mut changed = 0usize;
            let mut tinted = 0usize;
            for y in 10..26usize {
                for x in 10..26usize {
                    let p = at(&a, x, y);
                    if p != at(&b, x, y) {
                        changed += 1;
                    }
                    if p[0].abs_diff(TINT[0]) <= 3
                        && p[1].abs_diff(TINT[1]) <= 3
                        && p[2].abs_diff(TINT[2]) <= 3
                    {
                        tinted += 1;
                    }
                }
            }
            (changed, tinted)
        };
        let (changed, tinted) = match first {
            Some(handle) => frame(&mut window, handle),
            None => (0, 0),
        };

        // The store is emptied on a theme change and on a scale change. Draw the
        // **old** handle now, before anything is rasterised into the emptied
        // store: this is what exercises the CPU arm of `Window::clear_icons`. If
        // it did not reach the software store, slot 0 would still hold the icon
        // and this frame would draw it. (Drawing it *after* the re-rasterisation
        // would prove nothing — the new icon takes slot 0 back, and a handle is a
        // slot number, not a generation.)
        window.clear_icons();
        let stale_changed = match first {
            Some(handle) => frame(&mut window, handle).0,
            None => 0,
        };
        let mut resolver = window.icon_resolver(|_role| {
            rasterisations.set(rasterisations.get() + 1);
            Some(TINT)
        });
        let after_clear = resolver(IconId("session"), 16);
        drop(resolver);
        let refreshed_changed = match after_clear {
            Some(handle) => frame(&mut window, handle).0,
            None => 0,
        };

        self.answer = Some(Answer {
            first,
            second,
            after_clear,
            rasterisations: rasterisations.get(),
            changed,
            tinted,
            stale_changed,
            refreshed_changed,
        });
        event_loop.exit();
    }

    fn window_event(
        &mut self,
        _event_loop: &winit::event_loop::ActiveEventLoop,
        _id: winit::window::WindowId,
        _event: winit::event::WindowEvent,
    ) {
        // Nothing: the window is opened, asked and closed in `resumed`.
    }
}

#[test]
fn a_cpu_drawn_window_rasterises_and_caches_its_icons() {
    emuterra_ui::software::force_cpu_path("the test asks for the CPU path");

    let mut probe = Probe {
        metrics: RenderMetrics::for_test(),
        faces: Faces::single(face()),
        answer: None,
    };
    // A private display: the test asks for X11, and a window manager is
    // entitled to re-place or lose a window on the person's own display.
    let _display = private_display::PrivateDisplay::start()
        .expect("the test needs an X server without a window manager: install Xvfb");
    let event_loop =
        emuterra_ui::window::build_event_loop_with(emuterra_ui::window::DisplayBackend::X11)
            .expect("the event loop");
    event_loop
        .run_app(&mut probe)
        .expect("the application runs on the CPU path");

    let answer = probe.answer.expect("the window was opened");
    // The first claim: the CPU path answers with a handle instead of the
    // painter's fallback. Remove the `Backing::Cpu` arm of the resolver and
    // this is `None`.
    let first = answer
        .first
        .expect("the CPU path answered `None`: the toolbar buttons are back to their initials");
    assert_eq!(
        answer.second,
        Some(first),
        "the same (use, size) on the second frame is a different handle"
    );
    assert!(
        answer.after_clear.is_some(),
        "after `clear_icons` the resolver answered `None` — a theme change would leave \
         the window without icons for the rest of the session"
    );

    // One rasterisation for the pair of asks, and a second after the cache was
    // cleared. `Window::clear_icons` clears the cache unconditionally, so this
    // count is two whether or not the store behind it was emptied — the store's
    // half of the clear is `stale_changed` below, not this.
    assert_eq!(
        answer.rasterisations, 2,
        "the icon was rasterised {} times; two asks around one clear is exactly two \
         rasterisations, and a cache that missed on every frame would be three",
        answer.rasterisations
    );

    // The handle from before the clear draws **nothing** after it: the CPU arm of
    // `clear_icons` emptied the software store. Remove that arm and this is the
    // 112-or-so pixels the icon used to cover.
    assert_eq!(
        answer.stale_changed, 0,
        "a handle from before `clear_icons` still draws: the CPU store was not emptied, \
         so a theme change would keep drawing the old tint"
    );
    assert!(
        answer.refreshed_changed > 100,
        "the icon the resolver handed back after the clear changed {} pixels: the store \
         was emptied but the new icon does not draw",
        answer.refreshed_changed
    );

    // The picture has the icon in it, and it is the tint it was given.
    eprintln!(
        "the CPU window's icon: {} of 256 pixels differ from the frame without it, {} \
         are the tint; after clear_icons the stale handle changed {}, the new one {}",
        answer.changed, answer.tinted, answer.stale_changed, answer.refreshed_changed
    );
    assert!(
        answer.changed > 100,
        "only {} pixels of the icon's 16 x 16 rectangle changed: the CPU frame drew the \
         plate and not the icon",
        answer.changed
    );
    // A `Filled` icon at 16 px is mostly anti-aliased coverage, so the number of
    // pixels at the tint's **full** value is small and measured (20 here); it is
    // not the icon's area. Zero is the number a picture without the icon has.
    assert!(
        answer.tinted >= 10,
        "only {} pixels are the icon's tint {TINT:?}: the icon was rasterised but its \
         colour did not reach the picture",
        answer.tinted
    );
}
