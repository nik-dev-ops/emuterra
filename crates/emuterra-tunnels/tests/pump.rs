//! The **pump**, as tests.
//!
//! The tests run over `tokio::io::duplex` — **no SSH, no host, no network** —
//! and the crate's own traits are implemented here, over `tokio`'s halves: the
//! crate has no `tokio` in its `[dependencies]`, and a **dev-dependency**
//! does not enter the product's closure.
//!
//! The five claims are:
//!
//! 1. `the_bytes_cross_both_ways`
//! 2. `a_half_close_reaches_the_other_side_and_the_other_direction_continues`
//! 3. `an_error_on_one_side_ends_both`
//! 4. `a_slow_reader_bounds_the_buffer`
//! 5. `eight_mebibytes_cross_byte_identical`

use std::future::Future;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use emuterra_tunnels::pump::{pump, AsyncRead, AsyncWrite, ClosedBy, Side, Stream};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

/// Every wait in this file is bounded: a test that hangs is a test that says
/// nothing.
const BOUND: Duration = Duration::from_secs(10);

/// The read half of a duplex stream, as the crate's [`AsyncRead`].
struct HalfReader(tokio::io::ReadHalf<DuplexStream>);

impl AsyncRead for HalfReader {
    fn read<'a>(
        &'a mut self,
        buf: &'a mut [u8],
    ) -> impl Future<Output = io::Result<usize>> + Send + 'a {
        // The call is **fully qualified**: `tokio`'s `AsyncRead` trait has
        // only `poll_read`, and the `read` of the extension trait would be
        // ambiguous with the crate's own trait of the same name.
        <tokio::io::ReadHalf<DuplexStream> as AsyncReadExt>::read(&mut self.0, buf)
    }
}

/// The write half of a duplex stream, as the crate's [`AsyncWrite`].
struct HalfWriter(tokio::io::WriteHalf<DuplexStream>);

impl AsyncWrite for HalfWriter {
    fn write<'a>(
        &'a mut self,
        buf: &'a [u8],
    ) -> impl Future<Output = io::Result<usize>> + Send + 'a {
        <tokio::io::WriteHalf<DuplexStream> as AsyncWriteExt>::write(&mut self.0, buf)
    }

    fn shutdown_write<'a>(&'a mut self) -> impl Future<Output = io::Result<()>> + Send + 'a {
        <tokio::io::WriteHalf<DuplexStream> as AsyncWriteExt>::shutdown(&mut self.0)
    }
}

/// A duplex stream, as the crate's [`Stream`].
struct Half(DuplexStream);

impl Stream for Half {
    type Reader = HalfReader;
    type Writer = HalfWriter;

    fn split(self) -> (HalfReader, HalfWriter) {
        let (reader, writer) = tokio::io::split(self.0);
        (HalfReader(reader), HalfWriter(writer))
    }
}

/// A read half that **always fails** — the fault the third claim needs.
struct FailingReader;

impl AsyncRead for FailingReader {
    async fn read<'a>(&'a mut self, _buf: &'a mut [u8]) -> io::Result<usize> {
        Err(io::Error::other("the read half failed"))
    }
}

/// A stream whose read half always fails and whose write half is a real one.
struct FailingStream(HalfWriter);

impl Stream for FailingStream {
    type Reader = FailingReader;
    type Writer = HalfWriter;

    fn split(self) -> (FailingReader, HalfWriter) {
        (FailingReader, self.0)
    }
}

/// A write half of a fresh duplex, for the failing stream.
fn failing_stream() -> FailingStream {
    let (stream, _peer) = tokio::io::duplex(1024);
    let (_reader, writer) = tokio::io::split(stream);
    FailingStream(HalfWriter(writer))
}

/// The bytes cross **both** ways.
///
/// The pump is not a one-way copier: the two directions are alive at the same
/// time, and a pump that carried one way only would still pass a test that
/// wrote once.
#[tokio::test]
async fn the_bytes_cross_both_ways() {
    let _watch = emuterra_tunnels::stall::watch();
    let (a, mut peer_a) = tokio::io::duplex(64 * 1024);
    let (b, mut peer_b) = tokio::io::duplex(64 * 1024);

    let pumping = tokio::spawn(pump(Half(a), Half(b), 4096, |_direction, _held| {}));

    tokio::time::timeout(BOUND, peer_a.write_all(b"from a"))
        .await
        .expect("the write does not hang")
        .expect("the write succeeds");
    let mut buf = [0u8; 6];
    tokio::time::timeout(BOUND, peer_b.read_exact(&mut buf))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(&buf, b"from a", "the bytes of A reached B");

    tokio::time::timeout(BOUND, peer_b.write_all(b"from b"))
        .await
        .expect("the write does not hang")
        .expect("the write succeeds");
    tokio::time::timeout(BOUND, peer_a.read_exact(&mut buf))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(&buf, b"from b", "the bytes of B reached A");

    // Both peers close their writing halves: the pump ends on its own.
    tokio::time::timeout(BOUND, peer_a.shutdown())
        .await
        .expect("the shutdown does not hang")
        .expect("the shutdown succeeds");
    tokio::time::timeout(BOUND, peer_b.shutdown())
        .await
        .expect("the shutdown does not hang")
        .expect("the shutdown succeeds");

    let outcome = tokio::time::timeout(BOUND, pumping)
        .await
        .expect("the pump ends")
        .expect("the pump does not panic");
    assert_eq!(outcome.a_to_b, 6, "six bytes crossed from A to B");
    assert_eq!(outcome.b_to_a, 6, "six bytes crossed from B to A");
    assert_eq!(outcome.total(), 12, "the traffic is the sum of the two");
}

/// A **half-close reaches the other side**, and the other direction
/// **continues**.
///
/// This is the rule a tunnel lives by: a peer that closes its writing half
/// still wants to read what we have not sent it yet. A pump that closed
/// **both** halves when one of them ended would take the other direction with
/// it — and this test goes red if it does.
#[tokio::test]
async fn a_half_close_reaches_the_other_side_and_the_other_direction_continues() {
    let _watch = emuterra_tunnels::stall::watch();
    let (a, mut peer_a) = tokio::io::duplex(64 * 1024);
    let (b, mut peer_b) = tokio::io::duplex(64 * 1024);

    let pumping = tokio::spawn(pump(Half(a), Half(b), 4096, |_direction, _held| {}));

    // A closes its **writing** half: B must see the end of the stream.
    tokio::time::timeout(BOUND, peer_a.shutdown())
        .await
        .expect("the shutdown does not hang")
        .expect("the shutdown succeeds");

    let mut eof = [0u8; 1];
    let read = tokio::time::timeout(BOUND, peer_b.read(&mut eof))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(
        read, 0,
        "the half-close of A reached B: B's reader is at the end of the stream"
    );

    // The other direction **continues**: B still sends, and A still reads.
    tokio::time::timeout(BOUND, peer_b.write_all(b"still here"))
        .await
        .expect("the write does not hang")
        .expect("the write succeeds");
    let mut buf = [0u8; 10];
    tokio::time::timeout(BOUND, peer_a.read_exact(&mut buf))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(
        &buf, b"still here",
        "the other direction carried on after the half-close"
    );

    tokio::time::timeout(BOUND, peer_b.shutdown())
        .await
        .expect("the shutdown does not hang")
        .expect("the shutdown succeeds");

    let outcome = tokio::time::timeout(BOUND, pumping)
        .await
        .expect("the pump ends")
        .expect("the pump does not panic");
    assert_eq!(
        outcome.b_to_a, 10,
        "the bytes of the second direction crossed"
    );
    assert_eq!(
        outcome.closed_by,
        ClosedBy::A,
        "A's read half reached EOF first, and that is what ended the session"
    );
}

/// An **error on one side ends both**, and the outcome says **which side**
/// failed.
///
/// The side is the one whose read or write failed, and not "the pump": a
/// panel that says *the tunnel closed* about a connection that **failed**
/// sends the person to the wrong place.
#[tokio::test]
async fn an_error_on_one_side_ends_both() {
    let _watch = emuterra_tunnels::stall::watch();
    let (b, mut peer_b) = tokio::io::duplex(64 * 1024);

    let pumping = tokio::spawn(pump(
        failing_stream(),
        Half(b),
        4096,
        |_direction, _held| {},
    ));

    let outcome = tokio::time::timeout(BOUND, pumping)
        .await
        .expect("the pump ends")
        .expect("the pump does not panic");

    match &outcome.closed_by {
        ClosedBy::Error { side, reason } => {
            assert_eq!(*side, Side::A, "the side that failed is named");
            assert!(
                reason.contains("the read half failed"),
                "the reason is the operating system's own sentence, and it was {reason:?}"
            );
        }
        other => panic!("a failed direction is named as one, and it was {other:?}"),
    }

    // The other side is closed too: the pump dropped it rather than leaving
    // the connection half open.
    let mut buf = [0u8; 1];
    let read = tokio::time::timeout(BOUND, peer_b.read(&mut buf))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(read, 0, "the other side was closed as well");
}

/// A **slow reader bounds the buffer**.
///
/// A peer that never reads must make the pump hold **no more than its
/// buffer** — and the bound is **measured through the callback**, not
/// asserted: the callback says how many bytes are held, and the test watches
/// the highest number it is told.
#[tokio::test]
async fn a_slow_reader_bounds_the_buffer() {
    let _watch = emuterra_tunnels::stall::watch();
    const BUFFER: usize = 4096;

    let (a, mut peer_a) = tokio::io::duplex(1024 * 1024);
    // B's buffer is tiny and **nobody reads it**: the pump fills it and stops.
    let (b, _peer_b) = tokio::io::duplex(1024);

    let held = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&held);
    let pumping = tokio::spawn(pump(
        Half(a),
        Half(b),
        BUFFER,
        move |_direction, held_now| {
            seen.fetch_max(held_now, Ordering::SeqCst);
        },
    ));

    // The writer fills A's buffer; the pump reads it and then blocks on B.
    let writing = tokio::spawn(async move {
        let chunk = vec![b'x'; 64 * 1024];
        for _ in 0..16 {
            if peer_a.write_all(&chunk).await.is_err() {
                return;
            }
        }
        let _ = peer_a.shutdown().await;
    });

    // Wait for the pump to be holding something, with a bound.
    let mut waited = Duration::from_millis(0);
    while held.load(Ordering::SeqCst) == 0 {
        assert!(
            waited < BOUND,
            "the pump never held a byte, and the bound was never reached"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
        waited += Duration::from_millis(10);
    }

    let highest = held.load(Ordering::SeqCst);
    assert!(
        highest <= BUFFER,
        "the pump held {highest} bytes, and its buffer is {BUFFER}"
    );

    // The pump is stuck against a peer that never reads: it is stopped here.
    pumping.abort();
    writing.abort();
}

/// **Eight mebibytes cross byte-identical**.
///
/// The pump is the piece every forward is built on, and a copier that loses a
/// byte in the middle of a megabyte is a copier nobody notices until a file
/// is wrong.
#[tokio::test]
async fn eight_mebibytes_cross_byte_identical() {
    let _watch = emuterra_tunnels::stall::watch();
    const SIZE: usize = 8 * 1024 * 1024;
    let pattern: Vec<u8> = (0..SIZE).map(|i| (i % 251) as u8).collect();

    let (a, mut peer_a) = tokio::io::duplex(1024 * 1024);
    let (b, mut peer_b) = tokio::io::duplex(1024 * 1024);

    let pumping = tokio::spawn(pump(Half(a), Half(b), 64 * 1024, |_direction, _held| {}));

    // The writer sends the pattern and closes its writing half.
    let to_send = pattern.clone();
    let sending = tokio::spawn(async move {
        let chunk = 64 * 1024;
        let mut written = 0usize;
        while written < SIZE {
            let end = (written + chunk).min(SIZE);
            if peer_a.write_all(&to_send[written..end]).await.is_err() {
                return;
            }
            written = end;
        }
        let _ = peer_a.shutdown().await;
    });

    // The reader takes the bytes and checks every one of them.
    let mut got = vec![0u8; SIZE];
    tokio::time::timeout(BOUND, peer_b.read_exact(&mut got))
        .await
        .expect("the read does not hang")
        .expect("the read succeeds");
    assert_eq!(got, pattern, "the eight mebibytes crossed byte for byte");

    tokio::time::timeout(BOUND, peer_b.shutdown())
        .await
        .expect("the shutdown does not hang")
        .expect("the shutdown succeeds");

    sending.abort();
    let outcome = tokio::time::timeout(BOUND, pumping)
        .await
        .expect("the pump ends")
        .expect("the pump does not panic");
    assert_eq!(
        outcome.a_to_b, SIZE as u64,
        "the pump counted every byte it carried"
    );
}
