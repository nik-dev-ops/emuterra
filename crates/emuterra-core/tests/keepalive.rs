//! `ssh.keepalive_interval_secs` and `ssh.keepalive_retries` reach the
//! connects: a server that vanishes silently ends the session instead of
//! leaving a live-looking prompt.

use std::time::Duration;

use emuterra_core::connect::{
    current_keepalive, keepalive_from_settings, set_keepalive_from_settings,
};
use emuterra_session::Settings;

#[test]
fn the_schemas_defaults_are_a_keepalive_of_thirty_seconds_and_three_probes() {
    let (interval, retries) = keepalive_from_settings(&Settings::default());
    assert_eq!(interval, Some(Duration::from_secs(30)));
    assert_eq!(retries, 3);
}

#[test]
fn zero_turns_the_keepalive_off_and_the_retries_are_at_least_one() {
    let mut settings = Settings::default();
    settings
        .set("ssh.keepalive_interval_secs", "0")
        .expect("the schema takes 0");
    settings
        .set("ssh.keepalive_retries", "0")
        .expect("the schema takes 0");
    let (interval, retries) = keepalive_from_settings(&settings);
    assert_eq!(interval, None, "0 = off");
    assert_eq!(retries, 1, "the transport refuses a keepalive of 0 probes");
}

/// One test touches the process-wide value, so the order of the assertions is
/// the order of the claims: unset means the defaults, set means the settings.
#[test]
fn the_connects_use_what_the_window_set() {
    assert_eq!(
        current_keepalive(),
        (Some(Duration::from_secs(30)), 3),
        "nobody set it: the schema's defaults apply, never 'no keepalive'"
    );
    let mut settings = Settings::default();
    settings
        .set("ssh.keepalive_interval_secs", "7")
        .expect("the schema takes 7");
    settings
        .set("ssh.keepalive_retries", "2")
        .expect("the schema takes 2");
    set_keepalive_from_settings(&settings);
    assert_eq!(current_keepalive(), (Some(Duration::from_secs(7)), 2));
}
