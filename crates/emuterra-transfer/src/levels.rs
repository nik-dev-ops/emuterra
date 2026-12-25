//! The three levels of parallelism, and how they are chosen.
//!
//! **SSH channels go over one TCP connection**, so opening sixteen channels on one session does not
//! give a bandwidth-bound link sixteen times the bandwidth. It helps when the link is
//! **latency-bound** and it does not when it is bandwidth-bound — which is why the levels are
//! chosen by what the link looks like.
//!
//! | Level | What it is | Chosen when |
//! |---|---|---|
//! | — | several requests in flight per channel | always |
//! | — | several subsystem channels on the one session | the RTT is above `transfer.auto.rtt_threshold_ms` |
//! | — | several separate SSH transports | the file is above `transfer.auto.multiconn_file_mb` **and** `transfer.max_ssh_connections` is above one |
//!
//! The profile is `transfer.profile`: `auto` chooses the levels from the
//! measurements, and `custom` uses **each level as it is set** and ignores the
//! measurements entirely.
//!
//! Two decisions are in here.
//!
//! * **Chunk parallelism is gated by the size and not by the connection count.**
//!   `transfer.max_chunks_per_file` applies to every file, and in `auto` the chunk parallelism is
//!   used only above `transfer.auto.multiconn_file_mb`. Chunking happens **inside** a connection,
//!   so it does not need a second transport — the condition `transfer.max_ssh_connections > 1`
//!   belongs to L3 and to L3 only.
//! * **The thresholds are compared strictly.** "Above the threshold" is
//!   `>`, so a link whose RTT is exactly the threshold is not above it.

use std::time::Duration;

use emuterra_session::Settings;

/// The megabytes in a byte.
const MB: u64 = 1024 * 1024;

/// Which profile a transfer uses — `transfer.profile`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// `auto` — the levels are chosen from the measurements.
    Auto,
    /// `custom` — every level is used as it is set.
    Custom,
}

impl Profile {
    /// The two names the schema's `allowed` list holds.
    pub const ALL: [Profile; 2] = [Profile::Auto, Profile::Custom];

    /// The name this profile is stored under.
    pub fn name(self) -> &'static str {
        match self {
            Profile::Auto => "auto",
            Profile::Custom => "custom",
        }
    }

    /// Reads a profile out of its name.
    ///
    /// An unknown name is `None` — the caller then falls back to the schema's
    /// own default, and a name that is not in the schema's list is not a
    /// profile.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "auto" => Some(Profile::Auto),
            "custom" => Some(Profile::Custom),
            _ => None,
        }
    }
}

/// The numbers the levels are chosen from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelSettings {
    /// `transfer.profile` — `auto` or `custom`.
    pub profile: Profile,
    /// `transfer.pipeline_depth` — the L1 pipelining depth.
    pub pipeline_depth: usize,
    /// `transfer.max_channels` — the L2 channel count, at its maximum.
    pub max_channels: usize,
    /// `transfer.max_ssh_connections` — the L3 transport count, at its
    /// maximum.
    pub max_ssh_connections: usize,
    /// `transfer.max_chunks_per_file` — the chunk parallelism.
    pub max_chunks_per_file: usize,
    /// `transfer.auto.rtt_threshold_ms` — above this RTT, L2 is on.
    pub rtt_threshold: Duration,
    /// `transfer.auto.multiconn_file_mb` — above this size, L3 and the
    /// chunk parallelism are on.
    pub multiconn_file_bytes: u64,
}

impl LevelSettings {
    /// Reads the seven keys out of the settings.
    ///
    /// A key that is **absent** falls back to the schema's own default
    /// (`Settings::int_or_default`, `Settings::str_or_default`), so this
    /// module holds no second copy of a default that could drift away from
    /// the schema's.
    pub fn from_settings(settings: &Settings) -> Self {
        Self {
            profile: Profile::from_name(settings.str_or_default("transfer.profile"))
                .unwrap_or(Profile::Auto),
            pipeline_depth: unsigned(settings.int_or_default("transfer.pipeline_depth")).max(1),
            max_channels: unsigned(settings.int_or_default("transfer.max_channels")).max(1),
            max_ssh_connections: unsigned(settings.int_or_default("transfer.max_ssh_connections"))
                .max(1),
            max_chunks_per_file: unsigned(settings.int_or_default("transfer.max_chunks_per_file"))
                .max(1),
            rtt_threshold: Duration::from_millis(unsigned(
                settings.int_or_default("transfer.auto.rtt_threshold_ms"),
            ) as u64),
            multiconn_file_bytes: (unsigned(
                settings.int_or_default("transfer.auto.multiconn_file_mb"),
            ) as u64)
                .saturating_mul(MB),
        }
    }

    /// The levels these settings choose, for a link of the given RTT and a
    /// file of the given size.
    pub fn choose(&self, rtt: Duration, file_size: u64) -> Levels {
        Levels::choose(self.profile, rtt, file_size, self)
    }
}

/// The three levels, as the numbers the engine will use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Levels {
    /// **L1** — the requests in flight per channel.
    pub pipeline_depth: usize,
    /// **L2** — the subsystem channels on the one session.
    pub channels: usize,
    /// **L3** — the SSH transports in parallel.
    pub connections: usize,
    /// The chunks of one file that may be in flight at once.
    pub chunks_per_file: usize,
}

impl Levels {
    /// Chooses the levels.
    ///
    /// In `auto`:
    ///
    /// * L1 is always on, at `transfer.pipeline_depth`.
    /// * L2 is on above `transfer.auto.rtt_threshold_ms`, at
    ///   `transfer.max_channels`.
    /// * L3 is on above `transfer.auto.multiconn_file_mb` **and** only when
    ///   `transfer.max_ssh_connections` is above one, at
    ///   `transfer.max_ssh_connections`.
    /// * The chunk parallelism is on above `transfer.auto.multiconn_file_mb`,
    ///   at `transfer.max_chunks_per_file`.
    ///
    /// In `custom` every level is used **as it is set** and the measurements
    /// are ignored: the operator has said what they want.
    pub fn choose(profile: Profile, rtt: Duration, file_size: u64, cfg: &LevelSettings) -> Levels {
        match profile {
            Profile::Custom => Levels {
                pipeline_depth: cfg.pipeline_depth,
                channels: cfg.max_channels,
                connections: cfg.max_ssh_connections,
                chunks_per_file: cfg.max_chunks_per_file,
            },
            Profile::Auto => {
                let large = file_size > cfg.multiconn_file_bytes;
                let slow = rtt > cfg.rtt_threshold;
                Levels {
                    pipeline_depth: cfg.pipeline_depth,
                    channels: if slow { cfg.max_channels } else { 1 },
                    connections: if large && cfg.max_ssh_connections > 1 {
                        cfg.max_ssh_connections
                    } else {
                        1
                    },
                    chunks_per_file: if large { cfg.max_chunks_per_file } else { 1 },
                }
            }
        }
    }
}

/// Reads an integer setting and answers it as an unsigned number.
///
/// The schema's ranges start above zero, so a negative value can only be a
/// hand-edited file — and a negative number of channels is not a thing.
fn unsigned(value: i64) -> usize {
    usize::try_from(value).unwrap_or(0)
}
