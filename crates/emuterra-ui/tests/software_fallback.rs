//! The **fallback**: what the window does when the GPU path cannot start, and
//! what it says about it.
//!
//! ## Why this file exists
//!
//! The fallback exists for a machine this test cannot be run on — one with no
//! GPU adapter. That is the whole difficulty with a fallback: the case it
//! exists for is the case nobody can reproduce on demand.
//!
//! So the **decision** is a **pure function** —
//! [`emuterra_ui::software::renderer_plan`] — and this file asks it the
//! question with the no-adapter answer forced in. The window's own behaviour
//! is a different claim, and it is proved by a picture:
//! `crates/emuterra-termgpu/tests/software.rs` compares the CPU frame with
//! the GPU frame **in pixels**, chrome included.

use emuterra_termgpu::RendererChoice;
use emuterra_ui::software::{renderer_plan, software_renderer_sentence};

/// The driver's own words, as `wgpu` gives them when there is no adapter.
const NO_ADAPTER: &str = "no GPU adapter: AdapterNotFound";

/// `auto` on a machine with **no adapter**: the CPU path, and the sentence.
#[test]
fn auto_falls_back_to_the_cpu_when_there_is_no_adapter() {
    let plan = renderer_plan(RendererChoice::Auto, Err(NO_ADAPTER.to_string()));
    assert!(
        plan.cpu,
        "a machine with no GPU adapter must be drawn by the CPU, and the plan said the GPU"
    );
    let sentence = plan
        .sentence
        .expect("the fallback says what happened on the status strip");
    assert!(
        sentence.starts_with("software rendering — no GPU adapter:"),
        "the sentence is the expected one: {sentence}"
    );
    assert!(
        sentence.contains("AdapterNotFound"),
        "the sentence names the driver's own words, so a person can act on it: {sentence}"
    );
}

/// `auto` on a machine **with** an adapter: the GPU path, and nothing to say.
#[test]
fn auto_uses_the_gpu_when_the_adapter_is_there() {
    let plan = renderer_plan(RendererChoice::Auto, Ok(()));
    assert!(!plan.cpu, "a machine with a GPU is drawn by the GPU");
    assert!(
        plan.sentence.is_none(),
        "there is nothing to say about a window that is drawn the way it always is"
    );
}

/// `gpu` is a **refusal**, not a fallback.
///
/// The person asked for the GPU path, and a machine without one is a machine
/// where the program cannot do what it was asked to do. Saying so is the
/// honest answer; quietly drawing on the CPU would be a window that is not
/// what the settings say it is.
#[test]
fn gpu_never_falls_back_to_the_cpu() {
    let plan = renderer_plan(RendererChoice::Gpu, Err(NO_ADAPTER.to_string()));
    assert!(
        !plan.cpu,
        "`ui.renderer = gpu` is a refusal, and it must not become a fallback"
    );
}

/// `cpu` is the CPU path whatever the machine has.
#[test]
fn cpu_uses_the_cpu_whatever_the_machine_has() {
    let plan = renderer_plan(RendererChoice::Cpu, Ok(()));
    assert!(plan.cpu, "the person asked for the CPU path");
    let sentence = plan.sentence.expect("the sentence says why");
    assert!(
        sentence.contains("\"ui.renderer\""),
        "the sentence says that the person asked for it: {sentence}"
    );
}

/// The sentence is **one** sentence, with the expected words.
#[test]
fn the_sentence_is_the_expected_one() {
    let sentence = software_renderer_sentence("the reason");
    assert_eq!(
        sentence, "software rendering — no GPU adapter: the reason",
        "the sentence is written down in one place, and a second spelling of it is a second \
         sentence the day one of them is edited"
    );
}

// ---------------------------------------------------------------------------
// The one decision
// ---------------------------------------------------------------------------

/// The decision is **one** function: the binary, the capture door and this
/// test must not be able to answer "which renderer?" differently.
///
/// ## Why the input is a `cpu` setting and not the default
///
/// `auto` — the default — answers with a fact about the **machine**: the GPU
/// where the probe finds an adapter, and the CPU where it does not. A test
/// that asserted either answer would be a test of the host it runs on, and on
/// a host with an adapter (this one) the default's answer is the GPU.
/// `ui.renderer = cpu` is the input whose answer is the same everywhere: the
/// CPU, with a sentence that names the setting the person chose — even here,
/// where a GPU exists and could have been used.
///
/// ## What this test does **not** claim
///
/// The window never reads a plan: it hears the decision through the
/// process-wide forced path, which this test does **not** assert on. That
/// global is write-once for the whole binary, so another test here writes it
/// too, and an assertion on it would report the order the tests ran in rather
/// than a fact about the decision.
#[test]
fn a_cpu_setting_chooses_the_cpu_path_even_where_a_gpu_exists() {
    let mut settings = emuterra_session::Settings::default();
    settings
        .set("ui.renderer", "cpu")
        .expect("`ui.renderer` takes `cpu`");
    let plan = emuterra_ui::software::decide_renderer(&settings);
    assert!(
        plan.cpu,
        "`ui.renderer = cpu` is the CPU path on every machine, and the plan said the GPU"
    );
    let sentence = plan
        .sentence
        .as_deref()
        .expect("a window drawn by the CPU says why on the status strip");
    assert!(
        sentence.contains("\"ui.renderer\""),
        "the sentence names the setting the person chose: {sentence}"
    );
}

/// The default is `auto`, and `auto` answers with the **machine**: the GPU
/// where the probe finds an adapter, the CPU where it does not — never because
/// the setting was read as `cpu`.
///
/// ## The machine is asked **once**, and the answer is asked of the **rule**
///
/// Running **two** probes — one here and one
/// inside `decide_renderer` — would be wrong: two probes can
/// disagree: a probe that succeeded once and failed the next would fail the
/// test for a reason that has nothing to do with the decision. So the two
/// answers of the machine are asked of the **rule**
/// ([`renderer_plan`]), which is a pure function of the probe's result, and
/// the **decision** is checked only for the properties that hold on every
/// machine.
#[test]
fn the_default_settings_do_not_force_the_cpu_path() {
    let settings = emuterra_session::Settings::default();
    assert_eq!(
        emuterra_termgpu::RendererChoice::from_settings(&settings),
        RendererChoice::Auto,
        "the schema's default is `auto`"
    );

    // **The machine has an adapter.** The rule's answer is the GPU path.
    let with_adapter = renderer_plan(RendererChoice::Auto, Ok(()));
    assert!(
        !with_adapter.cpu,
        "a machine with an adapter is drawn by the GPU"
    );
    assert!(
        with_adapter.sentence.is_none(),
        "a window drawn the way it always is has nothing to say: {:?}",
        with_adapter.sentence
    );

    // **The machine has none.** The rule's answer is the CPU path, and the
    // sentence carries the machine's own words — and not the setting's.
    let without = renderer_plan(RendererChoice::Auto, Err(NO_ADAPTER.to_string()));
    assert!(
        without.cpu,
        "a machine without an adapter is drawn by the CPU"
    );
    let sentence = without
        .sentence
        .as_deref()
        .expect("the CPU fallback says why on the status strip");
    assert!(
        sentence.contains(NO_ADAPTER),
        "the sentence carries the machine's own words: {sentence}"
    );
    assert!(
        !sentence.contains("\"ui.renderer\""),
        "a window nobody asked to be drawn on the CPU must not say they did: {sentence}"
    );

    // And the **decision** on the default settings: the machine's own answer,
    // whatever it is on this machine, and never the setting's.
    let plan = emuterra_ui::software::decide_renderer(&settings);
    if plan.cpu {
        let sentence = plan
            .sentence
            .as_deref()
            .expect("the CPU path says why on the status strip");
        assert!(
            !sentence.contains("\"ui.renderer\""),
            "the default is `auto`: the setting did not ask for the CPU path: {sentence}"
        );
    } else {
        assert!(
            plan.sentence.is_none(),
            "the GPU path has nothing to say: {:?}",
            plan.sentence
        );
    }
    assert!(
        plan.refusal.is_none(),
        "`auto` is not a refusal, so there is nothing to print and exit for"
    );
}

/// `gpu` is a **refusal**, and the refusal keeps the driver's own words: the
/// binary has no window to put a sentence on, so it prints them to the
/// standard error instead.
#[test]
fn a_refused_gpu_path_keeps_the_drivers_words() {
    let plan = renderer_plan(RendererChoice::Gpu, Err(NO_ADAPTER.to_string()));
    assert_eq!(
        plan.refusal.as_deref(),
        Some(NO_ADAPTER),
        "the refusal is the driver's own words, not a second spelling of them"
    );
    assert!(
        plan.sentence.is_none(),
        "a refusal has no window, so there is no strip to carry a sentence"
    );
    // The door (`examples/shell.rs`) and the binary (`src/main.rs`) print this
    // one sentence and exit: `ui.renderer = gpu` is not a fallback, and a
    // capture silently drawn on the CPU would be a picture of a different
    // program.
    assert_eq!(
        emuterra_ui::software::gpu_refusal_sentence(NO_ADAPTER),
        format!("the GPU path could not start ({NO_ADAPTER})"),
        "the refusal's sentence is written down in one place"
    );
}

// ---------------------------------------------------------------------------
// The surface that refuses the configuration
// ---------------------------------------------------------------------------

/// The sentence the window carries when the **surface** refused, not the
/// adapter: the two are different faults and the person needs to know which.
#[test]
fn a_refused_surface_is_not_an_absent_adapter() {
    let sentence =
        emuterra_ui::software::surface_refused("the surface does not support the queue family");
    assert!(sentence.contains("surface"));
    assert!(sentence.contains("CPU"));
    assert!(!sentence.contains("no GPU adapter"));
    assert!(
        sentence.contains("the surface does not support the queue family"),
        "the reason is in the sentence, so the person knows which layer \
         refused: {sentence}"
    );
}

/// The sentence is **one** sentence: a status strip with two clauses in it
/// is a sentence nobody reads twice.
#[test]
fn the_fallback_sentence_is_one_sentence() {
    let sentence = emuterra_ui::software::surface_refused("boom");
    assert_eq!(sentence.matches('.').count(), 1);
    // The reason's own full stops are the count's enemy: a driver that writes
    // "the surface refused. the queue family is wrong." must not turn the
    // strip into three sentences.
    let punctuated =
        emuterra_ui::software::surface_refused("the surface refused. the queue family is wrong.");
    assert_eq!(
        punctuated.matches('.').count(),
        1,
        "the reason's full stops do not become the strip's sentences: {punctuated}"
    );
    // A wgpu validation error is several lines, and the strip is one line.
    let multiline = emuterra_ui::software::surface_refused(
        "wgpu error: Validation Error\n\nCaused by:\n  In Surface::configure",
    );
    assert_eq!(
        multiline.matches('\n').count(),
        0,
        "the reason's line breaks become spaces: {multiline}"
    );
    assert_eq!(
        multiline.matches('.').count(),
        1,
        "the multi-line reason is still one sentence: {multiline}"
    );
}

// ---------------------------------------------------------------------------
// The catch that makes the fallback work
// ---------------------------------------------------------------------------

/// A configuration that runs is **Ok**, and the closure really ran.
///
/// The `ran` flag is the other half: a function that skipped the closure and
/// answered `Ok(())` would pass a bare equality check and never configure the
/// surface.
#[test]
fn a_configuration_that_does_not_panic_is_ok() {
    let mut ran = false;
    let outcome = emuterra_ui::software::configure_catching_panics(|| ran = true);
    assert_eq!(outcome, Ok(()));
    assert!(ran, "the closure is run, not skipped");
}

/// A panicking configuration comes back as **words**, not as an escaping
/// panic.
///
/// ## This is the fallback's proof, and it travels
///
/// The fault itself — a surface that refuses `configure` — cannot be produced
/// on a machine whose GPU works, but the **mechanism** that turns it into a
/// fallback is the same everywhere: a closure that panics is a `catch_unwind`
/// frame. With the catch removed, the panic escapes this test and the test
/// fails; with it in place, the driver's words reach the caller that logs
/// them.
#[test]
fn a_panicking_configuration_returns_the_drivers_words() {
    let outcome = emuterra_ui::software::configure_catching_panics(|| {
        panic!("Surface does not support the adapter's queue family")
    });
    assert_eq!(
        outcome,
        Err(emuterra_ui::software::SoftwareError::Panicked {
            words: "Surface does not support the adapter's queue family".to_string(),
        }),
        "the caught payload's own words reach the caller that logs them"
    );
}

/// The `String` payload — `panic!("{}", …)`, which is what a driver's
/// formatted message is — keeps its words too.
#[test]
fn a_formatted_panic_keeps_its_words() {
    let words = format!("Surface does not support {} queue family", "the adapter's");
    let outcome = emuterra_ui::software::configure_catching_panics(|| panic!("{words}"));
    assert_eq!(
        outcome,
        Err(emuterra_ui::software::SoftwareError::Panicked { words })
    );
}

/// A payload of another type (`panic_any`) has no words, so the fallback
/// sentence is what the caller can honestly log.
#[test]
fn a_panic_without_words_says_the_surface_refused() {
    let outcome =
        emuterra_ui::software::configure_catching_panics(|| std::panic::panic_any(42_u32));
    assert_eq!(
        outcome,
        Err(emuterra_ui::software::SoftwareError::Panicked {
            words: "the surface refused the configuration".to_string(),
        })
    );
}

// ---------------------------------------------------------------------------
// The CPU path and an inline image
// ---------------------------------------------------------------------------

/// A **one-pixel** PNG, base64 — the picture the program below sends.
///
/// A real PNG and not a broken one: the decoder checks the file, and a
/// fixture that was not a picture would be refused before the CPU path was
/// ever asked.
const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAYAAABytg0kAAAAEUlEQVR42mM4ISf3H4QZYAwARzQIDRsnkbcAAAAASUVORK5CYII=";

#[path = "support/private_display.rs"]
mod private_display;

/// `ESC ] 1337 ; File=inline=1;width=8;height=4:<base64> BEL` — what
/// `imgcat --inline` sends.
fn iterm2_sequence() -> Vec<u8> {
    format!("\x1b]1337;File=inline=1;width=8;height=4:{PNG_B64}\x07")
        .as_bytes()
        .to_vec()
}

/// A program that says **one thing** and then nothing for ever.
///
/// The **transport** is the product's own seam
/// ([`emuterra_ui::transport::Transport`]), so the bytes the terminal parses
/// are the bytes a program would have sent.
struct OneImageTransport {
    bytes: Vec<u8>,
    sent: bool,
}

impl OneImageTransport {
    fn new() -> Self {
        Self {
            bytes: iterm2_sequence(),
            sent: false,
        }
    }
}

impl emuterra_ui::transport::Transport for OneImageTransport {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.sent {
            // "Nothing yet" and not "the end": the transport's own contract
            // says `WouldBlock` means nothing has arrived, and a session that
            // took it for the end would be a session that closed itself.
            return Err(std::io::Error::from(std::io::ErrorKind::WouldBlock));
        }
        self.sent = true;
        let n = self.bytes.len().min(buf.len());
        buf[..n].copy_from_slice(&self.bytes[..n]);
        Ok(n)
    }

    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        Ok(0)
    }

    fn resize(&mut self, _cols: u16, _rows: u16) -> std::io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> std::io::Result<Option<emuterra_ui::transport::TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        false
    }
}

/// The schema, which is also what a window with no `settings.toml` draws with.
fn settings() -> emuterra_session::Settings {
    emuterra_session::Settings::default()
}

/// The bundled face.
fn face() -> fontdue::Font {
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/fonts/mono-test.ttf"
    ))
    .expect("the bundled font");
    emuterra_termgpu::atlas::load_font(&bytes).expect("the font loads")
}

/// A **CPU-drawn** window with an inline image **says so** instead of
/// panicking.
///
/// ## The claim
///
/// An inline image is a **texture**: it is uploaded into the renderer's image
/// store and drawn by the image pass. The CPU path has **no store** — there
/// is no GPU to hold a texture — so a program that sends a picture while the
/// window is drawn by the CPU cannot have it drawn.
///
/// What it must get instead is **a sentence**: the image is refused and the
/// reason is on the status strip. The alternative — asking a store that is
/// not there — is a **panic**, and a panic in the middle of a frame takes
/// the window with it.
///
/// ## How it is proved
///
/// The **whole chain**: a program sends a real iTerm2 image, the terminal
/// parses it into a placement, the application asks the window whether it
/// has a store, and the window says **no**. The note is then the sentence
/// and not a crash.
#[test]
fn a_cpu_drawn_window_with_an_inline_image_says_so_instead_of_panicking() {
    // The CPU path, forced — the same switch `ui.renderer = "cpu"` uses, and
    // the same one the fallback uses when the machine has no adapter.
    emuterra_ui::software::force_cpu_path("the test asks for the CPU path");

    let metrics = emuterra_termgpu::RenderMetrics::for_test();
    let faces = emuterra_termgpu::Faces::single(face());

    // The program, and the picture it sends. The session is **pumped** before
    // the application takes it, so the placement is in the terminal by the
    // time the application looks.
    let mut session =
        emuterra_ui::session::Session::from_transport(Box::new(OneImageTransport::new()), 40, 12);
    session.pump().expect("the program speaks");

    // The window may only be created inside a running event loop, so the whole
    // thing runs in one: the handler opens the **CPU-drawn** window, hands it
    // to the application, lets the application drain the image, and answers.
    struct CpuWindow {
        metrics: emuterra_termgpu::RenderMetrics,
        faces: emuterra_termgpu::Faces,
        session: Option<emuterra_ui::session::Session>,
        note: Option<String>,
    }

    impl winit::application::ApplicationHandler for CpuWindow {
        fn resumed(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
            let window = match emuterra_ui::window::Window::new(
                event_loop,
                "emuterra",
                self.metrics,
                self.faces.clone(),
            ) {
                Ok(w) => w,
                Err(e) => panic!("the CPU-drawn window could not be opened: {e}"),
            };
            let session = self.session.take().expect("the session");
            let s = settings();
            // The window is the application's now, and the application asks
            // **it** whether it has an image store.
            let mut app = emuterra_ui::TerminalApp::with_session(
                "emuterra",
                session,
                self.metrics,
                self.faces.clone(),
                emuterra_ui::app::Bindings::from_settings(&s).expect("the bindings parse"),
                30,
                emuterra_ui::chrome::ChromeConfig::from_settings(&s),
            )
            .with_window(window);
            app.drain_images();
            self.note = Some(app.note().to_string());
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

    let mut handler = CpuWindow {
        metrics,
        faces,
        session: Some(session),
        note: None,
    };
    // A private display: the test asks for X11, and a window manager is
    // entitled to re-place or lose a window on the person's own display.
    let _display = private_display::PrivateDisplay::start()
        .expect("the test needs an X server without a window manager: install Xvfb");
    let event_loop =
        emuterra_ui::window::build_event_loop_with(emuterra_ui::window::DisplayBackend::X11)
            .expect("the event loop");
    event_loop
        .run_app(&mut handler)
        .expect("the application runs on the CPU path");

    let note = handler.note.expect("the window was opened");
    assert!(
        note.contains("CPU") && note.contains("inline images"),
        "the status strip has to say that the CPU path cannot draw an inline image, and it \
         says: {note}"
    );
}
