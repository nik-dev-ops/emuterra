//! **Test hook (feature `test-hooks`, Windows):** delivers the scale-change
//! message to a dialog window so a driver can prove that the window follows a
//! DPI change on a machine whose private desktop is always 96 dpi.
//!
//! Windows refuses a `WM_DPICHANGED` that comes from another process (it
//! cannot be posted, and a cross-process send fails), so the driver cannot
//! send it. It writes the percentage into the file named by
//! `EMUTERRA_TEST_DPI_TRIGGER`; a thread of **this** process, started when a
//! dialog window opens, reads it and sends the window the same message the OS
//! sends when the window moves to a monitor of another scale: `wParam` = the
//! new DPI twice, `lParam` = a `RECT` of the size the OS would suggest. The
//! window's own handler (winit's, then `DialogWindow::scale_factor_changed`)
//! runs unchanged. Nothing here is compiled without the feature.

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsWindow, SendMessageTimeoutW, MINMAXINFO, WM_DPICHANGED, WM_GETMINMAXINFO,
};

/// The scale the window was last sent, in percent. A window starts at 100: the
/// private desktop is 96 dpi, so the step 200 -> 100 is the second of two
/// triggers and its suggested size is half the size the window has then.
static CURRENT_PERCENT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(100);

/// Starts the watcher thread for one window (a dialog window, or the main
/// window of the proof of a page); a no-op without the trigger variable.
pub fn watch(hwnd: isize) {
    watch_on(hwnd, "EMUTERRA_TEST_DPI_TRIGGER", false);
}

/// [`watch`] for the main window, which has its own trigger variable
/// (`EMUTERRA_TEST_DPI_TRIGGER_MAIN`): a dialog proof must not have its
/// trigger taken by the owner window.
pub fn watch_main(hwnd: isize) {
    watch_on(hwnd, "EMUTERRA_TEST_DPI_TRIGGER_MAIN", true);
}

/// `clamp`: the suggested rectangle is held inside the monitor, as the OS
/// does for a window it moves; a dialog window is left to its own code.
fn watch_on(hwnd: isize, variable: &str, clamp: bool) {
    let Some(path) = std::env::var_os(variable) else {
        return;
    };
    std::thread::spawn(move || {
        let hwnd = hwnd as HWND;
        // SAFETY: `IsWindow` accepts any handle value.
        while unsafe { IsWindow(hwnd) } != 0 {
            if let Ok(text) = std::fs::read_to_string(&path) {
                if let Ok(percent) = text.trim().parse::<i32>() {
                    let _ = std::fs::remove_file(&path);
                    let before = min_track(hwnd);
                    send(hwnd, percent, clamp);
                    CURRENT_PERCENT.store(percent, std::sync::atomic::Ordering::SeqCst);
                    let after = min_track(hwnd);
                    // What the window answers to "how small may I be", before and
                    // after: the driver reads it (the cross-process query is
                    // marshalled to nothing).
                    let mut report = path.clone();
                    report.push(".report");
                    let _ = std::fs::write(
                        report,
                        format!(
                            "min_before={}x{} min_after={}x{}\n",
                            before.0, before.1, after.0, after.1
                        ),
                    );
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    });
}

/// The client size the main window opens at (`EMUTERRA_TEST_MAIN_INNER`, `WxH`
/// in physical pixels), so a proof's natural reference is not resized from
/// outside. `None` without the variable or with a malformed one.
pub fn main_inner_size() -> Option<(u32, u32)> {
    let text = std::env::var("EMUTERRA_TEST_MAIN_INNER").ok()?;
    let (w, h) = text.trim().split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// The path of the frame stamp (`EMUTERRA_TEST_FRAME_STAMP`), read once.
fn stamp_path() -> Option<&'static std::path::PathBuf> {
    static PATH: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| std::env::var_os("EMUTERRA_TEST_FRAME_STAMP").map(Into::into))
        .as_ref()
}

/// Records that a frame of `width` x `height` pixels has been **presented**
/// (the platform's present call returned). The proof driver waits for the
/// stamp to equal the client size before it photographs a window that was just
/// resized, so it never captures a frame that is still the old size or only
/// partly painted. The file holds `WxH` and a running count; it is rewritten
/// only when the size changes. A no-op without the variable.
pub fn frame_presented(width: u32, height: u32) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST: AtomicU64 = AtomicU64::new(0);
    let Some(path) = stamp_path() else {
        return;
    };
    let key = (u64::from(width) << 32) | u64::from(height);
    if LAST.swap(key, Ordering::SeqCst) == key {
        return;
    }
    let _ = std::fs::write(path, format!("{width}x{height}\n"));
}

/// The smallest outer size the window itself says it accepts
/// (`WM_GETMINMAXINFO`, `ptMinTrackSize`).
fn min_track(hwnd: HWND) -> (i32, i32) {
    // SAFETY: `info` is plain data and outlives the synchronous send.
    let mut info: MINMAXINFO = unsafe { std::mem::zeroed() };
    let mut result = 0usize;
    // SAFETY: as above; the pointer is in this process.
    unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_GETMINMAXINFO,
            0,
            &mut info as *mut MINMAXINFO as isize,
            0,
            5_000,
            &mut result,
        );
    }
    (info.ptMinTrackSize.x, info.ptMinTrackSize.y)
}

fn send(hwnd: HWND, percent: i32, clamp: bool) {
    let dpi = (96 * percent / 100) as u32;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `rect` is a valid out-pointer for the call.
    if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
        return;
    }
    // What the OS suggests: the size the window has, scaled by new dpi / old dpi.
    let from = CURRENT_PERCENT
        .load(std::sync::atomic::Ordering::SeqCst)
        .max(1);
    let mut suggested = RECT {
        left: rect.left,
        top: rect.top,
        right: rect.left + (rect.right - rect.left) * percent / from,
        bottom: rect.top + (rect.bottom - rect.top) * percent / from,
    };
    if clamp {
        if let Some(work) = work_rect(hwnd) {
            let (w, h) = (
                (suggested.right - suggested.left).min(work.right - work.left),
                (suggested.bottom - suggested.top).min(work.bottom - work.top),
            );
            suggested.left = suggested.left.min(work.right - w).max(work.left);
            suggested.top = suggested.top.min(work.bottom - h).max(work.top);
            suggested.right = suggested.left + w;
            suggested.bottom = suggested.top + h;
        }
    }
    let mut result = 0usize;
    // SAFETY: `suggested` outlives the call, which is synchronous (the window
    // thread reads it before the send returns); the pointer is in this
    // process, as the receiver of WM_DPICHANGED expects.
    unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_DPICHANGED,
            (dpi | (dpi << 16)) as usize,
            &suggested as *const RECT as isize,
            0,
            10_000,
            &mut result,
        );
    }
}

/// The work area of the monitor the window is on.
fn work_rect(hwnd: HWND) -> Option<RECT> {
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    // SAFETY: `info` is a local structure whose `cbSize` is set as the API
    // requires, and it is read only after the call reports success.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        (GetMonitorInfoW(monitor, &mut info) != 0).then_some(info.rcWork)
    }
}
