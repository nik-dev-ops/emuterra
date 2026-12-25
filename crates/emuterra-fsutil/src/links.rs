//! Local destination paths that must not leave the folder the person chose.
//!
//! A folder sync, an SCP download and an SFTP folder download all join names
//! that came from a server under a local root. A symbolic link already in the
//! destination (or a Windows directory junction) would make the operating
//! system follow that name somewhere else, so every existing component below
//! the root is checked with `symlink_metadata` before a directory is made or a
//! file is opened, and files are opened for writing without following a final
//! link.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Component, Path};

/// Windows' `FILE_ATTRIBUTE_REPARSE_POINT`.
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

/// Windows' `FILE_FLAG_OPEN_REPARSE_POINT`.
#[cfg(windows)]
const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

/// Unix `O_NOFOLLOW` for the platforms this program ships on.
#[cfg(all(unix, target_os = "linux"))]
const O_NOFOLLOW: i32 = 0o400_000;
#[cfg(all(
    unix,
    any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "dragonfly"
    )
))]
const O_NOFOLLOW: i32 = 0x0100;

/// Whether the metadata describes a symbolic link or a Windows reparse point
/// (a junction included).
fn is_link(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Refuses `path` when any existing component **below** `root` is a symbolic
/// link or a Windows reparse point.
///
/// `root` itself is not checked: it is the folder the person chose. A missing
/// component ends the check, because nothing below a missing directory can
/// exist yet.
pub fn check_no_link_below(root: &Path, path: &Path) -> io::Result<()> {
    let relative = path.strip_prefix(root).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "{} is not below the chosen folder {}",
                crate::display_path(path, None),
                crate::display_path(root, None)
            ),
        )
    })?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        match component {
            Component::CurDir => {}
            Component::Normal(part) => {
                current.push(part);
                match fs::symlink_metadata(&current) {
                    Ok(meta) if is_link(&meta) => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidInput,
                            format!(
                                "{} is a symbolic link or reparse point, and a download may not follow it out of {}",
                                crate::display_path(&current, None),
                                crate::display_path(root, None)
                            ),
                        ));
                    }
                    Ok(_) => {}
                    Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                    Err(error) => return Err(error),
                }
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "{} is not a plain path below {}",
                        crate::display_path(path, None),
                        crate::display_path(root, None)
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// Opens a file for writing without following a symbolic link in its final
/// component.
///
/// On Unix the open carries `O_NOFOLLOW`; on Windows it carries
/// `FILE_FLAG_OPEN_REPARSE_POINT` and the opened handle is refused when it
/// still reports `FILE_ATTRIBUTE_REPARSE_POINT`.
pub fn open_write_no_follow(path: &Path, create: bool, truncate: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(create).truncate(truncate);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt as _;
        let meta = file.metadata()?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "{} is a symbolic link or reparse point, and it may not be opened for writing",
                    crate::display_path(path, None)
                ),
            ));
        }
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::path::PathBuf;

    fn scratch(tag: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("emuterra-links-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[cfg(unix)]
    fn make_dir_link(target: &Path, link: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    #[cfg(unix)]
    fn make_file_link(target: &Path, link: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }

    #[cfg(windows)]
    fn make_dir_link(target: &Path, link: &Path) -> io::Result<()> {
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::other("mklink /J failed"))
        }
    }

    #[cfg(windows)]
    fn make_file_link(target: &Path, link: &Path) -> io::Result<()> {
        std::os::windows::fs::symlink_file(target, link)
    }

    #[test]
    fn a_symlink_directory_below_the_root_is_refused() {
        let d = scratch("dir-link");
        let root = d.join("root");
        let outside = d.join("outside");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        make_dir_link(&outside, &root.join("docs")).unwrap();

        let result = check_no_link_below(&root, &root.join("docs").join("file"));
        assert!(
            result.is_err(),
            "the directory link below the root must be refused"
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_symlink_final_component_is_refused() {
        let d = scratch("file-link");
        let root = d.join("root");
        fs::create_dir_all(&root).unwrap();
        let victim = d.join("victim");
        fs::write(&victim, b"untouched").unwrap();
        if make_file_link(&victim, &root.join("file")).is_err() {
            println!("skipped: this machine does not allow a symbolic link here");
            let _ = fs::remove_dir_all(&d);
            return;
        }

        assert!(
            check_no_link_below(&root, &root.join("file")).is_err(),
            "a link in the final component must be refused"
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_path_outside_the_root_is_refused() {
        let d = scratch("outside");
        let root = d.join("root");
        fs::create_dir_all(&root).unwrap();

        assert!(
            check_no_link_below(&root, &d.join("other").join("file")).is_err(),
            "a path that is not lexically below the root must be refused"
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_path_below_the_root_is_allowed() {
        let d = scratch("missing");
        let root = d.join("root");
        fs::create_dir_all(&root).unwrap();

        check_no_link_below(&root, &root.join("new").join("file")).unwrap();
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn open_for_write_no_follow_refuses_a_file_symlink() {
        let d = scratch("open-link");
        let victim = d.join("victim");
        fs::write(&victim, b"untouched").unwrap();
        let link = d.join("link");
        make_file_link(&victim, &link).unwrap();

        let result = open_write_no_follow(&link, true, true);
        assert!(result.is_err(), "a final file symlink must not be opened");
        assert_eq!(fs::read(&victim).unwrap(), b"untouched");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn open_for_write_no_follow_writes_a_regular_file() {
        let d = scratch("open-regular");
        let file = d.join("file");

        let mut opened = open_write_no_follow(&file, true, true).unwrap();
        opened.write_all(b"data").unwrap();
        drop(opened);
        assert_eq!(fs::read(&file).unwrap(), b"data");
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_below_the_root_is_refused() {
        let d = scratch("junction");
        let root = d.join("root");
        let outside = d.join("outside");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        make_dir_link(&outside, &root.join("docs")).unwrap();

        assert!(
            check_no_link_below(&root, &root.join("docs").join("file")).is_err(),
            "a Windows junction below the root must be refused"
        );
        assert!(
            check_no_link_below(&root, &root.join("docs")).is_err(),
            "a Windows junction as the final component must be refused too"
        );
        let _ = fs::remove_dir_all(&d);
    }
}
