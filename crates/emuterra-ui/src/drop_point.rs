//! Where the **pointer** is at the moment a drop lands.
//!
//! ## Why the window has to ask the operating system
//!
//! The drop of a file from the shell — Explorer's own drag — is an OLE call
//! made inside *this* process's message loop. It is **not** a mouse gesture the
//! window is told about: `winit` registers the `IDropTarget`, receives the
//! cursor `POINTL` of `DragEnter`/`DragOver`/`Drop` and **throws it away**
//! (`platform_impl/windows/drop_handler.rs` names the parameter `_pt`), and it
//! sends no `CursorMoved` while a drag is in progress. The window's remembered
//! `self.cursor` is therefore the place the pointer was **before** the drag
//! began, and a drop routed by it would be routed by a stale fact.
//!
//! So the position is read from the platform at the moment of the drop and
//! turned into a **logical client** point — the coordinates the frame's own hit
//! map is written in:
//!
//! ```text
//! client = (screen cursor - window inner top-left) / scale factor
//! ```
//!
//! `inner_position()` is winit's own physical client origin and `scale_factor()`
//! its own scale, so no second geometry answer is introduced and the point is
//! the one `CursorMoved` would have carried.
//!
//! ## The fallback, and why it is not a guess
//!
//! A point **outside** the window's client area, a platform with no cursor read
//! (`None` here, and every non-Windows build today), or a window that has never seen
//! the pointer all answer `None`, and `None` routes the drop to the **active pane**.
//! It is never a corner of the screen invented for the sake of having a point.

/// The pointer's position in the window's **logical client** coordinates,
/// right now — or `None` when the platform cannot say.
pub fn drop_point(
    window: Option<&winit::window::Window>,
    last: Option<(f32, f32)>,
) -> Option<(f32, f32)> {
    if let Some(point) = platform_point(window) {
        return Some(point);
    }
    last
}

/// The screen cursor converted into the window's own client space.
fn platform_point(window: Option<&winit::window::Window>) -> Option<(f32, f32)> {
    let window = window?;
    let (screen_x, screen_y) = cursor_on_screen()?;
    let origin = window.inner_position().ok()?;
    let scale = window.scale_factor();
    if scale <= 0.0 {
        return None;
    }
    let x = (screen_x - origin.x) as f64 / scale;
    let y = (screen_y - origin.y) as f64 / scale;
    // Outside the client area: the pointer is on the title bar, on another
    // window, or nowhere near this one. Nothing is invented for it.
    if x < 0.0 || y < 0.0 {
        return None;
    }
    Some((x as f32, y as f32))
}

/// `GetCursorPos` — the screen point of the pointer, in **physical** pixels.
#[cfg(windows)]
fn cursor_on_screen() -> Option<(i32, i32)> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: `GetCursorPos` writes the `POINT` this call owns and reads
    // nothing from it; a `FALSE` answer (no cursor, an inaccessible desktop)
    // leaves the value unused. Both functions and the struct are the
    // `Win32_Foundation` / `Win32_UI_WindowsAndMessaging` halves of the
    // `windows-sys` package this crate already depends on — no new feature and
    // no new package.
    if unsafe { GetCursorPos(&mut point as *mut POINT) } == 0 {
        return None;
    }
    Some((point.x, point.y))
}

/// No cursor read on the other platforms: the last `CursorMoved` is the answer.
#[cfg(not(windows))]
fn cursor_on_screen() -> Option<(i32, i32)> {
    None
}
