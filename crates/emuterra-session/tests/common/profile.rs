/// Selects a profile private to the current test process before any path is resolved.
pub fn ensure_private_profile() {
    static PROFILE: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    PROFILE.get_or_init(|| {
        let profile = tempfile::Builder::new()
            .prefix("emuterra-session-test-profile-")
            .tempdir()
            .expect("the private test profile directory is created");
        std::env::set_var("EMUTERRA_PROFILE_DIR", profile.path());
        profile
    });
}
