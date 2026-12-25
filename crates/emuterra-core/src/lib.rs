//! The GUI-free application layer: connect orchestration, the session model, the
//! tree rows, the scheduler and the IPC server — and **no** window and **no** GPU.

pub mod bookmarks_auth;
pub mod chain;
pub mod connect;
/// The **copy** and the **paste** of a file pane: the clipboard's format, the
/// rule that decides where a copied entry lands, and the rule that refuses a
/// name which may not become a path component.
///
/// It is here because the **window** and the **command line** must answer the
/// same question the same way, and because a name that comes from a server or
/// from a clipboard is **data** and never a command.
pub mod copy;
/// The **crash file** and the **telemetry position**: a panic hook that writes
/// a report a person can send, and the rules that keep the person's directory
/// and the names of their hosts out of it.
pub mod crash;
/// The export's **cryptography**: the native format's envelope and
/// mRemoteNG's field cipher.
///
/// The **model** — the bookmarks, the folder tree, the seven formats — is in
/// `emuterra-session::exporters`; the sealing is here, because an AEAD and a
/// KDF in the settings crate would put them into every consumer's closure.
/// The **edit of a remote file**: the private copy, the external editor, the
/// conflict check and the double click's action.
pub mod edit;
pub mod export;
/// The **forwards** a session runs — the config's `LocalForward`,
/// `RemoteForward` and `DynamicForward` and the command line's `-L`, `-R` and
/// `-D`.
///
/// It is here because the tunnels runtime is below the core and the **door**
/// the person comes through is the core's business: the resolution reads the
/// config's directives, the command line reads the flags, and the two are
/// **one rule** with one parser.
pub mod forwards;
pub mod host_details;
pub mod host_key;
/// The design's keyboard-interactive: the question, the answer and the
/// responder over the credential store.
pub mod kbdint;
pub mod key_scope;
/// Writing a key pair to disk: where the files go, what may not be
/// overwritten, and the `0600` the private key is published with.
pub mod keygen_file;
pub mod known_hosts;
pub mod known_hosts_fetch;
/// The **log file** — the subscriber that writes it.
pub mod logging;
/// The **sealed startup macro**: a macro sealed under the installation key,
/// so that a bookmark may carry it and the file the bookmark lives in may be
/// read without the macro being readable in it.
pub mod macro_seal;
/// The **mode** of a file: the octal and the symbolic forms of `chmod`, in
/// **one** place — the command line and the window's permission editor call
/// the same function.
pub mod mode;
/// The **SSH runner** of a parallel run: one runtime, no prompt, one task
/// per host.
pub mod parallel;
/// The design's passphrase: the question, the answer and the source over
/// the credential store — keyed by the key's **fingerprint**.
pub mod passphrase;
pub mod password;
/// **Remote authorized keys**: view, add and remove the public keys a server
/// account accepts, for a host or a folder, without ever touching a line that
/// was not picked and without locking anyone out.
pub mod remote_keys;
pub mod rotate;
/// The SFTP browser's transport: the channel, the pool of channels and the pool
/// of extra transports.
pub mod scp;
pub mod sftp;
pub mod sftp_sudo;
/// The **sweep** of the abandoned part files: the one place the window and
/// the command line share, so that both open the journal and sweep it the
/// same way.
pub mod sweep;
/// The **folder comparison** and the **sync**: two trees, one comparison
/// (the transfer crate's) and one plan.
pub mod sync;
/// The **target** of a connect and the one way to open a session: the
/// target, the resolver, the provider and [`target::open_target`].
pub mod target;
/// The **transfer runner**: the engine and the SFTP backend, driven
/// together — the loop, the journal and the verification.
pub mod transfer;
/// The **tunnel runtime**: the reconnect rule, the autostart and the
/// `exit_on_failure` event, over the pure state machine and the running
/// forwards.
pub mod tunnel_runtime;
/// The **tunnels' SSH side**: one connection per host, shared by that host's
/// tunnels, and the two doors the forwards open their channels through.
pub mod tunnels;
/// The **X11 display** — what `ssh.x11_forwarding` asks for, and what the
/// program does about it.
pub mod x11;

pub use chain::{chain_names, validate_chain, ChainError, HopProvider};
pub use connect::{
    connect, connect_by_alias, connect_chain, connect_chain_command,
    connect_chain_on_current_runtime, connect_chain_run, connect_exec, connect_exec_channel,
    connect_on_current_runtime, connect_without_pty, legacy_profile, open_raw_connection,
    open_raw_connection_over, resolve_alias, resolve_alias_with_config, ConnectError,
    ConnectFailure, LegacySetting, WindowSize,
};
/// The **session** — the core's own type, re-exported so that a caller does
/// not have to depend on `emuterra-sshcore` to name it.
pub use emuterra_sshcore::sync_session::SyncSession;
/// The **agent's** policy — re-exported so that a caller does not have to
/// depend on `emuterra-sshcore` to name it.
pub use emuterra_sshcore::AddKeysPolicy;
pub use emuterra_sshcore::HostKeyRejection;
/// The **ssh stack's** window size — the one a `window-change` carries.
pub use emuterra_sshcore::WindowSize as SshWindowSize;
pub use forwards::{Forward, ForwardReport, SessionForwards};
/// The runner of a parallel run.
pub use parallel::{NonInteractiveProvider, RunProvider, RunSeams, RunnerError, SshRunner};
pub use sftp::{
    open_sftp, open_sftp_stream, ChannelPool, SftpOpenError, SftpSession, TransportPool,
};
pub use target::{
    open_target, open_target_with_forwards, prepare_target, resolve_bookmark, resolve_host,
    resolve_target, resolve_target_with_config, target_for, ChainProvider, ConfigForwards,
    ConfigTargetResolver, ConnectTarget, Opened, Prepared, Resolution, TargetChoice, TargetError,
    TargetOrigin, TargetProvider, TargetResolver,
};
pub use transfer::{
    Direction, Outcome, Progress, TransferError, TransferFile, TransferReport, TransferRequest,
    TransferRunner, VerificationReport,
};
pub use tunnel_runtime::{
    AutostartRefusal, AutostartReport, Clock, CoreSocksVerifier, LocalListener,
    LocalTargetConnector, Reporter, RuntimeError, RuntimeEvent, SshSocksOpener, SshTunnelDriver,
    SystemClock, TokioTimer, TrafficSampler, TunnelDriver, TunnelMeters, TunnelRuntime,
};
pub use tunnels::{
    HostConnections, HostKey, SshChannel, SshForwarder, SshInbox, SshOpener, TokioReader,
    TokioStream, TokioWriter, TunnelFailure,
};
