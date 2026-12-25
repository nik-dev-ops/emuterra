//! Measures a 16 MiB copy through the product's `SftpBackend` and transfer
//! engine against the in-process SFTP server.

use criterion::{criterion_group, criterion_main, Criterion, Throughput};
use emuterra_session::Settings;
use emuterra_sshfs::backend::{SftpBackend, TransferSpec};
use emuterra_sshfs::test_server::{Faults, TestServer};
use emuterra_sshfs::RemotePath;
use emuterra_transfer::{Action, Backend, Engine, Event, FileTask, Side};
use std::collections::VecDeque;
use std::fs;
use std::time::{Duration, Instant};
use tempfile::TempDir;

const TARGET_BYTES: usize = 16 * 1024 * 1024;
const CHANNEL_BYTES: usize = 256 * 1024;

fn drive(engine: &mut Engine, backend: &mut SftpBackend<tokio::io::DuplexStream>) {
    let mut pending = VecDeque::<Action>::new();
    let mut now = Instant::now();
    loop {
        if pending.is_empty() {
            pending.extend(engine.handle(Event::Tick, now));
            if pending.is_empty() && engine.is_idle() {
                break;
            }
        }
        if let Some(action) = pending.pop_front() {
            let events = backend.perform(action, now);
            now += Duration::from_millis(1);
            for event in events {
                pending.extend(engine.handle(event, now));
            }
        } else if !engine.is_idle() {
            now += Duration::from_millis(50);
        }
    }
}

fn sftp_backend_copy_16mb(c: &mut Criterion) {
    let directory = TempDir::new().expect("the benchmark directory");
    let source = directory.path().join("source.bin");
    let local = vec![0x5a; TARGET_BYTES];
    fs::write(&source, &local).expect("the local source file");
    let served = directory.path().join("served");
    fs::create_dir_all(served.join("srv")).expect("the server directory");

    let mut settings = Settings::default();
    settings
        .set("transfer.chunk_size_kb", "4096")
        .expect("the key is in the schema");
    for (environment, key) in [
        ("EMUTERRA_BENCH_PIPELINE_DEPTH", "transfer.pipeline_depth"),
        ("EMUTERRA_BENCH_REQUEST_KB", "transfer.request_kb"),
        (
            "EMUTERRA_BENCH_CHUNKS_PER_FILE",
            "transfer.max_chunks_per_file",
        ),
    ] {
        if let Ok(value) = std::env::var(environment) {
            settings
                .set(key, &value)
                .expect("the setting is in the schema");
        }
    }
    let mut backend = SftpBackend::new(&settings).expect("the backend runtime");
    let (client_side, server_side) = tokio::io::duplex(CHANNEL_BYTES);
    let server = TestServer::new(&served, Faults::default());
    backend.runtime().spawn(server.serve(server_side));
    backend
        .add_channel(client_side)
        .expect("the SFTP handshake");

    let mut engine = Engine::new(&settings);
    let path = RemotePath::from_text("/srv/copy-16mb.bin");
    let mut group = c.benchmark_group("sftp_backend_copy_16mb");
    group.throughput(Throughput::Bytes(TARGET_BYTES as u64));
    group.sample_size(10);
    group.measurement_time(Duration::from_secs(10));
    group.bench_function("product_backend", |b| {
        b.iter(|| {
            let id = engine.enqueue(
                FileTask::new(
                    source.display().to_string(),
                    path.to_string(),
                    TARGET_BYTES as u64,
                )
                .with_sides(Side::Local, Side::Remote),
            );
            backend.register(
                id,
                TransferSpec::upload(&source, path.clone(), TARGET_BYTES as u64, 0),
            );
            drive(&mut engine, &mut backend);
            let state = engine.task(id).expect("the transfer").state;
            assert!(
                matches!(state, emuterra_transfer::FileState::Done { .. }),
                "the transfer ended as {state:?}"
            );
            std::hint::black_box(TARGET_BYTES);
        });
    });
    group.finish();
}

criterion_group!(benches, sftp_backend_copy_16mb);
criterion_main!(benches);
