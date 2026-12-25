//! The **fetch** — what the updater asks the update server for, and what it
//! does with the answer.
//!
//! ## What is here
//!
//! - [`UpdateSettings`] — the **four** settings the updater reads
//!   (`update.url`, `update.channel`, `update.check` and
//!   `update.check_interval_h`), as the program hands them over;
//! - [`check_due`] — whether a check is due at all, as a **pure** function of
//!   the settings, the time of the last check and the time now;
//! - [`Transport`] — the **seam** the bytes come through, and
//! - [`fetch_manifest`], [`fetch_artefact`] and [`check`] — the two fetches
//!   and the whole check.
//!
//! ## The transport is a **seam**, and that is the design
//!
//! So the fetch is written against a **trait** and the HTTP client is the
//! **product's** business: the tree already carries one (`ureq` over `rustls`,
//! in `emuterra-ai`), and a second one here would be a second copy of a
//! decision that was made once.
//!
//! **What the seam buys.** Every rule above the socket is a test that needs no
//! network: an empty URL, a channel that asks for the wrong manifest, a
//! manifest whose signature does not verify, an artefact whose bytes differ by
//! one. The test file of this crate proves them over a **real HTTP exchange**
//! on the loopback — the bytes travel over a socket, the rules do not care.
//!
//! ## The settings are **arguments**, and so is the time
//!
//! The crate depends on **no crate of ours** (not on `emuterra-session`, which
//! holds the settings and the paths), so it cannot read `settings.toml` and it
//! does not know where the program's files are. The four values are read by the
//! program and **handed over**, and the time is an argument for the same
//! reason the crate reads no clock: `check_due` answers the same for the same
//! three facts, and a check that depends on a clock is a check that cannot be
//! tested at a fixed moment.
//!
//! ## What is **not** here
//!
//! - the **decision** — what the program does with a manifest it has read
//!   ([`crate::decide`]);
//! - the **verification** — the signature and the artefact's bytes
//!   ([`crate::verify`]); the fetch calls it and does not repeat it;
//! - the **staging** — where a verified download waits for the next start
//!   ([`crate::stage`]);
//! - the **HTTP client** — the product's, as the header above says.

use crate::decide::{decide, Decision};
use crate::manifest::{Artefact, Channel, Manifest, Version};
use crate::verify::{verify_artefact, verify_manifest_with, PublicKey, UpdateError};
use std::fmt;

/// The settings the updater reads, as the program hands them over.
///
/// The four keys are: `update.url`,
/// `update.channel`, `update.check` and `update.check_interval_h`.
///
/// ## Why they are a struct and not four parameters
///
/// Because they are **one decision** — "is there an update server, which
/// channel, and how often may we ask" — and a function that takes four
/// parameters can be called with them in the wrong order. The struct is the
/// decision, and the order of the fields cannot be got wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateSettings {
    /// `update.url` — the base URL of the update server.
    ///
    /// **Empty is the default**, and an empty URL means the updater is **not
    /// configured**: nothing is fetched and no request is made.
    pub url: String,
    /// `update.channel` — the channel the program is on (`stable` or `beta`).
    pub channel: Channel,
    /// `update.check` — whether the program checks **on its own**.
    ///
    /// The check is **on by default** and it is the one request the program
    /// makes without being asked. This switch turns that request **off**; it
    /// does not turn off a check the **person** asks for.
    pub check: bool,
    /// `update.check_interval_h` — the hours between two checks.
    ///
    /// The schema's range is 1..720 hours.
    pub check_interval_h: u32,
}

impl UpdateSettings {
    /// The settings, as the program reads them.
    pub fn new(
        url: impl Into<String>,
        channel: Channel,
        check: bool,
        check_interval_h: u32,
    ) -> UpdateSettings {
        UpdateSettings {
            url: url.into(),
            channel,
            check,
            check_interval_h,
        }
    }

    /// The base URL, without a trailing slash — or `None` when the setting is
    /// empty.
    ///
    /// The trailing slash is removed here and not at every use, because a base
    /// URL of `https://example.invalid/` and one of `https://example.invalid`
    /// are the same server and must not produce two different manifest URLs.
    pub fn base(&self) -> Option<&str> {
        let trimmed = self.url.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.trim_end_matches('/'))
        }
    }

    /// Whether the updater is **configured at all**.
    ///
    /// This is the whole of "an empty URL checks nothing": with no server
    /// named, there is nothing to ask, and the answer is *no* before any
    /// socket is opened.
    pub fn is_configured(&self) -> bool {
        self.base().is_some()
    }

    /// The URL of the **manifest** for this channel.
    ///
    /// The layout is `{base}/{channel}/manifest.json` — the channel is a
    /// **directory**, so a server that publishes two channels publishes two
    /// directories and one file in each. The signature is the manifest's URL
    /// with `.minisig` added, which is the name `minisign` itself writes
    /// (`minisign -Sm` beside the file it signs).
    pub fn manifest_url(&self) -> Option<String> {
        self.base()
            .map(|base| format!("{base}/{}/manifest.json", self.channel.as_str()))
    }

    /// The URL of the **manifest's signature**.
    pub fn signature_url(&self) -> Option<String> {
        self.manifest_url().map(|url| format!("{url}.minisig"))
    }

    /// Whether a check is due.
    ///
    /// The three rules, in this order:
    ///
    /// 1. **the check is off**, or the interval is **zero hours** — no;
    /// 2. **no server is named** — no;
    /// 3. **the interval has not passed** — no.
    ///
    /// A check that has never run is **due**: the first check a program makes
    /// is the one that finds out whether there is anything to find.
    ///
    /// Zero hours is **never**, and not "always". The schema's floor is one
    /// hour, so the value only arrives from a caller that means it, and a rule
    /// that read it as an interval of no length would turn "do not ask on your
    /// own" into "ask on every frame".
    ///
    /// The time is an argument (`now`, in seconds since the epoch) and the
    /// last check is an argument too, so the answer is the same for the same
    /// three facts — and a rule that depends on a clock is a rule that cannot
    /// be tested at a fixed moment.
    pub fn check_due(&self, last_check: Option<u64>, now: u64) -> bool {
        if !self.check || self.check_interval_h == 0 || !self.is_configured() {
            return false;
        }
        let Some(last) = last_check else {
            return true;
        };
        let interval = u64::from(self.check_interval_h).saturating_mul(3600);
        // A clock that went backwards answers "not due": the program asks
        // again at the next start rather than asking twice in a second.
        now.saturating_sub(last) >= interval
    }

    /// The moment the **next** check is due, in seconds since the epoch, or
    /// `None` when the program never asks on its own.
    ///
    /// `check_due` answers the window's other question — *is the one I woke for
    /// the one I may ask* — and a window that sleeps between two checks needs
    /// the moment, not the yes. The two are one rule read twice, and this is
    /// built on [`check_due`](Self::check_due) so that they cannot disagree:
    /// a check that is never due has no next moment, and a check that is due is
    /// due **now**.
    pub fn next_check_at(&self, last_check: Option<u64>, now: u64) -> Option<u64> {
        if !self.check || self.check_interval_h == 0 || !self.is_configured() {
            return None;
        }
        if self.check_due(last_check, now) {
            return Some(now);
        }
        let interval = u64::from(self.check_interval_h).saturating_mul(3600);
        Some(last_check?.saturating_add(interval))
    }
}

/// The way the updater reaches the network.
///
/// A **seam**, and the crate's own header says why: the HTTP client is the
/// product's, the rules above the socket are the crate's, and a rule that can
/// only be checked with a socket is a rule that is checked once and then
/// believed.
///
/// A transport reports a **status** it does not like as
/// [`FetchError::Status`] and a failure to reach the server as
/// [`FetchError::Transport`] — the two are different facts, and the product
/// says different things about them.
pub trait Transport {
    /// The bytes of `url`.
    fn get(&self, url: &str) -> Result<Vec<u8>, FetchError>;
}

/// Everything the fetch can refuse, named.
///
/// The **kind** is the contract and not the sentence: a front end shows these
/// to a person and a script branches on them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The updater is **not configured**: `update.url` is empty.
    ///
    /// Nothing was requested — the answer is given before the transport is
    /// asked for anything.
    NotConfigured,
    /// The transport could not reach the URL.
    Transport {
        /// The URL that was asked for.
        url: String,
        /// What the transport said.
        message: String,
    },
    /// The server answered with a status that is not a success.
    Status {
        /// The URL that was asked for.
        url: String,
        /// The status the server answered with.
        status: u16,
    },
    /// The answer was **refused**: the signature, the manifest or the artefact.
    ///
    /// The updater's own refusal ([`UpdateError`]) is carried as it is, so
    /// that the reason a manifest was not believed — a signature from another
    /// key, a truncated signature, a hash that differs by one — is not lost
    /// on the way out.
    Refused(UpdateError),
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FetchError::NotConfigured => {
                write!(f, "no update server is configured (`update.url` is empty)")
            }
            FetchError::Transport { url, message } => {
                write!(f, "cannot fetch `{url}`: {message}")
            }
            FetchError::Status { url, status } => {
                write!(f, "the server answered `{url}` with status {status}")
            }
            FetchError::Refused(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for FetchError {}

/// Fetches the manifest for the channel and **verifies** it.
///
/// This is the **product's door**: the signature is checked against the
/// **compiled-in** key ([`crate::key`]), and a caller cannot hand this
/// function a key of its own. The seam that does is
/// [`fetch_manifest_with`], and it is named as one.
pub fn fetch_manifest(
    transport: &impl Transport,
    settings: &UpdateSettings,
) -> Result<Manifest, FetchError> {
    let key = crate::key::public_key().map_err(FetchError::Refused)?;
    fetch_manifest_with(transport, settings, &key)
}

/// Fetches the manifest for the channel and verifies it against **the key the
/// caller names**.
///
/// **This is the seam, and it is named as one.** It exists for the tests —
/// which sign their own manifests and cannot sign with the compiled-in key —
/// and for nothing else: a product that reaches around [`fetch_manifest`] to
/// pick its own key has undone the one property the compiled-in key is there
/// for.
pub fn fetch_manifest_with(
    transport: &impl Transport,
    settings: &UpdateSettings,
    key: &PublicKey,
) -> Result<Manifest, FetchError> {
    // The URL is resolved **first**: an updater with no server named must
    // not open a socket, and the answer to "an empty URL checks nothing" is
    // given before the transport is asked for anything.
    let manifest_url = settings.manifest_url().ok_or(FetchError::NotConfigured)?;
    let signature_url = settings.signature_url().ok_or(FetchError::NotConfigured)?;
    let bytes = transport.get(&manifest_url)?;
    let signature = transport.get(&signature_url)?;
    verify_manifest_with(&bytes, &signature, key).map_err(FetchError::Refused)
}

/// Fetches an artefact and **verifies** its bytes against the manifest.
///
/// The **size** is checked before the bytes are hashed (the verifier's rule,
/// not this module's), and a download that is not the artefact the manifest
/// names is **never** returned: the caller cannot stage what it did not get.
pub fn fetch_artefact(transport: &impl Transport, entry: &Artefact) -> Result<Vec<u8>, FetchError> {
    let bytes = transport.get(&entry.url)?;
    verify_artefact(&bytes, entry).map_err(FetchError::Refused)?;
    Ok(bytes)
}

/// What a check found.
///
/// The manifest is **not** compared for equality here: the crate's own
/// `Manifest` carries no `PartialEq` (a manifest is compared by its version
/// and its artefacts, not by every field), and a check is read, not matched.
#[derive(Clone, Debug)]
pub struct Check {
    /// The manifest that was read.
    pub manifest: Manifest,
    /// What the program does with it.
    pub decision: Decision,
}

/// The whole check: fetch the manifest, read it, and decide.
///
/// The **decision** is the crate's ([`decide`]) and not this module's: a
/// manifest of another channel, a downgrade and an offer with no artefact are
/// the rules of [`crate::decide`], and the fetch does not repeat them.
///
/// The check **does not** fetch the artefact. Installing always asks, so the
/// artefact is fetched when a person says yes — and a check that downloaded
/// the build it was only going to offer would be a download nobody asked for.
///
/// This is the **product's door**: the manifest is verified against the
/// **compiled-in** key. The seam that takes a key is [`check_with`].
pub fn check(
    transport: &impl Transport,
    settings: &UpdateSettings,
    current: &Version,
    target: &str,
) -> Result<Check, FetchError> {
    let key = crate::key::public_key().map_err(FetchError::Refused)?;
    check_with(transport, settings, current, target, &key)
}

/// The whole check, with the key the caller names.
///
/// **This is the seam, and it is named as one** — for the tests, which sign
/// their own manifests, and for nothing else.
pub fn check_with(
    transport: &impl Transport,
    settings: &UpdateSettings,
    current: &Version,
    target: &str,
    key: &PublicKey,
) -> Result<Check, FetchError> {
    // This seam has no clock (the crate is sans-IO): expiry is not enforced
    // here. The products call `CheckLog::check`, which passes the time.
    check_fresh_with(transport, settings, current, target, key, 0, None)
}

/// The whole check with **freshness**: the manifest must not be expired, dated
/// in the future, or older than `highest_seen` (the highest version this
/// installation was ever offered, from [`crate::CheckLog::highest_seen`]).
pub fn check_fresh_with(
    transport: &impl Transport,
    settings: &UpdateSettings,
    current: &Version,
    target: &str,
    key: &PublicKey,
    now: u64,
    highest_seen: Option<&Version>,
) -> Result<Check, FetchError> {
    let manifest = fetch_manifest_with(transport, settings, key)?;
    manifest
        .check_fresh(now, highest_seen)
        .map_err(FetchError::Refused)?;
    let decision = decide(current, &manifest, settings.channel, target);
    Ok(Check { manifest, decision })
}
