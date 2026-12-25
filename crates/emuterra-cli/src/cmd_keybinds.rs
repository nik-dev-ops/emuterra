//! `emt keybinds list` — the table of rebindable actions, from the shell.
//!
//! ## What it prints
//!
//! Every action the program has a key for: the **action**, the **settings
//! key** that holds its sequence, the sequence **in force** (the person's, if
//! they changed it), the schema's **default**, the **context** it fires in
//! (`global`, `window`, `pane`, `dialog`) and where the sequence came from
//! (`default` or `settings`).
//!
//! The table itself is `emuterra_session::keybinds::KEYBINDINGS` — **one**
//! table, in the crate that owns the settings, so the window and this command
//! cannot disagree about what is rebindable.
//!
//! ## The sequence is printed **as it is stored**
//!
//! `ctrl+shift+f`, not `Ctrl+Shift+F`: the string in `settings.toml` is the
//! string a person writes, and a listing that re-spelled it would be a second
//! spelling to keep in step. The window's own `display_sequence` is the one
//! that prints a key the way the plan writes it, and it lives in `emuterra-ui`
//! — which this crate must not depend on.
//!
//! ## The output is **computed** and then printed
//!
//! `output` hands back the bytes and the exit code, and `list` prints them.
//! "The listing holds every action" is a claim about bytes, and a claim about
//! bytes cannot be checked by a test that cannot see them.

use emuterra_session::keybinds::{bindings, Binding};
use emuterra_session::Settings;

use crate::{Ctx, Output, EXIT_CONFIG, EXIT_OK, EXIT_USAGE};

/// The rows of the listing, with the person's own sequences in them.
///
/// The settings are read from the file the context names. A file that is not
/// there is the schema's defaults — the same answer `emt config list`
/// gives — and a file that cannot be read is a fault (exit 8), because a
/// listing that silently showed the defaults for a file the person wrote would
/// be a lie about their own settings.
pub fn rows(ctx: &Ctx) -> Result<Vec<Binding>, String> {
    let path = ctx.settings_path.clone();
    let settings = ctx.settings().map_err(|e| e.to_string())?;
    Ok(bindings(&settings, path.as_deref()))
}

/// The text of the listing, computed and **not** printed.
pub fn output(ctx: &Ctx) -> Output {
    let rows = match rows(ctx) {
        Ok(r) => r,
        Err(e) => return Output::fault(format!("✗ the settings cannot be read: {e}"), EXIT_CONFIG),
    };

    if ctx.json {
        let value = serde_json::json!({
            "bindings": rows.iter().map(|r| serde_json::json!({
                "action": r.action,
                "key": r.key,
                "sequence": r.sequence,
                "default": r.default,
                "context": r.context.as_str(),
                "source": r.source.as_str(),
                "plan_row": r.plan_row,
            })).collect::<Vec<_>>(),
        });
        return Output::data(
            serde_json::to_string_pretty(&value).unwrap_or_default(),
            EXIT_OK,
        );
    }

    let mut text = String::new();
    text.push_str(&format!(
        "{:<18} {:<28} {:<14} {:<14} {:<8} {}\n",
        "ACTION", "KEY", "SEQUENCE", "DEFAULT", "CONTEXT", "SOURCE"
    ));
    for r in &rows {
        text.push_str(&format!(
            "{:<18} {:<28} {:<14} {:<14} {:<8} {}\n",
            r.action,
            r.key,
            r.sequence,
            r.default,
            r.context.as_str(),
            r.source.as_str()
        ));
    }
    Output::data(text, EXIT_OK)
}

/// `emt keybinds list`.
pub fn list(ctx: &Ctx) -> u8 {
    output(ctx).print()
}

// ── the export and the import ────────────────────────────
//
// ## What the two do
//
// `export` writes the **binding keys only**, in `settings.toml`'s shape —
// `[terminal]` with `quit_key = "ctrl+q"` — so the file is a settings file
// that happens to hold nothing but the bindings. `import` reads such a file,
// **validates every sequence first**, and writes nothing at all when one of
// them is not a sequence.
//
// ## Why the import writes **nothing** when one value is bad
//
// Because a half-written set of bindings is worse than none: the person's
// `Ctrl+Q` would be the new one and their `Ctrl+Shift+T` would still be the
// old one, and nothing would say so. So every value is checked **before** the
// first write — the file is either all of the import or none of it.
//
// ## Why the write is `Settings::update`
//
// Because that is the locked, atomic write `emt config set` makes, and
// the window's *Keybindings* panel writes through the same call: the file the
// shell writes and the file the window writes are byte for byte the same
// file.

/// The **export**: the binding keys, in `settings.toml`'s shape.
///
/// The keys are the table's own — `emuterra_session::keybinds::KEYBINDINGS` —
/// and the values are the sequences **in force**, so an export and an import
/// round trip.
pub fn export_table(settings: &Settings) -> toml::Table {
    let mut doc = toml::Table::new();
    for row in emuterra_session::keybinds::bindings(settings, None) {
        let Some((section, name)) = row.key.split_once('.') else {
            continue;
        };
        let entry = doc
            .entry(section.to_string())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        if let toml::Value::Table(table) = entry {
            table.insert(name.to_string(), toml::Value::String(row.sequence.clone()));
        }
    }
    doc
}

/// The **export** as text — the bytes the file holds.
pub fn export_text(settings: &Settings) -> String {
    toml::to_string_pretty(&export_table(settings)).unwrap_or_default()
}

/// `emt keybinds export` — the binding keys, in `settings.toml`'s shape.
///
/// Without a file the text goes to **stdout**, so the command can be piped;
/// with a file the text is written there.
pub fn export_output(ctx: &Ctx, out: Option<&std::path::Path>) -> Output {
    let settings = match ctx.settings() {
        Ok(s) => s,
        Err(e) => return Output::fault(format!("✗ the settings cannot be read: {e}"), EXIT_CONFIG),
    };
    let text = export_text(&settings);
    match out {
        None => Output::data(text, EXIT_OK),
        Some(path) => match std::fs::write(path, text) {
            Ok(()) => Output::data(String::new(), EXIT_OK),
            Err(e) => Output::fault(
                format!("✗ the file cannot be written: {} — {e}", path.display()),
                EXIT_CONFIG,
            ),
        },
    }
}

/// `emt keybinds export` — the binding keys, in `settings.toml`'s shape.
pub fn export(ctx: &Ctx, out: Option<&std::path::Path>) -> u8 {
    export_output(ctx, out).print()
}

/// The bindings an import file holds — the flat `key = value` pairs.
///
/// A file in `settings.toml`'s shape is a **table of tables**, and the keys
/// are dotted (`terminal.quit_key`), so the tables are flattened back into
/// the dotted keys the schema knows.
fn flatten(value: &toml::Value, prefix: &str, out: &mut Vec<(String, String)>) {
    match value {
        toml::Value::Table(table) => {
            for (key, child) in table {
                let name = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(child, &name, out);
            }
        }
        toml::Value::String(text) => out.push((prefix.to_string(), text.clone())),
        _ => {}
    }
}

/// The pairs of an import file, and why the file was refused.
///
/// Every value is checked **before** anything is written: a key that is not a
/// binding key, a value that is not a sequence, or two actions that would
/// hold the same sequence in overlapping contexts.
///
/// `current` is the table as it is **now**, and it is what makes the last
/// check fair: a conflict the person's own settings already hold is not one
/// the import introduces, and a file that says what the program already does
/// is not a file to refuse.
pub fn read_import(text: &str, current: &[Binding]) -> Result<Vec<(String, String)>, String> {
    let doc: toml::Table =
        toml::from_str(text).map_err(|e| format!("the file is not TOML: {e}"))?;
    let mut flat = Vec::new();
    for (key, value) in &doc {
        flatten(value, key, &mut flat);
    }
    if flat.is_empty() {
        return Err("the file holds no bindings".to_string());
    }
    let binding_keys = emuterra_session::keybinds::binding_keys();
    for (key, value) in &flat {
        if !binding_keys.contains(&key.as_str()) {
            return Err(format!("`{key}` is not a binding key"));
        }
        if !emuterra_session::keybinds::is_sequence(value) {
            return Err(format!("`{key}` is not a sequence: {value}"));
        }
    }
    // The **conflict** rule is the same one the window's panel uses
    // (`Context::overlaps`), so a file that would give two actions the same
    // key is refused here exactly as it would be there — unless the person's
    // own settings already hold that pair on one key, which is not something
    // this import introduced.
    let table = emuterra_session::keybinds::KEYBINDINGS;
    for (key, value) in &flat {
        let Some(row) = table.iter().find(|r| r.key == key) else {
            continue;
        };
        for (other_key, other_value) in &flat {
            if other_key == key {
                continue;
            }
            let Some(other) = table.iter().find(|r| r.key == other_key) else {
                continue;
            };
            if !other.context.overlaps(row.context) || !other_value.eq_ignore_ascii_case(value) {
                continue;
            }
            let already = current
                .iter()
                .find(|b| b.key == *key)
                .zip(current.iter().find(|b| b.key == *other_key))
                .is_some_and(|(a, b)| {
                    a.sequence.eq_ignore_ascii_case(value)
                        && a.sequence.eq_ignore_ascii_case(&b.sequence)
                });
            if !already {
                return Err(format!(
                    "`{value}` is held by `{key}` and by `{other_key}`, and their contexts overlap"
                ));
            }
        }
    }
    Ok(flat)
}

/// `emt keybinds import` — the bindings of a file, into the settings.
///
/// Every sequence is validated **first**: when one of them is not a sequence,
/// nothing is written and the reason is on stderr.
pub fn import_output(ctx: &Ctx, file: &std::path::Path) -> Output {
    let Some(path) = ctx.settings_path.as_deref() else {
        return Output::fault(
            "✗ there is no settings file to write to".to_string(),
            EXIT_USAGE,
        );
    };
    let text = match std::fs::read_to_string(file) {
        Ok(t) => t,
        Err(e) => {
            return Output::fault(
                format!("✗ the file cannot be read: {} — {e}", file.display()),
                EXIT_USAGE,
            )
        }
    };
    let settings = match ctx.settings() {
        Ok(s) => s,
        Err(e) => return Output::fault(format!("✗ the settings cannot be read: {e}"), EXIT_CONFIG),
    };
    let current = emuterra_session::keybinds::bindings(&settings, ctx.settings_path.as_deref());
    let pairs = match read_import(&text, &current) {
        Ok(pairs) => pairs,
        Err(why) => return Output::fault(format!("✗ {why}"), EXIT_CONFIG),
    };
    let mut written = 0usize;
    for (key, value) in &pairs {
        // A value that is **already** in force is not written again: the
        // import is a statement of what should hold, not a list of edits.
        if settings.str_or_default(key) == value {
            continue;
        }
        if let Err(e) = Settings::update(path, key, value) {
            return Output::fault(
                format!("✗ the settings are not written: {key} — {e}"),
                EXIT_CONFIG,
            );
        }
        written += 1;
    }
    let mut out = Output::data(String::new(), EXIT_OK);
    if !ctx.quiet {
        out.stderr = format!("✓ {written} binding(s) written to {}", path.display());
    }
    out
}

/// `emt keybinds import` — the bindings of a file, into the settings.
pub fn import(ctx: &Ctx, file: &std::path::Path) -> u8 {
    import_output(ctx, file).print()
}
