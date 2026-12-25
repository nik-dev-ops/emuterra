//! The **compiled-in** public key — the one the update manifest is verified
//! against.
//!
//! ## Why the key is compiled in and not a setting
//!
//! It is not a setting, and it must not become one: a key a settings file can
//! replace is a key an attacker with write access to `settings.toml` replaces,
//! and the whole point of the signature is that the manifest is signed by *us*
//! and by nobody else.
//!
//! ## The key is the project's release key
//!
//! The owner authorized the release key. It was generated with `minisign -G`
//! on this machine; the **secret** lives outside the repository
//! (`~/.config/emuterra/release/minisign.key`, mode `600`) and the public key
//! is committed as [`packaging/minisign.pub`](../../packaging/minisign.pub).
//! `ci/release.sh` signs `SHA256SUMS` and the update manifest with it.
//!
//! **The test key is kept beside it** ([`TEST_KEY`]) because the property
//! *"is the compiled-in key one anybody can sign with?"* is a fact the program
//! must be able to answer. It is no longer true of this build: [`is_test_key`]
//! answers `false`, and the test
//! `the_compiled_in_key_is_the_project_release_key` makes a future change to
//! this constant a deliberate one, with this header changed too.
//!
//! The Authenticode certificate is still pending; a Windows executable is not
//! signed by this key.
//!
//! The key is the **base64** of minisign's 42-byte public key (the algorithm
//! bytes, the 8-byte key id and the 32-byte key), and it is the same text
//! the `minisign.pub` file holds on its second line.
//!
//! ## The crypto behind the signature is a **second** implementation
//!
//! `minisign-verify` has no dependencies of its own and **vendors** the
//! Ed25519, the SHA-512 and the BLAKE2b it needs — 2 195 lines of it, with no
//! `unsafe`. It is a decision somebody has to own, and it is recorded there.

/// The public key the update manifest is verified against.
///
/// The **project's release key** — see the module's header. Its secret is
/// outside the repository; the public half is `packaging/minisign.pub`.
pub const PUBLIC_KEY: &str = "RWQf7puudMSzIIXqUIbRO/P7UqAHND2Bku/X0zhVEOGPCz6xBJIF8j8e";

/// ## Why the key is named here and not only in [`PUBLIC_KEY`]
///
/// Because a program has to be able to ask **"is the key in this build a key
/// anybody can sign with?"** — and the answer is a **fact about the compiled-in
/// key**, not a fact a front end keeps in its head. The updater's rules are
/// signed by the key in the binary, so the key in the binary decides what a
/// manifest is worth.
///
/// ## What the answer is for
///
/// The header above says it: [`is_test_key`] is **how** the program asks, and
/// [`release_interlock_allows`] is the rule the answer and the reach are
/// weighed against — one named function, so that the CLI, the window and the
/// release check cannot each keep their own copy of it:
///
/// - a **check** may still read a manifest — reading is harmless, and the
///   rules above the socket are worth exercising;
/// - an **install** may not happen — anybody can sign a manifest this build
///   would believe, so a build installed from one is a build somebody else
///   wrote. The refusal is the interlock, and it lifted the moment the owner
///   replaced [`PUBLIC_KEY`] with the release key.
pub const TEST_KEY: &str = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";

/// Whether the compiled-in key is still the **published test key**.
///
/// `true` means the key in this build is one anybody can sign with, and
/// therefore that **nothing may be installed** through it.
pub fn is_test_key() -> bool {
    PUBLIC_KEY == TEST_KEY
}

/// **The release interlock**, as one rule over a key and a reach.
///
/// The published test key's secret is in public, so anybody can sign a
/// manifest this build would believe: while a build carries it, the updater
/// may not be **reachable** — no window row and no command may lead to an
/// install. The project's release key lifts the rule, and the reach is then
/// what it was always meant to be: a person's *Help → Check for updates…*,
/// and `emt update install`.
///
/// `reachable` is the fact the workspace's own manifests answer — whether any
/// crate of ours depends on this one — and it is an **argument** and not a
/// read of the filesystem, because this crate reads no machine (its header,
/// and `crates/emuterra-update/tests/manifest.rs::the_crate_has_no_clock_and_no_thread`).
///
/// The rule is here and not in a front end for the reason [`is_test_key`] is
/// here: the window and the command line must not each keep their own copy of
/// when an install is allowed, and the release check must not be a sentence in
/// a test that no product code says.
#[must_use]
pub fn release_interlock_allows(public_key: &str, reachable: bool) -> bool {
    !(reachable && public_key == TEST_KEY)
}

/// The compiled-in key, read.
///
/// The one place the key is turned into something a signature can be checked
/// against, so that a caller cannot read it from two places and get two
/// answers.
pub fn public_key() -> Result<crate::verify::PublicKey, crate::verify::UpdateError> {
    crate::verify::PublicKey::from_base64(PUBLIC_KEY).map_err(|e| {
        crate::verify::UpdateError::KeyInvalid {
            message: e.to_string(),
        }
    })
}
