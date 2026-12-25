//! The licence field.
//!
//! * `every_crate_carries_the_workspace_licence` — the workspace names the GPL and
//!   every crate inherits it.
//! * `every_crate_is_unpublishable` — every crate inherits `publish = false`.
//! * `the_licence_text_is_the_gpl` — `LICENSE` holds the text the field names.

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
fn every_crate_carries_the_workspace_licence() {
    let workspace = fs::read_to_string(root().join("Cargo.toml")).unwrap();
    assert!(
        workspace.contains("license = \"GPL-3.0-or-later\""),
        "the workspace does not name its licence"
    );
    for m in manifests() {
        let text = fs::read_to_string(&m).unwrap();
        assert!(
            text.lines().any(|l| l.trim() == "license.workspace = true"),
            "{} does not inherit the workspace's licence",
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
fn the_licence_text_is_the_gpl() {
    let text = fs::read_to_string(root().join("LICENSE")).expect("LICENSE exists");
    assert!(text.contains("GNU GENERAL PUBLIC LICENSE"));
    assert!(text.contains("Version 3, 29 June 2007"));
}
