//! The **command line program carries the application's icon** as a Windows
//! resource.
//!
//! Explorer draws the file's icon, and a file with no icon resource gets the
//! platform's generic one — so `emt.exe` in a folder of other programs is
//! one of them. The mark is the same one the window carries
//! (`crates/emuterra-ui/src/app_icon.rs`).
//!
//! The reader below is the same walk over the PE file's resource directory as
//! the window's own test (`crates/emuterra-ui/tests/exe_icon.rs`): the two
//! crates cannot share a test helper, because the command line must not
//! depend on the window.

// The resource section is a Windows thing: on another platform the file has
// no resource directory at all, and the test has nothing to say.
#![cfg(windows)]

/// `RT_GROUP_ICON` — the resource type of the group's directory.
const RT_GROUP_ICON: u32 = 14;

/// The number of images the exported mark carries.
const EXPORTED_IMAGES: u16 = 7;

/// The built binary this test reads.
const EXE: &str = env!("CARGO_BIN_EXE_emt");

/// The binary carries the application's icon group.
#[test]
fn the_executable_carries_an_icon_group() {
    let bytes = std::fs::read(EXE).expect("the built binary is readable");
    let images = group_icon_images(&bytes).expect("the binary has an icon group");
    assert_eq!(
        images, EXPORTED_IMAGES,
        "the icon group carries {images} images, and the exported mark carries {EXPORTED_IMAGES}"
    );
}

/// Reads the number of images of the icon group out of a PE file.
fn group_icon_images(pe: &[u8]) -> Option<u16> {
    let base = resource_section(pe)?;
    let (named, ids) = directory_counts(pe, base)?;
    for i in 0..(named + ids) as usize {
        let entry = base + 16 + i * 8;
        if read_u32(pe, entry)? & 0x7fff_ffff != RT_GROUP_ICON {
            continue;
        }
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
fn read_group(pe: &[u8], data_entry: usize) -> Option<u16> {
    let rva = read_u32(pe, data_entry)?;
    let size = read_u32(pe, data_entry + 4)? as usize;
    let offset = file_offset(pe, rva)?;
    let head = pe.get(offset..offset + 6)?;
    if head[0..2] != [0, 0] || head[2..4] != [1, 0] {
        return None;
    }
    let images = u16::from_le_bytes([head[4], head[5]]);
    if size < 6 + images as usize * 14 {
        return None;
    }
    Some(images)
}

/// The file offset at which the resource section begins.
fn resource_section(pe: &[u8]) -> Option<usize> {
    let (rva, _size) = resource_directory(pe)?;
    for header in section_headers(pe)? {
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
