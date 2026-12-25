//! Turning *Use sudo* on or off while a transfer runs: the running worker keeps its
//! channel, the window says which account the **next** transfer uses, and once the
//! queue is idle the next transfer gets the new channel.
//!
//! The decision is `queue_worker::channel_switch`, the sentence is
//! `queue_worker::sudo_switch_note`, and the window's `start_queue_worker_on`
//! calls both. The transfer over a real sudo channel is covered by
//! `queue_worker.rs` (`a_queued_upload_through_sudo_writes_a_root_owned_folder`).

use emuterra_ui::queue_worker::{channel_switch, sudo_switch_note, ChannelSwitch};

#[test]
fn a_busy_queue_keeps_its_channel_and_the_switch_waits_for_the_next_transfer() {
    // sudo turned ON while a plain-channel transfer runs.
    assert_eq!(channel_switch(false, true, false), ChannelSwitch::Wait);
    // sudo turned OFF while a sudo transfer runs.
    assert_eq!(channel_switch(true, false, false), ChannelSwitch::Wait);
}

#[test]
fn the_waiting_switch_says_which_account_the_next_transfer_uses() {
    assert_eq!(
        sudo_switch_note(true),
        "sudo applies to the next transfer: the queue is still running"
    );
    assert_eq!(
        sudo_switch_note(false),
        "Your own account applies to the next transfer: the queue is still running"
    );
}

#[test]
fn the_next_transfer_after_the_queue_is_idle_gets_the_new_channel() {
    // Idle: the worker is replaced by one of the right kind, so the next
    // queued transfer rides sudo (or the plain channel again).
    assert_eq!(channel_switch(false, true, true), ChannelSwitch::Replace);
    assert_eq!(channel_switch(true, false, true), ChannelSwitch::Replace);
}

#[test]
fn a_worker_on_the_right_channel_is_left_alone_busy_or_idle() {
    for idle in [false, true] {
        assert_eq!(channel_switch(true, true, idle), ChannelSwitch::Keep);
        assert_eq!(channel_switch(false, false, idle), ChannelSwitch::Keep);
    }
}
