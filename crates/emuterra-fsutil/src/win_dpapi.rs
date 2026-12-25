//! The Windows **data protection API** (DPAPI): `CryptProtectData` and
//! `CryptUnprotectData` in the current user's scope.
//!
//! # Why this module exists
//!
//! On Windows the master password is sealed with DPAPI: the blob can be opened
//! only by the same Windows user on the same machine (the user's DPAPI master
//! key), and only with the same **entropy**, which the caller derives from the
//! vault's own random salt — so a blob copied next to another vault does not
//! open.
//!
//! # Why the `unsafe` lives **here**
//!
//! For the same reason as [`crate::win_dacl`]: `emuterra-secrets` forbids
//! `unsafe` (AGENTS rule 5), a leaf crate would be one more package in the
//! shipped closure, and this crate already hand-declares its two Windows calls
//! against the system DLLs. `crypt32` is a system DLL like `advapi32`: nothing
//! enters `Cargo.toml`, `Cargo.lock` or any closure. The module carries the
//! crate's second targeted `#[allow(unsafe_code)]`, and
//! `tests/no_dependencies.rs` checks it the way it checks the DACL module: the
//! `cfg(windows)` gate, and a `// SAFETY:` comment above every block.
//!
//! # What the module promises about the plaintext
//!
//! The buffer DPAPI returns is allocated by the system (`LocalAlloc`); it is
//! copied into the caller's `Vec`, **overwritten with zeros** and then freed.
//! The caller owns the copy and is the one who wipes it (`emuterra-secrets`
//! does, through `zeroize`). No byte of either buffer is logged.

#![allow(unsafe_code)]
// block below carries its own `// SAFETY:` comment.

use std::ffi::c_void;
use std::io;

/// `CRYPTPROTECT_UI_FORBIDDEN`: never show a dialog — a prompt from DPAPI
/// would appear on whatever desktop the process runs on.
const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

/// `DATA_BLOB` from `wincrypt.h`.
#[repr(C)]
struct DataBlob {
    size: u32,
    data: *mut u8,
}

#[link(name = "crypt32")]
extern "system" {
    fn CryptProtectData(
        data_in: *const DataBlob,
        description: *const u16,
        entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
    fn CryptUnprotectData(
        data_in: *const DataBlob,
        description: *mut *mut u16,
        entropy: *const DataBlob,
        reserved: *mut c_void,
        prompt: *mut c_void,
        flags: u32,
        data_out: *mut DataBlob,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn LocalFree(handle: *mut c_void) -> *mut c_void;
}

/// A blob that **borrows** `bytes` as DPAPI's input. DPAPI does not write
/// through an input blob, so the `*mut` is only the C type's spelling.
fn input(bytes: &[u8]) -> io::Result<DataBlob> {
    let size = u32::try_from(bytes.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "the data is too large"))?;
    Ok(DataBlob {
        size,
        data: bytes.as_ptr().cast_mut(),
    })
}

/// Copies a system-allocated output blob into a `Vec`, wipes it when asked
/// and frees it.
fn take_output(blob: DataBlob, wipe: bool) -> Vec<u8> {
    if blob.data.is_null() {
        return Vec::new();
    }
    let len = blob.size as usize;
    // SAFETY: on success DPAPI sets `data` to a `LocalAlloc`ed buffer of
    // exactly `size` bytes that this function owns until `LocalFree`.
    let copy = unsafe { std::slice::from_raw_parts(blob.data, len) }.to_vec();
    if wipe {
        for i in 0..len {
            // SAFETY: `i < len`, inside the same owned buffer; a volatile write
            // so the wipe of a buffer about to be freed is not optimised away.
            unsafe { std::ptr::write_volatile(blob.data.add(i), 0) };
        }
    }
    // SAFETY: the buffer came from DPAPI's `LocalAlloc` and is freed once.
    unsafe { LocalFree(blob.data.cast()) };
    copy
}

/// Seals `plain` for the **current Windows user** on this machine, bound to
/// `entropy`. The result is opaque and may be stored on disk.
pub fn protect(plain: &[u8], entropy: &[u8]) -> io::Result<Vec<u8>> {
    let data_in = input(plain)?;
    let extra = input(entropy)?;
    let mut out = DataBlob {
        size: 0,
        data: std::ptr::null_mut(),
    };
    // SAFETY: both input blobs point at live slices for the length they state,
    // the description, reserved and prompt pointers are null (allowed), and
    // `out` is a valid place for DPAPI to write the allocated result.
    let ok = unsafe {
        CryptProtectData(
            &data_in,
            std::ptr::null(),
            &extra,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(take_output(out, false))
}

/// Opens a blob [`protect`] made. Fails for another user, another machine,
/// another `entropy` or a changed blob — DPAPI authenticates the blob.
pub fn unprotect(sealed: &[u8], entropy: &[u8]) -> io::Result<Vec<u8>> {
    let data_in = input(sealed)?;
    let extra = input(entropy)?;
    let mut out = DataBlob {
        size: 0,
        data: std::ptr::null_mut(),
    };
    // SAFETY: as in `protect`; the description out-pointer is null, which
    // DPAPI documents as "not wanted".
    let ok = unsafe {
        CryptUnprotectData(
            &data_in,
            std::ptr::null_mut(),
            &extra,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(take_output(out, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_value_opens_with_its_entropy_only() {
        let sealed = protect(b"fictional-master", b"entropy-a").expect("seal");
        assert!(!sealed.windows(16).any(|w| w == b"fictional-master"));
        assert_eq!(
            unprotect(&sealed, b"entropy-a").expect("open"),
            b"fictional-master"
        );
        assert!(unprotect(&sealed, b"entropy-b").is_err());
        let mut changed = sealed.clone();
        let last = changed.len() - 1;
        changed[last] ^= 0x55;
        assert!(unprotect(&changed, b"entropy-a").is_err());
    }
}
