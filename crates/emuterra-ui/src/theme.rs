//! Window-level theming and the platform DPI awareness of the design.
//!
//! ## What this module owns
//!
//! Three things, all of them about the window **as the operating system sees it**
//! and none of them about the pixels inside it:
//!
//! 1. the DPI awareness, which has to happen before the first window;
//! 2. the **title bar's** darkness, which on Windows is the OS's own chrome and can
//!    only be changed by asking the OS;
//! 3. the **window icon**'s pixels — the mark that appears in the taskbar and in
//!    the title bar, which is drawn by the OS and is therefore outside every theme.
//!
//! ## Why the decision is taken **outside** the window
//!
//! So `title_bar_dark` is a **pure function** of the settings and the theme, and it
//! is called by `main.rs` — which is where every other value is read.
//!
//! What the window needs afterwards is the **answer**, and the window is created
//! inside the event loop (`Window::new`), long after `main.rs` has composed
//! everything it composes. So the answer is handed over through
//! [`set_window_chrome`], which is a process-wide `OnceLock`: one window per
//! process, one decision per process, and the window reads the decision at the
//! moment it exists.
//!
//! The alternative — a builder method on `TerminalApp` — would have been the
//! tidier shape, and it is not taken here because `app.rs` is the one file this
//! task does not edit (other work owns it in parallel). The `OnceLock` is the
//! smaller of the two mistakes, and it is written down here so the next reader
//! knows it is a seam and not a design.

use std::sync::OnceLock;

use emuterra_session::themes::{self, Role, Theme};
use emuterra_session::Settings;

/// Set the process DPI awareness **before** any window is created.
///
/// On Windows this is `PerMonitorV2`, which has to run before the first window
/// exists or the OS caches the wrong answer for the process. On Linux and macOS
/// the scale is the compositor's business and there is nothing to do, so the
/// function is a no-op there rather than a branch a reader must verify.
///
/// ## Why the **product** makes the call
///
/// `winit` 0.30 sets the same context when the event loop is built, so the
/// window is Per-Monitor v2 aware **by an accident of a dependency** — a fact
/// about that dependency's release and not about this product, and one that a
/// reader of this file cannot check. The call is here so that the requirement
/// is the product's own, and so that the *proof* can be the product's: the
/// test in [tests/window_chrome.rs](../../crates/emuterra-ui/tests/window_chrome.rs)
/// reads the **effective** context (`GetDpiAwarenessContextForProcess`) and
/// compares it with `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2` through the
/// operating system's own `AreDpiAwarenessContextsEqual`.
///
/// The call is **idempotent**: a process that is already aware keeps the
/// context it has (the answer is then a refusal, `ERROR_ACCESS_DENIED`), and
/// the answer is ignored on purpose — the proof reads the **effective**
/// context, which is the fact that matters, and not the return value.
pub fn apply_platform_dpi_awareness() {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::HiDpi::{
            SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        };
        // SAFETY: the call takes a **value** — the context constant, which is
        // a pseudo-handle and not a pointer — and changes the awareness of the
        // calling process. There is no buffer, no length and nothing for the
        // operating system to keep: the constant is a compile-time value and
        // the call reads no memory of ours. The answer is a `BOOL` and it is
        // ignored on purpose, because a process that is already aware cannot
        // be made aware again and the proof reads the **effective** context.
        let _ =
            unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    }
    #[cfg(not(target_os = "windows"))]
    {}
}

/// The window background, as `[f32; 4]` linear RGBA.
///
/// It is the same value the renderer uses for its clear colour, and it is
/// passed in from `RenderMetrics` rather than read here, so there is exactly
/// one definition of the colour.
pub fn background_from(metrics: &emuterra_termgpu::metrics::RenderMetrics) -> [f32; 4] {
    metrics.background
}

/// What the window's **own** chrome should look like.
///
/// One field today and the icon is not among them: the icon is a vendored
/// drawing with its own colours, it does not depend on the settings, and a
/// person cannot tint it. It is set by the window from the icon set, not from
/// here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowChrome {
    /// Whether the operating system's title bar should be dark.
    pub dark_title_bar: bool,
    /// The theme's window-frame colour (`surface-0`), as `[r, g, b]`: the
    /// colour the OS draws the window's border in, so a light theme has no
    /// black frame round a white title bar. `None` leaves the
    /// system's own.
    pub frame_rgb: Option<[u8; 3]>,
}

/// The `[r, g, b]` bytes of a theme's window-frame colour (its `surface-0`).
pub fn frame_rgb_of(theme: &Theme) -> Option<[u8; 3]> {
    let (r, g, b) = themes::rgb(theme.hex_of(Role::Surface0))?;
    let byte = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    Some([byte(r), byte(g), byte(b)])
}

/// Paint the window's OS border in the theme's frame colour, where the system
/// allows it (Windows 11, `DWMWA_BORDER_COLOR`). Older systems refuse the
/// attribute and the call is then a no-op: it is a polish, never a fault.
pub fn apply_frame_colour(window: &winit::window::Window, rgb: Option<[u8; 3]>) {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::Foundation::HWND;
        use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
        /// `DWMWA_BORDER_COLOR`.
        const DWMWA_BORDER_COLOR: u32 = 34;
        let Some([r, g, b]) = rgb else { return };
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::Win32(w) = handle.as_raw() else {
            return;
        };
        // `COLORREF` is `0x00BBGGRR`.
        let colour: u32 = u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16);
        // SAFETY: the pointer is to a live `u32` and the size given is its size;
        // the handle is the window's own, taken from winit.
        let _ = unsafe {
            DwmSetWindowAttribute(
                w.hwnd.get() as HWND,
                DWMWA_BORDER_COLOR,
                &colour as *const u32 as *const std::ffi::c_void,
                std::mem::size_of::<u32>() as u32,
            )
        };
    }
    #[cfg(not(windows))]
    {
        let _ = (window, rgb);
    }
}

/// The window chrome this process decided on.
static WINDOW_CHROME: OnceLock<WindowChrome> = OnceLock::new();

/// Hand the window's chrome over, before the window exists.
///
/// ## Why the **first** call wins
///
/// `OnceLock::set` is refused the second time, and the value is read by the
/// window when it is created — so a second call could only be a call that
/// arrived too late to matter, and silently ignoring it is honest. A window is
/// created once per process (winit allows one event loop per process), so there
/// is one decision to make.
pub fn set_window_chrome(chrome: WindowChrome) {
    let _ = WINDOW_CHROME.set(chrome);
}

/// The window chrome, or the default when nothing decided.
///
/// The default is a **light** title bar, which is what a platform without a
/// title bar of its own wants and what a caller that never asked for anything
/// gets.
pub fn window_chrome() -> WindowChrome {
    *WINDOW_CHROME.get().unwrap_or(&WindowChrome::default())
}

/// A failure of the title bar, waiting for the window to show it.
///
/// The window is created inside the event loop, **after** the status strip's
/// note was composed in `main.rs`, so the failure cannot ride on the note that
/// was handed over. It waits here and [`take_title_bar_failure`] hands it to the
/// window's tick, which puts it on the strip.
static TITLE_BAR_FAILURE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Records why the title bar could not be darkened (the Windows path calls this).
pub fn record_title_bar_failure(detail: String) {
    if let Ok(mut slot) = TITLE_BAR_FAILURE.lock() {
        *slot = Some(detail);
    }
}

/// Takes the recorded failure, leaving none behind, so it is said once.
pub fn take_title_bar_failure() -> Option<String> {
    TITLE_BAR_FAILURE
        .lock()
        .ok()
        .and_then(|mut slot| slot.take())
}

/// Whether the title bar should be dark.
///
/// `ui.dark_title_bar` is `auto` | `on` | `off`:
/// - `on` and `off` are the two overrides, and they win over everything;
/// - `auto` follows the **theme** — a dark theme wants a dark title bar.
///
/// ## Why the theme and not a list of theme names
///
/// Because a list would be a second copy of the theme table, and a theme added
/// later would be missing from it. The theme's own `surface-0` is the colour the
/// title bar sits against, so the question "is this theme dark?" is answered by
/// the theme's own numbers ([`themes::relative_luminance`]) and by
/// [`themes::DARK_SURFACE_LUMINANCE`].
pub fn title_bar_dark(settings: &Settings, theme: &Theme) -> bool {
    match settings
        .str_or_default("ui.dark_title_bar")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "on" => true,
        "off" => false,
        _ => theme_is_dark(theme),
    }
}

/// Whether a theme is **dark**, by its own `surface-0`.
///
/// A theme whose `surface-0` cannot be read counts as **light**: the title bar
/// is then the one that looks out of place, and a light title bar is the
/// conservative choice — it is legible on both.
pub fn theme_is_dark(theme: &Theme) -> bool {
    themes::relative_luminance(theme.hex_of(Role::Surface0))
        .map(|luminance| luminance < themes::DARK_SURFACE_LUMINANCE)
        .unwrap_or(false)
}

/// Darken (or lighten) the window's title bar, and say why it did not work.
///
/// ## The two platforms
///
/// On **Windows** the title bar is drawn by the system, and the only way to ask
/// for a dark one is `DwmSetWindowAttribute(DWMWA_USE_IMMERSIVE_DARK_MODE)`.
/// Everywhere else the title bar is the window manager's own business (on Linux
/// it is usually drawn by the WM, not by the application at all), so this is a
/// no-op that reports success.
///
/// ## Why it returns a sentence and does not panic
///
/// A title bar that stayed light is a **fault a person can act on** ("my Windows
/// is in light mode and the title bar is white") and not a reason to take the
/// window down. The sentence is the note; `None` means it worked.
pub fn apply_title_bar(window: &winit::window::Window, dark: bool) -> Option<String> {
    #[cfg(windows)]
    {
        apply_title_bar_windows(window, dark)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, dark);
        None
    }
}

/// The Windows half of [`apply_title_bar`].
///
/// The `unsafe` is one FFI call with a pointer to a local `i32` whose size is
/// given, which is the contract `DwmSetWindowAttribute` documents.
#[cfg(windows)]
// Sets the window title bar to dark or light mode through DWM; returns a message on failure.
fn apply_title_bar_windows(window: &winit::window::Window, dark: bool) -> Option<String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;

    /// `DWMWA_USE_IMMERSIVE_DARK_MODE` — the attribute number, which is **20**
    /// (the older `19` is the pre-Windows-10-1809 name of the same idea).
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;

    let handle = match window.window_handle() {
        Ok(handle) => handle,
        Err(e) => {
            return Some(format!(
                "the window's handle could not be read, so its title bar was left as it \
                 was: {e}"
            ))
        }
    };
    let hwnd = match handle.as_raw() {
        RawWindowHandle::Win32(w) => w.hwnd.get() as HWND,
        _ => {
            return Some(
                "the window's handle is not a Windows one, so its title bar was left as it \
                 was"
                .to_string(),
            )
        }
    };

    // `BOOL`: 1 is true, 0 is false. The attribute takes a **pointer to** the value.
    let value: i32 = i32::from(dark);
    // SAFETY: `DwmSetWindowAttribute` reads `cbAttribute` bytes from `pvAttribute`;
    // the pointer is to a live `i32` on this stack and the size given is that
    // `i32`'s size, so the call reads exactly the four bytes it is told to. The
    // handle is the window's own, taken from winit.
    let hr = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const i32 as *const std::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        )
    };
    if hr < 0 {
        Some(format!(
            "the title bar could not be made {}: HRESULT 0x{:08x}",
            if dark { "dark" } else { "light" },
            hr as u32
        ))
    } else {
        None
    }
}
