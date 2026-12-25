//! `emt update check|install|rollback` — the updater, from the shell.
//!
//! ## What the command is
//!
//! The updater's **rules** live in [`emuterra_update`] (the manifest, the
//! signature, the decision, the staging and the rollback) and the **bytes**
//! come through [`emuterra_update::Transport`]. This module is the wiring:
//! it reads the four settings the updater needs, hands them over, and prints
//! what the rules answered.
//!
//! It is the **same** wiring the window uses, so that a check run from the
//! shell and a check run from the window reach the same answer — and the
//! rules themselves are the crate's, not this module's.
//!
//! ## The three commands
//!
//! - **`check`** — fetch the manifest, verify it, and say what it offers. The
//!   check does **not** download the build.
//! - **`install`** — fetch the manifest, download the artefact, verify it
//!   against the manifest and **stage** it. The staged file waits for the
//!   **next start**: the program that is running cannot replace itself on
//!   Windows, and a swap that happened during the run would be a swap nobody
//!   asked for.
//! - **`rollback`** — put the previous version back, when the build in place
//!   never came up.
//!
//! ## The **interlock**: nothing can be installed from a published key
//!
//! The compiled-in minisign key is still the **published test key**
//! ([`emuterra_update::key`]): its secret is in public, so **anybody** can
//! sign a manifest this build would believe — and a build installed from such
//! a manifest is a build somebody else wrote.
//!
//! So the **install** refuses while the key is the test key, and it says why.
//! The **check** still runs: reading a manifest is harmless, and the rules
//! above the socket are worth exercising. The interlock lifts the moment the
//! owner replaces the key — one line in the update crate, and nothing here
//! changes.
//!
//! ## The build without the `trust` feature
//!
//! The command **exists** in every build and says that this build has no
//! updater, because "unrecognized subcommand" would send the reader looking
//! for a typo. The same shape as `emt crash`.
//!
//! Behind the `trust` feature because the updater's crate is behind it: the
//! fast scripting build of the command line does not carry the signature
//! format and the hashing, and the **shipped** build does.

#[cfg(not(feature = "trust"))]
use crate::EXIT_CONFIG;
use crate::{Ctx, Output};
#[cfg(feature = "trust")]
use crate::{EXIT_CONFIG, EXIT_OK};

/// What the command can do.
#[derive(clap::Subcommand, Debug, Clone)]
pub enum UpdateAction {
    /// Check whether a newer version is on offer
    Check,
    /// Download the newer version and stage it for the next start
    Install,
    /// Put the previous version back
    Rollback,
}

/// Runs the command and prints what it produced.
pub fn run(ctx: &Ctx, action: &UpdateAction) -> u8 {
    output(ctx, action).print()
}

/// The command's output **without** printing it — the shape a test reads.
#[cfg(feature = "trust")]
pub fn output(ctx: &Ctx, action: &UpdateAction) -> Output {
    match action {
        UpdateAction::Check => check(ctx),
        UpdateAction::Install => install(ctx),
        UpdateAction::Rollback => rollback(ctx),
    }
}

/// The message of a build that does not have the updater.
///
/// It names the feature and says that the shipped build has it, because
/// "unrecognized subcommand" would send the reader looking for a typo.
#[cfg(not(feature = "trust"))]
pub fn output(ctx: &Ctx, action: &UpdateAction) -> Output {
    let _ = (ctx, action);
    Output::fault(
        "✗ this build of Emuterra has no updater\n  \
         this installation does not include it\n  \
         install the full release of emuterra\n",
        EXIT_CONFIG,
    )
}

// ---------------------------------------------------------------------------
// The wiring
// ---------------------------------------------------------------------------

/// The record that carries the last check and the highest version seen (the
/// freshness floor against replayed manifests).
#[cfg(feature = "trust")]
fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(feature = "trust")]
fn check_log() -> emuterra_update::CheckLog {
    emuterra_update::CheckLog::new(emuterra_session::Paths::resolve().update_check_file())
}

/// The four settings the updater reads, as the program hands them over.
///
/// The crate depends on no crate of ours, so it cannot read `settings.toml`:
/// the values are read here and handed over. The **defaults** are the
/// schema's own — `update.url` empty, `update.channel` `stable`,
/// `update.check` on, `update.check_interval_h` 24 — and they are read out of
/// the **schema**, not written here again.
#[cfg(feature = "trust")]
fn settings_of(ctx: &Ctx) -> emuterra_update::UpdateSettings {
    let settings = ctx.settings_lenient().unwrap_or_default();
    // Every value comes from the schema's own default when the file says
    // nothing: the fallbacks are not written here again.
    let channel = emuterra_update::Channel::parse(settings.str_or_default("update.channel"))
        .unwrap_or(emuterra_update::Channel::Stable);
    emuterra_update::UpdateSettings::new(
        settings.str_or_default("update.url"),
        channel,
        settings.bool_or_default("update.check"),
        settings
            .int_or_default("update.check_interval_h")
            .clamp(1, 720) as u32,
    )
}

/// The **target** the program asks the manifest for.
///
/// The manifest names one artefact per target, in its own vocabulary (the
/// target triple), and the program asks for the one it is. The answer is the
/// machine's own — there is no setting for it, because a program that
/// downloaded a build for another machine would be a program that wastes a
/// download.
#[cfg(feature = "trust")]
pub fn target_triple() -> String {
    emuterra_update::current_target()
}

/// The version that is running.
#[cfg(feature = "trust")]
fn current_version() -> Result<emuterra_update::Version, String> {
    emuterra_update::Version::parse(crate::build_info::VERSION)
        .map_err(|e| format!("the version of this build is not a version: {}", e.text))
}

/// The **staging** the updater's files wait in, and the file it stages for.
///
/// The staging is the product's own: the update crate knows nothing about
/// where the program's files are, and the program hands the area over.
#[cfg(feature = "trust")]
fn staging() -> Result<(emuterra_update::Staging, std::path::PathBuf), String> {
    let paths = emuterra_session::Paths::resolve();
    // The update replaces the **window's** file, not this command's own.
    let program = crate::cmd_launch::gui_path(None)?;
    Ok((
        emuterra_update::Staging::new(paths.updates_dir(), program.clone()),
        program,
    ))
}

/// The transport the bytes come through.
#[cfg(feature = "trust")]
fn transport() -> emuterra_update_http::HttpTransport {
    emuterra_update_http::HttpTransport::with_default_timeout()
}

/// The sentence a refusal carries, as the updater's own error says it.
#[cfg(feature = "trust")]
fn refusal(error: &emuterra_update::FetchError) -> Output {
    Output::fault(format!("✗ {error}\n"), EXIT_CONFIG)
}

/// The check — what the update server offers.
#[cfg(feature = "trust")]
fn check(ctx: &Ctx) -> Output {
    let key = match emuterra_update::key::public_key() {
        Ok(key) => key,
        Err(error) => return Output::fault(format!("✗ {error}\n"), EXIT_CONFIG),
    };
    check_with(ctx, &transport(), &key)
}

/// The check, over the **seam** — the bytes come through the transport and the
/// manifest is verified against the key the caller names.
///
/// This is the **named** seam the tests come through, for the reason the
/// update crate's own door is named: the product's door
/// ([`emuterra_update::check`]) verifies against the **compiled-in** key, and
/// the compiled-in key is still the published **test** key — whose secret is
/// in public. A test cannot sign a manifest for it, and a manifest anybody
/// can sign is not a manifest a build may come from.
///
/// So the door takes the key as an argument **here**, and the product's own
/// call passes the compiled-in one.
#[cfg(feature = "trust")]
pub fn check_with(
    ctx: &Ctx,
    transport: &impl emuterra_update::Transport,
    key: &emuterra_update::PublicKey,
) -> Output {
    let settings = settings_of(ctx);
    if !settings.is_configured() {
        return Output::fault(
            "✗ no update server is configured (`update.url` is empty)\n  \
             the program asks nobody until `update.url` names a server\n",
            EXIT_CONFIG,
        );
    }
    let current = match current_version() {
        Ok(version) => version,
        Err(reason) => return Output::fault(format!("✗ {reason}\n"), EXIT_CONFIG),
    };
    let target = target_triple();
    let result = check_log().check_with(transport, &settings, &current, &target, key, now_secs());
    match result {
        Ok(found) => {
            if ctx.json {
                let mut value = serde_json::json!({
                    "current": current.to_string(),
                    "channel": settings.channel.as_str(),
                    "target": target,
                    "status": status_of(&found.decision),
                    "reason": found.decision.reason(),
                });
                if let emuterra_update::Decision::Update { version, .. } = &found.decision {
                    value["available"] = serde_json::Value::String(version.to_string());
                }
                return Output::data(
                    format!(
                        "{}\n",
                        serde_json::to_string_pretty(&value).unwrap_or_default()
                    ),
                    EXIT_OK,
                );
            }
            Output::data(format!("{}\n", found.decision.reason()), EXIT_OK)
        }
        Err(error) => refusal(&error),
    }
}

/// The word the JSON answer carries for a decision.
#[cfg(feature = "trust")]
fn status_of(decision: &emuterra_update::Decision) -> &'static str {
    use emuterra_update::Decision::*;
    match decision {
        Update { .. } => "update",
        UpToDate => "up-to-date",
        Downgrade { .. } => "downgrade",
        OtherChannel { .. } => "other-channel",
        NeedsNewerProgram { .. } => "needs-newer-program",
        NoArtefact { .. } => "no-artefact",
        Rollback { .. } => "rollback",
    }
}

/// The install — the download, the verification and the staging.
///
/// **The interlock comes first.** While the compiled-in key is the published
/// test key, nothing is downloaded and nothing is staged: a manifest anybody
/// can sign is not a manifest a build may come from.
#[cfg(feature = "trust")]
fn install(ctx: &Ctx) -> Output {
    if emuterra_update::key::is_test_key() {
        return Output::fault(
            "✗ this build carries the published test key, and nothing may be installed \
             through it\n  \
             the key's secret is in public, so anybody can sign a manifest this build \
             would believe\n  \
             install a full release of Emuterra to update\n",
            EXIT_CONFIG,
        );
    }
    let key = match emuterra_update::key::public_key() {
        Ok(key) => key,
        Err(error) => return Output::fault(format!("✗ {error}\n"), EXIT_CONFIG),
    };
    install_with(ctx, &transport(), &key)
}

/// The install, over the **seam** — the bytes through the transport and the
/// manifest verified against the key the caller names.
///
/// The **interlock is not here**: it is in [`install`], the product's own
/// door, because it is a fact about **the binary** and not about the bytes.
#[cfg(feature = "trust")]
pub fn install_with(
    ctx: &Ctx,
    transport: &impl emuterra_update::Transport,
    key: &emuterra_update::PublicKey,
) -> Output {
    let settings = settings_of(ctx);
    if !settings.is_configured() {
        return Output::fault(
            "✗ no update server is configured (`update.url` is empty)\n",
            EXIT_CONFIG,
        );
    }
    let current = match current_version() {
        Ok(version) => version,
        Err(reason) => return Output::fault(format!("✗ {reason}\n"), EXIT_CONFIG),
    };
    let target = target_triple();
    let found =
        match check_log().check_with(transport, &settings, &current, &target, key, now_secs()) {
            Ok(found) => found,
            Err(error) => return refusal(&error),
        };
    let emuterra_update::Decision::Update { version, .. } = &found.decision else {
        // Every other decision is a refusal, and the reason is the crate's
        // own sentence.
        return Output::fault(format!("✗ {}\n", found.decision.reason()), EXIT_CONFIG);
    };
    let Some(artefact) = found.manifest.artefact(&target) else {
        return Output::fault(
            format!("✗ the manifest offers version {version} but no {target} build to install\n"),
            EXIT_CONFIG,
        );
    };
    let bytes = match emuterra_update::fetch_artefact(transport, artefact) {
        Ok(bytes) => bytes,
        Err(error) => return refusal(&error),
    };
    let (staging, _program) = match staging() {
        Ok(pair) => pair,
        Err(reason) => return Output::fault(format!("✗ {reason}\n"), EXIT_CONFIG),
    };
    match staging.stage(version, artefact, &bytes) {
        Ok(staged) => {
            if ctx.json {
                return Output::data(
                    format!(
                        "{}\n",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "status": "staged",
                            "version": version.to_string(),
                            "path": staged.path.display().to_string(),
                            "size": staged.size,
                            "sha256": staged.sha256,
                            "installed_at": "the next start",
                        }))
                        .unwrap_or_default()
                    ),
                    EXIT_OK,
                );
            }
            Output::data(
                format!(
                    "version {version} is staged and will be installed at the next start\n  \
                     {}\n",
                    staged.path.display()
                ),
                EXIT_OK,
            )
        }
        Err(error) => Output::fault(format!("✗ {error}\n"), EXIT_CONFIG),
    }
}

/// The rollback — the previous version, put back.
#[cfg(feature = "trust")]
fn rollback(ctx: &Ctx) -> Output {
    let settings = ctx.settings_lenient().unwrap_or_default();
    let keep_previous = settings.get_bool("update.keep_previous").unwrap_or(true);
    let (staging, _program) = match staging() {
        Ok(pair) => pair,
        Err(reason) => return Output::fault(format!("✗ {reason}\n"), EXIT_CONFIG),
    };
    let rollback = emuterra_update::Rollback::new(staging, keep_previous);
    match rollback.resolve() {
        Ok(outcome) => {
            if ctx.json {
                return Output::data(
                    format!(
                        "{}\n",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "status": status_of_outcome(&outcome),
                            "reason": outcome.reason(),
                            "rolled_back": outcome.rolled_back(),
                        }))
                        .unwrap_or_default()
                    ),
                    EXIT_OK,
                );
            }
            Output::data(format!("{}\n", outcome.reason()), EXIT_OK)
        }
        Err(error) => Output::fault(format!("✗ {error}\n"), EXIT_CONFIG),
    }
}

/// The word the JSON answer carries for a rollback's outcome.
#[cfg(feature = "trust")]
fn status_of_outcome(outcome: &emuterra_update::Outcome) -> &'static str {
    use emuterra_update::Outcome::*;
    match outcome {
        Nothing => "nothing",
        Kept { .. } => "kept",
        RolledBack { .. } => "rolled-back",
        NoPrevious { .. } => "no-previous",
    }
}
