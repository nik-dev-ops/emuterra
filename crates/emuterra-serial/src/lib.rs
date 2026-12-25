//! `emuterra-serial` — the **serial console** of Emuterra.
//!
//! # What this crate is
//!
//! The serial console is a **session like any other**: a `Transport` over the
//! port, a third `SessionKind` and a third `RowKind`, and the status bar's
//! `<port> <baud> <data><parity><stop>` text. This crate holds the half of
//! that which **does not need a device**: the line settings, the enumeration of
//! the ports, the port itself and the
//! session model over it.
//!
//! # The three rules of the crate
//!
//! 1. **The enumeration is a pure function over a listing.** `enumerate_unix`
//!    takes the *facts* of the directory entries (the name, the kind, whether
//!    there is a backing device) and `enumerate_windows` takes the values the
//!    registry gave. The platform code that reads `/dev` and the registry sits
//!    **behind** them, in a function a test cannot reach — *a rule that can
//!    only be tested on the machine it runs on is a rule that is not tested*.
//! 2. **`serial.ports` non-empty replaces the enumeration.** The person's own
//!    list is the answer; the enumeration is the default.
//! 3. **The schema's own bounds are the bounds.** Nine data bits do not exist
//!    (`termios` has `CS5`…`CS8` and a Windows `DCB.ByteSize` is 5…8), so the
//!    **schema** refuses them — not this crate. A value the schema accepts and
//!    the crate refuses is a setting that validates and does nothing.
//!
//! The **session model** follows a fourth rule and the same shape: line mode,
//! local echo, reconnect and the log are a **pure** model over [`SerialPort`]
//! and a port opener, fed the time as an argument, so both platforms share them
//! and the tests need no device.
//!
//! # What is not here
//!
//! * The **window** and the **CLI**.
//!
//! # The dependencies
//!
//! The crate depends on `emuterra-session` — the schema and the paths — and on
//! **nothing else of ours**: no SSH stack, no GUI, no credential store. The
//! rule is checked on the real manifest by
//! `crates/emuterra-serial/tests/settings.rs::the_serial_crate_has_no_ssh_and_no_gui`.
//!
//! # The keys read here
//!
//! | Key | Read by |
//! |---|---|
//! | `serial.ports` · `serial.scan_usb` | [`ports`] |
//! | `serial.baud` · `serial.parity` · `serial.data_bits` · `serial.stop_bits` · `serial.flow_control` | [`settings`] |
//! | `serial.echo` · `serial.line_mode` · `serial.auto_reconnect` · `serial.reconnect_delay_ms` | [`session`] |
//! | `serial.log_enabled` · `serial.log_path` · `serial.log_format` | [`log`] |

#![deny(unsafe_code)]

pub mod dcb;
pub mod log;
pub mod port;
pub mod ports;
pub mod session;
pub mod settings;
#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod windows;
pub mod writer;

pub use dcb::{dcb_fields, line_settings_of, DcbFields, DcbFlow, DcbParity, DcbStopBits};
pub use log::{log_file_name, log_path, rfc3339, LogFormat, SerialLog};
pub use port::{PortError, SerialPort};
pub use ports::{
    configured_ports, enumerate_unix, enumerate_windows, list_ports, platform_listing,
    DirEntryFacts, EntryKind, Listing, Port, PortKind,
};
pub use session::{LineMode, SerialSession, SessionError, SessionSettings, SessionState};
pub use settings::{FlowControl, LineSettings, Parity};
#[cfg(unix)]
pub use unix::UnixPort;
#[cfg(windows)]
pub use windows::WindowsPort;
pub use writer::{QueueError, WriteQueue};
