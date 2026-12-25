//! The **layout file** — what it holds, what it never holds, and what happens
//! to a file that cannot be read.
//!
//! The claims are made on the **bytes**: a round trip that compares the file
//! on disk, a permission read with `metadata`, a broken file whose bytes are
//! looked for in the file it was set aside to.

use std::fs;
use std::path::{Path, PathBuf};

use emuterra_session::layout::{
    self, LayoutAxis, LayoutError, LayoutFile, NodeLayout, PaneOrigin, TabLayout, WindowLayout,
};
use emuterra_session::Paths;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/layout")
}

/// A directory of its own for every test, so no test can see another's file.
fn temp_dir(name: &str) -> PathBuf {
    kept_temp_dir(&format!("emuterra-layout-{name}-"))
}

thread_local! {
    /// Temporary directories that live as long as the test's own thread and are
    /// removed when it ends (so a run leaves nothing in the temp dir).
    static TEMP_KEEP: std::cell::RefCell<Vec<tempfile::TempDir>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// A temporary directory removed when the calling test's thread ends.
fn kept_temp_dir(prefix: &str) -> PathBuf {
    let dir = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("the temporary directory");
    let path = dir.path().to_path_buf();
    TEMP_KEEP.with(|k| k.borrow_mut().push(dir));
    path
}

/// The layout of the **fixture** — one window, two tabs, the first of them
/// split into a local shell and a host.
fn fixture_layout() -> LayoutFile {
    LayoutFile::new(vec![WindowLayout {
        tabs: vec![
            TabLayout {
                focused: 1,
                custom_title: None,
                color: None,
                tree: NodeLayout::split(
                    LayoutAxis::Vertical,
                    0.5,
                    NodeLayout::leaf("shell", PaneOrigin::local("bash")),
                    NodeLayout::leaf("web-1", PaneOrigin::host("web-1")),
                ),
            },
            TabLayout {
                focused: 0,
                custom_title: None,
                color: None,
                tree: NodeLayout::leaf("db-1", PaneOrigin::host("db-1")),
            },
        ],
    }])
}

#[test]
fn a_layout_round_trips_byte_for_byte() {
    let source = fixtures().join("v1.toml");
    let bytes = fs::read(&source).expect("the fixture");

    let dir = temp_dir("round-trip");
    let target = dir.join("layout.toml");
    let loaded = layout::load(&source)
        .expect("the fixture loads")
        .expect("a layout");
    layout::save(&target, &loaded).expect("the layout is written");

    let written = fs::read(&target).expect("the written file");
    assert_eq!(
        String::from_utf8_lossy(&written),
        String::from_utf8_lossy(&bytes),
        "the file that came back is not the file that went in"
    );
}

#[test]
fn a_tab_keeps_its_custom_title_and_colour_and_old_layouts_default_them() {
    let dir = temp_dir("tab-presentation");
    let path = dir.join("layout.toml");
    let mut layout = fixture_layout();
    layout.windows[0].tabs[0].custom_title = Some("Production shell".into());
    layout.windows[0].tabs[0].color = Some("blue".into());
    layout::save(&path, &layout).expect("the layout is written");
    let loaded = layout::load(&path)
        .expect("the layout reads")
        .expect("a layout");
    assert_eq!(
        loaded.windows[0].tabs[0].custom_title.as_deref(),
        Some("Production shell")
    );
    assert_eq!(loaded.windows[0].tabs[0].color.as_deref(), Some("blue"));

    let old = layout::load(&fixtures().join("v1.toml"))
        .expect("the original layout reads")
        .expect("a layout");
    assert_eq!(old.windows[0].tabs[0].custom_title, None);
    assert_eq!(old.windows[0].tabs[0].color, None);
}

#[test]
fn the_fixture_is_the_shape_the_spec_names() {
    let loaded = layout::load(&fixtures().join("v1.toml"))
        .expect("the fixture loads")
        .expect("a layout");
    assert_eq!(loaded.schema, layout::SCHEMA);
    assert_eq!(loaded.windows.len(), 1, "one window");
    let window = &loaded.windows[0];
    assert_eq!(window.tabs.len(), 2, "two tabs");
    assert_eq!(window.tabs[0].focused, 1);
    assert_eq!(
        window.tabs[0].tree.leaves().len(),
        2,
        "the first tab is split"
    );
    assert!(window.tabs[0].tree.leaves().iter().any(|leaf| matches!(
        leaf,
        NodeLayout::Leaf {
            origin: PaneOrigin::Host { .. },
            ..
        }
    )));
    assert!(loaded.notes.is_empty(), "the fixture needs no note");
}

#[test]
fn a_missing_file_is_no_layout() {
    let dir = temp_dir("missing");
    let path = dir.join("layout.toml");
    let answer = layout::load(&path).expect("a missing file is not a fault");
    assert!(
        answer.is_none(),
        "there is no layout, and that is not an error"
    );
}

#[test]
fn a_broken_layout_file_is_set_aside_and_named() {
    let dir = temp_dir("broken");
    let path = dir.join("layout.toml");
    let bytes = b"schema = 1\nwindows = [ { oops\n";
    fs::write(&path, bytes).expect("the broken file");

    let error = layout::load(&path).expect_err("a broken file is a fault");
    let LayoutError::Parse { path: new_path, .. } = &error else {
        panic!("the error is not a parse error: {error:?}");
    };
    assert_ne!(new_path, &path, "the file was not renamed");
    let name = new_path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert!(
        name.starts_with("layout.toml.bad-"),
        "the new name does not say what happened: {name}"
    );
    assert!(!path.exists(), "the broken file is still where it was");
    let kept = fs::read(new_path).expect("the set-aside file is there");
    assert_eq!(
        kept, bytes,
        "the bytes are not in the file it was set aside to"
    );
    let message = error.to_string();
    assert!(
        message.contains(&name),
        "the error does not name the new file: {message}"
    );
}

#[test]
fn a_broken_fixture_file_is_set_aside_too() {
    let dir = temp_dir("broken-fixture");
    let path = dir.join("layout.toml");
    let bytes = fs::read(fixtures().join("broken.toml")).expect("the fixture");
    fs::write(&path, &bytes).expect("the copy");

    let error = layout::load(&path).expect_err("the broken fixture is a fault");
    assert!(
        matches!(error, LayoutError::Parse { .. }),
        "the error is not a parse error: {error:?}"
    );
    let dir_entries: Vec<String> = fs::read_dir(&dir)
        .expect("the directory")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(dir_entries.len(), 1, "one file is left: {dir_entries:?}");
    assert!(
        dir_entries[0].starts_with("layout.toml.bad-"),
        "the file that is left is not the set-aside one: {dir_entries:?}"
    );
}

#[cfg(unix)]
#[test]
fn the_file_is_written_0600() {
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("mode");
    let path = dir.join("layout.toml");
    layout::save(&path, &fixture_layout()).expect("the layout is written");
    let mode = fs::metadata(&path)
        .expect("the metadata")
        .permissions()
        .mode();
    assert_eq!(
        mode & 0o777,
        0o600,
        "the layout file is not owner-only (mode {:o})",
        mode & 0o777
    );
}

#[test]
fn no_temporary_file_is_left_behind() {
    let dir = temp_dir("no-temp");
    let path = dir.join("layout.toml");
    layout::save(&path, &fixture_layout()).expect("the layout is written");
    let names: Vec<String> = fs::read_dir(&dir)
        .expect("the directory")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec!["layout.toml".to_string()],
        "the directory: {names:?}"
    );
}

#[test]
fn the_layout_file_holds_no_password() {
    let dir = temp_dir("no-secret");
    let path = dir.join("layout.toml");
    let file = LayoutFile::new(vec![WindowLayout {
        tabs: vec![
            TabLayout {
                focused: 0,
                custom_title: None,
                color: None,
                tree: NodeLayout::leaf(
                    "shell",
                    PaneOrigin::Local {
                        program: Some("bash".into()),
                    },
                ),
            },
            TabLayout {
                focused: 0,
                custom_title: None,
                color: None,
                tree: NodeLayout::leaf(
                    "web-1",
                    PaneOrigin::Host {
                        name: "web-1".into(),
                        port: Some(2222),
                        user: Some("operator".into()),
                    },
                ),
            },
        ],
    }]);
    layout::save(&path, &file).expect("the layout is written");
    let bytes = fs::read(&path).expect("the written file");
    let text = String::from_utf8_lossy(&bytes);
    for needle in ["password", "passphrase", "MARKER-SECRET-123", "secret"] {
        assert!(
            !text.to_lowercase().contains(&needle.to_lowercase()),
            "the layout file holds {needle:?}:\n{text}"
        );
    }
    // The marker of a secret that was typed into a pane's password panel
    // must not be in the file either — the pane's origin cannot carry it.
    assert!(
        !text.contains("MARKER-SECRET-123"),
        "the marker is in the file:\n{text}"
    );
}

#[test]
fn an_unknown_schema_is_refused_with_its_number() {
    let dir = temp_dir("schema");
    let path = dir.join("layout.toml");
    fs::write(&path, "schema = 99\n\n[[windows]]\ntabs = []\n").expect("the file");

    let error = layout::load(&path).expect_err("another schema is a fault");
    let LayoutError::Schema { found, .. } = &error else {
        panic!("the error is not a schema error: {error:?}");
    };
    assert_eq!(*found, 99, "the number of the schema is not in the error");
    let message = error.to_string();
    assert!(
        message.contains("99"),
        "the message does not name the schema: {message}"
    );
    assert!(
        path.exists(),
        "a file of another schema is refused, not thrown away"
    );
}

#[test]
fn a_ratio_outside_zero_one_is_clamped_with_a_note() {
    let dir = temp_dir("ratio");
    let path = dir.join("layout.toml");
    fs::write(
        &path,
        "schema = 1\n\n[[windows]]\n\n[[windows.tabs]]\nfocused = 0\n\n\
         [windows.tabs.tree.split]\naxis = \"vertical\"\nratio = 1.5\n\n\
         [windows.tabs.tree.split.a.leaf]\ntitle = \"a\"\n\n\
         [windows.tabs.tree.split.a.leaf.origin.local]\nprogram = \"bash\"\n\n\
         [windows.tabs.tree.split.b.leaf]\ntitle = \"b\"\n\n\
         [windows.tabs.tree.split.b.leaf.origin.local]\nprogram = \"bash\"\n",
    )
    .expect("the file");

    let file = layout::load(&path)
        .expect("the file loads")
        .expect("there is a layout");
    assert_eq!(file.notes.len(), 1, "the clamp is noted: {:?}", file.notes);
    assert!(
        file.notes[0].contains("1.5"),
        "the note does not say what was changed: {}",
        file.notes[0]
    );
    match &file.windows[0].tabs[0].tree {
        NodeLayout::Split { ratio, .. } => assert_eq!(*ratio, 1.0, "the ratio is clamped"),
        other => panic!("the tree changed shape: {other:?}"),
    }
}

#[test]
fn the_layout_file_is_in_the_data_directory() {
    let paths = Paths {
        config: PathBuf::from("/c"),
        data: PathBuf::from("/d"),
        cache: PathBuf::from("/k"),
        portable_base: None,
    };
    assert_eq!(paths.layout_file(), PathBuf::from("/d/layout.toml"));
}

#[test]
fn a_saved_layout_is_read_back_as_it_was_written() {
    let dir = temp_dir("read-back");
    let path = dir.join("layout.toml");
    let file = fixture_layout();
    layout::save(&path, &file).expect("the layout is written");
    let loaded = layout::load(&path)
        .expect("the file loads")
        .expect("there is a layout");
    assert_eq!(loaded.windows, file.windows, "the windows changed");
    assert_eq!(loaded.schema, layout::SCHEMA);
}
