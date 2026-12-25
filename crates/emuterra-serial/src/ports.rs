//! The **ports** of a machine — what a person can open, and how the program
//! finds them.
//!
//! # The three rules of this module
//!
//! 1. **The enumeration is a pure function over a listing.** `enumerate_unix`
//!    takes the *facts* of the directory entries and `enumerate_windows` takes
//!    the values the registry gave; the platform code that reads `/dev` and
//!    the registry sits **behind** them. *A rule that can only be tested on
//!    the machine it runs on is a rule that is not tested* — and this
//!    repository's rule is that every platform call sits behind a seam.
//! 2. **`serial.ports` non-empty replaces the enumeration.** The person's own
//!    list is the answer; the enumeration is the default.
//! 3. **The name is the name.** `ttyUSB*` and `ttyACM*` are USB, `ttyS*` is a
//!    built-in port (and only when it has a backing device), and macOS's
//!    `cu.*` is a port of the machine. The kind is part of the answer, so the
//!    window can show a USB port differently from a built-in one.
//!
//! The **path** of a port is always the path it is **opened** by: `/dev/ttyUSB0`
//! on Unix, `\\.\COM3` on Windows — the `\\.\` prefix always, so `COM10` works
//! (`windows.rs` opens it).

use std::path::Path;

#[cfg(unix)]
use std::os::unix::fs::FileTypeExt;

use emuterra_session::settings::Settings;

/// What a port **is**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortKind {
    /// A USB device (`ttyUSB*`, `ttyACM*`, and macOS's `cu.usb*`).
    Usb,
    /// A port of the machine itself (`ttyS*` with a backing device, macOS's
    /// `cu.*`, and every `COM*` on Windows).
    Builtin,
    /// A port the person **named** in `serial.ports` — the person's own list
    /// replaces the enumeration, and a port of that list is a `Configured`
    /// one whatever the machine would have called it.
    Configured,
}

/// A port of this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    /// The name a person recognises: `ttyUSB0`, `COM3`.
    pub name: String,
    /// The path the port is **opened** by: `/dev/ttyUSB0`, `\\.\COM3`.
    pub path: String,
    /// What the port is.
    pub kind: PortKind,
}

/// What a directory entry **is**, as far as the enumeration is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// A character device — a port, a terminal, a null device.
    CharDevice,
    /// Anything else: a directory, a regular file, a symlink to a file.
    Other,
}

/// The **facts** of one entry of a device directory.
///
/// The enumeration needs three facts and the platform code is the only thing
/// that can answer them — so the facts are what crosses the seam, and the
/// enumeration itself never touches the disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntryFacts {
    /// The name of the entry: `ttyUSB0`.
    pub name: String,
    /// Whether the entry is a character device.
    pub kind: EntryKind,
    /// Whether the entry has a **backing device** — a real port behind the
    /// node, as against a node the machine creates for a port that is not
    /// there.
    ///
    /// This is the fact that tells `ttyS1` (a port somebody has) from the
    /// `ttyS` nodes a kernel creates for ports nobody has.
    pub has_device: bool,
}

/// A **listing** of the ports of a machine, as the platform handed it over.
///
/// The enumeration of the two platforms is different — a directory on Unix, the
/// registry on Windows — and the rule of `serial.ports` (which replaces the
/// enumeration) is the same for both, so the listing is the one thing that
/// differs and it is a value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Listing {
    /// The entries of the device directory, with their facts.
    Unix(Vec<DirEntryFacts>),
    /// The values of `HARDWARE\DEVICEMAP\SERIALCOMM`: the name of the port and
    /// the device path the registry holds for it.
    Windows(Vec<(String, String)>),
    /// No listing at all — the platform has not been read yet.
    #[default]
    None,
}

/// The ports of a machine, from a listing of its device directory.
///
/// The rules:
///
/// * `ttyUSB*` and `ttyACM*` are **USB** — and they are skipped when
///   `scan_usb` is off, because a person who turned the USB scan off asked
///   for the machine's own ports and not for the ones somebody plugged in;
/// * `ttyS*` is a **built-in** port, and only when it has a backing device —
///   the node alone is not a port;
/// * `cu.*` is macOS's port — `cu.usb*` is USB, the rest is built-in;
/// * everything else is not a port.
///
/// The list is **sorted by name**, so the same listing always gives the same
/// list.
pub fn enumerate_unix(entries: &[DirEntryFacts], scan_usb: bool) -> Vec<Port> {
    let mut ports: Vec<Port> = entries
        .iter()
        .filter(|entry| entry.kind == EntryKind::CharDevice)
        .filter_map(|entry| {
            let name = entry.name.as_str();
            let kind = if name.starts_with("ttyUSB") || name.starts_with("ttyACM") {
                if !scan_usb {
                    return None;
                }
                Some(PortKind::Usb)
            } else if is_builtin_tty(name) {
                if !entry.has_device {
                    return None;
                }
                Some(PortKind::Builtin)
            } else if let Some(rest) = name.strip_prefix("cu.") {
                if rest.is_empty() {
                    return None;
                }
                if rest.starts_with("usb") {
                    if !scan_usb {
                        return None;
                    }
                    Some(PortKind::Usb)
                } else {
                    Some(PortKind::Builtin)
                }
            } else {
                None
            };
            kind.map(|kind| Port {
                name: entry.name.clone(),
                path: format!("/dev/{name}"),
                kind,
            })
        })
        .collect();
    ports.sort_by(|a, b| a.name.cmp(&b.name));
    ports
}

/// Whether a name is one of the machine's own `ttyS*` ports.
///
/// The number matters: `ttyS` alone is not a port, and `ttySfoo` is not one
/// either — the kernel's own names are `ttyS0`…`ttyS31`.
fn is_builtin_tty(name: &str) -> bool {
    let Some(digits) = name.strip_prefix("ttyS") else {
        return false;
    };
    !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// The ports of a machine, from the values of `HARDWARE\DEVICEMAP\SERIALCOMM`.
///
/// The registry holds the name of every `COM` port the machine has (`COM1`,
/// `COM3`, …) and the device path behind it. The **name** is the answer a
/// person recognises and the **path** is the one the port is opened by — the
/// `\\.\` prefix always, so `COM10` works.
pub fn enumerate_windows(values: &[(String, String)]) -> Vec<Port> {
    let mut ports: Vec<Port> = values
        .iter()
        .filter(|(name, _)| !name.is_empty())
        .map(|(name, _)| Port {
            name: name.clone(),
            path: windows_device_path(name),
            kind: PortKind::Builtin,
        })
        .collect();
    ports.sort_by(|a, b| a.name.cmp(&b.name));
    ports
}

/// The path a `COM` port is opened by: `\\.\COM1`.
///
/// The `\\.\` prefix is **always** there — `COM10` is a device name, not a
/// file name, and without the prefix the system looks for a file called
/// `COM10` in the working directory.
pub fn windows_device_path(name: &str) -> String {
    format!(r"\\.\{name}")
}

/// The ports **the person named** in `serial.ports`.
///
/// The list is the person's own: an entry is a path as it is written
/// (`/dev/ttyUSB0`, `COM3`, `\\.\COM3`), and the name is the last part of it —
/// the part a person recognises.
pub fn configured_ports(settings: &Settings) -> Vec<Port> {
    settings
        .get_list("serial.ports")
        .unwrap_or_default()
        .into_iter()
        .filter(|entry| !entry.trim().is_empty())
        .map(|entry| {
            let trimmed = entry.trim().to_string();
            let name = Path::new(&trimmed)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| trimmed.clone());
            Port {
                name,
                path: trimmed,
                kind: PortKind::Configured,
            }
        })
        .collect()
}

/// The ports of this machine, as the program shows them.
///
/// **The rule is one rule for both platforms**: `serial.ports` non-empty
/// **replaces** the enumeration — the person's own list is the answer and the
/// enumeration is the default — and the enumeration itself is the pure
/// function over the listing.
pub fn list_ports(settings: &Settings, listing: &Listing) -> Vec<Port> {
    let configured = configured_ports(settings);
    if !configured.is_empty() {
        return configured;
    }
    let scan_usb = settings.bool_or_default("serial.scan_usb");
    match listing {
        Listing::Unix(entries) => enumerate_unix(entries, scan_usb),
        Listing::Windows(values) => enumerate_windows(values),
        Listing::None => Vec::new(),
    }
}

/// The listing of **this** machine's ports.
///
/// On Unix it reads the device directory and answers the facts of every entry
/// that could be a port; on Windows it reads the registry's
/// `HARDWARE\DEVICEMAP\SERIALCOMM` and answers its values.
///
/// The function is the **platform seam**: the enumeration never touches the
/// disk or the registry, and this is the one place that does.
pub fn platform_listing() -> Listing {
    #[cfg(unix)]
    {
        Listing::Unix(unix_device_entries())
    }
    #[cfg(windows)]
    {
        crate::windows::registry_listing()
    }
    #[cfg(not(any(unix, windows)))]
    {
        Listing::None
    }
}

/// The facts of the entries of the device directory that could be a port.
///
/// The three facts are the ones the enumeration needs: the name, whether the
/// entry is a character device, and whether it has a backing device.
#[cfg(unix)]
fn unix_device_entries() -> Vec<DirEntryFacts> {
    let Ok(entries) = std::fs::read_dir("/dev") else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !could_be_a_port(&name) {
                return None;
            }
            // `metadata` follows a symlink, which is what a device node in
            // `/dev` is allowed to be.
            let meta = std::fs::metadata(entry.path()).ok()?;
            let kind = if meta.file_type().is_char_device() {
                EntryKind::CharDevice
            } else {
                EntryKind::Other
            };
            Some(DirEntryFacts {
                has_device: has_backing_device(&name),
                name,
                kind,
            })
        })
        .collect()
}

/// Whether a name is one the enumeration could answer for.
#[cfg(unix)]
fn could_be_a_port(name: &str) -> bool {
    name.starts_with("ttyUSB")
        || name.starts_with("ttyACM")
        || name.starts_with("ttyS")
        || name.starts_with("cu.")
}

/// Whether a `ttyS*` node has a **backing device** behind it.
///
/// The node itself is not the fact: a kernel creates a `ttyS` node for every
/// serial port it knows of, and a machine whose fourth port is empty still
/// has the node. The device behind it is the fact, and on Linux the kernel
/// publishes it in `/sys` — the node's own directory holds a `device` link
/// exactly when a device is behind it.
///
/// On a Unix that has no `/sys` the answer is "yes" for a character device:
/// the enumeration is then the best answer the machine can give, and the
/// person can still name the port in `serial.ports`.
#[cfg(unix)]
fn has_backing_device(name: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        has_backing_device_in(Path::new("/sys/class/tty"), name)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = name;
        true
    }
}

/// [`has_backing_device`] over a `/sys/class/tty` directory the caller names
/// (the test's fake sysfs).
///
/// On Linux a `ttyS` node is real when its `device/driver` link exists (a
/// driver is bound) **and** the port's `type` is not `0` (`PORT_UNKNOWN`: the
/// 8250 driver registers 32 slots and probes none of them on a VM). A `type`
/// file that is missing or unreadable does not veto a port with a driver.
pub fn has_backing_device_in(sys_class_tty: &Path, name: &str) -> bool {
    let dir = sys_class_tty.join(name);
    if !dir.join("device").join("driver").exists() {
        return false;
    }
    match std::fs::read_to_string(dir.join("type")) {
        Ok(text) => text.trim().parse::<i64>().map(|t| t != 0).unwrap_or(true),
        Err(_) => true,
    }
}
