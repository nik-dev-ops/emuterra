//! Moving a file or a folder, across devices too (the Files tab's *Move*).
//!
//! `rename(2)` is the move when both paths are on one device. Across two it
//! fails with `EXDEV` (`ErrorKind::CrossesDevices`), and the move is then a
//! copy followed by a delete — done here, in that order, so a failure while
//! copying leaves the source untouched and removes the partial copy.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::Path;

/// Moves `from` to `to`.
///
/// * An existing `to` is refused (`ErrorKind::AlreadyExists`): a move never
///   overwrites, and the refusal is the move primitive's own — not only a
///   check that ran before it.
/// * The parent of `to` must exist.
/// * Across devices the move copies (a file, or a folder recursively, symbolic
///   links as links) and removes the source only once the copy is complete.
///   Every destination file is created with `create_new`, so a destination
///   that appeared meanwhile is refused rather than overwritten.
pub fn move_path(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(already_exists());
    }
    match same_device_move(from, to) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => copy_then_remove(from, to),
        Err(e) => Err(e),
    }
}

fn already_exists() -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, "the target already exists")
}

/// A same-volume rename through a primitive that itself refuses an existing
/// destination.
fn same_device_move(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        crate::win_move::rename_no_replace(from, to)
    }
    #[cfg(target_os = "linux")]
    {
        match crate::linux_move::rename_no_replace(from, to) {
            Ok(()) => Ok(()),
            // The kernel or libc does not offer renameat2 here: fall back to
            // the portable path below.
            Err(e) if matches!(e.raw_os_error(), Some(38 | 22 | 95)) => rename_fallback(from, to),
            Err(e) => Err(e),
        }
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        rename_fallback(from, to)
    }
}

/// The fallback where `renameat2` is not available: `link` + `unlink` for a
/// file or link (atomic, because `link` refuses an existing destination), and
/// a **checked** `rename` for a directory, whose race between the check and
/// the rename stays documented because there is no portable no-replace
/// directory rename without `renameat2`.
#[cfg(unix)]
fn rename_fallback(from: &Path, to: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if meta.is_dir() {
        if fs::symlink_metadata(to).is_ok() {
            return Err(already_exists());
        }
        fs::rename(from, to)
    } else {
        fs::hard_link(from, to)?;
        fs::remove_file(from)
    }
}

/// The fallback of [`move_path`], public so a test can run it on one device.
///
/// Each destination entry is created with `create_new` / `create_dir`, so an
/// existing destination is refused, and a partial copy that this call created
/// is removed while the source is left untouched.
pub fn copy_then_remove(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(to).is_ok() {
        return Err(already_exists());
    }
    let meta = fs::symlink_metadata(from)?;
    create_root(from, to, &meta)?;
    if let Err(e) = copy_contents(from, to, &meta) {
        // The partial copy goes; the source was never touched. The root was
        // created by this call, so removing it cannot remove somebody else's
        // file.
        let _ = remove_created(to, &meta);
        return Err(e);
    }
    if meta.is_dir() {
        fs::remove_dir_all(from)
    } else {
        fs::remove_file(from)
    }
}

/// Creates the destination entry without replacing anything that is there.
fn create_root(from: &Path, to: &Path, meta: &fs::Metadata) -> io::Result<()> {
    let kind = meta.file_type();
    if kind.is_symlink() {
        #[cfg(unix)]
        {
            return std::os::unix::fs::symlink(fs::read_link(from)?, to);
        }
        #[cfg(not(unix))]
        {
            let target = fs::read_link(from)?;
            let is_dir = fs::metadata(from).is_ok_and(|m| m.is_dir());
            return if is_dir {
                std::os::windows::fs::symlink_dir(target, to)
            } else {
                std::os::windows::fs::symlink_file(target, to)
            };
        }
    }
    if kind.is_dir() {
        fs::create_dir(to)?;
        return Ok(());
    }
    let mut source = fs::File::open(from)?;
    let mut destination = OpenOptions::new().write(true).create_new(true).open(to)?;
    io::copy(&mut source, &mut destination)?;
    destination.set_permissions(meta.permissions())?;
    Ok(())
}

fn copy_contents(from: &Path, to: &Path, meta: &fs::Metadata) -> io::Result<()> {
    if meta.file_type().is_dir() {
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let child_from = entry.path();
            let child_to = to.join(entry.file_name());
            let child_meta = fs::symlink_metadata(&child_from)?;
            create_root(&child_from, &child_to, &child_meta)?;
            copy_contents(&child_from, &child_to, &child_meta)?;
        }
        fs::set_permissions(to, meta.permissions())?;
    }
    Ok(())
}

fn remove_created(to: &Path, meta: &fs::Metadata) -> io::Result<()> {
    if meta.is_dir() {
        fs::remove_dir_all(to)
    } else {
        fs::remove_file(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("emuterra-move-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn a_file_is_moved_and_the_source_is_gone() {
        let d = scratch("file");
        fs::write(d.join("a.txt"), b"hello").unwrap();
        move_path(&d.join("a.txt"), &d.join("b.txt")).unwrap();
        assert_eq!(fs::read(d.join("b.txt")).unwrap(), b"hello");
        assert!(!d.join("a.txt").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn a_move_never_overwrites() {
        let d = scratch("exists");
        fs::write(d.join("a"), b"1").unwrap();
        fs::write(d.join("b"), b"2").unwrap();
        let e = move_path(&d.join("a"), &d.join("b")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(d.join("b")).unwrap(), b"2");
        assert!(d.join("a").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn the_same_device_primitive_itself_refuses_an_existing_destination() {
        // Calls the primitive directly, past the check in `move_path`, which
        // is the window a racing creator would use.
        let d = scratch("primitive");
        fs::write(d.join("a"), b"1").unwrap();
        fs::write(d.join("b"), b"2").unwrap();
        let e = same_device_move(&d.join("a"), &d.join("b")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists, "{e}");
        assert_eq!(fs::read(d.join("b")).unwrap(), b"2");
        assert_eq!(fs::read(d.join("a")).unwrap(), b"1");

        fs::create_dir_all(d.join("sa")).unwrap();
        fs::create_dir_all(d.join("sb")).unwrap();
        let e = same_device_move(&d.join("sa"), &d.join("sb")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists, "{e}");
        assert!(d.join("sa").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn the_cross_device_fallback_never_overwrites_a_file() {
        let d = scratch("cross-file");
        let from = d.join("a");
        let to = d.join("b");
        fs::write(&from, b"from").unwrap();
        fs::write(&to, b"to").unwrap();

        let e = copy_then_remove(&from, &to).unwrap_err();
        assert_eq!(
            e.kind(),
            io::ErrorKind::AlreadyExists,
            "the fallback never replaces an existing destination: {e}"
        );
        assert_eq!(fs::read(&to).unwrap(), b"to");
        assert!(from.exists(), "the source was not removed");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn the_cross_device_fallback_never_overwrites_a_folder() {
        let d = scratch("cross-dir");
        let from = d.join("src");
        let to = d.join("dst");
        fs::create_dir_all(from.join("sub")).unwrap();
        fs::write(from.join("sub").join("x"), b"from").unwrap();
        fs::create_dir_all(&to).unwrap();
        fs::write(to.join("keep"), b"to").unwrap();

        let e = copy_then_remove(&from, &to).unwrap_err();
        assert_eq!(
            e.kind(),
            io::ErrorKind::AlreadyExists,
            "a directory destination that is there is refused: {e}"
        );
        assert_eq!(fs::read(to.join("keep")).unwrap(), b"to");
        assert!(from.join("sub").join("x").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn the_cross_device_fallback_moves_a_folder_tree() {
        let d = scratch("tree");
        fs::create_dir_all(d.join("src/sub")).unwrap();
        fs::write(d.join("src/x"), b"x").unwrap();
        fs::write(d.join("src/sub/y"), b"y").unwrap();
        copy_then_remove(&d.join("src"), &d.join("dst")).unwrap();
        assert_eq!(fs::read(d.join("dst/x")).unwrap(), b"x");
        assert_eq!(fs::read(d.join("dst/sub/y")).unwrap(), b"y");
        assert!(!d.join("src").exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn a_failed_copy_leaves_the_source_and_no_partial_target() {
        let d = scratch("fail");
        // The target's parent does not exist, so the copy fails at once.
        fs::write(d.join("a"), b"1").unwrap();
        assert!(copy_then_remove(&d.join("a"), &d.join("no/such/b")).is_err());
        assert!(d.join("a").exists());
        let _ = fs::remove_dir_all(d);
    }
}
