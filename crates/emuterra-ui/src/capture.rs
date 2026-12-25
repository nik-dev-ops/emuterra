//! The **gallery capture**'s intermediate format: a binary PPM the standard
//! library can write.
//!
//! ## Why a PPM and not a PNG
//!
//! A picture of the window is a **capture** and not a product feature. The window
//! can read its own swapchain back ([`crate::window::Window::read_draws`]) and
//! gets RGBA; writing a PNG needs an encoder, and no encoder is linked into
//! `emuterra-gui` — the `image` crate in the tree **decodes** the pictures a
//! server sends and does not encode the pictures a capture takes. A PPM is a
//! header and three bytes a pixel, and `ci/ppm-to-png.py` turns it into the
//! committed PNG with the standard library, so the capture path adds no
//! dependency to any closure.
//!
//! ## Why the alpha is dropped
//!
//! The window is opaque: the swapchain clears to the theme's background and every
//! pixel the chrome does not paint is that colour. A PPM has no alpha channel to
//! write, so dropping it is the format's own statement and not a lossy choice —
//! and the PNG `ci/ppm-to-png.py` writes is RGB, which is the same thing.
//!
//! ## Why this is a module and not six lines in `app.rs`
//!
//! Because it has a claim of its own — a header a reader can check, the pixels in
//! the order they were read, a refused short buffer — and `app.rs` is the one
//! file in this crate with no test module of its own. A function with tests lives
//! where the tests can reach it.

use std::io::Write;

/// Writes `rgba` (row-major, four bytes a pixel) as a binary **PPM** (`P6`).
///
/// Returns an error rather than a short file when `rgba` holds fewer bytes than
/// `width * height * 4`: a picture with its last rows missing looks exactly like a
/// window that drew nothing there, which is the one thing a capture must not do.
// developer's own: proof report
pub fn write_ppm(
    path: &std::path::Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> std::io::Result<()> {
    let need = width as usize * height as usize * 4;
    if rgba.len() < need {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "the readback holds {} bytes and a {width}x{height} frame needs {need}",
                rgba.len()
            ),
        ));
    }
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    write!(out, "P6\n{width} {height}\n255\n")?;
    let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
    for px in rgba[..need].as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    out.write_all(&rgb)?;
    out.flush()
}

/// The three files of the **presented-capture handshake** (`--capture-readback`).
///
/// A row of acceptance evidence asks whether what is **on the screen** is what the
/// window drew. The window answers the second half (`read_draws`, the swapchain
/// readback the gallery's `--shot` writes) and the desktop compositor answers the
/// first; the two pictures are only comparable when they are pictures of the
/// **same frame**, and a driver that cannot speak to the window has no way to ask
/// for one. So the ask is a file and the answer is a file:
///
/// * the driver writes `request` with a number of its choosing — a **request id**,
///   because a file that merely exists is a request the window has already
///   answered and would answer again on every following frame;
/// * the window draws the next frame, reads **that** frame back, writes it as
///   `frame.ppm` and only then writes `answered` with the same id, so a reader
///   that sees a matching id is looking at a finished picture;
/// * the window does nothing on a frame whose request id it has already answered,
///   which is what keeps a capture run from re-reading the surface sixty times a
///   second.
///
/// The whole exchange is **four small files in a directory the caller named**, and
/// the window is never asked to open a port, a socket or a pipe: the capture flags
/// of this binary are files for the same reason `--capture-hits` is one.
pub const READBACK_REQUEST_FILE: &str = "request";
/// The frame the window read back, as a PPM ([`write_ppm`]).
pub const READBACK_FRAME_FILE: &str = "frame.ppm";
/// The id of the request this frame answers.
pub const READBACK_ANSWER_FILE: &str = "answered";

/// The request id in `dir`/[`READBACK_REQUEST_FILE`], or `None` when there is no
/// request there — no file, an empty file, or a file that is not a number.
///
/// A file that is not a number is read as **no request** rather than as an error:
/// the driver writes the id with a truncating create, and a window that exited on
/// a half-written request would exit on a race the driver cannot see.
pub fn read_readback_request(dir: &std::path::Path) -> Option<u64> {
    read_id(&dir.join(READBACK_REQUEST_FILE))
}

/// The id the window answered last, or `None` when it has answered nothing.
pub fn read_readback_answer(dir: &std::path::Path) -> Option<u64> {
    read_id(&dir.join(READBACK_ANSWER_FILE))
}

/// Whether `dir` holds a request this frame has to answer.
///
/// `Some(id)` for a request with no answer yet, and `None` both when nobody asked
/// and when the ask is the one this window already photographed — which is the
/// same answer for the window's purposes and the reason the id exists.
pub fn pending_readback_request(dir: &std::path::Path) -> Option<u64> {
    let asked = read_readback_request(dir)?;
    (read_readback_answer(dir) != Some(asked)).then_some(asked)
}

/// Writes the readback frame and then the id it answers, and returns the frame's
/// path.
///
/// The order is the protocol: `answered` is the last file to appear, so a driver
/// that reads a matching id never reads a half-written picture. A [`write_ppm`]
/// fault (a short readback) leaves the answer unwritten and the request standing,
/// which is the driver's own timeout and not a picture of nothing.
pub fn answer_readback_request(
    dir: &std::path::Path,
    id: u64,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> std::io::Result<std::path::PathBuf> {
    let frame = dir.join(READBACK_FRAME_FILE);
    write_ppm(&frame, width, height, rgba)?;
    std::fs::write(dir.join(READBACK_ANSWER_FILE), format!("{id}\n"))?;
    Ok(frame)
}

/// One decimal id, or `None`.
fn read_id(path: &std::path::Path) -> Option<u64> {
    let text = std::fs::read_to_string(path).ok()?;
    text.trim().parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pixel's four bytes, in the order the readback returns them.
    fn px(r: u8, g: u8, b: u8, a: u8) -> [u8; 4] {
        [r, g, b, a]
    }

    #[test]
    fn a_written_ppm_holds_its_header_and_rgb_pixels_in_order() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("shot.ppm");
        let pixels = [
            px(1, 2, 3, 255),
            px(4, 5, 6, 255),
            px(7, 8, 9, 0),
            px(10, 11, 12, 255),
        ]
        .concat();
        write_ppm(&path, 2, 2, &pixels).expect("the PPM is written");
        let bytes = std::fs::read(&path).expect("the PPM is readable");
        assert_eq!(
            &bytes[..11],
            b"P6\n2 2\n255\n",
            "the header is the size and the full range"
        );
        assert_eq!(
            &bytes[11..],
            &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12],
            "the pixels are RGB, row-major, and the alpha is not in the file"
        );
    }

    /// The handshake, end to end, with no device: a request is pending, an answer
    /// is not, and a **new** request is pending again.
    #[test]
    fn a_request_is_answered_once_and_a_new_request_is_pending_again() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let at = dir.path();
        assert_eq!(
            pending_readback_request(at),
            None,
            "an empty directory asks for nothing"
        );

        std::fs::write(at.join(READBACK_REQUEST_FILE), "7\n").expect("the request is written");
        assert_eq!(pending_readback_request(at), Some(7), "the ask is read");

        let pixels = [
            px(1, 2, 3, 255),
            px(4, 5, 6, 255),
            px(7, 8, 9, 255),
            px(10, 11, 12, 255),
        ];
        let frame =
            answer_readback_request(at, 7, 2, 2, &pixels.concat()).expect("the frame is written");
        assert_eq!(frame.file_name().expect("a name"), READBACK_FRAME_FILE);
        assert_eq!(
            pending_readback_request(at),
            None,
            "the same request is not answered twice"
        );

        std::fs::write(at.join(READBACK_REQUEST_FILE), "8\n").expect("the second request");
        assert_eq!(
            pending_readback_request(at),
            Some(8),
            "a new id is a new ask, whatever the old answer says"
        );
        // The picture on the way out is the PPM `write_ppm` writes and no other.
        answer_readback_request(at, 8, 2, 2, &pixels.concat()).expect("the second frame");
        let bytes = std::fs::read(at.join(READBACK_FRAME_FILE)).expect("the frame is readable");
        assert_eq!(&bytes[..11], b"P6\n2 2\n255\n", "the header is the size");
    }

    /// A request that cannot be answered — a readback shorter than the frame —
    /// leaves **no** answer behind, so the driver's ask stands and its timeout is
    /// honest about a frame that was never photographed.
    #[test]
    fn a_refused_frame_leaves_the_request_standing() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let at = dir.path();
        std::fs::write(at.join(READBACK_REQUEST_FILE), "3").expect("the request is written");
        let error = answer_readback_request(at, 3, 4, 4, &[0; 8]).expect_err("8 bytes is no frame");
        assert!(
            error.to_string().contains("64"),
            "the error names it: {error}"
        );
        assert_eq!(
            read_readback_answer(at),
            None,
            "nothing was answered, so nothing claims to be"
        );
        assert_eq!(
            pending_readback_request(at),
            Some(3),
            "the ask still stands"
        );
    }

    /// A half-written or nonsense request file is **no request**, not a fault: the
    /// driver writes it with a truncating create and the window reads it on a
    /// frame boundary, and the two can meet.
    #[test]
    fn a_request_that_is_not_a_number_asks_for_nothing() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let at = dir.path();
        for text in ["", "   \n", "not-a-number", "12x"] {
            std::fs::write(at.join(READBACK_REQUEST_FILE), text).expect("the file is written");
            assert_eq!(
                pending_readback_request(at),
                None,
                "`{text}` is not a request"
            );
        }
    }

    #[test]
    fn a_short_readback_is_refused_instead_of_writing_a_smaller_picture() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let path = dir.path().join("short.ppm");
        let error = write_ppm(&path, 3, 2, &[0; 20]).expect_err("20 bytes is not 3x2 RGBA");
        assert!(
            error.to_string().contains("24"),
            "the error names what was needed: {error}"
        );
        assert!(
            !path.exists() || std::fs::read(&path).map(|b| b.is_empty()).unwrap_or(false),
            "a refused capture leaves no half-written picture"
        );
    }
}
