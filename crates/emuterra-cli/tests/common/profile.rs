use std::path::PathBuf;
use std::process::Command;

/// Builds the CLI process with a profile private to this test process.
pub fn cli() -> Command {
    let profile = current_profile_dir();
    std::fs::create_dir_all(&profile).expect("the private test profile directory is created");
    let mut command = Command::new(env!("CARGO_BIN_EXE_emt"));
    command.env("EMUTERRA_PROFILE_DIR", profile);
    command
}

fn current_profile_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.starts_with(std::env::temp_dir()))
        .map(|path| path.join("emuterra"))
        .unwrap_or_else(profile_dir)
}

/// A stable path under the operating system's temporary directory, namespaced
/// by the test process so parallel Cargo test targets do not share profiles.
pub fn profile_dir() -> PathBuf {
    static PROFILE: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    PROFILE
        .get_or_init(|| {
            tempfile::Builder::new()
                .prefix("emuterra-cli-test-profile-")
                .tempdir()
                .expect("the private test profile directory is created")
        })
        .path()
        .to_path_buf()
}

#[test]
fn cli_process_helper_always_sets_a_private_profile() {
    let command = cli();
    let profile = command
        .get_envs()
        .find_map(|(name, value)| (name == "EMUTERRA_PROFILE_DIR").then_some(value))
        .and_then(|value| value)
        .expect("the CLI test helper must set EMUTERRA_PROFILE_DIR");
    assert!(
        PathBuf::from(profile).starts_with(std::env::temp_dir()),
        "CLI tests must never use the developer's real profile"
    );
}
