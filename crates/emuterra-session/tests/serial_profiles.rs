//! The **serial profiles** — `serial_profiles.toml`.
//!
//! The claims here are about **the file and the fallback**: a profile names a
//! device and the line it wants, a field it does not name comes from the
//! settings, a file that cannot be read is set aside rather than deleted, and
//! one name is one profile.

use std::path::{Path, PathBuf};

use emuterra_session::serial_profiles::{
    serial_profiles_file_beside, SerialProfile, SerialProfileError, SerialProfileStore, FILE_NAME,
    SCHEMA,
};
use emuterra_session::{Paths, Settings};

/// A store over a temporary directory, with an **explicit** settings path.
///
/// `SerialProfileStore::new` would read the real developer's `settings.toml`,
/// so the lock policy would depend on what the user has on the machine.
fn store(dir: &Path) -> SerialProfileStore {
    SerialProfileStore::with_settings(dir.join(FILE_NAME), dir.join("settings.toml"))
}

/// A profile of the file's own shape, with every line setting named.
fn switch() -> SerialProfile {
    SerialProfile {
        name: "switch-1".to_string(),
        port: "/dev/ttyUSB0".to_string(),
        baud: Some(9600),
        parity: Some("even".to_string()),
        data_bits: Some(7),
        stop_bits: Some(2),
        flow: Some("rts/cts".to_string()),
        passthrough: Default::default(),
    }
}

#[test]
fn a_profile_names_a_device_and_its_settings() {
    let dir = tempfile::tempdir().expect("the temporary directory is made");
    let store = store(dir.path());

    // A file that is not there is **no profiles**, and not a fault.
    assert!(
        store.profiles().unwrap().is_empty(),
        "a missing file means no profiles"
    );

    store.save_profile(switch()).unwrap();

    let profiles = store.profiles().unwrap();
    assert_eq!(profiles, vec![switch()], "the profile is read back");
    assert_eq!(
        store.profile("switch-1").unwrap(),
        Some(switch()),
        "it can be found by the name a person types"
    );

    // The file itself is a TOML document with the version mark and the
    // `[[profile]]` table — the same shape as `[[bookmark]]` and `[[tunnel]]`.
    let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert!(
        text.contains(&format!("schema = {SCHEMA}")),
        "the file carries the version mark: {text}"
    );
    assert!(
        text.contains("[[profile]]"),
        "the profiles are tables: {text}"
    );
    assert!(
        text.contains("name = \"switch-1\"") && text.contains("port = \"/dev/ttyUSB0\""),
        "the profile names a device: {text}"
    );
    assert!(
        text.contains("baud = 9600") && text.contains("parity = \"even\""),
        "the profile carries its line settings: {text}"
    );

    // And it can be taken away again; removing what is not there is not a
    // fault, because the file is the fact.
    store.remove_profile("switch-1").unwrap();
    assert!(store.profiles().unwrap().is_empty());
    store.remove_profile("switch-1").unwrap();
}

#[test]
fn an_absent_field_falls_back_to_the_setting() {
    let mut settings = Settings::default();
    settings.set("serial.baud", "9600").unwrap();
    settings.set("serial.parity", "even").unwrap();
    settings.set("serial.data_bits", "7").unwrap();
    settings.set("serial.stop_bits", "2").unwrap();
    settings.set("serial.flow_control", "xon/xoff").unwrap();

    // A profile that names the device and nothing else: every line setting is
    // the settings' own. An absent field is **not** zero.
    let bare = SerialProfile::new("ups-apc", "/dev/ttyS0");
    let line = bare.effective(&settings);
    assert_eq!(line.name, "ups-apc");
    assert_eq!(line.port, "/dev/ttyS0");
    assert_eq!(line.baud, 9600, "the baud is the setting's, not 0");
    assert_eq!(line.parity, "even");
    assert_eq!(line.data_bits, 7);
    assert_eq!(line.stop_bits, 2);
    assert_eq!(line.flow, "xon/xoff");

    // The schema's own defaults are the answer when the settings say nothing:
    // the module holds no copy of them.
    let defaults = Settings::default();
    let line = bare.effective(&defaults);
    assert_eq!(line.baud, 115200);
    assert_eq!(line.parity, "none");
    assert_eq!(line.data_bits, 8);
    assert_eq!(line.stop_bits, 1);
    assert_eq!(line.flow, "none");

    // A field the profile **does** name wins over the setting.
    let line = switch().effective(&defaults);
    assert_eq!(line.baud, 9600);
    assert_eq!(line.parity, "even");
    assert_eq!(line.data_bits, 7);
    assert_eq!(line.stop_bits, 2);
    assert_eq!(line.flow, "rts/cts");

    // A word the schema does not accept is treated as absent, and a number
    // outside the schema's range is clamped to it: a file written by hand
    // cannot open a line the schema has refused.
    let mut odd = SerialProfile::new("old-modem", "/dev/ttyS1");
    odd.baud = Some(0);
    odd.parity = Some("mark".to_string());
    odd.data_bits = Some(12);
    let line = odd.effective(&defaults);
    assert_eq!(line.baud, 50, "the schema's lower bound");
    assert_eq!(line.parity, "none", "an unknown word is the setting's");
    assert_eq!(line.data_bits, 8, "the schema's upper bound");
}

#[test]
fn a_file_that_does_not_parse_is_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path: PathBuf = dir.path().join(FILE_NAME);
    // The version mark is there, so the file is this build's — and then it
    // does not parse.
    std::fs::write(&path, "schema = 1\n\n[[profile]]\nname = \n").unwrap();

    let error = store(dir.path()).profiles().unwrap_err();
    let SerialProfileError::Parse { path, .. } = &error else {
        panic!("the fault is a parse fault, and it is {error}");
    };
    assert!(
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .contains(".bad-"),
        "the set-aside name says what it is: {}",
        path.display()
    );
    assert!(
        !dir.path().join(FILE_NAME).exists(),
        "the broken file is moved"
    );

    // The bytes are **not** deleted: they are in the file under the new name.
    let kept = std::fs::read_to_string(path).unwrap();
    assert!(
        kept.contains("[[profile]]"),
        "the set-aside file holds the bytes that were there: {kept}"
    );
}

#[test]
fn two_profiles_cannot_share_a_name() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());

    store
        .save_profile(SerialProfile::new("switch-1", "/dev/ttyUSB0"))
        .unwrap();

    // The same name again, with a different device: the profile is
    // **replaced** and never added beside the first one.
    let mut second = SerialProfile::new("switch-1", "/dev/ttyUSB1");
    second.baud = Some(9600);
    store.save_profile(second.clone()).unwrap();

    let profiles = store.profiles().unwrap();
    assert_eq!(profiles.len(), 1, "one name is one profile: {profiles:?}");
    assert_eq!(profiles[0], second, "the newer profile is the one kept");

    let text = std::fs::read_to_string(dir.path().join(FILE_NAME)).unwrap();
    assert_eq!(
        text.matches("[[profile]]").count(),
        1,
        "the file agrees: {text}"
    );
}

#[test]
fn the_file_is_written_owner_only() {
    let dir = tempfile::tempdir().unwrap();
    store(dir.path()).save_profile(switch()).unwrap();

    let path: PathBuf = dir.path().join(FILE_NAME);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "the profiles file is owner-only, and not {mode:o}"
        );
    }
    #[cfg(not(unix))]
    {
        // Windows has no Unix mode: the permissions of a file are the **ACL**
        // of its directory, and there is no `chmod` to read. The claim is
        // therefore **not checked on this platform**, and it is said here
        // rather than passed silently.
        eprintln!(
            "skipped: the owner-only mode is a Unix permission and this platform has no mode to read"
        );
        assert!(path.exists());
    }
}

#[test]
fn a_newer_schema_is_refused_with_its_number_and_left_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let path: PathBuf = dir.path().join(FILE_NAME);
    std::fs::write(
        &path,
        "schema = 9\n\n[[profile]]\nname = \"x\"\nport = \"COM1\"\n",
    )
    .unwrap();

    let error = store(dir.path()).profiles().unwrap_err();
    let SerialProfileError::Schema { found, .. } = &error else {
        panic!("the fault is a schema fault, and it is {error}");
    };
    assert_eq!(*found, 9);
    assert!(path.exists(), "a newer file is not touched");
    assert!(
        !dir.path().read_dir().unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".bad-")),
        "and it is not set aside either"
    );
}

#[test]
fn the_file_is_beside_the_bookmarks_it_was_given() {
    let here = Path::new("/somewhere/bookmarks.toml");
    assert_eq!(
        serial_profiles_file_beside(here),
        Path::new("/somewhere/serial_profiles.toml")
    );

    // And the program's own path is the same file in the configuration
    // directory, from the one place that answers.
    let paths = Paths::portable(Path::new("/opt/emuterra"));
    assert_eq!(
        paths.serial_profiles_file(),
        Path::new("/opt/emuterra/config/serial_profiles.toml")
    );
}

/// A profile for `COM3` and the detected `\\.\COM3` are one port: one row, the
/// profile's.
#[test]
fn a_windows_port_a_profile_names_is_listed_once() {
    let profile = |name: &str, port: &str| emuterra_session::serial_profiles::SerialProfile {
        name: name.to_string(),
        port: port.to_string(),
        ..Default::default()
    };
    let device = |name: &str| emuterra_session::hosts::SerialDevice {
        name: name.to_string(),
        path: format!(r"\\.\{name}"),
    };
    let rows = emuterra_session::hosts::serial_rows(
        &[profile("switch-1", "com3"), profile("router", r"\\.\COM4")],
        &[device("COM3"), device("COM4"), device("COM5")],
    );
    let labels: Vec<&str> = rows.iter().map(|row| row.label.as_str()).collect();
    assert_eq!(labels, ["switch-1", "router", "COM5"]);
}
