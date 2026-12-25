//! The **updater** — the manifest, its signature, the decision to install,
//! the verification of an artefact, the fetch and the staging.
//!
//! The crate holds the part of the updater that is **decisions, verification
//! and the rules of the fetch and the staging**. What it does **not** hold is
//! the HTTP client and the wiring into the program: the bytes come through a
//! **seam** ([`fetch::Transport`]) and the product's own client answers it,
//! and nothing in the tree depends on this crate yet.
//!
//! ## What is here
//!
//! - [`manifest`] — the manifest: the version, the channel, the minimum
//!   version and the artefacts;
//! - [`verify`] — `verify_manifest` (the signature, against the
//!   **compiled-in** key) and `verify_artefact` (the size and the SHA-256);
//!   `verify_manifest_with` is the **seam** that takes a key, and it is
//!   named as one — the product's door does not take a key at all;
//! - [`decide`] — `decide`: what the program does with a manifest it has read,
//!   and `decide_rollback`: the **named** seam the rollback comes through;
//! - [`fetch`] — the **four** settings the updater reads, whether a check is
//!   due, and the two fetches — over the **seam** the bytes come through;
//! - [`stage`] — the staging: the download beside, the verification, the
//!   staged file and the swap the next start performs;
//! - [`rollback`] — the rollback: the marker the program writes when its
//!   window draws, and the answer the launcher gets when the build in place
//!   never drew;
//! - [`key`] — the **compiled-in** public key, and why it is not a setting.
//!
//! ## What this crate does **not** depend on, and why
//!
//! It depends on **no crate of ours that has a dependency of its own**: not
//! on `emuterra-ui` (no window), not on `emuterra-core` (no SSH), not on
//! `emuterra-session` (no settings and no paths — the channel, the running
//! version, the four update settings and the time are **arguments**, so the
//! rules are testable without a settings file and without a machine). The one
//! crate of ours it does depend on is **`emuterra-fsutil`**, which has **no
//! dependency at all** (`std` and `cfg(unix)`) and holds the tree's contract
//! about how a file is written to disk — the staging writes its files through
//! it and does not write a file of its own way.
//!
//! It depends on **no network library** and opens no socket: the crate is
//! testable without a network, and the rule is checked on the real manifest
//! by `tests/manifest.rs::the_crate_has_no_network_dependency`. The fetch
//! therefore goes through a **seam** ([`fetch::Transport`]) and the HTTP
//! client is the product's.
//!
//! It reads **no clock** and starts **no thread**: the time is an argument
//! wherever a time is needed, and the crate's own source is checked for both
//! by `tests/manifest.rs::the_crate_has_no_clock_and_no_thread`.
//!
//! **Why it matters:** a rule that can only be checked with a socket, a
//! window or a host is a rule that is checked once and then believed; these
//! are the rules a person is told about when an update is refused, and they
//! are worth being able to test exactly.
//!
//! ## The packages
//!
//! `minisign-verify` (the signature format), `serde`/`serde_json` (the
//! manifest's JSON) and `sha2` (the artefact's hash). `minisign-verify` is
//! the **one** package this crate adds to `Cargo.lock`; the other two were
//! already there. The staging added **`emuterra-fsutil`**, a crate of ours
//! with **no dependency at all** — so the edge adds **no package** to the
//! lock, only a line in it.
//!
//! ## The crypto is a **second** implementation, and that is a decision
//!
//! **The tree's own crypto cannot do minisign's format, and the crate that
//! does the format brings its own curve arithmetic with it.** `minisign-verify
//! 0.3.0` has **no dependencies of its own**, and it **vendors** the
//! cryptography it needs: `src/crypto/ed25519.rs` (56 lines),
//! `curve25519.rs` (1 413), `sha512.rs` (359), `blake2b.rs` (288) and
//! `cryptoutil.rs` (73) — **2 195 lines** of it, with no `unsafe`. So the
//! updater's signature is checked by a **second crypto implementation**
//! beside the tree's own, and that is worth knowing rather than discovering.
//!
//! **What the alternatives were, measured:**
//!
//! - **The tree's own `aws-lc-rs` (1.18.2) *does* implement Ed25519** —
//!   `signature::Ed25519KeyPair`, `signature::Ed25519PublicKey` and the
//!   `ED25519` verification algorithm. What it does **not** implement is
//!   **minisign's format**: the pre-hashed mode (BLAKE2b-512 over the
//!   bytes), the 8-byte key id and the signed trusted comment would all
//!   have to be written here. Using the tree's own crypto therefore does
//!   not remove a second implementation — it replaces one dependency with
//!   a hand-written format layer, which is **more** code to own, not less.
//! - **`ed25519-dalek 3.0.0`** (already in `Cargo.lock`, through
//!   `ssh-key`/`russh` and the `trust` closure) would be the maintained
//!   curve implementation, and it would add roughly **eight** packages to
//!   the **fast** CLI closure — the closure the budget in
//!   `docs/budgets.md` is about.
//! - **`ring` is not in `Cargo.lock` at all** (0.17.14 is only in this
//!   machine's registry cache), so it is not an answer that costs nothing.
//!
//! **How the second implementation is checked:** the tests **sign** with
//! `ed25519-dalek` — an **independent** implementation — and the
//! verification is done by the dependency's own curve arithmetic, so the
//! two agree on every manifest the suite verifies; the pre-hash is
//! computed twice as well (the dependency's own BLAKE2b and the `blake2`
//! crate); and one test carries a signature the **real `minisign`**
//! produced, so the claim is made against a signature from outside this
//! repository.
//!
//! **What is known about the vendored curve code, and why it does not
//! matter here:** it is the curve25519-dalek **0.13-era** implementation —
//! it checks `S < L` and refuses the identity public key, and it does
//! **not** carry the non-canonical-`y` check that was added later. That is
//! not exploitable in this crate, because the public key is a **fixed
//! compiled-in constant** that nobody can choose.

#![forbid(unsafe_code)]

pub mod check_log;
pub mod decide;
pub mod fetch;
pub mod key;
pub mod manifest;
pub mod rollback;
pub mod stage;
pub mod verify;

pub use check_log::CheckLog;
pub use decide::{decide, decide_rollback, Decision};
pub use fetch::{
    check, check_fresh_with, check_with, fetch_artefact, fetch_manifest, fetch_manifest_with,
    Check, FetchError, Transport, UpdateSettings,
};
pub use manifest::{current_target, Artefact, Channel, Manifest, ManifestError, Version};
pub use rollback::{Outcome, PendingRollback, Rollback, RollbackError};
pub use stage::{Pending, StageError, Staged, Staging, Swapped};
pub use verify::{
    sha256_hex, verify_artefact, verify_artefact_with, verify_manifest, verify_manifest_with,
    PublicKey, UpdateError,
};
