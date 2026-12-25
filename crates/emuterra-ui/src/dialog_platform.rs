//! What a dialog window asks of the platform beyond winit.
//!
//! * the **work area** of the owner's monitor (the monitor minus the taskbar):
//!   `GetMonitorInfo`'s `rcWork` on Windows, the monitor's own rectangle
//!   elsewhere (X11 has no portable answer);
//! * the caption's **buttons**: winit can only grey a minimise button out, so a
//!   dialog clears `WS_MINIMIZEBOX` (and `WS_MAXIMIZEBOX` when it is fixed) and
//!   the caption shows no button for them at all.

use crate::dialog_window::Rect;

/// `WS_MAXIMIZEBOX`: the caption's maximise button.
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
/// `WS_MINIMIZEBOX`: the caption's minimise button.
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;

/// The window style of a dialog: no minimise button ever (an owned window
/// minimises with its owner), and no maximise button when it is fixed.
pub fn dialog_caption_style(style: u32, resizable: bool) -> u32 {
    let style = style & !WS_MINIMIZEBOX;
    if resizable {
        style | WS_MAXIMIZEBOX
    } else {
        style & !WS_MAXIMIZEBOX
    }
}

/// Clears the caption buttons a dialog does not have.
#[cfg(windows)]
pub fn apply_caption_style(window: &winit::window::Window, resizable: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_STYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    };
    let Some(hwnd) = crate::window::hwnd_of(window) else {
        return;
    };
    let hwnd = hwnd as windows_sys::Win32::Foundation::HWND;
    // SAFETY: `hwnd` is the live window handle winit gave this dialog, and the
    // calls only read and write that window's own style word and ask it to
    // redraw its frame.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let wanted = dialog_caption_style(style, resizable);
        if wanted != style {
            SetWindowLongPtrW(hwnd, GWL_STYLE, wanted as isize);
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

/// Other platforms have no caption styles to clear.
#[cfg(not(windows))]
pub fn apply_caption_style(_window: &winit::window::Window, _resizable: bool) {}

/// The work area of the monitor `window` is on, in physical screen pixels.
#[cfg(windows)]
pub fn work_area(window: &winit::window::Window) -> Option<Rect> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    let hwnd = crate::window::hwnd_of(window)? as windows_sys::Win32::Foundation::HWND;
    // SAFETY: `hwnd` is the live handle of `window`; `info` is a local
    // structure whose `cbSize` is set as the API requires, and it is only read
    // after the call reports success.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let r = info.rcWork;
        Some(Rect {
            x: r.left,
            y: r.top,
            w: (r.right - r.left).max(0) as u32,
            h: (r.bottom - r.top).max(0) as u32,
        })
    }
}

/// The monitor's own rectangle: there is no portable work area here.
#[cfg(not(windows))]
pub fn work_area(window: &winit::window::Window) -> Option<Rect> {
    let monitor = window.current_monitor()?;
    Some(Rect {
        x: monitor.position().x,
        y: monitor.position().y,
        w: monitor.size().width,
        h: monitor.size().height,
    })
}
