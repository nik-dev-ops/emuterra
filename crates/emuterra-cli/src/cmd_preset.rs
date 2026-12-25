//! `emt bookmark preset save|apply|ls|rm` — the **session presets**.
//!
//! ## What a preset is
//!
//! A named set of **session settings** that new bookmarks start from: the
//! authentication mode, whether the password is remembered, the old
//! algorithms, the private key and the syntax definition. It never carries
//! the host's identity — the host, the user, the port and the name say
//! *which* host, and a preset says *how* the session behaves.
//!
//! ## Where they live
//!
//! `presets.toml`, **beside** `bookmarks.toml` — and the separation is the
//! rule the feature rests on: the two files are written by different code and
//! there is no path from the presets to the bookmarks, so saving a preset
//! **cannot** change a bookmark. The argument is in
//! `crates/emuterra-session/src/presets.rs`.
//!
//! ## The four commands
//!
//! * `save <name> --from <alias>` — capture the session's settings of a host.
//! * `apply <name>` — make it **the preset new sessions get**.
//! * `ls` — the presets, and which one is the default.
//! * `rm <name>` — remove one.
//!
//! ## The output is **computed** and then printed
//!
//! `output` hands back the text and the exit code, and `run` prints them —
//! the same shape as `cmd_password` and `cmd_known_hosts`. "A preset never
//! prints a secret" is a claim about bytes, and a claim about bytes cannot be
//! checked by a test that cannot see them.

use std::path::PathBuf;

use emuterra_session::presets::{presets_file_beside, Preset, PresetStore};
use emuterra_session::{ConfigError, Settings};

use crate::{Ctx, Output, PresetAction, EXIT_CONFIG, EXIT_NOT_FOUND, EXIT_OK};

/// The store of the presets — the file **beside** the bookmarks file.
///
/// The path is derived and not taken from the command line: the presets are
/// the person's own file and it lives where their bookmarks live. A
/// `--presets` flag would be a second name for the same thing.
fn store(ctx: &Ctx) -> Result<PresetStore, ConfigError> {
    let bookmarks = ctx.bookmarks_path.clone().ok_or_else(|| {
        ConfigError::Io(
            "cannot determine the bookmarks path; pass --bookmarks with the path to \
             bookmarks.toml"
                .to_string(),
        )
    })?;
    let settings = ctx.settings_path.clone().ok_or_else(|| {
        ConfigError::Io(
            "cannot determine the settings path; pass --config with the path to \
             settings.toml"
                .to_string(),
        )
    })?;
    Ok(PresetStore::with_settings(
        presets_file_beside(&bookmarks),
        settings,
    ))
}

/// The ssh config the capture reads.
fn ssh_config(ctx: &Ctx) -> PathBuf {
    ctx.ssh_config
        .clone()
        .unwrap_or_else(|| emuterra_session::Paths::resolve().ssh_config_file())
}

/// The settings the capture reads.
///
/// Through **the one loader** ([`Ctx::settings_lenient`]), so that a
/// `--profile` reaches the capture like it reaches every other command.
fn settings(ctx: &Ctx) -> Result<Settings, crate::SettingsError> {
    ctx.settings_lenient()
}

/// The command, without printing anything.
pub fn output(ctx: &Ctx, action: PresetAction) -> Output {
    let store = match store(ctx) {
        Ok(s) => s,
        Err(e) => return fault(&e),
    };
    match action {
        PresetAction::Save { name, from } => save(ctx, &store, &name, &from),
        PresetAction::Apply { name } => apply(ctx, &store, &name),
        PresetAction::Ls => list(ctx, &store),
        PresetAction::Rm { name } => remove(ctx, &store, &name),
    }
}

/// The command, printed.
pub fn run(ctx: &Ctx, action: PresetAction) -> u8 {
    output(ctx, action).print()
}

// ── save ───────────────────────────────────────────────────────────────────

/// Saves a host's session settings as a preset.
fn save(ctx: &Ctx, store: &PresetStore, name: &str, from: &str) -> Output {
    if name.trim().is_empty() {
        return Output::fault("✗ a preset needs a name", crate::EXIT_USAGE);
    }
    let Some(bookmarks) = ctx.bookmarks_path.clone() else {
        return Output::fault(
            "✗ cannot determine the bookmarks path; pass --bookmarks with the path to \
             bookmarks.toml",
            EXIT_CONFIG,
        );
    };
    let mut preset = match emuterra_session::presets::capture(
        from,
        &ssh_config(ctx),
        &bookmarks,
        &match settings(ctx) {
            Ok(s) => s,
            Err(e) => return Output::fault(format!("✗ {e}"), EXIT_CONFIG),
        },
    ) {
        Ok(p) => p,
        Err(e) => {
            return Output::fault(
                format!("✗ {e}"),
                match e {
                    emuterra_session::presets::CaptureError::UnknownHost { .. } => {
                        crate::EXIT_USAGE
                    }
                    emuterra_session::presets::CaptureError::Config(_) => EXIT_CONFIG,
                },
            )
        }
    };
    preset.name = name.to_string();

    if preset.is_empty() {
        return Output::fault(
            format!("✗ there is nothing to save in the session settings of `{from}`"),
            crate::EXIT_USAGE,
        );
    }

    let all = match store.save_preset(preset.clone()) {
        Ok(v) => v,
        Err(e) => return fault(&e),
    };

    if ctx.json {
        let json = serde_json::json!({
            "path": store.path.display().to_string(),
            "preset": record(&preset, false),
            "total": all.len(),
        });
        Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&json).unwrap_or_default()
            ),
            EXIT_OK,
        )
    } else {
        Output::data(
            format!(
                "✓ preset `{}` saved in {}\n",
                preset.name,
                emuterra_session::display_path(&store.path)
            ),
            EXIT_OK,
        )
    }
}

// ── apply ──────────────────────────────────────────────────────────────────

/// Makes a preset the one **new** sessions get.
fn apply(ctx: &Ctx, store: &PresetStore, name: &str) -> Output {
    let preset = match store.preset(name) {
        Ok(Some(p)) => p,
        Ok(None) => return Output::fault(format!("✗ no preset named `{name}`"), EXIT_NOT_FOUND),
        Err(e) => return fault(&e),
    };
    if let Err(e) = store.set_default(name) {
        return fault(&e);
    }

    if ctx.json {
        let json = serde_json::json!({
            "path": store.path.display().to_string(),
            "preset": record(&preset, true),
            "default": name,
        });
        Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&json).unwrap_or_default()
            ),
            EXIT_OK,
        )
    } else {
        let mut text = format!(
            "✓ preset `{}` is now the default for new sessions\n",
            preset.name
        );
        for line in the_values(&preset) {
            text.push_str(&format!("  {line}\n"));
        }
        text.push_str("  the bookmarks that already exist are not changed\n");
        Output::data(text, EXIT_OK)
    }
}

// ── ls ─────────────────────────────────────────────────────────────────────

/// Lists the presets and which one new sessions get.
fn list(ctx: &Ctx, store: &PresetStore) -> Output {
    let (all, default) = match (store.presets(), store.default_name()) {
        (Ok(all), Ok(default)) => (all, default),
        (Err(e), _) | (_, Err(e)) => return fault(&e),
    };

    if ctx.json {
        let arr: Vec<serde_json::Value> = all
            .iter()
            .map(|p| record(p, default.as_deref() == Some(p.name.as_str())))
            .collect();
        return Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&serde_json::Value::Array(arr)).unwrap_or_default()
            ),
            EXIT_OK,
        );
    }

    if all.is_empty() {
        return Output {
            stdout: String::new(),
            stderr: format!(
                "No presets in {}\n  save one: emt bookmark preset save <name> --from \
                 <alias>",
                emuterra_session::display_path(&store.path)
            ),
            code: EXIT_OK,
        };
    }

    let mut text = format!(
        "{} preset{} from {}\n\n",
        all.len(),
        if all.len() == 1 { "" } else { "s" },
        emuterra_session::display_path(&store.path)
    );
    for p in &all {
        let marker = if default.as_deref() == Some(p.name.as_str()) {
            " (default)"
        } else {
            ""
        };
        text.push_str(&format!("  {}{}\n", p.name, marker));
        for line in the_values(p) {
            text.push_str(&format!("    {line}\n"));
        }
    }
    Output::data(text, EXIT_OK)
}

// ── rm ─────────────────────────────────────────────────────────────────────

/// Removes a preset.
fn remove(ctx: &Ctx, store: &PresetStore, name: &str) -> Output {
    let before = match store.presets() {
        Ok(v) => v,
        Err(e) => return fault(&e),
    };
    if !before.iter().any(|p| p.name == name) {
        return Output::fault(format!("✗ no preset named `{name}`"), EXIT_NOT_FOUND);
    }
    let after = match store.remove_preset(name) {
        Ok(v) => v,
        Err(e) => return fault(&e),
    };

    if ctx.json {
        let json = serde_json::json!({
            "path": store.path.display().to_string(),
            "removed": name,
            "total": after.len(),
        });
        Output::data(
            format!(
                "{}\n",
                serde_json::to_string_pretty(&json).unwrap_or_default()
            ),
            EXIT_OK,
        )
    } else {
        Output::data(
            format!(
                "✓ preset `{name}` removed from {}",
                emuterra_session::display_path(&store.path)
            ),
            EXIT_OK,
        )
    }
}

// ── the shared parts ───────────────────────────────────────────────────────

/// The values a preset carries, one per line.
///
/// The absent ones are listed as **"—"** and not left out: a person reading
/// the list has to see that the preset says nothing about them, and a line
/// that is missing is a line nobody can read the absence of.
fn the_values(p: &Preset) -> Vec<String> {
    let mut v = Vec::new();
    v.push(format!(
        "{:<18} {}",
        "auth mode",
        p.auth_mode.as_deref().unwrap_or("—")
    ));
    v.push(format!(
        "{:<18} {}",
        "remember password",
        match p.auth_remember {
            Some(true) => "yes",
            Some(false) => "no",
            None => "—",
        }
    ));
    v.push(format!(
        "{:<18} {}",
        "legacy algorithms",
        match p.legacy_algorithms {
            Some(true) => "yes",
            Some(false) => "no",
            None => "—",
        }
    ));
    v.push(format!(
        "{:<18} {}",
        "identity file",
        p.identity_file.as_deref().unwrap_or("—")
    ));
    v.push(format!(
        "{:<18} {}",
        "syntax",
        p.syntax.as_deref().unwrap_or("—")
    ));
    v
}

/// One preset as JSON — a **stable contract**.
fn record(p: &Preset, is_default: bool) -> serde_json::Value {
    serde_json::json!({
        "name": p.name,
        "default": is_default,
        "auth_mode": p.auth_mode,
        "auth_remember": p.auth_remember,
        "legacy_algorithms": p.legacy_algorithms,
        "identity_file": p.identity_file,
        "syntax": p.syntax,
    })
}

/// The message for a fault, and the code that goes with it.
///
/// The **code** comes from the kind of the fault and never from the English of
/// the message: a name that is not there is "not found" (5), and a file that
/// cannot be written is a configuration fault (8).
fn fault(e: &ConfigError) -> Output {
    let code = match e {
        ConfigError::UnknownPreset { .. } => EXIT_NOT_FOUND,
        _ => EXIT_CONFIG,
    };
    Output::fault(format!("✗ {e}"), code)
}

/// The preset of that name, if the caller named one.
///
/// Used by `bookmark add --preset`: the flag names a preset, and a name that
/// is not there is the same fault as in `preset apply`.
pub fn the_preset(ctx: &Ctx, name: &str) -> Result<Preset, ConfigError> {
    let store = store(ctx)?;
    store
        .preset(name)?
        .ok_or_else(|| ConfigError::UnknownPreset {
            name: name.to_string(),
        })
}

/// The preset **new sessions get**, if there is one.
///
/// `None` is not a fault: most machines have no presets, and a command that
/// treats "there is no default preset" as an error would refuse to add a
/// bookmark on a machine that has never saved one.
pub fn the_default_preset(ctx: &Ctx) -> Result<Option<Preset>, ConfigError> {
    let store = store(ctx)?;
    store.default_preset()
}
