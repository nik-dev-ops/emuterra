//! The verification levels — **what is compared after a transfer**.
//!
//! ## The five levels
//!
//! | `transfer.verify` | What is compared |
//! |---|---|
//! | `off` | nothing |
//! | `length` | the destination's size after the transfer (the default) |
//! | `remote-hash` | a hash the **server** computes, when it advertises the extension; otherwise the level falls back to `length` **and the result says so** |
//! | `local` | every byte that left the source is hashed in flight; a **local** destination (a download) is hashed after the write and compared; a remote destination is checked by length |
//! | `full` | as `local`, and the destination is **read back** in full and hashed |
//!
//! ## Three rules that are decisions and not transcriptions
//!
//! * **No level runs a command on the server.** A `sha256sum` through `exec` would be a command the
//!   person did not ask for, on a host whose `PATH` is not ours. The only thing the server is asked
//!   for is a hash, and only through an extension it advertises itself — and OpenSSH advertises
//!   **none**. So `remote-hash` is a level that works against the servers that implement the IETF
//!   draft's `check-file-name`, and against no other.
//! * **A downgrade is never silent.** `remote-hash` on a server without the
//!   extension compares the **length**, and the result **carries a note**
//!   saying so — the level that was asked for and the level that was applied
//!   are both in the answer ([`Verification::effective`] and
//!   [`Verification::note`]).
//! * **A mismatch never replaces the destination.** The answer is [`VerifyOutcome::Failed`] with
//!   **both** hashes, and the engine's job is then to leave the destination alone. The verification
//!   does not decide what happens to the file — it says whether the file may be replaced.
//!
//! ## The algorithms
//!
//! `blake3` (the default, and the one that enters `Cargo.lock`) and `crc32`
//! (through `crc32fast`, which was already in the lock). **`xxh3` is gone**:
//! it would be a third package for an algorithm that adds nothing `crc32`
//! does not for corruption detection, and the schema no longer accepts it.
//!
//! ## Nothing here reads a clock
//!
//! The engine is sans-IO, and this module is a part of it: the comparison is a **pure function** of
//! what is known about the two sides, so every rule above is a test with no sleep in it.

use emuterra_session::Settings;

/// The five verification levels — `transfer.verify`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verify {
    /// Nothing is compared.
    Off,
    /// The destination's size after the transfer.
    Length,
    /// A hash the **server** computes, when it advertises the extension.
    RemoteHash,
    /// The bytes that left the source, hashed in flight, compared with a
    /// **local** destination hashed after the write.
    Local,
    /// As [`Verify::Local`], and the destination is read back in full.
    Full,
}

impl Verify {
    /// The five levels, in order.
    pub const ALL: [Verify; 5] = [
        Verify::Off,
        Verify::Length,
        Verify::RemoteHash,
        Verify::Local,
        Verify::Full,
    ];

    /// The name this level is stored under.
    pub fn name(self) -> &'static str {
        match self {
            Verify::Off => "off",
            Verify::Length => "length",
            Verify::RemoteHash => "remote-hash",
            Verify::Local => "local",
            Verify::Full => "full",
        }
    }

    /// Reads a level out of its name.
    ///
    /// An unknown name is `None` — the caller then falls back to the schema's
    /// own default, and a name that is not in the schema's list is not a
    /// level.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "off" => Some(Verify::Off),
            "length" => Some(Verify::Length),
            "remote-hash" => Some(Verify::RemoteHash),
            "local" => Some(Verify::Local),
            "full" => Some(Verify::Full),
            _ => None,
        }
    }
}

/// The algorithms a checksum is taken with — `transfer.checksum_algo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumAlgo {
    /// `blake3` — the default, and the one that enters `Cargo.lock`.
    Blake3,
    /// `crc32` — through `crc32fast`, which was already in the lock.
    Crc32,
}

impl ChecksumAlgo {
    /// The two algorithms, in the schema's order.
    pub const ALL: [ChecksumAlgo; 2] = [ChecksumAlgo::Blake3, ChecksumAlgo::Crc32];

    /// The name this algorithm is stored under.
    pub fn name(self) -> &'static str {
        match self {
            ChecksumAlgo::Blake3 => "blake3",
            ChecksumAlgo::Crc32 => "crc32",
        }
    }

    /// Reads an algorithm out of its name.
    ///
    /// **`xxh3` is not here and is not coming back**: the schema does not
    /// accept it any more, and an algorithm the schema refuses is an
    /// algorithm this crate does not implement.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "blake3" => Some(ChecksumAlgo::Blake3),
            "crc32" => Some(ChecksumAlgo::Crc32),
            _ => None,
        }
    }
}

/// A checksum of some bytes — the algorithm it was taken with and its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checksum {
    algo: ChecksumAlgo,
    /// The digest, in **hex** — lower case, no separator.
    hex: String,
}

impl Checksum {
    /// A checksum of an algorithm and a digest.
    pub fn new(algo: ChecksumAlgo, digest: &[u8]) -> Self {
        Self {
            algo,
            hex: to_hex(digest),
        }
    }

    /// The algorithm this checksum was taken with.
    pub fn algo(&self) -> ChecksumAlgo {
        self.algo
    }

    /// The digest, in hex.
    pub fn hex(&self) -> &str {
        &self.hex
    }

    /// The checksum of a whole buffer.
    pub fn of(algo: ChecksumAlgo, bytes: &[u8]) -> Self {
        let mut hasher = Hasher::new(algo);
        hasher.update(bytes);
        hasher.finish()
    }
}

/// The bytes' digest, in hex.
///
/// Written out here because a hex crate is a **package** and this crate is
/// allowed exactly one new one (`blake3`), which is a hash and not a hex
/// encoder.
fn to_hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 0x0f)] as char);
    }
    out
}

/// The hasher a checksum is taken with.
///
/// It holds **both** implementations and hashes with the one the algorithm
/// names: a `Hasher` is created once per file and the algorithm is a setting
/// that cannot change in the middle of a file, so there is no reason to make
/// the choice twice.
#[derive(Debug, Clone)]
pub struct Hasher {
    algo: ChecksumAlgo,
    blake3: blake3::Hasher,
    crc32: crc32fast::Hasher,
}

impl Hasher {
    /// A hasher for an algorithm.
    pub fn new(algo: ChecksumAlgo) -> Self {
        Self {
            algo,
            blake3: blake3::Hasher::new(),
            crc32: crc32fast::Hasher::new(),
        }
    }

    /// The algorithm this hasher hashes with.
    pub fn algo(&self) -> ChecksumAlgo {
        self.algo
    }

    /// Adds bytes to the digest.
    pub fn update(&mut self, bytes: &[u8]) {
        match self.algo {
            ChecksumAlgo::Blake3 => {
                self.blake3.update(bytes);
            }
            ChecksumAlgo::Crc32 => {
                self.crc32.update(bytes);
            }
        }
    }

    /// The checksum of everything that was added.
    pub fn finish(self) -> Checksum {
        match self.algo {
            ChecksumAlgo::Blake3 => {
                let digest = self.blake3.finalize();
                Checksum::new(self.algo, digest.as_bytes())
            }
            ChecksumAlgo::Crc32 => {
                let digest = self.crc32.finalize();
                Checksum::new(self.algo, &digest.to_be_bytes())
            }
        }
    }
}

/// What is known about the two sides when the comparison is made.
///
/// Every field is something the engine **knows** — nothing here is read from
/// the disk and nothing is asked of the server by this module.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerificationFacts {
    /// Whether the transfer has finished: until it has, nothing is compared.
    pub finished: bool,
    /// The source's size, in bytes.
    pub source_size: u64,
    /// The destination's size, in bytes, after the transfer.
    pub destination_size: u64,
    /// The hash of the bytes that **left the source** — computed in flight.
    pub source_hash: Option<Checksum>,
    /// The hash the **server** computed, through the `check-file-name`
    /// extension.
    pub server_hash: Option<Checksum>,
    /// The hash of the **destination**: after the write (a local destination)
    /// or after a read-back in full (the `full` level).
    pub destination_hash: Option<Checksum>,
    /// Whether the destination is on **this** machine — a download.
    pub destination_is_local: bool,
    /// Whether the server advertises the hash extension at all.
    pub remote_hash_supported: bool,
}

/// What the comparison answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyOutcome {
    /// The comparison has not been made yet — the transfer is still running.
    Verifying,
    /// The comparison passed: the destination **may** be replaced.
    AtomicReplace,
    /// The comparison failed: the destination is **not** replaced.
    ///
    /// Both hashes are in here when they are known — the two sides of the
    /// comparison, so a report can show what did not match. The sizes are
    /// there for the level that compares sizes, where there is no hash at all.
    Failed {
        /// The hash of the source, when one was computed.
        source: Option<Checksum>,
        /// The hash of the destination, when one was computed.
        destination: Option<Checksum>,
        /// The two sizes, when the comparison was of sizes.
        sizes: Option<(u64, u64)>,
    },
}

/// The whole answer: what happened, **what was actually compared**, and the
/// note that says so.
///
/// The two fields beside the outcome are why a downgrade cannot be silent: a
/// caller that asked for `remote-hash` and got the length compared can see
/// both the level that was asked for and the note that says what happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verification {
    /// What the comparison answered.
    pub outcome: VerifyOutcome,
    /// The level that was **applied** — `length` when `remote-hash` fell back.
    pub effective: Verify,
    /// The note that says what happened, when something needs saying.
    pub note: Option<String>,
}

impl Verification {
    /// A verification with an outcome and no note.
    fn plain(outcome: VerifyOutcome, effective: Verify) -> Self {
        Self {
            outcome,
            effective,
            note: None,
        }
    }
}

/// The verification of one transfer — the level, the algorithm, and the
/// comparison.
///
/// This is the **hook** the engine fills: the engine asks the verifier what
/// to hash and what to read back, and hands the facts back when the transfer
/// is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verifier {
    level: Verify,
    algo: ChecksumAlgo,
}

impl Verifier {
    /// A verifier for a level and an algorithm.
    pub fn new(level: Verify, algo: ChecksumAlgo) -> Self {
        Self { level, algo }
    }

    /// Reads the two keys out of the settings: `transfer.verify` and
    /// `transfer.checksum_algo`.
    ///
    /// A value the schema does not accept was **dropped at load** (the
    /// schema's rule: an invalid enum value is a warning and the default
    /// takes its place), so the value read here is always one the schema
    /// holds. A value that is somehow not one of ours falls back to the
    /// **schema's** default and not to a literal written here.
    pub fn from_settings(settings: &Settings) -> Self {
        let level = Verify::from_name(settings.str_or_default("transfer.verify"))
            .or_else(|| {
                Verify::from_name(emuterra_session::defaults::default_str("transfer.verify"))
            })
            .unwrap_or(Verify::Off);
        let algo = ChecksumAlgo::from_name(settings.str_or_default("transfer.checksum_algo"))
            .or_else(|| {
                ChecksumAlgo::from_name(emuterra_session::defaults::default_str(
                    "transfer.checksum_algo",
                ))
            })
            .unwrap_or(ChecksumAlgo::Blake3);
        Self { level, algo }
    }

    /// The level this verifier compares at.
    pub fn level(&self) -> Verify {
        self.level
    }

    /// The algorithm this verifier hashes with.
    pub fn algo(&self) -> ChecksumAlgo {
        self.algo
    }

    /// Whether the bytes that leave the source are hashed **in flight**.
    ///
    /// `local` and `full` hash them; the other levels do not, because there
    /// is nothing to compare them with.
    pub fn hashes_in_flight(&self) -> bool {
        matches!(self.level, Verify::Local | Verify::Full)
    }

    /// Whether the bytes that are **written** to the destination are hashed.
    ///
    /// The `local` level hashes them: it compares the bytes that left the
    /// source with the bytes that landed. The `full` level does **not** — it
    /// reads the destination **back** from the disk, which is a different
    /// check and a stronger one.
    pub fn hashes_written_bytes(&self) -> bool {
        matches!(self.level, Verify::Local)
    }

    /// Whether the destination is **read back** in full and hashed.
    ///
    /// Only `full` reads it back: it is the most expensive level, and it is
    /// the one that proves the bytes that landed are the bytes that were
    /// sent.
    pub fn reads_destination_back(&self) -> bool {
        matches!(self.level, Verify::Full)
    }

    /// Whether the server is asked for its own hash.
    ///
    /// Only `remote-hash` asks, and only through the extension the server
    /// advertises.
    pub fn wants_server_hash(&self) -> bool {
        matches!(self.level, Verify::RemoteHash)
    }

    /// The comparison itself.
    ///
    /// A pure function of the facts: no clock, no disk, no socket, no
    /// command on the server.
    pub fn verify(&self, facts: &VerificationFacts) -> Verification {
        if !facts.finished {
            // Nothing is compared before the bytes are all there. A verifier
            // that answered "pass" now would be answering about half a file.
            return Verification::plain(VerifyOutcome::Verifying, self.level);
        }
        match self.level {
            Verify::Off => Verification::plain(VerifyOutcome::AtomicReplace, Verify::Off),
            Verify::Length => self.compare_sizes(facts),
            Verify::RemoteHash => self.compare_remote_hash(facts),
            Verify::Local => self.compare_local(facts),
            Verify::Full => self.compare_full(facts),
        }
    }

    /// The `length` comparison: the two sizes.
    fn compare_sizes(&self, facts: &VerificationFacts) -> Verification {
        if facts.source_size == facts.destination_size {
            Verification::plain(VerifyOutcome::AtomicReplace, Verify::Length)
        } else {
            Verification::plain(
                VerifyOutcome::Failed {
                    source: facts.source_hash.clone(),
                    destination: facts.destination_hash.clone(),
                    sizes: Some((facts.source_size, facts.destination_size)),
                },
                Verify::Length,
            )
        }
    }

    /// The `remote-hash` comparison: the server's own hash against ours.
    ///
    /// **Three** cases, and the first one is the point of the whole level: a
    /// server that does not advertise the extension gets the **length**
    /// compared, and the answer says so.
    fn compare_remote_hash(&self, facts: &VerificationFacts) -> Verification {
        if !facts.remote_hash_supported {
            let mut answer = self.compare_sizes(facts);
            answer.effective = Verify::Length;
            answer.note = Some(
                "the server does not advertise a hash extension, so the length was \
                 compared instead of the hash"
                    .to_string(),
            );
            return answer;
        }
        match (&facts.source_hash, &facts.server_hash) {
            (Some(source), Some(server)) => {
                if source == server {
                    Verification::plain(VerifyOutcome::AtomicReplace, Verify::RemoteHash)
                } else {
                    Verification::plain(
                        VerifyOutcome::Failed {
                            source: Some(source.clone()),
                            destination: Some(server.clone()),
                            sizes: None,
                        },
                        Verify::RemoteHash,
                    )
                }
            }
            // The extension is advertised and the server did not give a hash:
            // the comparison **cannot** be made, and a comparison that cannot
            // be made is not a comparison that passed.
            _ => Verification::plain(
                VerifyOutcome::Failed {
                    source: facts.source_hash.clone(),
                    destination: facts.server_hash.clone(),
                    sizes: None,
                },
                Verify::RemoteHash,
            ),
        }
    }

    /// The `local` comparison: our hash against the destination's.
    ///
    /// A **local** destination (a download) is hashed after the write and
    /// compared; a remote destination is checked by length, because there is
    /// nothing on this side to hash it against.
    fn compare_local(&self, facts: &VerificationFacts) -> Verification {
        if !facts.destination_is_local {
            let mut answer = self.compare_sizes(facts);
            answer.effective = Verify::Local;
            answer.note = Some(
                "the destination is on the server, so the length was compared instead \
                 of the hash"
                    .to_string(),
            );
            return answer;
        }
        match (&facts.source_hash, &facts.destination_hash) {
            (Some(source), Some(destination)) => {
                if source == destination {
                    Verification::plain(VerifyOutcome::AtomicReplace, Verify::Local)
                } else {
                    Verification::plain(
                        VerifyOutcome::Failed {
                            source: Some(source.clone()),
                            destination: Some(destination.clone()),
                            sizes: None,
                        },
                        Verify::Local,
                    )
                }
            }
            _ => Verification::plain(
                VerifyOutcome::Failed {
                    source: facts.source_hash.clone(),
                    destination: facts.destination_hash.clone(),
                    sizes: None,
                },
                Verify::Local,
            ),
        }
    }

    /// The `full` comparison: our hash against the destination's, read back.
    fn compare_full(&self, facts: &VerificationFacts) -> Verification {
        match (&facts.source_hash, &facts.destination_hash) {
            (Some(source), Some(destination)) => {
                if source == destination {
                    Verification::plain(VerifyOutcome::AtomicReplace, Verify::Full)
                } else {
                    Verification::plain(
                        VerifyOutcome::Failed {
                            source: Some(source.clone()),
                            destination: Some(destination.clone()),
                            sizes: None,
                        },
                        Verify::Full,
                    )
                }
            }
            // The destination was not read back, so there is nothing to
            // compare: the level that promises the most must not answer with
            // the least.
            _ => Verification::plain(
                VerifyOutcome::Failed {
                    source: facts.source_hash.clone(),
                    destination: facts.destination_hash.clone(),
                    sizes: None,
                },
                Verify::Full,
            ),
        }
    }
}
