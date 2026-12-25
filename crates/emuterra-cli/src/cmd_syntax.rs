//! `emt syntax ls | import <file> | export <name> <file>`.
//!
//! ## What it does
//!
//! The **user's own** syntax definitions: the eight slots (`custom-1`…
//! `custom-8`), each one a `.msyn` file in a `syntax/` directory beside
//! `settings.toml`.
//!
//! * `ls` — what is there, and what is broken;
//! * `import <file>` — a `.msyn` **file** into a slot, after it has been
//!   checked;
//!
//! ## The import is a **file copy**, and that is the point
//!
//! The import checks the file first — a definition that does not parse is **refused**, and
//! nothing is written — because a definition that does nothing is the one symptom a person
//! cannot diagnose.
//!
//! ## The exit codes
//!
//! * `0` — the command did what it was asked;
//! * `2` — a usage fault: a name that is not a definition, a file that is not
//!   there;
//! * `5` — the definition does not exist (an empty slot);
//! * `8` — the file could not be written.

use std::path::{Path, PathBuf};

use emuterra_termcore::syntax::{custom, presets, Highlighter, SyntaxDef};

use crate::{Ctx, EXIT_CONFIG, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};

/// The directory the definitions live in: a `syntax/` directory **beside** the
/// settings file.
///
/// The settings file is the anchor, because that is where a person looks: the
/// definitions are theirs, next to their settings.
fn syntax_dir(ctx: &Ctx) -> Result<PathBuf, String> {
    let settings = ctx.settings_path.clone().ok_or_else(|| {
        "cannot determine the settings path; pass --config with the path to settings.toml"
            .to_string()
    })?;
    Ok(emuterra_session::paths::syntax_dir_beside(&settings))
}

/// One row of `emt syntax ls`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The name `terminal.syntax` takes.
    pub name: &'static str,
    /// `built-in` or `custom`.
    pub kind: &'static str,
    /// The **label** of the definition — the sentence a person reads.
    ///
    /// **One label for one definition**: the built-in labels come from the
    /// termcore's one table (`presets::PRESETS`) and a user definition's label
    /// is its own `Name=` (`custom::label`). The window's submenu reads the
    /// same two, so a definition cannot be called one thing in the menu and
    /// another in the listing.
    pub label: String,
    /// The file, when there is one.
    pub path: String,
    /// Why the definition **cannot be used**, when it cannot.
    ///
    /// Beside the label and not inside it: the label is the name the
    /// definition has, and the fault is a separate fact about it.
    pub problem: Option<String>,
}

/// The rows `emt syntax ls` prints — **computed**, so a test can read them.
///
/// The list is a **function** and not a print: "the list holds `none` and the
/// eight slots" is a claim about bytes, and a claim about bytes cannot be
/// checked by a test that cannot see them.
pub fn rows(dir: &Path) -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    // `none` is a **name** `terminal.syntax` accepts, so it is in the list —
    // and it is first, because it is the first row of the window's submenu too.
    rows.push(Row {
        name: presets::NONE_NAME,
        kind: "built-in",
        label: presets::NONE_LABEL.to_string(),
        path: String::new(),
        problem: None,
    });
    for (name, label) in presets::PRESETS {
        rows.push(Row {
            name,
            kind: "built-in",
            label: label.to_string(),
            path: String::new(),
            problem: None,
        });
    }
    for name in custom::CUSTOM_NAMES {
        let path = custom::path_of(dir, name).unwrap_or_default();
        // The definition is **compiled** as well as parsed, because the window
        // compiles it before it uses it: a definition that parses and does not
        // compile is a definition the window would refuse, and a listing that
        // said nothing about it would be a listing that lied.
        let (label, problem, has_file) = match custom::load(dir, name) {
            Ok(def) => match Highlighter::new(&def) {
                Ok(_) => (def.name.clone(), None, true),
                Err(e) => (def.name.clone(), Some(e.to_string()), true),
            },
            Err(custom::CustomError::Missing(_)) => (String::new(), None, false),
            Err(e) => (String::new(), Some(e.to_string()), true),
        };
        rows.push(Row {
            name,
            kind: "custom",
            label,
            path: if has_file {
                path.display().to_string()
            } else {
                String::new()
            },
            problem,
        });
    }
    rows
}

/// `emt syntax ls`.
pub fn ls(ctx: &Ctx) -> u8 {
    let dir = match syntax_dir(ctx) {
        Ok(d) => d,
        Err(e) => return fault(&e, EXIT_CONFIG),
    };
    let rows = rows(&dir);

    if ctx.json {
        let value = serde_json::json!({
            "directory": dir.display().to_string(),
            "definitions": rows.iter().map(|r| serde_json::json!({
                "name": r.name,
                "kind": r.kind,
                "label": r.label,
                "path": r.path,
                "problem": r.problem,
            })).collect::<Vec<_>>(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
        return EXIT_OK;
    }

    println!("{}", dir.display());
    println!(
        "{:<12} {:<9} {}",
        crate::i18n::t("cmd.table.name"),
        crate::i18n::t("cmd.table.kind"),
        crate::i18n::t("cmd.table.definition")
    );
    for row in &rows {
        // The line is **trimmed at the end**: a row with no definition would
        // otherwise be padded with spaces the reader cannot see.
        let mut line = format!("{:<12} {:<9} {}", row.name, row.kind, row.label);
        while line.ends_with(' ') {
            line.pop();
        }
        println!("{line}");
        // The path is printed **only when the file is there**: a path for an
        // empty slot is a path to nothing, and eight of them are noise.
        if !row.path.is_empty() {
            println!("{:<12} {:<9}   {}", "", "", row.path);
        }
        // The **fault** is on a row of its own, so it cannot be mistaken for
        // part of the label: "the highlighting does nothing" is the one
        // symptom a person cannot diagnose.
        if let Some(problem) = &row.problem {
            println!("{:<12} {:<9}   ! {problem}", "", "");
        }
    }
    EXIT_OK
}

/// `emt syntax import <file> [--slot NAME]`.
pub fn import(ctx: &Ctx, file: &Path, slot: Option<&str>) -> u8 {
    let dir = match syntax_dir(ctx) {
        Ok(d) => d,
        Err(e) => return fault(&e, EXIT_CONFIG),
    };

    // The file is read and **checked** before anything is written: a command
    // that writes a broken definition and then says so has done the wrong
    // thing in the wrong order.
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) => {
            return fault(
                &format!("{} cannot be read: {e}", file.display()),
                EXIT_USAGE,
            )
        }
    };
    let def = match presets::parse_msyn(&text) {
        Ok(d) => d,
        Err(e) => {
            return fault(
                &format!("{} does not parse: {e}", file.display()),
                EXIT_USAGE,
            )
        }
    };
    // The definition is **compiled** as well as parsed. A definition that
    // parses but does not compile — an empty entry, a pattern the engine
    // refuses — is a definition that would sit in the slot and colour
    // nothing, and the window would refuse it at the moment somebody chose
    // it. The import is the moment to say so.
    if let Err(e) = Highlighter::new(&def) {
        return fault(
            &format!("{} does not compile: {e}", file.display()),
            EXIT_USAGE,
        );
    }

    // The slot: the one that was named, or the **first empty** one. The first
    // empty one, because a person who imports a definition wants a slot for
    // it and not a slot that has something in it already.
    //
    // **All eight taken is a refusal and not a replacement**: the command
    // would otherwise silently overwrite `custom-1` — somebody else's
    // definition — and a command that destroys a definition nobody asked it
    // to destroy is a command nobody can trust. Naming the slot is how a
    // person says "yes, replace this one", and the replacement is then
    // **reported**, because a replaced definition is a definition that is
    // gone.
    let (name, replaced) = match slot {
        Some(s) => (
            s.to_string(),
            custom::path_of(&dir, s).is_some_and(|p| p.is_file()),
        ),
        None => match first_empty_slot(&dir) {
            Some(s) => (s, false),
            None => {
                return fault(
                    &format!(
                        "all eight user definitions are in use ({}); name the one to replace with \
                         --slot",
                        custom::CUSTOM_NAMES.join(", ")
                    ),
                    EXIT_USAGE,
                )
            }
        },
    };
    if !custom::CUSTOM_NAMES.contains(&name.as_str()) {
        return fault(
            &format!(
                "`{name}` is not one of the eight user definitions: {}",
                custom::CUSTOM_NAMES.join(", ")
            ),
            EXIT_USAGE,
        );
    }
    let target = custom::path_of(&dir, &name).expect("the name is one of the eight");

    if let Err(e) = write_file(&target, &text) {
        return fault(&e, EXIT_CONFIG);
    }

    if ctx.json {
        let value = serde_json::json!({
            "slot": name,
            "path": target.display().to_string(),
            "name": def.name,
            "entries": def.entry_count(),
            "replaced": replaced,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
    } else if replaced {
        println!(
            "✓ {}",
            crate::i18n::t_with(
                "cmd.syntax.imported-replacing",
                &[
                    ("name", &file.display().to_string()),
                    ("where", &target.display().to_string()),
                    ("what", &def.name),
                ],
            )
        );
    } else {
        println!(
            "✓ {}",
            crate::i18n::t_with(
                "cmd.syntax.imported",
                &[
                    ("name", &file.display().to_string()),
                    ("where", &target.display().to_string()),
                    ("what", &def.name),
                ],
            )
        );
    }
    EXIT_OK
}

/// `emt syntax export <name> <file>`.
pub fn export(ctx: &Ctx, name: &str, file: &Path) -> u8 {
    let dir = match syntax_dir(ctx) {
        Ok(d) => d,
        Err(e) => return fault(&e, EXIT_CONFIG),
    };

    let def: SyntaxDef = if presets::PRESET_NAMES.contains(&name) {
        match presets::preset(name) {
            Some(d) => d,
            None => {
                return fault(
                    &format!("the built-in preset `{name}` does not load"),
                    EXIT_CONFIG,
                )
            }
        }
    } else if custom::CUSTOM_NAMES.contains(&name) {
        match custom::load(&dir, name) {
            Ok(d) => d,
            Err(custom::CustomError::Missing(_)) => {
                return fault(
                    &format!("there is no definition in `{name}`"),
                    EXIT_NOT_FOUND,
                )
            }
            Err(e) => return fault(&format!("`{name}` cannot be used: {e}"), EXIT_CONFIG),
        }
    } else {
        return fault(
            &format!(
                "`{name}` is not a definition: the built-in ones are {}, and the eight user \
                 definitions are custom-1…custom-8",
                presets::PRESET_NAMES.join(", ")
            ),
            EXIT_USAGE,
        );
    };

    let text = match presets::write_msyn(&def) {
        Ok(t) => t,
        Err(e) => return fault(&e.to_string(), EXIT_CONFIG),
    };
    if let Err(e) = write_file(file, &text) {
        return fault(&e, EXIT_CONFIG);
    }

    if ctx.json {
        let value = serde_json::json!({
            "name": name,
            "path": file.display().to_string(),
            "definition": def.name,
            "entries": def.entry_count(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
    } else {
        println!(
            "✓ {}",
            crate::i18n::t_with(
                "cmd.syntax.exported",
                &[
                    ("name", name),
                    ("what", &def.name),
                    ("where", &file.display().to_string()),
                ],
            )
        );
    }
    EXIT_OK
}

/// The first slot of the eight with **no** file in it.
fn first_empty_slot(dir: &Path) -> Option<String> {
    let present = custom::present(dir);
    custom::CUSTOM_NAMES
        .iter()
        .find(|n| !present.iter().any(|p| p == *n))
        .map(|n| (*n).to_string())
}

/// Write a file, **atomically**, and create the directory it needs.
///
/// `emuterra-fsutil` owns "how a file reaches disk": a temporary file and a
/// rename, so a reader never sees half a definition.
fn write_file(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("{} cannot be created: {e}", parent.display()))?;
        }
    }
    emuterra_fsutil::write_atomic_detailed(path, text.as_bytes())
        .map_err(|e| format!("{} cannot be written: {e}", path.display()))
}

/// The message goes to **stderr** and the code comes back.
fn fault(message: &str, code: u8) -> u8 {
    eprintln!("✗ {message}");
    code
}
