//! The **software window**: a `winit` window drawn by `softbuffer`.
//!
//! ## Why it exists
//!
//! `softbuffer` was declared as a dependency of `emuterra-termgpu` from the
//! start. A machine with no GPU adapter therefore had no window at all: the
//! surface could not be configured and there was nothing to present.
//!
//! This module is the **presentation** half of the fallback. The drawing half
//! is [`emuterra_termgpu::SoftwareRenderer`], which lives below the window and
//! turns a snapshot **and the chrome** into a framebuffer on the CPU.
//!
//!
//! ## The colour convention
//!
//! `softbuffer`'s buffer is `0x00RRGGBB` — eight bits per channel and no
//! alpha — and the display reads those bytes as **sRGB**. The framebuffer the
//! software renderer draws into is **linear**, because that is what a vertex
//! buffer holds and what the GPU path's shader writes; the GPU path's
//! **surface** is an sRGB one and encodes as it stores.
//!
//! So the CPU path encodes on the way out, exactly as the GPU's surface does:
//! a linear byte handed to an sRGB display is a colour the theme never chose.
//! The alpha byte is dropped because the format has no room for it; the window
//! is opaque anyway.
//!
//! ## The fallback, and the sentence it says
//!
//! [`renderer_plan`] is the **rule**: which renderer the window uses, and what
//! the status strip says about it. It is a **pure function** so the
//! no-adapter branch can be proved without a machine that has no adapter —
//! which is the whole difficulty with a fallback: the case it exists for is
//! the case nobody can reproduce on demand.
//!
//! [`decide_renderer`] is the **one decision** built on that rule: it reads
//! the setting, asks the machine, and is called by both the shipped binary
//! and the gallery's capture door, so the product and the picture cannot
//! answer "which renderer?" differently.

use std::sync::Arc;

use emuterra_session::tr;
use emuterra_termgpu::software::encode_word;
use emuterra_termgpu::{Framebuffer, SoftwareFrame, SoftwareRenderer};

/// Why the CPU path was used when the person **asked** for it — the detail the
/// status strip's sentence and the window's forced path both carry.
///
/// One spelling, in one place: the same words are said by [`renderer_plan`]
/// (inside the sentence) and by [`decide_renderer`] (as the forced path's
/// reason), and two spellings of one reason is two reasons the day one of them
/// is edited.
const CPU_SETTING_REASON: &str = "software.cpu-setting-reason";

/// The **proof harness's** own messages.
///
/// [`run_software_window`] is the **software renderer's proof**, and it is
/// used by the `software` example and by the capture harness — not by a
/// person looking at a window. Its words are read in a log and by the
/// harness's own script, and they are **the developer's**, so they are
/// **not** the catalogue's.
///
/// The names carry the marker `HARNESS_` on purpose: the gate that keeps a
/// sentence out of the source reads the **name** to know that the word
/// below it is a developer's message, so a sentence that is *not* one cannot
/// borrow the marker.
const HARNESS_EVENT_LOOP_NOT_BUILT: &str = "the event loop could not be built";
const HARNESS_EVENT_LOOP_FAILED: &str = "the event loop failed";
const HARNESS_WINDOW_NEVER_DRAWN: &str = "the window was never drawn";
const HARNESS_WINDOW_NOT_CREATED: &str = "the window could not be created";
const HARNESS_SURFACE_NOT_CREATED: &str = "the software surface could not be created";
const HARNESS_SURFACE_NOT_RESIZED: &str = "the software surface could not be resized";
const HARNESS_BUFFER_NOT_OPENED: &str = "the software buffer could not be opened";
const HARNESS_BUFFER_NOT_PRESENTED: &str = "the software buffer could not be presented";
const HARNESS_WINDOW_NOT_READ_BACK: &str = "the window could not be read back";

/// The harness's own sentence with the **reason** appended.
///
/// The harness's words are the developer's, so they are plain English and not
/// the catalogue's — but the **reason** still has to reach the line, so the
/// two are joined here and in one place only.
fn harness_reason(message: &str, why: &str) -> String {
    format!("{message}: {why}")
}

/// The sentence the CPU path says, and no other.
///
/// *"software rendering — no GPU adapter: {detail}"* — with the **detail**
/// saying which of the two reasons it is: the machine has no adapter, or the
/// person asked for the CPU path (`ui.renderer = cpu`).
///
/// ## Why the sentence is a **function**
///
/// It is said in two places — the forced path and the fallback path — and two
/// spellings of one sentence is two sentences the day one of them is edited.
pub fn software_renderer_sentence(detail: &str) -> String {
    tr!("software.renderer-sentence", "detail" => detail)
}

/// The sentence for a window drawn by the GPU. The adapter's model name is a
/// hardware identifier a person does not need on a page (and a committed
/// capture would carry it), so the sentence does not name it; the
/// adapter stays in the log line and the status strip.
pub fn gpu_adapter_sentence(_adapter: &str) -> String {
    tr!("software.gpu-drawn")
}

/// The Diagnostics page's renderer row: the CPU fallback's sentence when the
/// window took it, otherwise the GPU adapter that draws, otherwise none (a
/// window that has not opened its surface, as in a test).
pub fn renderer_row_sentence(fallback: Option<&str>, adapter: Option<&str>) -> Option<String> {
    fallback
        .map(str::to_string)
        .or_else(|| adapter.map(gpu_adapter_sentence))
}

/// The sentence the window carries when the GPU **surface** refused, as
/// opposed to the adapter being absent.
///
/// Two faults, two sentences: a machine with no adapter has no GPU at all,
/// and a machine whose surface cannot be configured has a GPU that cannot
/// present to this window.
///
/// The reason is **in** the sentence, in brackets after the full stop: the
/// strip has to say which layer refused, or a person cannot act on it. Its own
/// full stops are replaced, and its line breaks become spaces, because the
/// sentence is **one** sentence on **one** line: a driver's validation error
/// is several lines (`wgpu error: Validation Error / Caused by: …`), and a
/// reason with a full stop in it would read as a second clause
/// (`the_fallback_sentence_is_one_sentence` counts them).
pub fn surface_refused(detail: &str) -> String {
    let spaced = detail.split_whitespace().collect::<Vec<_>>().join(" ");
    let reason: String = spaced
        .chars()
        .map(|c| if c == '.' { ';' } else { c })
        .collect();
    tr!("software.surface-refused", "reason" => &reason)
}

/// The sentence a caller prints when the person asked for the GPU path and it
/// could not start.
///
/// `ui.renderer = "gpu"` is a **refusal**, and the shipped binary
/// (`src/main.rs`) and the capture door (`examples/shell.rs`) both print it and
/// exit: a picture silently drawn on the CPU while the settings asked for the
/// GPU is a picture of a different program. One spelling, so the product and
/// the picture cannot word the refusal differently.
pub fn gpu_refusal_sentence(reason: &str) -> String {
    tr!("software.gpu-refusal", "reason" => reason)
}

/// The reason this process's window fell back to the CPU because its **surface**
/// could not present, if it did.
///
/// Separate from [`forced_cpu_path`] because the two answer different
/// questions: the forced path says *the window is drawn by the CPU and why*,
/// and this says *the surface refused* — which is what the status strip's
/// sentence is about. The window records both when it takes the fallback, and
/// the application reads this one **after** it has created the window: the
/// opening note is composed in `main.rs`, long before the surface can refuse.
static SURFACE_REFUSAL: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Records that this process's surface refused to present, and why.
///
/// The **window** is the caller: the refusal is discovered when the window is
/// created. Write-once for the same reason [`force_cpu_path`] is: one surface,
/// one sentence, and the first reason is the one the person is told.
pub fn record_surface_refusal(detail: &str) {
    let _ = SURFACE_REFUSAL.set(detail.to_string());
}

static GPU_ADAPTER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Records the adapter the GPU window drew with, e.g. `SVGA3D (OpenGL)`.
pub fn record_gpu_adapter(label: &str) {
    let _ = GPU_ADAPTER.set(label.to_string());
}

/// The adapter the GPU window drew with, if the GPU path started.
pub fn gpu_adapter() -> Option<&'static str> {
    GPU_ADAPTER.get().map(String::as_str)
}

/// The surface refusal this process recorded, if it did.
pub fn surface_refusal() -> Option<&'static str> {
    SURFACE_REFUSAL.get().map(String::as_str)
}

/// Runs the GPU surface's configuration step, and catches the **panic** wgpu
/// answers a validation error with.
///
/// ## What this is, now that the common refusal is asked for first
///
/// The **common** refusal — a surface that cannot present — is answered
/// **before** the configuration is attempted: wgpu reports such a surface as
/// one with **no formats**, and the window takes the CPU path without
/// configuring anything (`crate::window`). So the common case has no panic,
/// no stack trace and no process-wide state.
///
/// This catch is the **net** for the failures nobody could predict, and it is
/// the fallback's mechanism for those: wgpu answers a validation error by
/// panicking, and the product's answer is a window drawn by the CPU rather
/// than a program that dies. The process's own panic hook is **not** touched:
/// a hook is the process's, and replacing it around one call is a race with
/// every other caller in the program.
///
/// ## Why this is a function and not a `catch_unwind` at the call site
///
/// The case it exists for cannot be produced on a machine whose GPU works.
/// Written at the call site it could only ever be exercised on a host whose
/// surface refuses (the very failure it fixes,
/// which gives no portable proof); written here it is testable
/// anywhere: a closure that panics **is** the fault, and the words it carries
/// are what the caller logs.
///
/// ## `AssertUnwindSafe`
///
/// A promise about the closure's captured state, and not a strategy change:
/// `panic = "unwind"` is deliberate (`Cargo.toml:150`). The only caller's
/// captures — a `&wgpu::Surface`, a `&Device` and a `&SurfaceConfiguration` —
/// are dropped by the fallback without being used again.
pub fn configure_catching_panics<F: FnOnce()>(configure: F) -> Result<(), SoftwareError> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(configure)) {
        Ok(()) => Ok(()),
        Err(payload) => Err(SoftwareError::Panicked {
            words: panic_words(payload),
        }),
    }
}

/// Why the software (CPU) path could not draw.
///
/// Each variant is **one** refusal of the path, and `Display` prints the
/// sentence the harness has always printed: the harness's own words and the
/// reason behind them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoftwareError {
    /// The event loop could not be built.
    EventLoopNotBuilt {
        /// The reason the platform gave.
        why: String,
    },
    /// The event loop failed.
    EventLoopFailed {
        /// The reason the platform gave.
        why: String,
    },
    /// The window could not be created.
    WindowNotCreated {
        /// The reason the platform gave.
        why: String,
    },
    /// The software surface could not be created.
    SurfaceNotCreated {
        /// The reason the platform gave.
        why: String,
    },
    /// The software surface could not be resized.
    SurfaceNotResized {
        /// The reason the platform gave.
        why: String,
    },
    /// The software buffer could not be opened.
    BufferNotOpened {
        /// The reason the platform gave.
        why: String,
    },
    /// The software buffer could not be presented.
    BufferNotPresented {
        /// The reason the platform gave.
        why: String,
    },
    /// The window could not be read back.
    WindowNotReadBack {
        /// The reason the platform gave.
        why: String,
    },
    /// The window was never drawn.
    WindowNeverDrawn,
    /// The driver panicked, and the panic was caught.
    Panicked {
        /// The driver's own words.
        words: String,
    },
}

impl std::fmt::Display for SoftwareError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EventLoopNotBuilt { why } => {
                f.write_str(&harness_reason(HARNESS_EVENT_LOOP_NOT_BUILT, why))
            }
            Self::EventLoopFailed { why } => {
                f.write_str(&harness_reason(HARNESS_EVENT_LOOP_FAILED, why))
            }
            Self::WindowNotCreated { why } => {
                f.write_str(&harness_reason(HARNESS_WINDOW_NOT_CREATED, why))
            }
            Self::SurfaceNotCreated { why } => {
                f.write_str(&harness_reason(HARNESS_SURFACE_NOT_CREATED, why))
            }
            Self::SurfaceNotResized { why } => {
                f.write_str(&harness_reason(HARNESS_SURFACE_NOT_RESIZED, why))
            }
            Self::BufferNotOpened { why } => {
                f.write_str(&harness_reason(HARNESS_BUFFER_NOT_OPENED, why))
            }
            Self::BufferNotPresented { why } => {
                f.write_str(&harness_reason(HARNESS_BUFFER_NOT_PRESENTED, why))
            }
            Self::WindowNotReadBack { why } => {
                f.write_str(&harness_reason(HARNESS_WINDOW_NOT_READ_BACK, why))
            }
            Self::WindowNeverDrawn => f.write_str(HARNESS_WINDOW_NEVER_DRAWN),
            Self::Panicked { words } => f.write_str(words),
        }
    }
}

impl std::error::Error for SoftwareError {}

impl From<SoftwareError> for String {
    fn from(error: SoftwareError) -> String {
        error.to_string()
    }
}

/// The driver's own words from a caught panic, or the fallback sentence when
/// the payload is not a string.
///
/// `panic!` with a literal leaves a `&'static str`, one with a formatted
/// message leaves a `String`, and `panic_any` leaves whatever type it was
/// given. The first two are the words the driver wrote; the third has none, so
/// the fallback sentence is what the log can honestly say.
fn panic_words(payload: Box<dyn std::any::Any + Send>) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| (*s).to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| tr!("software.surface-refused-bare"))
}

/// The proof the software path prints: how many pixels are not the background.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoftwareProof {
    pub non_background_pixels: usize,
    pub total_pixels: usize,
}

/// What the window should do, and what it should say about it.
///
/// The **decision** the fallback makes, in one value: the renderer to use, the
/// sentence for the status strip, and — when the GPU path was asked for and
/// could not start — the driver's own words about the refusal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RendererPlan {
    /// Whether the window is drawn by the CPU.
    pub cpu: bool,
    /// The sentence for the status strip, or `None` when there is nothing to
    /// say: the GPU path is in use, or the GPU path was **refused** — a refusal
    /// has no window, so there is no strip for a sentence and the reason goes
    /// in [`refusal`](Self::refusal) instead.
    pub sentence: Option<String>,
    /// Why the GPU path could not start, when the person asked for it
    /// (`ui.renderer = "gpu"`); `None` in every other case.
    ///
    /// ## Why the plan carries it
    ///
    /// `gpu` is a **refusal**, not a fallback, and a refusal has no window —
    /// so there is no status strip to put the reason on, and the program
    /// prints it and exits. Without this field the caller would have to probe
    /// the adapter a **second** time to word that message, and a second probe
    /// is a second decision: exactly the thing this type exists to prevent.
    pub refusal: Option<String>,
}

/// The renderer the window uses, decided from the **settings** and from what
/// the GPU path answered.
///
/// ## Why a function and not an `if` at the call site
///
/// The rule is one sentence and it is asked in two places — the forced path
/// (`ui.renderer = cpu`) and the fallback (`auto` on a machine with no
/// adapter) — and the two are the same rule: **the CPU path is used when the
/// person asked for it, or when the GPU path could not be started, and not
/// otherwise**. A caller that decided for itself could answer "GPU" on a
/// machine with no adapter, and the window would be a window that does not
/// open.
///
/// ## `gpu` is a `Result`, and the error is the **whole** input
///
/// `Err` means "the GPU path could not start", and the message is the
/// driver's own — the sentence on the status strip has to say **which** layer
/// refused, or a person cannot act on it.
pub fn renderer_plan(
    choice: emuterra_termgpu::RendererChoice,
    gpu: Result<(), String>,
) -> RendererPlan {
    match choice {
        // The person asked for the CPU path: it is used whatever the machine
        // has, and the sentence says so.
        emuterra_termgpu::RendererChoice::Cpu => RendererPlan {
            cpu: true,
            sentence: Some(software_renderer_sentence(&tr!(CPU_SETTING_REASON))),
            refusal: None,
        },
        // The person asked for the GPU path: no fallback, and the reason the
        // GPU path gave is the refusal — the caller prints it, because a
        // refusal has no window to carry a sentence.
        emuterra_termgpu::RendererChoice::Gpu => RendererPlan {
            cpu: false,
            sentence: None,
            refusal: gpu.err(),
        },
        // `auto`: the GPU path, and the CPU path when it could not start.
        emuterra_termgpu::RendererChoice::Auto => match gpu {
            Ok(()) => RendererPlan {
                cpu: false,
                sentence: None,
                refusal: None,
            },
            Err(reason) => RendererPlan {
                cpu: true,
                sentence: Some(software_renderer_sentence(&reason)),
                refusal: None,
            },
        },
    }
}

/// The renderer the window uses, decided in **one** place.
///
/// The shipped binary (`src/main.rs`) and the capture door
/// (`examples/shell.rs`) both call this, so a machine that cannot present a
/// GPU surface gets the same answer in the product and in the picture.
///
/// ## What it adds to [`renderer_plan`]
///
/// The two inputs [`renderer_plan`] cannot read for itself: the **setting**
/// (`ui.renderer`, through `RendererChoice::from_settings`) and the **machine**
/// (the adapter probe). Everything after them is the pure rule, so the two
/// callers and the test share it rather than each spelling it out.
///
/// ## Why the probe is asked here and not inside the window
///
/// The answer is needed **before** the window exists: the sentence that says
/// why the CPU drew it belongs on the status strip, which is composed long
/// before the event loop runs. And a caller that probed for itself could
/// answer "GPU" on a machine with no adapter — a window that does not open.
///
/// ## The side effect
///
/// This is **not** a pure function, and the difference is the point: when the
/// plan says the CPU path, it calls [`force_cpu_path`] with the **reason**, so
/// the window — created later, inside the event loop, and owning no settings —
/// draws itself on the CPU and knows why. The value is the process-wide
/// write-once `FORCED_CPU`.
///
/// A caller that only wants the plan still gets the write: the decision and
/// the side effect are one act, because a plan that said "CPU" while every
/// window in the process kept its GPU backing would be two answers to one
/// question. If a future caller must ask *without* announcing, that needs a
/// separate, differently named function — not a flag here, which a caller
/// could pass and then wonder why the window did something else.
pub fn decide_renderer(settings: &emuterra_session::Settings) -> RendererPlan {
    let choice = emuterra_termgpu::RendererChoice::from_settings(settings);
    let gpu_started = match choice {
        // The CPU path was asked for: no adapter is needed at all.
        emuterra_termgpu::RendererChoice::Cpu => Ok(()),
        // `gpu` and `auto` both need an adapter, and the probe is the same
        // question for both: the difference is what happens **after** it.
        emuterra_termgpu::RendererChoice::Gpu | emuterra_termgpu::RendererChoice::Auto => {
            match emuterra_termgpu::device::probe_adapter(
                emuterra_termgpu::device::PowerPreference::HighPerformance,
            ) {
                Ok(()) => Ok(()),
                // The **driver's own words**, and not the whole error: the
                // sentence on the status strip already says "no GPU adapter",
                // and saying it twice is a sentence nobody reads twice.
                Err(emuterra_termgpu::device::GpuError::NoAdapter(detail)) => Err(detail),
                Err(e) => Err(e.to_string()),
            }
        }
    };
    let plan = renderer_plan(choice, gpu_started.clone());
    if plan.cpu {
        // The reason the window is drawn by the CPU, and the sentence the
        // status strip carries.
        let detail = if choice.forces_cpu() {
            tr!(CPU_SETTING_REASON)
        } else {
            gpu_started
                .as_ref()
                .err()
                .map(|e| e.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| tr!("software.no-adapter"))
        };
        force_cpu_path(&detail);
    }
    plan
}

/// The **forced** CPU path: the reason the window is drawn by the CPU, if it is.
///
/// ## Why it is a process-wide setting
///
/// The window is created by the **application**, inside the event loop, long
/// after the settings have been read and the status strip's note has been
/// composed. The decision — "this machine has no adapter, so draw it on the
/// CPU" — is made **before** that, by the program that read the settings, and
/// it has to reach the window somehow.
///
/// The alternatives were all worse: a parameter would have to travel through the
/// application, and a **settings file** would be a write to the person's disk to
/// say something the program already knows.
///
/// ## Why it is set **once**
///
/// `OnceLock` and not a `Mutex`: the decision is made at start-up, before the
/// first frame, and it does not change while the program runs. The first
/// reason wins if somebody asks twice — a second reason would be a second
/// sentence about the same window.
static FORCED_CPU: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Says that the window is to be drawn by the CPU, and why.
///
/// The first reason wins: the sentence on the status strip has to be **one**
/// sentence about **one** window.
pub fn force_cpu_path(detail: &str) {
    let _ = FORCED_CPU.set(detail.to_string());
}

/// The reason the window is drawn by the CPU, if it is.
pub fn forced_cpu_path() -> Option<&'static str> {
    FORCED_CPU.get().map(String::as_str)
}

/// Opens a window drawn by the CPU, shows a grid in it, and returns the proof.
///
/// ## Why this is in the library and not in the example
///
/// The shipped binary has to be able to say "this machine has no GPU, so the
/// window is drawn by the CPU" **and open a window anyway** — that is the
/// whole point of the fallback. The example that proves it exists is a
/// *second* caller of the same function, so the proof and the product are
/// one path and not two.
///
/// ## What it draws
///
/// The **grid and the chrome**: the menu bar, the toolbar, the sidebar, the
/// tab strip and the status strip are the window's own drawing, and the CPU
/// path draws them from the **one description of the chrome** — the same
/// [`emuterra_termgpu::pipeline::Chrome`] the GPU path is handed.
pub fn run_software_window(
    snap: &emuterra_termcore::Snapshot,
    metrics: emuterra_termgpu::RenderMetrics,
    faces: emuterra_termgpu::Faces,
    chrome: Option<&emuterra_termgpu::pipeline::Chrome>,
    verify: bool,
) -> Result<SoftwareProof, SoftwareError> {
    // The process's **DPI awareness** is set **before** this path's window
    // exists. The event loop's builder does it too — the seam is idempotent
    // and the call is free — and it is written out here because this is the
    // path that creates a window **without** the GPU, and a window the
    // system scales is the blur this call exists to prevent.
    crate::theme::apply_platform_dpi_awareness();
    let event_loop = crate::window::build_event_loop()
        .map_err(|e| SoftwareError::EventLoopNotBuilt { why: e.to_string() })?;
    let mut app = SoftwareApp {
        renderer: SoftwareRenderer::new(metrics, faces),
        snap: snap.clone(),
        chrome: chrome.cloned(),
        verify,
        proof: None,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|e| SoftwareError::EventLoopFailed { why: e.to_string() })?;
    app.proof.ok_or(SoftwareError::WindowNeverDrawn)
}

/// The application behind [`run_software_window`].
struct SoftwareApp {
    renderer: SoftwareRenderer,
    snap: emuterra_termcore::Snapshot,
    chrome: Option<emuterra_termgpu::pipeline::Chrome>,
    verify: bool,
    proof: Option<SoftwareProof>,
}

impl winit::application::ApplicationHandler for SoftwareApp {
    fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        let attributes = winit::window::Window::default_attributes()
            .with_title(tr!("software.window-title"))
            .with_inner_size(winit::dpi::PhysicalSize::new(960, 480))
            // The **same** mark the GPU window carries: the CPU path is the
            // same program, and a window without the application's icon is a
            // window the platform drew a generic one for.
            .with_window_icon(crate::app_icon::window_icon(32));
        // The taskbar's entry is the **big** icon on Windows, and it is the
        // one a person looks at.
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes.with_taskbar_icon(crate::app_icon::window_icon(256))
        };
        let window = match event_loop.create_window(attributes) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!(
                    "{}",
                    harness_reason(HARNESS_WINDOW_NOT_CREATED, &e.to_string())
                );
                event_loop.exit();
                return;
            }
        };
        let size = window.inner_size();
        let mut surface = match SoftwareSurface::new(window) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("{e}");
                event_loop.exit();
                return;
            }
        };
        if let Err(e) = surface.resize(size.width, size.height) {
            eprintln!("{e}");
            event_loop.exit();
            return;
        }
        // The **one description of the chrome**: the caller's own, or a plain
        // one when there is none — a window with the grid alone is a terminal
        // in a hole, but it is a window.
        let chrome = self.chrome.clone().unwrap_or_else(|| {
            emuterra_termgpu::pipeline::Chrome::plain(
                self.renderer.metrics().background,
                self.renderer.metrics().cell_width,
                self.renderer.metrics().cell_height,
                self.snap.cols,
                self.snap.rows,
            )
        });
        let frame = SoftwareFrame {
            size: (size.width, size.height),
            origin: chrome.origin,
            background: self.renderer.metrics().background,
            cursor_rects: &[],
        };
        let fb = self.renderer.render_window(&self.snap, &frame, &chrome);
        // The proof is counted in the framebuffer **we** drew: the pixels that
        // are not the **window's** background. It is the same measure the GPU
        // path's readback makes, and the same number `ci/gui-demo.sh` reads.
        //
        // The background is the **colour**, and not the pixel at the origin:
        // with a chrome in the frame, the origin is the menu bar's band, and a
        // count that took it for the background would count the whole window.
        let background = Framebuffer::bytes_of(frame.background);
        self.proof = Some(SoftwareProof {
            non_background_pixels: fb.lit_pixels(background),
            total_pixels: (fb.width * fb.height) as usize,
        });
        if let Err(e) = surface.present(&fb) {
            eprintln!("{e}");
            event_loop.exit();
            return;
        }
        // In `--verify` the window closes at once: the proof is the number
        // above, and a window that stayed open would hang every job that ran
        // it.
        if self.verify {
            event_loop.exit();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
        _id: winit::window::WindowId,
        event: winit::event::WindowEvent,
    ) {
        // A closed window ends the run, and a resize is ignored: the picture
        // is drawn once, at the window's first size.
        if matches!(event, winit::event::WindowEvent::CloseRequested) {
            event_loop.exit();
        }
    }
}

/// The words a software surface's buffer holds for a framebuffer.
///
/// One function for the whole buffer, so `present` has no second copy of the
/// encoding and the **words the person sees** are testable without a window.
/// The alpha byte is dropped by [`encode_word`]: the format has no room for it
/// and the window is opaque.
///
/// `pixels` is the surface's buffer length. A surface larger than the frame is
/// filled with zeros past the frame: the caller resizes to the frame first
/// (`present` does), and a stale remainder from the previous frame is a worse
/// answer than black if that ever changes.
/// The framebuffer's pixels, **into the surface's own buffer**.
///
/// ## Why it writes **into** the surface's buffer
///
/// Because a `Vec` of eight megabytes **per frame** is eight megabytes of
/// fresh pages per frame, and the copy that follows it is another pass over
/// the same eight megabytes. The surface's buffer is **already** there, and
/// it is the surface's own memory: writing into it is what the surface wants.
///
/// The bytes are the encoding the surface has always been handed — the test
/// `the_words_are_the_encoded_pixels` pins them.
fn present_into(fb: &Framebuffer, buffer: &mut [u32]) {
    let pixels = fb.rgba.as_chunks::<4>().0;
    for (dst, src) in buffer.iter_mut().zip(pixels.iter()) {
        *dst = encode_word(*src);
    }
    // A surface larger than the frame is filled with zeros past the frame:
    // the caller resizes to the frame first (`present` does), and a stale
    // remainder from the previous frame is a worse answer than black if that
    // ever changes.
    for dst in buffer.iter_mut().skip(pixels.len()) {
        *dst = 0;
    }
}

/// What a present copies into the surface's buffer.
///
/// ## Why it depends on the buffer's **age**
///
/// A partial frame changed only its clip in the persistent framebuffer, so
/// only the clip needs to reach the surface — **if** the surface's buffer
/// still holds the previous frame. `softbuffer`'s `Buffer::age` says so: `1`
/// is "the buffer holds the frame before this one"; `0` is "undefined" (the
/// first frame, a resize) and `2` or more is an older frame of a swapped
/// buffer. Only age `1` may be narrowed; every other age copies the whole
/// persistent framebuffer in, which is always correct.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresentPlan {
    /// Encode and copy every pixel.
    Full,
    /// Encode and copy only these rectangles: `(x, y, width, height)` in
    /// pixels, clamped to the surface, never empty.
    Rects(Vec<(u32, u32, u32, u32)>),
}

/// The plan for a frame: pure, so the rule is tested without a window.
///
/// An empty `clip` is "no clip" (an ordinary whole frame) and so is [`Full`]:
/// the same convention [`Framebuffer::clip`] has. A clip whose rectangles all
/// fall outside the surface is also `Full` — presenting nothing is a frame
/// the compositor may drop, and the safe answer to a surprise is the whole
/// picture.
///
/// [`Full`]: PresentPlan::Full
pub fn present_plan(
    age: u8,
    size: (u32, u32),
    clip: &[emuterra_termgpu::pipeline::ClipRect],
) -> PresentPlan {
    if age != 1 || clip.is_empty() {
        return PresentPlan::Full;
    }
    let (w, h) = (i64::from(size.0), i64::from(size.1));
    let rects: Vec<(u32, u32, u32, u32)> = clip
        .iter()
        .filter_map(|r| {
            let (x0, y0) = (r.x0.clamp(0, w), r.y0.clamp(0, h));
            let (x1, y1) = (r.x1.clamp(0, w), r.y1.clamp(0, h));
            (x1 > x0 && y1 > y0).then(|| (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32))
        })
        .collect();
    if rects.is_empty() {
        PresentPlan::Full
    } else {
        PresentPlan::Rects(rects)
    }
}

/// Encodes only `rects` of `fb` into `buffer` (a row-major `width`-stride
/// surface buffer); the words outside them are left as they are.
fn present_rects_into(fb: &Framebuffer, buffer: &mut [u32], rects: &[(u32, u32, u32, u32)]) {
    let stride = fb.width as usize;
    let pixels = fb.rgba.as_chunks::<4>().0;
    for &(x, y, w, h) in rects {
        for row in y as usize..(y + h) as usize {
            let from = row * stride + x as usize;
            let to = from + w as usize;
            if to > pixels.len() || to > buffer.len() {
                continue;
            }
            for (dst, src) in buffer[from..to].iter_mut().zip(&pixels[from..to]) {
                *dst = encode_word(*src);
            }
        }
    }
}

/// A window drawn by the CPU.
///
/// ## The lifetime
///
/// `softbuffer`'s `Surface` is made from a `&Context` and does **not** keep
/// the borrow, so the context could in principle be dropped straight
/// afterwards. It is **kept** anyway, as a field of this struct, and the
/// reason is the connection it holds: on X11 the context wraps the
/// windowing system's own connection, and the surface keeps a reference to
/// the display but the context is what owns the connection's setup. Dropping
/// it early is a use-after-free waiting for the first resize.
///
/// The **window** is not copied: the surface owns an [`Arc`] of it, and the
/// surface is dropped with the window.
pub struct SoftwareSurface {
    /// The context the surface was made from, **kept** — see this type's doc.
    _context: softbuffer::Context<Arc<winit::window::Window>>,
    surface: softbuffer::Surface<Arc<winit::window::Window>, Arc<winit::window::Window>>,
    size: (u32, u32),
}

impl SoftwareSurface {
    /// The surface for a window.
    ///
    /// ## Why the window is **shared**
    ///
    /// `softbuffer` takes the display handle and the window handle **by
    /// value**, and it wants them to be the same object — a surface made from
    /// one window and presented into another is a picture on somebody else's
    /// screen. An [`Arc`] gives both the context and the surface the same
    /// window without copying it.
    ///
    /// ## Why this is a `Result` and not a panic
    ///
    /// A platform with no `softbuffer` backend (a DRM/KMS console without a
    /// display server, a browser) refuses here, and the caller has to be able
    /// to say so in words.
    pub fn new(window: Arc<winit::window::Window>) -> Result<Self, SoftwareError> {
        let context = softbuffer::Context::new(window.clone())
            .map_err(|e| SoftwareError::SurfaceNotCreated { why: e.to_string() })?;
        let surface = softbuffer::Surface::new(&context, window)
            .map_err(|e| SoftwareError::SurfaceNotCreated { why: e.to_string() })?;
        Ok(Self {
            _context: context,
            surface,
            size: (0, 0),
        })
    }

    /// The size the surface is currently at.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Resizes the surface to the window's size.
    ///
    /// A zero-sized surface is refused: `softbuffer` needs a `NonZeroU32`, and
    /// a window that is minimised has no pixels to draw into.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), SoftwareError> {
        let (w, h) = (width.max(1), height.max(1));
        self.surface
            .resize(
                std::num::NonZeroU32::new(w).unwrap(),
                std::num::NonZeroU32::new(h).unwrap(),
            )
            .map_err(|e| SoftwareError::SurfaceNotResized { why: e.to_string() })?;
        self.size = (w, h);
        Ok(())
    }

    /// Presents a framebuffer.
    ///
    /// The bytes are the framebuffer's own — **linear**, like the colours the
    /// GPU path's shader writes — and they are **encoded** on the way out: the
    /// surface is an sRGB one, and the GPU's surface does that encoding in
    /// hardware. Without it the window presents colours darker than the theme
    /// says, because a linear byte read as an sRGB one is a much darker colour.
    ///
    /// The alpha byte is dropped because the format has none.
    ///
    /// ## What is proved, and what is not
    ///
    /// The words the buffer is filled with are [`present_into`]'s, and that
    /// function is pinned without a window (`the_words_are_the_encoded_pixels`).
    /// The presentation itself — the platform's `buffer.present()` — is not
    /// read back by a test: `softbuffer::Surface::fetch` is unimplemented on
    /// Wayland, so a proof that needed the window's own pixels could not travel
    /// to a Wayland machine. What is proved here is the **encoding** the window
    /// is handed; what the compositor does with it is the platform's.
    pub fn present(&mut self, fb: &Framebuffer) -> Result<(), SoftwareError> {
        if (fb.width, fb.height) != self.size {
            self.resize(fb.width, fb.height)?;
        }
        let mut buffer = self
            .surface
            .buffer_mut()
            .map_err(|e| SoftwareError::BufferNotOpened { why: e.to_string() })?;
        present_into(fb, &mut buffer);
        let done = buffer
            .present()
            .map_err(|e| SoftwareError::BufferNotPresented { why: e.to_string() });
        #[cfg(all(windows, feature = "test-hooks"))]
        if done.is_ok() {
            crate::dialog_test_hook::frame_presented(fb.width, fb.height);
        }
        done
    }

    /// Presents a framebuffer of which only `clip` changed since the last
    /// present, copying and presenting only the damaged rectangles when the
    /// buffer's age allows it (see [`PresentPlan`]).
    ///
    /// The caller promises that `fb` differs from the previously presented
    /// framebuffer only inside `clip`; an empty `clip` is a whole frame.
    pub fn present_clipped(
        &mut self,
        fb: &Framebuffer,
        clip: &[emuterra_termgpu::pipeline::ClipRect],
    ) -> Result<(), SoftwareError> {
        if (fb.width, fb.height) != self.size {
            self.resize(fb.width, fb.height)?;
        }
        let mut buffer = self
            .surface
            .buffer_mut()
            .map_err(|e| SoftwareError::BufferNotOpened { why: e.to_string() })?;
        match present_plan(buffer.age(), self.size, clip) {
            PresentPlan::Full => {
                present_into(fb, &mut buffer);
                let done = buffer
                    .present()
                    .map_err(|e| SoftwareError::BufferNotPresented { why: e.to_string() });
                #[cfg(all(windows, feature = "test-hooks"))]
                if done.is_ok() {
                    crate::dialog_test_hook::frame_presented(fb.width, fb.height);
                }
                done
            }
            PresentPlan::Rects(rects) => {
                present_rects_into(fb, &mut buffer, &rects);
                let damage: Vec<softbuffer::Rect> = rects
                    .iter()
                    .filter_map(|&(x, y, w, h)| {
                        Some(softbuffer::Rect {
                            x,
                            y,
                            width: std::num::NonZeroU32::new(w)?,
                            height: std::num::NonZeroU32::new(h)?,
                        })
                    })
                    .collect();
                let done = buffer
                    .present_with_damage(&damage)
                    .map_err(|e| SoftwareError::BufferNotPresented { why: e.to_string() });
                #[cfg(all(windows, feature = "test-hooks"))]
                if done.is_ok() {
                    crate::dialog_test_hook::frame_presented(fb.width, fb.height);
                }
                done
            }
        }
    }

    /// The window's own contents, read back.
    ///
    /// On X11 the window must be **visible** for this to work — the server
    /// keeps the pixels, and a window that has never been shown has none. It
    /// is a readback of what the display server holds, not of the buffer we
    /// wrote, which is what makes it a proof that the picture reached the
    /// screen. **Wayland has no such readback** (`softbuffer` reports it
    /// unimplemented), which is why the live presentation's *encoding* is
    /// proved on [`present_into`] and not here.
    pub fn fetch(&mut self) -> Result<Vec<u32>, SoftwareError> {
        self.surface
            .fetch()
            .map_err(|e| SoftwareError::WindowNotReadBack { why: e.to_string() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The buffer `present` fills holds the **encoded** pixel.
    ///
    /// A linear half (`0x80`) is an sRGB `0xBC` (`188`), and the framebuffer
    /// itself stays linear — the encoding is at this boundary and nowhere
    /// else. The raw byte here is what the window presented before the
    /// encoding existed: a darker colour than the theme's half-grey; removing
    /// the encoding from [`present_words`] makes this red.
    #[test]
    fn the_words_are_the_encoded_pixels() {
        let mut fb = Framebuffer::filled(2, 1, [0.5, 0.5, 0.5, 1.0]);
        // A second pixel that is **not** the same grey, so a function that
        // returned one value for the whole buffer would fail too.
        fb.rgba[4..8].copy_from_slice(&[0x26, 0x26, 0x26, 0xff]);
        let mut words = vec![0u32; 2];
        present_into(&fb, &mut words);
        assert_eq!(
            words,
            vec![
                encode_word([0x80, 0x80, 0x80, 0xff]),
                encode_word([0x26, 0x26, 0x26, 0xff]),
            ],
            "the surface's words are the framebuffer's pixels through the sRGB encoding"
        );
        assert_ne!(
            words[0] & 0x00ff_ffff,
            0x0080_8080,
            "the linear byte is not what the sRGB surface holds"
        );
        assert_eq!(
            words[1] & 0x00ff_ffff,
            0x006c_6c6c,
            "a linear #26 is the sRGB #6c, the colour the GPU path presents"
        );
    }

    fn clip(x0: i64, y0: i64, x1: i64, y1: i64) -> emuterra_termgpu::pipeline::ClipRect {
        emuterra_termgpu::pipeline::ClipRect { x0, y0, x1, y1 }
    }

    /// Only age 1 narrows the present; every other age, and no clip, is whole.
    #[test]
    fn the_present_plan_narrows_only_at_age_one() {
        let c = [clip(2, 3, 6, 5)];
        let rects = PresentPlan::Rects(vec![(2, 3, 4, 2)]);
        assert_eq!(present_plan(1, (10, 10), &c), rects);
        for age in [0u8, 2, 3] {
            assert_eq!(
                present_plan(age, (10, 10), &c),
                PresentPlan::Full,
                "age {age}"
            );
        }
        assert_eq!(present_plan(1, (10, 10), &[]), PresentPlan::Full);
    }

    /// Rectangles are clamped to the surface; fully-outside ones are dropped.
    #[test]
    fn the_present_plan_clamps_to_the_surface() {
        let c = [clip(-5, -5, 3, 2), clip(8, 8, 50, 50), clip(20, 20, 30, 30)];
        assert_eq!(
            present_plan(1, (10, 10), &c),
            PresentPlan::Rects(vec![(0, 0, 3, 2), (8, 8, 2, 2)])
        );
        assert_eq!(
            present_plan(1, (10, 10), &[clip(20, 20, 30, 30)]),
            PresentPlan::Full
        );
    }

    /// Copying rects writes exactly those words; the rest of the buffer is
    /// untouched, and copying every rect equals the whole-frame copy.
    #[test]
    fn rect_copy_touches_only_the_rects() {
        let mut fb = Framebuffer::filled(6, 4, [0.5, 0.5, 0.5, 1.0]);
        for (i, px) in fb.rgba.chunks_mut(4).enumerate() {
            px[0] = (i * 7) as u8;
        }
        let mut words = vec![0xdead_beef_u32; 24];
        present_rects_into(&fb, &mut words, &[(1, 1, 2, 2)]);
        for (i, w) in words.iter().enumerate() {
            let (x, y) = (i % 6, i / 6);
            let inside = (1..3).contains(&x) && (1..3).contains(&y);
            assert_eq!(*w == 0xdead_beef, !inside, "word {i}");
        }
        let mut all = vec![0u32; 24];
        present_rects_into(&fb, &mut all, &[(0, 0, 6, 4)]);
        let mut whole = vec![0u32; 24];
        present_into(&fb, &mut whole);
        assert_eq!(all, whole);
    }

    /// A surface larger than the frame is filled, not left half-stale.
    #[test]
    fn a_surface_larger_than_the_frame_is_filled_with_black() {
        let fb = Framebuffer::filled(1, 1, [0.5, 0.5, 0.5, 1.0]);
        let mut words = vec![0u32; 3];
        present_into(&fb, &mut words);
        assert_eq!(words.len(), 3, "the buffer's own length is what is filled");
        assert_eq!(words[1], 0, "past the frame the buffer is black, not stale");
        assert_eq!(words[2], 0);
    }
}
