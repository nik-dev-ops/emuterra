//! A `ChannelStream` dropped on a thread with **no Tokio runtime** must not
//! panic.
//!
//! `russh`'s channel destructor spawns `ChannelMsg::Close` with
//! `tokio::spawn`, and `tokio::spawn` panics outside a runtime — *"there is no
//! reactor running"*. The window's event loop is a `winit` loop, so closing a
//! tab with an SFTP stream attached killed the window. The fix moves such a
//! drop to a thread that has a runtime; this test is the seam the window
//! crossed, without a server: a stream whose own destructor **asserts** it is
//! inside a runtime.
//!
//! The fixture is the contract: a `ChannelStream` is the only thing the
//! window holds, and "it is dropped where a runtime is running" is the whole
//! promise.

use std::pin::Pin;
use std::task::{Context, Poll};

use emuterra_sshcore::sync_session::ChannelStream;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// A stream that records **where** it was dropped.
struct NeedsRuntime;

impl Drop for NeedsRuntime {
    fn drop(&mut self) {
        assert!(
            tokio::runtime::Handle::try_current().is_ok(),
            "the stream was dropped on a thread with no Tokio runtime, which is the panic the \
             window met when it closed a tab"
        );
    }
}

impl AsyncRead for NeedsRuntime {
    fn poll_read(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        _buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Poll::Pending
    }
}

impl AsyncWrite for NeedsRuntime {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        _buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Poll::Pending
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Pending
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Pending
    }
}

#[test]
fn a_channel_stream_dropped_on_a_thread_with_no_runtime_does_not_panic() {
    let stream = ChannelStream::new(NeedsRuntime);
    let joined = std::thread::spawn(move || drop(stream)).join();
    assert!(
        joined.is_ok(),
        "dropping the stream outside a runtime panicked, and a closed tab would take the window \
         with it"
    );
}

#[test]
fn a_channel_stream_dropped_inside_a_runtime_stays_on_that_thread() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let stream = ChannelStream::new(NeedsRuntime);
    runtime.block_on(async move {
        drop(stream);
    });
}
