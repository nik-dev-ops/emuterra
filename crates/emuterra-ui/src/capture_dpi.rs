//! The **display-scale capture**: the window told that its monitor changed.
//!
//! ## What this is
//!
//! Windows sends `WM_DPICHANGED` when a window moves between two monitors of
//! different scale. The message carries the **new** DPI and the rectangle
//! Windows suggests for the window at that DPI.
//!
//! ## Why the window sends it to itself
//!
//! `WM_DPICHANGED` carries a **pointer** to the suggested rectangle, and the
//! pointer belongs to the **sender's** address space: the message is not one
//! of the messages the system marshals between processes. A driver in another
//! process would have to hand the window a pointer into its own memory, and
//! the window would read four numbers from an address that means nothing
//! there. So the window posts the message **to itself** — the pointer is then
//! valid in the process that receives it, which is the only process that
//! reads it.
//!
//! ## The protocol
//!
//! Two files in a directory the caller named:
//!
//! * `request` — the DPI the caller wants (a number, written by the caller);
//! * `applied` — the DPI the window has applied (written by the window).
//!
//! The same shape as the presented-capture handshake
//! ([`crate::capture`]): the caller's ask is a file, the window's answer is a
//! file, and the window is never asked to open a port.
//!
//! ## What it is not
//!
//! It is a **capture flag and not a product one**. A person's window never
//! reads a file on a frame: the capture is armed by `--capture-dpi`, and a
//! window without it pays nothing.

use std::path::{Path, PathBuf};

/// The file the caller writes the wanted DPI into.
pub const DPI_REQUEST_FILE: &str = "request";
/// The file the window writes the DPI it has applied into.
pub const DPI_APPLIED_FILE: &str = "applied";

/// What the capture does with what it read on a tick.
///
/// The decision is a **function** and not a line in the tick, because a
/// decision that can be asked about is a decision that can be tested without
/// a display server — and this is the whole of the protocol's logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DpiAction {
    /// Nothing was asked for, or the ask is the one already answered.
    Nothing,
    /// The window is to post `WM_DPICHANGED` for this DPI.
    Post {
        /// The DPI the caller wants.
        dpi: u32,
    },
    /// The window has applied this DPI, and says so.
    Record {
        /// The DPI the window is drawing at.
        dpi: u32,
    },
}

/// The decision, from the four facts the tick has.
///
/// * `requested` — the DPI in the `request` file, if there is one;
/// * `posted` — the DPI the window has already posted for;
/// * `applied` — the DPI the window has already recorded;
/// * `scale` — the window's own scale factor right now.
pub fn decide(
    requested: Option<u32>,
    posted: Option<u32>,
    applied: Option<u32>,
    scale: f32,
) -> DpiAction {
    let Some(dpi) = requested else {
        return DpiAction::Nothing;
    };
    if posted != Some(dpi) {
        return DpiAction::Post { dpi };
    }
    // The window is at the DPI it was asked for: the scale the window holds
    // is the display's factor (96 dpi is 1.0), and the message is only
    // **handled** once the operating system has applied it.
    let at = (scale * 96.0).round() as u32;
    if at == dpi && applied != Some(dpi) {
        return DpiAction::Record { dpi };
    }
    DpiAction::Nothing
}

/// The window's own capture of the display's scale.
#[derive(Debug, Clone)]
pub struct DpiCapture {
    dir: PathBuf,
    posted: Option<u32>,
    applied: Option<u32>,
}

impl DpiCapture {
    /// The capture, for a directory the caller named.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            posted: None,
            applied: None,
        }
    }

    /// The file the caller writes the wanted DPI into.
    pub fn request_path(&self) -> PathBuf {
        self.dir.join(DPI_REQUEST_FILE)
    }

    /// The file the window writes the applied DPI into.
    pub fn applied_path(&self) -> PathBuf {
        self.dir.join(DPI_APPLIED_FILE)
    }

    /// The tick's half: read the ask, and do what it says.
    ///
    /// `hwnd` is the window's own handle and `scale` its scale factor. The
    /// capture does nothing without a window to ask — a headless test has no
    /// `HWND`, and a message to no window is not a smaller proof but no proof.
    pub fn poll(&mut self, hwnd: Option<isize>, scale: f32) {
        let requested = read_dpi(&self.request_path());
        match decide(requested, self.posted, self.applied, scale) {
            DpiAction::Nothing => {}
            DpiAction::Post { dpi } => {
                self.posted = Some(dpi);
                self.applied = None;
                let old = (scale * 96.0).round().max(1.0) as u32;
                let posted = post_dpi_changed(hwnd, dpi, old);
                self.trace(&format!(
                    "post dpi={dpi} old={old} hwnd={:?} posted={posted}",
                    hwnd
                ));
            }
            DpiAction::Record { dpi } => {
                self.applied = Some(dpi);
                let _ = std::fs::write(self.applied_path(), format!("{dpi}\n"));
                self.trace(&format!("record dpi={dpi}"));
            }
        }
    }

    /// A line in the capture's own trace, so a run that does not move says
    /// **what** it did.
    fn trace(&self, line: &str) {
        let path = self.dir.join("trace");
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| {
                use std::io::Write;
                writeln!(file, "{line}")
            });
    }
}

/// The DPI in a file, if the file holds one.
///
/// A file that is not there, is empty, or holds something else is **no
/// request** — the caller's write may land between the window's read and its
/// parse, and a window that treated a half-written file as a fault would
/// stop answering.
fn read_dpi(path: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(path).ok()?;
    let dpi = text.trim().parse::<u32>().ok()?;
    (48..=960).contains(&dpi).then_some(dpi)
}

/// Posts `WM_DPICHANGED` to the window itself, with the rectangle Windows
/// would suggest.
///
/// The rectangle is the window's own, scaled to the new DPI: the **same
/// place**, at the **new** size — which is what Windows suggests when a
/// window moves to a monitor of another scale. The rectangle is **leaked** on
/// purpose: the message carries a pointer to it, the message is handled
/// later, and a rectangle that were freed before the message was read would be
/// a rectangle of freed memory. A capture run sends a handful of them.
#[cfg(target_os = "windows")]
fn post_dpi_changed(hwnd: Option<isize>, new_dpi: u32, old_dpi: u32) -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowRect, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_DPICHANGED,
    };

    let Some(hwnd) = hwnd else {
        return false;
    };
    let hwnd = hwnd as HWND;
    let mut rect: RECT = unsafe { std::mem::zeroed() };
    // SAFETY: `GetWindowRect` writes the four numbers of the rectangle it is
    // given a pointer to, and the pointer is to a live, correctly aligned
    // `RECT` of this stack frame.
    if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
        return false;
    }
    let ratio = f64::from(new_dpi) / f64::from(old_dpi.max(1));
    let width = ((rect.right - rect.left) as f64 * ratio).round() as i32;
    let height = ((rect.bottom - rect.top) as f64 * ratio).round() as i32;
    let suggested = RECT {
        left: rect.left,
        top: rect.top,
        right: rect.left + width,
        bottom: rect.top + height,
    };
    // The rectangle has to **outlive** the message: it is behind a pointer
    // the window reads when the message is handled.
    let pointer = Box::into_raw(Box::new(suggested)) as *const RECT;
    // `MAKEDPI(x, y)`: the two halves of `wParam` are the horizontal and the
    // vertical DPI, and Windows sends the same number in both.
    let wparam = ((new_dpi as usize) << 16) | new_dpi as usize;
    // The message is **sent**, not posted: Windows sends `WM_DPICHANGED`
    // itself, and the operating system refuses to *post* a message that
    // carries a pointer ("the message can be used only with synchronous
    // operations"). Sending it means the window's own procedure runs the
    // message now, and the rectangle it reads is in this process's memory —
    // which is where the receiver reads it from.
    //
    // The **timeout** variant, because a window that does not answer must not
    // hold the window's own thread for ever; the return value is the
    // procedure's own, which is not an answer about the send.
    let mut answered: usize = 0;
    //
    // SAFETY: the window is this process's own window, the message's
    // rectangle is a pointer into this process's memory — which is where the
    // receiver reads it from — and the result is written into a live local.
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_DPICHANGED,
            wparam,
            pointer as isize,
            SMTO_ABORTIFHUNG,
            5000,
            &mut answered as *mut usize,
        ) != 0
    };
    if !ok {
        // The reason, so a run that does not move says **why**.
        let code = unsafe { GetLastError() };
        eprintln!("the WM_DPICHANGED for {new_dpi} dpi was refused; Win32={code}");
    }
    ok
}

/// The other platforms have no such message, and nothing to post.
#[cfg(not(target_os = "windows"))]
fn post_dpi_changed(_hwnd: Option<isize>, _new_dpi: u32, _old_dpi: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_asked_for_until_a_request_is_written() {
        assert_eq!(decide(None, None, None, 1.0), DpiAction::Nothing);
    }

    #[test]
    fn a_new_request_is_posted_once_and_recorded_when_the_window_is_at_it() {
        // The ask arrives: the window posts the message.
        assert_eq!(
            decide(Some(144), None, None, 1.0),
            DpiAction::Post { dpi: 144 }
        );
        // The message was posted and the window has not moved yet.
        assert_eq!(decide(Some(144), Some(144), None, 1.0), DpiAction::Nothing);
        // The window is at the new scale: the capture says so, once.
        assert_eq!(
            decide(Some(144), Some(144), None, 1.5),
            DpiAction::Record { dpi: 144 }
        );
        // And it does not say it twice.
        assert_eq!(
            decide(Some(144), Some(144), Some(144), 1.5),
            DpiAction::Nothing
        );
    }

    #[test]
    fn the_way_back_to_the_first_dpi_is_posted_again() {
        // 96 → 144 → 96: the second 96 is a **new** ask, not the first one
        // repeated, and a window that ignored it would stay at 144 forever.
        assert_eq!(
            decide(Some(96), Some(144), Some(144), 1.5),
            DpiAction::Post { dpi: 96 }
        );
        assert_eq!(
            decide(Some(96), Some(96), None, 1.0),
            DpiAction::Record { dpi: 96 }
        );
    }

    #[test]
    fn a_file_that_is_not_a_dpi_is_no_request() {
        let dir = std::env::temp_dir().join(format!("emuterra-dpi-capture-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the temporary directory");
        let path = dir.join(DPI_REQUEST_FILE);
        std::fs::write(&path, "not a dpi").expect("the file");
        assert_eq!(read_dpi(&path), None);
        std::fs::write(&path, "144\n").expect("the file");
        assert_eq!(read_dpi(&path), Some(144));
        // A DPI no display has is refused as well: the window would draw at
        // a scale no panel has.
        std::fs::write(&path, "7").expect("the file");
        assert_eq!(read_dpi(&path), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
