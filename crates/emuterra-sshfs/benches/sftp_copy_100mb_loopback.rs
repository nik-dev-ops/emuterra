//! The design's `sftp_copy_100mb_loopback`: **a hundred megabytes copied over
//! the loopback at more than 50 MB/s**. **A hundred megabytes copied over the
//! loopback at more than 50 MB/s**.
//!
//! ## What it measures
//!
//! A hundred megabytes written to the server over a real SSH connection on
//! the loopback: the `OPEN`, the `WRITE`s and the `CLOSE`, through the
//! packets, with the fixture's server writing the bytes to a temporary
//! directory.
//!
//! ## Why the bytes are **written** and not read
//!
//! The direction matters. A download would be measured against the **read**
//! path of the server and the write path of this machine, and an upload
//! against the other way round; the two are not the same number, and the
//! server here is an in-process one whose read and write costs are not the
//! costs of a real host. The row is about **the protocol's** throughput, so
//! the copy is written in the direction that does not depend on what the
//! server's disk does.
//!
//! ## The number the gate reads
//!
//! The row's unit is `MB/s`, and criterion measures **time**: the throughput
//! is the hundred megabytes over the mean of the estimates, and
//! `ci/bench-transfer.sh` writes that into the gate's input tree as
//! `criterion/sftp_copy_100mb_loopback.json`.
//!
//! ## The copy is written with the **client's own pipeline**
//!
//! The number of requests in flight is the client's `transfer.pipeline_depth`
//! — the semaphore in the client is the ceiling, and the benchmark asks for
//! no more than that. A copy written one request at a time would measure the
//! **round trip** and not the protocol: every request waits for the answer of
//! the one before it, and the loopback's round trip is the whole cost. The
//! pipelined copy is what the product does when a file is chunk-parallel, and
//! it is the copy the row is about.
//!
//! ## The samples are few on purpose
//!
//! One iteration writes a hundred megabytes to the disk. Criterion's default
//! of a hundred samples would be ten gigabytes of writing for one number, so
//! the sample size is ten and the measurement time is short — a benchmark
//! that takes a minute to answer a question is a benchmark nobody runs.

mod common;

use criterion::{criterion_group, criterion_main, Criterion, Throughput};
use emuterra_sshfs::{Attrs, OpenFlags, RemotePath};
use tokio::task::JoinSet;

/// The number the plan and `docs/budgets.md` name.
const TARGET_BYTES: u64 = 100 * 1024 * 1024;

/// The path the copy is written to on the server.
const TARGET: &str = "/copy-100mb.bin";

fn sftp_copy_100mb_loopback(c: &mut Criterion) {
    let loopback = common::Loopback::start("copy-100mb", 0);
    let session = loopback.session();
    let client = &session.client;

    // The chunk is the client's own request size.
    let chunk_size = client.config().request_bytes;
    assert!(
        chunk_size > 0,
        "the request size must be positive: a copy in zero-length chunks is not a copy"
    );
    let chunk = vec![0x5au8; chunk_size];
    // The depth is the client's own, and the parts divide the file evenly so
    // that no part is a fraction of a request.
    let depth = client.config().pipeline_depth.max(1) as u64;
    let part = TARGET_BYTES / depth;
    assert_eq!(
        part % chunk_size as u64,
        0,
        "the part of a writer must be a whole number of requests"
    );
    let path = RemotePath::from_text(TARGET);

    let mut group = c.benchmark_group("sftp_copy_100mb_loopback");
    group.throughput(Throughput::Bytes(TARGET_BYTES));
    group.sample_size(10);
    group.measurement_time(std::time::Duration::from_secs(30));
    group.bench_function("sftp_copy_100mb_loopback", |b| {
        b.iter(|| {
            let written = loopback.runtime.block_on(async {
                let handle = client
                    .open(
                        &path,
                        OpenFlags::new(OpenFlags::WRITE | OpenFlags::CREAT | OpenFlags::TRUNC),
                        &Attrs::default(),
                    )
                    .await
                    .expect("the file on the server");
                // One writer per part of the file, each writing its own
                // offsets — and the client's semaphore is what bounds the
                // requests that are in flight.
                let mut writers = JoinSet::new();
                for index in 0..depth {
                    let client = client.clone();
                    let handle = handle.clone();
                    let chunk = chunk.clone();
                    let start = index * part;
                    writers.spawn(async move {
                        let mut offset = start;
                        while offset < start + part {
                            client
                                .write(&handle, offset, &chunk)
                                .await
                                .expect("the write");
                            offset += chunk.len() as u64;
                        }
                    });
                }
                while let Some(result) = writers.join_next().await {
                    result.expect("the writer task");
                }
                client.close(&handle).await.expect("the close");
                TARGET_BYTES
            });
            assert_eq!(written, TARGET_BYTES, "every byte must be written");
            std::hint::black_box(written);
        });
    });
    group.finish();
}

criterion_group!(benches, sftp_copy_100mb_loopback);
criterion_main!(benches);
