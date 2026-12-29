//! How the engine's work per event grows with the queue.

use std::cell::Cell;
use std::time::{Duration, Instant};

use emuterra_session::Settings;

use crate::engine::VISITS;
use crate::fake::{FakeBackend, FakeClock};
use crate::{Backend, Engine, Event, FileTask};

/// Tasks looked up per event, on average, over a run of `files` files of
/// one chunk each.
fn visits_per_event(files: usize) -> u64 {
    let mut settings = Settings::default();
    settings
        .set("transfer.adaptive.enabled", "false")
        .expect("the key is in the schema");
    let mut engine = Engine::new(&settings);
    let mut backend = FakeBackend::new();
    let mut clock = FakeClock::new(Instant::now(), Duration::from_millis(1));
    for index in 0..files {
        let source = format!("/remote/{index}");
        backend = backend.with_file(source.clone(), vec![7; 100]);
        engine.enqueue(FileTask::new(source, format!("/local/{index}"), 100));
    }
    VISITS.with(|visits| visits.set(0));
    let mut events = 0u64;
    while !engine.is_idle() {
        let mut queue = vec![Event::Tick];
        while let Some(event) = queue.pop() {
            events += 1;
            for action in engine.handle(event, clock.advance()) {
                queue.extend(backend.perform(action, clock.now()));
            }
        }
    }
    VISITS.with(Cell::get) / events
}

#[test]
fn an_event_looks_at_each_task_a_bounded_number_of_times() {
    for files in [1_000, 2_000] {
        let per_event = visits_per_event(files);
        assert!(
            per_event <= 8 * files as u64,
            "{per_event} tasks looked up per event with {files} files"
        );
    }
}
