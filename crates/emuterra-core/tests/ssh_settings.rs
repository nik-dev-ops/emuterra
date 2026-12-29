//! Three `ssh.*` settings that must reach the connection:
//! the channel window, the number of connection attempts and the X11
//! display.
//!
//! ## What is proved here
//!
//! 1. **`ssh.channel_window_size`** — the window the channel asks for
//!    (RFC 4254 §5.2) is the number the settings name, and it is the number
//!    the connect's own configuration carries.
//! 2. **`ssh.connection_attempts`** — the number of tries the dial gets is
//!    the number the settings name, and it is the number the connect uses.
//! 3. **`ssh.x11_forwarding`** — the setting is read, and a setting that
//!    cannot be honoured is **said**: the answer names the reason.
//!
//! ## Why the two facts are in one file
//!
//! Because they are one kind of fact: a setting that the Settings page shows
//! and the schema describes, and that the program has to honour or refuse
//! **out loud**.
//!
//! ## The tuning is handed to the process, so the test holds the process
//!
//! Both numbers are read back out of `emuterra_core::connect`'s one global —
//! that is what the front ends hand over once and what every connect after
//! that uses, and it is the half of the fact these tests are about. Two tests
//! write it, and `cargo test` starts them together on a thread per core, so
//! one test's read answers with the other test's number; the instrument is
//! `support::connect_tuning_lock`, which owns the hand-over and the read that
//! proves it, and puts the schema's own defaults back afterwards.

use std::time::Duration;

use emuterra_core::connect::{
    channel_window_from_settings, connect_config, connection_attempts_from_settings,
    current_connect_tuning, set_connect_tuning_from_settings,
};
use emuterra_core::x11::{x11_forwarding, x11_note, X11Forwarding};
use emuterra_session::Settings;

/// A host the resolution can answer for — a literal one, so the test needs no
/// ssh config file.
fn host() -> emuterra_sshconf::ResolvedHost {
    emuterra_sshconf::ResolvedHost::literal("192.0.2.10", None, None)
}

/// The window the settings name is the window the channel asks for.
#[test]
fn the_channel_window_the_settings_name_is_the_window_the_connect_carries() {
    // The write and the two reads below are one measurement of one process
    // value: see the note at the top of this file.
    let _tuning = crate::support::connect_tuning_lock();
    let mut settings = Settings::default();
    settings
        .set("ssh.channel_window_size", "65536")
        .expect("the schema takes 65536");
    assert_eq!(
        channel_window_from_settings(&settings),
        65_536,
        "the reader takes the number the settings name"
    );

    // The window the **next** connects use: the front ends hand the settings
    // over once, and every connect after that reads them from here.
    set_connect_tuning_from_settings(&settings);
    assert_eq!(
        current_connect_tuning().channel_window,
        65_536,
        "the connects that follow use the window the settings name"
    );

    // And the window is in the connect's own configuration, where the SSH
    // client reads it.
    let config = connect_config(&host(), false, Duration::from_secs(5));
    assert_eq!(
        config.limits.channel_window, 65_536,
        "the channel asks for the window the settings name"
    );
}

/// The schema's own default is the window the connect asks for when nobody
/// said anything.
#[test]
fn the_channel_window_without_a_setting_is_the_schema_s_own() {
    assert_eq!(
        channel_window_from_settings(&Settings::default()),
        2_097_152,
        "the schema's own default is 2 MiB"
    );
}

/// The number of tries the settings name is the number of tries the dial
/// gets.
#[test]
fn the_number_of_tries_the_settings_name_is_the_number_of_dials() {
    // The other writer of the same process value; it holds the lock for the
    // same reason, and the two tests are then two measurements instead of one
    // racing the other.
    let _tuning = crate::support::connect_tuning_lock();
    let mut settings = Settings::default();
    settings
        .set("ssh.connection_attempts", "3")
        .expect("the schema takes 3");
    assert_eq!(
        connection_attempts_from_settings(&settings),
        3,
        "the reader takes the number the settings name"
    );
    set_connect_tuning_from_settings(&settings);
    assert_eq!(
        current_connect_tuning().connection_attempts,
        3,
        "the connects that follow try the dial as often as the settings say"
    );
}

/// One is the default, and one means **no retry**.
#[test]
fn one_trial_is_the_default_and_it_means_no_retry() {
    assert_eq!(
        connection_attempts_from_settings(&Settings::default()),
        1,
        "the schema's own default is one try"
    );
    // The number is clamped to the schema's range: a file that says a
    // hundred tries is not a hundred tries.
    let mut settings = Settings::default();
    settings
        .set("ssh.connection_attempts", "1000")
        .expect("the schema takes the number and clamps it");
    assert_eq!(
        connection_attempts_from_settings(&settings),
        20,
        "the schema's own range ends at twenty"
    );
}

/// The X11 display: the setting is read, and a setting that cannot be
/// honoured is **said** — with the reason.
#[test]
fn the_x11_display_setting_is_read_and_what_cannot_be_honoured_is_said() {
    // Off: nothing is said, because nobody asked.
    let mut settings = Settings::default();
    settings
        .set("ssh.x11_forwarding", "false")
        .expect("the schema takes false");
    assert_eq!(
        x11_forwarding(&settings),
        X11Forwarding::NotAsked,
        "the setting is off: the program says nothing about it"
    );
    assert_eq!(x11_note(&settings), None, "and there is no note");

    // On: the program answers, and the answer names the reason.
    settings
        .set("ssh.x11_forwarding", "true")
        .expect("the schema takes true");
    match x11_forwarding(&settings) {
        X11Forwarding::NotForwarded(reason) => {
            assert!(
                reason.contains("X11 forwarding was asked for"),
                "the sentence says what was asked for: {reason}"
            );
            assert!(
                reason.contains("DISPLAY") || reason.contains("display"),
                "the sentence says why it was not done: {reason}"
            );
        }
        other => panic!("the setting is on: the program answers, not {other:?}"),
    }
    assert!(
        x11_note(&settings).is_some(),
        "the note the program shows is there"
    );
}

/// The options a connect starts from carry the connect timeout and the number of
/// authentication attempts the settings name, whichever door builds them.
#[test]
fn the_default_options_carry_the_settings_timeout_and_attempts() {
    let _tuning = crate::support::connect_tuning_lock();
    let mut settings = Settings::default();
    settings
        .set("ssh.connect_timeout_ms", "31000")
        .expect("the schema takes it");
    settings
        .set("ssh.max_auth_attempts", "3")
        .expect("the schema takes it");
    set_connect_tuning_from_settings(&settings);

    let options = emuterra_core::connect::ConnectOptions::default();
    assert_eq!(options.connect_timeout, Duration::from_millis(31_000));
    assert_eq!(options.max_auth_attempts, 3);
}

/// A saved host's own flag counts under its name, the alias it covers and
/// `user@name`, and only when the settings let a host ask.
#[test]
fn a_saved_host_asks_for_the_legacy_algorithms_under_every_name_it_has() {
    let dir = tempfile::tempdir().expect("a directory");
    let bookmarks = dir.path().join("bookmarks.toml");
    emuterra_session::bookmarks::BookmarkStore::with_settings(
        bookmarks.clone(),
        dir.path().join("settings.toml"),
    )
    .upsert(emuterra_session::bookmarks::Bookmark {
        name: "Old box".to_string(),
        alias: Some("web-1".to_string()),
        legacy_algorithms: true,
        ..Default::default()
    })
    .expect("the bookmark");
    let mut settings = Settings::default();
    let rule = |settings: &Settings| {
        emuterra_core::connect::LegacyRule::from_settings(settings, Some(bookmarks.clone()))
    };
    for name in ["Old box", "web-1", "root@web-1:2222"] {
        assert!(rule(&settings).allows(name), "{name}");
    }
    assert!(!rule(&settings).allows("web-2"));
    settings
        .set("ssh.allow_legacy_algorithms_per_host", "false")
        .expect("the schema takes it");
    assert!(!rule(&settings).allows("web-1"));
}

/// `--timeout` replaces `ssh.connect_timeout_ms`; without it the setting holds.
#[test]
fn the_timeout_flag_replaces_the_setting() {
    use emuterra_core::connect::connect_timeout;

    let mut settings = Settings::default();
    settings
        .set("ssh.connect_timeout_ms", "31000")
        .expect("the schema takes it");
    assert_eq!(
        connect_timeout(&settings, None),
        Duration::from_millis(31_000)
    );
    assert_eq!(
        connect_timeout(&settings, Some(1_500)),
        Duration::from_millis(1_500)
    );
    assert_eq!(
        connect_timeout(&settings, Some(0)),
        Duration::from_millis(1)
    );
}
