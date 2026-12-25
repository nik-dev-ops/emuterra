//! `EMUTERRA_SSH_CONFIG` is read by the **program**, not only by the test
//! guard: a run under the variable must never fall back to the person's real
//! `~/.ssh/config`.
//!
//! One test function, because the variable is process-wide and test functions
//! in one binary run on threads of the same process.

#[path = "common/profile.rs"]
mod test_profile;

#[test]
fn the_variable_names_the_ssh_config_and_an_empty_one_is_ignored() {
    crate::test_profile::ensure_private_profile();
    let profile =
        std::env::var_os("EMUTERRA_PROFILE_DIR").expect("the private profile is selected");
    assert_eq!(
        emuterra_session::Paths::installed().config,
        std::path::PathBuf::from(profile),
        "the profile override prevents access to the platform known-folder profile"
    );
    let paths = emuterra_session::Paths::resolve();

    std::env::set_var("EMUTERRA_SSH_CONFIG", "/tmp/emuterra-fixture/config");
    assert_eq!(
        paths.ssh_config_file(),
        std::path::PathBuf::from("/tmp/emuterra-fixture/config"),
        "the variable wins over the home directory"
    );

    std::env::set_var("EMUTERRA_SSH_CONFIG", "");
    let fallback = paths.ssh_config_file();
    assert!(
        fallback.ends_with(std::path::Path::new(".ssh").join("config")),
        "an empty variable is not a path: {fallback:?}"
    );

    std::env::remove_var("EMUTERRA_SSH_CONFIG");
}
