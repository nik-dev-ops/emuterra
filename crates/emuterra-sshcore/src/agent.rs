//! The SSH agent: the link to it, the key that is left in it, and the channel
//! that hands it to a remote host.
//!
//! ## Three things, and why they are in one module
//!
//! * **the agent itself** — a unix socket, a Windows named pipe, or
//!   `SSH_AUTH_SOCK`;
//! * **`AddKeysToAgent`** — whether the key that was used is *left* in the
//!   agent, and with which constraint;
//! * **agent forwarding** — the `auth-agent@openssh.com` channel, which is a
//!   signing oracle handed to a remote host.
//!
//! They are one module because they are **one** agent: a program that opened
//! the agent in two ways would have two answers to "is the agent there", and
//! the second answer would be the one a remote host could reach.
//!
//! ## Forwarding is fail-closed
//!
//! The channel that hands out the agent is opened **only** when a decider says
//! so, and the absence of a decider means **no**. There is no "the program did
//! not think about it, so allow it": a default that opens a signing oracle to
//! every host that asks for one is not a default, it is a hole.

use std::path::PathBuf;
use std::time::Duration;

use russh::keys::agent::client::AgentClient;
use russh::keys::agent::{AgentIdentity, Constraint};
use russh::keys::{HashAlg, PrivateKey, PublicKey};
use tokio::io::{AsyncRead, AsyncWrite};

/// How long **one exchange** with the agent may take.
///
/// The agent is **local** — a unix socket or a Windows named pipe — and this
/// is a constant of the agent protocol of this crate, not a product setting:
/// the product's connect timeout bounds the **network to the host**, and the
/// agent is not on that network.
///
/// ## Why the bound is there
///
/// The Windows agent is opened by a **loop**: a pipe that is busy is tried
/// again every 50 ms, for as long as the pipe stays busy. An agent that is
/// stuck therefore held the connect for ever — the connect waited for an agent
/// that was not going to answer, and the only bound was the gate's own six
/// minutes. The bound turns that wait into a **timeout**: the connect says
/// that the agent did not answer and goes on without it.
const AGENT_EXCHANGE_TIMEOUT: Duration = Duration::from_secs(10);

/// A stream that is both readable and writable — the agent's socket and the
/// forwarded channel.
///
/// ## Why a trait and not `dyn AsyncRead + AsyncWrite`
///
/// A trait object may have **one** non-auto trait, and `AsyncRead` and
/// `AsyncWrite` are two. The seam is therefore a trait with both of them as
/// supertraits, and every stream that is readable and writable implements it
/// for free — the same shape as `engine::HopStream`.
pub trait DuplexStream: AsyncRead + AsyncWrite + Send + Unpin {}

impl<T> DuplexStream for T where T: AsyncRead + AsyncWrite + Send + Unpin {}

use crate::error::SshError;

/// Where the SSH agent is taken from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentSource {
    /// From `SSH_AUTH_SOCK` (Unix) or `\\.\pipe\openssh-ssh-agent` (Windows 1809+).
    Environment,
    /// An explicit path to the unix socket.
    UnixSocket(PathBuf),
    /// The name of a windows named pipe, e.g. `openssh-ssh-agent`.
    NamedPipe(String),
}

/// What happens to the key that was used.
///
/// ## Why this enum is **here** and not in the config crate
///
/// Because the four words are the **engine's** decision and the engine is this
/// crate: `emuterra-sshconf` reads the directive and hands the word on, and
/// the program that *acts* on it is the one that has to say what it means. A
/// second enum with the same four values in the config crate would be a second
/// answer to "what does `AddKeysToAgent yes` mean".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AddKeysPolicy {
    /// Leave the agent alone — the default, and OpenSSH's.
    #[default]
    No,
    /// Ask the person before the key is left in the agent.
    Ask,
    /// Leave the key in the agent with the **confirm** constraint: the agent
    /// asks before **every** use of it.
    Confirm,
    /// Leave the key in the agent.
    Yes,
}

impl AddKeysPolicy {
    /// The word the config spells it with.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Ask => "ask",
            Self::Confirm => "confirm",
            Self::Yes => "yes",
        }
    }

    /// The policy a word names.
    ///
    /// **An unknown word is `no`**, and not a yes: a directive nobody
    /// understands must not put a key into an agent.
    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "ask" => Self::Ask,
            "confirm" => Self::Confirm,
            "yes" | "true" | "on" => Self::Yes,
            _ => Self::No,
        }
    }
}

/// The Windows OpenSSH agent's well-known named pipe.
///
/// `\\.\pipe\openssh-ssh-agent` is the name Windows' own OpenSSH client uses
/// (`ssh.exe` on Windows 1809+), so "the agent, from the environment" means
/// exactly this on Windows — the counterpart of `SSH_AUTH_SOCK` on Unix.
#[cfg(windows)]
const WINDOWS_DEFAULT_AGENT_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";

/// The link to the agent. A unix socket, a windows named pipe and `SSH_AUTH_SOCK`
/// are three shapes of the same thing: `AgentClient::dynamic` puts them in one
/// type, so the business logic has no `cfg`.
pub(crate) type BoxedAgentClient =
    AgentClient<Box<dyn russh::keys::agent::client::AgentStream + Send + Unpin + 'static>>;

/// The connection to the agent.
pub(crate) struct AgentConnection {
    pub(crate) client: BoxedAgentClient,
}

impl AgentConnection {
    /// Opens the agent.
    pub(crate) async fn open(source: &AgentSource) -> Result<Self, SshError> {
        let error = |e: russh::keys::Error| SshError::Agent(e.to_string());
        let client = match tokio::time::timeout(AGENT_EXCHANGE_TIMEOUT, async {
            Ok(match source {
                // russh has **no** `connect_env` on Windows: that function lives
                // inside `#[cfg(unix)] impl AgentClient<UnixStream>` together with
                // `connect_uds`. Windows offers `connect_named_pipe` (and Pageant),
                // and the OpenSSH agent there listens on a well-known pipe, so that
                // is what `Environment` means on Windows. Verified by building this
                // crate for `x86_64-pc-windows-msvc`, where naming `connect_env`
                // unconditionally is `error[E0599]`.
                #[cfg(unix)]
                AgentSource::Environment => AgentClient::connect_env().await.map_err(error)?,
                #[cfg(windows)]
                AgentSource::Environment => {
                    AgentClient::connect_named_pipe(WINDOWS_DEFAULT_AGENT_PIPE)
                        .await
                        .map_err(error)?
                }
                // `connect_uds` is Unix-only for the same reason as `connect_env`.
                #[cfg(unix)]
                AgentSource::UnixSocket(path) => {
                    AgentClient::connect_uds(path).await.map_err(error)?
                }
                #[cfg(not(unix))]
                AgentSource::UnixSocket(path) => {
                    // A unix socket is an agent transport Unix has and Windows does
                    // not; the message names the platform rather than silently
                    // falling through to `Environment`.
                    return Err(SshError::Agent(format!(
                        "the unix socket {path:?} is a Unix-only agent transport"
                    )));
                }
                #[cfg(windows)]
                AgentSource::NamedPipe(name) => {
                    AgentClient::connect_named_pipe(name).await.map_err(error)?
                }
                #[cfg(not(windows))]
                AgentSource::NamedPipe(name) => {
                    // A Windows named pipe has nothing to open on Unix; the message
                    // names the platform instead of silently falling to `Environment`.
                    return Err(SshError::Agent(format!(
                        "named pipe {name:?} is a Windows-only agent transport"
                    )));
                }
            })
        })
        .await
        {
            Ok(Ok(client)) => client,
            Ok(Err(error)) => return Err(error),
            Err(_) => {
                return Err(SshError::Timeout {
                    what: "the SSH agent did not answer",
                })
            }
        };
        Ok(Self {
            client: client.dynamic(),
        })
    }

    /// The identities the agent holds.
    pub(crate) async fn identities(&mut self) -> Result<Vec<AgentIdentity>, SshError> {
        bounded(
            "the SSH agent did not answer",
            self.client.request_identities(),
        )
        .await
    }
}

/// Awaits one exchange with the agent, or gives up.
///
/// The bound is [`AGENT_EXCHANGE_TIMEOUT`], and the reason is the one written
/// there: an agent that does not answer must not hold the connect for ever.
async fn bounded<T>(
    what: &'static str,
    future: impl std::future::Future<Output = Result<T, russh::keys::Error>>,
) -> Result<T, SshError> {
    bounded_within(AGENT_EXCHANGE_TIMEOUT, what, future).await
}

/// The same, with the bound said by the caller.
///
/// The bound is a parameter so that the bound itself can be **proved**: a
/// test that waits ten seconds to learn that a wait is bounded is a test that
/// nobody runs.
async fn bounded_within<T>(
    bound: Duration,
    what: &'static str,
    future: impl std::future::Future<Output = Result<T, russh::keys::Error>>,
) -> Result<T, SshError> {
    match tokio::time::timeout(bound, future).await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(error)) => Err(SshError::Agent(error.to_string())),
        Err(_) => Err(SshError::Timeout { what }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bound of the agent's exchange is a bound: an agent that never
    /// answers must not hold the caller for ever.
    #[tokio::test]
    async fn an_agent_that_does_not_answer_gives_a_timeout() {
        let error = bounded_within(
            Duration::from_millis(50),
            "the SSH agent did not answer",
            std::future::pending::<Result<(), russh::keys::Error>>(),
        )
        .await
        .expect_err("an agent that never answers must not wait for ever");
        assert!(
            matches!(
                error,
                SshError::Timeout {
                    what: "the SSH agent did not answer"
                }
            ),
            "{error:?}"
        );
    }

    /// An agent that answers is answered to.
    #[tokio::test]
    async fn an_agent_that_answers_gives_its_answer() {
        let answer = bounded_within(
            Duration::from_secs(1),
            "the SSH agent did not answer",
            async { Ok(7u8) },
        )
        .await
        .expect("the answer of the agent");
        assert_eq!(answer, 7);
    }
}

/// The public keys the **ssh-agent** holds, in OpenSSH's one-line form.
///
/// ## Why this is a public function
///
/// Because the agent's connection is **this crate's**: `russh`'s client is not
/// nameable from `emuterra-core`, which must not depend on `russh` directly.
/// The host panel has to answer "does the agent already hold this key?", and
/// the agent is the only one that knows.
///
/// ## The comment is dropped, and the caller drops it again
///
/// The one-line form is `ssh-ed25519 AAAA… comment`, and the comment is not
/// part of the key: the agent may hold `alice@laptop` while the file on disk
/// says `bob@desktop` for the very same key. The caller compares the first
/// two fields, and this function hands over the whole line so that the caller
/// can decide what to compare.
pub async fn agent_keys(source: &AgentSource) -> Result<Vec<String>, SshError> {
    let mut connection = AgentConnection::open(source).await?;
    let identities = connection.identities().await?;
    Ok(identities
        .iter()
        .filter_map(|identity| identity.public_key().to_openssh().ok())
        .collect())
}

/// Signs the challenge with the agent — the only exit of a key that does not
/// pass through our `Password` type, because the key never touches our memory.
pub(crate) struct AgentSigner<'a> {
    pub(crate) agent: &'a mut AgentConnection,
}

/// `auth::Signer` wants an error that arises from `russh::SendError`, and
/// `SendError` carries only `()` — we turn it into an `AgentError` with a
/// readable reason.
#[derive(Debug)]
pub(crate) struct AgentError(String);

impl std::fmt::Display for AgentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<russh::SendError> for AgentError {
    fn from(_: russh::SendError) -> Self {
        Self("the SSH agent connection closed mid-signature".to_string())
    }
}

impl russh::Signer for AgentSigner<'_> {
    type Error = AgentError;

    async fn auth_sign(
        &mut self,
        key: &AgentIdentity,
        hash_alg: Option<HashAlg>,
        to_sign: Vec<u8>,
    ) -> Result<Vec<u8>, Self::Error> {
        // The bound is the agent's own (`AGENT_EXCHANGE_TIMEOUT`): an agent that
        // does not answer must not hold the authentication for ever.
        bounded(
            "the SSH agent did not answer",
            self.agent.client.sign_request(key, hash_alg, to_sign),
        )
        .await
        .map_err(|error| AgentError(error.to_string()))
    }
}

/// Leaves the key in the agent (`AddKeysToAgent`).
///
/// ## What it does and does not do
///
/// It **adds** the key and nothing else: it does not remove anything, it does
/// not unlock the agent, and it does not change the key's own file. A key that
/// is already in the agent is added again — the agent is the one that decides
/// what to do with a duplicate, and this program does not keep a list of what
/// the agent holds.
///
/// The `confirm` constraint is the `AddKeysToAgent confirm` of `ssh_config(5)`:
/// the agent asks before **every** use of the key.
pub async fn add_key_to_agent(
    source: &AgentSource,
    key: &PrivateKey,
    confirm: bool,
) -> Result<(), SshError> {
    let mut connection = AgentConnection::open(source).await?;
    let constraints: Vec<Constraint> = if confirm {
        vec![Constraint::Confirm]
    } else {
        Vec::new()
    };
    bounded(
        "the SSH agent did not answer",
        connection.client.add_identity(key, &constraints),
    )
    .await
}
/// The **stream** of the agent, for the forwarding channel.
///
/// ## Why a raw stream and not the agent client
///
/// Because the forwarded channel is a **byte pipe**: the remote end speaks the
/// agent protocol over it, and the bytes are copied verbatim. The agent client
/// would parse the messages on this side and re-frame them, and a protocol
/// this program does not implement (the agent's extensions) would be dropped
/// instead of passed on.
pub(crate) async fn open_agent_stream(
    source: &AgentSource,
) -> Result<Box<dyn DuplexStream>, SshError> {
    match source {
        #[cfg(unix)]
        AgentSource::Environment => {
            let path = std::env::var_os("SSH_AUTH_SOCK").ok_or_else(|| {
                SshError::Agent("SSH_AUTH_SOCK is not set, so there is no agent".to_string())
            })?;
            connect_unix(&PathBuf::from(path)).await
        }
        #[cfg(windows)]
        AgentSource::Environment => connect_pipe(WINDOWS_DEFAULT_AGENT_PIPE).await,
        #[cfg(unix)]
        AgentSource::UnixSocket(path) => connect_unix(path).await,
        #[cfg(not(unix))]
        AgentSource::UnixSocket(path) => Err(SshError::Agent(format!(
            "the unix socket {path:?} is a Unix-only agent transport"
        ))),
        #[cfg(windows)]
        AgentSource::NamedPipe(name) => connect_pipe(name).await,
        #[cfg(not(windows))]
        AgentSource::NamedPipe(name) => Err(SshError::Agent(format!(
            "named pipe {name:?} is a Windows-only agent transport"
        ))),
    }
}

/// Connects to a unix socket and hands back the stream.
#[cfg(unix)]
async fn connect_unix(path: &std::path::Path) -> Result<Box<dyn DuplexStream>, SshError> {
    let stream = tokio::net::UnixStream::connect(path)
        .await
        .map_err(|e| SshError::Agent(format!("the agent socket {}: {e}", path.display())))?;
    Ok(Box::new(stream))
}

/// Connects to a Windows named pipe and hands back the stream.
#[cfg(windows)]
async fn connect_pipe(name: &str) -> Result<Box<dyn DuplexStream>, SshError> {
    use tokio::net::windows::named_pipe::ClientOptions;
    let pipe = ClientOptions::new()
        .open(name)
        .map_err(|e| SshError::Agent(format!("the agent pipe {name}: {e}")))?;
    Ok(Box::new(pipe))
}

/// The two halves of a forwarding: the channel and the agent.
///
/// The proxy is **two** copies, one in each direction, and both are
/// independent: the remote end may ask for a signature long after the channel
/// was opened, and the agent may answer a request the remote end made first.
pub(crate) async fn proxy_agent(
    channel: impl AsyncRead + AsyncWrite + Send + Unpin + 'static,
    agent: Box<dyn DuplexStream>,
) {
    let (mut channel_read, mut channel_write) = tokio::io::split(channel);
    let (mut agent_read, mut agent_write) = tokio::io::split(agent);
    let to_agent = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut channel_read, &mut agent_write).await;
    });
    let to_channel = tokio::spawn(async move {
        let _ = tokio::io::copy(&mut agent_read, &mut channel_write).await;
    });
    let _ = to_agent.await;
    let _ = to_channel.await;
}

/// The public key of an identity, whatever shape it has.
pub(crate) fn public_of(identity: &AgentIdentity) -> PublicKey {
    match identity {
        AgentIdentity::PublicKey { key, .. } => key.clone(),
        AgentIdentity::Certificate { certificate, .. } => {
            PublicKey::new(certificate.public_key().clone(), "")
        }
    }
}

/// Who decides whether the agent is **forwarded** to the remote host.
///
/// ## Why it is a trait and not a flag
///
/// Because the answer is **three-valued** — no, ask, yes — and the "ask" needs a
/// person: the question is asked from the connect thread and the answer has to
/// arrive before the channel can be opened. A `bool` could not carry the third
/// value, and a `bool` that defaulted to `true` would hand a signing oracle to
/// every host that asked for one.
///
/// ## The rule is **fail-closed**
///
/// A decider that is not there (`None`) means **no**. There is no "the program
/// did not think about it, so allow it" — the default of a channel that hands
/// out a signing oracle has to be the closed one.
pub trait AgentForwardDecider: Send + Sync {
    /// Whether the agent may be forwarded to `host`.
    fn allow(&self, host: &str) -> bool;

    /// The sentence for a refusal — the status strip shows it.
    fn refusal(&self, host: &str) -> String {
        format!("the agent is not forwarded to {host}")
    }

    /// Told that the agent was **not** forwarded, and why.
    ///
    /// ## Why the reason is **given** and not only kept
    ///
    /// Because the sentence is the answer to "what happened", and the person
    /// who asked for a session on that host is the one who needs it: a
    /// program on the host that wanted the agent got an error, and the shell
    /// they opened carries on. The default does nothing — a decider that only
    /// answers the question has nothing to say about the answer.
    fn refused(&self, _host: &str, _reason: &str) {}
}

/// Who decides whether the key that was used is **left in the agent**.
///
/// The same shape as [`AgentForwardDecider`] and for the same reason: the
/// question may have to be asked, and the answer comes from a person.
pub trait AgentAddDecider: Send + Sync {
    /// Whether the key at `path` may be left in the agent.
    fn allow(&self, path: &str) -> bool;

    /// The sentence for a refusal.
    fn refusal(&self, path: &str) -> String {
        format!("the key {path} was not left in the agent")
    }
}
