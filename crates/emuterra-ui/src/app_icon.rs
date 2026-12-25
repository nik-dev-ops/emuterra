//! The **application's own icon**, for the window and the taskbar.
//!
//! `assets/icons/app.svg` is the shared mark: the same drawing the About panel
//! shows, the same one the installer puts on the desktop shortcut. It was
//! drawn, exported to `app.ico` and then **never used** — the window was
//! created without an icon, so Windows showed the generic one in the title bar,
//! in the taskbar and in the Alt-Tab list.
//!
//! ## Why the icon is rasterised here and not loaded from a file
//!
//! The window needs the icon **before** it exists, and a window attribute is
//! set at creation time. Reading `assets/icons/app.ico` from the disk would
//! need the file next to the executable, which is a second thing to install and
//! a second thing to lose; `include_bytes!` puts the mark **in the binary**,
//! and `resvg` — the rasteriser this crate already ships for the twenty
//! Fluent icons — turns it into pixels at the size the platform asks for.
//!
//! The 256 px rendering is what the Windows taskbar asks for (it scales down
//! for the small sizes), and the 32 px one is the title bar and the Alt-Tab
//! entry. Two rasterisations of one SVG are cheap: the work happens once, at
//! window creation, and the result is a few kilobytes of RGBA.
//!
//! ## Nothing here may panic
//!
//! An icon is decoration. A window that cannot draw its own mark must still
//! open — the alternative is a program that refuses to start because a
//! drawing failed to parse, which is a worse defect than a missing icon. Every
//! failure is therefore a `None`, and the caller simply asks for no icon.

use winit::window::Icon;

/// The application's own mark, in SVG.
///
/// This is the **same file** the About panel draws and the installer uses, so
/// there is one drawing and not three.
const APP_SVG: &[u8] = include_bytes!("../../../assets/icons/app.svg");

/// The window's icon at `size` pixels, or `None` when it cannot be made.
///
/// The size is in **physical** pixels, and it is the caller's choice: the
/// title bar wants 32 px, the Windows taskbar wants 256 px. A `None` means
/// "draw no icon", which every platform accepts — the window opens either way.
///
/// The pixels are **straight** (not premultiplied) RGBA, which is what
/// `Icon::from_rgba` and the Windows shell both expect.
pub fn window_icon(size: u32) -> Option<Icon> {
    let (width, rgba) = window_icon_rgba(size)?;
    match Icon::from_rgba(rgba, width, width) {
        Ok(icon) => Some(icon),
        Err(e) => {
            tracing::warn!("the application's icon at {size} px was refused: {e}");
            None
        }
    }
}

/// The window's icon as raw straight RGBA, for the tests and for anything
/// that needs the pixels rather than the platform icon.
///
/// The width is returned as well: it is `size` for every size that works, and
/// saying so in the return value keeps the caller from assuming.
pub fn window_icon_rgba(size: u32) -> Option<(u32, Vec<u8>)> {
    let image = match crate::icons::rasterize_bytes(APP_SVG, size, None) {
        Ok(image) => image,
        Err(e) => {
            // The reason goes to the log, once: an icon is not worth a window
            // that does not open, and a log line nobody reads is not a reason.
            tracing::warn!("the application's icon did not rasterise at {size} px: {e}");
            return None;
        }
    };
    Some((image.width, image.rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 32 px icon is the title bar's, and it must exist.
    #[test]
    fn a_thirty_two_pixel_icon_is_built() {
        assert!(window_icon(32).is_some());
    }

    /// The 256 px icon is the Windows taskbar's, and it must exist.
    #[test]
    fn a_two_hundred_and_fifty_six_pixel_icon_is_built() {
        assert!(window_icon(256).is_some());
    }

    /// The icon has **something** in it: a fully transparent buffer is an
    /// icon that is there and shows nothing, which is the defect this whole
    /// change is about.
    #[test]
    fn the_icon_has_visible_pixels() {
        let (width, rgba) = window_icon_rgba(32).expect("a 32 px icon");
        assert_eq!(width, 32);
        assert_eq!(rgba.len(), 32 * 32 * 4);
        assert!(
            rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0),
            "the 32 px icon is fully transparent"
        );
    }

    /// The pixels are **straight** RGBA, not premultiplied: a semi-transparent
    /// pixel of a premultiplied buffer carries its colour **scaled by the
    /// alpha**, which is what makes an icon look dimmed at every soft edge.
    ///
    /// The proof is a half-covered pixel of the mark's own colour: straight,
    /// it is (almost) the colour the drawing says; premultiplied, it is that
    /// colour times the alpha, and it is nowhere near any colour on the
    /// palette.
    #[test]
    fn the_pixels_are_not_premultiplied() {
        // The mark's own palette (`assets/icons/app.svg`).
        const PALETTE: &[(u8, u8, u8)] = &[
            (20, 37, 61),    // the outer plate
            (32, 59, 90),    // the inner plate
            (142, 213, 208), // the frame's stroke
            (242, 192, 120), // the prompt's stroke
            (242, 118, 107), // the dot
        ];
        let (_, rgba) = window_icon_rgba(64).expect("a 64 px icon");
        let half_covered = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0 && px[3] < 255)
            .count();
        assert!(
            half_covered > 0,
            "the 64 px icon has no half-covered pixel, so the proof is vacuous"
        );
        let straight = rgba.as_chunks::<4>().0.iter().any(|px| {
            if px[3] == 0 || px[3] == 255 {
                return false;
            }
            PALETTE.iter().any(|&(r, g, b)| {
                let d = (px[0] as i32 - r as i32)
                    .abs()
                    .max((px[1] as i32 - g as i32).abs())
                    .max(px[2] as i32 - b as i32);
                d <= 12
            })
        });
        assert!(
            straight,
            "every half-covered pixel is dimmed: the buffer is premultiplied"
        );
    }

    /// A size of nothing is refused rather than divided by.
    #[test]
    fn a_zero_size_is_refused() {
        assert!(window_icon(0).is_none());
    }
}
