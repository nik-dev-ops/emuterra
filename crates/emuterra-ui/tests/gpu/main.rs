// GPU adapter tests; ci/test.sh recognizes the marker and serializes this binary.
//
// adapter_and_device is the test-only device acquisition boundary.
use std::sync::{Mutex, MutexGuard};

static GPU_TEST_LOCK: Mutex<()> = Mutex::new(());

pub(crate) fn lock_gpu_test() -> MutexGuard<'static, ()> {
    GPU_TEST_LOCK
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
}

/// Wait for a readback map callback while keeping every poll nonblocking.
pub(crate) fn wait_for_map(
    device: &wgpu::Device,
    slice: &wgpu::BufferSlice<'_>,
    description: &str,
) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result.map_err(|error| error.to_string()));
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match rx.try_recv() {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(error)) => return Err(format!("{description}: {error}")),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                return Err(format!("{description}: map callback channel closed"));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        let _ = device.poll(wgpu::PollType::Poll);
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            return Err(format!("{description}: map timed out after five seconds"));
        }
        match rx.recv_timeout(remaining.min(std::time::Duration::from_millis(50))) {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(error)) => return Err(format!("{description}: {error}")),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err(format!("{description}: map callback channel closed"));
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

#[path = "../inline_images.rs"]
mod inline_images;
#[path = "../kitty_crop.rs"]
mod kitty_crop;
#[path = "../live_shell.rs"]
mod live_shell;
#[path = "../syntax_pixels.rs"]
mod syntax_pixels;
