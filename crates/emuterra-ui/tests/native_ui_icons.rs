//! The **icon guard**: the rules the window's icons answer to.
//!
//! The table is [`emuterra_viewmodel::icon_map`]; this file is the loop over it.
//!
//! The rules:
//!
//! * Every command's use is a use the **manifest** answers — a use the manifest
//!   does not have is a control with no picture at all.
//! * One command draws **one** picture on every surface it is on.
//! * Two **different** commands draw different pictures, unless the pair is listed
//!   in [`emuterra_viewmodel::icon_map::INTENDED_SHARING`] and says why.
//! * Every key the window's own code asks with is a key the table has.
//! * Every use the window's own source names is a use the manifest has — the
//!   defect this file was written for was a `save` the manifest never had, so the
//!   import dialog drew a letter instead of a picture.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use emuterra_ui::icons::manifest;
use emuterra_viewmodel::icon_map::{self, CommandIcon, INTENDED_SHARING};

/// The window's own source, walked for the literals the painters name.
fn source_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// Every `IconId("…")` the window's source names.
fn named_uses() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for path in source_files() {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        // The file's own **test** module is not the window: a negative test
        // names a use that does not exist on purpose.
        let text = text.split("#[cfg(test)]").next().unwrap_or(&text);
        for (index, line) in text.lines().enumerate() {
            let mut rest = line;
            while let Some(start) = rest.find("IconId(\"") {
                rest = &rest[start + "IconId(\"".len()..];
                let Some(end) = rest.find('"') else { break };
                let name = rest[..end].to_string();
                out.push((name, format!("{}:{}", path.display(), index + 1)));
                rest = &rest[end..];
            }
        }
    }
    out
}

/// Every `dialog_icon("…")` key the window's source asks with.
fn named_dialog_keys() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for path in source_files() {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (index, line) in text.lines().enumerate() {
            let mut rest = line;
            while let Some(start) = rest.find("dialog_icon(\"") {
                rest = &rest[start + "dialog_icon(\"".len()..];
                let Some(end) = rest.find('"') else { break };
                out.push((
                    rest[..end].to_string(),
                    format!("{}:{}", path.display(), index + 1),
                ));
                rest = &rest[end..];
            }
        }
    }
    out
}

/// The rows of both tables.
fn rows() -> Vec<&'static CommandIcon> {
    icon_map::all_rows().collect()
}

/// The **style** of the icon set: one stroke width, one stroke colour and **no
/// filled shape**.
///
/// A file that carries its own palette is the exception, and the list says
/// which: the app mark is drawn for operating-system surfaces outside the
/// themed window, so it is not a themed icon at all.
const STYLE_EXCEPTIONS: &[&str] = &["app.svg"];

/// The directory the manifest's pictures come from.
fn assets_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("assets")
        .join("icons")
}

#[test]
fn every_command_icon_is_a_use_the_manifest_answers() {
    let mut missing = Vec::new();
    for row in rows() {
        let id = emuterra_ui::icons::IconId(row.icon);
        if manifest().get(id).is_none() {
            missing.push(format!(
                "{} ({}) names the use {:?}",
                row.key, row.id, row.icon
            ));
        }
    }
    assert!(
        missing.is_empty(),
        "these commands name a use MANIFEST.toml does not have, so the control \
         would draw no picture at all:\n{}",
        missing.join("\n")
    );
}

#[test]
fn one_command_draws_one_picture() {
    let mut by_command: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for row in rows() {
        by_command.entry(row.id).or_default().insert(row.icon);
    }
    let mut wrong: Vec<String> = Vec::new();
    for (id, icons) in by_command {
        if icons.len() > 1 {
            wrong.push(format!("{id} draws {icons:?}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "a command that draws two pictures is two commands wearing one name:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn two_commands_do_not_share_a_picture() {
    // The pairs that are allowed to share, as a set of unordered pairs.
    let allowed: BTreeSet<(String, String)> = INTENDED_SHARING
        .iter()
        .map(|(a, b)| {
            if a <= b {
                (a.to_string(), b.to_string())
            } else {
                (b.to_string(), a.to_string())
            }
        })
        .collect();

    let mut by_icon: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for row in rows() {
        by_icon.entry(row.icon).or_default().insert(row.id);
    }
    let mut wrong: Vec<String> = Vec::new();
    for (icon, commands) in by_icon {
        if commands.len() < 2 {
            continue;
        }
        let commands: Vec<&str> = commands.into_iter().collect();
        for (i, a) in commands.iter().enumerate() {
            for b in commands.iter().skip(i + 1) {
                let pair = if a <= b {
                    (a.to_string(), b.to_string())
                } else {
                    (b.to_string(), a.to_string())
                };
                if !allowed.contains(&pair) {
                    wrong.push(format!(
                        "{a:?} and {b:?} both draw {icon:?} — two different commands, one picture"
                    ));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "two commands that do the same thing are one command; two commands that do \
         different things need different pictures. Add the pair to INTENDED_SHARING \
         only when the two really are one subject:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn every_key_the_window_asks_with_is_in_the_table() {
    let mut missing = Vec::new();
    for (key, where_) in named_dialog_keys() {
        if icon_map::icon_for_key(&key).is_none() {
            missing.push(format!("{key} at {where_}"));
        }
    }
    assert!(
        missing.is_empty(),
        "the window asks for dialog icons the table does not have:\n{}",
        missing.join("\n")
    );
}

#[test]
fn every_use_the_window_names_is_in_the_manifest() {
    let mut missing = Vec::new();
    for (name, where_) in named_uses() {
        let id = emuterra_ui::icons::IconId(Box::leak(name.clone().into_boxed_str()));
        if manifest().get(id).is_none() {
            missing.push(format!("{name} at {where_}"));
        }
    }
    assert!(
        missing.is_empty(),
        "the window names a use MANIFEST.toml does not have, so the control would \
         draw a letter where a picture belongs:\n{}",
        missing.join("\n")
    );
}

#[test]
fn the_painters_read_the_table_rather_than_their_own_list() {
    // The toolbar.
    for key in emuterra_ui::chrome::toolbar_keys() {
        assert!(
            icon_map::icon_for_key(key).is_some(),
            "the toolbar button {key:?} has no icon in the command table"
        );
    }
    // The side tabs.
    for (tab, key) in [
        (emuterra_ui::chrome::SideTab::Sessions, "side-tab.sessions"),
        (emuterra_ui::chrome::SideTab::Tools, "side-tab.tools"),
        (emuterra_ui::chrome::SideTab::Macros, "side-tab.macros"),
        (emuterra_ui::chrome::SideTab::Sftp, "side-tab.sftp"),
    ] {
        assert!(
            icon_map::icon_for_key(key).is_some(),
            "the side tab {tab:?} has no icon in the command table"
        );
        assert!(
            manifest().get(tab.icon()).is_some(),
            "the side tab {tab:?} draws {:?}, which the manifest does not have",
            tab.icon()
        );
    }
    // The tab strip's kinds.
    for kind in [
        emuterra_viewmodel::tree::SessionKind::Local,
        emuterra_viewmodel::tree::SessionKind::Remote,
        emuterra_viewmodel::tree::SessionKind::Serial,
        emuterra_viewmodel::tree::SessionKind::Settings,
        emuterra_viewmodel::tree::SessionKind::Files,
        emuterra_viewmodel::tree::SessionKind::Help,
        emuterra_viewmodel::tree::SessionKind::Diagnostics,
        emuterra_viewmodel::tree::SessionKind::Commands,
        emuterra_viewmodel::tree::SessionKind::Form,
    ] {
        assert!(
            manifest().get(kind.icon()).is_some(),
            "the tab kind {kind:?} draws {:?}, which the manifest does not have",
            kind.icon()
        );
    }
}

#[test]
fn every_icon_is_drawn_in_the_sets_own_style() {
    // The style is one stroke width, one stroke colour and no filled shape,
    // and a picture that breaks it is a picture that reads as something else.
    for file in manifest()
        .uses()
        .filter_map(|id| manifest().get(id))
        .map(|entry| entry.file)
    {
        if STYLE_EXCEPTIONS.contains(&file) {
            continue;
        }
        let path = assets_dir().join(file);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{} is not readable: {e}", path.display()));
        for (attribute, value) in [("stroke-width", "1.8"), ("stroke", "#17283f")] {
            let mut wrong = Vec::new();
            let mut rest = text.as_str();
            while let Some(at) = rest.find(&format!("{attribute}=\"")) {
                rest = &rest[at + attribute.len() + 2..];
                let Some(end) = rest.find('"') else { break };
                let found = &rest[..end];
                if found != value {
                    wrong.push(format!("{attribute}=\"{found}\""));
                }
                rest = &rest[end..];
            }
            assert!(
                wrong.is_empty(),
                "{file} draws with {} instead of {attribute}=\"{value}\" — one stroke \
                 width and one stroke colour are the set's style",
                wrong.join(", ")
            );
        }
        // And **no filled shape**: the set is outline work, and a filled
        // shape is a shape that reads as a block of colour at 16 px.
        let mut fills = Vec::new();
        let mut rest = text.as_str();
        while let Some(at) = rest.find("fill=\"") {
            rest = &rest[at + "fill=\"".len()..];
            let Some(end) = rest.find('"') else { break };
            let found = &rest[..end];
            if found != "none" {
                fills.push(found.to_string());
            }
            rest = &rest[end..];
        }
        assert!(
            fills.is_empty(),
            "{file} fills {fills:?} — the set is outline work, and a filled shape \
             reads as a block of colour at 16 px"
        );
    }
}

/// The editor panels' titles carry their own picture, never the generic info
/// glyph: the dialog keys the window opens them with resolve
/// to the panel's own icon.
#[test]
fn the_editor_dialogs_use_their_own_icon_and_not_the_generic_info() {
    use emuterra_ui::icons::{dialog_icon, IconId};
    for (key, expected) in [
        ("dialog.connect", "host"),
        ("dialog.edit-session", "host"),
        ("dialog.host-details", "host"),
        ("dialog.tunnel-form", "tunneling"),
        ("dialog.tunnel-edit", "tunneling"),
        ("dialog.macro-steps", "macros"),
        ("dialog.syntax-editor", "settings"),
        ("dialog.ai-suggestion", "ai"),
    ] {
        let icon = dialog_icon(key);
        assert_eq!(icon, IconId(expected), "{key}");
        assert_ne!(icon, IconId("info"), "{key}: the panel has its own icon");
    }
}

#[test]
fn a_selected_row_draws_the_same_picture_as_the_row_it_is() {
    // The selected variants are the **same** row drawn on the accent fill, so
    // they are the same picture with another tint — and a selected row that
    // changed its picture would be a row that changed its subject.
    for (plain, selected) in [
        ("entry_file", "entry_file_selected"),
        ("entry_symlink", "entry_symlink_selected"),
        ("folder", "folder_selected"),
    ] {
        let plain = manifest()
            .get(emuterra_ui::icons::IconId(plain))
            .unwrap_or_else(|| panic!("{plain} is not in the manifest"));
        let selected = manifest()
            .get(emuterra_ui::icons::IconId(selected))
            .unwrap_or_else(|| panic!("{selected} is not in the manifest"));
        assert_eq!(
            plain.file, selected.file,
            "{selected:?} draws a different picture than {plain:?}, and it is the same row"
        );
    }
}
