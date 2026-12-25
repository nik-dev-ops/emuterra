//! `emt macro ls | show | rm | import | export | check`.
//!
//! ## What it does
//!
//! The **scripted half** of the macro recorder: the same files the window's
//! *Macros* tab reads, read and written from the shell.
//!
//! * `ls` — what is there;
//! * `show NAME` — the steps of one macro, a `keys` step **as escapes**;
//! * `rm NAME` — take one away;
//! * `import FILE` — a macro file **into** the store;
//! * `export NAME FILE` — a macro **out** to a file;
//! * `play NAME [--tab ID]` — play a macro in the **running window** over the IPC
//!   (`cmd_ipc::macro_play`);
//! * `check NAME` — the calls of a macro: a missing one, a circle or a chain
//!   deeper than `macro.max_call_depth` is refused **by name**.
//!
//! ## Where the files live
//!
//! `macro.directory` — and the `macros/` directory **beside the settings
//! file** when that setting is empty. The window reads the same setting
//! (`emuterra_session::Paths::macros_dir`); the command line reads it through
//! the settings file it was given, so `--config` moves the macros with it.
//!
//! ## `play` goes through the window
//!
//! Playing needs a pane, so `play` asks the running window (the `PlayMacro` request
//! over the IPC): the window looks the macro up in its own store and starts it
//! through the function its *Play* button calls.
//!
//! ## Why the check is here and not the playback engine
//!
//! The playback engine is in `emuterra-ui`, and the command line may **not** depend
//! on the window: a crate that pulls in `wgpu` fails the budget gate in
//! `tests/budget.rs`. The check therefore walks the **same three rules** over the
//! same store — a missing call, a circle, a chain deeper than the limit — with the
//! same refusals, and it reads the same two numbers out of the schema.
//!
//! ## The exit codes
//!
//! * `0` — the command did what it was asked;
//! * `2` — a usage fault: a name that is not a name, a file that is not there,
//!   a file that does not parse, a macro that is already there;
//! * `5` — there is no macro of that name;
//! * `8` — the macro is broken (a missing call, a circle, a chain too deep)
//!   or a file could not be written.

use std::path::{Path, PathBuf};

use clap::Subcommand;
use emuterra_session::macros::{
    escape_bytes, macro_text, parse_macro, Macro, MacroError, MacroStore, Step, MACROS_DIR_NAME,
};
use emuterra_session::Settings;

use crate::{Ctx, EXIT_CONFIG, EXIT_NOT_FOUND, EXIT_OK, EXIT_USAGE};

/// The commands of `emt macro`.
#[derive(Debug, Subcommand)]
pub enum MacroAction {
    /// List the macros that are there
    Ls,
    /// Show the steps of one macro
    Show {
        /// The name of the macro
        name: String,
    },
    /// Remove a macro
    Rm {
        /// The name of the macro
        name: String,
    },
    /// Import a macro file into the store
    Import {
        /// The file to read
        file: PathBuf,
        /// Replace a macro of the same name that is already there
        #[arg(long)]
        force: bool,
    },
    /// Export a macro to a file
    Export {
        /// The name of the macro
        name: String,
        /// The file to write
        file: PathBuf,
    },
    /// Check the calls of a macro — a missing one, a circle, a chain too deep
    Check {
        /// The name of the macro
        name: String,
    },
    /// Play a macro in the running window
    ///
    /// It plays on the active tab, or on `--tab ID` (see `emt tabs`).
    Play {
        /// The name of the macro
        name: String,
        /// The tab to play it on (default: the active tab)
        #[arg(long, value_name = "ID")]
        tab: Option<u64>,
    },
}

/// Runs one command of `emt macro`.
pub fn run(ctx: &Ctx, action: &MacroAction) -> u8 {
    match action {
        MacroAction::Ls => ls(ctx),
        MacroAction::Show { name } => show(ctx, name),
        MacroAction::Rm { name } => rm(ctx, name),
        MacroAction::Import { file, force } => import(ctx, file, *force),
        MacroAction::Export { name, file } => export(ctx, name, file),
        MacroAction::Check { name } => check(ctx, name),
        MacroAction::Play { name, tab } => crate::cmd_ipc::macro_play(ctx, name, *tab),
    }
}

// ── the store ────────────────────────────────────────────────────────────────

/// The settings of this run, or why they could not be read.
fn settings(ctx: &Ctx) -> Result<Settings, String> {
    ctx.settings().map_err(|e| e.to_string())
}

/// The directory the macro files live in.
///
/// The setting `macro.directory` decides it, and the **settings file's own
/// directory** is the default — the `macros/` directory beside
/// `settings.toml`, which is where the window puts it too.
pub fn macro_dir(ctx: &Ctx) -> Result<PathBuf, String> {
    let settings = settings(ctx)?;
    let configured = settings.str_or_default("macro.directory");
    let configured = configured.trim();
    if !configured.is_empty() {
        return Ok(PathBuf::from(configured));
    }
    let settings_path = ctx.settings_path.clone().ok_or_else(|| {
        "cannot determine the settings path; pass --config with the path to settings.toml"
            .to_string()
    })?;
    let parent = settings_path.parent().unwrap_or_else(|| Path::new("."));
    Ok(parent.join(MACROS_DIR_NAME))
}

/// The store over that directory.
pub fn macro_store(ctx: &Ctx) -> Result<MacroStore, String> {
    Ok(MacroStore::new(macro_dir(ctx)?))
}

// ── `ls` ─────────────────────────────────────────────────────────────────────

/// The names of the macros that are there — **computed**, so a test can read
/// the list.
pub fn names(store: &MacroStore) -> Result<Vec<String>, MacroError> {
    store.list()
}

/// `emt macro ls`.
pub fn ls(ctx: &Ctx) -> u8 {
    let store = match macro_store(ctx) {
        Ok(store) => store,
        Err(e) => return fault(&e, EXIT_CONFIG),
    };
    let names = match names(&store) {
        Ok(names) => names,
        Err(e) => return fault(&e.to_string(), EXIT_CONFIG),
    };
    if ctx.json {
        let value = serde_json::json!({
            "directory": store.dir.display().to_string(),
            "macros": names,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
        return EXIT_OK;
    }
    println!("{}", store.dir.display());
    for name in &names {
        println!("{name}");
    }
    EXIT_OK
}

// ── `show` ───────────────────────────────────────────────────────────────────

/// The steps of a macro as **text** — a `keys` step as escapes.
///
/// The text is a **function** and not a print: "the control bytes are shown
/// as escapes" is a claim about bytes, and a claim about bytes cannot be
/// checked by a test that cannot see them.
pub fn steps_text(m: &Macro) -> String {
    let mut out = String::new();
    for (index, step) in m.steps.iter().enumerate() {
        write_step(&mut out, index + 1, step, 0);
    }
    out
}

/// One step, and the steps of a folder below it.
fn write_step(out: &mut String, number: usize, step: &Step, depth: usize) {
    let indent = "  ".repeat(depth + 1);
    match step {
        Step::Keys(bytes) => {
            // The bytes are **escaped**: a control byte on a terminal is a
            // character nobody can see, and a macro that printed `\x1b[31m`
            // as three bytes would be a macro that prints noise.
            out.push_str(&format!(
                "{indent}{number}  keys      '{}'\n",
                escape_bytes(bytes)
            ));
        }
        Step::Mouse(gesture) => {
            out.push_str(&format!(
                "{indent}{number}  mouse     {} button {} at {},{}\n",
                gesture.kind.as_str(),
                gesture.button,
                gesture.row,
                gesture.col
            ));
        }
        Step::Sleep(ms) => {
            out.push_str(&format!("{indent}{number}  sleep     {ms} ms\n"));
        }
        Step::WaitFor { text, timeout_ms } => {
            let timeout = match timeout_ms {
                Some(ms) => format!("{ms} ms"),
                None => "the default".to_string(),
            };
            out.push_str(&format!(
                "{indent}{number}  wait_for  {text:?} (timeout {timeout})\n"
            ));
        }
        Step::Call(name) => {
            out.push_str(&format!("{indent}{number}  call      {name}\n"));
        }
        Step::Folder { name, steps } => {
            out.push_str(&format!("{indent}{number}  folder    {name}\n"));
            for (index, inner) in steps.iter().enumerate() {
                write_step(out, index + 1, inner, depth + 1);
            }
        }
        Step::Paused(reason) => {
            out.push_str(&format!("{indent}{number}  paused    {reason}\n"));
        }
    }
}

/// The steps of a macro as **JSON** — the same shape for every kind of step.
fn steps_json(steps: &[Step]) -> serde_json::Value {
    serde_json::Value::Array(
        steps
            .iter()
            .map(|step| match step {
                Step::Keys(bytes) => serde_json::json!({
                    "kind": "keys",
                    "bytes": escape_bytes(bytes),
                }),
                Step::Mouse(gesture) => serde_json::json!({
                    "kind": "mouse",
                    "gesture": gesture.kind.as_str(),
                    "button": gesture.button,
                    "row": gesture.row,
                    "col": gesture.col,
                }),
                Step::Sleep(ms) => serde_json::json!({
                    "kind": "sleep",
                    "ms": ms,
                }),
                Step::WaitFor { text, timeout_ms } => serde_json::json!({
                    "kind": "wait_for",
                    "text": text,
                    "timeout_ms": timeout_ms,
                }),
                Step::Call(name) => serde_json::json!({
                    "kind": "call",
                    "name": name,
                }),
                Step::Folder { name, steps } => serde_json::json!({
                    "kind": "folder",
                    "name": name,
                    "steps": steps_json(steps),
                }),
                Step::Paused(reason) => serde_json::json!({
                    "kind": "paused",
                    "reason": reason,
                }),
            })
            .collect(),
    )
}

/// `emt macro show NAME`.
pub fn show(ctx: &Ctx, name: &str) -> u8 {
    let store = match macro_store(ctx) {
        Ok(store) => store,
        Err(e) => return fault(&e, EXIT_CONFIG),
    };
    let path = match store.path_for(name) {
        Ok(path) => path,
        Err(e) => return fault(&e.to_string(), EXIT_USAGE),
    };
    let m = match store.load(name) {
        Ok(m) => m,
        Err(e) => return fault(&e.to_string(), macro_error_code(&e)),
    };
    if ctx.json {
        let value = serde_json::json!({
            "name": m.name,
            "path": path.display().to_string(),
            "steps": steps_json(&m.steps),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
        return EXIT_OK;
    }
    println!(
        "{}",
        crate::i18n::t_with(
            "cmd.macro.steps",
            &[("name", &m.name), ("count", &m.steps.len().to_string())]
        )
    );
    print!("{}", steps_text(&m));
    EXIT_OK
}

// ── `rm` ─────────────────────────────────────────────────────────────────────

/// `emt macro rm NAME`.
pub fn rm(ctx: &Ctx, name: &str) -> u8 {
    let store = match macro_store(ctx) {
        Ok(store) => store,
        Err(e) => return fault(&e, EXIT_CONFIG),
    };
    if let Err(e) = store.path_for(name) {
        return fault(&e.to_string(), EXIT_USAGE);
    }
    match store.remove(name) {
        Ok(()) => {}
        Err(e) => return fault(&e.to_string(), macro_error_code(&e)),
    }
    let total = store.list().map(|names| names.len()).unwrap_or(0);
    if ctx.json {
        let value = serde_json::json!({
            "removed": name,
            "total": total,
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
    } else {
        println!(
            "✓ {}",
            crate::i18n::t_with(
                "cmd.macro.removed",
                &[("name", name), ("total", &total.to_string())]
            )
        );
    }
    EXIT_OK
}

// ── `import` ─────────────────────────────────────────────────────────────────

/// `emt macro import FILE`.
///
/// The file is **parsed before anything is written**: a macro that does not
/// parse is refused, and **nothing** is written — a store that holds a
/// half-imported macro is worse than a store that holds no macro at all.
pub fn import(ctx: &Ctx, file: &Path, force: bool) -> u8 {
    let store = match macro_store(ctx) {
        Ok(store) => store,
        Err(e) => return fault(&e, EXIT_CONFIG),
    };
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) => {
            return fault(
                &format!("{} cannot be read: {e}", file.display()),
                EXIT_USAGE,
            )
        }
    };
    // The macro is named after the **file**, not after the `name` the file
    // carries: a macro's identity is the file it is in, and a file whose
    // `name` says something else is a file with a stale line in it.
    let name = match file.file_stem().and_then(|s| s.to_str()) {
        Some(name) => name.to_string(),
        None => {
            return fault(
                &format!("{} has no name to import it under", file.display()),
                EXIT_USAGE,
            )
        }
    };
    if let Err(reason) = emuterra_session::macros::is_safe_name(&name) {
        return fault(
            &format!("the name {name} is not a name of a file: {reason}"),
            EXIT_USAGE,
        );
    }
    let m = match parse_macro(&text, &name) {
        Ok(m) => m,
        Err(e) => {
            return fault(
                &format!("{} does not parse: {}", file.display(), detail_of(&e)),
                EXIT_USAGE,
            )
        }
    };
    let path = match store.path_for(&name) {
        Ok(path) => path,
        Err(e) => return fault(&e.to_string(), EXIT_USAGE),
    };
    // A macro that is **already there** is not replaced without `--force`:
    // a command that destroys a macro nobody asked it to destroy is a command
    // nobody can trust.
    let replaced = path.exists();
    if replaced && !force {
        return fault(
            &format!("there is already a macro named {name}; use --force to replace it"),
            EXIT_USAGE,
        );
    }
    if let Err(e) = store.save(&m) {
        return fault(&e.to_string(), EXIT_CONFIG);
    }
    if ctx.json {
        let value = serde_json::json!({
            "name": name,
            "path": path.display().to_string(),
            "steps": m.steps.len(),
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
                "cmd.macro.imported-replacing",
                &[
                    ("name", &file.display().to_string()),
                    ("where", &path.display().to_string()),
                ],
            )
        );
    } else {
        println!(
            "✓ {}",
            crate::i18n::t_with(
                "cmd.macro.imported",
                &[
                    ("name", &file.display().to_string()),
                    ("where", &path.display().to_string()),
                ],
            )
        );
    }
    EXIT_OK
}

// ── `export` ─────────────────────────────────────────────────────────────────

/// `emt macro export NAME FILE`.
///
/// The file it writes is the macro's **own** format, so an export reads back
/// with `import` and the bytes of a `keys` step survive the round trip.
pub fn export(ctx: &Ctx, name: &str, file: &Path) -> u8 {
    let store = match macro_store(ctx) {
        Ok(store) => store,
        Err(e) => return fault(&e, EXIT_CONFIG),
    };
    if let Err(e) = store.path_for(name) {
        return fault(&e.to_string(), EXIT_USAGE);
    }
    let m = match store.load(name) {
        Ok(m) => m,
        Err(e) => return fault(&e.to_string(), macro_error_code(&e)),
    };
    let text = macro_text(&m);
    if let Err(e) = write_file(file, &text) {
        return fault(&e, EXIT_CONFIG);
    }
    if ctx.json {
        let value = serde_json::json!({
            "name": m.name,
            "path": file.display().to_string(),
            "steps": m.steps.len(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&value).unwrap_or_default()
        );
    } else {
        println!(
            "✓ {}",
            crate::i18n::t_with(
                "cmd.macro.exported",
                &[
                    ("name", name),
                    ("count", &m.steps.len().to_string()),
                    ("where", &file.display().to_string()),
                ],
            )
        );
    }
    EXIT_OK
}

// ── `check` ──────────────────────────────────────────────────────────────────

/// What a **check** found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    /// The macro that was checked.
    pub name: String,
    /// The macros it calls, in the order the calls stand.
    pub calls: Vec<String>,
    /// The steps, with the folders flattened and the calls inlined.
    pub steps: usize,
}

/// What made a **check** fail.
///
/// The three refusals are the ones of the playback engine: a `call` that
/// names a macro that is not there, a circle of calls, and a chain deeper
/// than `macro.max_call_depth`.
#[derive(Debug)]
pub enum CheckError {
    /// The macro itself could not be read.
    Macro(MacroError),
    /// A `call` names a macro that is **not there**.
    Missing {
        /// The name the call named.
        name: String,
        /// The macro that called it.
        called_from: String,
    },
    /// The calls go **round in a circle**.
    Cycle {
        /// The names, from the macro that was checked to the one that closed
        /// the circle.
        chain: Vec<String>,
    },
    /// The calls are **deeper** than the limit.
    TooDeep {
        /// The names, from the macro that was checked to the call that was
        /// too deep.
        chain: Vec<String>,
        /// The limit that was in force.
        limit: usize,
    },
}

impl std::fmt::Display for CheckError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CheckError::Macro(e) => write!(f, "{e}"),
            CheckError::Missing { name, called_from } => {
                write!(
                    f,
                    "there is no macro named {name}, and {called_from} calls it"
                )
            }
            CheckError::Cycle { chain } => {
                write!(
                    f,
                    "the macros call each other in a circle: {}",
                    chain.join(" → ")
                )
            }
            CheckError::TooDeep { chain, limit } => write!(
                f,
                "the calls are deeper than the limit of {limit}: {}",
                chain.join(" → ")
            ),
        }
    }
}

/// Checks the calls of a macro — **the same three rules** the playback
/// engine refuses with.
///
/// The cycle is checked **before** the depth, so a circle is refused as a
/// circle and not as a call that happened to be too deep.
pub fn check_calls(store: &MacroStore, name: &str, max_depth: usize) -> Result<Check, CheckError> {
    let mut out = Check {
        name: name.to_string(),
        calls: Vec::new(),
        steps: 0,
    };
    let mut chain = vec![name.to_string()];
    walk(store, name, max_depth, &mut chain, 0, &mut out)?;
    Ok(out)
}

/// The steps of one macro, and the calls among them.
fn walk(
    store: &MacroStore,
    name: &str,
    max_depth: usize,
    chain: &mut Vec<String>,
    calls: usize,
    out: &mut Check,
) -> Result<(), CheckError> {
    let m = match store.load(name) {
        Ok(m) => m,
        Err(MacroError::NotFound { name: missing, .. }) if calls > 0 => {
            // The **caller** is the macro before this one on the way here.
            let called_from = if chain.len() >= 2 {
                chain[chain.len() - 2].clone()
            } else {
                String::new()
            };
            return Err(CheckError::Missing {
                name: missing,
                called_from,
            });
        }
        Err(other) => return Err(CheckError::Macro(other)),
    };
    for step in &m.steps {
        walk_step(store, step, max_depth, chain, calls, out)?;
    }
    Ok(())
}

/// One step, and the steps of a folder below it.
fn walk_step(
    store: &MacroStore,
    step: &Step,
    max_depth: usize,
    chain: &mut Vec<String>,
    calls: usize,
    out: &mut Check,
) -> Result<(), CheckError> {
    match step {
        Step::Keys(_) | Step::Mouse(_) | Step::Sleep(_) | Step::WaitFor { .. } => {
            out.steps += 1;
            Ok(())
        }
        Step::Paused(_) => {
            out.steps += 1;
            Ok(())
        }
        Step::Call(callee) => {
            // **The cycle check comes first.** A macro that is already on the
            // way here is a circle, and a circle is refused as a circle.
            if chain.iter().any(|n| n == callee) {
                let mut walked = chain.clone();
                walked.push(callee.clone());
                return Err(CheckError::Cycle { chain: walked });
            }
            let calls = calls + 1;
            if calls > max_depth {
                let mut walked = chain.clone();
                walked.push(callee.clone());
                return Err(CheckError::TooDeep {
                    chain: walked,
                    limit: max_depth,
                });
            }
            out.calls.push(callee.clone());
            chain.push(callee.clone());
            let result = walk(store, callee, max_depth, chain, calls, out);
            chain.pop();
            result?;
            Ok(())
        }
        Step::Folder { steps, .. } => {
            for inner in steps {
                walk_step(store, inner, max_depth, chain, calls, out)?;
            }
            Ok(())
        }
    }
}

/// `emt macro check NAME`.
pub fn check(ctx: &Ctx, name: &str) -> u8 {
    let store = match macro_store(ctx) {
        Ok(store) => store,
        Err(e) => return fault(&e, EXIT_CONFIG),
    };
    if let Err(e) = store.path_for(name) {
        return fault(&e.to_string(), EXIT_USAGE);
    }
    let max_depth = match settings(ctx) {
        Ok(settings) => settings.int_or_default("macro.max_call_depth").max(1) as usize,
        Err(e) => return fault(&e, EXIT_CONFIG),
    };
    match check_calls(&store, name, max_depth) {
        Ok(found) => {
            if ctx.json {
                let value = serde_json::json!({
                    "name": found.name,
                    "steps": found.steps,
                    "calls": found.calls,
                    "max_call_depth": max_depth,
                });
                println!(
                    "{}",
                    serde_json::to_string_pretty(&value).unwrap_or_default()
                );
            } else {
                let calls = if found.calls.is_empty() {
                    String::new()
                } else {
                    crate::i18n::t_with("cmd.macro.calls", &[("names", &found.calls.join(", "))])
                };
                println!(
                    "✓ {}",
                    crate::i18n::t_with(
                        "cmd.macro.is-fine",
                        &[
                            ("name", &found.name),
                            ("count", &found.steps.to_string()),
                            ("calls", &calls),
                        ],
                    )
                );
            }
            EXIT_OK
        }
        Err(e) => fault(&e.to_string(), EXIT_CONFIG),
    }
}

// ── the helpers ──────────────────────────────────────────────────────────────

/// The exit code of a fault of the store.
///
/// A macro that is **not there** is `5` (nothing found), and a macro that
/// **cannot be used** is `8` (the configuration is invalid).
fn macro_error_code(e: &MacroError) -> u8 {
    match e {
        MacroError::NotFound { .. } => EXIT_NOT_FOUND,
        _ => EXIT_CONFIG,
    }
}

/// The **detail** of a fault of the store — the sentence without the path.
fn detail_of(e: &MacroError) -> String {
    match e {
        MacroError::Parse { detail, .. } => detail.clone(),
        other => other.to_string(),
    }
}

/// Write a file, **atomically**, and create the directory it needs.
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
