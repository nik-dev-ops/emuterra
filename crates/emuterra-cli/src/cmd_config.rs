use crate::{settings_fault, ConfigAction, Ctx, SettingsError, EXIT_CONFIG, EXIT_OK, EXIT_USAGE};
use emuterra_session::{ConfigError, Settings};

/// `emt config get|set|list|dump-schema` — the settings from the schema in
/// the code.
///
/// ## The profile
///
/// Three rules, and each of them is a **decision**:
///
/// * `get` and `list` show the **effective** value — the base value with the
///   profile in force applied on top — and they **say** which keys the profile
///   decided, because a value that came from somewhere else is a value a person
///   has to know the origin of;
/// * `set` is **refused** under a profile (exit `2`): `config set` writes the
///   base value, and a person who named a profile means the profile's value —
///   writing the base one under their feet changes the wrong thing silently;
/// * a profile that is not there is a fault (exit `8`) and the message names
///   the profiles that are.
pub fn run(ctx: &Ctx, action: ConfigAction) -> u8 {
    match action {
        ConfigAction::DumpSchema => {
            print!("{}", Settings::default().dump_schema());
            EXIT_OK
        }
        ConfigAction::List { section } => {
            let s = match load(ctx) {
                Ok(s) => s,
                Err(e) => return settings_fault(&e),
            };
            // **The section is a filter over the same list**, and the table it comes
            // from is the window's own (`emuterra_session::sections`) — so the shell and
            // the settings page cannot disagree about which keys are in *SSH*.
            let keys: Option<Vec<&'static str>> = match section {
                None => None,
                Some(name) => match emuterra_session::sections::canonical_section(&name) {
                    Some(section) => Some(emuterra_session::sections::section_keys(section)),
                    None => return unknown_section(&name),
                },
            };
            // The listing is walked in the **section's** order (its groups, then the schema's order inside each) and not in the order
            // `Settings::list` hands the values over (which is alphabetical): a person
            // reading the shell's listing and the window's section is reading the same
            // list, and a list in two orders is two lists.
            let rows: Vec<(String, toml::Value)> = match &keys {
                None => s
                    .list()
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
                Some(keys) => keys
                    .iter()
                    .filter_map(|k| s.get(k).map(|v| (k.to_string(), v.clone())))
                    .collect(),
            };
            // The keys the **profile** decided — the ones whose value is not the
            // file's own.
            let profile = ctx.profile.as_deref();
            let from_profile = ctx.profile_keys(&s);
            if ctx.json {
                let arr: Vec<serde_json::Value> = rows
                    .iter()
                    .map(|(k, v)| {
                        let mut row = serde_json::json!({ "key": k, "value": render(v) });
                        if let Some(name) = profile {
                            if from_profile.iter().any(|p| p == k) {
                                row["profile"] = serde_json::json!(name);
                            }
                        }
                        row
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&arr).unwrap_or_default());
            } else {
                for (k, v) in &rows {
                    match profile {
                        Some(name) if from_profile.iter().any(|p| p == k) => {
                            println!(
                                "{}",
                                crate::i18n::t_with(
                                    "cmd.config.value-with-profile",
                                    &[("key", k), ("value", &render(v)), ("profile", name),],
                                )
                            );
                        }
                        _ => println!("{k} = {}", render(v)),
                    }
                }
            }
            EXIT_OK
        }
        ConfigAction::Get { key } => {
            let s = match load(ctx) {
                Ok(s) => s,
                Err(e) => return settings_fault(&e),
            };
            match s.get(&key) {
                Some(v) => {
                    // The value goes to **stdout** and nothing else does: the
                    // origin is a note, and a note is stderr.
                    println!("{}", render(v));
                    if !ctx.quiet {
                        if let Some(name) = ctx.profile.as_deref() {
                            if ctx.profile_keys(&s).contains(&key) {
                                eprintln!(
                                    "{}",
                                    crate::i18n::t_with(
                                        "cmd.config.profile-value",
                                        &[("name", name)]
                                    )
                                );
                            }
                        }
                    }
                    EXIT_OK
                }
                None => {
                    eprintln!(
                        "✗ {}",
                        crate::i18n::t_with("cmd.config.unknown-setting", &[("key", &key)])
                    );
                    eprintln!("  {}", crate::i18n::t("cmd.config.list-hint"));
                    EXIT_CONFIG
                }
            }
        }
        ConfigAction::Set { key, value } => {
            // **Refused under a profile.** `config set` writes the **base**
            // value, and a person who named a profile means the profile's
            // value — writing the base one silently changes the wrong thing.
            if let Some(name) = ctx.profile.as_deref() {
                eprintln!(
                    "✗ {}",
                    crate::i18n::t_with("cmd.config.set-under-profile", &[("name", name)])
                );
                return EXIT_USAGE;
            }
            let Some(path) = ctx.settings_path.clone() else {
                eprintln!("✗ {}", crate::i18n::t("cmd.config.no-path"));
                return EXIT_CONFIG;
            };
            // The reading and the writing go **together under the lock**
            // (`Settings::update`): `load` → `set` → a write without a lock
            // deletes the other process's change without a single message. The
            // error message (an unknown key, a taken lock, an impossible write)
            // comes straight from the crate.
            // A number outside the schema's range (or not finite) is refused,
            // like `abc` is: the clamp stays for a file that is being read.
            if let emuterra_session::ValueOutcome::Clamped { .. } =
                emuterra_session::check_value(&key, &value)
            {
                let range = emuterra_session::defaults::spec_for(&key)
                    .map(|s| {
                        format!(
                            "{} to {}",
                            s.min.map_or("any".to_string(), |m| m.to_string()),
                            s.max.map_or("any".to_string(), |m| m.to_string())
                        )
                    })
                    .unwrap_or_default();
                eprintln!(
                    "✗ {}",
                    crate::i18n::t_with(
                        "cmd.config.out-of-range",
                        &[("key", &key), ("value", &value), ("range", &range)],
                    )
                );
                return EXIT_CONFIG;
            }
            match Settings::update(&path, &key, &value) {
                Ok(()) => {
                    println!("{key} = {value}");
                    // A key a running window cannot apply at once says so (the
                    // same metadata the Settings page and the schema dump read).
                    let note = match emuterra_session::defaults::applies(&key) {
                        emuterra_session::defaults::Applies::Live => None,
                        emuterra_session::defaults::Applies::NewSession => {
                            Some("settings.applies-new-session")
                        }
                        emuterra_session::defaults::Applies::Restart => {
                            Some("settings.applies-restart")
                        }
                    };
                    if let (Some(id), false) = (note, ctx.quiet) {
                        eprintln!("{}", crate::i18n::t(id));
                    }
                    EXIT_OK
                }
                Err(e) => error(e),
            }
        }
    }
}

/// The error message is from the crate (`ConfigError: Display`), exit `8`.
///
/// `ConfigError::Unreadable` is **not** turned into the default values: a
/// `settings.toml` that exists and is unreadable means "I do not see what the
/// user set", and the next `config set` would replace it (the `rename` asks for
/// permission to write into the **directory**, not onto the file) — so all the
/// settings would be silently deleted. The doc comment of that variant demands
/// it explicitly; dropping the error with `unwrap_or_default` would make
/// `config get` and `config list` show all the default values as if the file
/// had been read.
fn error(e: ConfigError) -> u8 {
    eprintln!("✗ {e}");
    EXIT_CONFIG
}

/// A section nobody knows, and the twelve that are there.
///
/// ## Why the exit code is `2` and not `8`
///
/// Because it is a **usage** fault and not a configuration one: the settings file
/// is fine, the *argument* is not. A script that passes a section name a newer
/// build renamed has to be able to tell "you asked for a section that does not
/// exist" from "your settings file is broken" — and the two exit codes are the
/// two facts. The list of the ten is printed because a person who typed the name
/// wrong has to be able to see the right spelling without reading the source.
fn unknown_section(name: &str) -> u8 {
    eprintln!(
        "✗ {}",
        crate::i18n::t_with("cmd.config.unknown-section", &[("name", name)])
    );
    eprintln!(
        "  {}",
        crate::i18n::t_with(
            "cmd.config.sections-are",
            &[("sections", &emuterra_session::sections::SECTIONS.join(", "))]
        )
    );
    EXIT_USAGE
}

/// The settings of this run — **through the one loader**
/// ([`Ctx::settings`]), so that `--profile` reaches this command like it
/// reaches every other one.
fn load(ctx: &Ctx) -> Result<Settings, SettingsError> {
    let settings = ctx.settings()?;
    // Every read-only config action uses this loader, so a recoverable setting
    // warning reaches stderr for both `get` and `list`; list must not print it a
    // second time. Quiet remains silent for scripts.
    if !ctx.quiet {
        for warning in settings.warnings() {
            eprintln!(
                "{}",
                crate::i18n::t_with("cmd.config.warning", &[("warning", warning)])
            );
        }
    }
    Ok(settings)
}

fn render(v: &toml::Value) -> String {
    match v {
        toml::Value::String(s) => s.clone(),
        toml::Value::Array(a) => {
            let items: Vec<String> = a.iter().map(render).collect();
            format!("[{}]", items.join(", "))
        }
        toml::Value::Table(t) => {
            let items: Vec<String> = t
                .iter()
                .map(|(k, v)| format!("{k}={}", render(v)))
                .collect();
            format!("{{{}}}", items.join(", "))
        }
        other => other.to_string(),
    }
}
