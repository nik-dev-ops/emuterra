//! The licence field.
//!
//! * `no_crate_says_mit_once_the_eula_is_adopted` — the workspace carries the EULA's
//!   licence reference and **no** manifest of ours still says `MIT`.
//! * `every_crate_is_unpublishable` — every crate inherits `publish = false`.
//! * `the_eula_is_a_marked_draft` — the file exists and says what it is.

use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn manifests() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(root().join("crates"))
        .expect("the crates directory is readable")
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("Cargo.toml"))
        .filter(|p| p.exists())
        .collect();
    v.sort();
    v
}

#[test]
fn no_crate_says_mit_once_the_eula_is_adopted() {
    let workspace = fs::read_to_string(root().join("Cargo.toml")).unwrap();
    assert!(
        workspace.contains("license = \"LicenseRef-Emuterra-EULA\""),
        "the workspace does not carry the EULA's licence reference"
    );
    for m in manifests() {
        let text = fs::read_to_string(&m).unwrap();
        assert!(
            !text
                .lines()
                .any(|l| l.trim_start().starts_with("license") && l.contains("MIT")),
            "{} still says MIT",
            m.display()
        );
    }
}

#[test]
fn every_crate_is_unpublishable() {
    let workspace = fs::read_to_string(root().join("Cargo.toml")).unwrap();
    assert!(workspace.lines().any(|l| l.trim() == "publish = false"));
    for m in manifests() {
        let text = fs::read_to_string(&m).unwrap();
        assert!(
            text.lines().any(|l| {
                let l = l.trim();
                l == "publish.workspace = true" || l == "publish = false"
            }),
            "{} can be published",
            m.display()
        );
    }
}

#[test]
fn the_eula_is_a_marked_draft() {
    let eula = fs::read_to_string(root().join("EULA.txt")).expect("EULA.txt exists");
    assert!(eula.starts_with("DRAFT — NOT LEGAL ADVICE"));
}
