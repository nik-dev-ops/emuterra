//! **The first prompt**, over a real SSH connection — the measurement behind
//! `docs/budgets.md`'s `cli_ssh_first_prompt_lan` and `cli_ssh_first_prompt_wan`.
//!
//! ## What it measures
//!
//! The time from *"the client starts to open a session"* to *"the first byte of
//! the remote shell's output arrives"*.
//!
//! ## Why it is an **example** and not the LAN row's program
//!
//! The row's own wording is "`emt ssh <host>` → first prompt". This example
//! is what the **WAN** row still needs: a WAN number is a delay added with `tc
//! netem` inside a network namespace of its own, and the only server in that
//! namespace is this fixture — a real host on the LAN is not there.
//!
//! So the number is taken over **the product's own SSH path**
//! (`emuterra_sshcore::connect` — the same call the window's connect makes)
//! against the fixture server of `emuterra-sshcore`, and the WAN row says so.
//!
//! ## What it is measured over
//!
//! A real SSH connection on `127.0.0.1`: the key exchange, the
//! authentication with a key this process made, the PTY, the shell and the
//! bytes the server sends. The **first prompt** is not a guess — it is the
//! greeting the fixture writes after it accepted the shell request.
//!
//! ## The WAN variant
//!
//! `ci/measure.py` runs this program **inside a network namespace** whose
//! `lo` carries a `tc netem` delay. The delay is on the namespace's own
//! loopback, so the machine's traffic is not touched — a netem on the real
//! `lo` would slow down every other process on the machine.

use std::time::Instant;

#[path = "../benches/common/mod.rs"]
mod common;

use common::Fixture;

fn main() -> std::process::ExitCode {
    let fixture = Fixture::start("first-prompt");

    let started = Instant::now();
    let mut handshake_ms = 0.0_f64;
    let mut first_prompt_ms = 0.0_f64;
    let mut greeting = String::new();

    fixture.runtime.block_on(async {
        let connection = fixture.connect().await;
        handshake_ms = started.elapsed().as_secs_f64() * 1000.0;

        let channel = connection
            .open_session()
            .await
            .expect("the session channel");
        channel
            .request_pty(&emuterra_sshcore::PtyRequest::new(
                "xterm-256color",
                emuterra_sshcore::WindowSize::new(80, 24),
            ))
            .await
            .expect("the PTY request");
        channel.shell().await.expect("the shell request");

        // The **first bytes** of the remote side: the greeting the fixture
        // writes when it accepts the shell.
        let mut stream = channel.into_streams();
        let mut buffer = [0u8; 512];
        let mut seen = Vec::new();
        while seen.is_empty() {
            let read = tokio::io::AsyncReadExt::read(&mut stream, &mut buffer)
                .await
                .expect("the first bytes of the shell");
            if read == 0 {
                break;
            }
            seen.extend_from_slice(&buffer[..read]);
        }
        first_prompt_ms = started.elapsed().as_secs_f64() * 1000.0;
        greeting = String::from_utf8_lossy(&seen).to_string();

        // The connection is dropped here: the session ends with the program.
        drop(connection);
    });

    // The two lines a script reads. The greeting is printed too, so a reader
    // can see that the bytes that arrived are the ones the fixture sends.
    println!("handshake_ms {handshake_ms:.3}");
    println!("first_prompt_ms {first_prompt_ms:.3}");
    println!("greeting {}", greeting.trim_end());
    std::process::ExitCode::SUCCESS
}
