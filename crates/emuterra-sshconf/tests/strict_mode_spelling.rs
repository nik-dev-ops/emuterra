//! `StrictMode`'s **spelling**, which a dialog shows to a person.
//!
//! `resolve.rs` parses `StrictHostKeyChecking` out of `ssh/config` into
//! [`StrictMode`], and it does so from a vocabulary it owns — `yes`, `no`,
//! `accept-new`, `ask` (plus `off`, which is an alias for `no`).
//!
//! So the mapping lives beside the parser rather than in the front-end that
//! happens to need it, and this file holds the claim that makes that worth doing:
//! **the spelling round-trips.** `resolve` accepts what `as_str` writes, and
//! `as_str` writes what the config file would have said — which is the whole
//! reason the two halves belong in one crate. A hand-written table in
//! `emuterra-ui` would answer "StrictHostKeyChecking: ACCEPT-NEW" to somebody
//! whose config says `accept-new`, and nothing would fail.

use emuterra_sshconf::{parse, StrictMode};

/// Parse `text` as an `ssh/config` and resolve `anywhere` out of it — the two
/// calls a caller that has a config in hand makes.
fn policy_of(text: &str) -> StrictMode {
    let parsed = parse(text, std::path::Path::new("config"));
    emuterra_sshconf::resolve_with(
        &parsed,
        "anywhere",
        &emuterra_sshconf::ResolveOpts::new("."),
    )
    .strict_host_key_checking
}

/// Every policy, with the spelling `as_str` must produce for it.
///
/// Written out rather than generated from a loop: a loop that walks the same
/// table the implementation walks proves nothing.
const ALL: [(StrictMode, &str); 4] = [
    (StrictMode::Yes, "yes"),
    (StrictMode::No, "no"),
    (StrictMode::AcceptNew, "accept-new"),
    (StrictMode::Ask, "ask"),
];

#[test]
fn every_policy_is_spelled_the_way_ssh_config_spells_it() {
    for (mode, spelling) in ALL {
        assert_eq!(mode.as_str(), spelling, "StrictMode::{mode:?}");
    }
}

/// The claim that ties the two halves together: what `as_str` writes, `resolve`
/// reads back as the same policy.
///
/// **Through the parser** and not through the private parse helper, because the
/// private helper is not what a user's file goes through — `Include` is, and a
/// round trip that skipped it would be testing a function the product does not
/// use.
#[test]
fn the_spelling_resolve_reads_back_as_the_same_policy() {
    for (mode, spelling) in ALL {
        // The baseline first: with no directive the policy is `Ask`, so a
        // spelling the parser silently failed to read would come back as `Ask`
        // and this loop would pass for every policy that is not `Ask`.
        assert_eq!(
            policy_of("Host anywhere\n    HostName 10.0.0.1\n"),
            StrictMode::Ask,
            "the baseline: with no directive the policy is Ask"
        );

        let text =
            format!("Host anywhere\n    HostName 10.0.0.1\n    StrictHostKeyChecking {spelling}\n");
        assert_eq!(
            policy_of(&text),
            mode,
            "`StrictHostKeyChecking {spelling}` must read back as {mode:?}"
        );
    }
}

/// `off` is a **second spelling of `no`**, so it has to read back as `No` — and
/// the string the dialog prints is still `no`, because that is the one word in
/// `ssh_config` that means the policy without being an alias.
#[test]
fn the_alias_of_no_reads_back_as_no() {
    assert_eq!(
        policy_of("Host anywhere\n    HostName 10.0.0.1\n    StrictHostKeyChecking off\n"),
        StrictMode::No
    );
    assert_eq!(StrictMode::No.as_str(), "no");
}

/// `from_word` reads back every word `as_str` writes, takes `off` as `no`,
/// ignores case and the edges, and refuses a fifth word — the vocabulary a
/// bookmark's override and `--strict-host-key-checking` are read with.
#[test]
fn from_word_is_the_inverse_of_as_str() {
    for (mode, word) in ALL {
        assert_eq!(StrictMode::from_word(word), Some(mode), "{word}");
        assert_eq!(
            StrictMode::from_word(&format!(" {} ", word.to_ascii_uppercase())),
            Some(mode),
            "{word} in capitals"
        );
    }
    assert_eq!(StrictMode::from_word("off"), Some(StrictMode::No));
    assert_eq!(StrictMode::from_word("inherit"), None);
    assert_eq!(StrictMode::from_word("maybe"), None);
    assert_eq!(StrictMode::from_word(""), None);
}
