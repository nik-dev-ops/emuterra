//! The **write queue**'s claims, as tests.
//!
//! The queue is the half of the fix that is not the platform's: the bytes a
//! person typed go into a **bounded** buffer, a **worker thread** of its own
//! does the waiting, and the thread that asked — the window's frame loop —
//! is never held by a device that stopped taking output.
//!
//! Every test here is a rule a person can rely on:
//!
//! * the queue is **bounded** — a queue that takes everything is a memory
//!   leak wearing a queue's name;
//! * a full queue takes **nothing** and says so, so the bytes the caller
//!   keeps are the bytes nobody lost;
//! * the bytes the queue took are **written in order** and are not dropped;
//! * the caller is **never held** by a writer that waits;
//! * the queue can be **cancelled**, and a writer that failed is **said**.

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emuterra_serial::writer::{QueueError, WriteQueue};

/// A writer that records what it was given.
#[derive(Clone, Default)]
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
}

impl Recorder {
    fn new() -> Recorder {
        Recorder::default()
    }

    /// What the writer was given.
    fn written(&self) -> Vec<u8> {
        self.written.lock().expect("the recorder's lock").clone()
    }
}

impl Write for Recorder {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A writer that **waits** until it is let go — the device that stopped
/// taking output.
struct Blocked {
    released: Arc<AtomicBool>,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Write for Blocked {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        while !self.released.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(2));
        }
        self.written
            .lock()
            .expect("the recorder's lock")
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A writer that **fails** — the device that is gone.
struct Broken;

impl Write for Broken {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::new(
            io::ErrorKind::BrokenPipe,
            "the device is gone",
        ))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// **The queue is bounded**, and a full queue takes **nothing**.
#[test]
fn a_full_queue_takes_nothing_and_says_so() {
    let recorder = Recorder::new();
    let queue = WriteQueue::new(recorder.clone(), 8);

    assert_eq!(
        queue.enqueue(b"12345678").expect("the queue has room"),
        8,
        "the queue takes what fits"
    );

    // The queue is full: the next byte is **not** taken, and the caller is
    // told — so the bytes the caller keeps are the bytes nobody lost.
    assert_eq!(
        queue.enqueue(b"9"),
        Err(QueueError::Full),
        "a full queue must refuse the byte and not take it quietly"
    );
    assert_eq!(queue.pending(), 8, "the refused byte is not in the queue");

    // The eight bytes that were taken are the eight that are written.
    queue
        .wait_idle(Duration::from_secs(5))
        .expect("the queue empties");
    assert_eq!(recorder.written(), b"12345678");
}

/// **The bytes the queue took are written in order, and none is dropped.**
#[test]
fn the_bytes_the_queue_took_are_written_in_order() {
    let recorder = Recorder::new();
    let queue = WriteQueue::new(recorder.clone(), 1024);

    for chunk in [&b"one"[..], b"two", b"three"] {
        let mut sent = 0;
        while sent < chunk.len() {
            let taken = queue.enqueue(&chunk[sent..]).expect("the queue has room");
            sent += taken;
        }
    }

    queue
        .wait_idle(Duration::from_secs(5))
        .expect("the queue empties");
    assert_eq!(recorder.written(), b"onetwothree");
}

/// **The caller is never held by a device that stopped taking output.**
///
/// This is the whole point of the queue: the thread that asks — the window's
/// frame loop — is not the thread that waits.
#[test]
fn the_caller_is_never_held_by_a_writer_that_waits() {
    let released = Arc::new(AtomicBool::new(false));
    let writer = Blocked {
        released: Arc::clone(&released),
        written: Arc::new(Mutex::new(Vec::new())),
    };
    let queue = WriteQueue::new(writer, 64);

    let start = Instant::now();
    let taken = queue.enqueue(b"a screenful").expect("the queue has room");
    let elapsed = start.elapsed();

    assert_eq!(taken, 11, "the queue took the bytes");
    assert!(
        elapsed < Duration::from_millis(500),
        "the caller waited {:?} for a device that is not taking output",
        elapsed
    );

    // Let the writer go, so the worker is not left holding the test.
    released.store(true, Ordering::SeqCst);
    queue
        .wait_idle(Duration::from_secs(5))
        .expect("the queue empties once the device takes the bytes");
}

/// **A writer that failed is said**, and the queue refuses more bytes.
#[test]
fn a_failed_writer_is_reported_and_the_queue_refuses_more() {
    let queue = WriteQueue::new(Broken, 64);

    // The worker writes and fails; the queue says so. The bytes go in
    // first: a writer that has nothing to write does not fail yet.
    queue.enqueue(b"x").expect("the queue has room");
    let mut failed = None;
    for _ in 0..200 {
        if let Some(reason) = queue.error() {
            failed = Some(reason);
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let reason = failed.expect("the queue says that its writer failed");
    assert!(
        reason.contains("the device is gone"),
        "the reason is the writer's own: {reason}"
    );
    assert!(
        matches!(queue.enqueue(b"x"), Err(QueueError::Failed(_))),
        "a queue whose writer failed takes no more bytes"
    );
}

/// **The queue can be cancelled**: no more bytes are taken, and the worker
/// leaves.
#[test]
fn a_cancelled_queue_takes_no_more_bytes() {
    let recorder = Recorder::new();
    let queue = WriteQueue::new(recorder.clone(), 64);

    queue.close();
    assert_eq!(
        queue.enqueue(b"late"),
        Err(QueueError::Closed),
        "a cancelled queue takes nothing"
    );
    assert!(queue.is_closed());
}
