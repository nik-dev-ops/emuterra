//! The **maintenance poll** the window owes its submitted frames, measured on a
//! device with no window in sight.
//!
//! ## What this proves, and what the age row proves
//!
//! This file proves the mechanism the fix rests on, and it is provable here
//! rather than in a window: **`wgpu::PollType::Poll` alone** — never a `Wait`,
//! never a deadline — drives a hundred submitted frames to the point where the
//! device reports its queue empty. That is the sentence the cadence in
//! [`emuterra_termgpu::device::DevicePoll`] buys, and the cadence's own rules
//! (once a second, once at the end of a burst, never for nothing) are arithmetic
//! tested beside the type in `src/device.rs`.
//!
//! ## The second claim, and why it is in the same file
//!
//! The poll is **rare** because it is not free: a poll every frame measured
//! **+7.3 %** of the window's CPU and was reverted. One call's own cost is what
//! that number is made of, so it is measured here too, against a wall clock with
//! a deliberately generous bound. This is not a benchmark of the driver — it is
//! the claim that the call answers instead of waiting, which is the difference
//! between a poll and a stall in the middle of a frame.
//!
//! ## Why it is allowed to say "no device" out loud
//!
//! A machine with no GPU adapter has no device to poll. This is a device test, so
//! it names that and passes rather than failing a CPU-only box for being one —
//! the same way the rest of this group does. The idle row it explains is measured
//! on a machine that has one, and `docs/budgets.md` says which.

use emuterra_termgpu::device::{adapter_and_device, poll_maintenance, PowerPreference};

/// The device, or `None` with the reason on stderr.
///
/// ## Why the lane wait is bounded here and not left at its default
///
/// `adapter_and_device` takes the machine-wide GPU device lane, and that lane's own
/// default wait is **one hour** — the right number for a CI lane and the wrong one
/// for a test run on a shared machine, where another runner legitimately holds it. An
/// hour in that queue looks, from outside, exactly like the fault this file exists
/// to rule out: a process blocked on the device. Found the hard way: this test sat
/// 34 minutes in the lane queue with 21 s of CPU, blocked and not working. So the
/// wait is cut to ninety seconds and a busy lane is reported as what it is — **not
/// measured now**, out loud — instead of being pretended past or waited out.
fn device() -> Option<(wgpu::Instance, wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
    std::env::set_var("EMUTERRA_DEVICE_LOCK_TIMEOUT_S", "90");
    match adapter_and_device(PowerPreference::LowPower) {
        Ok(got) => Some(got),
        Err(e) => {
            eprintln!("not measured now: {e}");
            None
        }
    }
}

/// Frames to submit before asking the poll to finish them.
///
/// A **hundred**, because one frame is a race: the work a test just submitted may
/// be finished before the first poll looks, and asserting "the poll still had
/// something to do" would then be an assertion about the machine's scheduler and
/// not about `Poll`. A hundred of them cannot all be gone by the first call.
const FRAMES: usize = 100;

/// One frame's worth of submitted work: a buffer the encoder writes and the test
/// then drops.
///
/// That is the shape of a drawn frame — the renderer's per-frame instance buffers
/// and its `queue.submit` — without a surface, a font atlas or a compositor being
/// part of the claim. **The source buffer is dropped before the poll**: whether
/// the device still holds it is exactly the question, and keeping it alive would
/// test nothing.
fn submit_a_frame(device: &wgpu::Device, queue: &wgpu::Queue, dst: &wgpu::Buffer) {
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("device_poll frame"),
        size: 64 * 1024,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("device_poll frame"),
    });
    // Two buffers, not one: a copy whose source and destination are the same
    // buffer is a **validation error** (wgpu refuses it: "Source and destination
    // cannot be the same buffer"), and a test that poisoned the device would
    // report the poison and not the poll.
    encoder.copy_buffer_to_buffer(&buffer, 0, dst, 0, 64);
    queue.submit([encoder.finish()]);
    drop(buffer);
}

/// A bounded run of cheap polls, and how many it took to drain the queue.
///
/// The bound is the failure: a device that never reports an empty queue under
/// `PollType::Poll` is a device where the non-blocking poll does not make
/// progress, which is the premise the fix stands on. Five seconds of polls is
/// minutes of patience for a terminal's handful of submissions.
fn drain(device: &wgpu::Device) -> Option<usize> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut call = 0;
    while std::time::Instant::now() < deadline {
        call += 1;
        if poll_maintenance(device) {
            return Some(call);
        }
    }
    None
}

#[test]
fn a_cheap_poll_finishes_what_a_hundred_frames_submitted() {
    let Some((_instance, _adapter, device, queue)) = device() else {
        return;
    };
    let dst = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("device_poll destination"),
        size: 64 * 1024,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });

    // Nothing is outstanding, so the cheap poll is allowed to say "drained" — and
    // that it can say it at all is what makes the verdict below a reading and not
    // a guess. The `DevicePoll` cadence leans on the same fact: nothing
    // outstanding is nothing to poll.
    assert!(
        poll_maintenance(&device),
        "a device with nothing submitted did not report its queue empty"
    );

    for _ in 0..FRAMES {
        submit_a_frame(&device, &queue, &dst);
    }

    // **Only** the cheap poll: no `Wait`, no `wait_indefinitely`, no deadline.
    let drained = drain(&device);
    assert!(
        drained.is_some(),
        "{FRAMES} submitted frames never reached an empty queue through \
         `PollType::Poll` alone within the five seconds the test allows, so the \
         cheap poll does not release them"
    );

    // And the answer is stable: once drained, the device keeps saying drained
    // while nothing new is submitted. A window that draws nothing therefore has
    // nothing to poll, which is the rule that keeps this fix out of
    // `gui_idle_cpu_0_sessions`.
    assert!(poll_maintenance(&device));
    assert!(poll_maintenance(&device));
}

#[test]
fn the_poll_answers_instead_of_waiting() {
    let Some((_instance, _adapter, device, queue)) = device() else {
        return;
    };
    let dst = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("device_poll destination"),
        size: 64 * 1024,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    for _ in 0..FRAMES {
        submit_a_frame(&device, &queue, &dst);
    }
    // One call, work in flight, and a bound three orders of magnitude above what
    // this machine answers. A `Wait` would blow past it; so would any driver
    // that treats a poll as a stall, and on such a machine the once-a-second
    // cadence is the least of the window's problems — which is the sentence this
    // test exists to make loud rather than to hide.
    let started = std::time::Instant::now();
    let _ = poll_maintenance(&device);
    let elapsed = started.elapsed();
    assert!(
        elapsed < std::time::Duration::from_millis(250),
        "one non-blocking poll took {elapsed:?} with work in flight — that is a wait, \
         not a poll, and the +7.3 % of the per-frame attempt is the price of it"
    );
}
