use crate::{resolve_ssh_config, Ctx, EXIT_CONFIG, EXIT_OK};
use emuterra_session::config_report;

/// `emt validate` — parses the ssh config and reports every diagnostic.
/// Exit 8 if the file is not valid (scripts can rely on that).
///
/// The source is **all** the diagnostics, not only the ones `resolve` sees for
/// one alias: `scan_all` goes through every block with that block's context, so
/// it also sees a `MissingInclude` in a file that no alias opens. That is why
/// this is `scan_all` and not `resolve`.
pub fn run(ctx: &Ctx, file: Option<&std::path::Path>) -> u8 {
    let path = match (file, ctx.ssh_config.as_deref()) {
        // Two explicit sources that differ are **contradictory**, not a priority.
        // Silently choosing one here means that the user of one route looks at the
        // other — which is exactly the class this command had before: `--ssh-config`
        // was not even read.
        (Some(f), Some(flag)) if f != flag => {
            eprintln!(
                "✗ {}",
                crate::i18n::t_with(
                    "cmd.validate.two-configs",
                    &[
                        ("one", &f.display().to_string()),
                        ("two", &flag.display().to_string()),
                    ],
                )
            );
            eprintln!("  {}", crate::i18n::t("cmd.validate.only-one"));
            return EXIT_CONFIG;
        }
        (Some(f), _) => f.to_path_buf(),
        (None, explicit) => match resolve_ssh_config(explicit) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("✗ {e}");
                return EXIT_CONFIG;
            }
        },
    };

    // No file the person **named** and none at the default place: that is a
    // person who has no ssh config yet, not a broken one — the same answer
    // `hosts` gives (exit 0), and it says so.
    if !path.exists() && file.is_none() && ctx.ssh_config.is_none() {
        if ctx.json {
            println!(
                "{}",
                serde_json::json!({
                    "config": path.display().to_string(),
                    "exists": false,
                    "files_loaded": 0,
                    "hosts": 0,
                    "diagnostics": [],
                })
            );
        } else {
            println!(
                "{}",
                crate::i18n::t_with(
                    "cmd.validate.no-config",
                    &[("where", &emuterra_session::display_path(&path))]
                )
            );
        }
        return EXIT_OK;
    }
    if !path.exists() {
        // `~` instead of the full path. The rule is in `fsutil`, and this crate
        // reaches it through the `session` delegation — the same one it uses for
        // the settings, otherwise the same fault would have two shapes.
        eprintln!(
            "✗ {}",
            crate::i18n::t_with(
                "cmd.validate.missing",
                &[("what", &emuterra_session::display_path(&path))]
            )
        );
        // `--config` is the path to `settings.toml`; this is about the ssh
        // config, so an advice mentioning `--config` pointed the user at the
        // wrong flag — at a file that is not even related to this fault.
        eprintln!("  {}", crate::i18n::t("cmd.validate.create-it"));
        return EXIT_CONFIG;
    }

    // **The collection is shared** with the window's diagnostics panel
    // (`emuterra_session::config_report`): two collectors would be two answers
    // to "what is wrong with my config". The bytes this command prints are the
    // contract they both answer to, and a test pins them.
    let report = config_report::collect(&path);
    let all = &report.findings;

    if ctx.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "config": path.display().to_string(),
                "files_loaded": report.files,
                "hosts": report.hosts,
                "diagnostics": all.iter().map(|f| f.to_json()).collect::<Vec<_>>(),
            }))
            .unwrap_or_default()
        );
    } else if all.is_empty() {
        println!(
            "✓ {}",
            crate::i18n::t_with(
                "cmd.validate.clean",
                &[
                    ("what", &emuterra_session::display_path(&path)),
                    ("files", &report.files.to_string()),
                    (
                        "file",
                        &crate::i18n::t_word(
                            [
                                "cmd.noun.file.one",
                                "cmd.noun.file.few",
                                "cmd.noun.file.many",
                            ],
                            report.files as usize,
                        ),
                    ),
                    ("hosts", &report.hosts.to_string()),
                    (
                        "host",
                        &crate::i18n::t_word(
                            [
                                "cmd.noun.host.one",
                                "cmd.noun.host.few",
                                "cmd.noun.host.many",
                            ],
                            report.hosts as usize,
                        ),
                    ),
                ],
            )
        );
    } else {
        println!(
            "✗ {}\n",
            crate::i18n::t_with(
                "cmd.validate.problems",
                &[
                    ("what", &emuterra_session::display_path(&path)),
                    ("count", &all.len().to_string()),
                    (
                        "problem",
                        &crate::i18n::t_word(
                            [
                                "cmd.noun.problem.one",
                                "cmd.noun.problem.few",
                                "cmd.noun.problem.many",
                            ],
                            all.len(),
                        ),
                    ),
                    ("files", &report.files.to_string()),
                    (
                        "file",
                        &crate::i18n::t_word(
                            [
                                "cmd.noun.file.one",
                                "cmd.noun.file.few",
                                "cmd.noun.file.many",
                            ],
                            report.files as usize,
                        ),
                    ),
                ],
            )
        );
        for f in all {
            println!("  {}", f.to_json());
        }
    }
    if all.is_empty() {
        EXIT_OK
    } else {
        EXIT_CONFIG
    }
}
