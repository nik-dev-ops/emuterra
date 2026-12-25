//! The **session presets** — the store, the file and the rule the whole
//! feature rests on.
//!
//! ## The claim this file exists for
//!
//! **A preset changes new bookmarks only.** It is proved here on the
//! **bytes**: the `bookmarks.toml` file is read before the presets are written
//! and after, and the two reads must be equal. Not "the bookmarks are still
//! there" — the **file** is byte for byte the same, because the presets live
//! in their own file and the code that writes them never opens the bookmark
//! store.

use std::path::{Path, PathBuf};

use emuterra_session::bookmarks::{Bookmark, BookmarkStore};
use emuterra_session::presets::{capture, Preset, PresetStore};

/// A store of the presets, and the files beside it.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("the temporary directory is made"),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn presets(&self) -> PresetStore {
        PresetStore::with_settings(self.path("presets.toml"), self.path("settings.toml"))
    }

    fn bookmarks(&self) -> BookmarkStore {
        BookmarkStore::with_settings(self.path("bookmarks.toml"), self.path("settings.toml"))
    }

    /// An ssh config with two hosts.
    fn config(&self) -> PathBuf {
        let path = self.path("config");
        std::fs::write(
            &path,
            "# PROD\nHost web-1\n  HostName 192.0.2.10\n  User deploy\n  Port 2222\n\
             IdentityFile ~/.ssh/id_web\nHost db-1\n  HostName 192.0.2.11\n  User root\n",
        )
        .expect("the config is written");
        path
    }
}

/// The bytes of a file.
fn bytes(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|e| panic!("{} is read: {e}", path.display()))
}

// ---------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------

/// **A preset changes new bookmarks only.**
///
/// The claim is made on the **bytes** of `bookmarks.toml`, before and after
/// every operation the presets have: saving one, changing one, choosing one
/// as the default and removing it.
#[test]
fn a_preset_changes_new_bookmarks_only() {
    let f = Fixture::new();
    f.bookmarks()
        .upsert(Bookmark {
            name: "web".to_string(),
            hostname: "192.0.2.10".to_string(),
            ..Bookmark::default()
        })
        .expect("the bookmark is written");
    let before = bytes(&f.path("bookmarks.toml"));

    let presets = f.presets();
    presets
        .save_preset(Preset {
            name: "web".to_string(),
            auth_mode: Some("password".to_string()),
            auth_remember: Some(true),
            ..Preset::default()
        })
        .expect("the preset is saved");
    presets.set_default("web").expect("the default is set");
    presets
        .save_preset(Preset {
            name: "web".to_string(),
            auth_mode: Some("keyboard-interactive".to_string()),
            auth_remember: Some(true),
            ..Preset::default()
        })
        .expect("the preset is changed");
    presets.remove_preset("web").expect("the preset is removed");

    let after = bytes(&f.path("bookmarks.toml"));
    assert_eq!(
        before, after,
        "the bookmarks file is **not touched** by the presets — they are in \
         their own file, and that is what makes the rule a property of the \
         program and not a promise"
    );
}

/// And the other half of the rule: a preset **does** change a **new**
/// bookmark — the one that is created after it.
#[test]
fn a_preset_changes_a_new_bookmark() {
    let f = Fixture::new();
    let presets = f.presets();
    presets
        .save_preset(Preset {
            name: "web".to_string(),
            auth_mode: Some("password".to_string()),
            auth_remember: Some(true),
            identity_file: Some("~/.ssh/id_web".to_string()),
            syntax: Some("cisco".to_string()),
            ..Preset::default()
        })
        .expect("the preset is saved");

    let preset = presets.preset("web").expect("the preset is read").unwrap();
    let mut bookmark = Bookmark {
        name: "new".to_string(),
        hostname: "192.0.2.20".to_string(),
        ..Bookmark::default()
    };
    preset.apply_to(&mut bookmark);

    assert_eq!(bookmark.auth.mode, "password");
    assert!(bookmark.auth.remember);
    assert_eq!(
        bookmark.identity_file.as_deref(),
        Some("~/.ssh/id_web"),
        "the key of the preset is the key of the new bookmark"
    );
    assert_eq!(
        bookmark.syntax(),
        Some("cisco"),
        "the syntax definition of the preset is the one of the new bookmark"
    );
    assert_eq!(
        bookmark.hostname, "192.0.2.20",
        "the **host** is the new bookmark's own: a preset never carries it"
    );
}

// ---------------------------------------------------------------------------
// The store
// ---------------------------------------------------------------------------

/// The file is TOML with a `[[preset]]` table per preset and a `default`.
#[test]
fn the_presets_file_is_toml_with_a_table_per_preset() {
    let f = Fixture::new();
    let presets = f.presets();
    presets
        .save_preset(Preset {
            name: "web".to_string(),
            auth_mode: Some("password".to_string()),
            auth_remember: Some(true),
            ..Preset::default()
        })
        .expect("the preset is saved");
    presets.set_default("web").expect("the default is set");

    let doc: toml::Table =
        toml::from_str(&String::from_utf8(bytes(&f.path("presets.toml"))).unwrap()).unwrap();
    assert_eq!(doc["default"].as_str(), Some("web"));
    let table = doc["preset"].as_array().expect("the presets are an array");
    assert_eq!(table.len(), 1);
    assert_eq!(table[0]["name"].as_str(), Some("web"));
    assert_eq!(table[0]["auth_mode"].as_str(), Some("password"));
    assert_eq!(table[0]["auth_remember"].as_bool(), Some(true));
}

/// A preset of that name is **replaced**, not added a second time.
#[test]
fn saving_a_preset_of_the_same_name_replaces_it() {
    let f = Fixture::new();
    let presets = f.presets();
    for mode in ["password", "keyboard-interactive"] {
        presets
            .save_preset(Preset {
                name: "web".to_string(),
                auth_mode: Some(mode.to_string()),
                ..Preset::default()
            })
            .expect("the preset is saved");
    }

    let all = presets.presets().expect("the presets are read");
    assert_eq!(all.len(), 1, "one preset, not two: {all:?}");
    assert_eq!(all[0].auth_mode.as_deref(), Some("keyboard-interactive"));
}

/// Removing a preset that **was** the default removes the default too: a
/// default that names a preset which is not there is a dangling name.
#[test]
fn removing_the_default_preset_removes_the_default() {
    let f = Fixture::new();
    let presets = f.presets();
    presets
        .save_preset(Preset {
            name: "web".to_string(),
            auth_mode: Some("password".to_string()),
            ..Preset::default()
        })
        .expect("the preset is saved");
    presets.set_default("web").expect("the default is set");

    presets.remove_preset("web").expect("the preset is removed");

    assert_eq!(presets.default_name().unwrap(), None);
    assert_eq!(presets.default_preset().unwrap(), None);
}

/// A default that names a preset which is **not** there is refused and
/// **nothing is written**: a default that names nothing is a file that lies
/// about what new sessions get.
#[test]
fn a_default_that_names_nothing_is_refused() {
    let f = Fixture::new();
    let presets = f.presets();
    presets
        .save_preset(Preset {
            name: "web".to_string(),
            ..Preset::default()
        })
        .expect("the preset is saved");
    let before = bytes(&f.path("presets.toml"));

    let e = presets
        .set_default("nope")
        .expect_err("the default is refused");

    assert!(
        matches!(&e, emuterra_session::ConfigError::UnknownPreset { name } if name == "nope"),
        "the fault is a **type**: {e:?}"
    );
    assert_eq!(
        before,
        bytes(&f.path("presets.toml")),
        "a refused default leaves the file exactly as it was"
    );
}

/// The keys the file has and this version does not know are **kept**.
#[test]
fn the_keys_the_file_has_and_this_version_does_not_know_are_kept() {
    let f = Fixture::new();
    std::fs::write(
        f.path("presets.toml"),
        "schema = 3\n\n[meta]\nsource = \"manual\"\n",
    )
    .unwrap();

    f.presets()
        .save_preset(Preset {
            name: "web".to_string(),
            ..Preset::default()
        })
        .expect("the preset is saved");

    let doc: toml::Table =
        toml::from_str(&String::from_utf8(bytes(&f.path("presets.toml"))).unwrap()).unwrap();
    assert_eq!(
        doc["schema"].as_integer(),
        Some(3),
        "the version mark is not lowered: {doc:?}"
    );
    assert_eq!(
        doc["meta"]["source"].as_str(),
        Some("manual"),
        "a table this version does not describe is kept: {doc:?}"
    );
}

// ---------------------------------------------------------------------------
// The capture
// ---------------------------------------------------------------------------

/// The capture takes the settings of the session that **would** be opened.
#[test]
fn the_capture_takes_the_settings_of_the_session() {
    let f = Fixture::new();
    let config = f.config();
    let settings = emuterra_session::Settings::default();

    let p = capture("web-1", &config, &f.path("bookmarks.toml"), &settings).expect("the capture");

    assert_eq!(p.name, "web-1");
    assert_eq!(
        p.identity_file.as_deref(),
        Some("~/.ssh/id_web"),
        "the key of the config is the key the session would use: {p:?}"
    );
    assert_eq!(
        p.syntax.as_deref(),
        Some("standard"),
        "the schema's default"
    );
    assert!(
        p.auth_mode.is_some(),
        "the mode comes from the policy: {p:?}"
    );
}

/// A **bookmark's** own settings win over the config's and the policy's.
#[test]
fn the_bookmarks_own_settings_win() {
    let f = Fixture::new();
    let config = f.config();
    f.bookmarks()
        .upsert(Bookmark {
            name: "web-1".to_string(),
            hostname: "192.0.2.10".to_string(),
            auth: emuterra_session::bookmarks::AuthSettings {
                mode: "keyboard-interactive".to_string(),
                remember: false,
                ..Default::default()
            },
            legacy_algorithms: true,
            ..Bookmark::default()
        })
        .expect("the bookmark is written");
    let settings = emuterra_session::Settings::default();

    let p = capture("web-1", &config, &f.path("bookmarks.toml"), &settings).expect("the capture");

    assert_eq!(p.auth_mode.as_deref(), Some("keyboard-interactive"));
    assert_eq!(p.auth_remember, Some(false));
    assert_eq!(p.legacy_algorithms, Some(true));
}

/// A host that is neither in the config nor in the bookmarks is a fault.
#[test]
fn a_host_that_does_not_exist_is_refused() {
    let f = Fixture::new();
    let config = f.config();
    let settings = emuterra_session::Settings::default();

    let e = capture("nope", &config, &f.path("bookmarks.toml"), &settings)
        .expect_err("the capture is refused");

    assert!(
        matches!(
            &e,
            emuterra_session::presets::CaptureError::UnknownHost { alias } if alias == "nope"
        ),
        "the fault is a **type**: {e:?}"
    );
}
