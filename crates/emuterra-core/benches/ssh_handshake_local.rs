//! **An SSH handshake in under 80 ms**.
//!
//! ## What it measures
//!
//! The **handshake**: the TCP connect, the key exchange and the
//! authentication — everything that happens before a shell is asked for. The
//! channel, the PTY and the shell are **not** in it, because they are the
//! *first prompt* row's subject and not this one's.
//!
//! ## What it is measured over
//!
//! A **real SSH connection on the loopback**: the fixture server of
//! `emuterra-sshcore` (the same one the tests use) and the product's own
//! client (`emuterra_sshcore::connect`). A benchmark over an in-memory pipe
//! would measure the codec and not the protocol, and the row's name says
//! *local*, which is a network.
//!
//! The keys are made by this process and exist only while it runs: no host, no
//! `~/.ssh`, no network beyond `127.0.0.1`, and no key that is anybody's.
//!
//! ## What the row was before this file
//!
//! `-` — unmeasured.

use criterion::{criterion_group, criterion_main, Criterion};

mod common;

use common::Fixture;

fn ssh_handshake_local(c: &mut Criterion) {
    // The server is raised **once**, outside the measured region: the row is
    // about the handshake and not about the server's start-up.
    let fixture = Fixture::start("ssh-handshake-bench");

    let mut group = c.benchmark_group("ssh_handshake_local");
    group.bench_function("ssh_handshake_local", |b| {
        b.iter(|| {
            let connection = fixture.runtime.block_on(fixture.connect());
            // The connection is dropped at the end of the iteration, so the
            // next one opens a **new** session: a benchmark that reused one
            // connection would measure the second handshake of a session that
            // was already open.
            drop(connection);
        });
    });
    group.finish();
}

criterion_group!(benches, ssh_handshake_local);
criterion_main!(benches);
