//! A same-volume rename on Windows that **never replaces** an existing
//! destination (`MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`).
//!
//! The crate stays without dependencies, so the one system call is declared
//! here, under the crate's targeted `#[allow(unsafe_code)]`, with a
//! `// SAFETY:` comment on the call. `tests/no_dependencies.rs` checks the
//! gate and the comment.

#![allow(unsafe_code)]

use std::io;
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;

const ERROR_FILE_EXISTS: i32 = 80;
const ERROR_ALREADY_EXISTS: i32 = 183;
const ERROR_NOT_SAME_DEVICE: i32 = 17;

#[link(name = "kernel32")]
extern "system" {
    fn MoveFileExW(existing_file_name: *const u16, new_file_name: *const u16, flags: u32) -> i32;
}

/// Renames `from` to `to`, failing with `AlreadyExists` if `to` is there.
///
/// The flags are `0`: `MOVEFILE_REPLACE_EXISTING` is never passed, so the move
/// itself — not a check that ran before it — refuses to overwrite.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    let from_wide: Vec<u16> = from
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let to_wide: Vec<u16> = to
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: both wide buffers are NUL-terminated and live for the whole
    // call; `MoveFileExW` only reads them and does not keep the pointers.
    let moved = unsafe { MoveFileExW(from_wide.as_ptr(), to_wide.as_ptr(), 0) };
    if moved != 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    Err(match error.raw_os_error() {
        Some(ERROR_NOT_SAME_DEVICE) => io::Error::new(io::ErrorKind::CrossesDevices, error),
        Some(ERROR_FILE_EXISTS | ERROR_ALREADY_EXISTS) => {
            io::Error::new(io::ErrorKind::AlreadyExists, "the target already exists")
        }
        _ if error.kind() == io::ErrorKind::PermissionDenied
            && std::fs::symlink_metadata(to).is_ok() =>
        {
            io::Error::new(io::ErrorKind::AlreadyExists, "the target already exists")
        }
        _ => error,
    })
}
