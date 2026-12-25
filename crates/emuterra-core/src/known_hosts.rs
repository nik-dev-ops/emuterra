//! `known_hosts`: read it, answer "do I know this host", write one line back.
//!
//! ## The one rule that shapes this file
//!
//! **A `known_hosts` file belongs to the user.** It is not this program's database: it
//! arrives with a distribution, people paste a line into it by hand, `ssh-keyscan`
//! appends to it, a Windows editor has already rewritten half of it with CRLF endings,
//! and a `sudo`-run script once appended a line to a file in a home directory that is
//! now on a different disk. So every line is **kept with the bytes it was read as** —
//! the comment, the blank line, the marker nobody implements, the trailing space — and
//! a write changes exactly the line it was asked to change. Three tests are that rule:
//! `a_crlf_file_with_comments_is_byte_for_byte_what_it_was_plus_the_new_line`,
//! `replacing_a_line_changes_that_line_and_no_other` and
//! `loading_and_writing_one_entry_keeps_every_other_byte`. They compare **bytes on
//! disk**, not a rebuilt model.
//!
//! ## Why this is a parser and not `ssh_key::known_hosts`
//!
//! `ssh-key` 0.7.0-rc.11 ships one (`russh::keys::known_hosts`), and it is a good
//! parser of the *entries*. It cannot be the parser of the *file*:
//! `KnownHosts::next_line_trimmed` does `line.split_once('#')` and **drops everything
//! from the first `#`**, blank lines included, and `Entry` keeps the pattern list and
//! the key but not one byte of the original line. There is nothing to write back from,
//! and writing back is the whole job. So the line-keeping is this file's and
//! `PublicKey::from_openssh` does the part that is genuinely hard.
//!
//! ## What OpenSSH calls a host
//!
//! The lookup is asked for a host and a port, and OpenSSH searches for a **string**:
//! the bare name when the port is `SSH_PORT`, `[host]:port` otherwise. Both directions
//! of that rule are tested, and port 22 is searched under **both** spellings
//! (`port_22_matches_both_the_bare_name_and_the_bracket_form`): OpenSSH writes the bare
//! one, people and older versions write the bracketed one, and `[host]:22` is not a
//! different host from `host`.
//!
//! ## What is decided, and where
//!
//! | Question | Answer | Why |
//! |---|---|---|
//! | Same host, same key | [`Lookup::Match`] | nothing to ask |
//! | Same host, different key | [`Lookup::Changed`], with the **old** fingerprint | — |
//! | Same host, key on an `@revoked` line | [`Lookup::Revoked`] | revoked is not a warning, it is a refusal with no override |
//! | Host in no file | [`Lookup::Unknown`] | — |
//! | `@cert-authority` | a **certificate** signed by that CA for that host: [`CertificateVerdict`] | the CA line is not a host key — it is a promise about certificates, and it is kept only when the certificate's own signing key is exactly the key in the file |
//! | a line that is not an entry | kept, never matched | it is somebody's file |
//!
//! ## The hashed format
//!
//! `|1|<base64 salt>|<base64 hmac>` is `HMAC-SHA1(salt, host-string)` — the same string
//! the plain form would have held. `tests/fixtures/known_hosts/hashed` was produced by
//! `ssh-keygen -H` (the README beside it carries the command), so a match there is a
//! match **with OpenSSH** rather than with this file. The salt is [`SALT_BYTES`] bytes —
//! the digest's own length, measured from that fixture — and it comes from the OS
//! (`getrandom`): a fixed salt would let a host be recognised from a file anybody can
//! read.
//!
//! ## Writing
//!
//! `append` and `replace` are read-modify-write, so they take `emuterra-fsutil`'s
//! `FileLock` and land through its atomic write. Three rules are not negotiable:
//!
//! * **A target that is not a regular file is refused.** The atomic write is a `rename`, which
//!   *replaces* the name: writing `/dev/null` would leave a regular file called `/dev/null` behind,
//!   and a symlinked `known_hosts` would quietly stop being a symlink.
//! * **A file that does not exist is created**, mode `0600` — it is a file that will
//!   hold the keys of every host this person trusts.
//! * **After a write the file is read again** rather than patched in memory, so the
//!   model is exactly what is on disk and `lookup` cannot answer from a state the
//!   write never reached.
//!
//! ## Boundary: the `~/` in `ResolvedHost::known_hosts_files`
//!
//! [`KnownHosts::load`] takes `&[PathBuf]` — **expanded** paths.
//! `ResolvedHost::known_hosts_files` is `Vec<String>` holding `~/.ssh/known_hosts` as
//! written (`sshconf/resolve.rs`), so the caller expands it with `sshconf::home_dir()`
//! exactly as `connect::expand_identity_files` does for identity files. Doing it here
//! instead would have meant this module deciding whose home directory it reads.

use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use emuterra_fsutil::{write_atomic_detailed, FileLock, FsError, LockOptions};
use emuterra_sshcore::{
    CertType, Certificate, Fingerprint, HashAlg, HostKeyEntry, KeyError, PublicKey, SSH_PORT,
};
use hmac::{Hmac, KeyInit, Mac};
use sha1::Sha1;

/// The prefix of a hashed host field. There is one hash version, and a `|2|` nobody
/// writes is not a match rather than a guess.
const HASHED_PREFIX: &str = "|1|";

/// The salt length `ssh-keygen -H` writes, which is **the digest's own length** — 20 for
/// SHA-1.
///
/// Measured rather than remembered: the committed fixture
/// `tests/fixtures/known_hosts/hashed` decodes to a 20-byte salt, and two more samples
/// generated here agree. An earlier version of this constant was `16`, on the belief that
/// OpenSSH used `EVP_MAX_IV_SIZE`; HMAC accepts any salt length so nothing **failed**, and
/// the test that "proved" it asserted the same literal this constant held — a crate
/// agreeing with itself. `an_appended_entry_is_hashed_with_the_salt_length_ssh_keygen_writes`
/// now measures the fixture instead, which is how the 16 was found.
const SALT_BYTES: usize = 20;

/// Base64 as `ssh-keygen` writes it: the standard alphabet, padded, no line breaks.
const STANDARD: base64::engine::general_purpose::GeneralPurpose =
    base64::engine::general_purpose::STANDARD;

/// The files, in the order the design gives them: `UserKnownHostsFile` first,
/// then the system ones. `UserKnownHostsFile` first, then the system ones.
#[derive(Clone, Debug, Default)]
pub struct KnownHosts {
    files: Vec<HostsFile>,
}

/// One `known_hosts` file, as read.
#[derive(Clone, Debug)]
pub struct HostsFile {
    path: PathBuf,
    bytes: Vec<u8>,
    lines: Vec<HostsLine>,
}

/// One line, with the byte range it occupies **including its terminator**.
#[derive(Clone, Debug)]
pub struct HostsLine {
    number: usize,
    raw: Range<usize>,
    terminator: Terminator,
    kind: LineKind,
}

/// How a line ended in the file it was read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Terminator {
    /// `\n` — or nothing at all, on a last line that has none.
    Lf,
    /// `\r\n`.
    CrLf,
}

/// What a line is. Every variant is kept; only [`LineKind::Entry`] is matched against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// Empty, or only whitespace.
    Blank,
    /// Starts with `#`.
    Comment,
    /// A host entry, with or without a marker.
    Entry(Entry),
    /// A `@…` line whose remainder is not an entry: `@cert-authority` with a key that
    /// does not parse, or a marker this version has never heard of.
    Marker(String),
    /// Not blank, not a comment, not an entry. Somebody's line, and not this crate's
    /// business to guess at.
    Unknown,
}

/// One host entry: `[@marker] <patterns> <keytype> <base64> [comment]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    marker: Option<String>,
    /// The host-pattern field **verbatim** — comma list, `[host]:port`, negation or
    /// `|1|…` — because a write puts it back exactly as it was found.
    patterns: String,
    key: PublicKey,
    /// The key field verbatim, comment included, for the same reason.
    key_field: String,
}

/// What the store knows about the host that just said hello.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lookup {
    /// The key is recorded and identical.
    Match { file: PathBuf, line: usize },
    /// No file has an entry for this host.
    Unknown,
    /// The host is recorded with a **different** key. `old_fingerprint` is the recorded
    /// one in `ssh-keygen -l`'s `SHA256:` form.
    Changed {
        file: PathBuf,
        line: usize,
        old_fingerprint: String,
        old_fingerprint_md5: String,
        /// The design's third form for the **recorded** key: its own bytes in
        /// hex.
        ///
        /// It is here for the same reason `old_fingerprint_md5` is: the recorded
        /// key is behind this lookup, and the caller cannot compute it.
        old_fingerprint_hex: String,
        /// The recorded key's length in bits, or `None` for a key of a kind this
        /// build cannot measure.
        old_bits: Option<u32>,
    },
    /// The key offered is on an `@revoked` line. There is no override.
    Revoked { file: PathBuf, line: usize },
}

/// What the store says about a **certificate** the server presented.
///
/// A certificate is not a host key: it is a key **plus** the promise of whoever
/// signed it. So the store answers about it separately, and the answer is about
/// the promise, not about the key inside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertificateVerdict {
    /// The certificate is valid, it is a **host** certificate, the host is one
    /// of its principals and the key that signed it is exactly the key of a
    /// `@cert-authority` line that covers this host.
    Trusted { file: PathBuf, line: usize },
    /// The certificate is refused, and this is why.
    Refused {
        file: PathBuf,
        line: usize,
        reason: CertificateRefusal,
    },
}

/// Why a certificate was refused.
///
/// Every variant here is a **refusal**, not a warning: a certificate that
/// fails any of them is not a host key anybody confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CertificateRefusal {
    /// The certificate was signed by a key that is **not** the key of the
    /// `@cert-authority` line that covers this host.
    ///
    /// This is the case that makes certificate verification worth doing: the
    /// certificate carries its own CA key, so a verifier that checks the
    /// signature against *that* key proves nothing. The key in the file and
    /// the key in the certificate have to be the same key.
    ForeignAuthority {
        /// The CA key in the file, in `ssh-keygen -l`'s `SHA256:` form.
        expected: String,
        /// The key that signed the certificate, in the same form.
        offered: String,
    },
    /// The certificate did not validate: the signature does not check out, or
    /// the clock is outside its validity window.
    Invalid {
        /// `ssh-key`'s own words, so the reason is not invented here.
        detail: String,
    },
    /// The certificate is not a **host** certificate — it is a user
    /// certificate, and a user certificate says nothing about this host.
    NotAHost,
    /// The host is not among the certificate's principals.
    HostNotAPrincipal {
        /// The host that was looked up.
        host: String,
    },
    /// The certificate carries critical options. An option that is not
    /// understood must be refused, not ignored.
    UnknownCriticalOptions,
    /// The key that signed the certificate is on an `@revoked` line. Revocation
    /// applies wherever that line is, whatever host pattern it carries.
    Revoked,
}

/// One entry of a `known_hosts` file, in the form a **listing** shows it.
///
/// It is a view and not the model: the bytes stay in the file, and this carries
/// what a person has to recognise — where the line is, what it says, and which
/// key it holds. The CLI's `known-hosts ls` prints exactly this, and nothing
/// else: the file's own bytes are not a listing.
///
/// The fingerprint is computed through [`HostKeyEntry`], which is `sshcore`'s
/// own type, because there is **one** implementation of "the fingerprint of this
/// key" in this repository: a second one in the CLI would be a second answer to
/// the same question, and the two would agree until the day they did not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryLine {
    /// The file the line is in.
    pub file: PathBuf,
    /// 1-based, as OpenSSH's diagnostics and the design's dialogue number
    /// them.
    pub line: usize,
    /// The `@…` marker, if the line had one (`@revoked`, `@cert-authority`).
    pub marker: Option<String>,
    /// The host-pattern field, verbatim — a comma list, `[host]:port` or `|1|…`.
    pub patterns: String,
    /// Whether the host field is **hashed** (`|1|salt|hash`).
    ///
    /// It is a separate field because the pattern itself says nothing about it:
    /// the field is an opaque HMAC, and a listing that printed it verbatim would
    /// print something a person cannot read.
    pub hashed: bool,
    /// The key type as the file names it (`ssh-ed25519`, `rsa-sha2-512`, …).
    pub key_type: String,
    /// The `SHA256:` fingerprint — the form `ssh-keygen -l` prints.
    pub fingerprint_sha256: String,
}

/// Where one write landed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Written {
    pub file: PathBuf,
    /// 1-based, the numbering `Lookup` and OpenSSH's diagnostics both use.
    pub line: usize,
    /// Whether the host field was hashed (`HashKnownHosts yes`).
    pub hashed: bool,
}

/// Everything that can go wrong reading or writing a `known_hosts` file.
#[derive(Debug)]
pub enum KnownHostsError {
    /// The file could not be read. Carries the path, because "No such file or
    /// directory" without one sends a person looking in the wrong place.
    Read { file: PathBuf, source: io::Error },
    /// The write failed — from the lock, or from the atomic write itself.
    Write { file: PathBuf, source: FsError },
    /// The key could not be written in OpenSSH's format. Practically unreachable: the
    /// key came off a wire.
    Encode { file: PathBuf, source: KeyError },
    /// A write was asked for a path that is not a regular file — `/dev/null`, a
    /// directory, a symlink. `rename` would have replaced the name rather than written
    /// through it.
    NotARegularFile { file: PathBuf },
    /// `replace` named a line that is not an entry, so there is no key to replace.
    NotAnEntry { file: PathBuf, line: usize },
    /// `replace` named a line the file does not have.
    NoSuchLine { file: PathBuf, line: usize },
    /// `replace` named a file that was not loaded, so its lines are not in the model.
    NotLoaded { file: PathBuf },
    /// The OS gave no randomness for a salt. Never seen; said rather than assumed.
    NoEntropy,
}

impl fmt::Display for KnownHostsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read { file, source } => {
                write!(
                    f,
                    "cannot read known_hosts file {}: {source}",
                    file.display()
                )
            }
            Self::Write { file, source } => {
                write!(
                    f,
                    "cannot write known_hosts file {}: {source}",
                    file.display()
                )
            }
            Self::Encode { file, source } => write!(
                f,
                "cannot write the public key in OpenSSH's format to {}: {source}",
                file.display()
            ),
            Self::NotARegularFile { file } => write!(
                f,
                "refusing to write known_hosts over {}: it is not a regular file, and an \
                 atomic write would replace it",
                file.display()
            ),
            Self::NotAnEntry { file, line } => write!(
                f,
                "line {line} of {} is not a known_hosts entry, so there is no key to replace",
                file.display()
            ),
            Self::NoSuchLine { file, line } => {
                write!(f, "line {line} of {} does not exist", file.display())
            }
            Self::NotLoaded { file } => {
                write!(
                    f,
                    "{} was not loaded, so its lines are not known",
                    file.display()
                )
            }
            Self::NoEntropy => f.write_str("the operating system gave no randomness for the salt"),
        }
    }
}

impl KnownHostsError {
    /// The file this is about, when the variant names one.
    ///
    /// [`Display`] matches on every variant separately because every variant has its
    /// own sentence; a caller that wants the **path** — the host-key refusal that
    /// names it, or the CLI's error line — would otherwise have to repeat that
    /// eight-arm match beside its own message. [`NoEntropy`] is the one variant with
    /// no file: it happened before a path was chosen.
    ///
    /// [`Display`]: fmt::Display
    /// [`NoEntropy`]: KnownHostsError::NoEntropy
    pub fn file(&self) -> Option<&Path> {
        match self {
            Self::Read { file, .. }
            | Self::Write { file, .. }
            | Self::Encode { file, .. }
            | Self::NotARegularFile { file }
            | Self::NotAnEntry { file, .. }
            | Self::NoSuchLine { file, .. }
            | Self::NotLoaded { file } => Some(file),
            Self::NoEntropy => None,
        }
    }
}

impl Error for KnownHostsError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Read { source, .. } => Some(source),
            Self::Write { source, .. } => Some(source),
            Self::Encode { source, .. } => Some(source),
            Self::NotARegularFile { .. }
            | Self::NotAnEntry { .. }
            | Self::NoSuchLine { .. }
            | Self::NotLoaded { .. }
            | Self::NoEntropy => None,
        }
    }
}

impl KnownHosts {
    /// Reads every file in `paths`, in that order.
    ///
    /// A file that is **not there** is skipped, not an error: `~/.ssh/known_hosts` does
    /// not exist on a machine where nothing has ever been trusted, and that is
    /// [`Lookup::Unknown`], not a failure to connect. A file that **cannot** be read is
    /// an error naming itself, because a `known_hosts` nobody can read is a trust store
    /// quietly answering from half the picture.
    pub fn load(paths: &[PathBuf]) -> Result<Self, KnownHostsError> {
        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            match fs::read(path) {
                Ok(bytes) => files.push(HostsFile::parse(path.clone(), bytes)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(source) => {
                    return Err(KnownHostsError::Read {
                        file: path.clone(),
                        source,
                    })
                }
            }
        }
        Ok(Self { files })
    }

    /// The files that were read, in order.
    pub fn files(&self) -> &[HostsFile] {
        &self.files
    }

    /// Every `@cert-authority` line as `(file, line)`: **reported**, and never
    /// matched as a host key.
    ///
    /// A CA line is not a host key — it is a promise about **certificates** —
    /// and `lookup_certificate` is where that promise is kept. This listing is
    /// for the other half of the story: a person asking "which authorities does
    /// my file trust?" gets the lines, and the CA's own key is never mistaken
    /// for the host's.
    pub fn cert_authority_lines(&self) -> Vec<(PathBuf, usize)> {
        self.files
            .iter()
            .flat_map(|file| {
                file.lines.iter().filter_map(move |line| {
                    let entry = line.kind.as_entry()?;
                    entry
                        .is_cert_authority()
                        .then(|| (file.path.clone(), line.number))
                })
            })
            .collect()
    }

    /// What the store knows about `host`:`port`, given the key the server offered.
    ///
    /// The file order is a search order, not an authority: a host recorded with an
    /// ed25519 **and** an rsa key has two candidate lines, and only the file that holds
    /// the key actually offered may answer "match" — so a mismatch seen earlier is kept
    /// rather than returned, and is used only if no line anywhere matches.
    pub fn lookup(&self, host: &str, port: u16, key: &HostKeyEntry) -> Lookup {
        let names = search_names(host, port);

        // Revocation is checked across **all** files and lines first: a `@revoked`
        // entry withdraws the key wherever its line is, whatever host pattern it
        // carries, and an earlier matching line must not hide it.
        for file in &self.files {
            for line in &file.lines {
                let Some(entry) = line.kind.as_entry() else {
                    continue;
                };
                if entry.is_revoked() && entry.same_key_as(&key.public_key) {
                    return Lookup::Revoked {
                        file: file.path.clone(),
                        line: line.number,
                    };
                }
            }
        }

        let mut changed: Option<Lookup> = None;

        for file in &self.files {
            for line in &file.lines {
                let Some(entry) = line.kind.as_entry() else {
                    continue;
                };
                // A certificate authority is not a host key: a line naming one says
                // "trust any certificate this CA signed for this host". It is not a
                // match here — it is the **certificate's** business, and
                // `lookup_certificate` is where it is decided.
                if entry.is_cert_authority() || !entry.matches(&names) {
                    continue;
                }
                if entry.same_key_as(&key.public_key) {
                    return Lookup::Match {
                        file: file.path.clone(),
                        line: line.number,
                    };
                }
                // A `@revoked` line that names a **different** key says this one key is
                // withdrawn, not that the host has a new one.
                if entry.is_revoked() {
                    continue;
                }
                changed.get_or_insert_with(|| {
                    let recorded = HostKeyEntry::new(entry.key.clone());
                    Lookup::Changed {
                        file: file.path.clone(),
                        line: line.number,
                        old_fingerprint: fingerprint_sha256(&recorded),
                        old_fingerprint_md5: fingerprint_md5(&recorded),
                        old_fingerprint_hex: fingerprint_hex(&recorded),
                        old_bits: key_bits(&recorded),
                    }
                });
            }
        }

        changed.unwrap_or(Lookup::Unknown)
    }

    /// What the store says about the **certificate** the server presented.
    ///
    /// `None` means **no `@cert-authority` line covers this host**, and the
    /// caller then does what it did before certificates existed: the plain-key
    /// lookup. A `Some` is a decision, and it is the only decision this method
    /// makes — a covering CA line means the file has an opinion about this
    /// host, so a certificate that does not satisfy that opinion is **refused**
    /// rather than quietly falling through to "unknown".
    ///
    /// ## The guard that makes this worth doing
    ///
    /// A certificate carries **its own** CA key (`signature_key`), so checking
    /// the certificate's signature against *that* key proves nothing at all: a
    /// certificate signed by anybody would pass. The key in the file and the key
    /// that signed the certificate must therefore be **the same key**, compared
    /// the way two keys are compared everywhere else in this file — on the key
    /// data, not on the comment (`Entry::same_key_as_signature_key`). Only
    /// after that equality holds is the signature looked at, and then it is
    /// looked at against the CA **in the file**.
    ///
    /// The order of the checks below is the order of the questions OpenSSH
    /// asks, and every one of them has to pass.
    pub fn lookup_certificate(
        &self,
        host: &str,
        port: u16,
        cert: &Certificate,
    ) -> Option<CertificateVerdict> {
        let names = search_names(host, port);

        // A revoked authority key refuses every certificate it signed, wherever
        // the revocation line is and whatever host pattern it carries.
        for file in &self.files {
            for line in &file.lines {
                let Some(entry) = line.kind.as_entry() else {
                    continue;
                };
                if entry.is_revoked() && entry.same_key_as_signature_key(cert) {
                    return Some(CertificateVerdict::Refused {
                        file: file.path.clone(),
                        line: line.number,
                        reason: CertificateRefusal::Revoked,
                    });
                }
            }
        }

        // The first `@cert-authority` line that covers this host, and the one
        // whose key is exactly the key that signed the certificate.
        let mut covering: Option<(&Entry, PathBuf, usize)> = None;
        let mut signer: Option<(&Entry, PathBuf, usize)> = None;
        for file in &self.files {
            for line in &file.lines {
                let Some(entry) = line.kind.as_entry() else {
                    continue;
                };
                if !entry.is_cert_authority() || !entry.matches(&names) {
                    continue;
                }
                if covering.is_none() {
                    covering = Some((entry, file.path.clone(), line.number));
                }
                if signer.is_none() && entry.same_key_as_signature_key(cert) {
                    signer = Some((entry, file.path.clone(), line.number));
                }
            }
        }

        // No CA line covers this host: this method has no opinion, and the
        // caller falls back to the plain-key lookup.
        let (first_ca, file, line) = covering?;

        // A CA line covers the host and the certificate was signed by somebody
        // else. This is the CA-confusion case, and it is a refusal.
        let Some((ca, ca_file, ca_line)) = signer else {
            let expected = first_ca.key.key_data().fingerprint(HashAlg::Sha256);
            let offered = cert.signature_key().fingerprint(HashAlg::Sha256);
            return Some(CertificateVerdict::Refused {
                file,
                line,
                reason: CertificateRefusal::ForeignAuthority {
                    expected: expected.to_string(),
                    offered: offered.to_string(),
                },
            });
        };

        // A user certificate says nothing about this host.
        if cert.cert_type() != CertType::Host {
            return Some(CertificateVerdict::Refused {
                file: ca_file,
                line: ca_line,
                reason: CertificateRefusal::NotAHost,
            });
        }

        // A critical option that is not understood must be refused, not
        // ignored — that is what "critical" means.
        if !cert.critical_options().is_empty() {
            return Some(CertificateVerdict::Refused {
                file: ca_file,
                line: ca_line,
                reason: CertificateRefusal::UnknownCriticalOptions,
            });
        }

        // The principals: none means any host, otherwise this host has to be
        // one of them.
        let principals = cert.valid_principals();
        if !principals.is_empty() && !principals.iter().any(|principal| principal == host) {
            return Some(CertificateVerdict::Refused {
                file: ca_file,
                line: ca_line,
                reason: CertificateRefusal::HostNotAPrincipal {
                    host: host.to_string(),
                },
            });
        }

        // The signature and the validity window, checked against the CA that is
        // **in the file**. `validate_at` verifies the signature against the
        // certificate's own signing key — which is the file's key, because the
        // guard above established that the two are the same key.
        let ca_fingerprint: Fingerprint = ca.key.key_data().fingerprint(HashAlg::Sha256);
        if let Err(source) = cert.validate_at(unix_now(), &[ca_fingerprint]) {
            return Some(CertificateVerdict::Refused {
                file: ca_file,
                line: ca_line,
                reason: CertificateRefusal::Invalid {
                    detail: source.to_string(),
                },
            });
        }

        Some(CertificateVerdict::Trusted {
            file: ca_file,
            line: ca_line,
        })
    }

    /// Appends one line: `host` for the default port, `[host]:port` otherwise, with the
    /// host field hashed when `hashed` is set (`HashKnownHosts yes`).
    ///
    /// The file is created if it is not there, the new line ends with whatever the
    /// file's last line ended with, and the file is read again afterwards. `file` does
    /// not have to be one of the loaded files — it joins the model, so the entry is
    /// found by the next `lookup` instead of being written and forgotten.
    pub fn append(
        &mut self,
        file: &Path,
        host: &str,
        port: u16,
        key: &HostKeyEntry,
        hashed: bool,
    ) -> Result<Written, KnownHostsError> {
        let host_field = if hashed {
            hashed_host_field(host, port)?
        } else {
            host_field(host, port)
        };
        let key_field = encode_key(file, key)?;

        let mut bytes = read_for_write(file)?;
        let terminator = last_terminator(&bytes);
        if !bytes.is_empty() && !bytes.ends_with(b"\n") {
            bytes.push(b'\n');
        }
        let line = bytes.iter().filter(|b| **b == b'\n').count() + 1;
        bytes.extend_from_slice(host_field.as_bytes());
        bytes.push(b' ');
        bytes.extend_from_slice(key_field.as_bytes());
        bytes.extend_from_slice(terminator.as_bytes());

        write_file(file, &bytes)?;
        self.reload(file, bytes);
        Ok(Written {
            file: file.to_path_buf(),
            line,
            hashed,
        })
    }

    /// Replaces the key on `line` of `file`, **keeping the old line** as a dated
    /// comment — the backup `ssh-keygen -R` leaves (`known_hosts.old`) done in
    /// place: `# replaced <date> (changed host key): <old line>`, and the new entry
    /// on the next line with the same marker and patterns.
    ///
    /// The old line is the evidence of what changed, so it is never rewritten
    /// silently. A line that is not an entry is refused rather than overwritten —
    /// the file is the user's. The date is today's, in UTC.
    pub fn replace(
        &mut self,
        file: &Path,
        line: usize,
        key: &HostKeyEntry,
    ) -> Result<Written, KnownHostsError> {
        self.replace_on(file, line, key, &today_utc())
    }

    /// [`replace`](Self::replace) with the date the comment carries chosen by the
    /// caller (`YYYY-MM-DD`) — the clock is the caller's, so a test can fix it.
    pub fn replace_on(
        &mut self,
        file: &Path,
        line: usize,
        key: &HostKeyEntry,
        date: &str,
    ) -> Result<Written, KnownHostsError> {
        let index = self
            .files
            .iter()
            .position(|f| f.path == file)
            .ok_or_else(|| KnownHostsError::NotLoaded {
                file: file.to_path_buf(),
            })?;
        let target = self.files[index]
            .lines
            .iter()
            .find(|l| l.number == line)
            .ok_or_else(|| KnownHostsError::NoSuchLine {
                file: file.to_path_buf(),
                line,
            })?
            .clone();
        let LineKind::Entry(entry) = &target.kind else {
            return Err(KnownHostsError::NotAnEntry {
                file: file.to_path_buf(),
                line,
            });
        };
        let key_field = encode_key(file, key)?;
        let stored = &self.files[index].bytes;
        let old_line = trim_terminator(&stored[target.raw.clone()]);

        let mut replacement = Vec::with_capacity(old_line.len() * 2 + key_field.len() + 64);
        replacement.extend_from_slice(format!("# replaced {date} (changed host key): ").as_bytes());
        replacement.extend_from_slice(old_line);
        replacement.extend_from_slice(target.terminator.as_bytes());
        if let Some(marker) = &entry.marker {
            replacement.extend_from_slice(marker.as_bytes());
            replacement.push(b' ');
        }
        replacement.extend_from_slice(entry.patterns.as_bytes());
        replacement.push(b' ');
        replacement.extend_from_slice(key_field.as_bytes());
        replacement.extend_from_slice(target.terminator.as_bytes());

        let mut bytes = Vec::with_capacity(stored.len() + replacement.len());
        bytes.extend_from_slice(&stored[..target.raw.start]);
        bytes.extend_from_slice(&replacement);
        bytes.extend_from_slice(&stored[target.raw.end..]);

        write_file(file, &bytes)?;
        self.reload(file, bytes);
        Ok(Written {
            file: file.to_path_buf(),
            line: line + 1,
            hashed: false,
        })
    }

    /// Every entry of every loaded file, in file order and then line order.
    ///
    /// It is the whole store, not the entries that apply to a host: the CLI's
    /// `known-hosts ls` without a host shows this, because a person asking "what
    /// does my `known_hosts` hold?" is asking about the file, not about a host.
    pub fn entries(&self) -> Vec<EntryLine> {
        let mut out = Vec::new();
        for file in &self.files {
            for line in &file.lines {
                if let Some(entry) = entry_line(&file.path, line) {
                    out.push(entry);
                }
            }
        }
        out
    }

    /// Every entry whose **pattern list** names `host`:`port`.
    ///
    /// The key is **not** part of the question: a line that names the host with
    /// a *different* key is still a line about that host, and it is exactly the
    /// line a person has to remove after a key change. The hashed form matches
    /// too, because the HMAC is computed over the same string a plain entry
    /// would have held.
    pub fn entries_for(&self, host: &str, port: u16) -> Vec<EntryLine> {
        let names = search_names(host, port);
        let mut out = Vec::new();
        for file in &self.files {
            for line in &file.lines {
                let Some(entry) = line.kind.as_entry() else {
                    continue;
                };
                if !entry.matches(&names) {
                    continue;
                }
                if let Some(view) = entry_line(&file.path, line) {
                    out.push(view);
                }
            }
        }
        out
    }

    /// Removes **one** line from a file and changes nothing else about it.
    ///
    /// The line goes with its **terminator**, so a file that ends with a newline
    /// still does, and every other byte — a comment, a blank line, a CRLF, a
    /// trailing space — is exactly what it was. This is the same rule `replace`
    /// follows, and for the same reason: the file belongs to the user.
    ///
    /// The line is named by its number in the file **as it was loaded**; a
    /// removal shifts the numbers of the lines after it, so two removals in one
    /// call would need the second number to be the first one minus one. The CLI
    /// removes the lines **from the end backwards** for that reason.
    pub fn remove(&mut self, file: &Path, line: usize) -> Result<(), KnownHostsError> {
        let index = self
            .files
            .iter()
            .position(|f| f.path == file)
            .ok_or_else(|| KnownHostsError::NotLoaded {
                file: file.to_path_buf(),
            })?;
        let target = self.files[index]
            .lines
            .iter()
            .find(|l| l.number == line)
            .ok_or_else(|| KnownHostsError::NoSuchLine {
                file: file.to_path_buf(),
                line,
            })?
            .clone();

        let stored = &self.files[index].bytes;
        let mut bytes = Vec::with_capacity(stored.len());
        bytes.extend_from_slice(&stored[..target.raw.start]);
        bytes.extend_from_slice(&stored[target.raw.end..]);

        write_file(file, &bytes)?;
        self.reload(file, bytes);
        Ok(())
    }

    /// Reads a file that was just written back into the model, so that the model and
    /// the disk are the same thing afterwards.
    fn reload(&mut self, file: &Path, bytes: Vec<u8>) {
        let parsed = HostsFile::parse(file.to_path_buf(), bytes);
        match self.files.iter().position(|f| f.path == file) {
            Some(index) => self.files[index] = parsed,
            None => self.files.push(parsed),
        }
    }
}

/// `~/…` → the user's home, through the one crate that knows what that is.
///
/// `HOME` does **not** exist on Windows, so `std::env::var("HOME")` is a defect
/// that only appears on one platform. [`emuterra_sshconf::ResolvedHost`]
/// deliberately keeps `~/.ssh/known_hosts` as written (`plan_consistency` pins
/// that), so somebody has to expand it.
///
/// It is **public** because the CLI has to expand the same paths: the file
/// `emt known-hosts ls` reads is the file `emt known-hosts rm` writes,
/// and two expansions of the same `~/…` are two chances to disagree about which
/// file that is.
pub fn expand_home(raw: &str) -> PathBuf {
    match raw.strip_prefix("~/") {
        Some(rest) => match emuterra_sshconf::home_dir() {
            Some(home) => home.join(rest),
            // No home directory: the path is returned as written, which will not
            // resolve — loudly, on the next read, and with the file's own name in
            // the message. Inventing a path here would be the Windows defect that
            // `sshconf::home` documents at length.
            None => PathBuf::from(raw),
        },
        None => PathBuf::from(raw),
    }
}

/// One entry of a file, as a listing shows it — or `None` when the line is not
/// an entry.
///
/// The fingerprint comes from [`HostKeyEntry`], which is `sshcore`'s own type:
/// there is one implementation of "the fingerprint of this key" in this
/// repository, and a listing that computed its own would be a second one.
fn entry_line(file: &Path, line: &HostsLine) -> Option<EntryLine> {
    let entry = line.kind.as_entry()?;
    let host_key = HostKeyEntry::new(entry.key.clone());
    Some(EntryLine {
        file: file.to_path_buf(),
        line: line.number,
        marker: entry.marker.clone(),
        patterns: entry.patterns.clone(),
        hashed: entry.patterns.starts_with(HASHED_PREFIX),
        key_type: host_key.algorithm,
        fingerprint_sha256: host_key.fingerprint_sha256,
    })
}

impl HostsFile {
    fn parse(path: PathBuf, bytes: Vec<u8>) -> Self {
        Self {
            lines: split_lines(&bytes),
            path,
            bytes,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The file's bytes, exactly as read — which is what a write is built from.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn lines(&self) -> &[HostsLine] {
        &self.lines
    }

    /// The line's text without its terminator. For a message, never for a write.
    pub fn text(&self, line: &HostsLine) -> &str {
        let end = line.raw.end - line.terminator.len();
        std::str::from_utf8(&self.bytes[line.raw.start..end])
            .expect("every format OpenSSH writes a known_hosts line in is UTF-8")
    }
}

impl HostsLine {
    /// 1-based, as OpenSSH's diagnostics and the design's dialogue number
    /// them.
    pub fn number(&self) -> usize {
        self.number
    }

    pub fn kind(&self) -> &LineKind {
        &self.kind
    }

    /// The entry, if this line is one.
    pub fn entry(&self) -> Option<&Entry> {
        self.kind.as_entry()
    }
}

impl LineKind {
    /// The entry, if this kind is one.
    pub fn as_entry(&self) -> Option<&Entry> {
        match self {
            LineKind::Entry(entry) => Some(entry),
            _ => None,
        }
    }
}

impl Terminator {
    fn as_bytes(self) -> &'static [u8] {
        match self {
            Self::Lf => b"\n",
            Self::CrLf => b"\r\n",
        }
    }

    fn len(self) -> usize {
        match self {
            Self::Lf => 1,
            Self::CrLf => 2,
        }
    }
}

impl Entry {
    /// The `@…` marker, if the line had one.
    pub fn marker(&self) -> Option<&str> {
        self.marker.as_deref()
    }

    /// The host-pattern field, verbatim.
    pub fn patterns(&self) -> &str {
        &self.patterns
    }

    pub fn key(&self) -> &PublicKey {
        &self.key
    }

    /// The key field, verbatim, comment included.
    pub fn key_field(&self) -> &str {
        &self.key_field
    }

    /// Whether `other` is the same key, comment or not.
    ///
    /// The comparison is on `key_data()` and not on `PublicKey`: ssh-key's `PublicKey`
    /// carries a **comment** and derives `PartialEq` over the whole struct, so
    /// `ssh-ed25519 AAAA… alice@laptop` from a file would not equal the same key off
    /// the wire, which carries no comment. A trust decision that turns on somebody's
    /// note field is a trust decision that fails on a reformat.
    fn same_key_as(&self, other: &PublicKey) -> bool {
        self.key.key_data() == other.key_data()
    }

    /// Whether this entry's key is **exactly** the key that signed `cert`.
    ///
    /// This is the guard that makes certificate verification worth anything: a
    /// certificate carries its own CA key, so a verifier that checks the
    /// signature against *that* key proves nothing — a certificate signed by
    /// anybody would pass. The comparison is on the key data, the same
    /// comparison [`Entry::same_key_as`] makes, because a certificate has no
    /// comment and a key in a file may have one.
    fn same_key_as_signature_key(&self, cert: &Certificate) -> bool {
        self.key.key_data() == cert.signature_key()
    }

    fn is_revoked(&self) -> bool {
        self.marker.as_deref() == Some("@revoked")
    }

    fn is_cert_authority(&self) -> bool {
        self.marker.as_deref() == Some("@cert-authority")
    }

    /// Whether this entry's pattern list names one of `names`.
    ///
    /// A negated pattern that matches decides the line, even when a positive pattern in
    /// the same list also matches: `!denied.example.com,allowed.example.com` is a rule
    /// about `denied.example.com` first. That is OpenSSH's `match_pattern_list`, where
    /// `!` is an explicit denial rather than one alternative among several.
    fn matches(&self, names: &[String]) -> bool {
        let mut positive = false;
        for pattern in self.patterns.split(',') {
            if pattern.is_empty() {
                continue;
            }
            match pattern.strip_prefix('!') {
                Some(denied) if pattern_matches(denied, names) => return false,
                Some(_) => {}
                None if pattern_matches(pattern, names) => positive = true,
                None => {}
            }
        }
        positive
    }
}

/// The clock a certificate's validity window is checked against: Unix seconds,
/// the unit `valid_after` and `valid_before` are in.
///
/// A clock before 1970 is not a thing that happens; the fallback is `0`, which
/// is outside every window anybody writes.
fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

/// The strings OpenSSH searches for. Port 22 is searched under both spellings — see the
/// note at the top of this file.
fn search_names(host: &str, port: u16) -> Vec<String> {
    if port == SSH_PORT {
        vec![host.to_string(), format!("[{host}]:{port}")]
    } else {
        vec![format!("[{host}]:{port}")]
    }
}

/// The string `append` writes for a host: no brackets on the default port.
fn host_field(host: &str, port: u16) -> String {
    if port == SSH_PORT {
        host.to_string()
    } else {
        format!("[{host}]:{port}")
    }
}

/// `|1|<salt>|<hmac>` over the same string a plain entry would have held.
fn hashed_host_field(host: &str, port: u16) -> Result<String, KnownHostsError> {
    let mut salt = [0u8; SALT_BYTES];
    getrandom::fill(&mut salt).map_err(|_| KnownHostsError::NoEntropy)?;
    let digest = hmac_sha1(&salt, host_field(host, port).as_bytes());
    Ok(format!(
        "{HASHED_PREFIX}{}|{}",
        STANDARD.encode(salt),
        STANDARD.encode(digest)
    ))
}

/// `HMAC-SHA1(salt, message)`, the digest OpenSSH stores behind `|1|`.
fn hmac_sha1(salt: &[u8], message: &[u8]) -> Vec<u8> {
    // `new_from_slice` is a `Result` in the API and cannot fail for a salt this crate
    // produces: an HMAC key is hashed or padded to the block size, so every length is
    // valid. The panic message says exactly that, because "unwrap" would not.
    let mut mac = Hmac::<Sha1>::new_from_slice(salt).expect("an HMAC key may be any length");
    mac.update(message);
    mac.finalize().into_bytes().to_vec()
}

/// One pattern against the search names: `|1|…` is an HMAC, everything else is a glob.
///
/// The glob is OpenSSH's `match_pattern`: `*` for any run and `?` for exactly one
/// character, anchored at both ends, with case folded — a host name is not case
/// sensitive (RFC 4343) and `ssh` compares it that way.
fn pattern_matches(pattern: &str, names: &[String]) -> bool {
    if let Some(rest) = pattern.strip_prefix(HASHED_PREFIX) {
        let Some((salt, hash)) = rest.split_once('|') else {
            return false;
        };
        let (Ok(salt), Ok(hash)) = (STANDARD.decode(salt), STANDARD.decode(hash)) else {
            // A hashed field that is not base64 is not a match. OpenSSH writes it in
            // base64 and a person who edits it by hand gets an error from `ssh`, not a
            // silent trust.
            return false;
        };
        return names
            .iter()
            .any(|name| hmac_sha1(&salt, name.as_bytes()) == hash);
    }
    if pattern.starts_with('|') {
        // Some other hash version. OpenSSH writes one, and guessing at a second is how
        // a client ends up trusting a key nobody verified.
        return false;
    }
    let pattern: Vec<char> = pattern.chars().flat_map(char::to_lowercase).collect();
    names.iter().any(|name| glob(&pattern, name))
}

/// Anchored glob with `*` and `?` — the only two wildcards OpenSSH's `match_pattern`
/// knows.
fn glob(pattern: &[char], name: &str) -> bool {
    let name: Vec<char> = name.chars().flat_map(char::to_lowercase).collect();
    // Two cursors and a remembered star: on a mismatch the star gives back one
    // character and the match tries again. Linear in the common case, and impossible
    // to get subtly wrong the way recursion gets subtly wrong.
    let (mut p, mut n) = (0usize, 0usize);
    let (mut star, mut resume) = (usize::MAX, 0usize);
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == name[n]) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = p;
            resume = n;
            p += 1;
        } else if star != usize::MAX {
            p = star + 1;
            resume += 1;
            n = resume;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

/// Splits into lines, each keeping the byte range it occupies **including its
/// terminator**, so writing the file back is a concatenation and not a rebuild.
///
/// The split is on `\n` and nothing else: a `\r` immediately before it is the second
/// half of a CRLF, and a `\r` anywhere else is a byte in the line. A file that ends
/// without a newline keeps its last line unterminated, because that is what it is.
fn split_lines(bytes: &[u8]) -> Vec<HostsLine> {
    let mut lines = Vec::new();
    let mut start = 0usize;
    let mut number = 0usize;
    while start < bytes.len() {
        let (end, terminator, content_end) = match bytes[start..].iter().position(|b| *b == b'\n') {
            Some(offset) => {
                let end = start + offset + 1;
                // `end - 1` is the `\n`; when the byte before it is a `\r` that one is
                // the second half of the terminator and is not part of the line. Left
                // in, it becomes the last byte of the key comment and every message
                // built from the line ends with an invisible one.
                if end >= start + 2 && bytes[end - 2] == b'\r' {
                    (end, Terminator::CrLf, end - 2)
                } else {
                    (end, Terminator::Lf, end - 1)
                }
            }
            // The last line, with no terminator at all.
            None => (bytes.len(), Terminator::Lf, bytes.len()),
        };
        number += 1;
        lines.push(HostsLine {
            number,
            raw: start..end,
            terminator,
            kind: classify(&bytes[start..content_end]),
        });
        start = end;
    }
    lines
}

/// What a line's content is. Everything it carries is kept for the write.
fn classify(content: &[u8]) -> LineKind {
    let Ok(text) = std::str::from_utf8(content) else {
        return LineKind::Unknown;
    };
    if text.trim().is_empty() {
        return LineKind::Blank;
    }
    if text.starts_with('#') {
        return LineKind::Comment;
    }
    let (marker, rest) = match text.strip_prefix('@') {
        Some(rest) => match rest.split_once(' ') {
            Some((marker, rest)) => (Some(format!("@{marker}")), rest),
            None => return LineKind::Marker(format!("@{rest}")),
        },
        None => (None, text),
    };
    match parse_entry(marker.clone(), rest) {
        Some(entry) => LineKind::Entry(entry),
        // A marker line whose remainder is not an entry is still a marker line:
        // `@cert-authority` with an unreadable key and `@unheard-of` both land here,
        // and both must be reported as markers rather than as broken entries. A line
        // with no marker that does not parse is simply not an entry.
        None => match marker {
            Some(marker) => LineKind::Marker(marker),
            None => LineKind::Unknown,
        },
    }
}

/// `<patterns> <keytype> <base64> [comment]` → an entry, or `None` when the second
/// field is not a public key.
fn parse_entry(marker: Option<String>, rest: &str) -> Option<Entry> {
    let (patterns, key_field) = rest.split_once(' ')?;
    if patterns.is_empty() {
        return None;
    }
    // Whitespace after the separator is tolerated: `host  ssh-ed25519 …` appears in
    // hand-edited files, and refusing to read it would turn a line the person can see
    // into a line nobody matches. The **raw** field is kept for the write either way.
    let key = PublicKey::from_openssh(key_field.trim_start()).ok()?;
    Some(Entry {
        marker,
        patterns: patterns.to_string(),
        key,
        key_field: key_field.to_string(),
    })
}

/// `SHA256:…`, the form `ssh-keygen -l` prints.
pub fn fingerprint_sha256(key: &HostKeyEntry) -> String {
    key.fingerprint_sha256.clone()
}

/// The MD5 colon form the design asks the dialogue to show beside it (`ssh-keygen -l
/// -E md5`): the MD5 of the key blob, lowercase hex, two digits and a colon each.
///
/// **MD5 is not a security decision here.** It is a second spelling of a fingerprint
/// the SHA256 line already carries, so a person can match it against a note written
/// years ago; nothing is ever *compared* against it. The comparison this crate makes
/// is over the key, never over a fingerprint.
pub fn fingerprint_md5(key: &HostKeyEntry) -> String {
    let digest = md5::compute(key.public_key.to_bytes().unwrap_or_default());
    digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// The key's **own bytes** in hex — the third form the design asks the host-key
/// panel for.
///
/// ## What it is, and what it is not
///
/// The **key blob** — the very bytes [`fingerprint_md5`] digests and
/// `HostKeyEntry`'s own `SHA256:` line digests — written out in hex, in groups
/// of eight hex digits separated by a space.
///
/// It is **not** a third digest: the SHA256 and the MD5 lines are two spellings
/// of one fingerprint, and this is the thing the fingerprint is computed *over*.
/// A person comparing against a note that carries the key's bytes gets the
/// truth and not a digest of it.
///
/// ## Why the groups
///
/// Because a panel row is **one line** and a word wider than the line is
/// **cut** (`chrome.rs::wrap_row_text`): a 102-character hex with no spaces
/// would be drawn as `0011223344…`, which is the half of the answer a person
/// cannot use. The groups are words, so the row **wraps** — and the row is
/// still one row, not four.
///
/// ## Why it was checked first
///
/// The task that asked for it says to check whether the hex form is already
/// derivable before adding one. It is not: this file had [`fingerprint_sha256`] and
/// [`fingerprint_md5`] and **no** form that shows the key itself, and a second
/// implementation of either of the two would have been a second answer to "the
/// fingerprint of this key".
pub fn fingerprint_hex(key: &HostKeyEntry) -> String {
    let blob = key.public_key.to_bytes().unwrap_or_default();
    blob.chunks(4)
        .map(|chunk| {
            chunk
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The length of the key **in bits**.
///
/// ## Why it is a function and not a table
///
/// Because the length of an RSA key is the size of its modulus and the length
/// of an ECDSA key is the size of its curve, and both are **in the key**: a
/// table of algorithm names would have to be updated for every curve and would
/// be wrong for a key type it did not know.
///
/// ## The four kinds, and the one that is not there
///
/// * **RSA** — the modulus' own size (`RsaPublicKey::key_size`).
/// * **ECDSA** — the curve's size: 256, 384 or 521 bits.
/// * **Ed25519** — 256 bits, which is what the key *is*.
/// * **DSA** — 1024 bits, the only size DSA has.
///
/// A key of a kind this build does not know has **no** length: `None`, and the
/// panel says "the length is not known" rather than guessing.
pub fn key_bits(key: &HostKeyEntry) -> Option<u32> {
    let data = key.public_key.key_data();
    if let Some(rsa) = data.rsa() {
        return Some(rsa.key_size());
    }
    if let Some(ecdsa) = data.ecdsa() {
        return Some(match ecdsa.curve().as_str() {
            "nistp256" => 256,
            "nistp384" => 384,
            "nistp521" => 521,
            _ => return None,
        });
    }
    if data.ed25519().is_some() {
        return Some(256);
    }
    if data.dsa().is_some() {
        return Some(1024);
    }
    None
}

/// The key in OpenSSH's format, which is what a `known_hosts` line holds.
fn encode_key(file: &Path, key: &HostKeyEntry) -> Result<String, KnownHostsError> {
    key.public_key
        .to_openssh()
        .map_err(|source| KnownHostsError::Encode {
            file: file.to_path_buf(),
            source,
        })
}

/// The file's bytes for a write, refusing anything that is not a regular file.
///
/// `write_atomic` publishes with `rename`, which replaces the **name**. Writing
/// `/dev/null` would leave a regular file called `/dev/null` behind, and a symlinked
/// `known_hosts` would stop being a symlink — so both are refused here rather than
/// discovered by somebody else later. A path that does not exist is fine: that is a
/// file this program is about to create.
fn read_for_write(file: &Path) -> Result<Vec<u8>, KnownHostsError> {
    match fs::symlink_metadata(file) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => {
            return Err(KnownHostsError::NotARegularFile {
                file: file.to_path_buf(),
            })
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(KnownHostsError::Read {
                file: file.to_path_buf(),
                source,
            })
        }
    }
    fs::read(file).map_err(|source| KnownHostsError::Read {
        file: file.to_path_buf(),
        source,
    })
}

/// Lock, write atomically, and name the file in whatever goes wrong.
fn write_file(file: &Path, bytes: &[u8]) -> Result<(), KnownHostsError> {
    // A fresh home has no `~/.ssh`: make it (mode 0700 on Unix, like OpenSSH)
    // before the lock file, which lives next to the target.
    if let Some(parent) = file.parent().filter(|p| !p.as_os_str().is_empty()) {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(parent)
            .map_err(|source| KnownHostsError::Write {
                file: file.to_path_buf(),
                source: FsError::new("cannot create the directory", parent, source),
            })?;
    }
    let _lock =
        FileLock::acquire_with(file, LockOptions::from_schema_defaults()).map_err(|source| {
            KnownHostsError::Write {
                file: file.to_path_buf(),
                source,
            }
        })?;
    write_atomic_detailed(file, bytes).map_err(|source| KnownHostsError::Write {
        file: file.to_path_buf(),
        source,
    })?;
    // No chmod afterwards: `write_atomic_detailed` creates its
    // temporary file with mode 0600 (Unix) or an owner-only DACL (Windows) in
    // the same `open`, so the file is never visible with wider rights and there
    // is no error to ignore. A rewrite of an existing file keeps that private
    // mode, which is stricter than OpenSSH's 0644 and never wider.
    Ok(())
}

/// The terminator the next line should use: the last line's own, or `\n` for a file
/// with none.
///
/// Mixing one LF into a CRLF file is the defect this avoids — every tool that reads the
/// file afterwards, this one included, sees a different file.
fn last_terminator(bytes: &[u8]) -> Terminator {
    let mut tail = bytes;
    if bytes.ends_with(b"\n") {
        // The final split piece is empty, so the last *line* is the one before it.
        tail = &bytes[..bytes.len() - 1];
        tail = tail.rsplit(|b| *b == b'\n').next().unwrap_or(tail);
    }
    if tail.ends_with(b"\r") {
        Terminator::CrLf
    } else {
        Terminator::Lf
    }
}

/// Today's UTC date as `YYYY-MM-DD` (Hinnant's days-from-civil).
fn today_utc() -> String {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let z = (seconds / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// `line` without its trailing LF or CRLF.
fn trim_terminator(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}
