//! The **manifest** — what the update server publishes and what the program reads.
//!
//! Three rules are decisions and not transcriptions of the field names:
//!
//! - **A field the program does not know is ignored.** A manifest from a newer
//!   server may carry fields this build has never heard of, and refusing the
//!   whole manifest over one of them would turn a forward-compatible format
//!   into a hard wall.
//! - **A manifest without a `minimum_version` carries no constraint.** The
//!   field means "the new program refuses to start on anything older than
//!   this", so a manifest that does not say it says nothing about the
//!   program that may take it — and the running program may take it.
//!
//!   **This is a decision, and the reason is the blast radius.** The other
//!   reading — "nothing older than the new version itself" — makes the field
//!   **not optional in practice**: a server that leaves it out publishes a
//!   manifest that *every* older program refuses, and the person is told
//!   their program is too old for an update that was made for them. A field
//!   that is written in a file the server publishes must not turn into a wall
//!   that only the server's own version can pass. The field is therefore
//!   [`Option`]: `None` is **no constraint**, and it is checked as such.
//! - **A field with a value the program does not understand is a refusal, not
//!   a default.** A `channel` of `nightly` is not `stable`: answering `stable`
//!   would offer a build the person did not ask for.
//! - **A version this build does not know is a named fault, not a dead
//!   channel.** The version is read by the manifest's own parser, so the
//!   refusal names the **field** (`the update manifest's `version` is not a
//!   value`) and not the whole document — and a **pre-release**
//!   (`1.3.0-beta.1`) is read at all, sorting **below** the release it
//!   belongs to. One odd version must not take a channel down with it.

use serde::{Deserialize, Serialize};
use std::fmt;

/// The channel a build belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
    /// The channel everybody is on.
    Stable,
    /// The channel a person opts into.
    Beta,
}

impl Channel {
    /// Every channel, in the order the setting's list will carry them.
    pub const ALL: [Channel; 2] = [Channel::Stable, Channel::Beta];

    /// The name of the channel, as it is written in the manifest.
    pub fn as_str(self) -> &'static str {
        match self {
            Channel::Stable => "stable",
            Channel::Beta => "beta",
        }
    }

    /// The channel of a name, or `None` for a name this build does not know.
    pub fn parse(text: &str) -> Option<Channel> {
        Channel::ALL.into_iter().find(|c| c.as_str() == text)
    }
}

impl fmt::Display for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for Channel {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for Channel {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Channel, D::Error> {
        let text = String::deserialize(deserializer)?;
        Channel::parse(&text).ok_or_else(|| {
            serde::de::Error::custom(format!(
                "the channel `{text}` is not one of {}",
                Channel::ALL
                    .iter()
                    .map(|c| c.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        })
    }
}

/// A version: three numbers and an optional pre-release, compared the way a
/// version is compared.
///
/// The comparison is **numeric**, not lexical: `1.10.0` is newer than `1.9.0`,
/// and a comparison of the written strings would say the opposite.
///
/// ## The pre-release
///
/// **The grammar carries a pre-release, and it sorts BELOW the release.**
/// `1.3.0-beta.1` is *older* than `1.3.0`, and `1.3.0-beta.2` is older than
/// `1.3.0-beta.10` only by the rule stated below — two pre-releases are
/// compared by their **text**, and the text is the server's own.
///
/// **Why the grammar carries it and not the channel.** The manifest's
/// channel already says which line a build is on (`stable` or `beta`), and
/// the *version* is the build's own number. But a server that publishes a
/// beta build writes `1.3.0-beta.1` — that is what a version looks like —
/// and a grammar that refused it killed **the whole channel**: the manifest
/// did not parse, so the channel offered nothing at all, and the person was
/// told the *manifest* was unreadable rather than that one *version* was not
/// one this build knows. A pre-release that sorts below its release is the
/// rule everybody else uses, and it keeps one odd version from stopping a
/// channel.
///
/// The pre-release is written after a `-` and holds the ASCII letters, the
/// digits, `-` and `.`; an empty part (`1.3.0-`) is not a version.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<String>,
}

impl Version {
    /// A version of three numbers and no pre-release.
    pub const fn new(major: u64, minor: u64, patch: u64) -> Version {
        Version {
            major,
            minor,
            patch,
            pre: None,
        }
    }

    /// The first number.
    pub fn major(self) -> u64 {
        self.major
    }

    /// The second number.
    pub fn minor(self) -> u64 {
        self.minor
    }

    /// The third number.
    pub fn patch(self) -> u64 {
        self.patch
    }

    /// The pre-release, or `None` for a release.
    pub fn pre_release(&self) -> Option<&str> {
        self.pre.as_deref()
    }

    /// Whether this version is a pre-release.
    pub fn is_pre_release(&self) -> bool {
        self.pre.is_some()
    }

    /// A version written as `major.minor.patch`.
    ///
    /// A **leading `v`** is allowed (`v1.2.3`), because a person writes it and
    /// a manifest that carries it is not a manifest to be refused over a
    /// letter. A **pre-release** is allowed after a `-`
    /// (`1.3.0-beta.1`) and sorts **below** the release it belongs to.
    pub fn parse(text: &str) -> Result<Version, VersionError> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let (numbers, pre) = match text.split_once('-') {
            Some((head, tail)) => (head, Some(tail)),
            None => (text, None),
        };
        let mut parts = numbers.split('.');
        let mut digits = [0u64; 3];
        for (index, part) in parts.by_ref().take(3).enumerate() {
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(VersionError {
                    text: text.to_string(),
                });
            }
            digits[index] = part.parse::<u64>().map_err(|_| VersionError {
                text: text.to_string(),
            })?;
        }
        if parts.next().is_some() {
            return Err(VersionError {
                text: text.to_string(),
            });
        }
        let pre = match pre {
            None => None,
            Some(tail) => {
                if !is_pre_release(tail) {
                    return Err(VersionError {
                        text: text.to_string(),
                    });
                }
                Some(tail.to_string())
            }
        };
        Ok(Version {
            major: digits[0],
            minor: digits[1],
            patch: digits[2],
            pre,
        })
    }
}

/// Whether a pre-release is one this build knows.
///
/// The parts are separated by `.` and every part has to hold something: an
/// empty part is not a pre-release, it is a typo.
fn is_pre_release(text: &str) -> bool {
    !text.is_empty()
        && text.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

impl Ord for Version {
    /// The numbers first, and then the **pre-release below the release**.
    ///
    /// Two pre-releases are compared by their **text**, which is the server's
    /// own — the crate does not claim to know which of two pre-releases of
    /// the same build is the later one.
    fn cmp(&self, other: &Version) -> std::cmp::Ordering {
        self.major
            .cmp(&other.major)
            .then(self.minor.cmp(&other.minor))
            .then(self.patch.cmp(&other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => std::cmp::Ordering::Equal,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (Some(_), None) => std::cmp::Ordering::Less,
                (Some(this), Some(that)) => this.cmp(that),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Version) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.pre {
            None => write!(f, "{}.{}.{}", self.major, self.minor, self.patch),
            Some(pre) => write!(f, "{}.{}.{}-{}", self.major, self.minor, self.patch, pre),
        }
    }
}

impl Serialize for Version {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for Version {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Version, D::Error> {
        let text = String::deserialize(deserializer)?;
        Version::parse(&text).map_err(serde::de::Error::custom)
    }
}

/// A version that is not a version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionError {
    /// The text that could not be read as a version.
    pub text: String,
}

impl fmt::Display for VersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "`{}` is not a version", self.text)
    }
}

impl std::error::Error for VersionError {}

/// One downloadable artefact: what it is, where it is, how big it is and what
/// its bytes must hash to.
#[derive(Clone, Debug, Deserialize)]
pub struct Artefact {
    /// The name of the artefact — the target triple, in the manifest's own
    /// vocabulary. The program asks for one by name and the manifest says
    /// which of its entries that is.
    pub name: String,
    /// Where the artefact is downloaded from.
    pub url: String,
    /// How many bytes the artefact has. The size is checked **before** the
    /// bytes are hashed: a file of the wrong size is not the file, and hashing
    /// it would be work spent on a download that is already refused.
    pub size: u64,
    /// The SHA-256 of the artefact, in hex.
    pub sha256: String,
}

impl Artefact {
    /// The SHA-256 as the 32 bytes it stands for.
    ///
    /// The manifest's own hash is read **here**, and the manifest's parser
    /// calls this for every artefact — so a manifest that names a hash that
    /// is not a hash is refused **before** anything is fetched. The two
    /// spellings of the hex (upper and lower case) are both read.
    pub fn sha256_bytes(&self) -> Result<[u8; 32], ManifestError> {
        let text = self.sha256.trim();
        if text.len() != 64 {
            return Err(ManifestError::Field {
                field: "sha256".to_string(),
                value: self.sha256.clone(),
            });
        }
        let mut out = [0u8; 32];
        for (index, byte) in out.iter_mut().enumerate() {
            let pair = &text[index * 2..index * 2 + 2];
            *byte = u8::from_str_radix(pair, 16).map_err(|_| ManifestError::Field {
                field: "sha256".to_string(),
                value: self.sha256.clone(),
            })?;
        }
        Ok(out)
    }
}

/// The manifest, as the program holds it.
#[derive(Clone, Debug)]
pub struct Manifest {
    /// The version the manifest offers.
    pub version: Version,
    /// The channel the offered build belongs to.
    pub channel: Channel,
    /// The oldest program that may install this manifest's build.
    ///
    /// **`None` is no constraint** — the field is optional, and a manifest
    /// that does not carry it may be installed by the program that is
    /// running. See the module's header for why the other reading is a wall.
    pub minimum_version: Option<Version>,
    /// The artefacts the manifest offers, one per target.
    pub artefacts: Vec<Artefact>,
    /// When the server signed this manifest (seconds since the epoch).
    ///
    /// Optional, so manifests of a server that does not write it still read;
    /// when present it is part of the signed bytes and bounds replay.
    pub issued_at: Option<u64>,
    /// After this moment (seconds since the epoch) the manifest is **stale**
    /// and refused: an on-path attacker cannot freeze a client on an old
    /// signed manifest for ever.
    pub expires_at: Option<u64>,
}

/// How far in the future an `issued_at` may be before the manifest is refused
/// (clock skew between the server and this machine).
pub const MAX_CLOCK_SKEW_SECS: u64 = 24 * 3600;

impl Manifest {
    /// Whether the manifest is **fresh** at `now`, given the highest version
    /// this installation has ever seen offered (`highest_seen`).
    ///
    /// Three refusals, each a different attack: an `expires_at` that has
    /// passed (a frozen or replayed manifest), an `issued_at` far in the
    /// future (a forged clock), and a version **below the highest one already
    /// seen** (a replay of an older signed manifest that is still newer than
    /// what is installed).
    pub fn check_fresh(
        &self,
        now: u64,
        highest_seen: Option<&Version>,
    ) -> Result<(), crate::verify::UpdateError> {
        let stale = |reason: String| crate::verify::UpdateError::Stale { reason };
        if let Some(expires) = self.expires_at {
            if expires <= now {
                return Err(stale(format!(
                    "the manifest expired at {expires} (now {now})"
                )));
            }
        }
        if let Some(issued) = self.issued_at {
            if issued > now.saturating_add(MAX_CLOCK_SKEW_SECS) {
                return Err(stale(format!(
                    "the manifest claims to be issued at {issued}, which is in the future"
                )));
            }
        }
        if let Some(seen) = highest_seen {
            if self.version < *seen {
                return Err(stale(format!(
                    "the manifest offers {} but {seen} was already seen: a replayed manifest",
                    self.version
                )));
            }
        }
        Ok(())
    }

    /// The manifest of a JSON document.
    ///
    /// The **version** is read here and not by the JSON parser, so that a
    /// version this build does not know is a **named field fault**
    /// (`ManifestError::Field`) and not "the manifest cannot be read": the
    /// person is told which field is wrong, and one odd version does not
    /// take the whole channel down with it.
    ///
    /// The **hash** of every artefact is checked here too, and the same way:
    /// a manifest that names a hash that is not a hash is refused **before**
    /// anything is fetched, and the refusal names the field. The fault was
    /// otherwise found after the download, and the person was told the
    /// *download* was wrong when the *manifest* was.
    pub fn from_json(bytes: &[u8]) -> Result<Manifest, ManifestError> {
        let raw: RawManifest =
            serde_json::from_slice(bytes).map_err(|e| ManifestError::Malformed {
                message: e.to_string(),
            })?;
        let version = Version::parse(&raw.version).map_err(|e| ManifestError::Field {
            field: "version".to_string(),
            value: e.text,
        })?;
        let minimum_version = match raw.minimum_version {
            None => None,
            Some(text) => Some(Version::parse(&text).map_err(|e| ManifestError::Field {
                field: "minimum_version".to_string(),
                value: e.text,
            })?),
        };
        for artefact in &raw.artefacts {
            artefact.sha256_bytes()?;
        }
        Ok(Manifest {
            version,
            channel: raw.channel,
            minimum_version,
            artefacts: raw.artefacts,
            issued_at: raw.issued_at,
            expires_at: raw.expires_at,
        })
    }

    /// The artefact of a name, or `None` when the manifest does not carry it.
    pub fn artefact(&self, name: &str) -> Option<&Artefact> {
        self.artefacts.iter().find(|a| a.name == name)
    }
}

/// The **target** this program asks the manifest for.
///
/// The manifest names one artefact per target, in **its own vocabulary** — the
/// target triple — and the program asks for the one it is. The answer is the
/// machine's own, and it lives **here**, in the crate that owns the
/// manifest's vocabulary: a second copy of it in the command line and a third
/// in the window are two answers to "what is this program" that could
/// disagree — and a program that asked for another machine's build would be a
/// program that wasted a download.
///
/// The names are the **Rust target triples** of the platforms this product
/// ships on. A platform that is not named gets the `<arch>-<os>` shape, which
/// no server publishes — and a manifest that carries no artefact for it is
/// refused by the decision (a manifest with nothing behind it is not an
/// offer), rather than guessed at.
pub fn current_target() -> String {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu".to_string(),
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu".to_string(),
        ("macos", "x86_64") => "x86_64-apple-darwin".to_string(),
        ("macos", "aarch64") => "aarch64-apple-darwin".to_string(),
        ("windows", "x86_64") => "x86_64-pc-windows-msvc".to_string(),
        ("windows", "aarch64") => "aarch64-pc-windows-msvc".to_string(),
        (os, arch) => format!("{arch}-{os}"),
    }
}

/// The manifest as it is written on the wire.
///
/// The `minimum_version` is **optional** — and optional means **no
/// constraint** (see the module's header) — and the `artefacts` list may be
/// empty: a manifest that offers nothing is a manifest the program has
/// nothing to do with, and refusing to read it would be refusing to say so.
#[derive(Deserialize)]
struct RawManifest {
    version: String,
    channel: Channel,
    #[serde(default)]
    minimum_version: Option<String>,
    #[serde(default)]
    artefacts: Vec<Artefact>,
    #[serde(default)]
    issued_at: Option<u64>,
    #[serde(default)]
    expires_at: Option<u64>,
}

/// A manifest that cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    /// The bytes are not a manifest at all.
    Malformed {
        /// What the parser said.
        message: String,
    },
    /// A field carries a value this build does not understand.
    Field {
        /// The name of the field.
        field: String,
        /// The value it carried.
        value: String,
    },
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManifestError::Malformed { message } => {
                write!(f, "the update manifest cannot be read: {message}")
            }
            ManifestError::Field { field, value } => {
                write!(
                    f,
                    "the update manifest's `{field}` is not a value: `{value}`"
                )
            }
        }
    }
}

impl std::error::Error for ManifestError {}
