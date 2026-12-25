//! The window: the winit event loop, the surface, and the drop order that keeps
//! the process free of leaked handles.
//!
//! ## Why there is one event loop and many windows
//!
//! Winit permits **exactly one event loop per process** — it is a global
//! connection to the display server, and `EventLoop::new()` a second time is a
//! hard error ("EventLoop can't be recreated"). That is what actually leaks
//! anyway: the per-window resources are the window, the surface and its
//! swapchain, the device and the renderer's GPU allocations — not the loop,
//! which is created once and lives for the process.
//!
//! ## The drop order is the point
//!
//! Each [`Drawable`] holds the `wgpu::Surface` **before** the `wgpu::Device`.
//! Rust drops fields in declaration order, and a surface that outlives its
//! device keeps the swapchain's platform handles alive — which is exactly the
//! leak this crate is measured on. The field order is load-bearing and the
//! comment is on the field so nobody reorders it for tidiness.
//!
//! ## The wgpu 30 surface API
//!
//! Written against the reworked wgpu-30 surface, verified by compiling: a
//! surface is made from a window-handle provider
//! (`Instance::create_surface(window)` — which **takes ownership** of the
//! window, and is how the surface becomes `'static`), acquisition returns a
//! `CurrentSurfaceTexture` **status enum** rather than a `Result`, and a frame
//! is presented with `Queue::present(texture)` rather than `texture.present()`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use emuterra_termgpu::device::{GpuError, PowerPreference};
use emuterra_termgpu::metrics::RenderMetrics;
use emuterra_termgpu::pipeline::{Faces, GridDraw, Renderer};
use winit::event::WindowEvent;
use winit::event_loop::{EventLoop, EventLoopBuilder};

use crate::geometry;
use crate::icons::IconId;
use crate::theme;
use crate::WindowError;

/// The title of every terminal window: the product's name.
///
/// The taskbar and Alt-Tab show it, so it says which program the window is; the
/// tabs name the sessions.
pub const WINDOW_TITLE: &str = "Emuterra";

fn debug_damage_rows(damage: emuterra_termcore::DamageRegion, total: usize) -> usize {
    match damage {
        emuterra_termcore::DamageRegion::Rows { from, to }
        | emuterra_termcore::DamageRegion::Lines { from, to } => to.saturating_sub(from).min(total),
        emuterra_termcore::DamageRegion::None => 0,
        emuterra_termcore::DamageRegion::Rect(rect) => rect.y1.saturating_sub(rect.y0) as usize,
        emuterra_termcore::DamageRegion::Full => total,
    }
}

fn damage_for_frame(
    requested: emuterra_termcore::DamageRegion,
    force_full: bool,
    front_needs_full: bool,
) -> emuterra_termcore::DamageRegion {
    if force_full || front_needs_full {
        emuterra_termcore::DamageRegion::Full
    } else {
        requested
    }
}

fn log_debug_damage(damage: emuterra_termcore::DamageRegion, total: usize) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if *ENABLED.get_or_init(|| std::env::var_os("EMUTERRA_DEBUG_DAMAGE").is_some()) {
        let rows = debug_damage_rows(damage, total);
        eprintln!("EMUTERRA_DEBUG_DAMAGE rows={rows}/{total} damage={damage:?}");
    }
}

/// Build an event loop that may be created off the main thread.
#[cfg(target_os = "linux")]
pub fn build_event_loop() -> Result<EventLoop<()>, winit::error::EventLoopError> {
    build_event_loop_with(DisplayBackend::Auto)
}

/// Which display server the window talks to (`ui.display_backend`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DisplayBackend {
    /// Let winit decide from the environment.
    #[default]
    Auto,
    X11,
    Wayland,
}

impl DisplayBackend {
    /// Read the choice from a settings string; anything unknown is `Auto`.
    pub fn from_setting(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "x11" => DisplayBackend::X11,
            "wayland" => DisplayBackend::Wayland,
            _ => DisplayBackend::Auto,
        }
    }

    /// Read the choice from the settings, through the schema's own key.
    ///
    /// `ui.display_backend` is the person's answer; an absent key — or a value
    /// the schema refused and `Settings::load` normalised — is [`Self::Auto`],
    /// which is the platform's own choice.
    pub fn from_settings(settings: &emuterra_session::Settings) -> Self {
        settings
            .get("ui.display_backend")
            .and_then(|value| value.as_str())
            .map(Self::from_setting)
            .unwrap_or_default()
    }
}

#[cfg(target_os = "linux")]
pub fn build_event_loop_with(
    backend: DisplayBackend,
) -> Result<EventLoop<()>, winit::error::EventLoopError> {
    use winit::platform::wayland::EventLoopBuilderExtWayland;
    use winit::platform::x11::EventLoopBuilderExtX11;
    // Both backends need the `any_thread` flag and which one is actually used is
    // decided by the builder's own choice below. The method names collide,
    // hence the fully qualified calls rather than `use ... as _`.
    let mut b = EventLoop::builder();
    EventLoopBuilderExtX11::with_any_thread(&mut b, true);
    EventLoopBuilderExtWayland::with_any_thread(&mut b, true);
    // winit 0.30's **supported** choice. `WINIT_UNIX_BACKEND` was removed in
    // 0.29 — setting it is a setting that does nothing — and the environment
    // picks Wayland first whenever `WAYLAND_DISPLAY` is present, so `x11`
    // could never win without this.
    match backend {
        DisplayBackend::Auto => {}
        DisplayBackend::X11 => {
            EventLoopBuilderExtX11::with_x11(&mut b);
        }
        DisplayBackend::Wayland => {
            EventLoopBuilderExtWayland::with_wayland(&mut b);
        }
    }
    dpi_aware_event_loop(b)
}

/// Build an event loop that may be created off the main thread (other
/// platforms do not require it).
#[cfg(not(target_os = "linux"))]
pub fn build_event_loop() -> Result<EventLoop<()>, winit::error::EventLoopError> {
    dpi_aware_event_loop(EventLoop::builder())
}

/// [`build_event_loop_with`] on a platform whose event loop wants the **main**
/// thread unless it is told otherwise.
///
/// The function's contract is "an event loop that may be created off the main
/// thread", and on Windows winit refuses a loop built anywhere else —
///
/// Initializing the event loop outside of the main thread is a significant
/// cross-platform compatibility hazard. … you can use the
/// `EventLoopBuilderExtWindows::any_thread` function.
///
/// — which is what [`build_event_loop`] (the product's own main-thread loop,
/// where the hazard is a real signal) keeps doing. A test binary runs every
/// test on a thread of its own and not on the process's main thread, so a
/// window test that asks this function for a loop is asking for exactly the
/// permission winit names. It is a **permissive** flag on the builder and
/// changes nothing about the loop the product itself builds.
#[cfg(windows)]
pub fn build_event_loop_with(
    _backend: DisplayBackend,
) -> Result<EventLoop<()>, winit::error::EventLoopError> {
    use winit::platform::windows::EventLoopBuilderExtWindows;
    let mut b = EventLoop::builder();
    b.with_any_thread(true);
    dpi_aware_event_loop(b)
}

/// The other platforms: `auto` only, and the loop as winit makes it.
#[cfg(not(any(target_os = "linux", windows)))]
pub fn build_event_loop_with(
    _backend: DisplayBackend,
) -> Result<EventLoop<()>, winit::error::EventLoopError> {
    dpi_aware_event_loop(EventLoop::builder())
}

/// The event loop, with the process's **DPI awareness** set first.
///
/// ## Why the awareness is set **here**
///
/// Every event loop this crate builds goes through this function — the
/// product's own main thread loop, the one a test builds off the main
/// thread, and the software window's — so there is one place where the order
/// is written down.
///
/// ## Why the **product** makes the call
///
/// `winit` 0.30 sets the same context when the loop is built
/// (`SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)`, falling back to
/// `PER_MONITOR_AWARE`), so the window would be Per-Monitor v2 aware **by an
/// accident of a dependency** — a fact about that dependency's release and
/// not about this product. The call is the product's own, and the proof is
/// too: the test in
/// [tests/window_chrome.rs](../../crates/emuterra-ui/tests/window_chrome.rs)
/// reads the **effective** context
/// (`GetDpiAwarenessContextForProcess`) and compares it with
/// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2` through the operating
/// system's own `AreDpiAwarenessContextsEqual`.
///
/// The call is **idempotent** — a process that is already aware keeps the
/// context it has — so the order does not matter for the second call, and
/// [`theme::apply_platform_dpi_awareness`] is the one place that makes it.
fn dpi_aware_event_loop<T>(
    mut builder: EventLoopBuilder<T>,
) -> Result<EventLoop<T>, winit::error::EventLoopError> {
    theme::apply_platform_dpi_awareness();
    builder.build()
}

/// The per-window GPU resources, in the order they must be dropped.
///
/// The surface is declared **first** so it is dropped **before** the device.
///
/// `window` and `instance` are kept because both are needed to **re-create**
/// the surface: a `Lost` surface cannot be revived by `configure()` alone —
/// wgpu's own example (`examples/standalone/02_hello_window`) assigns a fresh
/// `instance.create_surface(window.clone())` in that branch. Without them here
/// the only correct action on `Lost` would be to give up on the window.
pub struct Drawable {
    /// Dropped before `device`: see the module comment.
    pub surface: wgpu::Surface<'static>,
    pub window: std::sync::Arc<winit::window::Window>,
    pub instance: wgpu::Instance,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub renderer: Renderer,
    /// The persistent front texture every frame is drawn into before it is blitted to the
    /// swapchain (the swapchain keeps nothing between frames, so a partial frame needs
    /// somewhere to keep the rest). `None` until the first frame, recreated on a size change.
    pub front: Option<emuterra_termgpu::front::FrontBuffer>,
    /// Whether the very first frame has been drawn straight into the swapchain image.
    pub first_frame_direct: bool,
    /// The cadence of the cheap device **maintenance** poll — see
    /// [`emuterra_termgpu::device::DevicePoll`] for why the window owes it and
    /// for why the poll is once a second and not once a frame.
    ///
    /// It sits on the drawable because the frames it counts are the drawable's:
    /// [`Drawable::end_front`] is the one door every GPU frame is presented
    /// through, and the device the poll is called on is the one beside it.
    pub device_poll: emuterra_termgpu::device::DevicePoll,
    /// Set by wgpu's error callback so the next frame can redraw the full surface.
    validation_error: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// A window with a GPU surface and a renderer, ready to draw.
///
/// ## Two backings, and why
///
/// The window is drawn either by the **GPU** (the swapchain, the atlas, the
/// image store) or by the **CPU** (a `softbuffer` surface and a
/// [`emuterra_termgpu::SoftwareRenderer`]) — and which one is decided when the
/// window is created, because a machine with **no GPU adapter** has no
/// surface to configure and no device to draw with.
///
/// The choice is a **sum type** and not a flag, because the two backings have
/// nothing in common: the GPU one owns a device, a queue and a surface, and
/// the CPU one owns a software surface and a software renderer. A flag would
/// mean every method asking "and is the GPU there?", and a method that forgot
/// would draw on a machine that has no GPU.
pub struct Window {
    /// `None` only inside [`Window::run`], which takes the drawable into the
    /// event closure. It is an `Option` rather than a dummy value because
    /// `wgpu::Device` has no `Default` — there is nothing to fabricate.
    backing: Option<Backing>,

    /// What **this** frame carries — the grid's cells and the pixels it may
    /// write.
    ///
    /// ## Why the window holds it
    ///
    /// Because the clip is a property of the **frame** and not of the
    /// renderer, and the window is what the application asks for a frame
    /// through. The CPU path reads it to clip the pixels it writes; the GPU
    /// path hands it to the renderer, which turns it into a **scissor**.
    ///
    /// `None` for an ordinary frame: the whole surface is cleared and the
    /// whole grid is drawn.
    frame_clip: Option<emuterra_termgpu::pipeline::FrameClip>,
    /// Cell rows changed since the previous frame. The first frame is always full.
    damage_region: emuterra_termcore::DamageRegion,
    /// A layout, font, or theme change invalidates the pixels in the front texture.
    force_full_damage: bool,
    /// Whether `terminal.font_ligatures` is on, kept so a rebuilt backing is
    /// handed the same answer. The shapers themselves live in the renderer.
    ligatures_enabled: bool,

    /// The file this window's own geometry is written to.
    ///
    /// ## Why the window owns the path
    ///
    /// Because the file is the window's own last state, and the geometry
    /// module's rule is one file per owner in the data directory. The path is
    /// **handed over once**, when the window is created — `main.rs` passes the
    /// paths it composed, so a capture's file is the capture directory's — and
    /// every saving door then writes to the same file: the router's close, the
    /// application's `Ctrl+Q`, and [`Window::save_geometry`]. The caller that
    /// composes the paths is the only one that answers where any of the
    /// program's files live. The **product's** window therefore resolves none
    /// of its own; [`Window::new`], for a window made **without** an
    /// application, falls back to the platform's path.
    geometry_path: PathBuf,

    /// `(use, pixel size) -> the handle in the **renderer that draws this
    /// window**`.
    ///
    /// ## Why it is on the window and not in the renderer
    ///
    /// The **textures** (or, on the CPU path, the pixels) belong to the renderer: a
    /// handle means nothing outside the store that made it. The **decision** to
    /// rasterise does not belong to either renderer — it needs the theme's tint,
    /// and the renderers know nothing about themes. It is also the same decision on
    /// both paths, so it is written once, here, above the sum type.
    ///
    /// ## Keyed by the size as well as the use
    ///
    /// Because one use has one texture or pixmap **per size**. A cache keyed by the
    /// use alone would hand a 16 px tree icon to a 32 px toolbar button and draw it
    /// stretched, or the other way round — and the second is invisible on a screen
    /// where the wrong one happens to look about right.
    icon_cache: std::collections::HashMap<(IconId, u32), emuterra_termgpu::image::ImageId>,
    /// The `(use, size)` pairs whose rasterisation **failed**, so the reason is logged
    /// **once** and not on every frame of the rest of the session.
    ///
    /// Without it a missing icon writes the same `tracing::warn!` sixty times a second,
    /// which is how a real fault disappears into a log nobody reads.
    icon_failures: std::collections::HashSet<(IconId, u32)>,
    /// How many times [`Window::clear_icons`] has emptied the cache — a **test
    /// instrument**, the same kind as `TerminalApp::redraw_requests`.
    ///
    /// A cleared store and a stale store look alike from outside: the handle a
    /// caller holds is a slot number either way, and the picture is the only
    /// thing that says which store it came from. A test *with* a window can read
    /// the picture (`tests/software_icons.rs`); a test of the **application's**
    /// wiring cannot, because the window belongs to the application once
    /// [`crate::TerminalApp::with_window`] has it. This count is how
    /// `tests/theme_icons.rs` sees that a theme change reached the store.
    icon_clears: u64,
}

/// What draws the window's pixels.
enum Backing {
    /// The GPU path: the swapchain and the renderer.
    ///
    /// **Boxed**: the GPU's half is 1384 bytes and the CPU's is 216, and an
    /// enum as big as its largest variant is an enum every copy pays for.
    Gpu(Box<Drawable>),
    /// The CPU path: the software surface and the software renderer.
    ///
    /// **Boxed** for the same reason as the GPU's half.
    Cpu(Box<CpuWindow>),
}

/// The CPU path's half of a window.
///
/// The **surface** presents a framebuffer the software renderer drew, and the
/// **renderer** draws it. The caret's rectangles are kept here because they
/// are the renderer's state on the GPU path too — the window hands them over
/// once per frame and the renderer draws them with the grid.
struct CpuWindow {
    window: std::sync::Arc<winit::window::Window>,
    surface: crate::software::SoftwareSurface,
    renderer: emuterra_termgpu::SoftwareRenderer,
    cursor_rects: Vec<(f32, f32, f32, f32)>,
    /// The last frame's **pixels**, for a **partial** frame to draw into.
    ///
    /// ## Why the window keeps them
    ///
    /// Because a partial frame changes one cell and leaves the rest of the
    /// surface as it was, and a framebuffer that is built from scratch
    /// cannot: its background is the whole surface's. So the CPU path keeps
    /// the last frame's pixels and the next frame draws into them.
    ///
    /// `None` until the first frame has been drawn, and `None` again after a
    /// **resize** — the surface's size changed and the old pixels are of a
    /// surface that is not there any more.
    frame: Option<emuterra_termgpu::Framebuffer>,
}

impl CpuWindow {
    /// The CPU path's half of a window.
    ///
    /// ## Why this can fail, and what it says
    ///
    /// A machine with **no GPU adapter** may also have no `softbuffer`
    /// backend — a DRM/KMS console without a display server, a browser. The
    /// reason is the caller's to say in words, so this returns the sentence
    /// rather than a bare `Err`.
    fn new(
        window: std::sync::Arc<winit::window::Window>,
        metrics: RenderMetrics,
        faces: Faces,
    ) -> Result<Self, String> {
        let mut surface = crate::software::SoftwareSurface::new(window.clone())?;
        let size = window.inner_size();
        surface.resize(size.width, size.height)?;
        Ok(Self {
            window,
            surface,
            renderer: emuterra_termgpu::SoftwareRenderer::new(metrics, faces),
            cursor_rects: Vec::new(),
            frame: None,
        })
    }
}

impl Drawable {
    /// Re-configure the surface at the window's current size.
    /// The view this frame is drawn into: the **front texture**, at the swapchain image's
    /// size and format. A texture that was just created has undefined contents, so a frame
    /// that carries a partial clip is drawn as a full frame instead (`clip` dropped), and a
    /// full frame marks the texture as complete. The clip is handed to the renderer here.
    fn begin_front(
        &mut self,
        frame: &wgpu::SurfaceTexture,
        clip: Option<emuterra_termgpu::pipeline::FrameClip>,
    ) -> wgpu::TextureView {
        if self.front.is_none() && !self.first_frame_direct {
            // The first frame goes straight to the swapchain image: it is a full frame by
            // definition, and `end_front` presents it as it is.
            self.first_frame_direct = true;
            self.renderer.set_frame_clip(None);
            return frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
        }
        let size = (frame.texture.width(), frame.texture.height());
        let clip = clip.map(|clip| clip.clamped_to_surface(size.0, size.1));
        let format = frame.texture.format();
        let stale = self
            .front
            .as_ref()
            .is_none_or(|f| f.size() != size || f.format() != format);
        if stale {
            self.front = Some(emuterra_termgpu::front::FrontBuffer::new(
                &self.device,
                format,
                size,
            ));
        }
        let front = self.front.as_mut().expect("created above");
        let partial = clip.as_ref().is_some_and(|c| !c.pixels.is_empty());
        let clip = if partial && !front.is_drawn() {
            None
        } else {
            clip
        };
        if !(clip.as_ref().is_some_and(|c| !c.pixels.is_empty())) {
            front.mark_drawn();
        }
        self.renderer.set_frame_clip(clip);
        front.view().clone()
    }

    /// Presents the frame: one full-screen draw of the front texture into the swapchain image.
    ///
    /// **Every** GPU frame comes through here, which is what makes this the one
    /// place that can say "a frame was submitted" — the fact the maintenance
    /// poll's cadence counts. Counting is an add and a compare: no `device.poll`
    /// happens on this path, because the poll belongs to the tick that follows
    /// the burst and not to the frame inside it (see
    /// [`emuterra_termgpu::device::DevicePoll`]).
    fn end_front(&mut self, frame: wgpu::SurfaceTexture) {
        self.device_poll.frame_submitted();
        if self.front.is_none() {
            // The direct first frame: already drawn into the swapchain image.
            self.queue.submit([]);
            self.queue.present(frame);
            return;
        }
        if let Some(front) = self.front.as_ref() {
            let view = frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            front.present_to(&self.device, &self.queue, &view);
        }
        self.queue.present(frame);
    }

    fn reconfigure(&mut self) {
        let size = self.window.inner_size();
        self.config.width = size.width.max(1);
        self.config.height = size.height.max(1);
        self.surface.configure(&self.device, &self.config);
    }

    /// Build a brand-new surface for the same window.
    ///
    /// Needed because a `Lost` surface cannot be brought back by
    /// `configure()`. Failure is left to the next frame: `self.surface` keeps
    /// its (lost) value, and the acquisition will report `Lost` again rather
    /// than this method inventing a reason to panic.
    fn recreate_surface(&mut self) {
        match self.instance.create_surface(self.window.clone()) {
            Ok(surface) => {
                self.surface = surface;
                self.reconfigure();
            }
            Err(_) => {
                // The window went away underneath us; nothing to do but let the
                // next acquisition report it.
            }
        }
    }
}

/// Whether the surface the adapter offers can **present** to this window.
///
/// wgpu answers a surface that cannot present to an adapter with an **empty**
/// format list (`SurfaceCapabilities::default`), and *never* with an error:
/// `Surface::configure` is where that surface becomes a panic. So "no formats"
/// is the answer to ask for **before** configuring anything — the window is
/// then drawn by the CPU, and the common refusal costs no panic at all.
fn surface_can_present(caps: &wgpu::SurfaceCapabilities) -> bool {
    !caps.formats.is_empty()
}

/// One four-byte texel of a surface texture as **RGBA** — the order every
/// caller of [`read_texture_rgba`] compares.
///
/// The window picks the **first sRGB** format the adapter offers, and on this
/// host that is `B8G8R8A8_SRGB`: blue first. Copying those bytes out as they
/// are is a picture whose red and blue are swapped — the theme's border
/// `#8a8a95` became `#958a8a` in every committed Linux picture before this
/// conversion. The surface's own formats are four eight-bit channels in one of
/// these two orders; the other formats are left as they are, because a
/// caller that read back one of them would be reading a texture this window
/// never makes.
fn texel_as_rgba(format: wgpu::TextureFormat, texel: [u8; 4]) -> [u8; 4] {
    match format {
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => {
            [texel[2], texel[1], texel[0], texel[3]]
        }
        _ => texel,
    }
}

/// Copies a texture back as **RGBA**, row-major and unpadded.
///
/// Free and not a method so a test can read a texture it made itself, with the
/// surface's own format, without a window: the channel order is exactly the
/// part a machine with a presentable surface would otherwise have to prove.
fn read_texture_rgba(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
) -> Result<Vec<u8>, ReadbackError> {
    let width = texture.width().max(1);
    let height = texture.height().max(1);
    // `bytes_per_row` must be a multiple of 256, so a narrow surface is
    // padded; the padding is dropped before the pixels are compared.
    let unpadded = width as usize * 4;
    let padded = unpadded.div_ceil(256) * 256;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: (padded * height as usize) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("readback"),
    });
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded as u32),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([enc.finish()]);

    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r.map_err(|_| ()));
    });
    wait_for_readback(
        &rx,
        || {
            // Poll once without blocking. A backend's wait can remain blocked
            // past its timeout, so the deadline must stay in this Rust loop.
            let _ = device.poll(wgpu::PollType::Poll);
        },
        std::time::Duration::from_secs(5),
        std::time::Duration::from_millis(50),
    )?;
    let format = texture.format();
    let mapped = slice
        .get_mapped_range()
        .map_err(|_| ReadbackError::MapFailed)?;
    let mut out = Vec::with_capacity(unpadded * height as usize);
    for y in 0..height as usize {
        let row = &mapped[y * padded..y * padded + unpadded];
        for texel in row.as_chunks::<4>().0 {
            out.extend_from_slice(&texel_as_rgba(format, *texel));
        }
    }
    drop(mapped);
    Ok(out)
}

#[derive(Debug, PartialEq, Eq)]
enum ReadbackError {
    MapFailed,
    CallbackDropped,
    MapTimedOut(std::time::Duration),
}

/// Drive a readback's map callback without allowing any backend poll to wait
/// past the overall deadline.
fn wait_for_readback(
    rx: &std::sync::mpsc::Receiver<Result<(), ()>>,
    mut poll: impl FnMut(),
    timeout: std::time::Duration,
    poll_interval: std::time::Duration,
) -> Result<(), ReadbackError> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match rx.try_recv() {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(())) => return Err(ReadbackError::MapFailed),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err(ReadbackError::CallbackDropped);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }

        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Err(ReadbackError::MapTimedOut(timeout));
        }
        poll();

        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Err(ReadbackError::MapTimedOut(timeout));
        }
        match rx.recv_timeout(remaining.min(poll_interval)) {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(())) => return Err(ReadbackError::MapFailed),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err(ReadbackError::CallbackDropped);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

/// The platform's `window.toml`, for a window made **without** an application.
///
/// The product never asks this: `main.rs` composes the paths, and the app hands
/// the window the capture directory's file. `Window::new` (a test or an
/// example) and an application built without a geometry path fall back to this
/// one place; the app logs when it takes the second case, because that would
/// be the capture defect returning quietly.
pub(crate) fn platform_geometry_path() -> PathBuf {
    emuterra_session::paths::Paths::resolve().window_geometry_file()
}

/// The geometry at `path`, or `None` for the first run.
///
/// ## Why a geometry file that cannot be read does not stop the window
///
/// Because the file is **the window's own last state** and not a setting: a
/// person with a broken or unreadable `window.toml` must still get a window,
/// and the OS's default size is a perfectly good window. So the fault is
/// **logged** — with the set-aside name, when the file did not parse — and the
/// answer is `None`, which creates the window exactly as the first run does.
///
/// The **path is a parameter** because the caller composes the paths — a
/// capture's file is the capture directory's — and the same file is what the
/// window writes when it closes.
fn stored_geometry(path: &Path) -> Option<geometry::WindowGeometry> {
    match geometry::read(path) {
        Ok(geometry) => geometry,
        Err(error) => {
            tracing::warn!("the window geometry could not be read: {error}");
            None
        }
    }
}

/// The geometry to write, from the parts the platform answered.
///
/// This is the **seam** between a platform that can say where the window is and
/// one that cannot: `position` is the result of `outer_position().ok()`, and a
/// platform whose answer is "not supported" (Wayland) gives `None` — with the
/// size still there. The write is never skipped because the place is unknown;
/// it is skipped only when there is no window to ask.
fn geometry_from_parts(
    size: winit::dpi::PhysicalSize<u32>,
    position: Option<winit::dpi::PhysicalPosition<i32>>,
    maximised: bool,
) -> geometry::WindowGeometry {
    geometry::WindowGeometry {
        width: size.width,
        height: size.height,
        position: position.map(|position| geometry::Position {
            x: position.x,
            y: position.y,
        }),
        maximised,
    }
}

/// The displays that exist **now**, as the placement rule needs them.
///
/// The primary display is asked for and not assumed to be the list's first
/// entry: winit's list order is the platform's business, and a rule that
/// guessed the primary display would put a window on the wrong screen on a
/// machine whose primary is not the first one listed.
///
/// A platform that cannot name a primary display falls back to the first
/// entry — [`geometry::placement`] needs one display to answer with when the
/// stored corner is on none of them.
fn current_displays(event_loop: &winit::event_loop::ActiveEventLoop) -> Vec<geometry::Display> {
    let monitors: Vec<_> = event_loop.available_monitors().collect();
    let primary = event_loop.primary_monitor();
    monitors
        .iter()
        .enumerate()
        .map(|(index, monitor)| {
            let position = monitor.position();
            let size = monitor.size();
            geometry::Display {
                x: position.x,
                y: position.y,
                width: size.width,
                height: size.height,
                primary: match &primary {
                    Some(primary) => primary == monitor,
                    None => index == 0,
                },
            }
        })
        .collect()
}

/// What a dialog window is created with, apart from the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialogSpec {
    /// The window title: the panel's title.
    pub title: String,
    /// The client size in physical pixels.
    pub size: (u32, u32),
    /// Where the outer window goes, or the platform's choice.
    pub position: Option<(i32, i32)>,
    /// Whether the person may resize it (the kind's rule).
    pub resizable: bool,
    /// The smallest client size the person may drag it to, physical
    /// pixels; `None` for a window that cannot be resized.
    pub min_size: Option<(u32, u32)>,
    /// The owner's `HWND` (Windows only; `None` elsewhere or without an owner).
    pub owner_hwnd: Option<isize>,
}

/// Where the dialog's attributes are written: winit's `WindowAttributes` in
/// the product, a recorder in a test (the platform half of
/// `WindowAttributes` cannot be read back).
pub trait DialogSink: Sized {
    /// The window title.
    fn title(self, title: &str) -> Self;
    /// The client size, physical pixels.
    fn size(self, size: (u32, u32)) -> Self;
    /// The outer position, physical pixels.
    fn position(self, position: (i32, i32)) -> Self;
    /// Whether the window may be resized.
    fn resizable(self, resizable: bool) -> Self;
    /// The smallest client size, physical pixels.
    fn min_size(self, size: (u32, u32)) -> Self;
    /// Which caption buttons the window has.
    fn buttons(self, close: bool, maximize: bool, minimize: bool) -> Self;
    /// The app icon.
    fn icon(self) -> Self;
    /// Windows: the owner window.
    fn owner_hwnd(self, hwnd: isize) -> Self;
    /// Windows: no taskbar entry.
    fn skip_taskbar(self) -> Self;
    /// X11: the `_NET_WM_WINDOW_TYPE_DIALOG` window type.
    fn x11_dialog(self) -> Self;
}

impl DialogSink for winit::window::WindowAttributes {
    fn title(self, title: &str) -> Self {
        self.with_title(title)
    }
    fn size(self, size: (u32, u32)) -> Self {
        self.with_inner_size(winit::dpi::PhysicalSize::new(size.0, size.1))
    }
    fn position(self, position: (i32, i32)) -> Self {
        self.with_position(winit::dpi::PhysicalPosition::new(position.0, position.1))
    }
    fn resizable(self, resizable: bool) -> Self {
        self.with_resizable(resizable)
    }
    fn min_size(self, size: (u32, u32)) -> Self {
        self.with_min_inner_size(winit::dpi::PhysicalSize::new(size.0, size.1))
    }
    fn buttons(self, close: bool, maximize: bool, minimize: bool) -> Self {
        use winit::window::WindowButtons;
        let mut buttons = WindowButtons::empty();
        if close {
            buttons |= WindowButtons::CLOSE;
        }
        if maximize {
            buttons |= WindowButtons::MAXIMIZE;
        }
        if minimize {
            buttons |= WindowButtons::MINIMIZE;
        }
        self.with_enabled_buttons(buttons)
    }
    fn icon(self) -> Self {
        self.with_window_icon(crate::app_icon::window_icon(32))
    }
    #[cfg(windows)]
    fn owner_hwnd(self, hwnd: isize) -> Self {
        use winit::platform::windows::WindowAttributesExtWindows;
        self.with_owner_window(hwnd)
    }
    #[cfg(not(windows))]
    fn owner_hwnd(self, _hwnd: isize) -> Self {
        self
    }
    #[cfg(windows)]
    fn skip_taskbar(self) -> Self {
        use winit::platform::windows::WindowAttributesExtWindows;
        self.with_skip_taskbar(true)
    }
    #[cfg(not(windows))]
    fn skip_taskbar(self) -> Self {
        self
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    fn x11_dialog(self) -> Self {
        use winit::platform::x11::{WindowAttributesExtX11, WindowType};
        self.with_x11_window_type(vec![WindowType::Dialog])
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    fn x11_dialog(self) -> Self {
        self
    }
}

/// Write a dialog's attributes into `sink`: the common part, then the
/// platform's (Windows: owned and off the taskbar; X11: the dialog window
/// type; Wayland has no parent relation and the dialog falls back to the
/// in-window sheet before it gets here).
///
/// A fixed dialog has a close button only; a resizable one adds maximise.
/// None has minimise: an owned window minimises with its owner.
pub fn dialog_attributes_into<S: DialogSink>(sink: S, spec: &DialogSpec) -> S {
    let mut sink = sink
        .title(&spec.title)
        .size(spec.size)
        .resizable(spec.resizable)
        .buttons(true, spec.resizable, false)
        .icon();
    if let Some(position) = spec.position {
        sink = sink.position(position);
    }
    if let Some(min) = spec.min_size.filter(|_| spec.resizable) {
        sink = sink.min_size(min);
    }
    #[cfg(windows)]
    {
        if let Some(hwnd) = spec.owner_hwnd {
            sink = sink.owner_hwnd(hwnd);
        }
        sink = sink.skip_taskbar();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        sink = sink.x11_dialog();
    }
    sink
}

/// The attributes of a **dialog window**.
pub fn dialog_attributes(spec: &DialogSpec) -> winit::window::WindowAttributes {
    dialog_attributes_into(winit::window::Window::default_attributes(), spec)
}

/// The native handle of a window as an `HWND`, on Windows.
pub fn hwnd_of(window: &winit::window::Window) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

impl Window {
    /// Build a window from a live `ActiveEventLoop`, with a surface and a
    /// renderer.
    ///
    /// winit 0.30 deprecates `EventLoop::create_window` in favour of
    /// `ActiveEventLoop::create_window` (`Event::Resumed`), and the reason is
    /// real rather than stylistic: on some platforms (macOS in particular) the
    /// window must be created once the loop is actually running. So the window
    /// is built from the loop's own handle — which is the shape the leak helper
    /// cannot use, and it drives a **one-shot** pump instead.
    pub fn new(
        event_loop: &winit::event_loop::ActiveEventLoop,
        title: &str,
        metrics: RenderMetrics,
        faces: Faces,
    ) -> Result<Self, WindowError> {
        // A window made without an application (a test, an example) reads and
        // writes the platform's own file. The **product** hands the path over
        // instead: `main.rs` composes it, and for a capture that is the capture
        // directory's file.
        let geometry_path = platform_geometry_path();
        Self::with_visibility(event_loop, title, metrics, faces, true, &geometry_path)
    }

    /// The same window, created **invisible** when `visible` is `false`.
    ///
    /// ## Why the visibility is a parameter and not a second door
    ///
    /// Because the **accessibility adapter** *panics* if the window is already
    /// visible: the platform's screen reader has to be attached before the window
    /// is mapped, or the tree arrives after the first paint and the reader never
    /// sees the window it was waiting for. So the window is created invisible, the
    /// adapter is made, and the window is shown by whoever asked for it to be
    /// hidden.
    ///
    /// One function with a flag and not two constructors: the two callers differ
    /// by **one** decision, and a second door is a second thing that can
    /// disagree about how a window is built.
    ///
    /// ## What the platforms do with it
    ///
    /// X11 and Windows honour it (`with_visible(false)` creates the window
    /// unmapped or hidden) and `set_visible(true)` maps or shows it. **Wayland
    /// cannot**: winit's Wayland backend has no visibility at all — `is_visible()`
    /// answers `None` — so the window is shown when its surface is committed and
    /// the adapter's own check (`is_visible() == Some(true)`) is false there.
    /// The tree is therefore published on Wayland too, and the window is never
    /// hidden from the person.
    // Creates the window with the given initial visibility.
    pub fn with_visibility(
        event_loop: &winit::event_loop::ActiveEventLoop,
        title: &str,
        metrics: RenderMetrics,
        faces: Faces,
        visible: bool,
        geometry_path: &Path,
    ) -> Result<Self, WindowError> {
        // The process's **DPI awareness** is already set: it was set when the
        // event loop was built, and every loop this crate builds goes through
        // `dpi_aware_event_loop`. It has to be set **before** the loop — the
        // operating system caches the process's answer — so it is not asked
        // for again here, where a window is about to exist and the answer
        // could no longer change.

        // The window's **last size and place**, read **before** the window is
        // created: the platform's builder takes the size and the position as
        // attributes, and a window created first and moved afterwards is a
        // window that appears at the OS's default and then jumps.
        //
        // The placement is the whole rule in `geometry::placement`: a missing
        // file, a size of zero (a window closed while minimised) or a file that
        // cannot be read gives `None`, and the window is created exactly as the
        // first run created it — the OS's size, centred by the OS.
        //
        // The **maximised** flag lives on the geometry and not on the
        // placement, because it is not a question about where the window goes;
        // it is applied after the window exists, since winit's builder has no
        // maximised attribute.
        //
        // `geometry_path` is the **caller's** path and is not resolved here:
        // `main.rs` composes the paths, and a capture's file must be the
        // capture directory's, not the person's own.
        let stored = stored_geometry(geometry_path);
        let placement = stored
            .as_ref()
            .and_then(|geometry| geometry::placement(geometry, &current_displays(event_loop)));
        let mut attributes = winit::window::Window::default_attributes()
            .with_title(title)
            .with_visible(visible)
            // The window's **own** icon, asked for at creation: the title bar,
            // the Alt-Tab list and the taskbar entry show it from the very
            // first paint. Setting it afterwards would leave a flash of the
            // platform's generic icon.
            .with_window_icon(crate::app_icon::window_icon(32));
        if let Some(placement) = placement {
            attributes = attributes.with_inner_size(winit::dpi::PhysicalSize::new(
                placement.width,
                placement.height,
            ));
            // A platform that cannot report a window's position stores none, and
            // the OS places the window. Asking for a position there would be
            // this program inventing a place the platform already ignored.
            if let Some(position) = placement.position {
                attributes = attributes
                    .with_position(winit::dpi::PhysicalPosition::new(position.x, position.y));
            }
        }

        // The proof of a page opens its natural reference at the client size the
        // stepped window reached (`ci/dialog-proof.ps1 -MainWindow`); off in
        // shipped builds.
        #[cfg(all(windows, feature = "test-hooks"))]
        if let Some((w, h)) = crate::dialog_test_hook::main_inner_size() {
            attributes = attributes.with_inner_size(winit::dpi::PhysicalSize::new(w, h));
        }

        // The taskbar's entry is the **big** icon (`ICON_BIG`) on Windows, and
        // the system scales the one image down to every size it wants — so the
        // taskbar gets the 256 px rendering and the title bar the 32 px one.
        // A platform without a taskbar of its own has no such attribute.
        #[cfg(windows)]
        {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes = attributes.with_taskbar_icon(crate::app_icon::window_icon(256));
        }

        // The window is kept in an `Arc` and the **clone** is handed to wgpu.
        // This is wgpu's own recommended shape
        // (`examples/standalone/02_hello_window`: `window: Arc<Window>`,
        // `instance.create_surface(window.clone())`): the surface becomes
        // `'static` without `unsafe`, *and* the window stays reachable, which is
        // what a resize or a lost surface needs.
        let winit_window = std::sync::Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|e| WindowError::EventLoop(e.to_string()))?,
        );
        // IME stays off (winit default): turning it on made Windows play the error
        // sound on every key in the terminal and the password field. Committed IME
        // text is still handled if a platform sends it.
        if stored.as_ref().is_some_and(|geometry| geometry.maximised) {
            winit_window.set_maximized(true);
        }

        // The window's **own** chrome: the icon the operating system draws in the
        // taskbar and beside the title bar, and the title bar's darkness.
        //
        // The **icon** is asked for in the attributes above, and not here: it
        // must be on the window before the first paint, or the taskbar and the
        // Alt-Tab list show the platform's generic icon for a moment.
        //
        // The **title bar's darkness** is applied here, and not in `main.rs`,
        // because this is where the window **exists** — the title bar needs the
        // window's own handle, which does not exist before this line.
        // `main.rs` decides *what* the chrome should be (`theme::title_bar_dark`)
        // and hands the answer over.
        // Re-read Windows high contrast on WM_SETTINGCHANGE.
        crate::high_contrast::watch_window(&winit_window);
        crate::file_dialog::remember_parent_of(&winit_window);
        // The proof of a page (`ci/dialog-proof.ps1 -MainWindow`) delivers a
        // scale change to the main window too; the hook is off in shipped builds.
        #[cfg(all(windows, feature = "test-hooks"))]
        if let Some(hwnd) = hwnd_of(&winit_window) {
            crate::dialog_test_hook::watch_main(hwnd);
        }
        theme::apply_frame_colour(&winit_window, theme::window_chrome().frame_rgb);
        if let Some(note) =
            theme::apply_title_bar(&winit_window, theme::window_chrome().dark_title_bar)
        {
            // The note is **not** a panic: a title bar that stayed light is a
            // fault a person can act on, and the window is still a window. It
            // goes to the log, to the program's standard error, and (below) to the
            // status strip through `theme::record_title_bar_failure`, because the
            // strip's own note was composed before this window existed.
            tracing::warn!("{note}");
            eprintln!("{note}");
            // And on the status strip: the window's tick takes it from here.
            theme::record_title_bar_failure(note);
        }

        // The **forced** CPU path: the person asked for it (`ui.renderer =
        // cpu`), or the program found that this machine has no adapter before
        // the window was created. Either way there is no GPU to talk to, and
        // wgpu is not even asked.
        if let Some(reason) = crate::software::forced_cpu_path() {
            tracing::warn!("the window is drawn by the CPU: {reason}");
            let cpu =
                CpuWindow::new(winit_window, metrics, faces).map_err(WindowError::EventLoop)?;
            return Ok(Self::with_backing(
                Backing::Cpu(Box::new(cpu)),
                geometry_path.to_path_buf(),
            ));
        }

        // The GL instance is made only after DX12 and Vulkan fail to create a
        // hardware device. Each retry gets its own instance and surface.
        let attempts = emuterra_termgpu::device::backend_attempts(
            cfg!(target_os = "windows"),
            std::env::var("WGPU_BACKEND").ok().as_deref(),
        );
        let chosen = emuterra_termgpu::device::run_backend_attempts(attempts, |attempt| {
            let instance = emuterra_termgpu::device::instance_with_display_and_backends(
                Some(Box::new(event_loop.owned_display_handle())),
                attempt.backends,
            );
            let surface = match instance.create_surface(winit_window.clone()) {
                Ok(surface) => surface,
                Err(error) => return Err(GpuError::DeviceLost(error.to_string())),
            };
            let table = emuterra_termgpu::device::describe_adapters_for_backends(
                &instance,
                attempt.backends,
                Some(&surface),
            );
            tracing::info!(step = attempt.label, "GPU adapters:\n{table}");
            if std::env::var_os("EMUTERRA_GPU_DIAG").is_some() {
                eprintln!("GPU adapters ({}):\n{table}", attempt.label);
            }
            emuterra_termgpu::device::choose_adapter_for_backends(
                &instance,
                attempt.backends,
                Some(&surface),
                PowerPreference::HighPerformance,
                attempt.adapter_class,
            )
            .and_then(|adapter| {
                emuterra_termgpu::device::device_for(&adapter)
                    .map(|(device, queue)| (instance, surface, adapter, device, queue))
            })
        });
        let ((instance, surface, adapter, device, queue), selected_attempt) = match chosen {
            Ok((parts, attempt)) => (parts, attempt),
            Err(error) => {
                tracing::warn!("no usable GPU device ({error}); the window is drawn by the CPU");
                crate::software::force_cpu_path(&format!("no usable GPU device: {error}"));
                let cpu =
                    CpuWindow::new(winit_window, metrics, faces).map_err(WindowError::EventLoop)?;
                return Ok(Self::with_backing(
                    Backing::Cpu(Box::new(cpu)),
                    geometry_path.to_path_buf(),
                ));
            }
        };
        let selected_step = selected_attempt.label;
        let validation_error = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let report_validation_error = std::sync::Arc::clone(&validation_error);
        let redraw_after_error = std::sync::Arc::clone(&winit_window);
        device.on_uncaptured_error(std::sync::Arc::new(move |error| {
            tracing::error!(%error, "uncaptured wgpu error; scheduling a full redraw");
            report_validation_error.store(true, std::sync::atomic::Ordering::Release);
            redraw_after_error.request_redraw();
        }));
        let adapter_name = emuterra_termgpu::device::adapter_label(&adapter);
        let label = format!("{adapter_name} — {selected_step}");
        tracing::info!(
            step = selected_step,
            "the window is drawn by the GPU: {adapter_name}"
        );
        if std::env::var_os("EMUTERRA_GPU_DIAG").is_some() {
            eprintln!("the window is drawn by the GPU: {label}");
        }
        crate::software::record_gpu_adapter(&label);

        let size = winit_window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        if std::env::var_os("EMUTERRA_GPU_DIAG").is_some() {
            eprintln!(
                "surface: formats={:?} present_modes={:?} alpha={:?} usages={:?}",
                caps.formats, caps.present_modes, caps.alpha_modes, caps.usages
            );
        }
        // **Ask before causing.** `Surface::get_capabilities` never fails: wgpu
        // answers a surface it cannot present to this adapter with an **empty**
        // format list, and `Surface::configure` then panics with *"Surface does
        // not support the adapter's queue family"*. Taking the CPU path here
        // means the common refusal has no panic, no stack trace and no
        // process-wide panic hook — the catch below stays as the net for the
        // failures nobody could predict.
        //
        // The reason is recorded on **both** process-wide answers: the forced
        // path, so a second window in this process does not ask the GPU again,
        // and the surface refusal, so the application can put the sentence on
        // the status strip after it has created this window (the opening note
        // was composed before the window existed).
        if !surface_can_present(&caps) {
            let detail = "the surface offers no presentable format";
            tracing::warn!(
                "the GPU surface cannot present ({detail}); the window is drawn by the CPU"
            );
            // The **same sentence** the caught panic below prints: this is the
            // common refusal, and a person at a terminal — and the capture's
            // own report, which reads this line from the run's log — has to
            // know which renderer drew the window.
            eprintln!("{}", crate::software::surface_refused(detail));
            crate::software::force_cpu_path(detail);
            crate::software::record_surface_refusal(detail);
            let cpu =
                CpuWindow::new(winit_window, metrics, faces).map_err(WindowError::EventLoop)?;
            return Ok(Self::with_backing(
                Backing::Cpu(Box::new(cpu)),
                geometry_path.to_path_buf(),
            ));
        }
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .unwrap_or(wgpu::TextureFormat::Rgba8Unorm);

        let config = wgpu::SurfaceConfiguration {
            // COPY_SRC is what lets `prove_drawn` read the swapchain back. Only
            // what the surface offers: the OpenGL backend's swapchain is
            // render-only (no COPY_SRC), and asking for it panics in configure.
            usage: (wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC)
                & caps.usages,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            // `AutoVsync`, not `Fifo`: the choice wgpu's own example makes, and
            // the one that stays correct if a platform has a better mode.
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
            desired_maximum_frame_latency: 2,
        };
        // The surface's configuration can **fail** — and wgpu answers a
        // validation error by panicking, not by returning an error. A machine
        // whose Vulkan driver exposes only Wayland surfaces (Mesa's llvmpipe
        // on this host) is exactly that case: the adapter is there, the
        // surface is not, and the program used to die here.
        //
        // The panic is caught, not swallowed: the payload is logged, and the
        // window is drawn by the CPU, which is the fallback the product
        // already has. The catch itself lives in
        // [`crate::software::configure_catching_panics`], so it is proved by a
        // test on a machine whose GPU works too.
        if let Err(detail) = crate::software::configure_catching_panics(|| {
            surface.configure(&device, &config);
        }) {
            tracing::warn!(
                "the GPU surface could not be configured ({detail}); the window is drawn by the CPU"
            );
            eprintln!("{}", crate::software::surface_refused(&detail.to_string()));
            // The **driver's own words**, unaltered: the sentence above replaces
            // the reason's full stops so it stays one sentence, and this line
            // keeps the driver's exact text in the log.
            eprintln!("the driver said:\n{detail}");
            // The process-wide answers, for the same two readers as the empty
            // capability list above.
            crate::software::force_cpu_path(&detail.to_string());
            crate::software::record_surface_refusal(&detail.to_string());
            // The window is **cloned**, not moved: `CpuWindow` takes an owned
            // `Arc<Window>`, and the clone gives the fallback its own handle
            // while this scope keeps `winit_window` owned and valid to its
            // end — the GPU path's struct literal below is in the same scope.
            let cpu = CpuWindow::new(winit_window.clone(), metrics, faces)
                .map_err(WindowError::EventLoop)?;
            return Ok(Self::with_backing(
                Backing::Cpu(Box::new(cpu)),
                geometry_path.to_path_buf(),
            ));
        }

        let renderer = Renderer::new(&device, &queue, format, metrics, faces);

        Ok(Self::with_backing(
            Backing::Gpu(Box::new(Drawable {
                surface,
                window: winit_window,
                instance,
                device,
                queue,
                config,
                renderer,
                front: None,
                first_frame_direct: false,
                device_poll: emuterra_termgpu::device::DevicePoll::new(),
                validation_error,
            })),
            geometry_path.to_path_buf(),
        ))
    }

    /// A window over one backing, with an empty icon cache.
    ///
    /// The cache is on the window rather than on either backing because the
    /// decision it holds — "rasterise this use at this size with this tint" — is
    /// the same on both paths; only the store the handle points into differs.
    fn with_backing(backing: Backing, geometry_path: PathBuf) -> Self {
        Self {
            backing: Some(backing),
            frame_clip: None,
            damage_region: emuterra_termcore::DamageRegion::Full,
            force_full_damage: true,
            ligatures_enabled: false,
            geometry_path,
            icon_cache: std::collections::HashMap::new(),
            icon_failures: std::collections::HashSet::new(),
            icon_clears: 0,
        }
    }

    /// The renderer, for a caller that has to build a [`Chrome`] before drawing.
    ///
    /// [`Chrome`]'s geometry is in the renderer's metrics, so a caller cannot build one
    /// without either borrowing it or repeating the arithmetic. Borrowing is the smaller of
    /// the two mistakes. Changes the font size and re-rasterises the atlas.
    ///
    /// Whether anything changed.
    ///
    /// ## There is only **one** copy of the metrics, and that is the point
    ///
    /// `Window` keeps none of its own: the renderer's [`Renderer::metrics`] is the window's,
    /// reachable through [`Window::renderer`]. A second copy would be a place for the two to
    /// disagree, and the disagreement would be a window whose grid is computed from one cell
    /// size and drawn at another — which only shows up after a zoom followed by a resize, and
    /// looks like a layout fault rather than two numbers.
    ///
    /// There is deliberately no second copy of the metrics held for this.
    pub fn set_font_size(&mut self, metrics: RenderMetrics) -> bool {
        let changed = match self.backing_mut() {
            Some(Backing::Gpu(d)) => d.renderer.set_font_size(metrics),
            Some(Backing::Cpu(c)) => c.renderer.set_metrics(metrics),
            None => false,
        };
        if changed {
            self.force_full_damage = true;
        }
        changed
    }

    /// Gives the renderer new metrics whatever changed, and has it drop the glyphs it
    /// cached — the path a settings write takes (a gamma or a slant leaves the cell
    /// alone, so [`Self::set_font_size`] would keep the old glyphs).
    pub fn replace_metrics(&mut self, metrics: RenderMetrics) {
        match self.backing_mut() {
            Some(Backing::Gpu(d)) => d.renderer.replace_metrics(metrics),
            Some(Backing::Cpu(c)) => {
                c.renderer.set_metrics(metrics);
            }
            None => {}
        }
        self.force_full_damage = true;
    }

    /// Gives the renderer a whole new set of faces (`terminal.font_family`).
    pub fn set_faces(&mut self, faces: emuterra_termgpu::Faces) {
        match self.backing_mut() {
            Some(Backing::Gpu(d)) => d.renderer.set_faces(faces),
            Some(Backing::Cpu(c)) => c.renderer.set_faces(faces),
            None => {}
        }
        self.force_full_damage = true;
    }

    /// Paints the title bar and the frame again, after `ui.theme` or
    /// `ui.dark_title_bar` was written.
    pub fn apply_title_chrome(&self, dark: bool, frame_rgb: Option<[u8; 3]>) {
        if self.backing().is_none() {
            return;
        }
        let window = self.window();
        crate::theme::apply_frame_colour(window, frame_rgb);
        if let Some(note) = crate::theme::apply_title_bar(window, dark) {
            tracing::warn!("{note}");
        }
    }

    /// Gives the renderer new chrome faces (regular, strong) and has it drop
    /// the glyphs it cached for the old ones.
    pub fn set_ui_faces(&mut self, ui: fontdue::Font, ui_strong: fontdue::Font) {
        match self.backing_mut() {
            Some(Backing::Gpu(d)) => d.renderer.set_ui_faces(ui, ui_strong),
            Some(Backing::Cpu(c)) => c.renderer.set_ui_faces(ui, ui_strong),
            None => {}
        }
        self.force_full_damage = true;
    }

    /// Turn ligature shaping on or off (`terminal.font_ligatures`), on whichever
    /// backing is drawing. The shapers are built from the terminal faces' bytes
    /// only when it turns on; off drops them and draws per character again.
    pub fn set_ligatures_enabled(&mut self, enabled: bool) {
        self.ligatures_enabled = enabled;
        match self.backing_mut() {
            Some(Backing::Gpu(d)) => d.renderer.set_ligatures_enabled(enabled),
            Some(Backing::Cpu(c)) => c.renderer.set_ligatures_enabled(enabled),
            None => {}
        }
        self.force_full_damage = true;
    }

    /// The metrics the window is drawing with, which is the renderer's.
    pub fn metrics(&self) -> RenderMetrics {
        match self.backing() {
            Some(Backing::Gpu(d)) => d.renderer.metrics(),
            Some(Backing::Cpu(c)) => c.renderer.metrics(),
            None => RenderMetrics::for_test(),
        }
    }

    /// The plain chrome for a grid of `cols`×`rows`, from whichever renderer
    /// this window has.
    ///
    /// The GPU path's [`Renderer`] lays the plain chrome out from its own
    /// metrics; the **CPU path** has no GPU renderer at all — the window's
    /// surface fell back to `softbuffer` — so the chrome is built from its own
    /// renderer's metrics by the same [`Chrome::plain`] the CPU renderer uses.
    /// One method, so a caller drawing a frame does not have to know which
    /// path it is on: a caller that asked `renderer()` on the CPU path would
    /// panic, and that panic would take the window down after the fallback had
    /// already saved it.
    ///
    /// After `run()` has taken the backing there is no renderer and no
    /// metrics at all, so this keeps the pre-fallback behaviour there: it
    /// asks [`Window::renderer`] and gets that method's own sentence rather
    /// than inventing a for-test chrome.
    ///
    /// [`Chrome::plain`]: emuterra_termgpu::pipeline::Chrome::plain
    pub(crate) fn plain_chrome(&self, cols: u16, rows: u16) -> emuterra_termgpu::pipeline::Chrome {
        match self.backing() {
            Some(Backing::Gpu(d)) => d.renderer.plain_chrome(cols, rows),
            Some(Backing::Cpu(c)) => {
                let m = c.renderer.metrics();
                emuterra_termgpu::pipeline::Chrome::plain(
                    m.background,
                    m.cell_width,
                    m.cell_height,
                    cols,
                    rows,
                )
            }
            None => self.renderer().plain_chrome(cols, rows),
        }
    }

    /// Hands the renderer the caret's rectangles.
    ///
    /// The same one-way path as [`Window::set_font_size`], and for the same
    /// reason: the state is the renderer's, so a second copy on `Window` is a
    /// place for the two to disagree, and the disagreement would be a caret whose
    /// bar is drawn where the window thinks the block is.
    /// Sets what **this** frame carries — the grid's cells and the pixels it
    /// may write.
    ///
    /// `None` for an ordinary frame: the whole surface is cleared and the
    /// whole grid is drawn. A **partial** frame — the frame the caret's blink
    /// asks for — carries the **caret's cell**, and the frame draws that cell
    /// and leaves the rest of the surface alone.
    pub fn set_frame_clip(&mut self, clip: Option<emuterra_termgpu::pipeline::FrameClip>) {
        self.frame_clip = clip;
    }

    /// Sets the terminal grid damage consumed by the next frame.
    pub fn set_damage_region(&mut self, damage: emuterra_termcore::DamageRegion) {
        if let Some(Backing::Gpu(drawable)) = self.backing.as_ref() {
            if drawable
                .validation_error
                .swap(false, std::sync::atomic::Ordering::AcqRel)
            {
                tracing::error!("recovering from wgpu validation error with a full redraw");
                self.force_full_damage = true;
            }
        }
        if !self.force_full_damage {
            self.damage_region = damage;
        }
    }

    /// Invalidates the persistent frame after any visible non-terminal state changes.
    pub fn invalidate_full_frame(&mut self) {
        self.force_full_damage = true;
    }

    /// Turns cell damage into the pixel scissor needed by the persistent front
    /// buffer. Rebuild the adjacent rows too: glyph ink can cross a cell edge.
    fn clip_for_damage(
        damage: emuterra_termcore::DamageRegion,
        rows: usize,
        metrics: RenderMetrics,
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Option<emuterra_termgpu::pipeline::FrameClip> {
        let (from, to) = match damage {
            emuterra_termcore::DamageRegion::Rows { from, to } => (from, to),
            emuterra_termcore::DamageRegion::Rect(rect) => {
                (usize::from(rect.y0), usize::from(rect.y1))
            }
            emuterra_termcore::DamageRegion::None
            | emuterra_termcore::DamageRegion::Lines { .. }
            | emuterra_termcore::DamageRegion::Full => return None,
        };
        if to <= from || metrics.cell_height <= 0.0 || chrome.size.0 <= 0.0 {
            return None;
        }
        let margin = (metrics.cell_height / 2.0).ceil() as i64;
        let y0 = (chrome.origin.1 + from as f32 * metrics.cell_height).floor() as i64 - margin;
        let y1 = (chrome.origin.1 + to as f32 * metrics.cell_height).ceil() as i64 + margin;
        let pixel_height = chrome.size.1.ceil() as i64;
        let y0 = y0.clamp(0, pixel_height);
        let y1 = y1.clamp(y0, pixel_height);
        Some(emuterra_termgpu::pipeline::FrameClip {
            cells: emuterra_termcore::DamageRegion::Rows {
                from: from.saturating_sub(1),
                to: to.saturating_add(1).min(rows),
            },
            pixels: vec![emuterra_termgpu::pipeline::ClipRect {
                x0: 0,
                y0,
                x1: chrome.size.0.ceil() as i64,
                y1,
            }],
        })
    }

    pub fn set_cursor_rects(&mut self, rects: &[(f32, f32, f32, f32)]) {
        match self.backing_mut() {
            Some(Backing::Gpu(d)) => d.renderer.set_cursor_rects(rects),
            Some(Backing::Cpu(c)) => c.cursor_rects = rects.to_vec(),
            None => {}
        }
    }

    /// The GPU renderer, when this window has one.
    ///
    /// ## `None` is a real answer
    ///
    /// The **CPU path** has no renderer: the atlas, the image store and the
    /// textures are the GPU's, and a window drawn by the CPU has none of them.
    /// A caller that asks for the renderer on the CPU path gets `None` and
    /// knows that the things only a GPU can do — the inline images and the
    /// atlas proofs — are not available in this window.
    pub fn renderer_opt(&self) -> Option<&Renderer> {
        match self.backing() {
            Some(Backing::Gpu(d)) => Some(&d.renderer),
            Some(Backing::Cpu(_)) => None,
            None => None,
        }
    }

    /// The GPU renderer, for the callers that are **certain** there is one.
    ///
    /// A panic with a sentence, and not a silent default: a caller that asks
    /// for the renderer of a window that has none has a bug, and the bug is
    /// that it did not ask [`Window::renderer_opt`].
    pub fn renderer(&self) -> &Renderer {
        self.renderer_opt().expect(
            "this window has no GPU renderer: it is drawn by the CPU, so the atlas, the \
             image store and the textures are not there. Ask `renderer_opt()` instead.",
        )
    }

    /// Whether this window has an **image store** — the GPU path's.
    ///
    /// The CPU path has none: a store holds GPU textures, and the CPU path
    /// draws no textures. A caller that uploads an image asks this first.
    pub fn has_image_store(&self) -> bool {
        matches!(self.backing(), Some(Backing::Gpu(_)))
    }

    /// The design's image store, mutably, for an upload or a release.
    ///
    /// The store is in the renderer because the **textures** are, and a texture
    /// belongs to the device that made it: an image uploaded through one device
    /// and drawn through another is the error whose message names neither the
    /// cause nor the fix. So the only way to reach it is through the window that
    /// owns the renderer.
    ///
    /// `None` on the CPU path, which has no store and no textures.
    pub fn images_mut_opt(&mut self) -> Option<&mut emuterra_termgpu::image::ImageStore> {
        match self.backing_mut() {
            Some(Backing::Gpu(d)) => Some(d.renderer.images_mut()),
            Some(Backing::Cpu(_)) => None,
            None => None,
        }
    }

    /// The design's image store, mutably, for a window that certainly has
    /// one.
    pub fn images_mut(&mut self) -> &mut emuterra_termgpu::image::ImageStore {
        self.images_mut_opt().expect(
            "this window has no image store: it is drawn by the CPU, which draws no \
             textures. Ask `images_mut_opt()` instead.",
        )
    }

    /// A resolver that hands the painter a drawable icon.
    ///
    /// The returned closure looks the `(use, size)` pair up in the cache, rasterises it
    /// with the theme's tint on a miss, uploads it into the renderer's **icon** store,
    /// and caches the handle.
    ///
    /// ## `cfg`, and why the tint arrives as an argument
    ///
    /// The pixels of a tinted icon carry the colour, so the rasteriser needs the theme.
    /// So the caller passes the tint it resolved and this function asks no questions.
    ///
    /// ## A miss is logged once and answered with `None`
    ///
    /// `None` is the painter's documented fallback: the label's first letter on a
    /// neutral plate. It is never a panic and never an empty hole — and it is **not**
    /// silent, because the reason goes to `tracing::warn!` the first time each
    /// `(use, size)` fails.
    ///
    /// ## Both paths draw them, and only the store differs
    ///
    /// The GPU path uploads the rasterised icon as a texture
    /// ([`Renderer::put_icon`]); the CPU path stores its pixels
    /// ([`emuterra_termgpu::software::SoftwareRenderer::put_icon`]) because there is
    /// no device to hold a texture. The **rasterisation and the cache** are above
    /// the two, so the painter is handed one handle per `(use, size)` whichever
    /// renderer draws the window — and the one `Chrome` the painter fills in is
    /// drawable by both.
    // The refusal names a **use of the icon manifest** and it goes to the log
    // (`warn_once`), not to a person in the window.
    // Returns a closure that resolves icon ids to cached GPU images at a pixel size.
    pub fn icon_resolver<'a>(
        &'a mut self,
        tint: impl Fn(Option<emuterra_session::themes::Role>) -> Option<[u8; 4]> + 'a,
    ) -> impl FnMut(IconId, u32) -> Option<emuterra_termgpu::image::ImageId> + 'a {
        move |id, px| {
            let key = (id, px);
            if let Some(hit) = self.icon_cache.get(&key) {
                return Some(*hit);
            }
            let entry = crate::icons::manifest().get(id).copied();
            let entry = match entry {
                Some(e) => e,
                None => {
                    self.warn_once(key, || format!("{id} is not a use in the icon manifest"));
                    return None;
                }
            };
            let img = match crate::icons::rasterize(id, px, tint(entry.tint)) {
                Ok(img) => img,
                Err(reason) => {
                    self.warn_once(key, move || reason.to_string());
                    return None;
                }
            };
            // The upload is the **only** thing the two paths do differently, so it
            // is the only thing in the match. The borrow of the backing ends with
            // the match, which is what lets a refusal be logged below.
            let upload = |window: &mut Self| match window.backing_mut() {
                Some(Backing::Gpu(d)) => {
                    d.renderer.put_icon(&img).map(Some).map_err(|e| e.reason())
                }
                // The CPU store is bounded by a manifest inside the binary and
                // cannot refuse a texture it has no device to create.
                Some(Backing::Cpu(c)) => Ok(Some(c.renderer.put_icon(&img))),
                // No window yet: the frame is going nowhere.
                None => Ok(None),
            };
            let mut uploaded = upload(self);
            if uploaded.is_err() {
                // A **full store** (`ICON_CAPACITY`): every interface zoom step rasterises the
                // whole toolbar at a new size into a store that still holds the old sizes, and
                // a few steps later it refuses — which drew the label's initial for the rest of
                // the session. The old sizes are dead weight: empty the store and the
                // cache, put this icon again, and let the next frame fetch the others.
                self.clear_icons();
                uploaded = upload(self);
                self.request_redraw();
            }
            match uploaded {
                Ok(Some(handle)) => {
                    self.icon_cache.insert(key, handle);
                    Some(handle)
                }
                Ok(None) => None,
                Err(reason) => {
                    // A **full store** is the one failure the cache cannot retry, and it
                    // is the reason `Renderer::clear_icons` exists. Naming it here is
                    // what turns "the icons stopped appearing" into a sentence somebody
                    // can act on.
                    self.warn_once(key, move || reason.to_string());
                    None
                }
            }
        }
    }

    /// Empties the icon cache **and** the store behind it, on either path.
    ///
    /// Called on a theme change and on a scale-factor change, and both are needed: the
    /// cache's handles would point at released slots after `clear_icons`, and a stale
    /// handle draws nothing at all (both renderers filter a handle the store does not
    /// know), which looks like an icon that failed to rasterise.
    pub fn clear_icons(&mut self) {
        self.icon_clears = self.icon_clears.saturating_add(1);
        self.icon_cache.clear();
        self.icon_failures.clear();
        match self.backing_mut() {
            Some(Backing::Gpu(d)) => d.renderer.clear_icons(),
            Some(Backing::Cpu(c)) => c.renderer.clear_icons(),
            None => {}
        }
        self.force_full_damage = true;
    }

    /// How many times [`Window::clear_icons`] has emptied the store.
    ///
    /// A **test instrument** (see the field's doc): the pixels a cleared store
    /// does not draw are proved in `tests/software_icons.rs`, and this count is
    /// how a test of the application — which owns the window — sees that its
    /// theme change reached the store.
    pub fn icon_clears(&self) -> u64 {
        self.icon_clears
    }

    /// Logs `message` the first time `key` fails, and never again for that key.
    fn warn_once(&mut self, key: (IconId, u32), message: impl FnOnce() -> String) {
        if self.icon_failures.insert(key) {
            tracing::warn!("emuterra icon: {}", message());
        }
    }

    /// The cell size the grid is laid out with, for turning cells into pixels.
    ///
    /// The **metrics** come from whichever renderer draws the window: the CPU
    /// path's renderer knows its own cell size, and asking the GPU's drawable
    /// there would panic.
    pub fn cell_size(&self) -> (f32, f32) {
        let m = match self.backing() {
            Some(Backing::Gpu(d)) => d.renderer.metrics(),
            Some(Backing::Cpu(c)) => c.renderer.metrics(),
            None => panic!("the window has no drawable after run() has taken it"),
        };
        (m.cell_width, m.cell_height)
    }

    /// The backing, for the methods that need one of them.
    fn backing(&self) -> Option<&Backing> {
        self.backing.as_ref()
    }

    /// The window's size in pixels, whichever path draws it.
    ///
    /// ## Why it is not the **drawable's** size
    ///
    /// The drawable belongs to the GPU path, and asking it on the CPU path
    /// would panic — in a *proof*, which is the last place a panic belongs.
    /// The window is there on both paths, so the window answers.
    fn inner_size(&self) -> Option<(u32, u32)> {
        match self.backing() {
            Some(Backing::Gpu(d)) => {
                let size = d.window.inner_size();
                Some((size.width, size.height))
            }
            Some(Backing::Cpu(c)) => {
                let size = c.window.inner_size();
                Some((size.width, size.height))
            }
            None => None,
        }
    }

    fn backing_mut(&mut self) -> Option<&mut Backing> {
        self.backing.as_mut()
    }

    /// The **glyph atlas's** edge in pixels, when the GPU path draws the window.
    pub fn atlas_dim(&self) -> Option<u32> {
        match self.backing() {
            Some(Backing::Gpu(d)) => Some(d.renderer.atlas_dim()),
            Some(Backing::Cpu(_)) => None,
            None => None,
        }
    }

    /// The drawable, for the methods that need it.
    ///
    /// ## The panic is the **point**
    ///
    /// A method that needs the GPU's device, its queue or its swapchain has no
    /// business running on the CPU path, and the way to say so is a panic with
    /// a sentence rather than a silent `None` that turns into a wrong picture
    /// three frames later.
    fn d(&self) -> &Drawable {
        match self.backing() {
            Some(Backing::Gpu(d)) => d,
            Some(Backing::Cpu(_)) => panic!(
                "this window is drawn by the CPU: it has no GPU device, no queue and no \
                 swapchain."
            ),
            None => panic!("the window has no drawable after run() has taken it"),
        }
    }

    fn d_mut(&mut self) -> &mut Drawable {
        match self.backing_mut() {
            Some(Backing::Gpu(d)) => d,
            Some(Backing::Cpu(_)) => panic!(
                "this window is drawn by the CPU: it has no GPU device, no queue and no \
                 swapchain."
            ),
            None => panic!("the window has no drawable after run() has taken it"),
        }
    }

    /// Draw one frame of `grid` and present it.
    ///
    /// The acquisition status is handled the way wgpu 30 wants it, and the three
    /// cases are genuinely different, which is why they are not merged:
    ///
    /// * `Outdated` — the size or format changed: reconfigure and draw next
    ///   time.
    /// * `Lost` — the surface is **gone** (a monitor change, a compositor
    ///   restart). `configure()` cannot revive it; wgpu's own example assigns a
    ///   brand-new `instance.create_surface(window.clone())` here, and that is
    ///   what `recreate_surface` does.
    /// * `Occluded` / `Timeout` — nothing to draw into this frame. Skipping is
    ///   correct; presenting would be work for nobody.
    /// * `Validation` — a programming error in the draw. It is **not** treated
    ///   as unreachable the way wgpu's example does, because that example's
    ///   reason does not hold here: it has no error scope and panics on the
    ///   validation path itself, whereas a terminal that loses a pane to a
    ///   panic is worse than one that drops a frame.
    ///
    /// `chrome` is everything in the window that is **not** the grid — the menu
    /// bar, the toolbar, the session tree, the tab strip, the status strip. It
    /// carries the grid's pixel origin, so passing a chrome laid out for a
    /// different window size puts the grid somewhere else; [`crate::chrome::paint`]
    /// is what keeps the two agreeing, and `tests/chrome_layout.rs` pins that.
    pub fn render_one_frame_of(
        &mut self,
        grid: &emuterra_termcore::Grid,
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Result<(), crate::UiError> {
        let snapshot = emuterra_termcore::Snapshot::of(grid);
        if let Some(Backing::Cpu(_)) = self.backing() {
            return self.render_cpu_frame(&snapshot, chrome, None);
        }
        let force_full_damage = self.force_full_damage;
        let requested_damage = self.damage_region;
        let clip = if force_full_damage {
            None
        } else {
            self.frame_clip.clone().or_else(|| {
                Self::clip_for_damage(
                    requested_damage,
                    usize::from(grid.rows()),
                    self.metrics(),
                    chrome,
                )
            })
        };
        let d = self.d_mut();
        let frame = match d.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated => {
                d.reconfigure();
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                d.recreate_surface();
                return Ok(());
            }
            _ => return Ok(()),
        };
        let size = (frame.texture.width(), frame.texture.height());
        let front_needs_full = d
            .front
            .as_ref()
            .is_none_or(|front| !front.is_drawn() || front.size() != size);
        let damage = damage_for_frame(requested_damage, force_full_damage, front_needs_full);
        log_debug_damage(damage, usize::from(grid.rows()));
        let view = d.begin_front(&frame, clip);
        d.renderer
            .render_chrome_damaged(&view, &snapshot, &damage, chrome);
        d.end_front(frame);
        self.force_full_damage = false;
        Ok(())
    }

    /// [`Self::render_one_frame_of`] with syntax spans, and a **second entry
    /// point** rather than a parameter on the first.
    ///
    /// The same reason [`Self::render_snapshots_of_split`] is a second entry point
    /// rather than a list parameter: every other caller in the workspace has no
    /// spans, and a parameter would make each of them pass an empty one to say so.
    /// The spans are a colour override the renderer applies to the frame; the
    /// `Grid` this reads is not modified, which is what keeps copy, search and the
    /// scrollback seeing what the program printed.
    pub fn render_one_frame_of_with_syntax(
        &mut self,
        grid: &emuterra_termcore::Grid,
        syntax: &[Vec<emuterra_termcore::syntax::Span>],
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Result<(), crate::UiError> {
        let snapshot = emuterra_termcore::Snapshot::of(grid);
        if let Some(Backing::Cpu(_)) = self.backing() {
            return self.render_cpu_frame(&snapshot, chrome, Some(syntax));
        }
        let force_full_damage = self.force_full_damage;
        let requested_damage = self.damage_region;
        let clip = if force_full_damage {
            None
        } else {
            self.frame_clip.clone().or_else(|| {
                Self::clip_for_damage(
                    requested_damage,
                    usize::from(grid.rows()),
                    self.metrics(),
                    chrome,
                )
            })
        };
        let d = self.d_mut();
        let frame = match d.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated => {
                d.reconfigure();
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                d.recreate_surface();
                return Ok(());
            }
            _ => return Ok(()),
        };
        let size = (frame.texture.width(), frame.texture.height());
        let front_needs_full = d
            .front
            .as_ref()
            .is_none_or(|front| !front.is_drawn() || front.size() != size);
        let damage = damage_for_frame(requested_damage, force_full_damage, front_needs_full);
        log_debug_damage(damage, usize::from(grid.rows()));
        let view = d.begin_front(&frame, clip);
        d.renderer
            .render_chrome_damaged_with_syntax(&view, &snapshot, &damage, chrome, syntax);
        d.end_front(frame);
        self.force_full_damage = false;
        Ok(())
    }

    /// Draw **two** snapshots and present them — a split's two panes.
    ///
    /// ## `Snapshot` and not `&Grid`, and why
    ///
    /// Because the caller cannot hold a `&Grid` across this call: `draw` needs
    /// `&mut self.window`, and a borrow of any pane's grid would be a borrow of all of
    /// `self` — the same reason the empty Home grid is taken out of its field rather
    /// than read from it.
    ///
    /// The same acquisition, the same present and the same error handling as
    /// [`Self::render_one_frame_of`]; a **second entry point** rather than a list
    /// parameter on the first because every other caller in the workspace — the
    /// examples, the proofs, `hello --verify` — has one grid and would then have to
    /// build a one-element list to say so.
    pub fn render_snapshots_of_split(
        &mut self,
        first: &emuterra_termcore::Snapshot,
        first_at: (f32, f32),
        second: &emuterra_termcore::Snapshot,
        second_at: (f32, f32),
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Result<(), crate::UiError> {
        if let Some(Backing::Cpu(_)) = self.backing() {
            return self.render_cpu_split(first, first_at, second, second_at, chrome, None);
        }
        let clip = self.frame_clip.clone();
        let d = self.d_mut();
        let frame = match d.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated => {
                d.reconfigure();
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                d.recreate_surface();
                return Ok(());
            }
            _ => return Ok(()),
        };
        let view = d.begin_front(&frame, clip);
        d.renderer
            .render_chrome_two_grids(&view, first, first_at, second, second_at, chrome);
        d.end_front(frame);
        Ok(())
    }

    /// [`Self::render_snapshots_of_split`] with spans, one `GridDraw` per grid.
    ///
    /// Each grid's spans travel **beside its own snapshot and origin**, which is
    /// the reason this is not six parameters: two lists of spans that belong to
    /// two grids can be transposed by a caller and by no compiler, and the result
    /// is a pane drawn in the other pane's colours rather than a failure.
    pub fn render_snapshots_of_split_with_syntax(
        &mut self,
        first: emuterra_termgpu::pipeline::GridDraw<'_>,
        second: emuterra_termgpu::pipeline::GridDraw<'_>,
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Result<(), crate::UiError> {
        self.render_snapshots_of_grids_with_syntax(&[first, second], chrome)
    }

    /// **Any number of grids** and the chrome — a quad's four panes, and every
    /// later split shape.
    ///
    /// Each grid's spans travel **beside its own snapshot and origin**, in its
    /// [`GridDraw`], so the panes' spans cannot be transposed. The window's draw
    /// path uses this door for every split of two or more panes; the two-grid
    /// spellings above are the same call with two elements.
    pub fn render_snapshots_of_grids_with_syntax(
        &mut self,
        draws: &[emuterra_termgpu::pipeline::GridDraw<'_>],
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Result<(), crate::UiError> {
        if let Some(Backing::Cpu(_)) = self.backing() {
            return self.render_cpu_grids(draws, chrome);
        }
        let clip = self.frame_clip.clone();
        let d = self.d_mut();
        let frame = match d.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated => {
                d.reconfigure();
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                d.recreate_surface();
                return Ok(());
            }
            _ => return Ok(()),
        };
        let view = d.begin_front(&frame, clip);
        d.renderer
            .render_chrome_grids_with_syntax(&view, draws, chrome);
        d.end_front(frame);
        Ok(())
    }

    /// [`Self::render_one_frame_of_with_syntax`] with **overrides** — the
    /// selection's background — beside the spans.
    ///
    /// The same shape as the syntax door and for the same reason: the
    /// renderer takes the overrides and knows nothing about the selection, so
    /// the window is what turns a selection into a list of cells.
    ///
    /// The **CPU path does not draw the overrides** — the software renderer
    /// has no overlay pass — so a window on the CPU path shows the text
    /// without the selection's colour. That is a limitation of the fallback
    /// and not a rule; the GPU path is the one the product ships.
    pub fn render_one_frame_of_with_overlays(
        &mut self,
        grid: &emuterra_termcore::Grid,
        syntax: &[Vec<emuterra_termcore::syntax::Span>],
        highlights: &[emuterra_termgpu::pipeline::CellHighlight],
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Result<(), crate::UiError> {
        let snapshot = emuterra_termcore::Snapshot::of(grid);
        if let Some(Backing::Cpu(_)) = self.backing() {
            return self.render_cpu_frame(&snapshot, chrome, Some(syntax));
        }
        let clip = self.frame_clip.clone();
        let d = self.d_mut();
        let frame = match d.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated => {
                d.reconfigure();
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                d.recreate_surface();
                return Ok(());
            }
            _ => return Ok(()),
        };
        let view = d.begin_front(&frame, clip);
        d.renderer
            .render_chrome_with_overlays(&view, &snapshot, chrome, syntax, highlights);
        d.end_front(frame);
        Ok(())
    }

    /// [`Self::render_snapshots_of_split_with_syntax`] with **overrides**
    /// beside the spans.
    ///
    /// Each grid's overrides travel **beside its own snapshot and origin**,
    /// which is the whole reason this is not another four parameters: two
    /// lists that belong to two grids can be transposed by a caller and by no
    /// compiler, and the result is a selection painted in the other pane.
    pub fn render_snapshots_of_split_with_overlays(
        &mut self,
        first: emuterra_termgpu::pipeline::GridDraw<'_>,
        second: emuterra_termgpu::pipeline::GridDraw<'_>,
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Result<(), crate::UiError> {
        self.render_snapshots_of_grids_with_overlays(&[first, second], chrome)
    }

    /// [`Self::render_snapshots_of_grids_with_syntax`] with each pane's
    /// selection/search overrides beside its own grid — the quad's spelling.
    pub fn render_snapshots_of_grids_with_overlays(
        &mut self,
        draws: &[emuterra_termgpu::pipeline::GridDraw<'_>],
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Result<(), crate::UiError> {
        if let Some(Backing::Cpu(_)) = self.backing() {
            return self.render_cpu_grids(draws, chrome);
        }
        let clip = self.frame_clip.clone();
        let d = self.d_mut();
        let frame = match d.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated => {
                d.reconfigure();
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                d.recreate_surface();
                return Ok(());
            }
            _ => return Ok(()),
        };
        let view = d.begin_front(&frame, clip);
        d.renderer
            .render_chrome_grids_with_overlays(&view, draws, chrome);
        d.end_front(frame);
        Ok(())
    }

    /// Draw `grid` on the real swapchain and prove it changed pixels.
    ///
    /// The proof is a **difference**, not a brightness threshold: the surface is
    /// read back twice — once with an empty grid and once with this one — and the
    /// pixels that differ are counted. A threshold against the background colour
    /// was tried first and is wrong: the swapchain is sRGB-encoded while the
    /// renderer's colours are linear, so the cleared background reads back as
    /// roughly 95/255 and a naive "brighter than the background" test counts
    /// **every** pixel. Comparing two renderings of the same surface is immune to
    /// the colour space, the format and the theme.
    pub fn prove_drawn(&mut self, grid: &emuterra_termcore::Grid) -> Option<FrameProof> {
        let with_text = emuterra_termcore::Snapshot::of(grid);
        // Same shape in cells, no content: the reference rendering.
        let blank = emuterra_termcore::Snapshot::of(&emuterra_termcore::Grid::new(
            grid.cols(),
            grid.rows(),
        ));
        let empty = self.read_surface(&blank)?;
        let full = self.read_surface(&with_text)?;
        // 4 bytes per RGBA pixel, compared pixel-wise.
        let mut differing = 0u64;
        let empty_rows = empty.as_chunks::<4>().0;
        let full_rows = full.as_chunks::<4>().0;
        for (a, b) in empty_rows.iter().zip(full_rows.iter()) {
            if a != b {
                differing += 1;
            }
        }
        Some(FrameProof {
            frames: 1,
            non_background_pixels: differing,
            total_pixels: (full.len() / 4) as u64,
        })
    }

    /// Renders `grid` under `chrome` and reads the surface back.
    ///
    /// The **chrome** is a parameter and not taken from the window, because the question this
    /// exists for is "what does this chrome look like" — and a method that always used the
    /// window's own chrome could only answer it for the chrome that was already there.
    ///
    /// `None` when the surface cannot give a frame right now (occluded, lost, zero-sized), so
    /// that a caller can tell "drew nothing" from "could not be asked".
    pub fn read_chrome(
        &mut self,
        grid: &emuterra_termcore::Grid,
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Option<Vec<u8>> {
        self.render_and_read(&emuterra_termcore::Snapshot::of(grid), Some(chrome))
    }

    /// `(non-background pixels, total pixels)` for `grid` under `chrome`.
    ///
    /// The reference is the **same shape with no content**, so the count is "how much of this
    /// surface is ink".
    ///
    /// ## This is **information**, not a verdict, and it was a verdict
    ///
    /// It used to decide whether a zoom had re-rasterised its glyphs, on the argument that
    /// correct glyphs cover more of a bigger cell so the ink grows with the cell's area. That
    /// argument is false, and it was measured rather than argued: a **stale** bitmap stretched
    /// into the bigger cell covers *more* of it than one re-rasterised at the new size, so the
    /// defect scored `1.12x` and the correct build `1.07x` — the check passed the defect it
    /// existed to catch and failed a correct renderer, and no threshold separates them. The
    /// verdict is now [`Renderer::atlas_entries_for`], which asks the cache what it actually
    /// holds; the count is still printed, because "how much ink" is a useful number and the
    /// grid and chrome checks read the same readback.
    ///
    /// It is also not perfectly repeatable: the same grid under the same chrome measured
    /// `2340` and `2236` pixels on different runs, a 4.6 % spread. Another reason it cannot
    /// carry a verdict.
    pub fn count_ink(
        &mut self,
        snapshot: &emuterra_termcore::Snapshot,
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Option<(u64, u64)> {
        // The reference is the **same chrome** with a blank grid, not a plain chrome with the
        // real grid: the difference between the two renderings is then the grid's glyph ink
        // and nothing else, which is the thing a zoom has to scale. A plain chrome would put
        // the sidebar and the bands into the count, and those are not what a zoom changes.
        let blank = emuterra_termcore::Snapshot::of(&emuterra_termcore::Grid::new(
            snapshot.cols,
            snapshot.rows,
        ));
        let empty = self.read_snapshot(&blank, chrome)?;
        let full = self.read_snapshot(snapshot, chrome)?;
        let total = (full.len() / 4) as u64;
        let mut ink = 0u64;
        for (a, b) in empty
            .as_chunks::<4>()
            .0
            .iter()
            .zip(full.as_chunks::<4>().0.iter())
        {
            if a != b {
                ink += 1;
            }
        }
        Some((ink, total))
    }

    /// How many pixels differ between the same grid drawn under two chromes.
    ///
    /// ## Why this and not a screenshot
    ///
    /// Because a screenshot is a reading judgement: "is that a menu?" is a question about
    /// which shapes a person recognises, and a script that answers it automatically is a test
    /// whose result depends on what it was taught to look for. Two renderings of the **same**
    /// grid that differ in N pixels is arithmetic.
    ///
    /// It also catches the failure this exists for: a menu that opened, was in the state, was
    /// in the hit map — and drew **nothing**. `N == 0` is that bug, and no assertion about
    /// state would have seen it.
    ///
    /// Reading the swapchain from **inside** the process does not depend on a compositor at
    /// all.
    pub fn prove_chrome_delta(
        &mut self,
        snapshot: &emuterra_termcore::Snapshot,
        without: &emuterra_termgpu::pipeline::Chrome,
        with: &emuterra_termgpu::pipeline::Chrome,
    ) -> Option<(u64, u64)> {
        let a = self.read_snapshot(snapshot, without)?;
        let b = self.read_snapshot(snapshot, with)?;
        let total = (a.len() / 4) as u64;
        let mut differing = 0u64;
        for (x, y) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0.iter()) {
            if x != y {
                differing += 1;
            }
        }
        Some((differing, total))
    }

    /// How many pixels of **one band** differ between the same grid drawn under two chromes.
    ///
    /// `(differing, compared)`, or `None` when the surface cannot be read right now.
    ///
    /// ## Why a band and not the whole surface
    ///
    /// Because the whole surface **cannot** be the answer to "did the chrome move": the clock
    /// in the status bar is a different second by the time the second reading is taken, the
    /// grid's own ink is what the zoom was *for*, and a tab whose connection finished draws a
    /// different dot.
    ///
    /// ## The rectangle is in **window pixels**, clamped
    ///
    /// Clamped to the surface on every side rather than trusted: a band whose `y` is past the
    /// bottom would compare nothing and report `0 differing` — which is the answer to "the
    /// chrome did not move" for a band that was never read, and that is a passing lie. A
    /// layout that put the menu bar off-screen is a fault this should be able to see.
    pub fn prove_band_delta(
        &mut self,
        snapshot: &emuterra_termcore::Snapshot,
        before: &emuterra_termgpu::pipeline::Chrome,
        after: &emuterra_termgpu::pipeline::Chrome,
        rect: (u32, u32, u32, u32),
    ) -> Option<(u64, u64)> {
        let a = self.read_snapshot(snapshot, before)?;
        let b = self.read_snapshot(snapshot, after)?;
        self.compare_region(&a, &b, rect)
    }

    /// How many pixels of **one band** differ between **two different grids** drawn under the
    /// same chrome.
    ///
    /// `(differing, compared)`, or `None` when the surface cannot be read right now.
    ///
    /// ## Why this and not [`Window::prove_band_delta`]
    ///
    /// The scrollback anchor is a claim about one frame's text against the next frame's text,
    /// and the only honest way to compare them is two readbacks of the **same band**:
    /// everything outside the band — the clock, the `history −N` in the status strip, the tab
    /// strip — changes on its own clock and would make any whole-surface comparison a
    /// measurement of the status strip.
    pub fn prove_grid_delta(
        &mut self,
        before: &emuterra_termcore::Snapshot,
        after: &emuterra_termcore::Snapshot,
        chrome: &emuterra_termgpu::pipeline::Chrome,
        rect: (u32, u32, u32, u32),
    ) -> Option<(u64, u64)> {
        let a = self.read_snapshot(before, chrome)?;
        let b = self.read_snapshot(after, chrome)?;
        self.compare_region(&a, &b, rect)
    }

    /// How many pixels of `rect` a colour **covers**, with and without the
    /// overrides.
    ///
    /// `(covered, before, compared)`: the pixels whose bytes are the colour in
    /// the frame **with** the overrides drawn, the same count in the **same
    /// grid and chrome without them**, and how many pixels the rectangle holds.
    ///
    /// ## Why the colour and not only the difference
    ///
    /// The proof asks that the selection's **own colour** reached the
    /// surface, not merely that something changed: a stale frame, a caret or the
    /// shell's output would all make pixels differ. Counting the colour in the
    /// frame **without** the selection too (`before`) is what makes the number a
    /// claim: the selection's colour can be in the terminal's own text, and the
    /// difference of the two counts cannot.
    ///
    /// ## The byte order
    ///
    /// The surface's format is chosen by the adapter (`Rgba8UnormSrgb` or
    /// `Bgra8UnormSrgb`), and a proof that guessed one would count zero on the
    /// other. The comparison therefore accepts both orders of the three bytes;
    /// the two colours this is used with are not symmetric under a swap.
    ///
    /// `None` when the surface cannot be read right now, which is a different
    /// answer from "the colour covered nothing" and must not be reported as one.
    pub fn count_colour_in_band(
        &mut self,
        snapshot: &emuterra_termcore::Snapshot,
        chrome: &emuterra_termgpu::pipeline::Chrome,
        highlights: &[emuterra_termgpu::pipeline::CellHighlight],
        rgb: [u8; 3],
        rect: (u32, u32, u32, u32),
    ) -> Option<(u64, u64, u64)> {
        let without = self.read_snapshot(snapshot, chrome)?;
        let with = self.read_snapshot_with_highlights(snapshot, chrome, highlights)?;
        self.count_colour_region(&with, &without, rgb, rect)
    }

    /// The rectangle arithmetic of [`Window::count_colour_in_band`], and the one
    /// place the readback's padding rule is applied to a colour count.
    fn count_colour_region(
        &self,
        with: &[u8],
        without: &[u8],
        rgb: [u8; 3],
        rect: (u32, u32, u32, u32),
    ) -> Option<(u64, u64, u64)> {
        // The size comes from the **window**, not from the GPU's drawable: the
        // CPU path has a window and no device, and asking the device there
        // would panic — a panic in a proof is a proof that crashes the person
        // who asked for it.
        let (width, height) = self.inner_size()?;
        if width == 0 || height == 0 {
            return None;
        }
        let (x, y, w, h) = rect;
        let x0 = x.min(width);
        let y0 = y.min(height);
        let x1 = x.saturating_add(w).min(width);
        let y1 = y.saturating_add(h).min(height);
        let matches = |buf: &[u8], at: usize| -> bool {
            if at + 4 > buf.len() {
                return false;
            }
            let p = &buf[at..at + 3];
            (p[0] == rgb[0] && p[1] == rgb[1] && p[2] == rgb[2])
                || (p[0] == rgb[2] && p[1] == rgb[1] && p[2] == rgb[0])
        };
        let mut covered = 0u64;
        let mut before = 0u64;
        let mut compared = 0u64;
        for row in y0..y1 {
            for col in x0..x1 {
                let at = ((row as usize * width as usize) + col as usize) * 4;
                if at + 4 > with.len() || at + 4 > without.len() {
                    return None;
                }
                compared += 1;
                if matches(with, at) {
                    covered += 1;
                }
                if matches(without, at) {
                    before += 1;
                }
            }
        }
        Some((covered, before, compared))
    }

    /// Counts the pixels of `rect` where two readbacks differ.
    ///
    /// One implementation for both deltas above, because the rectangle arithmetic is the part
    /// that is easy to get subtly wrong (the 256-byte row padding, a band past the bottom) and
    /// two copies of it are two places for that to happen.
    fn compare_region(&self, a: &[u8], b: &[u8], rect: (u32, u32, u32, u32)) -> Option<(u64, u64)> {
        // The size comes from the **window**, not from the length of the buffer: the buffer
        // is the window's pixels, but deriving a width from `len / 4 / 4` and hoping the
        // result divides is arithmetic that fails quietly on an odd width.
        //
        // And it comes from the window and not from the GPU's drawable, because the CPU
        // path has a window and no device — and a panic in a proof is a proof that
        // crashes the person who asked for it.
        let (width, height) = self.inner_size()?;
        if width == 0 || height == 0 {
            return None;
        }
        let (x, y, w, h) = rect;
        let x0 = x.min(width);
        let y0 = y.min(height);
        let x1 = x.saturating_add(w).min(width);
        let y1 = y.saturating_add(h).min(height);
        let mut differing = 0u64;
        let mut compared = 0u64;
        for row in y0..y1 {
            for col in x0..x1 {
                let at = ((row as usize * width as usize) + col as usize) * 4;
                if at + 4 > a.len() {
                    // A readback shorter than the window says is not a comparison of zero
                    // pixels: it is a surface that was not fully rendered, and reporting it
                    // as "nothing moved" would be the passing lie this whole function is
                    // written against.
                    return None;
                }
                compared += 1;
                if a[at..at + 4] != b[at..at + 4] {
                    differing += 1;
                }
            }
        }
        Some((differing, compared))
    }

    /// [`Window::read_chrome`] for a snapshot the caller already has.
    ///
    /// [`emuterra_termcore::Grid`] is deliberately **not** `Clone` — it owns two `Vec<Line>` and
    /// a `VecDeque<Line>`, and cloning one to look at it is a copy nobody needs — so a caller
    /// that must hold the screen across a `&mut self` call holds a
    /// [`emuterra_termcore::Snapshot`] instead, which is what the renderer reads anyway.
    pub fn read_snapshot(
        &mut self,
        snapshot: &emuterra_termcore::Snapshot,
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Option<Vec<u8>> {
        self.render_and_read(snapshot, Some(chrome))
    }

    /// [`Window::read_snapshot`] with a list of **cell overrides** drawn over the
    /// grid — the selection's background, the way the live frame draws it.
    ///
    /// ## Why the proof needs this door
    ///
    /// The overrides are handed to the renderer **beside** the chrome, not through
    /// it (`render_chrome_with_overlays`), so a readback taken with
    /// [`Window::read_snapshot`] draws the same grid **without** the selection.
    /// A proof that counted the selection's colour from that frame would count
    /// nothing and call a working window broken.
    ///
    /// The **CPU path does not draw the overrides** (the software renderer has no
    /// overlay pass — the same limitation the live frame has), so a proof taken on
    /// it answers `0` and fails honestly rather than reporting a colour that was
    /// never painted.
    pub fn read_snapshot_with_highlights(
        &mut self,
        snapshot: &emuterra_termcore::Snapshot,
        chrome: &emuterra_termgpu::pipeline::Chrome,
        highlights: &[emuterra_termgpu::pipeline::CellHighlight],
    ) -> Option<Vec<u8>> {
        self.render_and_read_with(snapshot, Some(chrome), Some(highlights))
    }

    /// Render the frame the window is showing and read it back — the **gallery
    /// capture** path (`--shot`).
    ///
    /// ## Why it takes the same `GridDraw` list the live frame takes
    ///
    /// Because a picture of the tile view is a picture of **several** grids, each
    /// at its own origin, and the live frame draws them through
    /// [`Self::render_snapshots_of_grids_with_overlays`]. A capture that rendered
    /// one grid at the chrome's origin would be a picture of the ordinary window
    /// with the tiles' chrome around it — plausible enough to pass a look and
    /// wrong in the one thing the picture is for.
    ///
    /// The readback arithmetic is [`Self::render_and_read_with`]'s: the same
    /// 256-byte row padding rule, the same unpadding, the same deadline. A second
    /// copy of it would be a second place for a narrow surface's pixels to shift.
    pub fn read_draws(
        &mut self,
        draws: &[emuterra_termgpu::pipeline::GridDraw<'_>],
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Option<Vec<u8>> {
        if let Some(Backing::Cpu(_)) = self.backing() {
            // The CPU path has no overlay pass either; its frame is the same
            // software rendering the live frame uses.
            return self.render_cpu_grids_and_read(draws, chrome);
        }
        let frame = match self.d().surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => return None,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        self.d_mut()
            .renderer
            .render_chrome_grids_with_overlays(&view, draws, chrome);
        let out = self.read_frame_pixels(&frame.texture);
        self.d().queue.present(frame);
        out
    }

    /// Render `snapshot` into the surface and read the framebuffer back.
    ///
    /// `None` when the surface could not give a frame right now (occluded, lost
    /// or zero-sized) — a demonstration must not mistake those for "drew nothing".
    fn read_surface(&mut self, snapshot: &emuterra_termcore::Snapshot) -> Option<Vec<u8>> {
        self.render_and_read(snapshot, None)
    }

    /// Renders `snapshot`, optionally under a given chrome, and reads the surface back.
    ///
    /// One function and two callers, because the readback half is twenty lines of buffer
    /// arithmetic that must not exist twice: a second copy is a second place for the 256-byte
    /// row padding to be wrong, and the padding is exactly what makes a narrow surface's
    /// pixels look shifted.
    fn render_and_read(
        &mut self,
        snapshot: &emuterra_termcore::Snapshot,
        chrome: Option<&emuterra_termgpu::pipeline::Chrome>,
    ) -> Option<Vec<u8>> {
        self.render_and_read_with(snapshot, chrome, None)
    }

    /// [`Window::render_and_read`] with **cell overrides** beside the chrome.
    ///
    /// One body and two doors, for the reason [`Window::render_and_read`] gives
    /// about the padding: a second copy of the readback arithmetic is a second
    /// place for the 256-byte row padding to be wrong.
    fn render_and_read_with(
        &mut self,
        snapshot: &emuterra_termcore::Snapshot,
        chrome: Option<&emuterra_termgpu::pipeline::Chrome>,
        highlights: Option<&[emuterra_termgpu::pipeline::CellHighlight]>,
    ) -> Option<Vec<u8>> {
        if let Some(Backing::Cpu(_)) = self.backing() {
            return self.render_and_read_cpu(snapshot, chrome);
        }
        // A render-only swapchain (the OpenGL backend's) cannot be read back.
        if !self
            .d()
            .config
            .usage
            .contains(wgpu::TextureUsages::COPY_SRC)
        {
            return None;
        }
        let frame = match self.d().surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            _ => return None,
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        match (chrome, highlights) {
            (Some(c), Some(h)) => {
                self.d_mut()
                    .renderer
                    .render_chrome_with_overlays(&view, snapshot, c, &[], h);
            }
            (Some(c), None) => {
                self.d_mut().renderer.render_chrome(&view, snapshot, c);
            }
            (None, Some(h)) => {
                self.d_mut()
                    .renderer
                    .render_with_overlays(&view, snapshot, &[], h);
            }
            (None, None) => {
                self.d_mut().renderer.render(&view, snapshot);
            }
        }

        let out = self.read_frame_pixels(&frame.texture);
        self.d().queue.present(frame);
        out
    }

    /// Copies the surface texture back as RGBA, row-major and unpadded.
    ///
    /// **One** implementation of the 256-byte row padding rule **and of the
    /// channel order**, used by the single-grid readback and by the gallery
    /// capture's multi-grid one. A second copy of this arithmetic is a second
    /// place for a narrow surface's pixels to look shifted, and a copy that
    /// forgot the channel order is a picture whose red and blue are swapped.
    fn read_frame_pixels(&self, texture: &wgpu::Texture) -> Option<Vec<u8>> {
        read_texture_rgba(&self.d().device, &self.d().queue, texture).ok()
    }

    /// The **CPU path's** readback: the framebuffer the software renderer
    /// drew, as bytes.
    ///
    /// The **same bytes** the GPU path's readback returns — RGBA, row-major,
    /// no padding, in **sRGB** — so every proof that compares two renderings
    /// works on both paths and does not have to know which one it is on.
    ///
    /// ## Why the bytes are **encoded**
    ///
    /// The GPU path reads its swapchain, and the swapchain is an **sRGB** one:
    /// the bytes it hands back are sRGB. The framebuffer is linear, so the
    /// CPU path's bytes are encoded on the way out — otherwise the two paths'
    /// readbacks would differ by the transfer function and a proof that
    /// compares them would be comparing two colour spaces.
    ///
    /// ## It does not **present**
    ///
    /// The GPU path's readback renders into the swapchain and presents it,
    /// because that is the only way to read a swapchain back. The CPU path
    /// has the framebuffer in its hand, so it reads **that** and leaves the
    /// screen alone: a proof is a comparison of two renderings, and it is not
    /// a frame the person is looking at.
    fn render_and_read_cpu(
        &mut self,
        snapshot: &emuterra_termcore::Snapshot,
        chrome: Option<&emuterra_termgpu::pipeline::Chrome>,
    ) -> Option<Vec<u8>> {
        let Some(Backing::Cpu(c)) = self.backing_mut() else {
            return None;
        };
        let m = c.renderer.metrics();
        let size = c.window.inner_size();
        let (w, h) = (size.width.max(1), size.height.max(1));
        let chrome = match chrome {
            Some(c) => c.clone(),
            None => emuterra_termgpu::pipeline::Chrome::plain(
                m.background,
                m.cell_width,
                m.cell_height,
                snapshot.cols,
                snapshot.rows,
            ),
        };
        let frame = emuterra_termgpu::SoftwareFrame {
            size: (w, h),
            origin: chrome.origin,
            background: chrome.background,
            cursor_rects: &c.cursor_rects,
        };
        Some(
            c.renderer
                .render_window(snapshot, &frame, &chrome)
                .encoded(),
        )
    }

    /// Re-create the swapchain at the window's **current** size.
    ///
    /// The size is read from the live window rather than from the stored
    /// configuration, because the stored copy is what a resize must update —
    /// reading it back from itself is the bug where a window never resizes.
    ///
    /// The `max(1)` guards the minimised case, where the window reports 0×0 and
    /// a zero-sized surface is a validation error.
    pub fn reconfigure(&mut self) {
        match self.backing_mut() {
            Some(Backing::Gpu(d)) => d.reconfigure(),
            // The CPU path's surface is resized with the **window**, and the
            // frame's own `render_cpu_frame` resizes it before every frame —
            // so this is the answer for a resize that arrives without a frame.
            Some(Backing::Cpu(c)) => {
                let size = c.window.inner_size();
                if let Err(e) = c.surface.resize(size.width, size.height) {
                    tracing::warn!("the software surface could not be resized: {e}");
                }
            }
            None => {}
        }
        self.force_full_damage = true;
    }

    /// Close the window, dropping the surface before the device.
    pub fn close(self) {}

    /// Ask for the next frame.
    ///
    /// winit is event-driven and sends `RedrawRequested` only on demand, so a
    /// continuously-animating application has to ask again each time — a
    /// terminal blinks its cursor and never stops.
    pub fn request_redraw(&self) {
        self.window().request_redraw();
    }

    /// The cheap device maintenance poll, **when the cadence says so**.
    ///
    /// The tick calls this every wake-up, which is why the answer can be "not
    /// now": a window that drew nothing since the last poll has nothing for the
    /// device to release, and a window in the middle of a burst is polled once a
    /// second and not sixty. `quiet` is the tick's own "no further frame is
    /// asked for" — the end of a burst, the second of the frames that would
    /// otherwise wait for the interval.
    ///
    /// The **CPU path has no device**, so this is `false` there and not a panic:
    /// [`Self::d`] is for the doors that need a device to answer at all, and a
    /// poll the other path can simply skip is not one of them.
    pub fn poll_device(&mut self, quiet: bool) -> bool {
        let Some(Backing::Gpu(d)) = self.backing_mut() else {
            return false;
        };
        let now = std::time::Instant::now();
        if !d.device_poll.due(now, quiet) {
            return false;
        }
        emuterra_termgpu::device::poll_maintenance(&d.device);
        d.device_poll.mark_polled(now);
        true
    }

    /// How many times this window's device has been polled — a **test
    /// instrument**, the same kind as [`Self::icon_clears`].
    ///
    /// The claim it exists to hold is about **rarity**: the idle row's fix is a
    /// poll once a second, and a poll every frame measured 7.3 % of a core. A
    /// caller that counts drawn frames and this one says which of the two the
    /// window is doing. `None` on the CPU path, which has no device to poll.
    pub fn device_polls(&self) -> Option<u64> {
        match self.backing() {
            Some(Backing::Gpu(d)) => Some(d.device_poll.polls()),
            Some(Backing::Cpu(_)) | None => None,
        }
    }

    /// The platform window, shared: a dialog window keeps its owner's window
    /// to disable it while the dialog is open and to place itself.
    pub(crate) fn window_arc(&self) -> Option<std::sync::Arc<winit::window::Window>> {
        match self.backing() {
            Some(Backing::Gpu(d)) => Some(d.window.clone()),
            Some(Backing::Cpu(c)) => Some(c.window.clone()),
            None => None,
        }
    }

    /// The platform window, for callers that need its size or scale factor.
    pub fn window(&self) -> &winit::window::Window {
        match self.backing() {
            Some(Backing::Gpu(d)) => &d.window,
            Some(Backing::Cpu(c)) => &c.window,
            None => panic!("the window has no backing after run() has taken it"),
        }
    }

    /// The window's own size, place and maximised state **now**.
    ///
    /// The **size is always known** (the platform draws the window); the
    /// **position is optional**, because `outer_position` is a `Result` and a
    /// compositor that cannot say where a window is (Wayland does not let a
    /// client ask) is a real answer and not a fault. The caller still writes the
    /// size in that case — the place is left to the OS.
    ///
    /// `None` only when there is no window left to ask (after [`Window::run`]
    /// has taken the backing).
    ///
    /// The size is the **inner** size, which is what the stored geometry's
    /// `width`/`height` are: a window's client area is the part its terminal
    /// draws in, and the frame belongs to the platform.
    pub fn geometry(&self) -> Option<geometry::WindowGeometry> {
        let window = match self.backing() {
            Some(Backing::Gpu(d)) => &d.window,
            Some(Backing::Cpu(c)) => &c.window,
            None => return None,
        };
        Some(geometry_from_parts(
            window.inner_size(),
            window.outer_position().ok(),
            window.is_maximized(),
        ))
    }

    /// Writes the window's geometry to **its own file**.
    ///
    /// The path was **handed once**, when the window was created, by the
    /// caller that composes the paths — `main.rs` through the application's
    /// `with_geometry_path`. That is the one answer to where the geometry
    /// lives; the window keeps it and every saving door writes to it. A
    /// platform that cannot say where the window is still contributes the size
    /// (see [`Window::geometry`]), so this is never "nothing to save" on a
    /// platform whose position is unknown.
    ///
    /// A failed write is the caller's to log — the window still closes.
    pub fn save_geometry(&self) -> Result<(), geometry::GeometryError> {
        let Some(geometry) = self.geometry() else {
            return Ok(());
        };
        geometry::write(&self.geometry_path, &geometry)
    }

    /// Show or hide the window.
    ///
    /// ## Why the window needs this at all
    ///
    /// Because the **accessibility adapter** has to be made while the window is
    /// still invisible: the adapter panics if the window is already visible. The
    /// window is created hidden, the adapter is made, and this is the call that
    /// shows it.
    ///
    /// **Wayland ignores it** — winit's Wayland backend has no visibility — and
    /// the window is shown from the moment its surface is committed. That is the
    /// platform's own answer and not a defect of this program.
    pub fn set_visible(&self, visible: bool) {
        self.window().set_visible(visible);
    }

    /// Draws one frame on the **CPU** path.
    ///
    /// The framebuffer is built by the software renderer — the grid and the
    /// **chrome**, from the same description the GPU path is handed — and
    /// presented through the software surface.
    fn render_cpu_frame(
        &mut self,
        snapshot: &emuterra_termcore::Snapshot,
        chrome: &emuterra_termgpu::pipeline::Chrome,
        syntax: Option<&[Vec<emuterra_termcore::syntax::Span>]>,
    ) -> Result<(), crate::UiError> {
        let force_full_damage = self.force_full_damage;
        let requested_damage = self.damage_region;
        let clip = if force_full_damage {
            None
        } else {
            self.frame_clip.clone().or_else(|| {
                Self::clip_for_damage(
                    requested_damage,
                    usize::from(snapshot.rows),
                    self.metrics(),
                    chrome,
                )
            })
        };
        // The clip is read **before** the backing is borrowed: it belongs to
        // the window and the backing is borrowed mutably below.
        let pixels: &[emuterra_termgpu::pipeline::ClipRect] =
            clip.as_ref().map(|c| c.pixels.as_slice()).unwrap_or(&[]);
        let Some(Backing::Cpu(c)) = self.backing_mut() else {
            return Ok(());
        };
        let size = c.window.inner_size();
        let (w, h) = (size.width.max(1), size.height.max(1));
        c.surface
            .resize(w, h)
            .map_err(|e| crate::UiError::EventLoop(e.to_string()))?;
        let frame = emuterra_termgpu::SoftwareFrame {
            size: (w, h),
            origin: chrome.origin,
            background: chrome.background,
            cursor_rects: &c.cursor_rects,
        };
        if pixels.is_empty() {
            // An **ordinary** frame: the whole surface is drawn.
            //
            // The framebuffer is **kept** and cleared, and not built again: a
            // framebuffer of eight megabytes is eight megabytes of **fresh
            // pages** every frame, because the allocator cannot hand back a
            // block that is still alive — and the frame pays for them twice,
            // once when they are faulted in and once when they are thrown out.
            //
            // The bytes a cleared framebuffer holds are the ones a new one
            // holds, so the picture is the same picture.
            if c.frame
                .as_ref()
                .is_some_and(|f| f.width == w && f.height == h)
            {
                let fb = c.frame.as_mut().expect("the frame is in");
                fb.clear(chrome.background);
                match syntax {
                    Some(spans) => {
                        c.renderer
                            .draw_window_with_syntax(fb, snapshot, &frame, chrome, spans, &[])
                    }
                    None => c.renderer.draw_window(fb, snapshot, &frame, chrome, &[]),
                }
            } else {
                let fb = match syntax {
                    Some(spans) => c
                        .renderer
                        .render_window_with_syntax(snapshot, &frame, chrome, spans),
                    None => c.renderer.render_window(snapshot, &frame, chrome),
                };
                c.frame = Some(fb);
            }
            c.surface
                .present(c.frame.as_ref().expect("the frame is in"))
                .map_err(|e| crate::UiError::EventLoop(e.to_string()))?;
            self.force_full_damage = false;
            Ok(())
        } else {
            // A **partial** frame: it draws into the last frame's pixels.
            //
            // A **resize** throws them away: they are of a surface that is
            // not there any more, and a frame drawn into them would be
            // stretched.
            if c.frame
                .as_ref()
                .is_some_and(|f| f.width != w || f.height != h)
            {
                c.frame = None;
            }
            let drew_into_previous = c.frame.is_some();
            if let Some(fb) = c.frame.as_mut() {
                // The **partial** frame: it draws into the last frame's pixels,
                // and the clip keeps the writes inside the region that changed.
                match syntax {
                    Some(spans) => c
                        .renderer
                        .draw_window_with_syntax(fb, snapshot, &frame, chrome, spans, pixels),
                    None => c.renderer.draw_window(fb, snapshot, &frame, chrome, pixels),
                }
            } else {
                // There is nothing to draw into, so the frame is whole.
                let fb = match syntax {
                    Some(spans) => c
                        .renderer
                        .render_window_with_syntax(snapshot, &frame, chrome, spans),
                    None => c.renderer.render_window(snapshot, &frame, chrome),
                };
                c.frame = Some(fb);
            }
            // Only a frame that really drew **into** the previous pixels may
            // present just its clip; one built whole (nothing to draw into)
            // presents whole.
            let narrow: &[emuterra_termgpu::pipeline::ClipRect] =
                if drew_into_previous { pixels } else { &[] };
            c.surface
                .present_clipped(c.frame.as_ref().expect("the frame is in"), narrow)
                .map_err(|e| crate::UiError::EventLoop(e.to_string()))?;
            self.force_full_damage = false;
            Ok(())
        }
    }

    /// Draws one frame with **two** grids on the CPU path — a split.
    fn render_cpu_split(
        &mut self,
        first: &emuterra_termcore::Snapshot,
        first_at: (f32, f32),
        second: &emuterra_termcore::Snapshot,
        second_at: (f32, f32),
        chrome: &emuterra_termgpu::pipeline::Chrome,
        syntax: Option<&[Vec<emuterra_termcore::syntax::Span>]>,
    ) -> Result<(), crate::UiError> {
        // The **syntax spans** of a split are the first grid's on the CPU
        // path: the two grids' spans travel beside their own snapshots on the
        // GPU path, and one list is what the CPU path carries.
        let first_draw = match syntax {
            Some(spans) => GridDraw::highlighted(first, first_at, spans),
            None => GridDraw::plain(first, first_at),
        };
        let second_draw = GridDraw::plain(second, second_at);
        self.render_cpu_grids(&[first_draw, second_draw], chrome)
    }

    /// Draws **any number of grids** on the CPU path — a quad and every later
    /// split shape.
    ///
    /// One list and one loop: the software renderer's
    /// [`render_window_grids`](emuterra_termgpu::software::SoftwareRenderer::render_window_grids)
    /// draws every pane's cells in the same order the GPU path does. The CPU
    /// path has never drawn the selection's overrides (there is no overlay pass
    /// in the software renderer), and this door does not pretend otherwise.
    fn render_cpu_grids(
        &mut self,
        draws: &[GridDraw<'_>],
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Result<(), crate::UiError> {
        let Some(Backing::Cpu(c)) = self.backing_mut() else {
            return Ok(());
        };
        let size = c.window.inner_size();
        let (w, h) = (size.width.max(1), size.height.max(1));
        c.surface
            .resize(w, h)
            .map_err(|e| crate::UiError::EventLoop(e.to_string()))?;
        let frame = emuterra_termgpu::SoftwareFrame {
            size: (w, h),
            origin: chrome.origin,
            background: chrome.background,
            cursor_rects: &c.cursor_rects,
        };
        let fb = c.renderer.render_window_grids(draws, &frame, chrome);
        c.surface
            .present(&fb)
            .map_err(|e| crate::UiError::EventLoop(e.to_string()))
    }

    /// The **CPU path's** gallery readback: the same grids the live frame draws,
    /// rendered into a framebuffer and returned, without presenting.
    ///
    /// The bytes are **encoded**, because the framebuffer is linear and the
    /// picture is a picture of the screen: a picture of the linear bytes would
    /// be darker than the theme says, and a gallery that shows a darker product
    /// than the product is a gallery that lies.
    fn render_cpu_grids_and_read(
        &mut self,
        draws: &[GridDraw<'_>],
        chrome: &emuterra_termgpu::pipeline::Chrome,
    ) -> Option<Vec<u8>> {
        let Some(Backing::Cpu(c)) = self.backing_mut() else {
            return None;
        };
        let size = c.window.inner_size();
        let (w, h) = (size.width.max(1), size.height.max(1));
        let frame = emuterra_termgpu::SoftwareFrame {
            size: (w, h),
            origin: chrome.origin,
            background: chrome.background,
            cursor_rects: &c.cursor_rects,
        };
        Some(
            c.renderer
                .render_window_grids(draws, &frame, chrome)
                .encoded(),
        )
    }
    /// Run the application until the window closes, drawing `grid`.
    ///
    /// This is winit 0.30's `ApplicationHandler` shape, which is what
    /// `EventLoop::run_app` expects and what replaces the deprecated
    /// `EventLoop::run` closure. It is not stylistic: the handler is where a
    /// window is *supposed* to be created (in `resumed`), because on some
    /// platforms the platform window cannot be created before the loop runs.
    pub fn run(
        metrics: RenderMetrics,
        title: &str,
        faces: Faces,
        grid: emuterra_termcore::Grid,
    ) -> Result<(), crate::UiError> {
        Self::run_with(DisplayBackend::Auto, metrics, title, faces, grid, 60, None).map(|_| ())
    }

    /// Run with an explicit frame cap and an optional proof readback.
    ///
    /// `verify` makes the app read its own swapchain back after a frame and
    /// report how many pixels differ from the background. That is the difference
    /// between "the window opened and nothing crashed" and "something is
    /// actually on the screen", which is the only claim a screenshot-free
    /// environment can honestly make.
    pub fn run_with(
        backend: DisplayBackend,
        metrics: RenderMetrics,
        title: &str,
        faces: Faces,
        grid: emuterra_termcore::Grid,
        max_fps: u16,
        verify: Option<u32>,
    ) -> Result<Option<FrameProof>, crate::UiError> {
        let event_loop =
            build_event_loop_with(backend).map_err(|e| crate::UiError::EventLoop(e.to_string()))?;
        let mut app = App {
            metrics,
            title: title.to_string(),
            faces,
            grid,
            window: None,
            max_fps,
            verify: verify.map(|warmup| VerifyState {
                warmup,
                frames: 0,
                proof: None,
            }),
        };
        event_loop
            .run_app(&mut app)
            .map_err(|e| crate::UiError::EventLoop(e.to_string()))?;
        Ok(app.verify.and_then(|v| v.proof))
    }
}

/// What the app can say about what it put on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameProof {
    /// How many frames were drawn before the readback.
    pub frames: u32,
    /// Pixels that differ from the theme background.
    pub non_background_pixels: u64,
    /// Pixels in total, for the ratio a reader needs to judge it.
    pub total_pixels: u64,
}

/// What the app is waiting for, and what it found.
#[derive(Clone, Copy, Debug)]
struct VerifyState {
    /// Frames to draw before the readback is attempted.
    warmup: u32,
    /// Frames drawn so far.
    frames: u32,
    /// The proof, once the readback succeeded.
    proof: Option<FrameProof>,
}

/// The application state behind `ApplicationHandler`.
///
/// It owns the window (and therefore the surface) rather than the other way
/// round, because the window can only be created once the loop is running.
struct App {
    metrics: RenderMetrics,
    title: String,
    faces: Faces,
    grid: emuterra_termcore::Grid,
    window: Option<Window>,
    /// The frame cap, from `terminal.max_fps`.
    max_fps: u16,
    /// Non-background pixels found in the last frame, if readback is on.
    verify: Option<VerifyState>,
}

impl winit::application::ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_none() {
            match Window::new(event_loop, &self.title, self.metrics, self.faces.clone()) {
                Ok(w) => self.window = Some(w),
                Err(_) => event_loop.exit(),
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        _id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let Some(window) = self.window.as_mut() else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => {
                // Take the window: dropping it here (not after the loop) is
                // what releases the swapchain while the surface's device is
                // still alive — the drop order the module comment is about.
                self.window = None;
                event_loop.exit();
            }
            WindowEvent::Resized(_) => window.reconfigure(),
            WindowEvent::RedrawRequested => {
                let chrome = window.plain_chrome(self.grid.cols(), self.grid.rows());
                let _ = window.render_one_frame_of(&self.grid, &chrome);
                // When asked to prove the frame, count what is actually on the
                // surface and then close: a demonstration ends by itself, and
                // this is the only claim an environment without a screenshot
                // tool can make honestly.
                if let Some(v) = self.verify.as_mut() {
                    v.frames += 1;
                    if v.frames >= v.warmup {
                        if let Some(mut proof) = window.prove_drawn(&self.grid) {
                            proof.frames = v.frames;
                            v.proof = Some(proof);
                            self.window = None;
                            event_loop.exit();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        // Keep drawing while the window is open: winit only sends a redraw
        // request on demand, and a terminal is never "on demand".
        //
        // **Paced, not spun.** `ControlFlow::WaitUntil` is the frame cap: the loop
        // sleeps until the next frame is due.
        let fps = self.max_fps.clamp(1, 240);
        let period = std::time::Duration::from_secs_f64(1.0 / f64::from(fps));
        event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
            std::time::Instant::now() + period,
        ));
        if let Some(w) = self.window.as_mut() {
            let chrome = w.plain_chrome(self.grid.cols(), self.grid.rows());
            let _ = w.render_one_frame_of(&self.grid, &chrome);
            w.request_redraw();
        }
    }
}

/// Open and close `times` windows inside one running event loop.
///
/// `resumed` opens a window, `CloseRequested` drops it and opens the next, and
/// the loop exits after the last. Because each window is dropped while its
/// surface's device is still alive — the drop order this module is about — the
/// count of surviving descriptors is the claim the test checks.
pub fn run_cycling(
    times: usize,
    title: &str,
    faces: Faces,
    grid: emuterra_termcore::Grid,
    after_each_window: impl Fn(usize) + 'static,
) -> Result<(), crate::UiError> {
    let event_loop = build_event_loop().map_err(|e| crate::UiError::EventLoop(e.to_string()))?;
    let mut app = CyclingApp {
        metrics: RenderMetrics::for_test(),
        title: title.to_string(),
        faces,
        grid,
        window: None,
        remaining: times,
        after_each_window: Box::new(after_each_window),
        closed: 0,
        last_error: None,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| crate::UiError::EventLoop(e.to_string()))?;
    if let Some(e) = app.last_error {
        return Err(crate::UiError::EventLoop(e));
    }
    Ok(())
}

/// An application that opens and closes `remaining` windows.
struct CyclingApp {
    metrics: RenderMetrics,
    title: String,
    faces: Faces,
    grid: emuterra_termcore::Grid,
    window: Option<Window>,
    remaining: usize,
    /// Called after each window has been dropped, with the number closed so far.
    after_each_window: Box<dyn Fn(usize)>,
    closed: usize,
    /// Why a window could not be opened, if that happened.
    last_error: Option<String>,
}

impl CyclingApp {
    /// Drop the current window (surface before device) and open the next.
    fn retire(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        self.window = None;
        self.closed += 1;
        (self.after_each_window)(self.closed);
        if self.remaining == 0 {
            event_loop.exit();
            return;
        }
        // The next window is opened here rather than in `resumed`: `resumed` is
        // sent once per resume, not once per window, so waiting for it would
        // open exactly one window and then idle forever.
        self.open_next(event_loop);
    }

    /// Create the next window, counting it against the budget.
    fn open_next(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_some() || self.remaining == 0 {
            return;
        }
        self.remaining -= 1;
        match Window::new(event_loop, &self.title, self.metrics, self.faces.clone()) {
            Ok(w) => self.window = Some(w),
            Err(e) => {
                // A silent `exit()` here is how a run ends early and looks like
                // a leak; the reason is kept so the caller can report it.
                self.last_error = Some(e.to_string());
                event_loop.exit();
            }
        }
    }
}

impl winit::application::ApplicationHandler for CyclingApp {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        self.open_next(event_loop);
    }

    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        _id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::Resized(_) => {
                if let Some(w) = self.window.as_mut() {
                    w.reconfigure();
                }
            }
            WindowEvent::CloseRequested => self.retire(event_loop),
            WindowEvent::RedrawRequested => {
                if let Some(w) = self.window.as_mut() {
                    let chrome = w.plain_chrome(self.grid.cols(), self.grid.rows());
                    let _ = w.render_one_frame_of(&self.grid, &chrome);
                    // One frame is enough; drop it and open the next. The drop
                    // is the thing under test and it happens here, while the
                    // loop is running.
                    self.retire(event_loop);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {
        // Deliberately empty. This app exists to cycle windows; a terminal's
        // continuous redraw is the other handler's job, and adding it here
        // would keep the loop spinning after the last window closed.
    }
}

/// How many frames [`run_for_frames`] draws before closing the window.
///
/// **One**, deliberately. The value is read from `EMUTERRA_MEASURE_FRAMES` so the
/// threshold this environment tolerates can be measured rather than guessed,
/// and what that measurement found is: on this WSLg VM the compositor
/// connection breaks at two windows and at four, eight, twenty-four and 120
/// frames ([winit#4306](https://github.com/rust-windowing/winit/issues/4306),
/// a WSL-only failure), while a single frame is reliable — verified by three
/// consecutive runs.
///
/// One frame is enough for what this helper is for: proving the window opens,
/// draws and closes with the surface dropped before its device. The claim that
/// a *sustained* frame loop does not leak is measured where it can be measured
/// deterministically and without a compositor — 200 offscreen frames in
/// `crates/emuterra-termgpu/tests/device_leak.rs`.
fn measure_frames() -> usize {
    std::env::var("EMUTERRA_MEASURE_FRAMES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1)
}

/// Keep one window open, drawing [`MEASURE_FRAMES`] frames, reporting each one.
///
/// The callback runs **after** the frame is presented and is given the frame
/// index, so a caller samples over time rather than guessing when a pool has
/// filled.
pub fn run_for_frames(
    metrics: RenderMetrics,
    title: &str,
    faces: Faces,
    grid: emuterra_termcore::Grid,
    on_frame: &mut dyn FnMut(usize, usize),
) -> Result<(), crate::UiError> {
    let event_loop = build_event_loop().map_err(|e| crate::UiError::EventLoop(e.to_string()))?;
    let mut app = MeasureApp {
        metrics,
        title: title.to_string(),
        faces,
        grid,
        window: None,
        frames: 0,
        on_frame,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| crate::UiError::EventLoop(e.to_string()))?;
    Ok(())
}

/// A one-window, `MEASURE_FRAMES`-frame application.
struct MeasureApp<'a> {
    metrics: RenderMetrics,
    title: String,
    faces: Faces,
    grid: emuterra_termcore::Grid,
    window: Option<Window>,
    frames: usize,
    on_frame: &'a mut dyn FnMut(usize, usize),
}

impl winit::application::ApplicationHandler for MeasureApp<'_> {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        if self.window.is_none() {
            self.window =
                Window::new(event_loop, &self.title, self.metrics, self.faces.clone()).ok();
            if self.window.is_none() {
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        _id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::Resized(_) => {
                if let Some(w) = self.window.as_mut() {
                    w.reconfigure();
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(w) = self.window.as_mut() {
                    let chrome = w.plain_chrome(self.grid.cols(), self.grid.rows());
                    let _ = w.render_one_frame_of(&self.grid, &chrome);
                    self.frames += 1;
                    let n = self.frames;
                    let count = measure_fds();
                    (self.on_frame)(n, count);
                    if n >= measure_frames() {
                        // Close after the last frame; dropping the window here
                        // releases the surface before its device.
                        self.window = None;
                        event_loop.exit();
                    } else {
                        // Pace the redraws instead of spinning. A tight
                        // `request_redraw` loop starves winit's own event
                        // dispatch, and on Wayland that starves the compositor:
                        // the socket is not serviced and the connection dies
                        // with `Io error: Broken pipe` (winit#4306). Yielding to
                        // the loop between frames is also what a real terminal
                        // must do — it has a frame cap, not a busy loop.
                        event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                            std::time::Instant::now() + std::time::Duration::from_millis(16),
                        ));
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::CloseRequested => {
                self.window = None;
                event_loop.exit();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &winit::event_loop::ActiveEventLoop) {
        // Empty: the frames are driven by `request_redraw` in `window_event`,
        // which keeps this app from spinning after it has finished.
    }
}

/// The process's open file-descriptor count, or 0 where there is no such
/// concept. It is a measurement aid, not a claim, so a platform without
/// `/proc/self/fd` reports 0 and the caller's assertion becomes trivial there.
fn measure_fds() -> usize {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_dir("/proc/self/fd")
            .map(|d| d.count())
            .unwrap_or(0)
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_terminal_frame_invalidates_terminal_row_damage() {
        let rows = emuterra_termcore::DamageRegion::Rows { from: 4, to: 5 };

        assert_eq!(damage_for_frame(rows, false, false), rows);
        assert_eq!(
            damage_for_frame(rows, true, false),
            emuterra_termcore::DamageRegion::Full
        );
    }

    #[test]
    fn damage_debug_counter_counts_partial_rows() {
        assert_eq!(
            debug_damage_rows(emuterra_termcore::DamageRegion::Rows { from: 3, to: 5 }, 24),
            2
        );
        assert_eq!(
            debug_damage_rows(emuterra_termcore::DamageRegion::Full, 24),
            24
        );
    }

    /// The display backend the person chose, through the schema's own key.
    ///
    /// `ui.display_backend` is a real choice only if the value reaches the
    /// event-loop builder; this pins the read. The schema refuses an unknown
    /// value and `Settings::load` keeps the default, so the last case is `auto`
    /// — a setting the program cannot use must not stop a window opening.
    #[test]
    fn the_display_backend_is_read_from_the_settings() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("settings.toml");
        let read = |text: &str| {
            std::fs::write(&path, text).expect("the settings file");
            emuterra_session::Settings::load(&path).expect("the settings load")
        };
        assert_eq!(
            DisplayBackend::from_settings(&read("ui.display_backend = \"x11\"\n")),
            DisplayBackend::X11
        );
        assert_eq!(
            DisplayBackend::from_settings(&read("ui.display_backend = \"wayland\"\n")),
            DisplayBackend::Wayland
        );
        assert_eq!(
            DisplayBackend::from_settings(&read("ui.display_backend = \"frog\"\n")),
            DisplayBackend::Auto,
            "an unknown value is the platform's choice, not a panic and not a guess"
        );

        let missing = dir.path().join("absent.toml");
        let settings = emuterra_session::Settings::load(&missing).expect("the first run");
        assert_eq!(
            DisplayBackend::from_settings(&settings),
            DisplayBackend::Auto,
            "a missing settings file is `auto`"
        );
    }

    /// A platform that cannot say where a window is still gives a **size**, and
    /// the write still happens.
    ///
    /// This is the seam the Wayland case uses: `outer_position()` is
    /// `NotSupported` there, so [`geometry_from_parts`] receives `None` — and
    /// the result is a geometry with the size and no position, which
    /// `save_geometry` writes like any other. Without this, Wayland lost the
    /// size too.
    #[test]
    fn a_window_that_cannot_say_where_it_is_still_saves_its_size() {
        let geometry = geometry_from_parts(winit::dpi::PhysicalSize::new(1024, 720), None, false);
        assert_eq!((geometry.width, geometry.height), (1024, 720));
        assert_eq!(geometry.position, None, "no position was reported");

        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("window.toml");
        geometry::write(&path, &geometry).expect("the geometry is written");
        assert_eq!(
            geometry::read(&path)
                .expect("the geometry is read")
                .expect("a file"),
            geometry,
            "a geometry without a position is written and read back whole"
        );
    }

    /// A surface with **no formats** is a surface that cannot present.
    ///
    /// wgpu answers an incompatible surface with an empty format list and never
    /// with an error, so this is the answer the window asks for **before** it
    /// configures anything. If the list were read as "no preference" instead of
    /// "no", `Surface::configure` would take the program down with *"Surface
    /// does not support the adapter's queue family"*.
    #[test]
    fn a_surface_with_no_formats_cannot_present() {
        assert!(
            !surface_can_present(&wgpu::SurfaceCapabilities::default()),
            "an incompatible surface is an empty format list, and that is the \
             fallback's answer"
        );
        let one = wgpu::SurfaceCapabilities {
            formats: vec![wgpu::TextureFormat::Bgra8UnormSrgb],
            ..wgpu::SurfaceCapabilities::default()
        };
        assert!(
            surface_can_present(&one),
            "a surface with a format is one the GPU path may configure"
        );
    }

    /// The theme's border, in the two orders the two formats store it.
    ///
    /// `#8a8a95` in `B8G8R8A8_SRGB` is stored blue first (`95 8a 8a`), and a
    /// readback that copies those bytes out as they are hands the gallery
    /// `#958a8a` — the committed Linux pictures' red and blue are swapped for
    /// exactly this reason.
    #[test]
    fn a_bgra_texel_is_read_back_as_rgba() {
        let stored = [0x95, 0x8a, 0x8a, 0xff];
        assert_eq!(
            texel_as_rgba(wgpu::TextureFormat::Bgra8UnormSrgb, stored),
            [0x8a, 0x8a, 0x95, 0xff],
            "the border the theme asks for is #8a8a95, and the blue-first byte \
             order must not become the picture's colour"
        );
        assert_eq!(
            texel_as_rgba(wgpu::TextureFormat::Rgba8UnormSrgb, stored),
            stored,
            "an RGBA surface's bytes are already in the order the callers compare"
        );
    }

    /// The **live** readback: a BGRA texture, copied back through the same
    /// function `read_frame_pixels` uses, comes out RGBA.
    ///
    /// This is the call site and not the helper: the bytes are `#8a8a95` as
    /// `B8G8R8A8_SRGB` stores them, and the assertion is that the readback
    /// answers the colour the theme asked for. Removing the conversion in
    /// `read_texture_rgba` (or `texel_as_rgba`'s swap) makes this red.
    #[test]
    fn a_readback_map_wait_times_out_without_its_callback() {
        use std::time::{Duration, Instant};

        let (_tx, rx) = std::sync::mpsc::channel();
        let started = Instant::now();
        let mut polls = 0;
        let result = wait_for_readback(
            &rx,
            || polls += 1,
            Duration::from_millis(80),
            Duration::from_millis(10),
        );

        assert!(matches!(result, Err(ReadbackError::MapTimedOut(_))));
        assert!(polls > 0, "the wait must poll while the map is pending");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "the missing map callback must not hold the test indefinitely"
        );
    }

    #[test]
    fn the_readback_of_a_bgra_texture_is_rgba() {
        let Ok((_instance, _adapter, device, queue)) =
            emuterra_termgpu::device::adapter_and_device(PowerPreference::HighPerformance)
        else {
            eprintln!("no adapter: the readback's channel order is proved on a machine with one");
            return;
        };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("bgra readback"),
            size: wgpu::Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8UnormSrgb,
            usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // The border `#8a8a95`, written as `B8G8R8A8_SRGB` stores it, and the
        // toolbar's `#1e1e1e` beside it.
        let stored = [0x95, 0x8a, 0x8a, 0xff, 0x1e, 0x1e, 0x1e, 0xff];
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &stored,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(8),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 2,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let out = read_texture_rgba(&device, &queue, &texture).expect("the readback lands");
        assert_eq!(
            out,
            vec![0x8a, 0x8a, 0x95, 0xff, 0x1e, 0x1e, 0x1e, 0xff],
            "the readback is RGBA: the theme's #8a8a95, and the toolbar's #1e1e1e"
        );
    }
}
