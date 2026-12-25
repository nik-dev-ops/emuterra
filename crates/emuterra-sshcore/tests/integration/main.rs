// Grouped integration tests; source files stay in tests/ to preserve fixture paths.
#[path = "../support/mod.rs"]
mod support;
#[allow(
    dead_code,
    reason = "the `test-server` real-host consumers are disabled on Windows; only the legacy-sshd \
              fixture path of this module reaches the Windows build"
)]
#[path = "../support/test_server.rs"]
mod test_server;

#[path = "../agent_forward.rs"]
mod agent_forward;
#[path = "../channel_stream_drop.rs"]
mod channel_stream_drop;
#[path = "../driver_stop_flood.rs"]
mod driver_stop_flood;
#[path = "../forward.rs"]
mod forward;
#[path = "../kbdint.rs"]
mod kbdint;
#[path = "../keygen_names.rs"]
mod keygen_names;
#[path = "../legacy_real.rs"]
mod legacy_real;
#[path = "../panic_isolation.rs"]
mod panic_isolation;
#[path = "../passphrase.rs"]
mod passphrase;
#[path = "../real_host.rs"]
mod real_host;
#[path = "../sync_bridge.rs"]
mod sync_bridge;
