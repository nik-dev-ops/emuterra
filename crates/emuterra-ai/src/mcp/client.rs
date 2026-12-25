//! The MCP **client** — the other half of the listener.
//!
//! ## Why this module exists
//!
//! Because the network transport was **half** a transport: the window could
//! start a listener (`ai.mcp.transport = "listen"`, `ai.mcp.listen`), and the
//! command line could not **reach** it — `emt mcp` wanted `--stdio` and
//! said in its own help that it opened no socket. A listener that only the
//! program that started it can talk to is a listener with no client.
//!
//! ## What it speaks
//!
//! The **Streamable HTTP** transport of the MCP specification, which is what
//! [`listen`] serves: a `POST` with a JSON-RPC message in the body, and the
//! answer in the body of the response. The path is `/mcp` (the listener
//! answers `/` as well), and the `Authorization: Bearer` header carries the
//! token when the store holds one.
//!
//! ## The socket
//!
//! The client opens **no socket of its own**: the request goes through the
//! crate's own HTTP client ([`crate::http`]), which is the **AI's** edge and
//! not the MCP server's. The rule of the module — *the socket lives in the
//! listener and nowhere else* — is the crate's own
//! (`tests/mcp.rs::the_socket_lives_only_in_the_listener`), and a client that
//! dialled the listener by hand would break it.

use crate::http::{HttpClient, HttpRequest, UreqClient};

/// The path the client posts to.
///
/// The listener answers `/` and `/mcp` (see [`listen`]), and `/mcp` is the
/// one the specification names, so it is the one this client uses.
pub const PATH_MCP: &str = "/mcp";

/// How long the client waits for the listener, in milliseconds.
const TIMEOUT_MS: u64 = 30_000;

/// The MCP client — one request at a time over HTTP.
pub struct Client {
    /// The URL the request goes to.
    url: String,
    /// The bearer token, when the store holds one.
    token: Option<String>,
    /// The HTTP client the request goes through.
    http: UreqClient,
}

impl Client {
    /// The client for this URL.
    ///
    /// The URL is the listener's own: `http://127.0.0.1:7737`. The scheme
    /// must be `http` — this transport is plain HTTP, and a URL that asks for
    /// `https` is refused with a sentence that says why, because a client
    /// that quietly spoke plain HTTP to an `https` URL would be a client that
    /// lied to the person.
    pub fn new(url: &str, token: Option<String>) -> Result<Client, String> {
        let rest = url
            .strip_prefix("http://")
            .ok_or_else(|| {
                format!(
                    "`{url}` is not an address this client can reach: the URL has to start \
                     with `http://` (this transport is plain HTTP)"
                )
            })?
            .trim_end_matches('/');
        let (authority, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, PATH_MCP),
        };
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => {
                let port = port.parse::<u16>().map_err(|_| {
                    format!("`{url}` does not name a port: the port has to be a number")
                })?;
                (host, port)
            }
            // A URL without a port is the port the protocol's own default
            // names — and the listener's own default is 7737.
            None => (authority, 7737),
        };
        if host.is_empty() {
            return Err(format!("`{url}` does not name a host"));
        }
        let path = if path.is_empty() { PATH_MCP } else { path };
        Ok(Client {
            url: format!("http://{host}:{port}{path}"),
            token: token.filter(|value| !value.is_empty()),
            http: UreqClient::new(TIMEOUT_MS),
        })
    }

    /// The address the client talks to — for the messages that name it.
    pub fn address(&self) -> String {
        self.url.trim_start_matches("http://").to_string()
    }

    /// Sends one JSON-RPC message and hands back the **body** of the answer.
    ///
    /// The body is the JSON-RPC message the server sent — a result or an
    /// error — and nothing else: the status line and the headers are the
    /// transport's own business, and a client that printed them would put
    /// noise into the caller's protocol.
    ///
    /// A **notification** is answered with an empty body (the listener's 202),
    /// and so is this: a notification has no answer.
    pub fn send(&self, message: &str) -> Result<String, String> {
        let mut headers = vec![("Content-Type".to_string(), "application/json".to_string())];
        if let Some(token) = &self.token {
            headers.push(("Authorization".to_string(), format!("Bearer {token}")));
        }
        let mut response = self
            .http
            .post(&HttpRequest {
                url: self.url.clone(),
                headers,
                body: message.as_bytes().to_vec(),
            })
            .map_err(|error| format!("the MCP server could not be reached: {error}"))?;
        let status = response.status;
        let body = response
            .read_to_string()
            .map_err(|error| format!("the answer could not be read: {error}"))?;
        if !(200..300).contains(&status) {
            return Err(format!(
                "the MCP server answered with the status {status}: {}",
                body.trim()
            ));
        }
        Ok(body.trim().to_string())
    }
}

impl std::fmt::Debug for Client {
    /// The **token is never printed**: it is a secret, and a `Debug` ends up
    /// in a test failure and in a log line.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("url", &self.url)
            .field("token", &self.token.as_ref().map(|_| "***"))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::Client;

    #[test]
    fn the_url_names_the_address_and_the_path() {
        let client = Client::new("http://127.0.0.1:7737", None).expect("the URL");
        assert_eq!(client.address(), "127.0.0.1:7737/mcp");
    }

    #[test]
    fn a_url_without_a_path_posts_to_the_mcp_path() {
        let client = Client::new("http://127.0.0.1:9000/", None).expect("the URL");
        assert_eq!(client.address(), "127.0.0.1:9000/mcp");
    }

    #[test]
    fn an_https_url_is_refused_with_a_reason() {
        let error = Client::new("https://127.0.0.1:7737", None).expect_err("https is refused");
        assert!(
            error.contains("http://"),
            "the sentence says what the URL has to look like: {error}"
        );
    }
}
