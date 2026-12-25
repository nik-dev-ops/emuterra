//! The design's `sftp_list_10k_files`: **ten thousand names listed in under
//! 200 ms**. **Ten thousand names listed in under 200 ms**.
//!
//! ## What it measures
//!
//! The **listing** of a directory that holds ten thousand files, over a real
//! SSH connection on the loopback: the `OPENDIR`, the `READDIR` batches and
//! the `CLOSE`, through the packets, with the fixture's server on the other
//! end of a socket.
//!
//!
//! ## The setup is outside the measurement
//!
//! The ten thousand files are written **before** the timed function and the
//! connection is opened **before** it, so what is timed is the listing and not
//! the writing of the files. The assertion after the measurement is the check
//! that the listing is really of ten thousand names: a benchmark that listed
//! three files would be a thousand times faster and would mean nothing.

mod common;

use criterion::{criterion_group, criterion_main, Criterion};
use emuterra_sshfs::RemotePath;

/// The number the plan and `docs/budgets.md` name.
const FILES: usize = 10_000;

/// The path the served directory is at on the server.
const ROOT: &str = "/";

fn sftp_list_10k_files(c: &mut Criterion) {
    let loopback = common::Loopback::start("list-10k", FILES);
    let session = loopback.session();
    let client = &session.client;
    let path = RemotePath::from_text(ROOT);

    // The listing is taken **once** before the measurement, and its size is
    // checked: the benchmark must measure a listing of ten thousand names,
    // and a server that answered with three would make the number a lie.
    let listed = loopback
        .runtime
        .block_on(async { client.listdir(&path).await.expect("the listing") });
    assert_eq!(
        listed.len(),
        FILES,
        "the listing must hold every file: a benchmark over {} names would be a \
         different measurement",
        listed.len()
    );

    let mut group = c.benchmark_group("sftp_list_10k_files");
    group.bench_function("sftp_list_10k_files", |b| {
        b.iter(|| {
            let entries = loopback
                .runtime
                .block_on(async { client.listdir(&path).await.expect("the listing") });
            // The count is asserted inside the measured region, so a listing
            // that silently came back short cannot be reported as a fast one.
            assert_eq!(entries.len(), FILES);
            std::hint::black_box(entries.len());
        });
    });
    group.finish();
}

criterion_group!(benches, sftp_list_10k_files);
criterion_main!(benches);
