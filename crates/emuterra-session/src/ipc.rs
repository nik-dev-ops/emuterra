//! The IPC settings — the numbers the window and the command line hand to
//! `emuterra-ipc`.
//!
//! # Why this module is in the session crate and not in the transport
//!
//! The transport (`emuterra-ipc`) must not know the schema: it is the crate
//! the **default** CLI build depends on, and the schema would put the whole
//! settings machinery into every consumer of it. So the transport takes its
//! numbers as **arguments**, and this module is what reads them out of the
//! settings and hands them over.
//!
//! That is also why the keys are read **here** and not in the transport: a
//! key that nobody reads is a promise the program does not keep, and this
//! module is the reader.
//!
//! # The five numbers
//!
//! | key | what it is |
//! |---|---|
//! | `cli.ipc_path` | where the endpoint is; empty means the default |
//! | `cli.ipc_max_message_bytes` | the bound on one frame |
//! | `cli.ipc_dedup_entries` | how many answers the server remembers |
//! | `cli.ipc_timeout_ms` | how long a peer may take to answer |
//! | `cli.ipc_retries` | how many **extra** attempts a call makes |

use std::path::PathBuf;
use std::time::Duration;

use crate::{Paths, Settings};

/// The IPC's numbers, read out of the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IpcSettings {
    /// Where the endpoint is.
    pub socket: PathBuf,
    /// Where the single-instance lock is taken **for**.
    ///
    /// The lock file on disk is this name plus `.lock`
    /// (`Paths::instance_lock_file`).
    pub instance_lock: PathBuf,
    /// The bound on one frame, in bytes.
    pub max_message_bytes: u64,
    /// How many answers the server remembers, for a retry that must not act
    /// twice.
    pub dedup_entries: usize,
    /// How long a peer may take to answer, in milliseconds.
    pub timeout_ms: u64,
    /// How many **extra** attempts a call makes.
    pub retries: u32,
}

impl IpcSettings {
    /// Reads the numbers out of the settings.
    ///
    /// A value the schema refuses is the schema's default, so this function
    /// never fails: there is no reading of the settings that leaves the IPC
    /// without a number to work with.
    pub fn from_settings(paths: &Paths, settings: &Settings) -> Self {
        IpcSettings {
            socket: paths.ipc_socket(settings),
            instance_lock: paths.instance_lock(),
            max_message_bytes: settings.int_or_default("cli.ipc_max_message_bytes") as u64,
            dedup_entries: settings.int_or_default("cli.ipc_dedup_entries").max(0) as usize,
            timeout_ms: settings.int_or_default("cli.ipc_timeout_ms").max(0) as u64,
            retries: settings.int_or_default("cli.ipc_retries").max(0) as u32,
        }
    }

    /// The timeout as a duration.
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(self.timeout_ms)
    }
}
