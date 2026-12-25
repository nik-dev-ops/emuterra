//! The memory account: the ceiling the engine may not cross.
//!
//! The rule is one sentence and it is a **rule**, not an estimate: every buffer
//! the engine holds is taken from one `Budget` of `transfer.max_memory_mb`, and
//! the bytes come back when the buffer does. The scheduler therefore cannot
//! ask for a read whose buffer the budget refuses, and a transfer of a 1 GiB
//! file through a 256 MiB ceiling never holds the file.
//!
//! The account is an **account** and not a counter of what was asked for: the
//! bytes are returned by the `Grant` when it is **dropped**, so a buffer that
//! is released — by the write that finished, or by a transfer that failed —
//! gives its bytes back whether or not anybody remembered to call a release
//! function. A counter that had to be told to decrement is a counter that
//! leaks, and a leak in a memory ceiling is a ceiling that is not a ceiling.
//!
//! The shared counter is an atomic and not a `&mut` field, because the
//! `Grant` has to be able to give the bytes back **without** holding a
//! reference to the budget: the budget lives in the scheduler and the grant
//! travels with the buffer.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

/// The account of the bytes the engine may hold at one time.
///
/// `Budget` is cheap to share and `Grant` is the only thing that holds bytes.
#[derive(Debug, Clone)]
pub struct Budget {
    capacity: u64,
    used: Arc<AtomicU64>,
    peak: Arc<AtomicU64>,
}

impl Budget {
    /// A budget of `bytes` bytes. Nothing is held yet.
    pub fn new(bytes: u64) -> Self {
        Self {
            capacity: bytes,
            used: Arc::new(AtomicU64::new(0)),
            peak: Arc::new(AtomicU64::new(0)),
        }
    }

    /// The ceiling, in bytes.
    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    /// The bytes currently held.
    pub fn used(&self) -> u64 {
        self.used.load(Ordering::SeqCst)
    }

    /// The **highest** number of bytes that were held at one time.
    ///
    /// This is the number the ceiling is about: a budget whose *current* use is
    /// under the ceiling says nothing about a transfer that held four times
    /// the ceiling in turn.
    pub fn peak(&self) -> u64 {
        self.peak.load(Ordering::SeqCst)
    }

    /// The bytes that are still free.
    pub fn free(&self) -> u64 {
        self.capacity.saturating_sub(self.used())
    }

    /// Takes `len` bytes out of the budget, or refuses.
    ///
    /// `None` means the request does not fit: the caller must not read that
    /// many bytes, and the honest answer is a refusal rather than a buffer
    /// that is smaller than the read it serves.
    pub fn try_grant(&self, len: u64) -> Option<Grant> {
        let mut current = self.used.load(Ordering::SeqCst);
        loop {
            let next = current.checked_add(len)?;
            if next > self.capacity {
                return None;
            }
            match self
                .used
                .compare_exchange_weak(current, next, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => {
                    // `fetch_max` — the peak only ever grows.
                    self.peak.fetch_max(next, Ordering::SeqCst);
                    return Some(Grant {
                        bytes: len,
                        used: Arc::clone(&self.used),
                    });
                }
                Err(actual) => current = actual,
            }
        }
    }
}

/// The right to hold `len` bytes out of a `Budget`.
///
/// The bytes come back when the grant is **dropped** — and a dropped grant is
/// the normal end of a buffer, so nothing has to remember to release it.
#[derive(Debug)]
pub struct Grant {
    bytes: u64,
    used: Arc<AtomicU64>,
}

impl Grant {
    /// The number of bytes this grant holds.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// The same number under the name the read and the write use.
    pub fn len(&self) -> u64 {
        self.bytes
    }

    /// Whether the grant holds nothing. A zero-byte grant is legal — a read of
    /// zero bytes is a read of the end of a file.
    pub fn is_empty(&self) -> bool {
        self.bytes == 0
    }
}

impl Drop for Grant {
    fn drop(&mut self) {
        // The bytes go back to the budget. `fetch_sub` cannot underflow: the
        // counter holds at least this grant's bytes, because the grant took
        // them out of it.
        self.used.fetch_sub(self.bytes, Ordering::SeqCst);
    }
}

/// The **flight** account: how many files the transfer engines of one
/// window may hold in flight together across all hosts.
///
/// The memory account above is one engine's bytes; this one is the
/// **hosts' shared** number of files in flight. It is an account of the
/// same shape: a slot is taken out and comes back when the slot is
/// dropped — with the chunk's last write acknowledged, with the task
/// cancelled, with the engine itself ended — so an engine that forgets to
/// give one back does not leak the ceiling away.
///
/// The account is the answer to "*one shared concurrency budget*": every
/// engine the window starts holds the same `Arc<FlightBudget>`, and an
/// engine may not start a file the account refuses, whatever its own
/// controller wants. The per-host floor and ceiling of the flight
/// (`transfer.parallel_files`, `transfer.max_files`) stay the engine's
/// own; this only says when the hosts together have had enough.
#[derive(Debug, Clone)]
pub struct FlightBudget {
    ceiling: usize,
    used: Arc<AtomicUsize>,
}

/// The right to hold one file slot out of the budget.
///
/// The slot goes back when it is dropped, and that is the whole of the
/// rule: a file that finished, failed, was cancelled or was paused gives
/// its slot back on the round that moves it out of flight.
#[derive(Debug)]
pub struct FlightSlot {
    used: Arc<AtomicUsize>,
}

impl FlightBudget {
    /// A budget of `ceiling` files across all the engines that share it.
    pub fn new(ceiling: usize) -> Self {
        Self {
            ceiling: ceiling.max(1),
            used: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// The ceiling, in files.
    pub fn ceiling(&self) -> usize {
        self.ceiling
    }

    /// The files currently held.
    pub fn in_use(&self) -> usize {
        self.used.load(Ordering::SeqCst)
    }

    /// Takes one slot, or refuses: the ceiling is a **rule**, and the
    /// honest answer to a request that does not fit is `None`.
    pub fn try_take(&self) -> Option<FlightSlot> {
        let mut current = self.used.load(Ordering::SeqCst);
        loop {
            if current >= self.ceiling {
                return None;
            }
            match self.used.compare_exchange_weak(
                current,
                current + 1,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => {
                    return Some(FlightSlot {
                        used: Arc::clone(&self.used),
                    })
                }
                Err(actual) => current = actual,
            }
        }
    }
}

impl Default for FlightBudget {
    /// The schema's own ceiling, read through the shared defaults.
    fn default() -> Self {
        Self::new(
            emuterra_session::Settings::default()
                .int_or_default("transfer.global_max_files")
                .max(1) as usize,
        )
    }
}

impl Drop for FlightSlot {
    fn drop(&mut self) {
        // The slot was taken from this counter, so it holds at least one —
        // `fetch_sub` cannot underflow, and a swap-then-store could.
        self.used.fetch_sub(1, Ordering::SeqCst);
    }
}
