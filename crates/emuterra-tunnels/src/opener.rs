//! The **opener** — the door a forward opens its channels through.
//!
//! ## What it is
//!
//! A forward does not speak SSH: it asks a **door** to open a channel, and
//! the door answers with a stream. The trait is the shape of that door, and it
//! is **narrow on purpose** — three things and nothing else:
//!
//! * where the channel goes (`host` and `port`),
//! * **who** is asking (`originator`), and
//! * the stream the channel is.
//!
//! Everything else — the SSH connection, the credential, the host key — is
//! the door's own business, and the forward never sees it. That is what makes
//! the forward testable without an SSH server: the test's door is a function
//! of three arguments.
//!
//! ## Why the originator is an argument
//!
//! The forward passes the **accepted peer's** address, and the door passes it on.
//!
//! ## Why the trait names its stream
//!
//! A shape of `io::Result<BoxedStream>` — a **boxed** stream — is
//! not possible here: the pump's [`Stream`] trait cannot be
//! a trait object (its `split` takes `self` by value, and its halves answer
//! with `impl Future`), so `Box<dyn Stream>` does not exist. The door
//! therefore **names** the type it opens — [`ChannelOpener::Channel`] — and
//! the forward pumps it against the accepted socket, the pump being generic
//! over both sides.
//!
//! ## What the crate's own rule says about this module
//!
//! It names **no** SSH package: the protocol is the stack's business
//! (`emuterra-sshcore`), and the door that implements this trait lives there. The
//! crate's own manifest guard
//! (`tests/tunnels.rs::the_crate_depends_on_the_settings_schema_and_on_nothing_else`)
//! is what keeps that true.

use std::future::Future;
use std::io;
use std::net::SocketAddr;

use crate::pump::Stream;

/// The door a forward opens a channel through.
///
/// The trait is **`Send + Sync`**: the forward holds one door and uses it
/// from every connection it serves at the same time, and the door is the
/// SSH connection the tunnels share.
pub trait ChannelOpener: Send + Sync {
    /// The stream a channel is.
    ///
    /// The name is **not** a `Box<dyn Stream>`: the pump's [`Stream`] cannot
    /// be a trait object, so the door names the type it opens instead.
    type Channel: Stream + Send + 'static;

    /// Opens a channel to `host:port`, on behalf of `originator`.
    ///
    /// `originator` is the address of the peer that connected to the local
    /// listener — the person on this side of the tunnel — and the server's
    /// log names it.
    fn open<'a>(
        &'a self,
        host: &'a str,
        port: u16,
        originator: SocketAddr,
    ) -> impl Future<Output = io::Result<Self::Channel>> + Send + 'a;
}
