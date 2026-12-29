//! The stop flags of the tasks whose chunk is being moved.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use emuterra_transfer::TaskId;

/// Stops the chunk a task is moving, from any thread.
///
/// The engine decides what a pause or a cancel means; a chunk that is already
/// with a channel does not ask it. Its flag is read before every request, so
/// that nothing more is sent once the person has pressed.
#[derive(Clone, Debug, Default)]
pub struct TransferStops(Arc<Mutex<BTreeMap<u64, Arc<AtomicBool>>>>);

impl TransferStops {
    fn flags(&self) -> MutexGuard<'_, BTreeMap<u64, Arc<AtomicBool>>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Stops the chunks of `task`.
    pub fn stop(&self, task: TaskId) {
        self.flag(task).store(true, Ordering::SeqCst);
    }

    /// Stops the chunks of every task that has moved one.
    pub fn stop_all(&self) {
        for flag in self.flags().values() {
            flag.store(true, Ordering::SeqCst);
        }
    }

    /// The flag the next action of `task` is given.
    pub(super) fn flag(&self, task: TaskId) -> Arc<AtomicBool> {
        Arc::clone(self.flags().entry(task.0).or_default())
    }

    /// Lets `task` move again. An action that was stopped keeps its own flag
    /// and stays stopped.
    pub(super) fn reset(&self, task: TaskId) {
        self.flags().remove(&task.0);
    }
}
