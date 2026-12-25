//! Bounded readiness waits for tests that send input to a real local shell.

use std::time::{Duration, Instant};

const SHELL_READY_TIMEOUT: Duration = Duration::from_secs(20);
const SHELL_READY_POLL: Duration = Duration::from_millis(20);

/// Wait until `ready` observes the shell's first prompt or output.
///
/// `ready` should pump the owning session or app before checking its terminal grid.
/// The timeout names the shell context so a startup failure is distinguishable from
/// a command-routing failure.
pub fn wait_for_shell_ready(context: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + SHELL_READY_TIMEOUT;
    while Instant::now() < deadline {
        if ready() {
            return;
        }
        std::thread::sleep(SHELL_READY_POLL);
    }

    panic!(
        "timed out after {} seconds waiting for the first prompt/output from {context}",
        SHELL_READY_TIMEOUT.as_secs()
    );
}
