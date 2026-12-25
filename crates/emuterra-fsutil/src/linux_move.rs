//! A same-volume rename on Linux that **never replaces** an existing
//! destination (`renameat2` with `RENAME_NOREPLACE`).
//!
//! The crate stays without dependencies, so the one system call is declared
//! here, under the crate's targeted `#[allow(unsafe_code)]`, with a
//! `// SAFETY:` comment on the call. `tests/no_dependencies.rs` checks the
//! gate and the comment.

#![allow(unsafe_code)]

use std::ffi::{c_int, c_uint, CString};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;

const AT_FDCWD: c_int = -100;
const RENAME_NOREPLACE: c_uint = 1;
const EEXIST: i32 = 17;
const EXDEV: i32 = 18;

extern "C" {
    fn renameat2(
        olddirfd: c_int,
        oldpath: *const std::ffi::c_char,
        newdirfd: c_int,
        newpath: *const std::ffi::c_char,
        flags: c_uint,
    ) -> c_int;
}

/// Renames `from` to `to`, failing with `AlreadyExists` if `to` is there.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    let from_c = CString::new(from.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a path holds a NUL byte"))?;
    let to_c = CString::new(to.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a path holds a NUL byte"))?;
    // SAFETY: both `CString`s are valid NUL-terminated byte strings that live
    // for the whole call; `renameat2` only reads them and keeps no pointer.
    let result = unsafe {
        renameat2(
            AT_FDCWD,
            from_c.as_ptr(),
            AT_FDCWD,
            to_c.as_ptr(),
            RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    Err(match error.raw_os_error() {
        Some(EEXIST) => io::Error::new(io::ErrorKind::AlreadyExists, "the target already exists"),
        Some(EXDEV) => io::Error::new(io::ErrorKind::CrossesDevices, error),
        _ => error,
    })
}
