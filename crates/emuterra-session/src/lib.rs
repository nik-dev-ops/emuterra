pub mod applies;
pub mod bookmarks;
pub mod broken;
pub mod checklist;
pub mod colour;
pub mod config_report;
pub mod defaults;
pub mod design;
pub mod exporters;
pub mod filter;
pub mod host_key_audit;
pub mod host_summary;
pub mod hosts;
pub mod i18n;
pub mod import;
pub mod importers;
pub mod ipc;
pub mod keybinds;
pub mod layout;
pub mod logging;
pub mod macros;
pub mod migrate;
pub mod paths;
pub mod presets;
pub mod recent_connections;
pub mod sections;
pub mod serial_profiles;
pub mod settings;
pub mod sftp_state;
pub mod shell_integration;
pub mod shell_quote;
pub mod syntax;
pub mod themes;
pub mod tree_order;
pub mod tree_state;
pub mod tunnels_file;
pub mod typed_ssh;

pub use defaults::SCHEMA_VERSION;
/// The `settings.toml` format version — the number a settings file carries, and
/// the number the program's version line reports. Not [`SCHEMA_VERSION`], which
/// is the bookmarks file's own.
pub use defaults::SETTINGS_SCHEMA_VERSION;
pub use ipc::IpcSettings;
pub use paths::Paths;
pub use serial_profiles::{
    SerialProfile, SerialProfileError, SerialProfileStore, SerialProfilesFile,
};
pub use settings::{
    check_value, display_path, lock_options, plain_store_note, ConfigError, Settings, ValueOutcome,
};
pub use shell_quote::{paths_for_input, Quoting};
pub use tunnels_file::{TunnelStore, TunnelsFile, TunnelsFileError};

pub use emuterra_fsutil::{FileLock, LockOptions};

// The **config's own glob rule**, re-exported so that a crate which may depend
// on this one only uses **the** rule and not a copy of it: a template that
// means something else from the same pattern in `~/.ssh/config` would be a
// second answer to "which hosts does this pattern name".
pub use emuterra_sshconf::glob_matches;

// The re-export of the lock is the **single entry point** for a caller that
// already works with the settings: it is not a second implementation, just the
// name with which this crate calls `emuterra-fsutil` (the source is deliberately
// grouped thematically — readable for a human; a stable output order is achieved
// by sorting at print time, not by adding an alphabetical order here). The lock
// lives in `emuterra-fsutil` because `keyring_index.toml` is written by both the
// GUI and the CLI as a read-modify-write, and `emuterra-secrets` must not depend
// on this crate — the dependency would pull `emuterra-sshconf` into the secret
// closure. The policy (`wait_ms`/`stale_ms`) comes from the schema through
// `lock_options`.

#[cfg(test)]
mod tests {
    use super::defaults::{Kind, SPECS};

    #[test]
    fn every_key_is_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for s in SPECS {
            assert!(
                seen.insert(s.key),
                "a duplicated key in the schema: {}",
                s.key
            );
        }
    }

    #[test]
    fn keys_are_dotted_lowercase() {
        for s in SPECS {
            assert!(s.key.contains('.'), "a key without a section: {}", s.key);
            assert_eq!(
                s.key,
                s.key.to_lowercase(),
                "a key that is not lowercase: {}",
                s.key
            );
        }
    }

    #[test]
    fn defaults_parse_as_their_declared_kind() {
        for s in SPECS {
            let ok = match s.kind {
                Kind::Bool => matches!(s.default, "true" | "false"),
                Kind::Int => s.default.parse::<i64>().is_ok(),
                Kind::Float => s.default.parse::<f64>().is_ok(),
                Kind::Str => true,
                Kind::StrList => s.default.starts_with('['),
            };
            assert!(
                ok,
                "{}: the default value {:?} does not match the type {}",
                s.key,
                s.default,
                s.kind.as_str()
            );
        }
    }

    #[test]
    fn numeric_defaults_are_inside_their_range() {
        for s in SPECS {
            let v: f64 = match s.kind {
                Kind::Int => s.default.parse().unwrap(),
                Kind::Float => s.default.parse().unwrap(),
                _ => continue,
            };
            if let Some(min) = s.min {
                assert!(
                    v >= min,
                    "{}: the default {} is below the minimum {}",
                    s.key,
                    v,
                    min
                );
            }
            if let Some(max) = s.max {
                assert!(
                    v <= max,
                    "{}: the default {} is above the maximum {}",
                    s.key,
                    v,
                    max
                );
            }
        }
    }

    #[test]
    fn every_spec_has_documentation() {
        for s in SPECS {
            assert!(
                !s.doc.trim().is_empty(),
                "the key {} has no description",
                s.key
            );
        }
    }
}
