//! What the window says when a config file it loads is **damaged**.
//!
//! Before this a corrupt `settings.toml` printed one line to stderr and the window started
//! on the defaults as if nothing had happened. Each file the window loads has a way of
//! handling a file that does not parse, and this module is where the person is **told**:
//!
//! | file | what happens to a damaged file | what the window says |
//! |---|---|---|
//! | `settings.toml` | not touched; the page's save keeps a `.broken-<time>` copy first | the path, the line and column, the defaults in use |
//! | `bookmarks.toml` | not touched (saves refuse); `emt bookmark restore` | the sidebar names the file, the error and the newest good backup |
//! | `window.toml` | set aside as `.bad-<time>` | the new name |
//! | `layout.toml` | set aside as `.bad-<time>` | `status.layout-set-aside` (at restore) |
//! | `tunnels.toml` | set aside as `.bad-<time>` | the new name |
//! | a macro file | set aside as `.bad-<time>` | the new name |

use emuterra_session::paths::Paths;
use emuterra_session::{tr, ConfigError, Settings};
use std::path::Path;

/// The sentence for a `settings.toml` that could not be loaded: the file, **where** it is
/// wrong, and what the window does instead.
pub fn settings_problem(path: &Path, error: &ConfigError) -> String {
    let why = match error {
        ConfigError::Parse { error, .. } => emuterra_session::broken::summarise(error),
        other => other.to_string(),
    };
    tr!(
        "status.settings-unusable",
        "path" => &emuterra_session::display_path(path),
        "why" => &why
    )
}

/// The successful settings load can still contain per-key warnings, such as a
/// wrong-typed value that was left at its recoverable default.
fn settings_warnings(settings: &Settings) -> Vec<String> {
    settings.warnings().to_vec()
}

/// The sentence for a file that was set aside because it did not parse.
fn set_aside_note(file: &Path, aside: &Path, detail: &str) -> String {
    tr!(
        "status.config-set-aside",
        "file" => &emuterra_session::display_path(file),
        "aside" => &emuterra_session::display_path(aside),
        "why" => &emuterra_session::broken::summarise(detail)
    )
}

/// The sentence for private copies of edited files that are still under
/// `directory`, as a process that was killed leaves them. Nothing is removed.
pub fn left_edit_copies(directory: &Path) -> Option<String> {
    let left = |path: &Path| {
        std::fs::read_dir(path).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| entry.file_name() != emuterra_core::edit::COPY_LOCK)
        }) && !emuterra_core::edit::copy_is_in_use(path)
    };
    let count = std::fs::read_dir(directory)
        .ok()?
        .flatten()
        .filter(|entry| left(&entry.path()))
        .count();
    (count > 0).then(|| {
        tr!(
            "status.edit-copies-left",
            "count" => &count.to_string(),
            "path" => &emuterra_session::display_path(directory)
        )
    })
}

/// Reads the **other** files the window loads at start and says what is wrong with each.
///
/// `window.toml`, `tunnels.toml` and every macro file are read through their own readers —
/// the ones that set a file that does not parse aside — so the window reads them again and
/// finds them whole.
pub fn file_notes(paths: &Paths, settings: &Settings) -> Vec<String> {
    let mut notes = settings_warnings(settings);
    notes.extend(left_edit_copies(&paths.cache.join("edit")));
    let geometry = paths.window_geometry_file();
    if let Err(error) = crate::geometry::read(&geometry) {
        notes.push(match &error {
            crate::geometry::GeometryError::Parse { path, detail } => {
                set_aside_note(&geometry, path, detail)
            }
            other => tr!("status.config-unreadable", "why" => &other.to_string()),
        });
    }
    let tunnels = emuterra_session::tunnels_file::TunnelStore::with_settings(
        paths.tunnels_file(),
        paths.settings_file(),
    );
    if let Err(error) = tunnels.tunnels() {
        notes.push(match &error {
            emuterra_session::TunnelsFileError::Parse { path, detail } => {
                set_aside_note(&paths.tunnels_file(), path, detail)
            }
            other => tr!("status.config-unreadable", "why" => &other.to_string()),
        });
    }
    let macros = emuterra_session::macros::MacroStore::new(paths.macros_dir(settings));
    for name in macros.list().unwrap_or_default() {
        if let Err(emuterra_session::macros::MacroError::Parse { path, detail }) =
            macros.load(&name)
        {
            notes.push(set_aside_note(
                &paths.macros_dir(settings).join(&name),
                &path,
                &detail,
            ));
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_left_by_an_edit_are_listed_and_kept() {
        let dir = tempfile::tempdir().expect("temporary cache");
        let edit = dir.path().join("edit");
        assert_eq!(left_edit_copies(&edit), None);
        std::fs::create_dir_all(edit.join("edit-1-0")).expect("an empty folder");
        assert_eq!(left_edit_copies(&edit), None);
        let copy = edit.join("edit-1-1").join("a.conf");
        std::fs::create_dir_all(copy.parent().expect("parent")).expect("folder");
        std::fs::write(&copy, "mine").expect("a copy");
        let said = left_edit_copies(&edit).expect("a sentence");
        assert!(said.contains('1'), "{said}");
        assert!(
            said.contains(&emuterra_session::display_path(&edit)),
            "{said}"
        );
        assert!(copy.is_file(), "nothing is removed");

        // A copy another program is editing is not left over.
        let held = emuterra_core::edit::PrivateCopy::create(&edit, "b.conf").expect("a copy");
        std::fs::write(held.path(), "theirs").expect("its file");
        let said = left_edit_copies(&edit).expect("a sentence");
        assert!(said.contains("(1)"), "{said}");
        drop(held);
        let said = left_edit_copies(&edit).expect("a sentence");
        assert!(said.contains("(2)"), "{said}");
    }

    #[test]
    fn successful_settings_warnings_enter_the_startup_notes() {
        let dir = tempfile::tempdir().expect("temporary configuration directory");
        let settings_path = dir.path().join("settings.toml");
        std::fs::write(
            &settings_path,
            "schema = 1\n\n[terminal]\nscrollback_lines = \"not-an-integer\"\n\
             \n[ssh]\nsave_passwords = \"not-a-boolean\"\n",
        )
        .expect("fixture settings");
        let settings = Settings::load(&settings_path).expect("wrong type is recoverable");
        let paths = Paths {
            config: dir.path().to_path_buf(),
            data: dir.path().to_path_buf(),
            cache: dir.path().to_path_buf(),
            portable_base: None,
        };

        let notes = file_notes(&paths, &settings);

        assert!(
            notes.iter().any(|note| {
                note.contains("settings.toml:4:")
                    && note.contains("terminal.scrollback_lines")
                    && note.contains("must be int")
            }),
            "the startup notes include the successful settings warning: {notes:?}"
        );
        assert!(
            notes.iter().any(|note| {
                note.contains("settings.toml:7:")
                    && note.contains("ssh.save_passwords")
                    && note.contains("must be bool")
            }),
            "the startup notes retain additional settings warnings: {notes:?}"
        );
        assert!(
            notes.iter().all(|note| {
                !note.contains("not-an-integer") && !note.contains("not-a-boolean")
            }),
            "raw invalid values do not enter startup notices: {notes:?}"
        );
    }
}
