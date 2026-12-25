//! `emt doctor` and `emt diagnostics bundle` — **what this
//! installation is**, and a file a person can attach to a support request.
//!
//! ## What the doctor answers
//!
//! Four questions, in this order:
//!
//! 1. **Which build is this?** The version, the commit, the build date and the
//!    SSH stack's version — the four facts a bug report needs. The first three
//!    are compiled in by the crate's build script
//!    ([`build_info`](crate::build_info)); the clock is never read, so the
//!    answer is the same in every copy of the binary.
//! 2. **Where does this program put its files?** **Every** path it knows, and
//!    **which one is missing** — a doctor that lists what is there and says
//!    nothing about what is absent is half a doctor.
//! 3. **What is the renderer and which credential store is in force?** Both
//!    are **settings**, and the doctor reads them out of the file.
//! 4. **Is anything wrong?** The notes the settings file itself raised.
//!
//! ## The one rule the paths follow
//!
//! **No home path and no secret** in anything this module prints or writes.
//! A diagnostics bundle is a file a person sends to somebody else, and a file
//! that carries `/home/somebody` leaks the person's user name and their
//! directory layout. A path is therefore shown **relative to the home**
//! (`~/.config/emuterra/settings.toml`) or, when it is not under the home, as
//! **its last two segments** (`emuterra/settings.toml`).
//!
//! The rule is [`redact_path`], it is **one** function, and the command and
//! the bundle both go through it — so the two cannot disagree about what a
//! path looks like.
//!
//! **On Windows** the home-relative path is spelled the way Windows spells it
//! — `%APPDATA%\emuterra\settings.toml`, `%LOCALAPPDATA%\…`,
//! `%USERPROFILE%\.ssh\config` — because `~/AppData/Roaming/emuterra` is
//! neither the `~` of the rule nor a path Windows shows anywhere. The **user
//! name is still not printed**: the folder is named, not the person.
//!
//! ## What is **not** in the bundle
//!
//! **No file's contents.** The bundle holds the *facts* about the
//! installation and not one byte of the settings file, the bookmarks, the
//! vault or a key. A secret cannot leak out of a file the bundle never opens.

use crate::build_info;
use crate::{Ctx, Output, EXIT_GENERAL, EXIT_OK};
use emuterra_session::{Paths, Settings};
use std::path::{Path, PathBuf};

/// The name of the file **inside** the bundle.
pub const BUNDLE_ENTRY: &str = "emuterra-doctor.txt";

/// One path the program knows, and whether it is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathFact {
    /// What the path is — the name the report and the bundle print.
    pub name: &'static str,
    /// The path as it is shown: relative to the home, or its last two
    /// segments.
    pub shown: String,
    /// Whether the path is there.
    pub present: bool,
}

/// The whole answer: the build, the settings in force and every path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The version of this program.
    pub version: String,
    /// The commit it was built from — `unknown` when there was none.
    pub git_sha: String,
    /// The date of the build — `unknown` when `SOURCE_DATE_EPOCH` was not set.
    pub build_date: String,
    /// The version of the SSH stack.
    pub russh: String,
    /// The version of the settings schema.
    pub schema: u32,
    /// The operating system.
    pub platform: String,
    /// The architecture.
    pub arch: String,
    /// Which renderer the window draws with (`ui.renderer`).
    pub renderer: String,
    /// Which credential store is in force (`secrets.backend`).
    pub store: String,
    /// Every path the program knows.
    pub paths: Vec<PathFact>,
    /// What the settings file itself said about itself.
    pub notes: Vec<String>,
}

/// The path as it is shown to a person and written into a bundle.
///
/// Two rules, in this order:
///
/// * a path **under the home** is shown relative to it — `~/…`, which is what
///   a person would type on a command line to open the file;
/// * a path **outside** the home is shown as **its last two segments** — the
///   parent and the name — because the full path may carry somebody else's
///   user name (`/home/somebody/…`) and a bundle is a file that travels.
///
/// A home that is not known (`None`) or empty is **not** a home: the second
/// rule answers, and the path is not silently shortened to `~/…`.
///
/// ## The Windows spelling
///
/// `~/AppData/Roaming/emuterra` is neither the `~` of the rule nor a path
/// Windows shows anywhere: a person on Windows reads `~` as a shell's home
/// shorthand and never sees `AppData\Roaming` written under it. So **on
/// Windows** the home-relative path is spelled the way Windows spells it —
/// `%APPDATA%\emuterra`, `%LOCALAPPDATA%\emuterra`, `%USERPROFILE%\.ssh` —
/// and the separator is the Windows one.
///
/// The **user name is still not printed**: `%APPDATA%` is the folder Windows
/// itself names, and it is the same privacy the `~` of the first rule keeps —
/// the doctor's output travels in a bundle.
pub fn redact_path(path: &Path, home: Option<&Path>) -> String {
    let separator = if cfg!(windows) { "\\" } else { "/" };
    if let Some(home) = home.filter(|h| !h.as_os_str().is_empty()) {
        if let Ok(rest) = path.strip_prefix(home) {
            let rest = rest.to_string_lossy().replace('\\', "/");
            let rest = rest.trim_start_matches('/');
            if cfg!(windows) {
                let (folder, tail) = windows_folder(rest);
                if tail.is_empty() {
                    return folder;
                }
                return format!("{folder}{separator}{tail}");
            }
            if rest.is_empty() {
                return String::from("~/");
            }
            return format!("~/{rest}");
        }
    }
    let mut segments: Vec<String> = Vec::new();
    if let Some(name) = path.file_name() {
        segments.push(name.to_string_lossy().into_owned());
    }
    if let Some(parent) = path.parent() {
        if let Some(dir) = parent.file_name() {
            segments.insert(0, dir.to_string_lossy().into_owned());
        }
    }
    if segments.is_empty() {
        path.to_string_lossy().into_owned()
    } else {
        segments.join(separator)
    }
}

/// The **Windows folder** a home-relative path sits in, and the rest of it.
///
/// The three folders are the ones Windows itself names: the roaming
/// `%APPDATA%`, the local `%LOCALAPPDATA%` and the profile `%USERPROFILE%`.
/// A path that is in none of them is under the profile, and the profile is
/// what the rest of the path hangs off.
///
/// The paths are compared with `/` — the caller has already made the
/// separators one kind, so the comparison is the same on both platforms.
fn windows_folder(rest: &str) -> (String, String) {
    for (folder, name) in [
        ("AppData/Roaming", "%APPDATA%"),
        ("AppData/Local", "%LOCALAPPDATA%"),
    ] {
        if let Some(tail) = rest.strip_prefix(folder) {
            let tail = tail.trim_start_matches('/');
            return (name.to_string(), tail.replace('/', "\\"));
        }
    }
    ("%USERPROFILE%".to_string(), rest.replace('/', "\\"))
}

/// A note of the settings file with the **value** it quotes taken out.
///
/// The settings file says things like
/// ``…/settings.toml: `ui.renderer` = `not-a-renderer` is not allowed`` — and
/// the value in such a note is **a value the person wrote**. The doctor is
/// meant to be pasted into a support request, so a value is never carried
/// into it: the note keeps the **key** (which is the fact that matters) and
/// the value becomes `«redacted»`.
///
/// A note that quotes **no** value — an unknown setting, a profile that is
/// not a table — is left as it is: there is nothing in it to take out.
pub fn redact_note(note: &str) -> String {
    let parts: Vec<&str> = note.split('`').collect();
    // `key` = `value` — four parts and the third is the `=`.
    if parts.len() >= 4 && parts[2].trim() == "=" {
        let mut out = String::from(parts[0]);
        out.push('`');
        out.push_str(parts[1]);
        out.push_str("` = `«redacted»`");
        for part in &parts[4..] {
            out.push('`');
            out.push_str(part);
        }
        return out;
    }
    note.to_string()
}

/// One path the program knows — the full one and the one that is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PathEntry {
    /// What the path is — the name the report and the bundle print.
    name: &'static str,
    /// The path itself.
    full: PathBuf,
    /// The path as it is shown: relative to the home, or its last two
    /// segments.
    shown: String,
    /// Whether the path is there.
    present: bool,
}

/// The paths the program knows, with what is there and what is not.
///
/// The list is **the program's own** — every path comes out of [`Paths`], and
/// there is no second list of paths anywhere.
fn path_entries(
    paths: &Paths,
    settings: &Settings,
    settings_file: &Path,
    home: Option<&Path>,
) -> Vec<PathEntry> {
    let entries: [(&'static str, PathBuf); 19] = [
        ("config directory", paths.config.clone()),
        ("data directory", paths.data.clone()),
        ("cache directory", paths.cache.clone()),
        // The settings file **in force** — the one `--config` named, and not
        // the one the paths name: a doctor that reported a file the run does
        // not read would be a doctor that lies about the installation.
        ("settings", settings_file.to_path_buf()),
        ("bookmarks", paths.bookmarks_file()),
        ("session presets", paths.presets_file()),
        ("vault", paths.vault_file()),
        ("ai profiles", paths.ai_file()),
        ("syntax definitions", paths.syntax_dir()),
        // The **override catalogues** — the person's own files beside the
        // settings file. They are a directory like the syntax ones, and a note
        // about a file in it names the directory the way the syntax note does.
        ("override catalogues", paths.i18n_dir()),
        ("shell integration", paths.shell_integration_dir()),
        ("scrollback", paths.scrollback_dir()),
        ("layout", paths.layout_file()),
        ("runtime directory", paths.runtime_dir()),
        ("logs", paths.logs_dir()),
        ("transfers journal", paths.transfers_journal(settings)),
        ("ipc socket", paths.ipc_socket(settings)),
        ("instance lock", paths.instance_lock_file()),
        ("ssh config", paths.ssh_config_file()),
    ];
    entries
        .iter()
        .map(|(name, path)| PathEntry {
            name,
            full: path.clone(),
            shown: redact_path(path, home),
            present: path.exists(),
        })
        .collect()
}

/// A note with **no full path** in it.
///
/// The settings file's own warnings name the file they are about — and that
/// name is the **full** path whenever the file is not under the user's home
/// directory (a temporary directory, a portable copy on a stick). A note that
/// carries it would put a home path into a file that travels, so every path
/// the doctor knows is replaced by the form the doctor shows.
fn redact_paths(note: &str, entries: &[PathEntry], home: Option<&Path>) -> String {
    let mut out = note.to_string();
    for entry in entries {
        let full = entry.full.to_string_lossy();
        if !full.is_empty() {
            out = out.replace(full.as_ref(), &entry.shown);
        }
        // The directory the file is in travels with it: a note that names the
        // directory names the home under it.
        if let Some(parent) = entry.full.parent() {
            let parent_full = parent.to_string_lossy();
            if !parent_full.is_empty() && parent_full != full.as_ref() {
                let parent_shown = redact_path(parent, home);
                out = out.replace(parent_full.as_ref(), &parent_shown);
            }
        }
    }
    out
}

/// The same context with **another** settings file.
///
/// The settings are read through the **one loader** of this crate
/// (`Ctx::settings`) — a command that read the file on its own would be a
/// second answer to "what is in force" — and the loader reads the file the
/// context names. The doctor names the file the **paths** name when the
/// context names none, so the context is copied with that file in it.
fn ctx_with_settings_file(ctx: &Ctx, file: &Path) -> Ctx {
    Ctx {
        json: ctx.json,
        ssh_config: ctx.ssh_config.clone(),
        settings_path: Some(file.to_path_buf()),
        bookmarks_path: ctx.bookmarks_path.clone(),
        vault_path: ctx.vault_path.clone(),
        profile: ctx.profile.clone(),
        quiet: ctx.quiet,
        verbose: ctx.verbose,
        yes: ctx.yes,
        timeout: ctx.timeout,
        color: ctx.color,
    }
}

/// The settings **in force** — the file the run reads, with the profile
/// applied.
///
/// The file is the one the context names, and the one the paths name when the
/// context names none. A file that cannot be read is the **default** values
/// and a note: a doctor that refuses to answer because the preferences file
/// is broken is a doctor that answers nothing.
fn settings_in_force(ctx: &Ctx, paths: &Paths, notes: &mut Vec<String>) -> (Settings, PathBuf) {
    let file = ctx
        .settings_path
        .clone()
        .unwrap_or_else(|| paths.settings_file());
    let settings = match ctx_with_settings_file(ctx, &file).settings() {
        Ok(settings) => settings,
        Err(e) => {
            notes.push(format!("the settings could not be read: {e}"));
            Settings::default()
        }
    };
    for warning in settings.warnings() {
        notes.push(warning.clone());
    }
    // The **override catalogues' problems** — the lines of the person's own
    // file the reader could not use. They are notes like the settings' own
    // warnings, and they are the only way the person hears that their
    // correction did not happen.
    let language = emuterra_session::i18n::language_from_settings(&settings);
    for problem in
        emuterra_session::i18n::Translator::override_problems(&language, &paths.i18n_dir())
    {
        notes.push(problem.to_string());
    }
    (settings, file)
}

/// The report — the whole answer, computed and not printed.
pub fn report(ctx: &Ctx, paths: &Paths, home: Option<&Path>) -> Report {
    let mut notes: Vec<String> = Vec::new();
    let (settings, settings_file) = settings_in_force(ctx, paths, &mut notes);
    // The **binary's own size** (`log.max_binary_mb`): the bound is the
    // settings' own, and the doctor is where a person looks to see whether
    // the program is over it.
    if let Some(note) = binary_size_note(&settings) {
        notes.push(note);
    }
    let entries = path_entries(paths, &settings, &settings_file, home);
    // A note quotes the **value** the person wrote and names the **file** it
    // is about — and that name is the full path whenever the file is not
    // under the home directory. The notes are therefore redacted twice: the
    // value first, the path after the paths are known.
    let notes: Vec<String> = notes
        .iter()
        .map(|note| redact_paths(&redact_note(note), &entries, home))
        .collect();
    Report {
        version: build_info::VERSION.to_string(),
        git_sha: build_info::GIT_SHA.to_string(),
        build_date: build_info::BUILD_DATE.to_string(),
        russh: build_info::RUSSH_VERSION.to_string(),
        schema: build_info::SCHEMA,
        platform: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        renderer: settings.str_or_default("ui.renderer").to_string(),
        store: settings.str_or_default("secrets.backend").to_string(),
        paths: entries
            .iter()
            .map(|entry| PathFact {
                name: entry.name,
                shown: entry.shown.clone(),
                present: entry.present,
            })
            .collect(),
        notes,
    }
}

/// The **note** about the program's own size — `None` when it is within the
/// bound.
///
/// The bound is `log.max_binary_mb`: the schema's own default **is** the
/// bound the budget table's `cli_binary_size` row uses, and the doctor says
/// the same thing about the same number.
///
/// A note and not a failure: the doctor answers, and the answer is a fact —
/// the program is over the bound, and the person decides what to do about it.
fn binary_size_note(settings: &Settings) -> Option<String> {
    let bound = emuterra_session::logging::LogConfig::from_settings(settings).max_binary_bytes;
    let size = std::env::current_exe()
        .ok()
        .and_then(|path| std::fs::metadata(path).ok())
        .map(|meta| meta.len())?;
    if size <= bound {
        return None;
    }
    Some(format!(
        "the program is {}.{} MiB, over the bound of {} MiB (`log.max_binary_mb`)",
        size / (1024 * 1024),
        (size % (1024 * 1024)) / (1024 * 1024 / 10),
        bound / (1024 * 1024)
    ))
}

/// The report as **text** — what the command prints and what the bundle
/// holds.
///
/// The text is the **one** rendering: the bundle holds these bytes, so a fact
/// that is in the bundle is in the report and a fact that is in the report is
/// in the bundle.
pub fn report_text(report: &Report) -> String {
    let mut out = String::new();
    // The same line `emt version` prints — and it is built out of the
    // **report's own** fields, so the two doors cannot say different things.
    out.push_str(&format!(
        "emt {} (sha {}, built {}, russh {}, schema {})\n",
        report.version, report.git_sha, report.build_date, report.russh, report.schema,
    ));
    out.push_str(&format!("platform: {}/{}\n", report.platform, report.arch));
    out.push_str(&format!("renderer: {}\n", report.renderer));
    out.push_str(&format!("credential store: {}\n", report.store));
    out.push_str("\npaths\n");
    for fact in &report.paths {
        out.push_str(&format!(
            "  {:<22} {:<40} {}\n",
            fact.name,
            fact.shown,
            if fact.present { "present" } else { "missing" }
        ));
    }
    if !report.notes.is_empty() {
        out.push_str("\nnotes\n");
        for note in &report.notes {
            out.push_str(&format!("  {note}\n"));
        }
    }
    out
}

/// The report as a **JSON document** — a stable contract for a script.
pub fn report_json(report: &Report) -> serde_json::Value {
    serde_json::json!({
        "name": "emuterra",
        "version": report.version,
        "git_sha": report.git_sha,
        "build_date": report.build_date,
        "russh": report.russh,
        "schema": report.schema,
        "platform": report.platform,
        "arch": report.arch,
        "renderer": report.renderer,
        "credential_store": report.store,
        "paths": report.paths.iter().map(|f| serde_json::json!({
            "name": f.name,
            "path": f.shown,
            "present": f.present,
        })).collect::<Vec<_>>(),
        "notes": report.notes,
    })
}

/// `emt doctor` — the report, printed.
pub fn output(ctx: &Ctx) -> Output {
    let paths = Paths::resolve();
    let home = emuterra_sshconf::home_dir();
    let report = report(ctx, &paths, home.as_deref());
    if ctx.json {
        Output::data(
            serde_json::to_string_pretty(&report_json(&report)).unwrap_or_default(),
            EXIT_OK,
        )
    } else {
        Output::data(report_text(&report), EXIT_OK)
    }
}

/// `emt doctor` — the report, printed, and the exit code.
pub fn run(ctx: &Ctx) -> u8 {
    output(ctx).print()
}

/// The action of `emt diagnostics`.
#[derive(Clone, Debug, PartialEq, Eq, clap::Subcommand)]
pub enum DiagnosticsAction {
    /// Write a diagnostics bundle — a zip with the report in it
    Bundle {
        /// The file to write
        #[arg(value_name = "PATH")]
        path: PathBuf,
    },
}

/// `emt diagnostics <action>`.
pub fn run_diagnostics(ctx: &Ctx, action: &DiagnosticsAction) -> u8 {
    match action {
        DiagnosticsAction::Bundle { path } => {
            let paths = Paths::resolve();
            let home = emuterra_sshconf::home_dir();
            write_bundle(ctx, &paths, home.as_deref(), path).print()
        }
    }
}

/// The **bytes** of the bundle: a zip with the report in it.
///
/// The zip is written **by hand** — a stored (uncompressed) entry and a
/// hand-written CRC-32 — because a diagnostics bundle must not add a package
/// to the program's closure, and a bundle of a few kilobytes does not need a
/// compressor. The **date** inside the zip is a fixed one (1980-01-01), so two
/// bundles of the same installation are the same bytes: the bundle must not
/// read the clock either.
pub fn bundle_bytes(report: &Report) -> Vec<u8> {
    zip_with_one_file(BUNDLE_ENTRY, report_text(report).as_bytes())
}

/// Writes the bundle to `file` and answers what happened.
///
/// The file is written with the **atomic write** the rest of the program uses
/// (`emuterra-fsutil`), so a bundle that is interrupted is not a half-written
/// file that looks whole.
pub fn write_bundle(ctx: &Ctx, paths: &Paths, home: Option<&Path>, file: &Path) -> Output {
    let report = report(ctx, paths, home);
    let bytes = bundle_bytes(&report);
    match emuterra_fsutil::write_atomic_detailed(file, &bytes) {
        Ok(()) => {
            if ctx.json {
                Output::data(
                    serde_json::to_string_pretty(&serde_json::json!({
                        "bundle": file.display().to_string(),
                        "entry": BUNDLE_ENTRY,
                    }))
                    .unwrap_or_default(),
                    EXIT_OK,
                )
            } else {
                Output::data(format!("{}\n", file.display()), EXIT_OK)
            }
        }
        Err(e) => Output::fault(
            format!("✗ the bundle could not be written: {e}\n"),
            EXIT_GENERAL,
        ),
    }
}

/// The CRC-32 of the zip format (IEEE, reflected).
///
/// The polynomial and the table are the zip specification's own, and the
/// arithmetic is written out because a diagnostics bundle must not add a
/// package to the program's closure.
fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// A zip with **one** stored (uncompressed) file in it.
///
/// The structure is the zip specification's: a local header, the file's bytes,
/// a central directory and the end-of-central-directory record. The sizes and
/// the checksum are the file's own, and the timestamp is a **fixed** one — the
/// zip format's own epoch (1980-01-01) — because a bundle that carried the
/// build's clock would not be reproducible.
pub fn zip_with_one_file(name: &str, content: &[u8]) -> Vec<u8> {
    let name_bytes = name.as_bytes();
    let crc = crc32(content);
    let size = content.len() as u32;

    let mut out: Vec<u8> = Vec::with_capacity(content.len() + 200);
    // The local file header.
    out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes()); // the version needed
    out.extend_from_slice(&0u16.to_le_bytes()); // the flags
    out.extend_from_slice(&0u16.to_le_bytes()); // the method: stored
    out.extend_from_slice(&0u16.to_le_bytes()); // the time: midnight
    out.extend_from_slice(&0x0021u16.to_le_bytes()); // the date: 1980-01-01
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // no extra field
    out.extend_from_slice(name_bytes);
    // The file's own bytes.
    out.extend_from_slice(content);

    // The central directory.
    let central_offset = out.len() as u32;
    out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
    out.extend_from_slice(&20u16.to_le_bytes()); // the version made by
    out.extend_from_slice(&20u16.to_le_bytes()); // the version needed
    out.extend_from_slice(&0u16.to_le_bytes()); // the flags
    out.extend_from_slice(&0u16.to_le_bytes()); // the method: stored
    out.extend_from_slice(&0u16.to_le_bytes()); // the time
    out.extend_from_slice(&0x0021u16.to_le_bytes()); // the date
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // no extra field
    out.extend_from_slice(&0u16.to_le_bytes()); // no comment
    out.extend_from_slice(&0u16.to_le_bytes()); // the disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // the internal attributes
    out.extend_from_slice(&0u32.to_le_bytes()); // the external attributes
    out.extend_from_slice(&0u32.to_le_bytes()); // the local header's offset
    out.extend_from_slice(name_bytes);
    let central_size = out.len() as u32 - central_offset;

    // The end of the central directory.
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // the disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // the disk with the directory
    out.extend_from_slice(&1u16.to_le_bytes()); // the entries on this disk
    out.extend_from_slice(&1u16.to_le_bytes()); // the entries in total
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // no comment
    out
}
