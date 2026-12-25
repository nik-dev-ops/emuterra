//! A helper for the integration tests: a real SSH server and a real SSH agent in
//! the same process.
//!
//! ## Why this is a module of the library and not a file under `tests/`
//!
//! So it is here, behind the `test-support` feature, and the crate's own tests reach
//! it through that feature as well (`[dev-dependencies] emuterra-sshcore = { path =
//! ".", features = ["test-support"] }` — a package may dev-depend on itself, which is
//! the only way a `tests/*.rs` can see a module that is behind a feature of the
//! crate it tests). `tests/support/mod.rs` is now three lines that re-export it, so
//! `mod support;` in this crate's tests reads exactly as it did.
//!
//! The alternative was a separate `emuterra-test-support` crate. It was not taken for
//! two reasons that are about this repository and not about taste: the module speaks
//! `russh::server` at the level of `Auth`, `Config` and `ChannelOpenHandle`, so a
//! second crate would have to take `russh` as a **new** direct dependency of another
//! package and would have to be moved again every time this crate's `russh` version
//! moves; and it would be a workspace member that no product ever depends on, built
//! by every matrix job for nothing.
//!
//! The server is `russh::server` — the same library as the client, but the
//! server side: a `TcpListener` on `127.0.0.1:0` (an ephemeral port), a real
//! connection over `loopback`, real TCP, a real kex. That is why a firewall does
//! not skip these tests, why they need no docker, and yet they prove that
//! `connect` really works — and not only that it compiles.
//!
//! **What this does not prove:** the server is not OpenSSH 4.3. It proves that
//! the SHA-1 kex, `3des-cbc`, `hmac-sha1` and `ssh-rsa` really **negotiate and
//! get used** in a connection, but not the behaviour of a real old `sshd`
//! implementation. For that there is a `#[ignore]` test with a reason in
//! `tests/legacy_real.rs`.

#![allow(
    dead_code,
    reason = "each test binary compiles this module separately and uses a different subset of it"
)]

use std::net::SocketAddr;
use std::str::FromStr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::cipher;
use russh::kex;
use russh::keys::{Algorithm, PrivateKey, PublicKey};
use russh::mac;
use russh::server::{Auth, ChannelOpenHandle, Config, Msg, Server as _, Session};
use russh::{ChannelId, Preferred, Pty};
use tokio::net::TcpListener;
use tokio::net::TcpStream;

use crate::sync_session::ChannelStream;

/// The size of the terminal that the server remembers after `pty-req` and after
/// every `window-change`. That is the "`stty size` on a real machine", derived
/// from the packets.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TerminalRequest {
    pub term: String,
    pub cols: u32,
    pub rows: u32,
    pub width_px: u32,
    pub height_px: u32,
    pub modes: Vec<(Pty, u32)>,
}

/// The combination of kex/cipher/mac/host key that the server offers — the
/// legacy-server simulation: SHA-1 only, all of them.
pub fn legacy_preferred() -> Preferred {
    Preferred {
        kex: std::borrow::Cow::Owned(vec![kex::DH_G14_SHA1, kex::DH_GEX_SHA1]),
        key: std::borrow::Cow::Owned(vec![Algorithm::Rsa { hash: None }]),
        cipher: std::borrow::Cow::Owned(vec![cipher::TRIPLE_DES_CBC, cipher::AES_128_CBC]),
        mac: std::borrow::Cow::Owned(vec![mac::HMAC_SHA1]),
        ..Preferred::DEFAULT
    }
}

/// A combination that offers **only** `3des-cbc`: a server that does not know
/// anything else. This is the only way to prove that the `des` feature works —
/// with `aes128-cbc` in the list, `3des-cbc` would never be chosen and the test
/// would prove nothing.
pub fn legacy_preferred_only_des() -> Preferred {
    Preferred {
        kex: std::borrow::Cow::Owned(vec![kex::DH_G14_SHA1, kex::DH_GEX_SHA1]),
        key: std::borrow::Cow::Owned(vec![Algorithm::Rsa { hash: None }]),
        cipher: std::borrow::Cow::Owned(vec![cipher::TRIPLE_DES_CBC]),
        mac: std::borrow::Cow::Owned(vec![mac::HMAC_SHA1]),
        ..Preferred::DEFAULT
    }
}

/// A random RSA key for the host traffic. The generation goes through
/// `russh::keys::key::safe_rng`, so the tests depend neither on `rand` nor on
/// `ssh-keygen` on the machine.
pub fn rsa_host_key() -> PrivateKey {
    let mut rng = russh::keys::key::safe_rng();
    PrivateKey::random(&mut rng, Algorithm::Rsa { hash: None }).expect("the RSA key is generated")
}

/// A random ed25519 key.
pub fn ed25519_key() -> PrivateKey {
    let mut rng = russh::keys::key::safe_rng();
    PrivateKey::random(&mut rng, Algorithm::Ed25519).expect("the ed25519 key is generated")
}

/// Writes `key` to `path` in OpenSSH's private-key format.
///
/// It is here rather than in the test that needs it, for one reason:
/// `emuterra_core::connect` authenticates with the identity **files** the
/// `ssh/config` names, so a test that wants a real session has to put a key on
/// disk — and `russh::keys::ssh_key::LineEnding`, which `to_openssh` needs, is not
/// nameable from a crate that must not depend on `russh`.
pub fn write_private_key(path: &std::path::Path, key: &PrivateKey) -> std::io::Result<()> {
    let pem = key
        .to_openssh(russh::keys::ssh_key::LineEnding::LF)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    std::fs::write(path, pem.as_bytes())
}

/// Writes `key` to `path` in OpenSSH's private-key format, **encrypted** with
/// `password`.
///
/// It is here for the same reason [`write_private_key`] is: the *encrypted* key
/// is what the host panel has to say "encrypted — fingerprint unknown until
/// unlocked" about, and `russh`'s `safe_rng` and `LineEnding` are not nameable
/// from a crate that must not depend on `russh`.
pub fn write_encrypted_private_key(
    path: &std::path::Path,
    key: &PrivateKey,
    password: &str,
) -> std::io::Result<()> {
    let mut rng = russh::keys::key::safe_rng();
    let encrypted = key
        .encrypt(&mut rng, password)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    let pem = encrypted
        .to_openssh(russh::keys::ssh_key::LineEnding::LF)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    std::fs::write(path, pem.as_bytes())
}

/// Writes the **public** key of `key` to `path`, in the one-line form
/// `ssh-keygen` writes.
///
/// The `.pub` beside a private key is the file the host panel reads **first**,
/// and the fixture has to be able to put one there.
pub fn write_public_key(path: &std::path::Path, key: &PrivateKey) -> std::io::Result<()> {
    let line = public_key_line(key).map_err(std::io::Error::other)?;
    std::fs::write(path, format!("{line}\n"))
}

/// The key in the `authorized_keys` form — `ssh-ed25519 AAAA…` — which is also
/// the form a `known_hosts` entry takes.
///
/// It is here so that a caller does not have to name `russh`'s `PrivateKey`
/// type: the fixture's own helpers give the **lines**, and the caller writes
/// them into the files it needs.
pub fn public_key_line(key: &PrivateKey) -> Result<String, String> {
    key.public_key()
        .to_openssh()
        .map_err(|e| format!("the key cannot be written: {e}"))
}

// ---------------------------------------------------------------------------
// The fixture's files
//
// The server and the client have to agree about a great deal that is not the
// protocol: which file holds the host key, which key the client offers, which
// port. Writing that down **twice** — once in the example that photographs the
// connect and once in the test that proves the connect — is how a proof and its
// photograph end up describing two different things.
//
// So the files are written **here**, once, and both callers use this.
// ---------------------------------------------------------------------------

/// The alias the fixture's configuration uses.
pub const FIXTURE_ALIAS: &str = "fixture";

/// The address the fixture server listens on. **The loopback and nothing else.**
pub const FIXTURE_HOST: &str = "127.0.0.1";

/// The files a client needs to reach the fixture server.
#[derive(Clone, Debug)]
pub struct FixtureFiles {
    /// The directory they are in.
    pub dir: std::path::PathBuf,
    /// The port the server is on.
    pub port: u16,
    /// A configuration whose `known_hosts` holds **nothing**: the client has to
    /// ask about a host it has never seen.
    pub unknown_config: std::path::PathBuf,
    /// A configuration whose host key **is** known and which asks for a
    /// password and nothing else.
    pub password_config: std::path::PathBuf,
    /// A configuration whose host key is known and whose client key the server
    /// accepts: the session opens and nothing is asked.
    pub session_config: std::path::PathBuf,
    /// The store, with the server's host key in it.
    pub known_hosts: std::path::PathBuf,
    /// The client's private key.
    pub identity: std::path::PathBuf,
}

/// Write the fixture's files into `dir`.
///
/// `host_key` is the key the **server** presents and `client_key` is the key the
/// **client** offers; the same two keys the server was configured with, so the
/// two ends cannot disagree.
///
/// The paths inside the configuration files are the ones `dir` was given, spelled
/// with **`/`**: the client reads them on the side it runs on, and a path
/// rewritten into another spelling is a path that does not exist.
pub fn write_fixture(
    dir: &std::path::Path,
    port: u16,
    user: &str,
    host_key: &PrivateKey,
    client_key: &PrivateKey,
) -> Result<FixtureFiles, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;

    let host_line = public_key_line(host_key)?;
    let client_line = public_key_line(client_key)?;
    // The port is not 22, so the entry is the **bracketed** form — OpenSSH's
    // rule, and the one `known_hosts.rs` searches for.
    let known_hosts = dir.join("known_hosts");
    write_file(
        &known_hosts,
        &format!("[{FIXTURE_HOST}]:{port} {host_line}\n"),
    )?;
    // The same file, **empty**: the state in which the client has to ask about
    // a host it has never seen.
    let empty = dir.join("known_hosts.empty");
    write_file(&empty, "")?;

    let identity = dir.join("id_ed25519");
    write_private_key(&identity, client_key).map_err(|e| format!("{}: {e}", identity.display()))?;
    write_file(&dir.join("id_ed25519.pub"), &format!("{client_line}\n"))?;

    let unknown_config = dir.join("unknown.config");
    write_file(
        &unknown_config,
        &config(user, port, &empty, None, "password", FIXTURE_ALIAS),
    )?;
    let password_config = dir.join("password.config");
    write_file(
        &password_config,
        &config(user, port, &known_hosts, None, "password", FIXTURE_ALIAS),
    )?;
    let session_config = dir.join("session.config");
    write_file(
        &session_config,
        &config(
            user,
            port,
            &known_hosts,
            Some(&identity),
            "publickey",
            FIXTURE_ALIAS,
        ),
    )?;
    write_file(&dir.join("port"), &format!("{port}\n"))?;

    Ok(FixtureFiles {
        dir: dir.to_path_buf(),
        port,
        unknown_config,
        password_config,
        session_config,
        known_hosts,
        identity,
    })
}

/// One `ssh/config` block for the fixture.
fn config(
    user: &str,
    port: u16,
    known_hosts: &std::path::Path,
    identity: Option<&std::path::Path>,
    preferred: &str,
    alias: &str,
) -> String {
    let mut out = format!("# A test fixture. {FIXTURE_HOST} only.\n");
    out.push_str(&format!("Host {alias}\n"));
    out.push_str(&format!("    HostName {FIXTURE_HOST}\n"));
    out.push_str(&format!("    Port {port}\n"));
    out.push_str(&format!("    User {user}\n"));
    out.push_str("    StrictHostKeyChecking ask\n");
    out.push_str(&format!(
        "    UserKnownHostsFile {}\n",
        config_path(known_hosts)
    ));
    if let Some(id) = identity {
        out.push_str(&format!("    IdentityFile {}\n", config_path(id)));
        out.push_str("    IdentitiesOnly yes\n");
    }
    out.push_str(&format!("    PreferredAuthentications {preferred}\n"));
    out
}

/// The path as a configuration file spells it: **`/`** and never `\`.
///
/// Two reasons, and the second is the one that bites:
///
/// * the `ssh/config` parser reads a backslash as an escape, so a Windows path
///   written verbatim is a path that has been mangled before anybody reads it;
/// * Windows itself opens `C:/a/b` exactly as it opens `C:\a\b`, so the
///   forward-slash spelling is the one that works on **both** platforms — and
///   the fixture's files are read on the side the client runs on, which is not
///   always the side they were written on.
fn config_path(path: &std::path::Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Write `text` to `path`, and say which file failed if it does.
fn write_file(path: &std::path::Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// One exchange the fixture server scripts.
///
/// The server sends the exchange, the client answers, and the answers are
/// compared with `expected`: equal means the exchange is **accepted**, and
/// anything else means the server asks the **next** exchange.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KbdIntScript {
    /// The exchanges, in the order the server sends them.
    pub exchanges: Vec<KbdIntScriptExchange>,
}

/// One scripted exchange.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KbdIntScriptExchange {
    /// The name of the exchange.
    pub name: String,
    /// The instruction shown above the fields.
    pub instruction: String,
    /// The prompts: the text, and whether the answer is echoed.
    pub prompts: Vec<(String, bool)>,
    /// The answers that end the exchange with an acceptance.
    pub expected: Vec<String>,
}

impl KbdIntScriptExchange {
    /// An exchange with one prompt.
    pub fn one(prompt: &str, echo: bool, expected: &str) -> Self {
        Self {
            name: String::new(),
            instruction: String::new(),
            prompts: vec![(prompt.to_string(), echo)],
            expected: vec![expected.to_string()],
        }
    }
}

/// What the fixture hands to the **subsystem handler**: the name the client
/// asked for and the channel's stream.
///
/// ## Why the stream and not the channel
///
/// Because the caller serves a **protocol** over it — the SFTP server of
/// `emuterra-sshfs` — and a protocol needs bytes. `emuterra-sshcore` must not
/// depend on `emuterra-sshfs`, so the fixture does not know what is on the
/// other side of the stream: it hands it over and steps back.
#[derive(Debug)]
pub struct SubsystemRequest {
    /// The name the client asked for (`sftp`).
    pub name: String,
    /// The channel's stream.
    pub stream: ChannelStream,
}

/// The handler the fixture calls when a client asks for a subsystem.
pub type SubsystemHandler = Arc<dyn Fn(SubsystemRequest) + Send + Sync>;

/// What the server does.
pub struct ServerOptions {
    pub preferred: Preferred,
    pub host_key: PrivateKey,
    /// `None` = it does not accept a password; `Some(password)` = it accepts only
    /// that one.
    pub password: Option<String>,
    /// The keys with which authentication is allowed.
    pub authorized_keys: Vec<PublicKey>,
    pub max_auth_attempts: usize,
    /// The answer to `exec`; `None` = the server does not answer `exec`.
    pub exec_reply: Option<String>,
    /// The text the server sends when a **shell** is requested; `None` = it sends
    /// nothing.
    ///
    /// It exists for the photographs of a real session: a pane with nothing in it
    /// photographs exactly like a pane whose output never arrived, and the two
    /// are not the same claim. The text is sent by the fixture itself, so what
    /// the picture shows is a byte that crossed a real SSH connection.
    pub greeting: Option<String>,
    /// What a **shell** says before it **ends** — `None` (the default) is a shell
    /// that stays for the life of the session.
    ///
    /// `Some(text)` is the shell a person meets when the remote program runs one
    /// command and finishes (`echo DONE; exit`, or a session that logged out):
    /// the text goes out as the shell's output, then the exit status, the
    /// end-of-file and the channel's close, in the order a real server sends
    /// them. It exists because a *client* that is still waiting after the remote
    /// ended is a client defect, and this is the fixture that can say so.
    pub shell_exits_with: Option<String>,
    /// The status a **shell** exits with when the **client ends its input**.
    ///
    /// `None` (the default) keeps the shell for the life of the session. It
    /// exists because the client now behaves the way OpenSSH does: the end of
    /// the local input sends the channel's `eof` and the session **waits** for
    /// the server's end. A real `sshd` answers that end-of-file the way a shell
    /// does — it exits — and a fixture that ignores it is a fixture no headless
    /// test can finish with. The value is the status the server reports, so a
    /// test can also ask whether the client **passes the status through**.
    pub shell_exits_on_eof: Option<u32>,
    /// The `HOME` an `exec` request runs under — the fixture's **shell mode**.
    ///
    /// `Some(home)` makes the server run the command with `/bin/sh` under that
    /// `HOME`, so the command reads and writes **real files**: the rotation's
    /// world, where `authorized_keys` is a file on disk and the script that
    /// replaces it is a real script run by a real shell.
    ///
    /// The mode is Unix-only (`/bin/sh`): on Windows the server answers the
    /// `exec` with a status of `127` and a sentence, and the test that needs a
    /// server-side shell **skips** with that reason.
    pub shell_home: Option<std::path::PathBuf>,
    /// With `shell_home`: run the command as a **live two-way pipe** instead of
    /// buffering its input until the end. The command starts at the `exec`
    /// request; the channel's data goes to its stdin as it arrives, its stdout
    /// and stderr go to the channel as they are produced, stdin closes at the
    /// channel's end-of-file, and the exit status and the close follow the
    /// process. SCP needs it (each side waits for the other's ack). `false` —
    /// the default — keeps the buffered mode, so existing tests are untouched.
    pub shell_streaming: bool,
    /// Whether the accepted public keys are read from
    /// `<shell_home>/.ssh/authorized_keys` **on every attempt**.
    ///
    /// `false` — the default — uses the static list in `authorized_keys`, and
    /// that is what the rotation's failure test needs: the file on disk changes
    /// and the server keeps accepting exactly what it accepted before, so the
    /// new key is refused and the rotation stops where it must.
    pub authorized_keys_live: bool,
    /// The design: the keyboard-interactive exchanges the server scripts.
    ///
    /// `None` = the server does not take the method at all, and a rejection
    /// says so.
    pub keyboard_interactive: Option<KbdIntScript>,
    /// The design: whether the server asks the client for the **agent**.
    ///
    /// The request is the one a real `sshd` makes when a program on the host
    /// wants `SSH_AUTH_SOCK`: the **server** opens the
    /// `auth-agent@openssh.com` channel towards the client, and the client
    /// either refuses it or proxies it to its own agent.
    ///
    /// `false` — the default — asks for nothing, so every other test is
    /// unaffected.
    pub request_agent: bool,
    /// The methods the server says it still accepts when it refuses.
    ///
    /// `None` = the old behaviour: every method the client supports. A list
    /// makes the server **honest**, and the client uses it: a method the
    /// server has said it does not take is not tried at all, so a 2FA host
    /// does not first ask the person for a password the server would refuse.
    ///
    /// The names are **strings** and not `russh`'s `MethodKind`, because a
    /// crate that must not depend on `russh` has to be able to say
    /// "keyboard-interactive" — the same way a config says it.
    pub supported_methods: Option<Vec<&'static str>>,
    /// The handler that serves a **subsystem** request.
    ///
    /// `None` = the server knows no subsystem, and a request for one is
    /// refused — the behaviour every other test of this fixture relies on.
    pub subsystem: Option<SubsystemHandler>,
    /// How many **session channels** the server accepts at the same time.
    ///
    /// `None` = no limit. A number is the `MaxSessions` of `sshd_config`: a
    /// server that has reached it **refuses** the next channel with
    /// `ResourceShortage`, and the client has to live with the refusal.
    pub max_channels: Option<usize>,
    /// Whether the server answers a **remote forward** (`tcpip-forward`).
    ///
    /// `false` — the default — refuses every remote forward, which is what
    /// every test that is not about a forward needs.
    ///
    /// `true` binds a **loopback** listener for every forward the client asks
    /// for and opens one `forwarded-tcpip` channel per accepted connection —
    /// the real behaviour of a server that grants a remote forward.
    pub remote_forward: bool,
    /// Whether the server opens a `forwarded-tcpip` channel that **nobody
    /// registered**.
    ///
    /// The client must **refuse** it: a server may not push a channel into the
    /// client because it felt like it. The channel is opened when the client
    /// opens a **session** channel, so the test does not have to wait for a
    /// timer.
    pub unsolicited_forwarded: bool,
    /// Whether the server **accepts** an `env` request.
    ///
    /// `false` — the default — **refuses** every one of them, which is what a
    /// server that does not take `TERM` does. The refusal is not an error for
    /// the client: the command runs anyway.
    ///
    /// `true` accepts them and sets the variable, so a command that prints
    /// `$TERM` shows what the client asked for.
    pub accept_env: bool,
    /// Whether the server leaves the channel of an `exec` **open**.
    ///
    /// `false` — the default — closes it after the reply, which is what a
    /// command that ends does. `true` leaves it open, so the client is the
    /// only one who can close it: a test that cancels a task and wants the
    /// server to **see** the close needs a channel that is still there.
    pub exec_keeps_the_channel_open: bool,
    /// Whether the server **never answers an authentication request**: the
    /// handshake completes and then the server goes silent, the way a stalled
    /// `sshd` (a hung PAM, a dead back end) does. The client's connect has to
    /// give up by itself.
    pub stall_auth: bool,
    /// How long the server **waits before it answers** a channel request.
    ///
    /// It is the shape of a server that is slow, not of one that is broken:
    /// the answer comes, and it comes late. A client that waits for ever is a
    /// client that hangs the test run, and the bound that answers it has to be
    /// provable — so the fixture can be slow on purpose.
    pub answer_delay: std::time::Duration,
    /// A **pretend `sudo`** for the SFTP-through-sudo tests: the server
    /// answers the probe, the check and the `sudo ... sftp-server` command of
    /// [`crate::sudo_sftp`] and serves SFTP through the subsystem handler.
    pub sudo: Option<SudoSim>,
}

/// What the pretend `sudo` of [`ServerOptions::sudo`] does.
#[derive(Debug, Clone)]
pub struct SudoSim {
    /// The path of the SFTP server the probe finds; `None` = no server on
    /// the machine (the probe exits with `1`).
    pub server_path: Option<String>,
    /// The password `sudo` wants; `None` = the account has `NOPASSWD`.
    pub password: Option<String>,
    /// A sentence of `sudo`'s refusing the account altogether.
    pub refuse: Option<String>,
}

impl Default for ServerOptions {
    fn default() -> Self {
        Self {
            preferred: Preferred::DEFAULT,
            host_key: ed25519_key(),
            password: None,
            authorized_keys: Vec::new(),
            max_auth_attempts: 6,
            exec_reply: None,
            greeting: None,
            shell_exits_with: None,
            shell_exits_on_eof: None,
            shell_home: None,
            shell_streaming: false,
            authorized_keys_live: false,
            keyboard_interactive: None,
            request_agent: false,
            supported_methods: None,
            subsystem: None,
            max_channels: None,
            remote_forward: false,
            unsolicited_forwarded: false,
            accept_env: false,
            exec_keeps_the_channel_open: false,
            stall_auth: false,
            answer_delay: std::time::Duration::ZERO,
            sudo: None,
        }
    }
}

/// A `direct-tcpip` request the server received.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectTcpipRequest {
    /// The address the client asked the server to connect to.
    pub host: String,
    /// The port the client asked the server to connect to.
    pub port: u32,
    /// The address the client said it was coming from.
    pub originator_address: String,
    /// The port the client said it was coming from.
    pub originator_port: u32,
}

/// The address the fixture uses for the **unsolicited** forwarded channel.
///
/// The loopback and a port that nothing registers.
const UNSOLICITED_ADDRESS: &str = "127.0.0.1";
const UNSOLICITED_PORT: u32 = 65000;

#[derive(Default)]
pub struct Logs {
    pub pty: Vec<TerminalRequest>,
    pub exec: Vec<String>,
    pub shell: usize,
    /// The exit status of every command the server ran, in order.
    pub exec_status: Vec<u32>,
    /// What happened when the server asked for the agent.
    ///
    /// `None` means the server did not ask (or the answer never came);
    /// `Some(..)` says what the **client** did with the request.
    pub agent: Option<AgentOutcome>,
    /// The `direct-tcpip` requests the server received, with the **originator**
    /// the client gave.
    pub direct_tcpip: Vec<DirectTcpipRequest>,
    /// The remote forwards (`-R`) the server granted: the address and the port
    /// it listens on.
    pub remote_forwards: Vec<(String, u16)>,
    /// The remote forwards the server was asked to cancel.
    pub remote_forwards_cancelled: Vec<(String, u16)>,
    /// What happened to the **unsolicited** forwarded channel: `"accepted"` or
    /// the reason it was refused.
    pub unsolicited_forwarded: Vec<String>,
    /// The `env` requests the server received, as `NAME=VALUE`.
    pub env: Vec<String>,
    /// The channels the client **closed**, by the number the server gave them.
    ///
    /// A client that cancels a task closes the channel, and the server is the
    /// only one that can say it saw it.
    pub closed: Vec<u32>,
    /// When the server last **answered** an authentication with success.
    ///
    /// The instant is the process's own clock, and a test that puts it into the
    /// relay's frame with [`LatencyRelay::stamp`] gets the one line the connect
    /// sequence cannot cross by accident:
    ///
    /// * the server read the request it answered **after** the relay did, one
    ///   one-way trip after — so no request that the answer *answers* can be
    ///   logged after the milestone;
    /// * the client writes its next request only **after** it has the answer,
    ///   which the relay delivered one one-way trip after it read it — so no
    ///   request that *waited* for the answer can be logged before it.
    ///
    /// Both margins are the link's, and a busy machine moves them in the
    /// direction that keeps them honest. That is what makes the milestone a
    /// split a test can count on, where the grouping of the bytes into flights
    /// is not (see [`LatencyRelay::flights`]).
    pub auth_answered: Option<std::time::Instant>,
}

/// What the client did with the agent request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentOutcome {
    /// The channel was opened and the agent answered: this many identities.
    Identities(usize),
    /// The channel was refused — and this is the reason the server saw.
    Refused(String),
}

type SharedLogs = Arc<Mutex<Logs>>;

/// A command the server was asked to run, and the input it was given.
///
/// The command is **not** started when the `exec` request arrives: the input
/// comes after it, and a command that reads its input must not be started
/// before the input has ended.
#[derive(Clone, Debug, Default)]
struct ShellRun {
    command: String,
    input: Vec<u8>,
}

/// The stdin senders of the streaming commands, per channel.
type SharedStdin =
    Arc<Mutex<std::collections::HashMap<ChannelId, std::sync::mpsc::Sender<Vec<u8>>>>>;

/// The commands the server is running, per channel.
type SharedRuns = Arc<Mutex<std::collections::HashMap<ChannelId, ShellRun>>>;

#[derive(Clone)]
struct TestServer {
    authorized_keys: Vec<PublicKey>,
    password: Option<String>,
    attempts: Arc<AtomicU32>,
    /// How many connections the server accepted.
    connections: Arc<AtomicU32>,
    logs: SharedLogs,
    exec_reply: Option<String>,
    greeting: Option<String>,
    /// The text a shell sends before it ends — see
    /// [`ServerOptions::shell_exits_with`].
    shell_exits_with: Option<String>,
    /// See [`ServerOptions::shell_exits_on_eof`].
    shell_exits_on_eof: Option<u32>,
    /// The channels that were asked for a **shell**.
    ///
    /// The end-of-file must answer only them: the channel of a command, of a
    /// subsystem or of a forward is not a shell that exits when its input ends.
    shells: Arc<Mutex<std::collections::HashSet<ChannelId>>>,
    /// The `HOME` the commands run under — the fixture's shell mode.
    shell_home: Option<std::path::PathBuf>,
    /// See [`ServerOptions::shell_streaming`].
    shell_streaming: bool,
    /// The stdin of the streaming commands, per channel.
    stream_stdin: SharedStdin,
    /// Whether the accepted keys are read from the file on every attempt.
    authorized_keys_live: bool,
    /// The commands that are running.
    shell_runs: SharedRuns,
    /// The channels of the **forwarded** (`direct-tcpip`) requests.
    ///
    /// The echo below must not touch them: `russh` hands the data of **every**
    /// channel to the handler as well as to the channel itself, so an echo
    /// that does not know about the forwarded channels sends the client's own
    /// bytes back to it — and the client is speaking SSH over that channel.
    /// The stream it reads is then its own bytes, and the handshake fails with
    /// a packet size that makes no sense.
    forwarded: Arc<Mutex<std::collections::HashSet<ChannelId>>>,
    /// The design: the scripted keyboard-interactive exchanges.
    keyboard_interactive: Option<KbdIntScript>,
    /// The design: whether the server asks the client for the agent.
    request_agent: bool,
    /// The channel of the agent request, and the bytes that came back.
    agent_channel: Arc<Mutex<Option<ChannelId>>>,
    agent_answer: Arc<Mutex<Vec<u8>>>,
    /// Which exchange of the script is being asked — the index of the
    /// exchange the server is sending.
    kbdint_at: Arc<Mutex<usize>>,
    /// The methods the server says it still accepts.
    supported_methods: Option<Vec<&'static str>>,
    /// The handler that serves a subsystem request.
    subsystem: Option<SubsystemHandler>,
    /// How many session channels the server accepts at the same time.
    max_channels: Option<usize>,
    /// The channels that were opened and have not asked for anything yet.
    ///
    /// They are kept because the **subsystem** request arrives on a channel
    /// that was opened before it: the protocol opens the channel first and
    /// asks on it afterwards, and the stream is taken over when the request
    /// comes.
    pending_channels: Arc<Mutex<std::collections::HashMap<ChannelId, russh::Channel<Msg>>>>,
    /// The channels whose bytes must **not** be echoed.
    ///
    /// A channel that carries a protocol (the SFTP one) is served by the
    /// handler, and an echo would send the client's own bytes back to it — the
    /// same defect the forwarded channels have.
    silent: Arc<Mutex<std::collections::HashSet<ChannelId>>>,
    /// How many authentications **succeeded**.
    authentications: Arc<AtomicU32>,
    /// Whether the server grants a **remote forward**.
    remote_forward: bool,
    /// Whether the server opens an **unsolicited** forwarded channel.
    unsolicited_forwarded: bool,
    /// Whether the server accepts an `env` request.
    accept_env: bool,
    /// Whether the server leaves the channel of an `exec` open.
    exec_keeps_the_channel_open: bool,
    /// Whether the server never answers an authentication request.
    stall_auth: bool,
    /// How long the server waits before it answers a channel request — see
    /// [`ServerOptions::answer_delay`].
    answer_delay: std::time::Duration,
    /// The pretend `sudo`, when the test asked for one.
    sudo: Option<SudoSim>,
    /// The listeners of the granted remote forwards, and the tasks that accept
    /// on them.
    ///
    /// The task is **aborted** when the forward is cancelled: the listener is
    /// dropped with it and the port stops being served.
    forward_listeners: ForwardListeners,
}

/// The listeners of the granted remote forwards, and the tasks that accept on
/// them.
type ForwardListeners =
    Arc<Mutex<std::collections::HashMap<(String, u16), tokio::task::JoinHandle<()>>>>;

impl TestServer {
    /// The pretend `sudo` (see [`SudoSim`]): answers the probe, the check and
    /// the server command of `crate::sudo_sftp`. `true` when `command` was
    /// one of them.
    fn sudo_exec(
        &self,
        sim: &SudoSim,
        command: &str,
        channel: ChannelId,
        session: &mut Session,
    ) -> bool {
        use crate::sudo_sftp as words;
        let reply = |session: &mut Session, out: &str, err: &str, status: u32| {
            if !out.is_empty() {
                session.data(channel, out.as_bytes().to_vec()).ok();
            }
            if !err.is_empty() {
                session
                    .extended_data(channel, 1, err.as_bytes().to_vec())
                    .ok();
            }
            session.exit_status_request(channel, status).ok();
            session.close(channel).ok();
        };
        if command.starts_with(words::PROBE_PREFIX) {
            match &sim.server_path {
                Some(path) => reply(session, &format!("{path}\n"), "", 0),
                None => reply(session, "", "", 1),
            }
            return true;
        }
        let needs_password = sim.password.is_some();
        if command == words::CHECK_COMMAND {
            if let Some(reason) = &sim.refuse {
                reply(session, "", &format!("{reason}\n"), 1);
            } else if needs_password {
                reply(session, "", "sudo: a password is required\n", 1);
            } else {
                reply(session, "", "", 0);
            }
            return true;
        }
        let with_password = command.starts_with(words::PASSWORD_PREFIX);
        if !with_password && !command.starts_with(words::NO_PASSWORD_PREFIX) {
            return false;
        }
        if sim.refuse.is_some() || (needs_password && !with_password) {
            reply(session, "", "sudo: a password is required\n", 1);
            return true;
        }
        let taken = self
            .pending_channels
            .lock()
            .expect("the lock of the pending channels")
            .remove(&channel);
        let (Some(server_channel), Some(handler)) = (taken, self.subsystem.clone()) else {
            session.channel_failure(channel).ok();
            return true;
        };
        self.silent
            .lock()
            .expect("the lock of the silent channels")
            .insert(channel);
        session.channel_success(channel).ok();
        let mut stream = ChannelStream::new(server_channel.into_stream());
        if !with_password {
            handler(SubsystemRequest {
                name: command.to_string(),
                stream,
            });
            return true;
        }
        // `sudo -S -p ''`: the first line of stdin is the password, read one
        // byte at a time so nothing of the SFTP stream that follows is taken.
        let wanted = sim.password.clone().unwrap_or_default();
        let name = command.to_string();
        let (client_side, server_side) = tokio::io::duplex(256 * 1024);
        handler(SubsystemRequest {
            name,
            stream: ChannelStream::new(server_side),
        });
        tokio::spawn(async move {
            use tokio::io::AsyncReadExt;
            let mut line = Vec::new();
            let mut byte = [0u8; 1];
            loop {
                match stream.read(&mut byte).await {
                    Ok(1) if byte[0] == b'\n' => break,
                    Ok(1) => line.push(byte[0]),
                    _ => return,
                }
                if line.len() > 1024 {
                    return;
                }
            }
            if line != wanted.as_bytes() {
                // A refused password: the command ends, nothing is served.
                return;
            }
            let mut client_side = client_side;
            let _ = tokio::io::copy_bidirectional(&mut stream, &mut client_side).await;
        });
        true
    }

    /// The **accepted** authentication.
    ///
    /// It is counted here and not at the places that answer `Auth::Accept`,
    /// because "the server accepted an authentication" is one fact and the
    /// places that answer it are three.
    ///
    /// It is also **stamped** here, because the instant is a fact of the same
    /// one event: `russh` writes the `USERAUTH_SUCCESS` this returns, and the
    /// client is free to ask for a channel only after it has read it. A test
    /// that counts the flights of the two halves of a connect therefore splits
    /// them where the protocol does, and not where a threshold says the
    /// machine was probably fast enough — see [`Logs::auth_answered`].
    fn accept(&self) -> Auth {
        self.authentications.fetch_add(1, Ordering::SeqCst);
        if let Ok(mut logs) = self.logs.lock() {
            logs.auth_answered = Some(std::time::Instant::now());
        }
        Auth::Accept
    }

    /// The rejection, with the methods the server **actually** takes.
    ///
    /// The list is what the client uses to decide that a method is not worth
    /// trying at all, so a fixture that says "I take everything" while it
    /// takes one thing is a fixture that makes the client ask a question it
    /// knew the answer to.
    fn reject(&self) -> Auth {
        Auth::Reject {
            proceed_with_methods: Some(match &self.supported_methods {
                Some(methods) => {
                    let kinds: Vec<russh::MethodKind> = methods
                        .iter()
                        .filter_map(|name| russh::MethodKind::from_str(name).ok())
                        .collect();
                    russh::MethodSet::from(kinds.as_slice())
                }
                None => russh::MethodSet::client_supported(),
            }),
            partial_success: false,
        }
    }

    /// Asks the client for the agent and speaks the agent protocol over the
    /// channel.
    ///
    /// ## The bytes are the agent's own
    ///
    /// The request is the four-byte length and the body `11` (*"request the
    /// identities"*), which is exactly what a program on the host writes into
    /// `SSH_AUTH_SOCK` — and the client proxies the bytes **verbatim** to its
    /// own agent. A fixture that spoke a different protocol would prove
    /// nothing about the proxying.
    ///
    /// ## What is recorded
    ///
    /// * `Identities(n)` — the channel was opened and the agent answered with
    ///   `n` identities;
    /// * `Refused(reason)` — the client **refused** the channel, and this is
    ///   the reason it saw.
    async fn ask_for_the_agent(&mut self, session: &mut Session) {
        // The **handle** is what opens a channel with a confirmation: the
        // `Session`'s own `channel_open_agent` is the fire-and-forget one, and
        // the fixture needs to know whether the client **refused**.
        //
        // ## Why the request runs on its **own task**
        //
        // Because the confirmation comes back as a message the server's loop
        // has to read, and the loop is **blocked** while the handler is
        // awaited. Awaiting the confirmation inside the handler is therefore
        // a deadlock: the client waits for the confirmation and the server
        // waits for the client. The task frees the loop, and the answer
        // arrives in the `data` callback as it should.
        let handle = session.handle();
        let logs = self.logs.clone();
        let agent_channel = Arc::clone(&self.agent_channel);
        tokio::spawn(async move {
            let channel = match handle.channel_open_agent().await {
                Ok(channel) => channel,
                Err(error) => {
                    logs.lock().expect("the lock of the logs").agent =
                        Some(AgentOutcome::Refused(error.to_string()));
                    return;
                }
            };
            *agent_channel.lock().expect("the lock of the agent channel") = Some(channel.id());
            // The request: four bytes of length and the body `11` (*"request
            // the identities"*) — exactly what a program on the host writes
            // into `SSH_AUTH_SOCK`, and the client proxies the bytes
            // **verbatim** to its own agent.
            let mut request = Vec::with_capacity(5);
            request.extend_from_slice(&1u32.to_be_bytes());
            request.push(11);
            if handle.data(channel.id(), request).await.is_err() {
                logs.lock().expect("the lock of the logs").agent = Some(AgentOutcome::Refused(
                    "the request could not be sent".to_string(),
                ));
            }
        });
    }

    /// The answer of the agent, as it came back on the agent's channel.
    ///
    /// The bytes arrive in the `data` callback — the handler of the channel —
    /// and the answer is the agent's own frame: four bytes of length and the
    /// body `12` with the number of identities.
    fn record_the_agent_answer(&self, data: &[u8]) {
        let mut buffer = self
            .agent_answer
            .lock()
            .expect("the lock of the agent answer");
        buffer.extend_from_slice(data);
        if buffer.len() < 4 {
            return;
        }
        let length =
            u32::from_be_bytes(buffer[..4].try_into().expect("four bytes of length")) as usize;
        if buffer.len() < 4 + length {
            return;
        }
        let body = buffer[4..].to_vec();
        let identities = if body.first() == Some(&12) && body.len() >= 5 {
            u32::from_be_bytes(body[1..5].try_into().expect("four bytes of count")) as usize
        } else {
            0
        };
        self.logs.lock().expect("the lock of the logs").agent =
            Some(AgentOutcome::Identities(identities));
    }

    /// Opens a `forwarded-tcpip` channel that **nobody registered**.
    ///
    /// The answer of the client is recorded: `"accepted"` when the client took
    /// the channel, and the reason when the client refused it. A client that
    /// accepts such a channel is a client that lets a server push a channel
    /// into it.
    ///
    /// The task is its own, because the channel's confirmation comes back as a
    /// message the server's loop has to read, and the loop is blocked while
    /// this handler is awaited.
    fn open_an_unsolicited_forwarded_channel(&mut self, session: &mut Session) {
        let handle = session.handle();
        let logs = self.logs.clone();
        tokio::spawn(async move {
            let outcome = handle
                .channel_open_forwarded_tcpip(
                    UNSOLICITED_ADDRESS.to_string(),
                    UNSOLICITED_PORT,
                    "192.0.2.10".to_string(),
                    40000,
                )
                .await;
            let line = match outcome {
                Ok(channel) => {
                    // The channel is **dropped**: it carries no bytes, and the
                    // fixture's echo must not send anything back on it.
                    drop(channel);
                    "accepted".to_string()
                }
                Err(error) => format!("refused: {error}"),
            };
            logs.lock()
                .expect("the lock of the logs")
                .unsolicited_forwarded
                .push(line);
        });
    }

    /// The exchange the server sends, as `russh` wants it.
    fn partial(exchange: &KbdIntScriptExchange) -> Auth {
        Auth::Partial {
            name: std::borrow::Cow::Owned(exchange.name.clone()),
            instructions: std::borrow::Cow::Owned(exchange.instruction.clone()),
            prompts: std::borrow::Cow::Owned(
                exchange
                    .prompts
                    .iter()
                    .map(|(text, echo)| (std::borrow::Cow::Owned(text.clone()), *echo))
                    .collect(),
            ),
        }
    }
}

impl russh::server::Server for TestServer {
    type Handler = Self;

    fn new_client(&mut self, _peer: Option<SocketAddr>) -> Self {
        self.connections.fetch_add(1, Ordering::SeqCst);
        self.clone()
    }

    fn handle_session_error(&mut self, _error: russh::Error) {}
}

impl russh::server::Handler for TestServer {
    type Error = russh::Error;

    async fn auth_none(&mut self, _user: &str) -> Result<Auth, Self::Error> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        Ok(self.reject())
    }

    async fn auth_password(&mut self, _user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        if self.stall_auth {
            // The handshake is done and the server goes silent.
            tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
        }
        match &self.password {
            Some(expected) if expected == password => Ok(self.accept()),
            _ => Ok(self.reject()),
        }
    }

    /// The design: the keyboard-interactive exchange.
    ///
    /// The **script** is the fixture's half of the protocol: the server sends
    /// the exchange, the client answers, and the answers are compared with the
    /// script's `expected`. Equal means the exchange is accepted; anything
    /// else means the **next** exchange is sent — and a script that runs out
    /// ends in a rejection.
    ///
    /// The first call (with no response) sends the first exchange; every call
    /// after it carries the answers to the previous one.
    async fn auth_keyboard_interactive<'a>(
        &'a mut self,
        _user: &str,
        _submethods: &str,
        response: Option<russh::server::Response<'a>>,
    ) -> Result<Auth, Self::Error> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        let Some(script) = self.keyboard_interactive.clone() else {
            return Ok(self.reject());
        };
        let Some(response) = response else {
            let at = *self
                .kbdint_at
                .lock()
                .expect("the lock of the exchange index");
            let Some(exchange) = script.exchanges.get(at) else {
                return Ok(self.reject());
            };
            return Ok(Self::partial(exchange));
        };
        let answers: Vec<String> = response
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            .collect();
        let at = *self
            .kbdint_at
            .lock()
            .expect("the lock of the exchange index");
        let Some(exchange) = script.exchanges.get(at) else {
            return Ok(self.reject());
        };
        if answers == exchange.expected {
            return Ok(self.accept());
        }
        let next = at + 1;
        let Some(next_exchange) = script.exchanges.get(next) else {
            return Ok(self.reject());
        };
        *self
            .kbdint_at
            .lock()
            .expect("the lock of the exchange index") = next;
        Ok(Self::partial(next_exchange))
    }

    async fn auth_publickey(&mut self, _user: &str, key: &PublicKey) -> Result<Auth, Self::Error> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        let accepted = if self.authorized_keys_live {
            // Read **now**: the rotation's step 2 writes the file and its step
            // 3 has to see the result, so a snapshot taken at startup would
            // make every rotation fail.
            match &self.shell_home {
                Some(home) => file_holds_key(&authorized_keys_path(home), key),
                None => false,
            }
        } else {
            // The **key data**, and not the whole `PublicKey`: the key carries a
            // comment, and two keys that are the same key with a different
            // comment are the same key.
            self.authorized_keys
                .iter()
                .any(|k| k.key_data() == key.key_data())
        };
        if accepted {
            Ok(self.accept())
        } else {
            Ok(self.reject())
        }
    }

    async fn channel_open_session(
        &mut self,
        channel: russh::Channel<Msg>,
        reply: ChannelOpenHandle,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        // The answer comes late on purpose — see
        // [`ServerOptions::answer_delay`]. The client waits for the answer of
        // the channel, so this is the wait a client without a bound never
        // comes out of.
        if !self.answer_delay.is_zero() {
            tokio::time::sleep(self.answer_delay).await;
        }
        // The **unsolicited** forwarded channel: the server pushes a channel
        // towards the client that belongs to no forward. The client must
        // refuse it, and the fixture records what the client did so that the
        // test can say it.
        if self.unsolicited_forwarded {
            self.open_an_unsolicited_forwarded_channel(session);
        }
        if let Some(max) = self.max_channels {
            let open = self
                .pending_channels
                .lock()
                .expect("the lock of the pending channels")
                .len()
                + self
                    .silent
                    .lock()
                    .expect("the lock of the silent channels")
                    .len();
            if open >= max {
                reply
                    .reject(russh::ChannelOpenFailure::ResourceShortage)
                    .await;
                return Ok(());
            }
        }
        // The channel is **kept** when the fixture serves a subsystem: the
        // subsystem request arrives on a channel that was opened before it, and
        // the stream is taken over then. Without a handler the channel is
        // dropped exactly as it always was — the echo below is the whole of
        // this fixture's "shell" behaviour.
        if self.subsystem.is_some() {
            let id = channel.id();
            self.pending_channels
                .lock()
                .expect("the lock of the pending channels")
                .insert(id, channel);
            reply.accept().await;
            return Ok(());
        }
        reply.accept().await;
        Ok(())
    }

    /// The **subsystem** request.
    ///
    /// The channel's stream is handed to the handler and the request is
    /// answered: the client waits for the answer before it sends the first
    /// byte of the protocol, so a server that never answers is a server the
    /// client waits for ever.
    async fn subsystem_request(
        &mut self,
        channel: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let Some(handler) = self.subsystem.clone() else {
            session.channel_failure(channel)?;
            return Ok(());
        };
        let taken = self
            .pending_channels
            .lock()
            .expect("the lock of the pending channels")
            .remove(&channel);
        let Some(server_channel) = taken else {
            session.channel_failure(channel)?;
            return Ok(());
        };
        self.silent
            .lock()
            .expect("the lock of the silent channels")
            .insert(channel);
        session.channel_success(channel)?;
        handler(SubsystemRequest {
            name: name.to_string(),
            stream: ChannelStream::new(server_channel.into_stream()),
        });
        Ok(())
    }

    /// `direct-tcpip` — the **forwarding** the jump host of a `ProxyJump` chain
    /// does.
    ///
    /// The fixture had no answer for it before this, and the answer it had was
    /// the default one: the channel was accepted and **nothing was forwarded**,
    /// so a chain that reached the second hop hung on the handshake instead of
    /// failing — a test that would have passed for the wrong reason if the
    /// chain had been shorter than two hops.
    ///
    /// The forwarding is the real one: a TCP connection to the address the
    /// client asked for, and the bytes copied both ways. The address is the
    /// **loopback** in every test — the fixture never connects to anything
    /// else, and the test that proves it says so.
    async fn channel_open_direct_tcpip(
        &mut self,
        channel: russh::Channel<Msg>,
        host_to_connect: &str,
        port_to_connect: u32,
        originator_address: &str,
        originator_port: u32,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        let channel_id = channel.id();
        self.forwarded
            .lock()
            .expect("the lock of the forwarded channels")
            .insert(channel_id);
        // The **originator** is recorded: it is the address the client said it
        // was coming from, and a local forward has to hand the **accepted
        // peer's** address to the server — not a hard-coded `127.0.0.1:0`.
        self.logs
            .lock()
            .expect("the lock of the logs")
            .direct_tcpip
            .push(DirectTcpipRequest {
                host: host_to_connect.to_string(),
                port: port_to_connect,
                originator_address: originator_address.to_string(),
                originator_port,
            });
        let port = u16::try_from(port_to_connect).unwrap_or(0);
        let target = tokio::net::TcpStream::connect((host_to_connect, port)).await;
        let Ok(mut target) = target else {
            reply.reject(russh::ChannelOpenFailure::ConnectFailed).await;
            return Ok(());
        };
        reply.accept().await;
        let mut channel = channel.into_stream();
        // The copy runs in a task of its own: the handler is called **inside**
        // the connection's event loop, and a copy that runs there would block
        // the very loop that has to carry the channel's bytes — a deadlock
        // that looks like a handshake that never finishes.
        tokio::spawn(async move {
            let _ = tokio::io::copy_bidirectional(&mut channel, &mut target).await;
        });
        Ok(())
    }

    /// The **remote forward** (`tcpip-forward`).
    ///
    /// The server binds a **loopback** listener for the address and the port
    /// the client asked for and opens one `forwarded-tcpip` channel per
    /// accepted connection — the behaviour of a server that grants a remote
    /// forward.
    ///
    /// The port is **chosen by the server** when the client asks for `0`, and
    /// the choice is handed back in `port`: the client's tunnel is the port the
    /// server picked, and a test has to be able to say which one it is.
    async fn tcpip_forward(
        &mut self,
        address: &str,
        port: &mut u32,
        session: &mut Session,
    ) -> Result<bool, Self::Error> {
        if !self.remote_forward {
            return Ok(false);
        }
        let listener = match TcpListener::bind((address, u16::try_from(*port).unwrap_or(0))).await {
            Ok(listener) => listener,
            Err(_) => return Ok(false),
        };
        let local = listener.local_addr().map_err(|_| russh::Error::SendError)?;
        let chosen = local.port();
        if *port == 0 {
            *port = u32::from(chosen);
        }
        self.logs
            .lock()
            .expect("the lock of the logs")
            .remote_forwards
            .push((address.to_string(), chosen));

        let handle = session.handle();
        let silent = Arc::clone(&self.silent);
        let address = address.to_string();
        let key = (address.clone(), chosen);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, peer)) = listener.accept().await else {
                    break;
                };
                let handle = handle.clone();
                let silent = Arc::clone(&silent);
                let address = address.clone();
                tokio::spawn(async move {
                    let channel = handle
                        .channel_open_forwarded_tcpip(
                            address,
                            u32::from(chosen),
                            peer.ip().to_string(),
                            u32::from(peer.port()),
                        )
                        .await;
                    let Ok(channel) = channel else {
                        return;
                    };
                    // The channel carries another connection's bytes: the
                    // fixture's echo must not send them back.
                    silent
                        .lock()
                        .expect("the lock of the silent channels")
                        .insert(channel.id());
                    let mut channel = channel.into_stream();
                    let mut stream = stream;
                    let _ = tokio::io::copy_bidirectional(&mut channel, &mut stream).await;
                });
            }
        });
        self.forward_listeners
            .lock()
            .expect("the lock of the forward listeners")
            .insert(key, task);
        Ok(true)
    }

    /// The **cancel** of a remote forward (`cancel-tcpip-forward`).
    ///
    /// The listener's task is **aborted**: the listener is dropped with it and
    /// the port stops being served. A test that connects to the port after the
    /// cancel must be refused by the operating system.
    async fn cancel_tcpip_forward(
        &mut self,
        address: &str,
        port: u32,
        _session: &mut Session,
    ) -> Result<bool, Self::Error> {
        let key = (address.to_string(), u16::try_from(port).unwrap_or(0));
        let task = self
            .forward_listeners
            .lock()
            .expect("the lock of the forward listeners")
            .remove(&key);
        if let Some(task) = task {
            task.abort();
        }
        self.logs
            .lock()
            .expect("the lock of the logs")
            .remote_forwards_cancelled
            .push(key);
        Ok(true)
    }

    async fn pty_request(
        &mut self,
        _channel: ChannelId,
        term: &str,
        col_width: u32,
        row_height: u32,
        pix_width: u32,
        pix_height: u32,
        modes: &[(Pty, u32)],
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.logs
            .lock()
            .expect("the lock of the logs")
            .pty
            .push(TerminalRequest {
                term: term.to_string(),
                cols: col_width,
                rows: row_height,
                width_px: pix_width,
                height_px: pix_height,
                modes: modes.to_vec(),
            });
        // The answer comes late on purpose — see
        // [`ServerOptions::answer_delay`].
        if !self.answer_delay.is_zero() {
            tokio::time::sleep(self.answer_delay).await;
        }
        Ok(())
    }

    async fn window_change_request(
        &mut self,
        _channel: ChannelId,
        col_width: u32,
        row_height: u32,
        pix_width: u32,
        pix_height: u32,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.logs
            .lock()
            .expect("the lock of the logs")
            .pty
            .push(TerminalRequest {
                term: String::new(),
                cols: col_width,
                rows: row_height,
                width_px: pix_width,
                height_px: pix_height,
                modes: Vec::new(),
            });
        Ok(())
    }

    /// The `env` request.
    ///
    /// The fixture **answers** it — with a success or with a failure — because
    /// the answer is what a client has to live with: a server that refuses
    /// `TERM` still runs the command, and a client that treats the refusal as
    /// a failure never runs it at all.
    ///
    /// The method is **not** an `async fn`: the trait declares it as a
    /// function that returns a future, and the future has to be `Send` — which
    /// an `async fn` cannot promise for the `&mut Session` it borrows.
    fn env_request(
        &mut self,
        channel: ChannelId,
        variable_name: &str,
        variable_value: &str,
        session: &mut Session,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        let accepted = self.accept_env;
        self.logs
            .lock()
            .expect("the lock of the logs")
            .env
            .push(format!("{variable_name}={variable_value}"));
        async move {
            if accepted {
                session.channel_success(channel)?;
            } else {
                session.channel_failure(channel)?;
            }
            Ok(())
        }
    }

    /// The client closed the channel.
    ///
    /// It is recorded because a client that cancels a task closes the channel
    /// and the **server** is the only one that can say it saw it.
    fn channel_close(
        &mut self,
        channel: ChannelId,
        _session: &mut Session,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        self.logs
            .lock()
            .expect("the lock of the logs")
            .closed
            .push(channel.number());
        async { Ok(()) }
    }

    async fn exec_request(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self.request_agent {
            self.ask_for_the_agent(session).await;
        }
        let command = String::from_utf8_lossy(data).to_string();
        self.logs
            .lock()
            .expect("the lock of the logs")
            .exec
            .push(command.clone());
        // The `exec` fallback of the SFTP subsystem (`ssh.sftp_subsystem =
        // false`): the same handler, over the same stream, on a channel that
        // was opened by an `exec` request instead of a subsystem request.
        if self.subsystem.is_some() && command.trim() == crate::sync_session::SFTP_EXEC_COMMAND {
            let taken = self
                .pending_channels
                .lock()
                .expect("the lock of the pending channels")
                .remove(&channel);
            let Some(server_channel) = taken else {
                session.channel_failure(channel)?;
                return Ok(());
            };
            self.silent
                .lock()
                .expect("the lock of the silent channels")
                .insert(channel);
            session.channel_success(channel)?;
            let handler = self
                .subsystem
                .clone()
                .expect("the fixture was asked for a subsystem");
            handler(SubsystemRequest {
                name: command,
                stream: ChannelStream::new(server_channel.into_stream()),
            });
            return Ok(());
        }
        if let Some(sim) = self.sudo.clone() {
            if self.sudo_exec(&sim, &command, channel, session) {
                return Ok(());
            }
        }
        if self.shell_home.is_some() && self.shell_streaming {
            let home = self.shell_home.clone().expect("checked above");
            let sender = spawn_streaming(command, home, channel, session.handle());
            self.stream_stdin
                .lock()
                .expect("the lock of the streaming stdin")
                .insert(channel, sender);
            session.channel_success(channel)?;
            return Ok(());
        }
        if self.shell_home.is_some() {
            // The command is **remembered**, not started: its input arrives
            // after this request, and a command that reads its input must not
            // run before the input has ended.
            self.shell_runs
                .lock()
                .expect("the lock of the running commands")
                .insert(
                    channel,
                    ShellRun {
                        command,
                        input: Vec::new(),
                    },
                );
            return Ok(());
        }
        if let Some(reply) = self.exec_reply.clone() {
            session.data(channel, reply.into_bytes()).ok();
            session.exit_status_request(channel, 0).ok();
            if !self.exec_keeps_the_channel_open {
                session.close(channel).ok();
            }
        }
        Ok(())
    }

    /// The end of the command's input: the command runs now.
    ///
    /// The **order** is the protocol's: the data of a channel arrives before
    /// its end-of-file, so the input is complete when this is called.
    ///
    /// A **shell** whose option says it exits on the end of the input answers
    /// here instead: a real shell reads the end-of-file as the end of what a
    /// person types and exits, and the server sends the status, the end of
    /// the output and the close. Without that answer a **headless** session
    /// has nothing to wait for, because the client that ends its own input no
    /// longer ends the session — it waits, exactly as OpenSSH does.
    async fn channel_eof(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        // A streaming command sees the end of its input: dropping the sender
        // closes its stdin.
        self.stream_stdin
            .lock()
            .expect("the lock of the streaming stdin")
            .remove(&channel);
        // The lock is not held across the awaits below, so the two facts are
        // taken one after the other and turned into one answer.
        let a_shell = self
            .shells
            .lock()
            .expect("the lock of the shell channels")
            .contains(&channel);
        if let Some(status) = self.shell_exits_on_eof {
            if a_shell {
                session.exit_status_request(channel, status).ok();
                let _ = session.eof(channel);
                let _ = session.close(channel);
                return Ok(());
            }
        }
        let Some(home) = self.shell_home.clone() else {
            return Ok(());
        };
        let run = self
            .shell_runs
            .lock()
            .expect("the lock of the running commands")
            .remove(&channel);
        let Some(run) = run else {
            return Ok(());
        };
        let answer =
            tokio::task::spawn_blocking(move || run_shell(&run.command, &run.input, &home)).await;
        let (stdout, stderr, status) = match answer {
            Ok(Ok(answer)) => answer,
            Ok(Err(detail)) => (Vec::new(), detail.into_bytes(), 127),
            Err(detail) => (
                Vec::new(),
                format!("the command could not be run: {detail}").into_bytes(),
                127,
            ),
        };
        self.logs
            .lock()
            .expect("the lock of the logs")
            .exec_status
            .push(status);
        if !stdout.is_empty() {
            session.data(channel, stdout).ok();
        }
        if !stderr.is_empty() {
            session.extended_data(channel, 1, stderr).ok();
        }
        #[cfg(unix)]
        let signal = status
            .checked_sub(SIGNAL_BASE)
            .and_then(|n| i32::try_from(n).ok())
            .and_then(signal_from_number);
        #[cfg(not(unix))]
        let signal: Option<russh::Sig> = None;
        match signal {
            Some(sig) => {
                session
                    .exit_signal_request(channel, sig, false, "", "")
                    .ok();
            }
            None => {
                session.exit_status_request(channel, status).ok();
            }
        }
        session.close(channel).ok();
        Ok(())
    }

    async fn shell_request(
        &mut self,
        channel: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.logs.lock().expect("the lock of the logs").shell += 1;
        self.shells
            .lock()
            .expect("the lock of the shell channels")
            .insert(channel);
        // The greeting, when the fixture was asked for one. It goes out as
        // ordinary channel data, so it arrives in the pane exactly as a
        // program's output would.
        if let Some(greeting) = &self.greeting {
            session.data(channel, greeting.clone().into_bytes()).ok();
        }
        // A shell that **ends**: the text, the status, the end-of-file and the
        // close — the order a real server sends when the program it ran
        // finishes. `greeting` above is the same output on a shell that stays.
        if let Some(last) = &self.shell_exits_with {
            session.data(channel, last.clone().into_bytes()).ok();
            session.exit_status_request(channel, 0).ok();
            let _ = session.eof(channel);
            let _ = session.close(channel);
        }
        Ok(())
    }

    async fn data(
        &mut self,
        channel: ChannelId,
        data: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        if self
            .agent_channel
            .lock()
            .expect("the lock of the agent channel")
            .is_some_and(|agent_channel| agent_channel == channel)
        {
            self.record_the_agent_answer(data);
            return Ok(());
        }
        if self.shell_streaming {
            if let Some(sender) = self
                .stream_stdin
                .lock()
                .expect("the lock of the streaming stdin")
                .get(&channel)
            {
                let _ = sender.send(data.to_vec());
                return Ok(());
            }
        }
        if self.shell_home.is_some() {
            // The input of the command that is running: it is collected here
            // and handed over when the input ends.
            if let Some(run) = self
                .shell_runs
                .lock()
                .expect("the lock of the running commands")
                .get_mut(&channel)
            {
                run.input.extend_from_slice(data);
            }
            return Ok(());
        }
        // A **forwarded** channel carries another SSH session's bytes, and the
        // echo would send the client's own bytes back to it.
        if self
            .forwarded
            .lock()
            .expect("the lock of the forwarded channels")
            .contains(&channel)
        {
            return Ok(());
        }
        // A channel that carries a **protocol** (the SFTP one) is served by
        // the handler, and an echo would send the client's own bytes back to
        // it — the same defect the forwarded channels have.
        if self
            .silent
            .lock()
            .expect("the lock of the silent channels")
            .contains(&channel)
        {
            return Ok(());
        }
        // The echo: the server returns what it got. That way the tests have a
        // feedback loop without any real program on the server.
        session.data(channel, data.to_vec()).ok();
        Ok(())
    }
}

/// The `authorized_keys` file of a `HOME`.
fn authorized_keys_path(home: &std::path::Path) -> std::path::PathBuf {
    home.join(".ssh").join("authorized_keys")
}

/// Whether the file holds **this** key — read **now**, every time.
///
/// The comparison is the one the rotation uses: the key type and the whole
/// base64 body. A comment, a line with options and a key whose body starts
/// with the same characters are all handled by that one rule.
fn file_holds_key(path: &std::path::Path, key: &PublicKey) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Some(want) = crate::authorized_keys::identity(key) else {
        return false;
    };
    text.lines()
        .any(|line| crate::authorized_keys::parse_line(line).as_ref() == Some(&want))
}

/// The RFC 4254 name of a Unix signal number, for the signals the fixture reports.
#[cfg(unix)]
fn signal_from_number(n: i32) -> Option<russh::Sig> {
    match n {
        1 => Some(russh::Sig::HUP),
        2 => Some(russh::Sig::INT),
        3 => Some(russh::Sig::QUIT),
        6 => Some(russh::Sig::ABRT),
        9 => Some(russh::Sig::KILL),
        11 => Some(russh::Sig::SEGV),
        13 => Some(russh::Sig::PIPE),
        14 => Some(russh::Sig::ALRM),
        15 => Some(russh::Sig::TERM),
        _ => None,
    }
}

/// A status at or above this marks "killed by signal `status - SIGNAL_BASE`".
#[cfg(unix)]
const SIGNAL_BASE: u32 = 0x1_0000;

/// Runs `command` with `/bin/sh` under `home`, with `input` on its standard
/// input.
///
/// The three answers are kept apart because the caller needs all three: the
/// output, the error output and the exit status. A command that fails says so
/// in one of them and not in the others, and a test that reads only the output
/// cannot tell "it worked" from "it said it worked".
///
/// The blocking call runs on a **blocking thread** (`spawn_blocking`), because
/// `std::process` is blocking and the server's event loop must keep serving
/// the connection while the command runs.
#[cfg(unix)]
fn run_shell(
    command: &str,
    input: &[u8],
    home: &std::path::Path,
) -> Result<(Vec<u8>, Vec<u8>, u32), String> {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let mut child = Command::new("/bin/sh")
        .arg("-c")
        .arg(command)
        .env("HOME", home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(input)
            .map_err(|e| format!("the command's input could not be written: {e}"))?;
        // Dropping the handle closes the pipe: the command sees the end of its
        // input and does not wait for ever.
    }
    let output = child
        .wait_with_output()
        .map_err(|e| format!("the command could not be waited for: {e}"))?;
    Ok((
        output.stdout,
        output.stderr,
        #[cfg(unix)]
        {
            match std::os::unix::process::ExitStatusExt::signal(&output.status) {
                Some(n) => SIGNAL_BASE + u32::try_from(n).unwrap_or(0),
                None => u32::try_from(output.status.code().unwrap_or(255)).unwrap_or(255),
            }
        },
        #[cfg(not(unix))]
        u32::try_from(output.status.code().unwrap_or(255)).unwrap_or(255),
    ))
}

/// Starts `/bin/sh -c command` as a live pipe (see
/// [`ServerOptions::shell_streaming`]) and returns the sender of its stdin.
/// Threads do the blocking I/O; each output block goes to the channel through
/// the session handle as it is read.
#[cfg(unix)]
fn spawn_streaming(
    command: String,
    home: std::path::PathBuf,
    channel: ChannelId,
    handle: russh::server::Handle,
) -> std::sync::mpsc::Sender<Vec<u8>> {
    use std::io::{Read as _, Write as _};
    use std::process::{Command, Stdio};

    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let runtime = tokio::runtime::Handle::current();
    let spawned = Command::new("/bin/sh")
        .arg("-c")
        .arg(&command)
        .env("HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            let message = format!("{error}").into_bytes();
            runtime.spawn(async move {
                let _ = handle.extended_data(channel, 1, message).await;
                let _ = handle.exit_status_request(channel, 127).await;
                let _ = handle.close(channel).await;
            });
            return tx;
        }
    };
    let mut stdin = child.stdin.take().expect("piped stdin");
    let stdout = child.stdout.take().expect("piped stdout");
    let stderr = child.stderr.take().expect("piped stderr");
    std::thread::spawn(move || {
        while let Ok(block) = rx.recv() {
            if stdin.write_all(&block).is_err() {
                break;
            }
        }
        // Dropping stdin closes the pipe.
    });
    let pump = |mut from: Box<dyn std::io::Read + Send>, extended: bool| {
        let handle = handle.clone();
        let runtime = runtime.clone();
        std::thread::spawn(move || {
            let mut buf = vec![0u8; 32 * 1024];
            loop {
                let n = match from.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let block = buf[..n].to_vec();
                let sent = runtime.block_on(async {
                    if extended {
                        handle.extended_data(channel, 1, block).await.is_ok()
                    } else {
                        handle.data(channel, block).await.is_ok()
                    }
                });
                if !sent {
                    break;
                }
            }
        })
    };
    let out_thread = pump(Box::new(stdout), false);
    let err_thread = pump(Box::new(stderr), true);
    std::thread::spawn(move || {
        let _ = out_thread.join();
        let _ = err_thread.join();
        let waited = child.wait().ok();
        // A command killed by a signal is reported with `exit-signal`, as
        // OpenSSH does, and not with an exit status.
        let signal = waited
            .as_ref()
            .and_then(std::os::unix::process::ExitStatusExt::signal)
            .and_then(signal_from_number);
        let status = waited
            .and_then(|s| s.code())
            .and_then(|c| u32::try_from(c).ok())
            .unwrap_or(255);
        runtime.block_on(async {
            if let Some(sig) = signal {
                let _ = handle
                    .exit_signal_request(channel, sig, false, String::new(), String::new())
                    .await;
            } else {
                let _ = handle.exit_status_request(channel, status).await;
            }
            let _ = handle.eof(channel).await;
            let _ = handle.close(channel).await;
        });
    });
    tx
}

#[cfg(not(unix))]
fn spawn_streaming(
    _command: String,
    _home: std::path::PathBuf,
    channel: ChannelId,
    handle: russh::server::Handle,
) -> std::sync::mpsc::Sender<Vec<u8>> {
    let (tx, _rx) = std::sync::mpsc::channel::<Vec<u8>>();
    tokio::spawn(async move {
        let _ = handle
            .extended_data(
                channel,
                1,
                b"the fixture's shell mode needs /bin/sh".to_vec(),
            )
            .await;
        let _ = handle.exit_status_request(channel, 127).await;
        let _ = handle.close(channel).await;
    });
    tx
}

/// The Windows answer: the fixture's shell mode needs `/bin/sh`.
///
/// The test that needs a server-side shell **skips** with this reason rather
/// than pretending that the command ran.
#[cfg(not(unix))]
fn run_shell(
    _command: &str,
    _input: &[u8],
    _home: &std::path::Path,
) -> Result<(Vec<u8>, Vec<u8>, u32), String> {
    Err("the fixture's shell mode needs /bin/sh, which this platform does not have".to_string())
}

/// The server for the tests: it exists only while a `TestServerHandle` is alive.
pub struct TestServerHandle {
    pub addr: SocketAddr,
    pub attempts: Arc<AtomicU32>,
    /// How many connections the server accepted.
    pub connections: Arc<AtomicU32>,
    /// How many authentications **succeeded**.
    ///
    /// "The browser uses the terminal's connection" is the claim that a
    /// shell **and** an SFTP channel are served by **one** authentication.
    pub authentications: Arc<AtomicU32>,
    pub logs: SharedLogs,
    shutdown: Option<russh::server::RunningServerHandle>,
    task: Option<tokio::task::JoinHandle<()>>,
    /// The watchdog's number of this fixture: it is given back when the
    /// fixture is dropped, so the watchdog stops counting it.
    stall_id: Option<u64>,
}

impl Drop for TestServerHandle {
    fn drop(&mut self) {
        if let Some(handle) = self.shutdown.take() {
            handle.shutdown("test server shut down".into());
        }
        if let Some(task) = self.task.take() {
            task.abort();
        }
        if let Some(id) = self.stall_id.take() {
            crate::stall::fixture_stopped(id);
        }
    }
}

impl TestServerHandle {
    pub fn attempts(&self) -> u32 {
        self.attempts.load(Ordering::SeqCst)
    }

    /// How many connections the server accepted so far.
    pub fn connections(&self) -> u32 {
        self.connections.load(Ordering::SeqCst)
    }

    /// How many authentications **succeeded** so far.
    pub fn authentications(&self) -> u32 {
        self.authentications.load(Ordering::SeqCst)
    }

    /// When this server last **answered** an authentication, on the process's
    /// own clock — `None` while no authentication has been accepted.
    ///
    /// [`LatencyRelay::stamp`] puts the instant in the frame the relay's
    /// flights are logged in.
    pub fn auth_answered(&self) -> Option<std::time::Instant> {
        self.logs
            .lock()
            .expect("the lock of the logs")
            .auth_answered
    }

    pub fn pty_requests(&self) -> Vec<TerminalRequest> {
        self.logs.lock().expect("the lock of the logs").pty.clone()
    }

    pub fn last_pty(&self) -> Option<TerminalRequest> {
        self.logs
            .lock()
            .expect("the lock of the logs")
            .pty
            .last()
            .cloned()
    }

    pub fn execs(&self) -> Vec<String> {
        self.logs.lock().expect("the lock of the logs").exec.clone()
    }

    pub fn shell_requests(&self) -> usize {
        self.logs.lock().expect("the lock of the logs").shell
    }

    /// The `direct-tcpip` requests the server received.
    pub fn direct_tcpip_requests(&self) -> Vec<DirectTcpipRequest> {
        self.logs
            .lock()
            .expect("the lock of the logs")
            .direct_tcpip
            .clone()
    }

    /// The remote forwards the server granted.
    pub fn remote_forwards(&self) -> Vec<(String, u16)> {
        self.logs
            .lock()
            .expect("the lock of the logs")
            .remote_forwards
            .clone()
    }

    /// The remote forwards the server was asked to cancel.
    pub fn remote_forwards_cancelled(&self) -> Vec<(String, u16)> {
        self.logs
            .lock()
            .expect("the lock of the logs")
            .remote_forwards_cancelled
            .clone()
    }

    /// What happened to the **unsolicited** forwarded channel.
    pub fn unsolicited_forwarded(&self) -> Vec<String> {
        self.logs
            .lock()
            .expect("the lock of the logs")
            .unsolicited_forwarded
            .clone()
    }

    /// The `env` requests the server received, as `NAME=VALUE`.
    pub fn env_requests(&self) -> Vec<String> {
        self.logs.lock().expect("the lock of the logs").env.clone()
    }

    /// The channels the client closed, by the number the server gave them.
    pub fn closed_channels(&self) -> Vec<u32> {
        self.logs
            .lock()
            .expect("the lock of the logs")
            .closed
            .clone()
    }
}

/// How long the fixture waits for its server to come up.
///
/// The wait is for the server's own task to hand over its handle, and that
/// task is scheduled by the runtime the test runs on: a wait without a bound
/// is a wait that a busy machine can make for ever.
const FIXTURE_START_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Raises the server on an already bound `listener`.
pub async fn spawn(options: ServerOptions, listener: TcpListener) -> TestServerHandle {
    let attempts = Arc::new(AtomicU32::new(0));
    let connections = Arc::new(AtomicU32::new(0));
    let authentications = Arc::new(AtomicU32::new(0));
    let logs: SharedLogs = Arc::new(Mutex::new(Logs::default()));

    let config = Arc::new(Config {
        keys: vec![options.host_key],
        methods: russh::MethodSet::server_supported(),
        max_auth_attempts: options.max_auth_attempts,
        preferred: options.preferred,
        // A rejection must not last; otherwise every test waits.
        auth_rejection_time: Duration::from_millis(1),
        auth_rejection_time_initial: Some(Duration::from_millis(0)),
        // **TCP_NODELAY on the accepted sockets**, and the reason is a
        // measurement: a real `sshd` sets it, and without it the fixture's
        // writes are held back by Nagle until the peer's delayed ACK arrives
        // — **40 ms** per packet on Linux. A transfer over the fixture was
        // therefore **60× slower** than the same transfer over a real server,
        // and every number read off it described the fixture's TCP stack and
        // not the program.
        //
        // The client's own socket sets it too (`engine.rs`), so the pair is
        // the pair a real connection is.
        nodelay: true,
        ..Default::default()
    });

    let mut state = TestServer {
        authorized_keys: options.authorized_keys,
        password: options.password,
        attempts: Arc::clone(&attempts),
        connections: Arc::clone(&connections),
        logs: Arc::clone(&logs),
        exec_reply: options.exec_reply,
        greeting: options.greeting,
        shell_exits_with: options.shell_exits_with,
        shell_exits_on_eof: options.shell_exits_on_eof,
        shells: Arc::new(Mutex::new(std::collections::HashSet::new())),
        shell_home: options.shell_home,
        shell_streaming: options.shell_streaming,
        stream_stdin: Arc::new(Mutex::new(std::collections::HashMap::new())),
        authorized_keys_live: options.authorized_keys_live,
        shell_runs: Arc::new(Mutex::new(std::collections::HashMap::new())),
        forwarded: Arc::new(Mutex::new(std::collections::HashSet::new())),
        keyboard_interactive: options.keyboard_interactive,
        request_agent: options.request_agent,
        agent_channel: Arc::new(Mutex::new(None)),
        agent_answer: Arc::new(Mutex::new(Vec::new())),
        kbdint_at: Arc::new(Mutex::new(0)),
        supported_methods: options.supported_methods,
        subsystem: options.subsystem,
        max_channels: options.max_channels,
        pending_channels: Arc::new(Mutex::new(std::collections::HashMap::new())),
        silent: Arc::new(Mutex::new(std::collections::HashSet::new())),
        authentications: Arc::clone(&authentications),
        remote_forward: options.remote_forward,
        unsolicited_forwarded: options.unsolicited_forwarded,
        accept_env: options.accept_env,
        exec_keeps_the_channel_open: options.exec_keeps_the_channel_open,
        sudo: options.sudo.clone(),
        stall_auth: options.stall_auth,
        answer_delay: options.answer_delay,
        forward_listeners: Arc::new(Mutex::new(std::collections::HashMap::new())),
    };

    let addr = listener.local_addr().expect("the listening address");
    // `run_on_socket` borrows both the state and the listener, so the task has to
    // own both; the `RunningServerHandle` is returned through a channel before the
    // runner is lost inside `spawn`.
    let (tx, rx) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        let runner = state.run_on_socket(config, &listener);
        let _ = tx.send(runner.handle());
        let _ = runner.await;
    });
    // The wait for the server to come up is **bounded**: a server that does not
    // start used to park the test for ever, and the only bound was the gate's
    // own six minutes. The bound is a fault with a name, not a hang.
    let shutdown = match tokio::time::timeout(FIXTURE_START_TIMEOUT, rx).await {
        Ok(Ok(handle)) => handle,
        Ok(Err(_)) => panic!("the fixture server did not start"),
        Err(_) => panic!(
            "the fixture server did not start within {} seconds",
            FIXTURE_START_TIMEOUT.as_secs()
        ),
    };

    TestServerHandle {
        addr,
        attempts,
        connections,
        authentications,
        logs,
        shutdown: Some(shutdown),
        task: Some(task),
        stall_id: Some(crate::stall::fixture_started()),
    }
}

/// Raises the server on `127.0.0.1:0`.
pub async fn start(options: ServerOptions) -> TestServerHandle {
    let listener = TcpListener::bind(("127.0.0.1", 0))
        .await
        .expect("a listener on the loopback");
    spawn(options, listener).await
}

// ---------------------------------------------------------------------------
// The latency relay
// ---------------------------------------------------------------------------

/// A loopback TCP relay that **delays every byte it carries**.
///
/// ## Why a test needs it
///
/// Because a **race** is not a test: the defect (`emt ssh --headless`
/// printed nothing while the remote's first bytes were still on their way) is
/// invisible on a loopback, where the answer arrives in a fraction of the time
/// the input takes to hit its end. The relay is the shape of the WAN the row
/// in `docs/budgets.md` is measured over — the same one `ci/latency-proxy.py`
/// builds for the runtime proofs — and it is in here because a Rust test
/// cannot start a Python program.
///
/// ## What it is and what it is not
///
/// * It delays **each direction** by `one_way`, so a connection through it has
///   a round trip of `2 * one_way`: 80 ms with 40 ms.
/// * The delay is on the **bytes**, not on the connection: the handshake, the
///   key exchange, the authentication and the shell's first output all pay it.
/// * It is **not** a bandwidth limit, and it speaks no protocol: it forwards
///   octets.
/// * It binds and forwards **only the loopback** — `127.0.0.1` and no address
///   a test could give it.
///
/// ## Why the task is owned
///
/// `Drop` aborts it: a relay no test holds is a port still being served while
/// the next test runs, and a leaked task on a runtime that should be idle is
/// the kind of thing that makes a budget number mean nothing.
pub struct LatencyRelay {
    /// The port the relay listens on — the port a test points its client at.
    port: u16,
    /// The one-way delay, kept so [`LatencyRelay::flights`] can say when the
    /// client **saw** a chunk and not merely when the relay did.
    one_way: Duration,
    task: tokio::task::JoinHandle<()>,
    /// What crossed: every chunk, with the instant the relay read it. The relay
    /// is the only place a test can see the connection the way a link sees it,
    /// so it is the place that keeps the count. See [`LatencyRelay::flights`].
    crossed: Arc<Mutex<Vec<Crossed>>>,
    started: std::time::Instant,
}

/// One chunk the relay carried, in the direction it went.
#[derive(Clone, Copy, Debug)]
struct Crossed {
    /// `true` = the client's side to the server's side.
    outbound: bool,
    millis: u128,
    bytes: usize,
}

/// One **flight**: the chunks that crossed together in one direction.
///
/// The flight is the unit a round trip is counted in, and it is the unit the
/// WAN budget row is about: two requests the client pipelines are **one**
/// outbound flight and pay the one-way delay once, while a request whose answer
/// the client waits for is a flight of its own and pays it twice. On a bare
/// loopback the two are indistinguishable; behind this relay they are not.
#[derive(Clone, Copy, Debug)]
pub struct Flight {
    /// `true` = client to server.
    pub outbound: bool,
    /// The instant the first chunk of the flight was read, since the relay.
    pub at: Duration,
    /// The bytes of the whole flight.
    pub bytes: usize,
    /// How many chunks the link carried as this one flight.
    pub chunks: usize,
}

impl LatencyRelay {
    /// Starts a relay in front of `127.0.0.1:target_port` and returns it with
    /// the port it listens on.
    pub async fn start(target_port: u16, one_way: Duration) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|e| format!("the relay could not bind: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("the relay has no address: {e}"))?
            .port();
        let counted = Arc::new(Mutex::new(Vec::new()));
        let started = std::time::Instant::now();
        let counted_for_task = Arc::clone(&counted);
        let task = tokio::spawn(async move {
            let counted = counted_for_task;
            loop {
                let Ok((client, _)) = listener.accept().await else {
                    break;
                };
                let peer = match TcpStream::connect(("127.0.0.1", target_port)).await {
                    Ok(stream) => stream,
                    Err(error) => {
                        // No silent fallback: the reason is said out loud, and
                        // the client's socket is closed with it.
                        tracing::warn!(%error, target_port, "the latency relay could not reach its target");
                        drop(client);
                        continue;
                    }
                };
                let (client_read, client_write) = client.into_split();
                let (server_read, server_write) = peer.into_split();
                tokio::spawn(relay(
                    client_read,
                    server_write,
                    one_way,
                    Arc::clone(&counted),
                    started,
                    true,
                ));
                tokio::spawn(relay(
                    server_read,
                    client_write,
                    one_way,
                    Arc::clone(&counted),
                    started,
                    false,
                ));
            }
        });
        Ok(Self {
            port,
            one_way,
            task,
            crossed: counted,
            started,
        })
    }

    /// The port the relay listens on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// When `at` crossed this relay's line, in the frame of the flights
    /// [`LatencyRelay::flights`] returns — truncated to whole milliseconds,
    /// the unit the chunks are logged in, so a milestone and a flight stamp are
    /// read the same way.
    ///
    /// `None` says the instant precedes the relay: an event from a connection
    /// this relay never carried.
    pub fn stamp(&self, at: std::time::Instant) -> Option<Duration> {
        at.checked_duration_since(self.started).map(|since| {
            Duration::from_millis(u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
        })
    }

    /// Every chunk that crossed, oldest first, each with its direction.
    pub fn chunks(&self) -> Vec<(bool, Duration, usize)> {
        self.crossed
            .lock()
            .expect("the relay's log")
            .iter()
            .map(|c| {
                (
                    c.outbound,
                    Duration::from_millis(u64::try_from(c.millis).unwrap_or(u64::MAX)),
                    c.bytes,
                )
            })
            .collect()
    }

    /// The chunks folded into **flights**: consecutive chunks that went the same
    /// way are one flight, because that is one trip across the link.
    ///
    /// A chunk *toward* the client is placed at the instant the relay was
    /// allowed to deliver it (its arrival plus the one-way delay), because that
    /// is the moment the client could act on it; a chunk away from the client is
    /// placed at the instant the client sent it. Sorting by those two is what
    /// makes a flight mean "one thing the client did before it next heard back"
    /// — a relay that ordered by arrival at itself would call a banner and a
    /// `KEXINIT` one flight merely because the server's banner happened to be
    /// sitting in the relay's buffer when the client wrote the second.
    ///
    /// A flight is the **client's** grouping of its own writes and not this
    /// relay's, because the relay reads without stopping and delivers each
    /// chunk on its own deadline — but the honesty has one limit, and it is
    /// the machine's: a chunk is logged when this task is allowed to *read* it,
    /// and a thread that is not scheduled for 300 ms wakes to find two writes
    /// a real round trip apart already sitting in the socket, and logs them in
    /// the same millisecond. The grouping is then the scheduler's, not the
    /// client's, and a flight count is not a count of waits. A test that
    /// compares two shapes of a connect has to count where the protocol
    /// separates them — see [`Logs::auth_answered`] — and not across the
    /// server's eager flush.
    pub fn flights(&self) -> Vec<Flight> {
        let guard = self.crossed.lock().expect("the relay's log");
        let mut seen: Vec<(Duration, bool, usize)> = guard
            .iter()
            .map(|chunk| {
                let at = Duration::from_millis(u64::try_from(chunk.millis).unwrap_or(u64::MAX));
                (
                    if chunk.outbound {
                        at
                    } else {
                        at + self.one_way
                    },
                    chunk.outbound,
                    chunk.bytes,
                )
            })
            .collect();
        drop(guard);
        seen.sort_by_key(|(at, _, _)| *at);
        let mut out: Vec<Flight> = Vec::new();
        for (at, outbound, bytes) in seen {
            match out.last_mut() {
                Some(flight) if flight.outbound == outbound => {
                    flight.bytes += bytes;
                    flight.chunks += 1;
                }
                _ => out.push(Flight {
                    outbound,
                    at,
                    bytes,
                    chunks: 1,
                }),
            }
        }
        out
    }

    /// How many times the client put something on the link and had to wait for
    /// the answer: the **outbound** flights.
    pub fn round_trips(&self) -> usize {
        self.flights()
            .iter()
            .filter(|flight| flight.outbound)
            .count()
    }
}

impl Drop for LatencyRelay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// One direction of the relay: read a chunk, wait out the delay, write it.
///
/// The delay is per **chunk** and not per byte, the way `ci/latency-proxy.py`
/// does it: what is being modelled is the one-way trip of a packet, and a real
/// link sends a packet at once and sees it `one_way` later.
/// One direction of the relay: read without stopping, deliver each chunk one
/// `one_way` after it arrived.
///
/// The delay is on the **delivery** and never on the **reading**, and that is the
/// whole of the instrument's honesty: a relay that sleeps before it reads again
/// can miss that the peer answered in between, and two requests the client *did*
/// wait between land in the log as one flight. So the reader logs the arrival
/// and hands the chunk to a writer that waits out the delay per chunk — the same
/// rule `ci/latency-proxy.py` keeps (one delay per chunk, not per byte), told so
/// that the two directions cannot hide each other.
async fn relay<R, W>(
    mut read: R,
    mut write: W,
    one_way: Duration,
    crossed: Arc<Mutex<Vec<Crossed>>>,
    started: std::time::Instant,
    outbound: bool,
) where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (when_ready, mut deliver) =
        tokio::sync::mpsc::unbounded_channel::<(tokio::time::Instant, Vec<u8>)>();
    let writer = tokio::spawn(async move {
        while let Some((deliver_at, bytes)) = deliver.recv().await {
            tokio::time::sleep_until(deliver_at).await;
            if write.write_all(&bytes).await.is_err() {
                break;
            }
        }
        let _ = write.shutdown().await;
    });
    let mut block = vec![0u8; 8192];
    loop {
        match read.read(&mut block).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                // Logged at the **arrival**: the stamp is when the chunk reached
                // the relay, which is when its sender put it on the wire.
                crossed.lock().expect("the relay's log").push(Crossed {
                    outbound,
                    millis: started.elapsed().as_millis(),
                    bytes: n,
                });
                if when_ready
                    .send((tokio::time::Instant::now() + one_way, block[..n].to_vec()))
                    .is_err()
                {
                    break;
                }
            }
        }
    }
    drop(when_ready);
    let _ = writer.await;
}

// ---------------------------------------------------------------------------
// Agent
//
// The whole block is under `cfg(unix)`: `tokio::net::UnixListener` does not exist
// on Windows, so a `use` without this condition would bring down the Windows
// build of the tests. On Windows the agent is tested through
// `AgentSource::NamedPipe`, which is the other transport of the same library.
// ---------------------------------------------------------------------------

#[cfg(unix)]
mod unix_agent {
    use russh::keys::{PrivateKey, PublicKey};
    use tokio::net::UnixListener;
    // ---------------------------------------------------------------------------
    // Agent (unix only: `tokio::net::UnixListener` does not exist on Windows)
    // ---------------------------------------------------------------------------

    /// A fixture SSH agent: it speaks the `ssh-agent` protocol over a unix
    /// socket, so `SSH_AUTH_SOCK` is tested without a real `ssh-agent` process.
    ///
    /// The protocol is four bytes of length (big endian) and then the body of the
    /// message: `11` = request the identities, `13` = sign. The answer to 11 is
    /// `12` with the count and the pairs (key, comment); the answer to 13 is `14`
    /// with the signature.
    pub struct TestAgent {
        pub sock_path: std::path::PathBuf,
        /// The keys that were **added** to the agent.
        added: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        task: Option<tokio::task::JoinHandle<()>>,
    }

    impl TestAgent {
        /// The keys that were added to the agent, in the order they arrived.
        ///
        /// The **fingerprint** of each one, so a test can say *which* key was
        /// left in the agent — "something was added" is not the claim.
        pub fn added(&self) -> Vec<String> {
            self.added
                .lock()
                .expect("the lock of the added keys")
                .clone()
        }
    }

    impl Drop for TestAgent {
        fn drop(&mut self) {
            if let Some(task) = self.task.take() {
                task.abort();
            }
            let _ = std::fs::remove_file(&self.sock_path);
        }
    }

    /// Raises the fixture agent with one key.
    pub async fn spawn_agent(key: PrivateKey, sock_path: std::path::PathBuf) -> TestAgent {
        let listener = UnixListener::bind(&sock_path).expect("the socket of the agent");
        let added = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let added_for_the_task = std::sync::Arc::clone(&added);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let key = key.clone();
                let added = std::sync::Arc::clone(&added_for_the_task);
                tokio::spawn(async move {
                    let _ = serve_connection(stream, key, added).await;
                });
            }
        });
        TestAgent {
            sock_path,
            added,
            task: Some(task),
        }
    }

    const AGENT_FAILURE: u8 = 5;
    const AGENT_REQUEST_IDENTITIES: u8 = 11;
    const AGENT_IDENTITIES_ANSWER: u8 = 12;
    const AGENT_SIGN_REQUEST: u8 = 13;
    const AGENT_SIGN_RESPONSE: u8 = 14;
    /// The design: *add an identity* and its answer. *Add an identity* and
    /// its answer.
    const AGENT_ADD_IDENTITY: u8 = 17;
    const AGENT_ADD_IDENTITY_SUCCESS: u8 = 18;

    /// The public key in the SSH form (`string algorithm name || key`), the way
    /// the agent sends it in the list of identities.
    fn public_key_blob(public: &PublicKey) -> Vec<u8> {
        // `PublicKey::to_bytes` already includes the algorithm name as a `string`,
        // so that is the complete blob that the agent sends — adding the name
        // before it would give a duplicate and "length invalid" while reading.
        public.to_bytes().expect("the public key is encoded")
    }

    fn put_string(buf: &mut Vec<u8>, bytes: &[u8]) {
        buf.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        buf.extend_from_slice(bytes);
    }

    fn get_string(buf: &[u8], at: &mut usize) -> Option<Vec<u8>> {
        let end = at.checked_add(4)?;
        let len = u32::from_be_bytes(buf.get(*at..end)?.try_into().ok()?) as usize;
        let stop = end.checked_add(len)?;
        let bytes = buf.get(end..stop)?.to_vec();
        *at = stop;
        Some(bytes)
    }

    async fn serve_connection(
        stream: tokio::net::UnixStream,
        key: PrivateKey,
        added: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) -> std::io::Result<()> {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = stream;
        let blob = public_key_blob(key.public_key());
        loop {
            let mut header = [0u8; 4];
            if stream.read_exact(&mut header).await.is_err() {
                return Ok(());
            }
            let len = u32::from_be_bytes(header) as usize;
            let mut body = vec![0u8; len];
            stream.read_exact(&mut body).await?;
            let mut reply: Vec<u8> = Vec::new();
            match body.first().copied() {
                Some(AGENT_REQUEST_IDENTITIES) => {
                    reply.push(AGENT_IDENTITIES_ANSWER);
                    reply.extend_from_slice(&1u32.to_be_bytes());
                    put_string(&mut reply, &blob);
                    put_string(&mut reply, b"emuterra-test-agent");
                }
                // `AddKeysToAgent` — the client asks the agent to keep a
                // key, and the agent records that it did.
                Some(AGENT_ADD_IDENTITY) => {
                    // The key arrives as **two** strings — the algorithm's name
                    // and the key's own data — and the public key blob is those
                    // two with their lengths in front of them. The fixture
                    // rebuilds that blob, because a fingerprint is what a test
                    // can compare.
                    let mut at = 1usize;
                    let algorithm = get_string(&body, &mut at);
                    let data = get_string(&body, &mut at);
                    if let (Some(algorithm), Some(data)) = (algorithm, data) {
                        let mut blob = Vec::with_capacity(algorithm.len() + data.len() + 8);
                        blob.extend_from_slice(&(algorithm.len() as u32).to_be_bytes());
                        blob.extend_from_slice(&algorithm);
                        blob.extend_from_slice(&(data.len() as u32).to_be_bytes());
                        blob.extend_from_slice(&data);
                        if let Ok(public) = PublicKey::from_bytes(&blob) {
                            added.lock().expect("the lock of the added keys").push(
                                public
                                    .fingerprint(russh::keys::ssh_key::HashAlg::Sha256)
                                    .to_string(),
                            );
                        }
                    }
                    reply.push(AGENT_ADD_IDENTITY_SUCCESS);
                }
                Some(AGENT_SIGN_REQUEST) => {
                    let mut at = 1usize;
                    let _key_blob = get_string(&body, &mut at);
                    let data = get_string(&body, &mut at).unwrap_or_default();
                    reply.push(AGENT_SIGN_RESPONSE);
                    put_string(&mut reply, &sign(&key, &data));
                }
                _ => reply.push(AGENT_FAILURE),
            }
            stream
                .write_all(&(reply.len() as u32).to_be_bytes())
                .await?;
            stream.write_all(&reply).await?;
        }
    }

    /// The signature in the SSH form (`string algorithm name || string
    /// signature`), the way `AgentClient::sign_request` expects it.
    fn sign(key: &PrivateKey, data: &[u8]) -> Vec<u8> {
        use russh::keys::signature::Signer;
        use russh::keys::ssh_key::Signature;
        let signature: Signature =
            Signer::try_sign(key, data).expect("the fixture agent signs with its own key");
        signature.try_into().expect("the signature in the SSH form")
    }
}

#[cfg(unix)]
#[allow(
    unused_imports,
    reason = "each test binary uses a different subset of the two re-exports, and neither subset is all of them"
)]
pub use unix_agent::{spawn_agent, TestAgent};
