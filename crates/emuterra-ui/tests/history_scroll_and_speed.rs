//! Shift+PageUp history scrolling and the transfer speed window.

use emuterra_termcore::{Key, KeyCode};
use emuterra_ui::app::{scroll_history_key, Action};
use emuterra_ui::transfer_queue::windowed_speed;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

fn key(code: KeyCode, shift: bool, ctrl: bool) -> Key {
    Key {
        code,
        shift,
        ctrl,
        alt: false,
    }
}

/// `Shift+PageUp`, `Shift+PageDown` and `Shift+Home` scroll the history and are
/// never sent to the shell as `2~`; the same keys without Shift are the shell's.
#[test]
fn shift_page_keys_scroll_the_history() {
    assert_eq!(
        scroll_history_key(&key(KeyCode::PageUp, true, false)),
        Some(-1)
    );
    assert_eq!(
        scroll_history_key(&key(KeyCode::PageDown, true, false)),
        Some(1)
    );
    assert_eq!(
        scroll_history_key(&key(KeyCode::Home, true, false)),
        Some(0)
    );
    assert_eq!(
        scroll_history_key(&key(KeyCode::PageUp, false, false)),
        None
    );
    assert_eq!(scroll_history_key(&key(KeyCode::PageUp, true, true)), None);
    assert_eq!(scroll_history_key(&key(KeyCode::Home, false, false)), None);
    let _ = Action::ScrollHistory(0);
}

/// The speed is the bytes that moved in the window, and not the total over the
/// time since the page opened: 1 GiB in 12 s reads ~85 MiB/s however long the
/// page was open before.
#[test]
fn speed_is_a_sliding_window_of_the_bytes_that_moved() {
    let now = Instant::now();
    let mib = 1024 * 1024u64;
    let mut samples: VecDeque<(Instant, u64)> = VecDeque::new();
    samples.push_back((now - Duration::from_secs(4), 0));
    samples.push_back((now, 400 * mib));
    assert_eq!(windowed_speed(&samples, now), 100 * mib);
    // Nothing moved for a long time: no speed.
    let later = now + Duration::from_secs(30);
    assert_eq!(windowed_speed(&samples, later), 0);
    assert_eq!(windowed_speed(&VecDeque::new(), now), 0);
}
