//! The serial crate's own claims, as tests.
//!
//! Every test here is a **rule of the product**, written out by hand: the
//! settings that were set are the settings in force, the summary is the line a
//! person recognises, the enumeration finds the USB and the built-in ports,
//! the person's own list replaces the enumeration, and the **schema** refuses
//! nine data bits.
//!
//! The settings are read out of a **temporary directory** — every one of the
//! tests — so that no test of the developer's own machine touches a file of
//! theirs.

use emuterra_serial::{
    configured_ports, enumerate_unix, enumerate_windows, list_ports, DirEntryFacts, EntryKind,
    FlowControl, LineSettings, Listing, Parity, PortKind,
};
use emuterra_session::defaults::spec_for;
use emuterra_session::settings::Settings;

/// The settings of a file written into a temporary directory.
///
/// The directory lives as long as the `Settings` does, because the loader
/// reads the file **once** — the settings are the file's own contents, not a
/// view of the file.
fn settings_from(body: &str) -> Settings {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, body).expect("the settings file");
    Settings::load(&path).expect("the settings to load")
}

/// A listing of a device directory, written out by hand.
///
/// The names are the kernel's own (`ttyUSB0`, `ttyACM0`, `ttyS0`) and macOS's
/// (`cu.usbserial-EXAMPLE`); none of them is a name of a real machine of the
/// developer's.
fn unix_listing() -> Vec<DirEntryFacts> {
    vec![
        DirEntryFacts {
            name: "ttyUSB0".to_string(),
            kind: EntryKind::CharDevice,
            has_device: true,
        },
        DirEntryFacts {
            name: "ttyACM0".to_string(),
            kind: EntryKind::CharDevice,
            has_device: true,
        },
        DirEntryFacts {
            name: "ttyS0".to_string(),
            kind: EntryKind::CharDevice,
            has_device: true,
        },
        DirEntryFacts {
            // A `ttyS` node with **no** device behind it: a port nobody has.
            name: "ttyS1".to_string(),
            kind: EntryKind::CharDevice,
            has_device: false,
        },
        DirEntryFacts {
            name: "cu.usbserial-EXAMPLE".to_string(),
            kind: EntryKind::CharDevice,
            has_device: true,
        },
        DirEntryFacts {
            // A regular file is not a port, whatever it is called.
            name: "ttyUSB9".to_string(),
            kind: EntryKind::Other,
            has_device: false,
        },
    ]
}

#[test]
fn the_settings_are_the_ones_that_were_set() {
    let settings = settings_from(
        r#"
[serial]
baud = 9600
parity = "even"
data_bits = 7
stop_bits = 2
flow_control = "rts/cts"
"#,
    );
    let line = LineSettings::from_settings(&settings);
    assert_eq!(
        line,
        LineSettings {
            baud: 9600,
            parity: Parity::Even,
            data_bits: 7,
            stop_bits: 2,
            flow: FlowControl::RtsCts,
        }
    );
}

#[test]
fn the_summary_is_baud_bits_parity_stop() {
    let settings = settings_from("");
    let line = LineSettings::from_settings(&settings);
    assert_eq!(line.summary(), "115200 8N1");

    let settings = settings_from(
        r#"
[serial]
baud = 9600
parity = "odd"
data_bits = 7
stop_bits = 2
"#,
    );
    let line = LineSettings::from_settings(&settings);
    assert_eq!(line.summary(), "9600 7O2");
}

#[test]
fn a_unix_listing_finds_usb_and_builtin_ports() {
    let ports = enumerate_unix(&unix_listing(), true);

    let names: Vec<&str> = ports.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["cu.usbserial-EXAMPLE", "ttyACM0", "ttyS0", "ttyUSB0"]
    );

    let kind_of = |name: &str| {
        ports
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.kind)
            .expect("the port")
    };
    assert_eq!(kind_of("ttyUSB0"), PortKind::Usb);
    assert_eq!(kind_of("ttyACM0"), PortKind::Usb);
    assert_eq!(kind_of("ttyS0"), PortKind::Builtin);
    // macOS's `cu.usb*` is a USB device.
    assert_eq!(kind_of("cu.usbserial-EXAMPLE"), PortKind::Usb);

    // The path is the path the port is **opened** by.
    let path_of = |name: &str| {
        ports
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.path.clone())
            .expect("the port")
    };
    assert_eq!(path_of("ttyUSB0"), "/dev/ttyUSB0");
}

#[test]
fn scan_usb_off_skips_the_usb_ports() {
    let ports = enumerate_unix(&unix_listing(), false);
    let names: Vec<&str> = ports.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["ttyS0"]);
    assert_eq!(ports[0].kind, PortKind::Builtin);
}

#[test]
fn a_windows_listing_is_the_registry_values() {
    let values = vec![
        ("COM3".to_string(), "\\Device\\Serial0".to_string()),
        ("COM1".to_string(), "\\Device\\Serial1".to_string()),
    ];
    let ports = enumerate_windows(&values);

    let names: Vec<&str> = ports.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["COM1", "COM3"]);

    // The `\\.\` prefix is always there, so `COM10` is a device and not a file.
    let path_of = |name: &str| {
        ports
            .iter()
            .find(|p| p.name == name)
            .map(|p| p.path.clone())
            .expect("the port")
    };
    assert_eq!(path_of("COM1"), r"\\.\COM1");
    assert_eq!(path_of("COM3"), r"\\.\COM3");
    assert_eq!(ports[0].kind, PortKind::Builtin);
}

#[test]
fn the_ports_key_replaces_the_enumeration() {
    let settings = settings_from(
        r#"
[serial]
ports = ["/dev/ttyUSB0", "COM3"]
"#,
    );

    // The person's own list — and the enumeration is **not** consulted.
    let listing = Listing::Unix(unix_listing());
    let ports = list_ports(&settings, &listing);
    let names: Vec<&str> = ports.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["ttyUSB0", "COM3"]);
    assert!(ports.iter().all(|p| p.kind == PortKind::Configured));
    assert_eq!(ports[0].path, "/dev/ttyUSB0");

    // And the list on its own is the same answer.
    let configured = configured_ports(&settings);
    assert_eq!(configured, ports);
}

#[test]
fn nine_data_bits_are_refused_by_the_schema() {
    // The **schema** is the rule: nine data bits do not exist (`termios` has
    // `CS5`…`CS8` and a Windows `DCB.ByteSize` is 5…8).
    let spec = spec_for("serial.data_bits").expect("the key is in the schema");
    assert_eq!(spec.max, Some(8.0));

    // A file that asks for nine gets the schema's own answer, not a number the
    // crate invented.
    let settings = settings_from(
        r#"
[serial]
data_bits = 9
"#,
    );
    assert_eq!(settings.int_or_default("serial.data_bits"), 8);
    assert_eq!(LineSettings::from_settings(&settings).data_bits, 8);
}

#[test]
fn the_serial_crate_adds_no_package() {
    let manifest = std::fs::read_to_string(manifest_path()).expect("the crate's manifest");
    let lock = std::fs::read_to_string(lock_path()).expect("the workspace's lock file");

    let declared = dependency_names(&manifest);
    for name in &declared {
        if name.starts_with("emuterra-") {
            continue;
        }
        assert!(
            lock.contains(&format!("name = \"{name}\"")),
            "`{name}` is not in `Cargo.lock` yet, so this crate would add a package"
        );
    }

    // The crate itself is in the lock — it is a workspace member now.
    assert!(lock.contains("name = \"emuterra-serial\""));
}

/// The crate depends on **no SSH stack and no GUI**.
///
/// The rule is checked on the **dependency lines** of the real manifest, and
/// the comments are left alone: a check that could not tell a comment from a
/// dependency would send the author to delete the reason a decision was made.
#[test]
fn the_serial_crate_has_no_ssh_and_no_gui() {
    let manifest = std::fs::read_to_string(manifest_path()).expect("the crate's manifest");
    let declared = dependency_names(&manifest);

    for forbidden in [
        "emuterra-core",
        "emuterra-ui",
        "emuterra-termcore",
        "emuterra-termgpu",
        "emuterra-sshcore",
        "emuterra-secrets",
        "russh",
        "wgpu",
        "winit",
    ] {
        assert!(
            !declared.contains(&forbidden.to_string()),
            "the serial crate must not depend on `{forbidden}`"
        );
    }

    // And the one internal dependency it has is the schema.
    let internal: Vec<&String> = declared
        .iter()
        .filter(|name| name.starts_with("emuterra-"))
        .collect();
    assert_eq!(internal, vec!["emuterra-session"]);
}

/// The path of the crate's own manifest.
fn manifest_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")
}

/// The path of the workspace's lock file.
fn lock_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("Cargo.lock")
}

/// The names of the dependencies a manifest declares.
///
/// The **dependency lines** are the ones that live in a dependency section and
/// carry an `=`; a comment (`#`), a section header and a line of the
/// `[package]` table (`edition.workspace = true`) are not dependencies — and
/// the comments of a manifest are where the *reasons* live, so they are left
/// alone.
fn dependency_names(manifest: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_dependencies = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_dependencies = is_dependency_section(line);
            continue;
        }
        if !in_dependencies {
            continue;
        }
        let Some((name, _)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        names.push(name.trim_matches('"').to_string());
    }
    names
}

/// Whether a section header names a dependency table.
fn is_dependency_section(header: &str) -> bool {
    let header = header.trim_matches(|c| c == '[' || c == ']');
    header.ends_with("dependencies")
}

/// A fake `/sys/class/tty`: the 8250 driver's 32 `ttyS` slots on a VM, one real
/// port, and a USB one.
#[test]
fn a_ttys_slot_is_real_only_with_a_driver_and_a_known_port_type() {
    use emuterra_serial::ports::has_backing_device_in;
    let sys = tempfile::tempdir().expect("a fake sysfs");
    let make = |name: &str, driver: bool, kind: Option<&str>| {
        let dir = sys.path().join(name);
        std::fs::create_dir_all(dir.join("device")).unwrap();
        if driver {
            std::fs::create_dir_all(dir.join("device").join("driver")).unwrap();
        }
        if let Some(kind) = kind {
            std::fs::write(dir.join("type"), kind).unwrap();
        }
    };
    make("ttyS0", true, Some("4\n")); // a real 16550A
    make("ttyS1", true, Some("0\n")); // PORT_UNKNOWN: nothing probed
    make("ttyS2", false, Some("4\n")); // no driver bound
    make("ttyS3", true, None); // no type file: the driver counts
    make("ttyS4", true, Some("garbage\n")); // unreadable type: the driver counts
    assert!(has_backing_device_in(sys.path(), "ttyS0"));
    assert!(!has_backing_device_in(sys.path(), "ttyS1"));
    assert!(!has_backing_device_in(sys.path(), "ttyS2"));
    assert!(has_backing_device_in(sys.path(), "ttyS3"));
    assert!(has_backing_device_in(sys.path(), "ttyS4"));
    assert!(!has_backing_device_in(sys.path(), "ttyS31"), "no such node");
}
