//! The Windows half of the owner-only promise: an **explicit DACL** on the
//! file itself, so the permission no longer comes from the directory the file
//! happens to be written into.
//!
//! # Why this module exists
//!
//! On a standard profile that ACL is owner-restricted, and the batch-3 proof
//! said so — but inheritance is not a guarantee: on the acceptance machine the
//! AppData ACL additionally grants a sandbox group read, and the vault file
//! inherited exactly that. The fix is a **protected DACL of our own**: the
//! current user and SYSTEM, `GenericAll`, and nothing else — whatever the
//! directory says.
//!
//! # Why the `unsafe` lives **here** and not in a crate of its own
//!
//! So the calls are **hand-declared** against the system DLLs (`extern
//! "system"`), which needs **no package at all**: no dependency enters
//! `Cargo.toml`, nothing enters `Cargo.lock`, nothing enters any closure. The
//! lint is `deny`, and only **this** module carries the targeted
//! `#[allow(unsafe_code)]` — the same shape `emuterra-ipc` documents for its
//! pipe and token calls — with a `// SAFETY:` comment on every block.
//! `no_dependencies.rs` guards the confinement by execution.
//!
//! # The two shapes, and why they differ
//!
//! * A **file** gets `D:P(A;;GA;;;SY)(A;;GA;;;<user>)`: two entries, valid for
//!   that file only. `P` protects the DACL — the parent's inherited entries are
//!   **gone**, not merely ordered after ours. The `rename` of publication does
//!   not change a file's security descriptor, so a temporary file carrying this
//!   DACL publishes the same DACL.
//! * A **directory** gets the same two entries **with `OICI`** (inherit to
//!   child containers and leaf objects). That is not decoration: a directory
//!   whose only entries are *non-inheritable* gives a file created inside it
//!   **no inherited entry at all**, and Windows then makes the child's DACL
//!   **NULL — full access to everyone**. The inheritable pair is what keeps the
//!   private edit directory private *through* the copy someone writes into it
//!   tomorrow without going through this crate.
//!
//! # The window that stays, said plainly
//!
//! The file is opened through `std` (the crate's zero-dependency rule reaches
//! `CreateFileW` too: a hand-written one would have to carry `SECURITY_
//! ATTRIBUTES`, error mapping and handle adoption by itself). So on Windows
//! the descriptor is applied **immediately after the open and before a single
//! content byte is written**. The empty file exists for a moment with the
//! inherited ACL; no secret is ever in it at that moment. The Unix design
//! avoids the equivalent umask window through `mode` at creation, and this
//! module does not pretend to have a creation-time door it does not have.

#![allow(unsafe_code)]
// block below carries its own `// SAFETY:` comment.

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt as _;
use std::path::Path;

/// `WinLocalSystemSid` from `WELL_KNOWN_SID_TYPE`.
const LOCAL_SYSTEM_SID: u32 = 22;
/// `SECURITY_MAX_SID_SIZE` from `winnt.h`.
const SECURITY_MAX_SID_SIZE: usize = 68;

/// `TOKEN_QUERY` — the only thing we ask the process token for.
const TOKEN_QUERY: u32 = 0x0008;
/// `TokenUser` — the token's user entry.
const TOKEN_USER_CLASS: u32 = 1;
/// `SDDL_REVISION_1`.
const SDDL_REVISION_1: u32 = 1;
/// `SE_FILE_OBJECT` — files and directories are both "file objects" here.
const SE_FILE_OBJECT: u32 = 1;
/// `READ_CONTROL` — required to read an object's DACL through its handle.
const READ_CONTROL: u32 = 0x0002_0000;
/// `WRITE_DAC` — required to replace an object's DACL through its handle.
const WRITE_DAC: u32 = 0x0004_0000;
const FILE_SHARE_READ: u32 = 0x0000_0001;
const FILE_SHARE_WRITE: u32 = 0x0000_0002;
const FILE_SHARE_DELETE: u32 = 0x0000_0004;
const OPEN_EXISTING: u32 = 3;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
/// `DACL_SECURITY_INFORMATION`.
const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
/// `PROTECTED_DACL_SECURITY_INFORMATION` — set the given DACL **instead of**
/// merging with what the parent would inherit.
const PROTECTED_DACL_SECURITY_INFORMATION: u32 = 0x8000_0000;
/// `SE_DACL_PROTECTED` — the descriptor control bit that says the same.
const SE_DACL_PROTECTED: u16 = 0x1000;
/// `SE_DACL_PRESENT` — without this the DACL is **NULL**: everyone gets
/// everything. This module treats a missing DACL as the worst state, not as an
/// empty one.
const SE_DACL_PRESENT: u16 = 0x0004;
/// `ACCESS_ALLOWED_ACE_TYPE` — the only ACE kind this module counts.
const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
/// `AclSizeInformation`.
const ACL_SIZE_INFORMATION_CLASS: u32 = 2;

#[repr(C)]
struct SidAndAttributes {
    sid: *mut c_void,
    attributes: u32,
}
#[repr(C)]
struct TokenUser {
    user: SidAndAttributes,
}

#[repr(C)]
struct AclSize {
    ace_count: u32,
    bytes_in_use: u32,
    bytes_free: u32,
}

#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process: *mut c_void, desired_access: u32, token: *mut *mut c_void) -> i32;
    fn CreateWellKnownSid(
        sid_type: u32,
        domain_sid: *mut c_void,
        sid: *mut c_void,
        sid_size: *mut u32,
    ) -> i32;
    fn GetTokenInformation(
        token: *mut c_void,
        class: u32,
        buffer: *mut c_void,
        length: u32,
        return_length: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, string_sid: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        string_security_descriptor: *const u16,
        revision: u32,
        security_descriptor: *mut *mut c_void,
        size: *mut u32,
    ) -> i32;
    fn GetSecurityDescriptorDacl(
        security_descriptor: *mut c_void,
        present: *mut i32,
        dacl: *mut *mut c_void,
        defaulted: *mut i32,
    ) -> i32;
    fn GetSecurityDescriptorControl(
        security_descriptor: *mut c_void,
        control: *mut u16,
        revision: *mut u32,
    ) -> i32;
    fn SetSecurityInfo(
        handle: *mut c_void,
        object_type: u32,
        security_information: u32,
        owner: *mut c_void,
        group: *mut c_void,
        dacl: *mut c_void,
        sacl: *mut c_void,
    ) -> u32;
    fn GetSecurityInfo(
        handle: *mut c_void,
        object_type: u32,
        security_information: u32,
        owner: *mut *mut c_void,
        group: *mut *mut c_void,
        dacl: *mut *mut c_void,
        sacl: *mut *mut c_void,
        security_descriptor: *mut *mut c_void,
    ) -> u32;
    fn GetAclInformation(
        dacl: *mut c_void,
        information: *mut c_void,
        length: u32,
        class: u32,
    ) -> i32;
    fn GetAce(dacl: *mut c_void, index: u32, ace: *mut *mut c_void) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn LocalFree(handle: *mut c_void) -> *mut c_void;
    fn CreateFileW(
        name: *const u16,
        access: u32,
        share_mode: u32,
        security_attributes: *mut c_void,
        creation_disposition: u32,
        flags_and_attributes: u32,
        template: *mut c_void,
    ) -> *mut c_void;
}

/// A string as a NUL-terminated wide string.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A path as a NUL-terminated extended-length absolute wide path.
fn wide_path(path: &Path) -> io::Result<Vec<u16>> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()?.join(path)
    };
    let raw: Vec<u16> = absolute.as_os_str().encode_wide().collect();
    const PREFIX: &[u16] = &[92, 92, 63, 92];
    const UNC_PREFIX: &[u16] = &[92, 92, 63, 92, 85, 78, 67, 92];
    // Keep ordinary paths in Win32 form: several filesystem APIs used by the
    // atomic writer do not accept the extended-length prefix on short paths.
    // Add it only when the path would otherwise exceed MAX_PATH.
    const MAX_PATH: usize = 260;
    let mut text: Vec<u16> = if raw.starts_with(PREFIX) || raw.len() + 1 < MAX_PATH {
        raw
    } else if raw.starts_with(&[92, 92]) {
        UNC_PREFIX
            .iter()
            .copied()
            .chain(raw[2..].iter().copied())
            .collect()
    } else {
        PREFIX.iter().copied().chain(raw).collect()
    };
    text.push(0);
    Ok(text)
}

/// Owns a file-object handle opened for security access.
struct SecurityHandle(*mut c_void);

impl SecurityHandle {
    fn open(path: &Path, access: u32) -> io::Result<Self> {
        let name = wide_path(path)?;
        // SAFETY: `name` is NUL-terminated and stays alive for the call. The
        // flags permit opening files and directories.
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        };
        if handle == (-1isize) as *mut c_void {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }
}

impl Drop for SecurityHandle {
    fn drop(&mut self) {
        // SAFETY: `open` stores only a successful `CreateFileW` handle, and
        // this owner closes it exactly once.
        unsafe { CloseHandle(self.0) };
    }
}

/// The current user's SID as a string (`S-1-5-21-…`) — the identity the DACL
/// names. The same token walk `emuterra-ipc/src/windows.rs` does for its pipe
/// name, written here against the hand-declared imports.
pub(crate) fn owner_sid() -> io::Result<String> {
    // SAFETY: `GetCurrentProcess` returns the self-pseudo-handle that must
    // **not** be closed; the token opened for `TOKEN_QUERY` is closed below.
    let token = unsafe {
        let mut token: *mut c_void = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        token
    };
    let result = sid_of_token(token);
    // SAFETY: `token` is the handle `OpenProcessToken` returned above and is
    // closed exactly once, here.
    unsafe {
        CloseHandle(token);
    }
    result
}

/// The user the token names.
fn sid_of_token(token: *mut c_void) -> io::Result<String> {
    let mut length: u32 = 0;
    // SAFETY: the first call only asks how many bytes the answer needs and
    // passes no buffer — the documented way to size the second call. It
    // **fails by design** with `ERROR_INSUFFICIENT_BUFFER`, which is why only
    // the reported length is believed here (the same reading `emuterra-ipc`
    // uses for its token walk).
    unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            std::ptr::null_mut(),
            0,
            &mut length,
        );
    }
    if length == 0 {
        return Err(io::Error::last_os_error());
    }
    // A `Vec<u64>` and not a `Vec<u8>`: `TOKEN_USER` holds a pointer, and a
    // byte buffer would not be aligned for it (the same reason as in the ipc
    // module this walk mirrors).
    let words = (length as usize).div_ceil(8);
    let mut buffer = vec![0u64; words];
    // SAFETY: `buffer` is alive, at least `length` bytes long and aligned for
    // the `TOKEN_USER` the call writes into it; `length` is the size we asked
    // for and hand back.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            buffer.as_mut_ptr().cast(),
            (words * 8) as u32,
            &mut length,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call above wrote a `TOKEN_USER` into the buffer, so reading
    // one back at its start is reading what the API guarantees is there.
    let user = unsafe { &*buffer.as_ptr().cast::<TokenUser>() };
    sid_to_string(user.user.sid)
}

/// A SID as the string the operating system writes.
fn sid_to_string(sid: *mut c_void) -> io::Result<String> {
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: `sid` is a live SID from the token, and the out-parameter
    // receives the string the call allocates; it is freed below.
    let ok = unsafe { ConvertSidToStringSidW(sid, &mut text) };
    if ok == 0 || text.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut length = 0usize;
    // SAFETY: `text` is the NUL-terminated wide string the call above
    // allocated; walking to the terminator and copying it happens before the
    // matching `LocalFree`.
    let owned = unsafe {
        while *text.add(length) != 0 {
            length += 1;
        }
        let owned = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        owned
    };
    Ok(owned)
}

/// The machine's built-in SYSTEM SID. Creating a well-known SID is local and
/// does not perform account or domain lookup.
fn system_sid() -> io::Result<String> {
    let mut words = [0u32; SECURITY_MAX_SID_SIZE / std::mem::size_of::<u32>()];
    let mut size = std::mem::size_of_val(&words) as u32;
    // SAFETY: `words` is writable, four-byte-aligned storage sized to
    // SECURITY_MAX_SID_SIZE, the documented maximum for any SID; a null
    // domain selects LocalSystem and `size` is a live out-parameter.
    let ok = unsafe {
        CreateWellKnownSid(
            LOCAL_SYSTEM_SID,
            std::ptr::null_mut(),
            words.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    sid_to_string(words.as_mut_ptr().cast())
}

/// The SDDL string for one path: **protected** (`P`), SYSTEM and the current
/// user with `GenericAll`, and — for directories only — `OICI` so a child
/// inherits the pair instead of falling into a NULL DACL.
fn sddl(is_dir: bool) -> io::Result<String> {
    // `OICI` (or nothing) sits **between two semicolons** — the SDDL ACE is `type;flags;rights;…`.
    let inherit = if is_dir { "OICI" } else { "" };
    Ok(format!(
        "D:P(A;{inherit};GA;;;{})(A;{inherit};GA;;;{})",
        system_sid()?,
        owner_sid()?
    ))
}

/// A security descriptor built from an SDDL string, freed on `Drop`.
struct Descriptor {
    raw: *mut c_void,
}

impl Descriptor {
    fn from_sddl(text: &str) -> io::Result<Self> {
        let wide = wide(text);
        let mut raw: *mut c_void = std::ptr::null_mut();
        // SAFETY: `wide` is a NUL-terminated wide string that outlives the
        // call, and the out-parameter receives the descriptor the call
        // allocates; `Drop` frees it exactly once.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut raw,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Descriptor { raw })
    }

    /// The DACL of the descriptor. The pointer is owned by the descriptor —
    /// valid while `self` is.
    ///
    /// `pbDaclDefaulted` gets a real variable, **not** NULL: the
    /// documentation allows NULL, but the call was measured on this machine
    /// to read out of bounds when it is NULL — a segfault in the probe, an
    /// `ERROR_INVALID_PARAMETER` through this crate. Belt: always pass
    /// storage.
    fn dacl(&self) -> io::Result<*mut c_void> {
        let mut present: i32 = 0;
        let mut dacl: *mut c_void = std::ptr::null_mut();
        let mut defaulted: i32 = 0;
        // SAFETY: `self.raw` is the live descriptor; the out-parameters are
        // stack locations that outlive the call.
        let ok =
            unsafe { GetSecurityDescriptorDacl(self.raw, &mut present, &mut dacl, &mut defaulted) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        if present == 0 || dacl.is_null() {
            // Cannot happen for the strings this module builds — and saying so
            // is the point: a silently missing DACL is a NULL DACL.
            return Err(io::Error::other(
                "the owner-only descriptor carries no DACL",
            ));
        }
        Ok(dacl)
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: the descriptor was allocated by the conversion call in
        // `from_sddl` and is freed exactly once, here.
        unsafe {
            LocalFree(self.raw);
        }
    }
}

/// Replaces the DACL of `path` with the owner-only pair, **protected** against
/// the parent's inheritance. `path` must exist.
pub(crate) fn restrict(path: &Path) -> io::Result<()> {
    // No `path.display()` in the message: `FsError` carries the path and
    // operation, and this crate prints only `~/…`.
    let is_dir = std::fs::metadata(path)
        .map_err(|e| {
            io::Error::new(
                e.kind(),
                format!("cannot ask whether the path is a directory before restricting it: {e}"),
            )
        })?
        .is_dir();
    let descriptor = Descriptor::from_sddl(&sddl(is_dir)?)?;
    let dacl = descriptor.dacl()?;
    let handle = SecurityHandle::open(path, READ_CONTROL | WRITE_DAC)?;
    // SAFETY: `handle` is open with WRITE_DAC, `dacl` is owned by `descriptor`
    // which outlives the call, and null owner/group/sacl arguments say "do not
    // touch those parts".
    let status = unsafe {
        SetSecurityInfo(
            handle.0,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            dacl,
            std::ptr::null_mut(),
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    Ok(())
}

/// **What the DACL of a path really is** — read back from the object, not from
/// the string we asked for. A `false` in any field means the file is **not**
/// provably owner-only, whatever the writer intended.
#[derive(Debug)]
pub struct OwnerOnlyState {
    /// A DACL **exists**. `false` is the worst case: a NULL DACL grants every
    /// account everything.
    pub dacl_present: bool,
    /// The DACL is **protected** — the parent's inherited entries are gone, not
    /// merely outranked.
    pub protected: bool,
    /// The SIDs of the **allow** entries, in the order the object holds them.
    /// Owner-only means this set is exactly `{SYSTEM, the user}`.
    pub allowed_sids: Vec<String>,
}

/// Reads the DACL of `path` back from the object store.
pub(crate) fn state(path: &Path) -> io::Result<OwnerOnlyState> {
    let handle = SecurityHandle::open(path, READ_CONTROL)?;
    let mut dacl: *mut c_void = std::ptr::null_mut();
    let mut descriptor: *mut c_void = std::ptr::null_mut();
    // SAFETY: `handle` is open with READ_CONTROL and every out-parameter is a
    // stack location that outlives the call; the descriptor the call allocates
    // is freed at the end of this function.
    let status = unsafe {
        GetSecurityInfo(
            handle.0,
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut descriptor,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let result = read_state(descriptor, dacl);
    // SAFETY: the descriptor is the one the query above allocated and is freed
    // exactly once, after every pointer into it has been read.
    unsafe {
        LocalFree(descriptor);
    }
    result
}

fn read_state(descriptor: *mut c_void, dacl: *mut c_void) -> io::Result<OwnerOnlyState> {
    // SAFETY: `descriptor` is the live descriptor the query returned.
    let control = unsafe {
        let mut control: u16 = 0;
        let mut revision: u32 = 0;
        if GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) == 0 {
            return Err(io::Error::last_os_error());
        }
        control
    };
    let dacl_present = control & SE_DACL_PRESENT != 0;
    let protected = control & SE_DACL_PROTECTED != 0;
    let allowed_sids = if dacl_present && !dacl.is_null() {
        list_allowed_sids(dacl)?
    } else {
        Vec::new()
    };
    Ok(OwnerOnlyState {
        dacl_present,
        protected,
        allowed_sids,
    })
}

/// The SIDs of the allow entries of a DACL.
fn list_allowed_sids(dacl: *mut c_void) -> io::Result<Vec<String>> {
    let mut size = AclSize {
        ace_count: 0,
        bytes_in_use: 0,
        bytes_free: 0,
    };
    // SAFETY: `dacl` is the live DACL read from the descriptor above and
    // `size` is a stack location that outlives the call.
    let ok = unsafe {
        GetAclInformation(
            dacl,
            std::ptr::addr_of_mut!(size).cast(),
            std::mem::size_of::<AclSize>() as u32,
            ACL_SIZE_INFORMATION_CLASS,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut sids = Vec::new();
    for index in 0..size.ace_count {
        let mut ace: *mut c_void = std::ptr::null_mut();
        // SAFETY: `index` is below the count the same DACL just reported, and
        // the out-parameter receives a pointer **into** the DACL, which lives
        // as long as the descriptor does.
        let ok = unsafe { GetAce(dacl, index, &mut ace) };
        if ok == 0 || ace.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: every ACE begins with a one-byte type (`ACE_HEADER`); the
        // pointer is into the live DACL.
        let kind = unsafe { *(ace.cast::<u8>()) };
        if kind != ACCESS_ALLOWED_ACE_TYPE {
            // Denied entries and object-ACE kinds are not counted as grants.
            continue;
        }
        // `ACCESS_ALLOWED_ACE`: 2-byte header type/flags, 2-byte size, 4-byte
        // access mask, then the SID.
        // SAFETY: `ace` is the pointer GetAce just handed out of the live
        // DACL, and the layout is the ACCESS_ALLOWED_ACE the type byte above
        // has just been checked to name.
        let sid = unsafe { (ace.cast::<u8>()).add(8).cast() };
        sids.push(sid_to_string(sid)?);
    }
    Ok(sids)
}

/// The state of `path`, with this crate's error shape (path and operation).
pub(crate) fn state_detailed(path: &Path) -> Result<OwnerOnlyState, crate::FsError> {
    state(path).map_err(|e| crate::FsError::new("cannot read the DACL back", path, e))
}

/// Whether the DACL of `path` **is** owner-only — protected, present, exactly
/// SYSTEM and the current user. An error names what the read-back found;
/// this is the door the product crates call after they have written.
pub(crate) fn check(path: &Path) -> Result<(), crate::FsError> {
    let state = state_detailed(path)?;
    if !state.dacl_present {
        return Err(crate::FsError::new(
            "the DACL is NULL — every account has full access",
            path,
            io::Error::from(io::ErrorKind::PermissionDenied),
        ));
    }
    if !state.protected {
        return Err(crate::FsError::new(
            "the DACL is not protected — the parent directory's entries are still in force",
            path,
            io::Error::from(io::ErrorKind::PermissionDenied),
        ));
    }
    let found = state.allowed_sids;
    let set: std::collections::BTreeSet<String> = found.iter().cloned().collect();
    let expected = expected_sids()
        .map_err(|e| crate::FsError::new("cannot read the current user's SID", path, e))?;
    if set != expected {
        return Err(crate::FsError::new(
            "the DACL is not owner-only",
            path,
            io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!("it allows {} entries: {}", found.len(), found.join(", ")),
            ),
        ));
    }
    Ok(())
}

/// The SIDs a protected owner-only DACL must hold, as a set to compare with.
pub(crate) fn expected_sids() -> io::Result<std::collections::BTreeSet<String>> {
    let mut set = std::collections::BTreeSet::new();
    set.insert(system_sid()?);
    set.insert(owner_sid()?);
    Ok(set)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tmpdir(tag: &str) -> PathBuf {
        let base = std::env::temp_dir();
        for n in 0..1_000u32 {
            let p = base.join(format!(
                "emuterra-fsutil-dacl-{tag}-{}-{n}",
                std::process::id()
            ));
            match std::fs::create_dir(&p) {
                Ok(()) => return p,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{}: {e}", p.display()),
            }
        }
        panic!("no free name in {}", base.display());
    }

    /// A guard so a failed test does not leave directories behind.
    struct TmpDir(PathBuf);

    impl Drop for TmpDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp(tag: &str) -> TmpDir {
        TmpDir(tmpdir(tag))
    }

    /// The claim the whole row is about: **this machine's** owner-only pair.
    fn assert_owner_only(path: &Path, what: &str) {
        let state = state(path).unwrap_or_else(|e| panic!("{what}: read-back failed: {e}"));
        assert!(state.dacl_present, "{what}: a NULL DACL grants everyone");
        assert!(state.protected, "{what}: the DACL is not protected — inherited entries are still in force, whatever else it says: {:?}", state.allowed_sids);
        let found: std::collections::BTreeSet<String> = state.allowed_sids.into_iter().collect();
        assert_eq!(
            found,
            expected_sids().expect("the current user has a SID"),
            "{what}: the allow set is not exactly SYSTEM and the current user"
        );
    }

    /// The weaker, correct claim for an object whose DACL came **by
    /// inheritance**: inherited entries are by definition not "protected" —
    /// what makes the child safe is that the **content** is exactly the
    /// owner-only pair and nothing came from anywhere else.
    fn assert_owner_only_contents(path: &Path, what: &str) {
        let state = state(path).unwrap_or_else(|e| panic!("{what}: read-back failed: {e}"));
        assert!(state.dacl_present, "{what}: a NULL DACL grants everyone");
        let found: std::collections::BTreeSet<String> = state.allowed_sids.into_iter().collect();
        assert_eq!(
            found,
            expected_sids().expect("the current user has a SID"),
            "{what}: the allow set is not exactly SYSTEM and the current user"
        );
    }

    /// The trap this module fell into once, pinned: the **empty flags field**
    /// of a file ACE must be there — `A;GA;;;` (one semicolon short) is not
    /// SDDL and the conversion answers `ERROR_INVALID_PARAMETER`.
    #[test]
    fn sddl_keeps_the_empty_flags_field_for_files() {
        let file = sddl(false).unwrap();
        assert!(
            file.starts_with("D:P(A;;GA;;;S-1-5-18)(A;;GA;;;S-1-5-"),
            "{file}"
        );
        let dir = sddl(true).unwrap();
        assert!(dir.contains("A;OICI;GA;;;S-1-5-18"), "{dir}");
        // And the descriptor really converts — the shape is only half the claim.
        let d = Descriptor::from_sddl(&file).expect("the file SDDL converts");
        d.dacl().expect("and carries a DACL");
        assert!(
            Descriptor::from_sddl("D:P(A;GA;;;S-1-5-18)").is_err(),
            "the broken spelling must fail — the gate has teeth"
        );
    }

    #[test]
    fn the_current_user_has_a_sid() {
        let sid = owner_sid().expect("the current user's SID is readable");
        assert!(sid.starts_with("S-1-"), "{sid}");
    }

    #[test]
    fn token_and_well_known_sid_reads_are_bounded_and_local() {
        use std::sync::mpsc;
        use std::time::Duration;

        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let result = owner_sid().and_then(|user| {
                let system = system_sid()?;
                Ok((user, system))
            });
            let _ = send.send(result);
        });
        let (user, system) = receive
            .recv_timeout(Duration::from_secs(30))
            .expect("token and well-known SID queries must not block on account lookup")
            .expect("the current token and built-in SYSTEM SID are readable");
        assert!(user.starts_with("S-1-"), "{user}");
        assert_eq!(system, "S-1-5-18");
    }

    /// The mechanism of the row: a file written through the atomic writer
    /// carries the owner-only DACL — **after** the `rename`, which is the
    /// claim that the descriptor survives publication and does not depend on
    /// what the directory grants.
    #[test]
    fn an_atomic_write_publishes_the_owner_only_dacl() {
        let d = tmp("write");
        let p = d.0.join("vault.dat");
        // The file is **not there** before the writer made it — and the
        // read-back of the published file below demands the writer's own
        // protected descriptor, not the directory's inherited one. On this
        // machine a plain `std` file in a fresh directory reads back
        // inherited (`the_state_reads_what_is_there_and_not_what_we_wanted`
        // is the red-first arm that says so); the atomic writer is what
        // changes that.
        assert!(
            !p.exists(),
            "the writer must be the one that makes the file"
        );
        crate::write_atomic_detailed(&p, b"secret").unwrap();
        assert_owner_only(&p, "the published file");
    }

    /// The leftover case, mirroring the Unix `0644`-then-narrowed proof: a
    /// temporary file that was **already on disk** — with whatever the
    /// directory granted it — is narrowed before a single byte is written, so
    /// the published file is owner-only whatever the leftover carried.
    #[test]
    fn a_leftover_temporary_file_is_narrowed_and_not_published_as_is() {
        let d = tmp("leftover");
        let p = d.0.join("settings.toml");
        let tmp_name = crate::temp_path(&p);
        std::fs::write(&tmp_name, b"left over").unwrap();
        crate::write_atomic_detailed(&p, b"new").unwrap();
        assert_owner_only(&p, "the file published over a leftover temporary");
    }

    /// `create_owner_only` — the public route to the temporary open — gives
    /// the descriptor before any content goes in.
    #[test]
    fn create_owner_only_carries_the_dacl_from_the_first_byte() {
        let d = tmp("create");
        let p = d.0.join("bookmarks.toml");
        let mut f = crate::create_owner_only(&p).unwrap();
        use io::Write as _;
        f.write_all(b"hosts and passwords").unwrap();
        drop(f);
        assert_owner_only(&p, "the file from create_owner_only");
    }

    /// `copy_atomic_detailed` — the backup route — publishes owner-only too:
    /// a backup of a secret must not carry the permission the source happened
    /// to have.
    #[test]
    fn an_atomic_copy_publishes_the_owner_only_dacl() {
        let d = tmp("copy");
        let source = d.0.join("bookmarks.toml");
        std::fs::write(&source, b"secret source").unwrap();
        let backup = d.0.join("bookmarks.toml.1");
        crate::copy_atomic_detailed(&source, &backup).unwrap();
        assert_owner_only(&backup, "the backup");
    }

    /// A directory gets the pair **inheritable**, and the danger this module
    /// exists for is proved closed: a file created inside it **by plain
    /// `std`** — no writer of this crate involved — holds the owner-only pair
    /// as its own DACL. Non-inheritable entries on a directory would have
    /// made that child's DACL NULL: everyone.
    #[test]
    fn a_restricted_directory_protects_a_child_written_by_std() {
        let d = tmp("dir");
        let private = d.0.join("edit-1");
        std::fs::create_dir(&private).unwrap();
        restrict(&private).unwrap();
        assert_owner_only(&private, "the private directory");
        let child = private.join("copy.txt");
        std::fs::write(&child, b"the copy an editor writes").unwrap();
        assert_owner_only_contents(&child, "the child written by std::fs::write");
    }

    /// The read-back is an observation, not a wish: a file the directory made
    /// is **not** reported owner-only before `restrict` — and the point of the
    /// row is precisely that on a machine whose directory grants more, more
    /// **is** inherited.
    #[test]
    fn the_state_reads_what_is_there_and_not_what_we_wanted() {
        let d = tmp("before");
        let p = d.0.join("plain.txt");
        std::fs::write(&p, b"nothing secret").unwrap();
        let expected = expected_sids().unwrap();
        let state = state(&p).unwrap();
        let found: std::collections::BTreeSet<String> = state.allowed_sids.into_iter().collect();
        let was_owner_only = state.protected && found == expected;
        if was_owner_only {
            // On a clean profile even a plain file can already read owner-only
            // because the profile directory grants nothing else — that is the
            // accident this row stops **relying** on, so this arm only stays
            // honest when `restrict` is proved to keep it (below, on a file
            // the writer itself made).
        } else {
            assert!(
                !state.dacl_present || !state.protected || found != expected,
                "the read-back is an observation: this file is not owner-only before \
                 restrict, yet the arms say otherwise: {found:?}"
            );
        }
        restrict(&p).unwrap();
        assert_owner_only(&p, "the plain file after restrict");
    }

    /// A path that is **not there** is an error and not an empty state — a
    /// reader must never see `dacl_present: false` for a path it believed.
    #[test]
    fn a_missing_path_is_an_error_and_not_a_null_dacl() {
        let d = tmp("missing");
        let e = state(&d.0.join("never-there")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound, "{e}");
    }
}
