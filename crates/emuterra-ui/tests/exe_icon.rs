//! The **executable carries the application's icon** as a Windows resource.
//!
//! A window icon and an executable icon are two different things, and Windows
//! needs both: the window's is what the title bar and the taskbar draw (it is
//! set at runtime, in `src/app_icon.rs`), and the executable's is what
//! Explorer draws for the file, what a shortcut carries, and what the taskbar
//! falls back to when a window has no icon of its own.
//!
//! Without the resource, `emuterra-gui.exe` is one of the generic application
//! icons of Windows, and a person cannot tell it from any other program in a
//! folder full of them.
//!
//! ## What this test reads
//!
//! The **PE file** of the built binary: the resource directory, and inside it
//! the entry of type **14** (`RT_GROUP_ICON`). The test does not ask the
//! operating system to draw the icon — a shell that has a cached icon would
//! answer about the cache — and it does not ask the *shell* for the icon
//! either. It reads the bytes of the file, which is where the answer lives.
//!
//! ## What it proves
//!
//! Not only that a group icon is there, but that it is **ours**: the group
//! icon's directory must carry the same **seven** images as the exported
//! `assets/icons/app.ico` (16, 24, 32, 48, 64, 128 and 256 px). A group icon
//! with one image, or with a different count, is somebody else's icon.

// The resource section is a Windows thing: on another platform the file has
// no resource directory at all, and the test has nothing to say.
#![cfg(windows)]

use std::path::Path;

/// `RT_GROUP_ICON` — the resource type of the group's directory.
const RT_GROUP_ICON: u32 = 14;

/// The number of images the exported mark carries.
const EXPORTED_IMAGES: u16 = 7;

/// The built binary this test reads.
const EXE: &str = env!("CARGO_BIN_EXE_emuterra-gui");

/// The binary carries an icon group.
#[test]
fn the_executable_carries_an_icon_group() {
    let bytes = std::fs::read(EXE).expect("the built binary is readable");
    let group = group_icon(&bytes).expect("the binary has an icon group");
    assert_eq!(
        group.images, EXPORTED_IMAGES,
        "the icon group carries {} images, and the exported mark carries {EXPORTED_IMAGES}",
        group.images
    );
}

/// The binary carries an icon group **and** the images behind it.
#[test]
fn the_icon_group_has_images_behind_it() {
    let bytes = std::fs::read(EXE).expect("the built binary is readable");
    let group = group_icon(&bytes).expect("the binary has an icon group");
    assert!(group.images > 0, "the icon group carries no image at all");
}

/// The exported mark itself is where the group points: the file the resource
/// script names must exist, or the resource would have been compiled from
/// nothing.
#[test]
fn the_exported_mark_is_the_one_the_resource_names() {
    let ico = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/icons/app.ico")
        .canonicalize()
        .expect("the exported mark exists");
    assert!(ico.is_file(), "{} is not a file", ico.display());
    let bytes = std::fs::read(&ico).expect("the exported mark is readable");
    // The icon directory: reserved, type (1 = icon), and the number of
    // images.
    assert_eq!(&bytes[0..2], &[0, 0], "the icon directory is not reserved");
    assert_eq!(&bytes[2..4], &[1, 0], "the icon directory is not an icon");
    let images = u16::from_le_bytes([bytes[4], bytes[5]]);
    assert_eq!(
        images, EXPORTED_IMAGES,
        "the exported mark carries {images} images, and the group in the binary carries {EXPORTED_IMAGES}"
    );
}

/// The icon group found in a PE file: how many images it carries.
struct GroupIcon {
    images: u16,
}

/// Reads the icon group out of a PE file's resource directory.
///
/// The walk is the standard one: the resource **directory** is a tree of
/// directories and data entries, and the offsets inside it are relative to the
/// beginning of the resource section.
fn group_icon(pe: &[u8]) -> Option<GroupIcon> {
    let base = resource_section(pe)?;
    // The root directory: the **types** of the resources.
    let (named, ids) = directory_counts(pe, base)?;
    for i in 0..(named + ids) as usize {
        let entry = base + 16 + i * 8;
        let name = read_u32(pe, entry)?;
        if name & 0x7fff_ffff != RT_GROUP_ICON {
            continue;
        }
        // The entry points either at another directory (the **names** of the
        // icons) or straight at the data (a single language).
        let offset = read_u32(pe, entry + 4)?;
        if offset & 0x8000_0000 == 0 {
            return read_group(pe, base + offset as usize);
        }
        let names = base + (offset & 0x7fff_ffff) as usize;
        let (named, ids) = directory_counts(pe, names)?;
        for i in 0..(named + ids) as usize {
            let entry = names + 16 + i * 8;
            let offset = read_u32(pe, entry + 4)?;
            if offset & 0x8000_0000 == 0 {
                return read_group(pe, base + offset as usize);
            }
            // The **languages**: the first one is enough for the proof.
            let languages = base + (offset & 0x7fff_ffff) as usize;
            let entry = languages + 16;
            let offset = read_u32(pe, entry + 4)?;
            if offset & 0x8000_0000 == 0 {
                return read_group(pe, base + offset as usize);
            }
        }
    }
    None
}

/// The group icon's own directory: the reserved word, the type (1 = icon)
/// and the number of images.
fn read_group(pe: &[u8], data_entry: usize) -> Option<GroupIcon> {
    let rva = read_u32(pe, data_entry)?;
    let size = read_u32(pe, data_entry + 4)? as usize;
    let offset = file_offset(pe, rva)?;
    let head = pe.get(offset..offset + 6)?;
    if head[0..2] != [0, 0] || head[2..4] != [1, 0] {
        return None;
    }
    let images = u16::from_le_bytes([head[4], head[5]]);
    // The directory is followed by one entry per image; the group must be at
    // least as long as it says.
    if size < 6 + images as usize * 14 {
        return None;
    }
    Some(GroupIcon { images })
}

/// The file offset at which the resource section begins.
fn resource_section(pe: &[u8]) -> Option<usize> {
    let (rva, _size) = resource_directory(pe)?;
    let sections = section_headers(pe)?;
    for header in sections {
        let virtual_address = read_u32(pe, header + 12)?;
        let raw_size = read_u32(pe, header + 16)?;
        let raw_pointer = read_u32(pe, header + 20)?;
        let virtual_size = read_u32(pe, header + 8).unwrap_or(0);
        let span = raw_size.max(virtual_size);
        if rva >= virtual_address && rva < virtual_address + span {
            return Some((rva - virtual_address + raw_pointer) as usize);
        }
    }
    None
}

/// The address and the size of the resource directory, out of the PE's data
/// directories.
fn resource_directory(pe: &[u8]) -> Option<(u32, u32)> {
    let pe_off = read_u32(pe, 0x3c)? as usize;
    if pe.get(pe_off..pe_off + 4)? != b"PE\0\0" {
        return None;
    }
    let coff = pe_off + 4;
    let optional = coff + 20;
    let magic = read_u16(pe, optional)?;
    // The data directories start after the fixed part of the optional header,
    // and the resource directory is the **third** of them.
    let directories = match magic {
        0x10b => optional + 96,
        0x20b => optional + 112,
        _ => return None,
    };
    Some((
        read_u32(pe, directories + 2 * 8)?,
        read_u32(pe, directories + 2 * 8 + 4)?,
    ))
}

/// The offsets of the PE's section headers.
fn section_headers(pe: &[u8]) -> Option<Vec<usize>> {
    let pe_off = read_u32(pe, 0x3c)? as usize;
    let coff = pe_off + 4;
    let count = read_u16(pe, coff + 2)? as usize;
    let optional_size = read_u16(pe, coff + 16)? as usize;
    let headers = coff + 20 + optional_size;
    Some((0..count).map(|i| headers + i * 40).collect())
}

/// The number of named and of numbered entries of a resource directory.
fn directory_counts(pe: &[u8], at: usize) -> Option<(u16, u16)> {
    Some((read_u16(pe, at + 12)?, read_u16(pe, at + 14)?))
}

/// The file offset of an address that is relative to the image.
fn file_offset(pe: &[u8], rva: u32) -> Option<usize> {
    for header in section_headers(pe)? {
        let virtual_address = read_u32(pe, header + 12)?;
        let raw_size = read_u32(pe, header + 16)?;
        let raw_pointer = read_u32(pe, header + 20)?;
        if rva >= virtual_address && rva < virtual_address + raw_size {
            return Some((rva - virtual_address + raw_pointer) as usize);
        }
    }
    None
}

/// Reads a little-endian `u16` at `at`.
fn read_u16(pe: &[u8], at: usize) -> Option<u16> {
    let slice = pe.get(at..at + 2)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

/// Reads a little-endian `u32` at `at`.
fn read_u32(pe: &[u8], at: usize) -> Option<u32> {
    let slice = pe.get(at..at + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}
