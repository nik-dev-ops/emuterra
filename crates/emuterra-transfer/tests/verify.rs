//! The file's own header carries the table of which test owns which claim,
//! because a reader has to be able to find the test that proves a rule
//! without reading all of them.
//!
//! | Test | The claim |
//! |---|---|
//! | `a_failed_verification_never_replaces_the_destination` | — |
//! | `each_level_compares_its_own_properties` | one case per level |
//! | `remote_hash_without_the_extension_falls_back_and_says_so` | the fallback is never silent |
//! | `blake3_matches_its_published_test_vector` | the digest is the published one |
//! | `crc32_matches_its_check_value` | `123456789` → `0xCBF43926` |
//! | `xxh3_is_no_longer_an_allowed_value` | the third algorithm is gone |
//! | `every_level_is_in_the_schema` | the schema and the code are one list |
//! | `the_settings_are_read_from_the_schema` | the two keys are the level and the algorithm |
//! | `the_levels_ask_the_engine_for_what_they_need` | what the engine must hash and read back |
//! | `no_level_runs_a_command_on_the_server` | the rule, checked on the source |

use std::fs;

use emuterra_session::defaults::spec_for;
use emuterra_session::Settings;
use emuterra_transfer::verify::{
    ChecksumAlgo, Hasher, VerificationFacts, Verifier, Verify, VerifyOutcome,
};

/// The bytes every checksum in this file is taken over.
const CONTENT: &[u8] = b"the quick brown fox jumps over the lazy dog\n";

/// The checksum of the content, with an algorithm.
fn checksum(algo: ChecksumAlgo, bytes: &[u8]) -> emuterra_transfer::verify::Checksum {
    let mut hasher = Hasher::new(algo);
    hasher.update(bytes);
    hasher.finish()
}

/// The facts of a finished transfer, with the defaults every case starts from.
fn finished() -> VerificationFacts {
    VerificationFacts {
        finished: true,
        source_size: CONTENT.len() as u64,
        destination_size: CONTENT.len() as u64,
        ..VerificationFacts::default()
    }
}

/// **A failed verification never replaces the destination**.
///
/// The claim is the one the whole module exists for: a mismatch must not
/// answer "the file may be replaced", because the engine's next step after
/// that answer is the rename over the target.
#[test]
fn a_failed_verification_never_replaces_the_destination() {
    let ours = checksum(ChecksumAlgo::Blake3, CONTENT);
    let theirs = checksum(ChecksumAlgo::Blake3, b"something else entirely\n");

    // The `length` level, with two different sizes.
    let facts = VerificationFacts {
        source_size: 100,
        destination_size: 99,
        ..finished()
    };
    let answer = Verifier::new(Verify::Length, ChecksumAlgo::Blake3).verify(&facts);
    assert!(
        matches!(answer.outcome, VerifyOutcome::Failed { .. }),
        "two different sizes are a failure, and not a pass: {:?}",
        answer.outcome
    );

    // The `remote-hash` level, with two different hashes.
    let facts = VerificationFacts {
        source_hash: Some(ours.clone()),
        server_hash: Some(theirs.clone()),
        remote_hash_supported: true,
        ..finished()
    };
    let answer = Verifier::new(Verify::RemoteHash, ChecksumAlgo::Blake3).verify(&facts);
    assert!(
        matches!(answer.outcome, VerifyOutcome::Failed { .. }),
        "two different hashes are a failure: {:?}",
        answer.outcome
    );

    // The failure carries **both** hashes, so a report can show what did not
    // match.
    match answer.outcome {
        VerifyOutcome::Failed {
            source,
            destination,
            ..
        } => {
            assert_eq!(
                source.as_ref(),
                Some(&ours),
                "the source's hash is in the failure"
            );
            assert_eq!(
                destination.as_ref(),
                Some(&theirs),
                "the destination's hash is in the failure"
            );
        }
        other => panic!("the outcome is a failure: {other:?}"),
    }

    // The `local` level, with two different hashes.
    let facts = VerificationFacts {
        source_hash: Some(ours.clone()),
        destination_hash: Some(theirs.clone()),
        destination_is_local: true,
        ..finished()
    };
    let answer = Verifier::new(Verify::Local, ChecksumAlgo::Blake3).verify(&facts);
    assert!(
        matches!(answer.outcome, VerifyOutcome::Failed { .. }),
        "the local level compares the hashes and they differ: {:?}",
        answer.outcome
    );

    // The `full` level, with two different hashes.
    let answer = Verifier::new(Verify::Full, ChecksumAlgo::Blake3).verify(&facts);
    assert!(
        matches!(answer.outcome, VerifyOutcome::Failed { .. }),
        "the full level compares the hashes and they differ: {:?}",
        answer.outcome
    );

    // And the level that compares nothing at all is the one that cannot fail:
    // it replaces the destination without comparing anything, which is what
    // "off" means.
    let facts = VerificationFacts {
        source_size: 1,
        destination_size: 2,
        ..finished()
    };
    let answer = Verifier::new(Verify::Off, ChecksumAlgo::Blake3).verify(&facts);
    assert!(
        matches!(answer.outcome, VerifyOutcome::AtomicReplace),
        "`off` compares nothing, so it cannot fail: {:?}",
        answer.outcome
    );
}

/// One case per verification level.
#[test]
fn each_level_compares_its_own_properties() {
    let ours = checksum(ChecksumAlgo::Blake3, CONTENT);
    let theirs = checksum(ChecksumAlgo::Blake3, b"other bytes\n");

    // `off` — nothing is compared.
    let facts = VerificationFacts {
        source_size: 1,
        destination_size: 999,
        ..finished()
    };
    let answer = Verifier::new(Verify::Off, ChecksumAlgo::Blake3).verify(&facts);
    assert_eq!(answer.effective, Verify::Off);
    assert!(matches!(answer.outcome, VerifyOutcome::AtomicReplace));

    // `length` — the destination's size after the transfer.
    let facts = VerificationFacts {
        source_size: 10,
        destination_size: 10,
        ..finished()
    };
    let answer = Verifier::new(Verify::Length, ChecksumAlgo::Blake3).verify(&facts);
    assert!(matches!(answer.outcome, VerifyOutcome::AtomicReplace));
    let facts = VerificationFacts {
        source_size: 10,
        destination_size: 11,
        ..finished()
    };
    let answer = Verifier::new(Verify::Length, ChecksumAlgo::Blake3).verify(&facts);
    assert!(matches!(answer.outcome, VerifyOutcome::Failed { .. }));

    // `remote-hash` — the server's own hash, when the extension is there.
    let facts = VerificationFacts {
        source_hash: Some(ours.clone()),
        server_hash: Some(ours.clone()),
        remote_hash_supported: true,
        ..finished()
    };
    let answer = Verifier::new(Verify::RemoteHash, ChecksumAlgo::Blake3).verify(&facts);
    assert_eq!(answer.effective, Verify::RemoteHash);
    assert!(matches!(answer.outcome, VerifyOutcome::AtomicReplace));
    let facts = VerificationFacts {
        source_hash: Some(ours),
        server_hash: Some(theirs),
        remote_hash_supported: true,
        ..finished()
    };
    let answer = Verifier::new(Verify::RemoteHash, ChecksumAlgo::Blake3).verify(&facts);
    assert!(matches!(answer.outcome, VerifyOutcome::Failed { .. }));

    // `local` — a **local** destination is hashed after the write and
    // compared; a remote one is checked by length.
    let facts = VerificationFacts {
        source_hash: Some(checksum(ChecksumAlgo::Blake3, CONTENT)),
        destination_hash: Some(checksum(ChecksumAlgo::Blake3, CONTENT)),
        destination_is_local: true,
        ..finished()
    };
    let answer = Verifier::new(Verify::Local, ChecksumAlgo::Blake3).verify(&facts);
    assert_eq!(answer.effective, Verify::Local);
    assert!(matches!(answer.outcome, VerifyOutcome::AtomicReplace));
    let facts = VerificationFacts {
        source_hash: Some(checksum(ChecksumAlgo::Blake3, CONTENT)),
        destination_hash: Some(checksum(ChecksumAlgo::Blake3, b"other\n")),
        destination_is_local: true,
        ..finished()
    };
    let answer = Verifier::new(Verify::Local, ChecksumAlgo::Blake3).verify(&facts);
    assert!(matches!(answer.outcome, VerifyOutcome::Failed { .. }));

    // `full` — as `local`, and the destination is read back in full.
    let facts = VerificationFacts {
        source_hash: Some(checksum(ChecksumAlgo::Blake3, CONTENT)),
        destination_hash: Some(checksum(ChecksumAlgo::Blake3, CONTENT)),
        ..finished()
    };
    let answer = Verifier::new(Verify::Full, ChecksumAlgo::Blake3).verify(&facts);
    assert_eq!(answer.effective, Verify::Full);
    assert!(matches!(answer.outcome, VerifyOutcome::AtomicReplace));
    let facts = VerificationFacts {
        source_hash: Some(checksum(ChecksumAlgo::Blake3, CONTENT)),
        destination_hash: Some(checksum(ChecksumAlgo::Blake3, b"other\n")),
        ..finished()
    };
    let answer = Verifier::new(Verify::Full, ChecksumAlgo::Blake3).verify(&facts);
    assert!(matches!(answer.outcome, VerifyOutcome::Failed { .. }));

    // Nothing is compared before the transfer is finished — not even the size.
    let facts = VerificationFacts {
        finished: false,
        source_size: 10,
        destination_size: 10,
        ..VerificationFacts::default()
    };
    let answer = Verifier::new(Verify::Full, ChecksumAlgo::Blake3).verify(&facts);
    assert!(
        matches!(answer.outcome, VerifyOutcome::Verifying),
        "a verifier that answers before the bytes are there is answering about half \
         a file: {:?}",
        answer.outcome
    );
}

/// The fallback of `remote-hash` is **never silent**: the level that was
/// applied is `length`, and the answer says why.
#[test]
fn remote_hash_without_the_extension_falls_back_and_says_so() {
    let facts = VerificationFacts {
        remote_hash_supported: false,
        ..finished()
    };
    let answer = Verifier::new(Verify::RemoteHash, ChecksumAlgo::Blake3).verify(&facts);

    assert_eq!(
        answer.effective,
        Verify::Length,
        "the level that was applied is the length, and it is visible"
    );
    let note = answer
        .note
        .as_deref()
        .expect("a fallback without a note is a silent downgrade");
    assert!(
        note.contains("length") && note.contains("extension"),
        "the note says what happened and why: {note}"
    );

    // And the fallback really is the length: two different sizes fail.
    let facts = VerificationFacts {
        remote_hash_supported: false,
        source_size: 10,
        destination_size: 11,
        ..finished()
    };
    let answer = Verifier::new(Verify::RemoteHash, ChecksumAlgo::Blake3).verify(&facts);
    assert!(
        matches!(answer.outcome, VerifyOutcome::Failed { .. }),
        "the fallback compares the sizes, and they differ: {:?}",
        answer.outcome
    );

    // A server that **advertises** the extension and then gives no hash is
    // not a fallback either: the comparison cannot be made, and a comparison
    // that cannot be made is not a comparison that passed.
    let facts = VerificationFacts {
        remote_hash_supported: true,
        server_hash: None,
        ..finished()
    };
    let answer = Verifier::new(Verify::RemoteHash, ChecksumAlgo::Blake3).verify(&facts);
    assert!(
        matches!(answer.outcome, VerifyOutcome::Failed { .. }),
        "an advertised extension that gives no hash cannot pass: {:?}",
        answer.outcome
    );
}

/// The digest is the **published** one, so the hash of this program and the
/// hash of any other program agree.
#[test]
fn blake3_matches_its_published_test_vector() {
    // The empty input.
    let digest = checksum(ChecksumAlgo::Blake3, b"");
    assert_eq!(
        digest.hex(),
        "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
        "blake3 of nothing is the published value"
    );

    // The three bytes every implementation is checked with.
    let digest = checksum(ChecksumAlgo::Blake3, b"abc");
    assert_eq!(
        digest.hex(),
        "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85",
        "blake3 of `abc` is the published value"
    );

    // The bytes are added in pieces and the digest is the same — a hasher
    // that only worked in one `update` would be a hasher nobody could use.
    let mut whole = Hasher::new(ChecksumAlgo::Blake3);
    whole.update(CONTENT);
    let whole = whole.finish();
    let mut pieces = Hasher::new(ChecksumAlgo::Blake3);
    for chunk in CONTENT.chunks(7) {
        pieces.update(chunk);
    }
    let pieces = pieces.finish();
    assert_eq!(
        whole, pieces,
        "the digest does not depend on how the bytes came"
    );
}

/// The CRC's check value: `123456789` → `0xCBF43926`.
#[test]
fn crc32_matches_its_check_value() {
    let digest = checksum(ChecksumAlgo::Crc32, b"123456789");
    assert_eq!(
        digest.hex(),
        "cbf43926",
        "the CRC of `123456789` is 0xCBF43926"
    );
    assert_eq!(
        digest.algo(),
        ChecksumAlgo::Crc32,
        "the checksum says which algorithm took it"
    );
}

/// `xxh3` is **gone**: the schema does not accept it, the code does not know
/// it, and a settings file that still names it is read with the default.
#[test]
fn xxh3_is_no_longer_an_allowed_value() {
    let spec = spec_for("transfer.checksum_algo").expect("the key is in the schema");
    let allowed = spec.allowed.expect("the key is an enum");
    assert!(
        !allowed.contains(&"xxh3"),
        "the schema does not accept `xxh3` any more: {allowed:?}"
    );
    assert!(
        allowed.contains(&"blake3") && allowed.contains(&"crc32"),
        "the two algorithms that remain are the ones the code has: {allowed:?}"
    );
    assert!(
        ChecksumAlgo::from_name("xxh3").is_none(),
        "the code does not know an algorithm the schema refuses"
    );

    // A settings file that names it is **refused** by the writer…
    let mut settings = Settings::default();
    let refused = settings.set("transfer.checksum_algo", "xxh3");
    assert!(
        refused.is_err(),
        "a value the schema does not accept is refused, not stored"
    );

    // …and read with the default, because the loader drops an invalid enum
    // value with a warning and the schema's default takes its place.
    let dir = tempfile::tempdir().expect("a temporary directory");
    let path = dir.path().join("settings.toml");
    fs::write(&path, "[transfer]\nchecksum_algo = \"xxh3\"\n").expect("the file is written");
    let loaded = Settings::load(&path).expect("the file loads");
    assert!(
        loaded
            .warnings()
            .iter()
            .any(|w| w.contains("checksum_algo")),
        "the file says what was wrong with it: {:?}",
        loaded.warnings()
    );
    let verifier = Verifier::from_settings(&loaded);
    assert_eq!(
        verifier.algo(),
        ChecksumAlgo::Blake3,
        "a file that names the removed algorithm is read with the default"
    );
}

/// The schema and the code are **one list**: a level the code has and the
/// schema does not is a level nobody can ask for, and the other way round.
#[test]
fn every_level_is_in_the_schema() {
    let spec = spec_for("transfer.verify").expect("the key is in the schema");
    let allowed = spec.allowed.expect("the key is an enum");
    let names: Vec<&str> = Verify::ALL.iter().map(|level| level.name()).collect();
    assert_eq!(
        allowed,
        &names[..],
        "the schema's allowed values and the code's levels are one list"
    );
    for name in allowed {
        assert!(
            Verify::from_name(name).is_some(),
            "the code knows the level `{name}` the schema allows"
        );
    }

    let spec = spec_for("transfer.checksum_algo").expect("the key is in the schema");
    let allowed = spec.allowed.expect("the key is an enum");
    let names: Vec<&str> = ChecksumAlgo::ALL.iter().map(|a| a.name()).collect();
    assert_eq!(
        allowed,
        &names[..],
        "the schema's allowed values and the code's algorithms are one list"
    );
}

/// The two keys are read out of the schema, and the schema's own defaults are
/// the ones the program starts with.
#[test]
fn the_settings_are_read_from_the_schema() {
    let settings = Settings::default();
    let verifier = Verifier::from_settings(&settings);
    assert_eq!(
        verifier.level(),
        Verify::Length,
        "the schema's default level"
    );
    assert_eq!(
        verifier.algo(),
        ChecksumAlgo::Blake3,
        "the schema's default algorithm"
    );

    let mut changed = Settings::default();
    changed
        .set("transfer.verify", "full")
        .expect("the key is in the schema");
    changed
        .set("transfer.checksum_algo", "crc32")
        .expect("the key is in the schema");
    let verifier = Verifier::from_settings(&changed);
    assert_eq!(verifier.level(), Verify::Full);
    assert_eq!(verifier.algo(), ChecksumAlgo::Crc32);
}

/// What each level asks the engine for: the hash in flight, the read-back of
/// the destination, and the server's own hash.
#[test]
fn the_levels_ask_the_engine_for_what_they_need() {
    let off = Verifier::new(Verify::Off, ChecksumAlgo::Blake3);
    assert!(!off.hashes_in_flight());
    assert!(!off.reads_destination_back());
    assert!(!off.wants_server_hash());

    let length = Verifier::new(Verify::Length, ChecksumAlgo::Blake3);
    assert!(!length.hashes_in_flight());
    assert!(!length.reads_destination_back());
    assert!(!length.wants_server_hash());

    let remote = Verifier::new(Verify::RemoteHash, ChecksumAlgo::Blake3);
    assert!(!remote.hashes_in_flight());
    assert!(!remote.reads_destination_back());
    assert!(
        remote.wants_server_hash(),
        "only `remote-hash` asks the server for its own hash"
    );

    let local = Verifier::new(Verify::Local, ChecksumAlgo::Blake3);
    assert!(
        local.hashes_in_flight(),
        "`local` hashes the bytes that leave the source"
    );
    assert!(!local.reads_destination_back());

    let full = Verifier::new(Verify::Full, ChecksumAlgo::Blake3);
    assert!(full.hashes_in_flight());
    assert!(
        full.reads_destination_back(),
        "only `full` reads the destination back"
    );
}

/// The rule, checked on the **source**: no level runs a command on the
/// server.
///
/// The check reads the module's own text and looks at the **code** — the part
/// of every line before a `//` — because a file that explains why it does not
/// run a command says the word `exec` in that explanation, and a grep that
/// cannot tell prose from code sends an author to delete the reason.
#[test]
fn no_level_runs_a_command_on_the_server() {
    // Compiled in: a path read at run time from `CARGO_MANIFEST_DIR` is fixed when the binary
    // is built, and a binary reused from a removed worktree read nothing.
    let text: String = include_str!("../src/verify.rs").to_string();
    let code: String = text
        .lines()
        .map(|line| match line.find("//") {
            Some(at) => &line[..at],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n");

    for needle in [
        "std::process",
        "Command::new",
        "process::Command",
        "sha256sum",
        "sh -c",
    ] {
        assert!(
            !code.contains(needle),
            "the verification runs no command on the server, and the code names `{needle}`"
        );
    }

    // The crate's manifest names no crate that could run one either — and the
    // check reads the **dependency lines**, not the whole file: the manifest
    // explains in a comment why there is no `tokio` here, and a check that
    // cannot tell a comment from a dependency sends an author to delete the
    // reason.
    let manifest =
        fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
            .expect("the manifest is readable");
    let dependencies: String = manifest
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    for needle in ["tokio", "russh", "duct", "subprocess", "std::process"] {
        assert!(
            !dependencies.contains(needle),
            "the engine is sans-IO, and a dependency line names `{needle}`"
        );
    }
}
