use emuterra_ui::reconnect::{backoff_ms, ReconnectState};
use emuterra_ui::session::Session;
use emuterra_ui::transport::{Transport, TransportExit};
use std::collections::VecDeque;
use std::io;

struct FakeTransport {
    bytes: VecDeque<u8>,
    closed: bool,
}

impl Transport for FakeTransport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.bytes.is_empty() {
            let count = buf.len().min(self.bytes.len());
            for byte in &mut buf[..count] {
                *byte = self
                    .bytes
                    .pop_front()
                    .expect("count came from queue length");
            }
            return Ok(count);
        }
        if self.closed {
            Err(io::Error::new(
                io::ErrorKind::ConnectionReset,
                "fake transport dropped",
            ))
        } else {
            Err(io::ErrorKind::WouldBlock.into())
        }
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Ok(bytes.len())
    }

    fn resize(&mut self, _: u16, _: u16) -> io::Result<()> {
        Ok(())
    }

    fn child_status(&mut self) -> io::Result<Option<TransportExit>> {
        Ok(None)
    }

    fn fault(&mut self) -> Option<String> {
        None
    }

    fn is_remote(&self) -> bool {
        true
    }
}

#[test]
fn reconnect_backoff_starts_at_base_then_doubles_to_the_cap() {
    assert_eq!(backoff_ms(500, 8_000, 0), 500);
    assert_eq!(backoff_ms(500, 8_000, 1), 1_000);
    assert_eq!(backoff_ms(500, 8_000, 4), 8_000);
    assert_eq!(backoff_ms(500, 8_000, 20), 8_000);
}

#[test]
fn reconnect_backoff_handles_invalid_or_zero_bounds_without_overflow() {
    assert_eq!(backoff_ms(0, 0, 10), 0);
    assert_eq!(backoff_ms(5_000, 100, 0), 100);
    assert_eq!(backoff_ms(u64::MAX, u64::MAX, 63), u64::MAX);
}

#[test]
fn reconnect_state_schedules_the_first_retry_and_grows_after_a_failure() {
    let now = std::time::Instant::now();
    let mut state = ReconnectState::disconnected("link lost".to_string(), now, 500, 8_000);
    assert_eq!(state.retry_at, now + std::time::Duration::from_millis(500));

    state.failed("connection refused".to_string(), now, 500, 8_000);
    assert_eq!(state.reason, "connection refused");
    assert_eq!(state.attempt, 1);
    assert!(!state.in_flight);
    assert_eq!(
        state.retry_at,
        now + std::time::Duration::from_millis(1_000)
    );
}

#[test]
fn a_dropped_transport_can_be_replaced_without_losing_terminal_output() {
    let mut session = Session::from_transport(
        Box::new(FakeTransport {
            bytes: VecDeque::new(),
            closed: true,
        }),
        40,
        8,
    );
    session.terminal_mut().advance(b"last output");
    session.pump().expect("the fake transport closes cleanly");
    assert!(session.is_eof());
    assert_eq!(session.eof_reason(), Some("fake transport dropped"));

    let replacement = Session::from_transport(
        Box::new(FakeTransport {
            bytes: VecDeque::new(),
            closed: false,
        }),
        20,
        4,
    );
    session
        .replace_connection(replacement)
        .expect("the replacement channel accepts the existing grid size");

    assert!(!session.is_eof());
    let visible = (0..session.terminal().grid().rows())
        .map(|row| session.terminal().grid().viewport_row_text(row))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(visible.contains("last output"), "{visible}");
}
