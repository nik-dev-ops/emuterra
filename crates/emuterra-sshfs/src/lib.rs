//! `emuterra-sshfs` — the **SFTP v3 protocol**.
//!
//! ## What this crate is
//!
//! The SFTP side of Emuterra: our own implementation of the protocol, over a
//! **byte stream**. It is three things:

//!
//! * the **codec** ([`codec`]) — bytes ↔ packets, pure, no I/O;
//! * the **client** ([`client`]) — the request-id table, the pipelining and
//!   the twenty operations;
//! * the **backend** — the implementation of the transfer engine's `Backend`
//!   trait.
//!
//! ## The crate takes a stream, not an SSH session
//!
//! The channel is opened in `emuterra-core` and handed over as a plain
//! `AsyncRead + AsyncWrite`.
//!
//! So there is no `emuterra-sshcore` here, and no `russh`. The only
//! dependency is `emuterra-session`, the settings schema — the packet bound
//! is a setting, and every number lives in the schema.
//!
//! ## The bound, and the refusal
//!
//! A packet's declared length is checked against `transfer.max_packet_kb`
//! **before the payload is allocated**. A server that declares four gigabytes
//! is refused with a sentence, not given the memory: a hostile server must
//! cost a bounded amount.

pub mod attrs;
pub mod backend;
pub mod client;
pub mod codec;
pub mod handle;
pub mod path;
pub mod scp_proto;
#[cfg(feature = "test-support")]
pub mod test_server;

pub use attrs::Attrs;
pub use backend::{
    canonical_link_target, canonical_path, copy_remote_file, local_name_problem, local_os_name,
    plan_entry, remote_name_problem, replace_local, walk_tree, walk_tree_budgeted, BackendError,
    BackendSettings, CopyWay, Direction, EntryFacts, EntryKind, EntryPlan, NameTarget, OsRenamer,
    Planned, Renamer, SftpBackend, TransferSpec, Tree, TreeBudget, TreeDirectory, TreeFile,
    TreeLister, TreeSkipped, WriteMode,
};
pub use client::{
    ClientConfig, Listing, ServerVersion, SftpClient, SftpError, StatVfs, TimeoutKind,
};
pub use codec::{
    decode_payload, encode_packet, looks_like_text, read_packet, text_sample, CodecError,
    NameEntry, OpenFlags, Packet, Request, Response, StatusCode, PROTOCOL_VERSION,
    TEXT_SAMPLE_CHARS,
};
pub use handle::{Handle, MAX_HANDLE_BYTES};
pub use path::RemotePath;

use std::time::Duration;

use emuterra_session::Settings;

/// Maximum number of entries a remote directory listing may hold, even when
/// the user setting disables its ordinary limit.
pub const MAX_LISTING_ENTRIES: usize = 100_000;

/// The limits this client works under, read from the settings.
///
/// The packet bound is the one the codec needs today: the largest packet
/// this client will read. It comes from `transfer.max_packet_kb`, and the
/// schema is where it lives — this struct holds no copy of the default, so a
/// change of the default cannot leave this crate answering with the old one.
///
/// The other two are the **client's** limits: how many requests may be in
/// flight on one channel, and how large one request may be. They are read
/// here for the same reason and with the same rule — the schema holds the
/// default, and this struct holds no copy of it.
///
/// They are read **here**, at the crate's one door into the schema, and they
/// travel into the client as plain numbers — the client's request path never
/// reads the schema and never learns a key's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SftpLimits {
    /// The largest packet that may be read, in bytes.
    pub max_packet_bytes: usize,
    /// How many requests may be in flight at once, per channel.
    pub pipeline_depth: usize,
    /// The largest request this client sends, in bytes.
    ///
    /// The client's own limit; the **server's** `limits@openssh.com` may
    /// lower it, and never raises it above this.
    pub request_bytes: usize,
    /// How long the handshake may take.
    ///
    /// It comes from `transfer.timeout.connect_ms`. A window of zero means
    /// **no window**: the handshake waits for ever.
    pub connect_timeout: Duration,
    /// How long the server has to answer one request.
    ///
    /// It comes from `transfer.timeout.idle_ms`, whose schema says
    /// *"0 = no timeout"*. A window of zero means no window.
    pub idle_timeout: Duration,
    /// How long the server has to show any sign of life.
    ///
    /// It comes from `transfer.timeout.stall_ms`. A window of zero means no
    /// window.
    pub stall_timeout: Duration,
    /// How many entries one listing may hold.
    ///
    /// It comes from `transfer.file_list_limit`, the same row limit the
    /// directory cache holds. Zero means **no limit**.
    pub list_limit: usize,
}

impl SftpLimits {
    /// Reads the limits out of the settings.
    ///
    /// A key that is **absent** falls back to the schema's own default
    /// (`Settings::int_or_default`), so this crate holds no second copy of a
    /// default that could drift away from the schema's.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            max_packet_bytes: kilobytes(settings, "transfer.max_packet_kb"),
            pipeline_depth: depth(settings),
            request_bytes: kilobytes(settings, "transfer.request_kb"),
            connect_timeout: milliseconds(settings, "transfer.timeout.connect_ms"),
            idle_timeout: milliseconds(settings, "transfer.timeout.idle_ms"),
            stall_timeout: milliseconds(settings, "transfer.timeout.stall_ms"),
            list_limit: rows(settings, "transfer.file_list_limit"),
        }
    }
}

fn capped_rows(configured: usize) -> usize {
    if configured == 0 {
        MAX_LISTING_ENTRIES
    } else {
        configured.min(MAX_LISTING_ENTRIES)
    }
}

/// Reads an integer setting in **kilobytes** and answers it in bytes.
///
/// A value that is not there falls back to the schema's own default, and a
/// value that is negative is read as zero — the schema's range starts above
/// zero, so a negative value can only be a hand-edited file, and a negative
/// number of bytes is not a thing.
fn kilobytes(settings: &Settings, key: &str) -> usize {
    let value = settings.int_or_default(key);
    usize::try_from(value).unwrap_or(0).saturating_mul(1024)
}

/// Reads the **pipeline depth** out of the settings.
///
/// A depth of zero would mean "no request may ever be in flight", which is
/// a client that can do nothing at all, so the smallest useful depth is
/// **one** — the schema's range starts at one, and a hand-edited zero is
/// read as one rather than as a client that hangs on its first request.
fn depth(settings: &Settings) -> usize {
    let value = settings.int_or_default("transfer.pipeline_depth");
    usize::try_from(value).unwrap_or(1).max(1)
}

/// Reads a **millisecond** setting and answers it as a duration.
///
/// A value that is not there falls back to the schema's own default, and a
/// value that is negative is read as zero — the schema's range starts at
/// zero, so a negative value can only be a hand-edited file, and a negative
/// number of milliseconds is not a thing.
fn milliseconds(settings: &Settings, key: &str) -> Duration {
    let value = settings.int_or_default(key);
    Duration::from_millis(u64::try_from(value).unwrap_or(0))
}

/// Reads the **row limit** of one listing.
///
/// A value that is not there falls back to the schema's own default, and a
/// value that is negative is read as zero — the schema's range starts at
/// zero, and zero means **no limit** there.
fn rows(settings: &Settings, key: &str) -> usize {
    let value = settings.int_or_default(key);
    usize::try_from(value).unwrap_or(0)
}
