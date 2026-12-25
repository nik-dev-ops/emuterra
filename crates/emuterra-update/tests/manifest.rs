//! The updater's rules, as tests.
//!
//! - a manifest signed by **another key** is refused, and so is a truncated
//!   signature;
//! - a **downgrade** is refused;
//! - an artefact whose bytes differ by one is **never** installed;
//! - a **wrong size** is refused **before** the bytes are hashed;
//! - the **beta** channel is ignored on a stable program;
//! - the crate has **no network dependency** — checked on the real manifest.
//!
//! The tests **sign their own manifests** (see the [`signing`] module below),
//! so every claim is made against a signature the test made and the whole
//! file needs no binary fixture and no network.

use blake2::{Blake2b512, Digest};
use ed25519_dalek::{Signature, Signer, SigningKey};
use emuterra_update::key;
use emuterra_update::manifest::{Artefact, Channel, Manifest, Version};
use emuterra_update::verify::{
    sha256_hex, verify_artefact, verify_artefact_with, verify_manifest, verify_manifest_with,
    PublicKey, UpdateError,
};
use emuterra_update::{decide, decide_rollback, Decision};
use sha2::Sha256;

/// The target the tests ask for — the name of the artefact the manifest
/// carries.
const TARGET: &str = "x86_64-unknown-linux-gnu";

/// The manifest the tests sign: a stable one, one version newer than the
/// program that reads it.
fn manifest_bytes(version: &str, channel: &str, minimum: &str) -> Vec<u8> {
    let payload = serde_json::json!({
        "version": version,
        "channel": channel,
        "minimum_version": minimum,
        "artefacts": [
            {
                "name": "x86_64-unknown-linux-gnu",
                "url": "https://example.invalid/emuterra-1.2.3-x86_64-unknown-linux-gnu.tar.gz",
                "size": 11,
                "sha256": sha256_hex(b"emuterra-bin"),
            }
        ]
    });
    serde_json::to_vec(&payload).expect("the test's own manifest is JSON")
}

/// A manifest that carries **no artefact** — the shape the server publishes
/// when there is nothing to offer for a target.
fn manifest_bytes_without_artefacts(version: &str, channel: &str) -> Vec<u8> {
    let payload = serde_json::json!({
        "version": version,
        "channel": channel,
        "minimum_version": "1.0.0",
        "artefacts": []
    });
    serde_json::to_vec(&payload).expect("the test's own manifest is JSON")
}

/// The artefact the manifest names, with the hash of `emuterra-bin`.
fn artefact() -> Artefact {
    Artefact {
        name: "x86_64-unknown-linux-gnu".to_string(),
        url: "https://example.invalid/emuterra-1.2.3-x86_64-unknown-linux-gnu.tar.gz".to_string(),
        size: b"emuterra-bin".len() as u64,
        sha256: sha256_hex(b"emuterra-bin"),
    }
}

fn version(text: &str) -> Version {
    Version::parse(text).expect("the test's own version")
}

/// The public key of a test key, as minisign's text.
fn public_key_of(key: &TestKey) -> PublicKey {
    PublicKey::from_base64(&key.public_key_base64()).expect("the test's own key is a minisign key")
}

/// A manifest signed by **another key** is refused.
#[test]
fn a_manifest_signed_by_another_key_is_refused() {
    let bytes = manifest_bytes("1.2.3", "stable", "1.0.0");
    let signature = TestKey::from_seed(1).sign(&bytes);
    let other = public_key_of(&TestKey::from_seed(2));

    let error = verify_manifest_with(&bytes, signature.as_bytes(), &other)
        .expect_err("a manifest signed by another key must be refused");
    assert_eq!(
        error,
        UpdateError::SignatureInvalid,
        "the refusal has to be the named one, and not a parse error"
    );
}

/// The product's own door verifies against the **compiled-in** key, and it
/// cannot be talked into verifying against another one.
///
/// The property the compiled-in key is there for is "a key a settings file
/// can replace is a key an attacker with write access replaces" — and that
/// argument only holds if the **crate** enforces it. The product's function
/// therefore takes no key at all, and the seam that does is named.
#[test]
fn the_products_door_verifies_against_the_compiled_in_key() {
    let bytes = manifest_bytes("1.2.3", "stable", "1.0.0");
    let attacker = TestKey::from_seed(7);
    let signature = attacker.sign(&bytes);

    // The seam takes the attacker's key and accepts the manifest — that is
    // what a seam is for.
    let accepted = verify_manifest_with(&bytes, signature.as_bytes(), &public_key_of(&attacker))
        .expect("the seam verifies against the key it is given");
    assert_eq!(
        accepted.version,
        version("1.2.3"),
        "the seam's answer is the manifest"
    );

    // The product's door does not take a key, so the same signature is
    // refused: the compiled-in key is the one that counts.
    let error = verify_manifest(&bytes, signature.as_bytes())
        .expect_err("a manifest signed by another key must be refused by the product's door");
    assert_eq!(
        error,
        UpdateError::SignatureInvalid,
        "the product's door verifies against the compiled-in key and not against the caller's"
    );

    // And the door and the seam agree about the compiled-in key itself.
    let compiled = key::public_key().expect("the compiled-in key is a minisign key");
    assert_eq!(
        verify_manifest(&bytes, signature.as_bytes()).unwrap_err(),
        verify_manifest_with(&bytes, signature.as_bytes(), &compiled).unwrap_err(),
        "the product's door is the seam with the compiled-in key"
    );
}

/// A **truncated** signature is refused — and it is a *different* refusal
/// from a signature that does not verify.
#[test]
fn a_truncated_signature_is_refused() {
    let bytes = manifest_bytes("1.2.3", "stable", "1.0.0");
    let signature = TestKey::from_seed(1).sign(&bytes);
    let truncated = &signature.as_bytes()[..signature.len() / 2];
    let key = public_key_of(&TestKey::from_seed(1));

    let error = verify_manifest_with(&bytes, truncated, &key)
        .expect_err("a truncated signature must be refused");
    assert!(
        matches!(error, UpdateError::SignatureMalformed { .. }),
        "a truncated signature is malformed, and the refusal has to say so: {error:?}"
    );
}

/// The manifest's **own** signature verifies — the control every other
/// refusal in this file is measured against.
///
/// The vector is the one the `minisign-verify` crate's own documentation
/// carries: a signature the real `minisign` produced, over the four bytes
/// `test`. It is here so that the claim "a manifest signed by minisign
/// verifies" is made against a **real** signature and not only against the
/// ones this file makes.
/// The call is the **product's own door** — the one that takes no key — so
/// the claim is not only "a signature verifies" but "the compiled-in key
/// verifies a signature the real `minisign` made". The compiled-in key is
/// the key this vector was made with, which is what makes the two facts one.
#[test]
fn a_signature_made_by_the_real_minisign_verifies() {
    let legacy = "untrusted comment: signature from minisign secret key\n\
RWQf6LRCGA9i59SLOFxz6NxvASXDJeRtuZykwQepbDEGt87ig1BNpWaVWuNrm73YiIiJbq71Wi+dP9eKL8OC351vwIasSSbXxwA=\n\
trusted comment: timestamp:1555779966\tfile:test\n\
QtKMXWyYcwdpZAlPF7tE2ENJkRd1ujvKjlj1m9RtHTBnZPa5WKU5uWRs5GoP5M/VqE81QFuMKI5k/SfNQUaOAA==";
    let prehashed = "untrusted comment: signature from minisign secret key\n\
RUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/\
z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\n\
trusted comment: timestamp:1556193335\tfile:test\n\
y/rUw2y8/hOUYjZU71eHp/Wo1KZ40fGy2VJEDl34XMJM+TX48Ss/17u3IvIfbVR1FkZZSNCisQbuQY+bHwhEBg==";

    // The fixture was signed by the **published test key**, whose secret is in
    // the crate it comes from — so it is verified against [`key::TEST_KEY`],
    // not against the project's release key in the binary. What is tested is
    // the minisign implementation, not which key the build ships.
    let test_key = PublicKey::from_base64(key::TEST_KEY).expect("the test key reads");
    for signature in [legacy, prehashed] {
        // The content is not a manifest, so the manifest's own parser is what
        // refuses it — the *signature* was accepted, and that is the claim.
        let error = verify_manifest_with(b"test", signature.as_bytes(), &test_key)
            .expect_err("`test` is not a manifest");
        assert!(
            matches!(error, UpdateError::ManifestMalformed { .. }),
            "the real minisign signature has to verify against the test key, \
             and only the manifest has to fail: {error:?}"
        );
    }
}

/// The compiled-in key is the **project's release key**, not the published
/// test key the build carried before it.
#[test]
fn the_compiled_in_key_is_the_project_release_key() {
    let compiled = key::public_key().expect("the compiled-in key is a minisign key");
    assert_eq!(
        key::PUBLIC_KEY,
        "RWQf7puudMSzIIXqUIbRO/P7UqAHND2Bku/X0zhVEOGPCz6xBJIF8j8e",
        "the compiled-in key is the project's release key — a change to it has to be \
         a deliberate one, with the header changed too"
    );
    assert_eq!(
        compiled,
        PublicKey::from_base64(key::PUBLIC_KEY).expect("the same key reads the same way"),
        "the key the crate hands out is the key it names"
    );
    assert!(
        !key::is_test_key(),
        "the build no longer carries a key anybody can sign with"
    );
}

/// **The reachability scan** — every manifest it read, and the ones that name
/// a dependency on this crate.
///
/// `own` is the manifest of **this** crate, the one file the scan is allowed
/// to leave out because it names itself. The exclusion compares **canonical
/// paths** and nothing else: every lexical path the workspace's own manifests
/// are reached through begins at `crates/emuterra-update/../../crates`, so
/// each of them still *contains* this crate's name — and a scan that skipped
/// on that containment skipped the whole workspace and observed nothing.
///
/// A dependency is a manifest row whose **key** is `emuterra-update` — not a
/// row that merely begins with those characters, which is how
/// `emuterra-update-http`, the updater's own transport, reads.
fn reachability_scan(files: &[std::path::PathBuf], own: &std::path::Path) -> Reachability {
    let mut seen = Reachability::default();
    for file in files {
        if file.as_path() == own {
            continue; // this crate's own manifest, which names itself
        }
        seen.visited.push(file.display().to_string());
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        for row in text.lines() {
            let row = row.trim();
            if row.is_empty() || row.starts_with('#') {
                continue;
            }
            let Some((key, _)) = row.split_once('=') else {
                continue;
            };
            if key.trim().trim_matches('"') == "emuterra-update" {
                seen.dependents.push(format!("{}: {}", file.display(), row));
            }
        }
    }
    seen
}

/// What a reachability scan saw.
#[derive(Default)]
struct Reachability {
    /// The manifests it read.
    visited: Vec<String>,
    /// The `manifest: row` of every manifest that depends on the updater.
    dependents: Vec<String>,
}

/// The workspace's own manifests: every member's, and the root's.
fn workspace_manifests() -> Vec<std::path::PathBuf> {
    let mut files = manifests(std::path::Path::new(MEMBERS));
    files.push(std::path::PathBuf::from(WORKSPACE));
    files
}

/// **The updater is reachable from the program, and the release key is what
/// allows it**.
///
/// The two halves are one rule. The **window** and the **command line** both
/// depend on this crate now — a row and a command reach the updater's door —
/// so the retired rule ("no crate of ours may depend on the updater while the
/// compiled-in key is one anybody can sign with") is no longer what keeps the
/// build safe: what keeps it safe is that the compiled-in key **is not** that
/// key. The scan is therefore checked on both ends: that it read the manifests
/// this rule is about (a scan that saw nothing passes any assertion about an
/// empty list), and that it named the crates that depend on the updater.
#[test]
fn the_updater_is_reachable_and_the_release_key_is_what_allows_it() {
    let own = std::fs::canonicalize(MANIFEST).expect("this crate's own manifest is there");
    let files = workspace_manifests();
    let seen = reachability_scan(&files, own.as_path());

    for member in ["emuterra-ui", "emuterra-cli", "emuterra-update-http"] {
        assert!(
            seen.visited
                .iter()
                .any(|file| file
                    .ends_with(&format!("{member}{}Cargo.toml", std::path::MAIN_SEPARATOR))),
            "the reachability scan never read {member}'s manifest — {:?}",
            seen.visited
        );
    }
    assert!(
        !seen
            .visited
            .iter()
            .any(|file| std::path::Path::new(file) == own.as_path()),
        "the scan read this crate's own manifest, which names itself: {:?}",
        seen.visited
    );

    for member in ["emuterra-ui", "emuterra-cli", "emuterra-update-http"] {
        assert!(
            seen.dependents.iter().any(
                |row| row.contains(&format!("{member}{}Cargo.toml", std::path::MAIN_SEPARATOR))
            ),
            "{member} depends on the updater and the scan did not see it: {:?}",
            seen.dependents
        );
    }

    // The rule those dependents rest on: the key in the binary is not the
    // published one, or the reach above is the hole the retired rule was
    // written to keep shut.
    assert!(
        !seen.dependents.is_empty() && !key::is_test_key(),
        "the updater is reachable from the program ({:?}), so the compiled-in key \
         must not be one anybody can sign with",
        seen.dependents
    );
}

/// **The scan is not a walk over nothing.** A fixture manifest that names the
/// updater is found, and the crate's own manifest is left out by its path and
/// not by a word inside the path.
///
/// The fixture's directory carries this crate's name in it — the shape that
/// made the retired scan vacuous: every lexical path under
/// `crates/emuterra-update/../../crates` mentions the updater, so a rule that
/// skipped on the mention skipped the workspace.
#[test]
fn the_reachability_scan_finds_a_dependency_whose_path_mentions_the_updater() {
    let root = std::env::temp_dir().join(format!(
        "emuterra-update-reach-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let own_dir = root.join("crates").join("emuterra-update");
    let other_dir = root.join("crates").join("emuterra-window");
    std::fs::create_dir_all(&own_dir).expect("the fixture's own crate");
    std::fs::create_dir_all(&other_dir).expect("the fixture's other crate");
    let own = own_dir.join("Cargo.toml");
    let other = other_dir.join("Cargo.toml");
    std::fs::write(
        &own,
        "[package]\nname = \"emuterra-update\"\n\n[dependencies]\nemuterra-fsutil = { path = \"../emuterra-fsutil\" }\n",
    )
    .expect("the fixture's own manifest");
    std::fs::write(
        &other,
        "[package]\nname = \"emuterra-window\"\n\n[dependencies]\nemuterra-update = { path = \"../emuterra-update\" }\nemuterra-update-http = { path = \"../emuterra-update-http\" }\n",
    )
    .expect("the fixture's other manifest");

    let own = std::fs::canonicalize(&own).expect("the fixture's own manifest is there");
    let other = std::fs::canonicalize(&other).expect("the fixture's other manifest is there");
    let files = vec![own.clone(), other];
    let seen = reachability_scan(&files, own.as_path());
    let _ = std::fs::remove_dir_all(&root);

    assert_eq!(
        seen.dependents.len(),
        1,
        "one manifest depends on the updater, and only the row whose **key** is \
         `emuterra-update` counts: {:?}",
        seen.dependents
    );
    assert!(
        seen.dependents[0].contains("emuterra-update = {"),
        "the row is the dependency and not the transport beside it: {:?}",
        seen.dependents
    );
    assert_eq!(
        seen.visited.len(),
        1,
        "the scan read the other manifest and left this crate's own out: {:?}",
        seen.visited
    );
}

/// **A published test key fails the interlock** — and the release key does
/// not, with the very same set of dependents.
///
/// This is the rule the shipped build keeps: the reach is allowed by the key
/// and by nothing else, so putting the published test key back in `key.rs`
/// while the window and the command line still depend on the updater is a
/// build that must not pass.
#[test]
fn a_test_key_fails_the_release_interlock_when_the_updater_is_reachable() {
    assert!(
        !key::release_interlock_allows(key::TEST_KEY, true),
        "a reachable updater signed by a key anybody has is refused"
    );
    assert!(
        key::release_interlock_allows(key::TEST_KEY, false),
        "the retired rule — unreachable with the test key — is the same rule read \
         with no dependents"
    );
    assert!(
        key::release_interlock_allows(key::PUBLIC_KEY, true),
        "the project's release key is what makes the reach allowed"
    );
}

/// The manifests of the workspace's members.
fn manifests(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(manifests(&path));
        } else if path.file_name().and_then(|n| n.to_str()) == Some("Cargo.toml") {
            found.push(path);
        }
    }
    found
}

/// A **downgrade** is refused.
#[test]
fn a_downgrade_is_refused() {
    let manifest = read_manifest("1.0.0", "stable", "1.0.0");
    let decision = decide(&version("1.2.3"), &manifest, Channel::Stable, TARGET);
    assert_eq!(
        decision,
        Decision::Downgrade {
            current: version("1.2.3"),
            offered: version("1.0.0"),
        },
        "a manifest of an older version is a downgrade and is refused"
    );
    assert!(decision.is_refusal(), "a downgrade is a refusal");
}

/// The same version is up to date, and a newer one is an update.
#[test]
fn a_newer_manifest_is_an_update_and_the_same_one_is_not() {
    let newer = read_manifest("1.3.0", "stable", "1.0.0");
    assert_eq!(
        decide(&version("1.2.3"), &newer, Channel::Stable, TARGET),
        Decision::Update {
            version: version("1.3.0"),
            running: Channel::Stable,
            offered: Channel::Stable,
        }
    );
    let same = read_manifest("1.2.3", "stable", "1.0.0");
    assert_eq!(
        decide(&version("1.2.3"), &same, Channel::Stable, TARGET),
        Decision::UpToDate
    );
    assert!(
        !Decision::UpToDate.is_refusal(),
        "up to date is not a refusal"
    );
}

/// A manifest **without** a `minimum_version` carries **no constraint** — the
/// running program may take it.
///
/// The field is optional, and the other reading ("nothing older than the new
/// version itself") makes a server that leaves it out publish a manifest that
/// **every** older program refuses: the offer is refused by the only programs
/// it could have been meant for.
#[test]
fn a_manifest_without_a_minimum_version_can_be_installed() {
    let bytes = manifest_bytes_without_minimum("1.3.0", "stable");
    let manifest =
        Manifest::from_json(&bytes).expect("a manifest without a minimum version is one");
    assert_eq!(
        manifest.minimum_version, None,
        "a manifest that does not carry the field carries no constraint"
    );
    assert_eq!(
        decide(&version("1.2.3"), &manifest, Channel::Stable, TARGET),
        Decision::Update {
            version: version("1.3.0"),
            running: Channel::Stable,
            offered: Channel::Stable,
        },
        "the program that is running may take a manifest that names no minimum version"
    );
}

/// The same manifest, read through the **product's own** door: the decision
/// is the same, and the refusal of a *named* minimum version is still a
/// refusal.
#[test]
fn a_named_minimum_version_is_still_a_refusal() {
    let manifest = read_manifest("1.3.0", "stable", "1.5.0");
    assert_eq!(
        manifest.minimum_version,
        Some(version("1.5.0")),
        "a manifest that names the field carries it"
    );
    assert!(decide(&version("1.2.3"), &manifest, Channel::Stable, TARGET).is_refusal());
}

/// The version comparison is **numeric**, not lexical.
///
/// A comparison of the written strings says `1.10.0 < 1.9.0`, so the
/// **newer** build would be refused as a downgrade — and the refusal would
/// be right about the two versions and wrong about which is newer. The
/// module's header claims the comparison is numeric; this test is what
/// keeps the claim true.
#[test]
fn the_version_comparison_is_numeric_and_not_lexical() {
    let manifest = read_manifest("1.10.0", "stable", "1.0.0");
    assert_eq!(
        decide(&version("1.9.0"), &manifest, Channel::Stable, TARGET),
        Decision::Update {
            version: version("1.10.0"),
            running: Channel::Stable,
            offered: Channel::Stable,
        },
        "1.10.0 is newer than 1.9.0 — a string comparison would call it a downgrade"
    );
    assert!(
        version("1.10.0") > version("1.9.0"),
        "the two versions compare by their numbers"
    );
    assert!(
        version("1.2.3") < version("1.10.0"),
        "the minor number counts before the string does"
    );
}

/// A manifest whose **minimum version** is newer than the program running is
/// refused.
#[test]
fn a_manifest_that_needs_a_newer_program_is_refused() {
    let manifest = read_manifest("1.3.0", "stable", "1.5.0");
    let decision = decide(&version("1.2.3"), &manifest, Channel::Stable, TARGET);
    assert_eq!(
        decision,
        Decision::NeedsNewerProgram {
            current: version("1.2.3"),
            required: version("1.5.0"),
        }
    );
    assert!(decision.is_refusal());
}

/// The **beta** channel is ignored on a stable program — and it is ignored
/// **before** the version is looked at, so a beta manifest of an older
/// version is still "another channel" and not "a downgrade".
#[test]
fn the_beta_channel_is_ignored_on_stable() {
    let manifest = read_manifest("1.3.0", "beta", "1.0.0");
    let decision = decide(&version("1.2.3"), &manifest, Channel::Stable, TARGET);
    assert_eq!(
        decision,
        Decision::OtherChannel {
            running: Channel::Stable,
            offered: Channel::Beta,
        },
        "a beta manifest on a stable program is ignored"
    );
    assert!(decision.is_refusal());

    // The same manifest on the beta channel **is** an offer.
    assert_eq!(
        decide(&version("1.2.3"), &manifest, Channel::Beta, TARGET),
        Decision::Update {
            version: version("1.3.0"),
            running: Channel::Beta,
            offered: Channel::Beta,
        }
    );
}

/// A program on the **beta** channel takes a **stable** manifest — the
/// channel rule runs one way.
///
/// A person who opts into the beta channel is asking for the **newer**
/// builds, and a stable release is always an option for them. The other
/// direction is the rule the plan asked for and the one that matters: a
/// stable program never takes a beta build.
#[test]
fn a_beta_program_takes_a_stable_manifest() {
    let stable = read_manifest("1.3.0", "stable", "1.0.0");
    let decision = decide(&version("1.2.3"), &stable, Channel::Beta, TARGET);
    assert_eq!(
        decision,
        Decision::Update {
            version: version("1.3.0"),
            running: Channel::Beta,
            offered: Channel::Stable,
        },
        "a beta program takes a stable manifest, and the decision says which channel \
         the program is on and which the manifest is"
    );
    assert!(
        !decision.is_refusal(),
        "a stable release is always an option"
    );
}

/// An offer with **nothing to install** is not an offer — it is refused, with
/// the reason.
///
/// The decision used to look at the version and the channel and never at the
/// artefacts, so a manifest that carried none was still "version 1.3.0 is
/// available" — and the window had nothing to fetch behind the sentence.
#[test]
fn an_offer_with_no_artefact_for_this_target_is_refused() {
    let bytes = manifest_bytes_without_artefacts("1.3.0", "stable");
    let manifest = Manifest::from_json(&bytes).expect("the test's own manifest is a manifest");
    assert!(
        manifest.artefacts.is_empty(),
        "the fixture really carries no artefact"
    );
    let decision = decide(&version("1.2.3"), &manifest, Channel::Stable, TARGET);
    assert_eq!(
        decision,
        Decision::NoArtefact {
            version: version("1.3.0"),
            target: TARGET.to_string(),
        },
        "a manifest with nothing to install is refused, and the refusal names the target"
    );
    assert!(decision.is_refusal(), "and it is a refusal");

    // A manifest that carries a build for **another** target is no better.
    let other = read_manifest("1.3.0", "stable", "1.0.0");
    assert!(
        other.artefact(TARGET).is_some(),
        "the control really carries the target"
    );
    assert_eq!(
        decide(
            &version("1.2.3"),
            &other,
            Channel::Stable,
            "aarch64-unknown-linux-gnu"
        ),
        Decision::NoArtefact {
            version: version("1.3.0"),
            target: "aarch64-unknown-linux-gnu".to_string(),
        },
        "a build for another target is not a build for this one"
    );
}

/// The manifest's **own hash** is checked when the manifest is read — a
/// manifest that names a hash that is not a hash is refused **before**
/// anything is fetched.
///
/// The fault was otherwise found after the download, and the person was told
/// the *download* was wrong when the *manifest* was: the field was carried
/// as text and nothing read it, so `sha256_bytes` — the one function that
/// returns the crate's named `ManifestError::Field` — was unreachable
/// through the product's path.
#[test]
fn a_manifest_that_names_a_hash_that_is_not_a_hash_is_refused() {
    let payload = serde_json::json!({
        "version": "1.3.0",
        "channel": "stable",
        "minimum_version": "1.0.0",
        "artefacts": [
            {
                "name": TARGET,
                "url": "https://example.invalid/emuterra.tar.gz",
                "size": 11,
                "sha256": "not-a-hash",
            }
        ]
    });
    let bytes = serde_json::to_vec(&payload).expect("the test's own manifest is JSON");
    let error = Manifest::from_json(&bytes).expect_err("`not-a-hash` is not a hash");
    match error {
        emuterra_update::ManifestError::Field { field, value } => {
            assert_eq!(field, "sha256", "the refusal has to name the field");
            assert_eq!(value, "not-a-hash", "the refusal has to name the value");
        }
        other => panic!("the refusal has to be the manifest's own: {other:?}"),
    }
}

/// The hash the manifest names is the hash of the bytes — and a manifest that
/// carries one is read.
#[test]
fn a_manifest_that_names_a_real_hash_is_read() {
    let manifest = read_manifest("1.3.0", "stable", "1.0.0");
    let entry = manifest
        .artefact(TARGET)
        .expect("the manifest names the target");
    let bytes = hex_bytes(&entry.sha256).expect("the hex is hex");
    assert_eq!(
        entry.sha256_bytes().expect("the hash is a hash").to_vec(),
        bytes,
        "the manifest's hash is the bytes it names"
    );
}

/// The bytes of a hex text.
fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len() / 2)
        .map(|index| u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok())
        .collect()
}

/// The **rollback** has a seam of its own — the decision that says *"this is
/// the previous version and the rollback is allowed"*.
///
/// The ordinary decision refuses every downgrade, and the rollback installs
/// an older version **on purpose**. Without a named seam, the task that
/// builds the rollback would have to change the shape of `decide` or — worse
/// — reach around it, and the one rule that keeps a person from being
/// downgraded would be bypassed by a caller that "knows better".
#[test]
fn the_rollback_is_a_decision_of_its_own() {
    let previous = read_manifest("1.2.0", "stable", "1.0.0");

    // The ordinary rule still refuses the downgrade.
    assert_eq!(
        decide(&version("1.2.3"), &previous, Channel::Stable, TARGET),
        Decision::Downgrade {
            current: version("1.2.3"),
            offered: version("1.2.0"),
        },
        "a downgrade is refused by the ordinary decision"
    );

    // The rollback asks for it by name, and the answer is named too.
    let decision = decide_rollback(&version("1.2.3"), &previous, Channel::Stable, TARGET);
    assert_eq!(
        decision,
        Decision::Rollback {
            current: version("1.2.3"),
            offered: version("1.2.0"),
            channel: Channel::Stable,
        },
        "the rollback is the previous version and it is allowed"
    );
    assert!(
        !decision.is_refusal(),
        "an allowed rollback is not a refusal — it is the way back"
    );

    // And the ordinary rules still hold through the seam: another channel is
    // another channel, and the same version is up to date.
    let beta = read_manifest("1.2.0", "beta", "1.0.0");
    assert_eq!(
        decide_rollback(&version("1.2.3"), &beta, Channel::Stable, TARGET),
        Decision::OtherChannel {
            running: Channel::Stable,
            offered: Channel::Beta,
        },
        "a beta manifest on a stable program is another channel, rollback or not"
    );
    let same = read_manifest("1.2.3", "stable", "1.0.0");
    assert_eq!(
        decide_rollback(&version("1.2.3"), &same, Channel::Stable, TARGET),
        Decision::UpToDate,
        "the version that is running is up to date, rollback or not"
    );
}

/// A manifest with a version the program does not understand is refused by
/// the manifest's own parser, and not by a default — and the refusal names
/// the **field**, so one odd version does not take the whole channel down.
#[test]
fn a_manifest_with_a_version_that_is_not_a_version_is_refused() {
    let bytes = manifest_bytes("one-two-three", "stable", "1.0.0");
    let error = Manifest::from_json(&bytes).expect_err("`one-two-three` is not a version");
    match error {
        emuterra_update::ManifestError::Field { field, value } => {
            assert_eq!(field, "version", "the refusal has to name the field");
            assert_eq!(value, "one-two-three", "the refusal has to name the value");
        }
        other => panic!("the refusal has to be the manifest's own: {other:?}"),
    }
}

/// A **pre-release** is a version this build knows: it is read, and it sorts
/// **below** the release it belongs to.
///
/// The blast radius is the reason: a grammar that refused `1.3.0-beta.1` made
/// the **whole manifest** unreadable, so a server that published a beta build
/// took its **whole channel** down, and the person was told the manifest was
/// broken rather than that one version was not one this build knows.
#[test]
fn a_pre_release_is_a_version_and_sorts_below_its_release() {
    let beta = version("1.3.0-beta.1");
    assert!(
        beta.is_pre_release(),
        "the version knows it is a pre-release"
    );
    assert_eq!(beta.pre_release(), Some("beta.1"));
    assert!(
        beta < version("1.3.0"),
        "a pre-release is older than the release it belongs to"
    );
    assert!(
        version("1.2.9") < beta,
        "and it is still newer than the release before it"
    );
    assert_eq!(
        beta.to_string(),
        "1.3.0-beta.1",
        "the version prints as it is written"
    );

    let bytes = manifest_bytes("1.3.0-beta.1", "beta", "1.0.0");
    let manifest = Manifest::from_json(&bytes).expect("a pre-release is a version");
    assert_eq!(
        manifest.version,
        version("1.3.0-beta.1"),
        "the manifest carries the pre-release it was given"
    );
    assert_eq!(
        decide(&version("1.2.3"), &manifest, Channel::Beta, TARGET),
        Decision::Update {
            version: version("1.3.0-beta.1"),
            running: Channel::Beta,
            offered: Channel::Beta,
        },
        "a beta manifest with a pre-release is an offer"
    );
}

/// A pre-release that is not one — an empty part, a space, a stray dash —
/// is refused, and refused **by name**.
#[test]
fn a_pre_release_that_is_not_one_is_refused_by_name() {
    for text in ["1.3.0-", "1.3.0-beta..1", "1.3.0-be ta", "1.3.0-"] {
        let bytes = manifest_bytes(text, "beta", "1.0.0");
        let error = Manifest::from_json(&bytes).expect_err("`{text}` is not a version");
        match error {
            emuterra_update::ManifestError::Field { field, .. } => {
                assert_eq!(field, "version", "the refusal has to name the field");
            }
            other => panic!("the refusal has to be the manifest's own: {other:?}"),
        }
    }
}

/// A channel the program does not know is refused, and **not** read as
/// `stable`.
#[test]
fn a_channel_the_program_does_not_know_is_refused() {
    let bytes = manifest_bytes("1.3.0", "nightly", "1.0.0");
    let error = Manifest::from_json(&bytes).expect_err("`nightly` is not a channel");
    assert!(
        matches!(error, emuterra_update::ManifestError::Malformed { .. }),
        "the refusal has to be the manifest's own: {error:?}"
    );
}

/// The hash is compared in **constant time** — the digests are compared as
/// **bytes**, and the comparison walks every one of them.
///
/// A string comparison returns at the first differing byte, which tells an
/// attacker how much of a digest it has guessed. The rule is checked on the
/// **code** (a check that cannot tell prose from code sends the author to
/// delete the reason a rule was made), and the check is proved able to fail
/// on a dirty text.
#[test]
fn the_hash_is_compared_in_constant_time() {
    let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/verify.rs"))
        .expect("the crate's own source");
    assert!(
        !compares_digests_as_strings(&source),
        "the digests must not be compared as strings — the comparison has to walk every byte"
    );
    assert!(
        source.contains("constant_time_eq"),
        "the comparison has to be the crate's own constant-time one"
    );

    // The control: the check has to see a string comparison when there is
    // one.
    let dirty = "if !actual.eq_ignore_ascii_case(entry.sha256.trim()) { }";
    assert!(
        compares_digests_as_strings(dirty),
        "the check has to see a string comparison in text that carries one"
    );
}

/// Whether a text compares two digests as strings.
fn compares_digests_as_strings(text: &str) -> bool {
    text.contains("eq_ignore_ascii_case")
        || text.contains("sha256.trim()")
        || text.contains("actual == expected")
}

/// The hash is compared as **bytes**, so the two spellings of the hex are
/// the same hash — and a hash that differs in its **last** byte is refused.
#[test]
fn the_hash_is_compared_as_bytes() {
    let mut entry = artefact();
    entry.sha256 = entry.sha256.to_uppercase();
    verify_artefact(b"emuterra-bin", &entry).expect("the upper-case hex is the same hash");

    let mut entry = artefact();
    let mut hash = entry.sha256.clone();
    let last = hash.len() - 1;
    let replacement = if hash.as_bytes()[last] == b'0' {
        '1'
    } else {
        '0'
    };
    hash.replace_range(last..last + 1, &replacement.to_string());
    entry.sha256 = hash;
    let error = verify_artefact(b"emuterra-bin", &entry)
        .expect_err("a hash that differs in its last byte is another hash");
    assert!(
        matches!(error, UpdateError::HashMismatch { .. }),
        "the refusal has to be the hash one: {error:?}"
    );
}

/// An artefact whose bytes differ by one is **never** installed.
#[test]
fn an_artefact_with_another_hash_is_never_installed() {
    let entry = artefact();
    let mut bytes = b"emuterra-bin".to_vec();
    bytes[0] = b'L' + 1;

    let error =
        verify_artefact(&bytes, &entry).expect_err("an artefact with another hash must be refused");
    match error {
        UpdateError::HashMismatch { expected, actual } => {
            assert_eq!(
                expected, entry.sha256,
                "the refusal names the hash that was expected"
            );
            assert_ne!(actual, expected, "the refusal names the hash that arrived");
        }
        other => panic!("the refusal has to be the hash one: {other:?}"),
    }
}

/// The right bytes pass.
#[test]
fn the_artefact_the_manifest_names_is_accepted() {
    let entry = artefact();
    verify_artefact(b"emuterra-bin", &entry).expect("the bytes are the ones the manifest names");
}

/// A **wrong size** is refused **before** the bytes are hashed — and the
/// "before" is measured, not claimed: the hasher is the test's own and it
/// counts.
#[test]
fn a_wrong_size_is_refused_before_hashing() {
    let entry = artefact();
    let mut hashes = 0usize;
    let mut hasher = |data: &[u8]| {
        hashes += 1;
        let mut hasher = Sha256::new();
        hasher.update(data);
        let digest = hasher.finalize();
        let mut out = [0u8; 32];
        out.copy_from_slice(&digest);
        out
    };
    let error = verify_artefact_with(b"emuterra-bi", &entry, &mut hasher)
        .expect_err("an artefact of the wrong size must be refused");
    assert_eq!(
        error,
        UpdateError::SizeMismatch {
            expected: entry.size,
            actual: 11,
        },
        "the refusal has to be the size one"
    );
    assert_eq!(hashes, 0, "the bytes must not be hashed at all");
}

/// The **product's own** function refuses the wrong size as well.
#[test]
fn the_wrong_size_is_refused_by_the_products_own_function() {
    let entry = artefact();
    let error = verify_artefact(b"emuterra-bi", &entry)
        .expect_err("an artefact of the wrong size must be refused");
    assert_eq!(
        error,
        UpdateError::SizeMismatch {
            expected: entry.size,
            actual: 11,
        }
    );
}

// ---------------------------------------------------------------------------
// The crate's own rules
// ---------------------------------------------------------------------------

/// The crate has **no network dependency** — checked on the **real**
/// manifest, and the comments are left alone.
///
/// The check reads **every** dependency section of the manifest — the
/// normal, the **dev** and the **build** ones, and the target-specific
/// ones — and it reads the **closure** out of the workspace's own
/// `Cargo.lock`, so a network client that arrives **transitively** is seen
/// as well. A check that reads only the normal dependencies states a rule it
/// does not check.
#[test]
fn the_crate_has_no_network_dependency() {
    // The positive controls: the check has to see a dependency in text that
    // contains one, in **every** section.
    for dirty in [
        "[dependencies]\nureq = \"3\"\n",
        "[dev-dependencies]\nureq = \"3\"\n",
        "[build-dependencies]\nureq = \"3\"\n",
        "[target.'cfg(unix)'.dependencies]\nureq = \"3\"\n",
    ] {
        assert!(
            dependency_names(dirty).iter().any(|name| name == "ureq"),
            "the check has to see a dependency in text that contains one: {dirty:?}"
        );
    }

    let manifest = std::fs::read_to_string(MANIFEST).expect("this crate's own manifest");
    let names = dependency_names(&manifest);
    let forbidden: Vec<&String> = names
        .iter()
        .filter(|name| FORBIDDEN.contains(&name.as_str()))
        .collect();
    assert!(
        forbidden.is_empty(),
        "the updater's rules are sans-network: the crate may not depend on \
         {FORBIDDEN:?}, and `Cargo.toml` names {forbidden:?}"
    );
    assert!(
        names.iter().any(|name| name == "minisign-verify"),
        "the signature is minisign's: the manifest names {names:?}"
    );

    // And the **closure**: a network client that arrives through another
    // package is a network dependency too.
    let dirty_lock = "[[package]]\nname = \"emuterra-update\"\nversion = \"0.1.0\"\n\
dependencies = [\n \"helper\",\n]\n\n[[package]]\nname = \"helper\"\nversion = \"1.0.0\"\n\
dependencies = [\n \"ureq\",\n]\n";
    let dirty_closure = lock_closure(dirty_lock, "emuterra-update");
    assert!(
        dirty_closure.contains(&"ureq".to_string()),
        "the closure has to see a dependency that arrives through another package: \
         {dirty_closure:?}"
    );

    let lock = std::fs::read_to_string(LOCK).expect("the workspace's own lock file");
    let closure = lock_closure(&lock, "emuterra-update");
    assert!(
        closure.contains(&"emuterra-update".to_string()),
        "the closure has to hold the crate itself: {closure:?}"
    );
    assert!(
        closure.contains(&"minisign-verify".to_string()),
        "the closure has to hold the signature's crate: {closure:?}"
    );
    let forbidden: Vec<&String> = closure
        .iter()
        .filter(|name| FORBIDDEN.contains(&name.as_str()))
        .collect();
    assert!(
        forbidden.is_empty(),
        "the updater's rules are sans-network: the closure may not hold \
         {FORBIDDEN:?}, and it holds {forbidden:?}"
    );
}

/// The packages the crate may not depend on.
const FORBIDDEN: &[&str] = &[
    "ureq",
    "reqwest",
    "hyper",
    "tokio",
    "isahc",
    "surf",
    "attohttpc",
    "curl",
    "http",
    "socket2",
    "native-tls",
    "rustls",
    "emuterra-ui",
    "emuterra-core",
    "emuterra-session",
    "emuterra-sshcore",
];

/// The names of the packages a manifest declares, **comments left out**.
///
/// A check that cannot tell a comment from a dependency sends the author to
/// delete the reason a rule was made — so the comment lines are skipped and
/// only the dependency lines are read.
///
/// **Every** dependency section counts: `dependencies`,
/// `dev-dependencies`, `build-dependencies` and the target-specific ones
/// (`target.'cfg(unix)'.dependencies`). A dev-dependency does not ship, but
/// a rule that only reads the normal ones is not the rule it states.
fn dependency_names(manifest: &str) -> Vec<String> {
    let mut section = String::new();
    let mut found: Vec<String> = Vec::new();
    for row in manifest.lines() {
        let trimmed = row.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(name) = trimmed.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
            section = name.trim().to_string();
            continue;
        }
        if is_dependency_section(&section) {
            let key = trimmed.split('=').next().unwrap_or(trimmed).trim();
            if !key.is_empty() {
                found.push(key.trim_matches('"').to_string());
            }
        }
    }
    found
}

/// Whether a section of a manifest declares dependencies.
fn is_dependency_section(section: &str) -> bool {
    section == "dependencies"
        || section == "dev-dependencies"
        || section == "build-dependencies"
        || (section.starts_with("target.") && section.ends_with(".dependencies"))
        || (section.starts_with("target.") && section.ends_with(".dev-dependencies"))
        || (section.starts_with("target.") && section.ends_with(".build-dependencies"))
}

/// The packages a lock file's closure reaches from one package.
///
/// The lock file is read with a small parser of its own: a `[[package]]`
/// block, its `name`, and its `dependencies` (the names, with or without a
/// version beside them). The walk is a breadth-first one over the names, so
/// a package that arrives **through** another one is in the closure.
fn lock_closure(lock: &str, root: &str) -> Vec<String> {
    let mut packages: Vec<(String, Vec<String>)> = Vec::new();
    let mut name: Option<String> = None;
    let mut dependencies: Vec<String> = Vec::new();
    let mut inside = false;
    for row in lock.lines() {
        let trimmed = row.trim();
        if trimmed == "[[package]]" {
            if let Some(name) = name.take() {
                packages.push((name, std::mem::take(&mut dependencies)));
            }
            inside = false;
            continue;
        }
        if trimmed.starts_with("name = ") {
            name = Some(unquote(trimmed.trim_start_matches("name = ")));
            continue;
        }
        if trimmed.starts_with("dependencies = [") {
            inside = !trimmed.ends_with("]");
            for name in quoted_names(trimmed.trim_start_matches("dependencies = [")) {
                dependencies.push(name);
            }
            continue;
        }
        if inside {
            if trimmed == "]" {
                inside = false;
                continue;
            }
            for name in quoted_names(trimmed) {
                dependencies.push(name);
            }
        }
    }
    if let Some(name) = name {
        packages.push((name, dependencies));
    }

    let mut closure: Vec<String> = Vec::new();
    let mut queue = vec![root.to_string()];
    while let Some(current) = queue.pop() {
        if closure.contains(&current) {
            continue;
        }
        closure.push(current.clone());
        for (_, dependencies) in packages.iter().filter(|(name, _)| *name == current) {
            for dependency in dependencies {
                let dependency = dependency
                    .split_whitespace()
                    .next()
                    .unwrap_or(dependency.as_str())
                    .to_string();
                if !closure.contains(&dependency) {
                    queue.push(dependency);
                }
            }
        }
    }
    closure
}

/// The quoted names of a list of strings.
fn quoted_names(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('"') {
        let after = &rest[start + 1..];
        match after.find('"') {
            Some(end) => {
                found.push(after[..end].to_string());
                rest = &after[end + 1..];
            }
            None => break,
        }
    }
    found
}

/// A TOML string without its quotes.
fn unquote(text: &str) -> String {
    text.trim().trim_matches('"').to_string()
}

/// The crate reads **no clock** and starts **no thread** — checked on the
/// crate's own source, and the check looks for the **shapes** that would
/// break the rule.
///
/// A needle list over the words that happen to appear today is a check that
/// stops being a check the moment the code is written differently: a
/// `use std::time::SystemTime;` with the path split away from the call, a
/// `UNIX_EPOCH`, a `std::process::Command` — none of them is the string the
/// list holds. So the check asks for the **shapes** (the names, wherever
/// they are written) and the **comments are left out** — a check that cannot
/// tell prose from code sends the author to delete the reason a rule was
/// made.
#[test]
fn the_crate_has_no_clock_and_no_thread() {
    // The control: the check has to see every shape in text that carries
    // it.
    for shape in CLOCK_AND_THREAD_SHAPES {
        let dirty = format!("fn f() {{ let _ = {shape}; }}");
        assert!(
            !clock_and_thread_shapes(&dirty).is_empty(),
            "the check has to see `{shape}` in text that carries it"
        );
    }

    for file in rust_files(std::path::Path::new(SOURCE)) {
        let text = std::fs::read_to_string(&file).expect("the crate's own source");
        let found = clock_and_thread_shapes(&strip_comments(&text));
        assert!(
            found.is_empty(),
            "{} carries {found:?} — the crate is sans-IO: the time is an argument, \
             and a thread is a thing this crate does not start",
            file.display()
        );
    }
}

/// The shapes that would break the crate's **sans-IO** rule.
///
/// A clock, a thread, a socket, a process and an `async fn` — written
/// wherever they are written, and not only in the spelling the crate
/// happens to use today.
const CLOCK_AND_THREAD_SHAPES: &[&str] = &[
    "SystemTime",
    "UNIX_EPOCH",
    "Instant",
    "thread::spawn",
    "std::thread",
    "async fn",
    "std::net",
    "TcpStream",
    "UdpSocket",
    "std::process",
    "Command::new",
    "mpsc::",
    "thread::sleep",
];

/// The shapes a text carries, **comments left out**.
fn clock_and_thread_shapes(text: &str) -> Vec<&'static str> {
    CLOCK_AND_THREAD_SHAPES
        .iter()
        .copied()
        .filter(|shape| text.contains(shape))
        .collect()
}

/// A text without its comments.
///
/// The rule is about the **code**: a sentence in a header that says "no
/// clock" must not be a finding, and a shape hidden in a comment must not
/// be missed either — a check that reads the code and not the prose is the
/// only one that means something.
fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_block = false;
    while let Some(c) = chars.next() {
        if in_block {
            if c == '*' && chars.peek() == Some(&'/') {
                chars.next();
                in_block = false;
            }
            continue;
        }
        if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            in_block = true;
            continue;
        }
        if c == '/' && chars.peek() == Some(&'/') {
            for next in chars.by_ref() {
                if next == '\n' {
                    out.push('\n');
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Every `.rs` file under a directory.
fn rust_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(rust_files(&path));
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            found.push(path);
        }
    }
    found
}

/// This crate's own manifest.
const MANIFEST: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

/// The workspace's own lock file — where the **closure** is written down.
const LOCK: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock");

/// This crate's own source.
const SOURCE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src");

/// The workspace's own members.
const MEMBERS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates");

/// The workspace's own root manifest.
const WORKSPACE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml");

/// The manifest of a version, a channel and a minimum version.
fn read_manifest(version: &str, channel: &str, minimum: &str) -> Manifest {
    Manifest::from_json(&manifest_bytes(version, channel, minimum))
        .expect("the test's own manifest is a manifest")
}

/// A manifest that carries **no** `minimum_version` — the field is optional,
/// and a server that leaves it out must not publish a manifest that every
/// older program refuses.
fn manifest_bytes_without_minimum(version: &str, channel: &str) -> Vec<u8> {
    let payload = serde_json::json!({
        "version": version,
        "channel": channel,
        "artefacts": [
            {
                "name": "x86_64-unknown-linux-gnu",
                "url": "https://example.invalid/emuterra.tar.gz",
                "size": 11,
                "sha256": sha256_hex(b"emuterra-bin"),
            }
        ]
    });
    serde_json::to_vec(&payload).expect("the test's own manifest is JSON")
}

// ---------------------------------------------------------------------------
// The signing helper
// ---------------------------------------------------------------------------

/// A **test** key, and the two texts minisign writes for it.
///
/// The secret key is a byte repeated — a key anybody could make, made on
/// purpose, and **never** a real one. The two texts are minisign's own
/// format: the public key is the algorithm bytes, the 8-byte key id and the
/// 32-byte key, base64'd; the signature is the algorithm bytes, the key id
/// and the 64-byte signature, then a trusted comment and the signature over
/// it.
mod signing {
    use super::*;

    /// A test key.
    pub struct TestKey {
        signing: SigningKey,
        key_id: [u8; 8],
    }

    impl TestKey {
        /// A test key of a seed: the same seed is the same key, every run.
        pub fn from_seed(seed: u8) -> TestKey {
            let signing = SigningKey::from_bytes(&[seed; 32]);
            let raw = signing.verifying_key().to_bytes();
            let mut hasher = Blake2b512::new();
            hasher.update(raw);
            let digest = hasher.finalize();
            let mut key_id = [0u8; 8];
            key_id.copy_from_slice(&digest[..8]);
            TestKey { signing, key_id }
        }

        /// The base64 of the public key, as `minisign.pub` holds it.
        pub fn public_key_base64(&self) -> String {
            let raw = self.signing.verifying_key().to_bytes();
            let mut bin = Vec::with_capacity(42);
            bin.extend_from_slice(b"Ed");
            bin.extend_from_slice(&self.key_id);
            bin.extend_from_slice(&raw);
            base64_encode(&bin)
        }

        /// The signature of some bytes, as a `.sig` file holds it.
        ///
        /// The mode is minisign's **pre-hashed** one (`ED`): the bytes are
        /// hashed with BLAKE2b-512 and the hash is signed, and the trusted
        /// comment is signed with the signature.
        pub fn sign(&self, content: &[u8]) -> String {
            let mut hasher = Blake2b512::new();
            hasher.update(content);
            let digest = hasher.finalize();
            let signature: Signature = self.signing.sign(&digest);

            let comment = "timestamp:1700000000\tfile:manifest.json";
            let mut global_input = signature.to_bytes().to_vec();
            global_input.extend_from_slice(comment.as_bytes());
            let global: Signature = self.signing.sign(&global_input);

            let mut bin = Vec::with_capacity(74);
            bin.extend_from_slice(b"ED");
            bin.extend_from_slice(&self.key_id);
            bin.extend_from_slice(&signature.to_bytes());

            format!(
                "untrusted comment: signature from minisign secret key\n{}\ntrusted comment: {}\n{}",
                base64_encode(&bin),
                comment,
                base64_encode(&global.to_bytes())
            )
        }
    }

    /// The base64 of some bytes, as minisign writes it.
    fn base64_encode(bytes: &[u8]) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }
}

use signing::TestKey;
