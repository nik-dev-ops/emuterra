//! Windows high contrast for the window .
//!
//! When Windows is in a high-contrast theme (`SPI_GETHIGHCONTRAST`) and
//! `ui.follow_high_contrast` is true (the default), the chrome and dialogs are drawn from
//! the **system colours** (`GetSysColor`) instead of the `ui.theme` table, and the focus
//! ring takes the highlight colour. The terminal keeps the person's own palette: a
//! `terminal.palette` is a deliberate choice and the terminal is not chrome.
//!
//! ## Why a palette in the config and not a seventh theme
//!
//! A [`emuterra_session::themes::Theme`] is a table of `&'static str` hexes audited against
//! the contrast matrix at build time. The system colours are only known at run time and the
//! OS guarantees their contrast, so they are mapped onto the roles in [`SysPalette::hex_of`]
//! and override the theme and the legacy per-colour keys (an override that defeats high
//! contrast would defeat its purpose).
//!
//! ## The OS behind a trait
//!
//! [`HighContrastSource`] is the one seam: tests inject "on" and a fake palette. On
//! non-Windows builds [`OsSource`] always answers `None`, so high contrast is off.
//!
//! ## Re-reading
//!
//! The OS answer is cached; [`refresh`] drops the cache. On Windows the window is
//! subclassed ([`watch_window`]) and `WM_SETTINGCHANGE` calls [`refresh`] and invalidates
//! the window, so toggling high contrast re-themes the open window.

use std::sync::Mutex;

use emuterra_session::themes::Role;
use emuterra_session::Settings;

/// The system colours the chrome is built from, as 8-bit sRGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SysPalette {
    /// `COLOR_WINDOW`.
    pub window: [u8; 3],
    /// `COLOR_WINDOWTEXT`.
    pub window_text: [u8; 3],
    /// `COLOR_HIGHLIGHT`.
    pub highlight: [u8; 3],
    /// `COLOR_HIGHLIGHTTEXT`.
    pub highlight_text: [u8; 3],
    /// `COLOR_BTNFACE`.
    pub btn_face: [u8; 3],
    /// `COLOR_BTNTEXT`.
    pub btn_text: [u8; 3],
    /// `COLOR_GRAYTEXT`.
    pub gray_text: [u8; 3],
    /// `COLOR_HOTLIGHT`.
    pub hot_light: [u8; 3],
}

impl SysPalette {
    /// The colour of a theme role under high contrast, or `None` for a role high contrast
    /// does not define (the scrim stays the theme's own veil).
    pub fn rgb_of(&self, role: Role) -> Option<[u8; 3]> {
        Some(match role {
            Role::Surface0 | Role::Surface2 | Role::Surface3 => self.btn_face,
            Role::Surface1 | Role::Sunken => self.window,
            Role::Scrim => return None,
            Role::Border => self.window_text,
            Role::Accent | Role::AccentMuted | Role::Success | Role::Warning | Role::Danger => {
                self.highlight
            }
            Role::TextPrimary => self.btn_text,
            Role::TextMuted => self.gray_text,
            Role::TextOnAccent => self.highlight_text,
            Role::IconBlue => self.hot_light,
            Role::IconGreen
            | Role::IconAmber
            | Role::IconRed
            | Role::IconViolet
            | Role::IconGrey => self.btn_text,
        })
    }

    /// [`Self::rgb_of`] in the linear RGBA the painter draws with.
    pub fn rgba_of(&self, role: Role) -> Option<[f32; 4]> {
        let [r, g, b] = self.rgb_of(role)?;
        emuterra_session::colour::hex_to_rgba(&format!("#{r:02x}{g:02x}{b:02x}"))
    }
}

/// Where high contrast comes from: the OS, or a test.
pub trait HighContrastSource {
    /// `Some` palette when high contrast is on, `None` when it is off.
    fn palette(&self) -> Option<SysPalette>;
}

/// The operating system: `SPI_GETHIGHCONTRAST` and `GetSysColor` on Windows, always off
/// elsewhere.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsSource;

impl HighContrastSource for OsSource {
    fn palette(&self) -> Option<SysPalette> {
        os_palette()
    }
}

/// The palette to draw with: `source`'s when it reports high contrast **and** the person
/// follows it (`ui.follow_high_contrast`).
pub fn active(source: &dyn HighContrastSource, settings: &Settings) -> Option<SysPalette> {
    if !settings.bool_or_default("ui.follow_high_contrast") {
        return None;
    }
    source.palette()
}

static CACHE: Mutex<Option<Option<SysPalette>>> = Mutex::new(None);

/// [`active`] over the real OS, cached until [`refresh`].
pub fn active_cached(settings: &Settings) -> Option<SysPalette> {
    if !settings.bool_or_default("ui.follow_high_contrast") {
        return None;
    }
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *cache.get_or_insert_with(|| OsSource.palette())
}

/// Drops the cached OS answer; the next read asks Windows again.
pub fn refresh() {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(not(windows))]
fn os_palette() -> Option<SysPalette> {
    None
}

#[cfg(windows)]
fn os_palette() -> Option<SysPalette> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetSysColor, COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT,
        COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT,
    };
    use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST};

    let mut hc = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        dwFlags: 0,
        lpszDefaultScheme: std::ptr::null_mut(),
    };
    // SAFETY: `hc` is a live `HIGHCONTRASTW` with `cbSize` set to its size, which is the
    // contract of `SPI_GETHIGHCONTRAST`; the call only writes inside it.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            &mut hc as *mut HIGHCONTRASTW as *mut std::ffi::c_void,
            0,
        )
    };
    if ok == 0 || hc.dwFlags & HCF_HIGHCONTRASTON == 0 {
        return None;
    }
    let colour = |index| {
        // SAFETY: `GetSysColor` takes an index and returns a COLORREF (0x00BBGGRR).
        let c = unsafe { GetSysColor(index) };
        [
            (c & 0xff) as u8,
            ((c >> 8) & 0xff) as u8,
            ((c >> 16) & 0xff) as u8,
        ]
    };
    Some(SysPalette {
        window: colour(COLOR_WINDOW),
        window_text: colour(COLOR_WINDOWTEXT),
        highlight: colour(COLOR_HIGHLIGHT),
        highlight_text: colour(COLOR_HIGHLIGHTTEXT),
        btn_face: colour(COLOR_BTNFACE),
        btn_text: colour(COLOR_BTNTEXT),
        gray_text: colour(COLOR_GRAYTEXT),
        hot_light: colour(COLOR_HOTLIGHT),
    })
}

/// Subclasses the window so `WM_SETTINGCHANGE` re-reads high contrast and repaints.
/// A no-op off Windows.
pub fn watch_window(window: &winit::window::Window) {
    #[cfg(windows)]
    watch_window_windows(window);
    #[cfg(not(windows))]
    let _ = window;
}

#[cfg(windows)]
fn watch_window_windows(window: &winit::window::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_SETTINGCHANGE;

    unsafe extern "system" fn proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        if msg == WM_SETTINGCHANGE {
            refresh();
            // SAFETY: `hwnd` is the window this procedure is installed on.
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        }
        // SAFETY: forwards the same message to the next procedure in the chain.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(w) = handle.as_raw() else {
        return;
    };
    let hwnd = w.hwnd.get() as HWND;
    // SAFETY: `hwnd` is this process's own window, on the thread that calls this; the
    // procedure has the `SUBCLASSPROC` signature and needs no reference data.
    unsafe { SetWindowSubclass(hwnd, Some(proc), 0x4843, 0) };
}
