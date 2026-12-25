//! The design's decision about the **legacy (weak) algorithms**, as tests.
//!
//! ## What is being decided
//!
//! Whether a connect may offer SHA-1, `3des-cbc` and the `ssh-rsa` host key —
//! the algorithms a server from 2004 needs and a server from yesterday does
//! not.
//!
//! ## The three inputs, and why the rule is here
//!
//! * `ssh.legacy_algorithms` — `auto`, `off` or `always`. The **product's**
//!   switch.
//! * `ssh.allow_legacy_algorithms_per_host` — whether a host may ask on its
//!   own.
//!
//! The **rule** is in `emuterra-core` and not in the window, because the
//! window and the CLI must answer it the same way and because this crate must
//! not depend on the schema — so the schema's *words* are read by the caller
//! and the *rule* is here.

use emuterra_core::connect::{legacy_allowed, legacy_profile, LegacySetting};
use emuterra_sshcore::AlgorithmProfile;

/// `off` is `off`, whatever the host says.
#[test]
fn off_is_off_whatever_the_host_says() {
    for flag in [false, true] {
        assert!(
            !legacy_allowed(LegacySetting::Off, true, flag),
            "the product's `off` is the product's: the host flag {flag} changes nothing"
        );
        assert_eq!(
            legacy_profile(LegacySetting::Off, true, flag),
            AlgorithmProfile::Modern
        );
    }
}

/// `always` is `always`, whatever the host says.
#[test]
fn always_is_always_whatever_the_host_says() {
    for flag in [false, true] {
        assert!(
            legacy_allowed(LegacySetting::Always, false, flag),
            "the product's `always` is the product's: the host flag {flag} changes nothing"
        );
        assert_eq!(
            legacy_profile(LegacySetting::Always, false, flag),
            AlgorithmProfile::Legacy
        );
    }
}

/// `auto` is the **host's** answer — and only if the product lets a host ask.
#[test]
fn auto_is_the_host_s_own_answer() {
    assert!(
        legacy_allowed(LegacySetting::Auto, true, true),
        "the host asked, and the product lets it ask"
    );
    assert!(
        !legacy_allowed(LegacySetting::Auto, true, false),
        "the host did not ask"
    );
    assert!(
        !legacy_allowed(LegacySetting::Auto, false, true),
        "the host asked, and the product does not let it ask"
    );
}

/// The setting's **word** is the schema's, and an unknown word is the default.
///
/// The schema drops an invalid enum value with a warning and the program
/// carries on with the default, and this is where that default is applied.
#[test]
fn the_setting_s_word_is_read_and_an_unknown_word_is_the_default() {
    assert_eq!(LegacySetting::parse("off"), LegacySetting::Off);
    assert_eq!(LegacySetting::parse("always"), LegacySetting::Always);
    assert_eq!(LegacySetting::parse("auto"), LegacySetting::Auto);
    assert_eq!(
        LegacySetting::parse("sometimes"),
        LegacySetting::Auto,
        "a word this build does not have is the default, and not a refusal"
    );
    assert_eq!(LegacySetting::default(), LegacySetting::Auto);
}
