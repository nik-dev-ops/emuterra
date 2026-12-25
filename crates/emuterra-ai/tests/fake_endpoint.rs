//! The **fake endpoint** — a local HTTP server that answers fixed bytes and
//! records what it was sent.
//!
//! "Every provider test runs against a local fake HTTP endpoint — a
//! `TcpListener` in the test crate that answers fixed bytes".
//!
//! ## The rules the fake keeps
//!
//! * **It binds `127.0.0.1:0` and nothing else.** The port is **0**, so the
//!   operating system picks a free one, and the address is the loopback — a
//!   test that reaches the network is a test that reaches a stranger's
//!   machine. `the_fake_endpoint_is_loopback_only` says so, and it reads the
//!   address the listener really got.
//! * **Every wait on it is bounded.** The read has a timeout, and the accept
//!   loop is woken by the endpoint's own `Drop` instead of waiting for ever.
//! * **It records what it was sent**, so a test can assert on the request —
//!   the header that carries the key, the body that carries the model.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// The bound of one read on a connection.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// The pause between two pieces of an answer.
///
/// It exists so that a streamed answer really arrives in **pieces**: the
/// reader gets the first event, then the second, and the decoder has to hold
/// the half-event that the chunk boundary cut in half.
const PIECE_PAUSE: Duration = Duration::from_millis(20);

/// **What the fake does** when it is asked.
///
/// The faults are **named**, because the tests that provoke them have to say
/// which fault they provoked: a test that hangs is a test that hangs for the
/// wrong reason, and a test that truncates the body is a test that proves
/// something about a truncated body and not about a short one.
///
/// The four faults these tests need:
///
/// * [`Fault::Answer`] — the answer is written, as usual;
/// * [`Fault::Hang`] — the connection is accepted, the request is read and
///   **nothing is ever written** (the server that never answers);
/// * [`Fault::Truncate`] — the body is cut after `after` bytes while the
///   `content-length` announces the whole of it (a truncated answer);
/// * and a **redirect**, which is not a fault of the body but a status and a
///   `location` header — [`FakeResponse::redirect`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Fault {
    /// The answer is written, as usual.
    #[default]
    Answer,
    /// The connection is accepted, the request is read, and **nothing is ever
    /// written**: the server that accepts a connection and then says nothing.
    Hang,
    /// The body is cut after `after` bytes, and the `content-length` header
    /// announces the **whole** body — the client sees a truncated answer.
    Truncate { after: usize },
}

/// What the fake answers.
#[derive(Debug, Clone, Default)]
pub struct FakeResponse {
    /// The status code.
    pub status: u16,
    /// The content type.
    pub content_type: String,
    /// The body.
    pub body: Vec<u8>,
    /// How many pieces the body is written in. **1** is one write.
    pub pieces: usize,
    /// The extra headers — the `location` of a redirect, for instance.
    pub headers: Vec<(String, String)>,
    /// The fault the fake provokes.
    pub fault: Fault,
}

impl FakeResponse {
    /// A JSON answer.
    pub fn json(body: &str) -> FakeResponse {
        FakeResponse {
            status: 200,
            content_type: "application/json".to_string(),
            body: body.as_bytes().to_vec(),
            pieces: 1,
            ..FakeResponse::default()
        }
    }

    /// A **server-sent events** answer.
    pub fn sse(body: &str) -> FakeResponse {
        FakeResponse {
            status: 200,
            content_type: "text/event-stream".to_string(),
            body: body.as_bytes().to_vec(),
            pieces: 1,
            ..FakeResponse::default()
        }
    }

    /// An answer that is **not** a success, with the provider's own words in
    /// the body.
    ///
    /// Each test binary compiles this module on its own, so a helper that
    /// another binary uses is dead code in this one — the `anthropic` test
    /// uses this one, the `openai` test does not.
    #[allow(dead_code)]
    pub fn error(status: u16, body: &str) -> FakeResponse {
        FakeResponse {
            status,
            content_type: "application/json".to_string(),
            body: body.as_bytes().to_vec(),
            pieces: 1,
            ..FakeResponse::default()
        }
    }

    /// **A redirect** — the status and the `location` header, and no body.
    ///
    /// It is the fault the key's path depends on: a server that answers with a
    /// `location` can send the request — and the key in its headers — to a
    /// host of its choosing.
    pub fn redirect(location: &str) -> FakeResponse {
        FakeResponse {
            status: 302,
            content_type: "text/plain".to_string(),
            body: Vec::new(),
            pieces: 1,
            headers: vec![("location".to_string(), location.to_string())],
            ..FakeResponse::default()
        }
    }

    /// A server that accepts the connection and **never answers**.
    pub fn hanging() -> FakeResponse {
        FakeResponse {
            status: 200,
            content_type: "application/json".to_string(),
            body: Vec::new(),
            pieces: 1,
            fault: Fault::Hang,
            ..FakeResponse::default()
        }
    }

    /// An answer whose body is **cut** after `after` bytes, while the
    /// `content-length` announces the whole of it.
    pub fn truncated(after: usize) -> FakeResponse {
        FakeResponse {
            status: 200,
            content_type: "application/json".to_string(),
            body: b"{\"content\":[{\"type\":\"text\",\"text\":\"Hello\"}]}".to_vec(),
            pieces: 1,
            fault: Fault::Truncate { after },
            ..FakeResponse::default()
        }
    }

    /// The answer, written in `pieces` pieces.
    pub fn in_pieces(mut self, pieces: usize) -> FakeResponse {
        self.pieces = pieces.max(1);
        self
    }
}

/// The fake endpoint.
pub struct FakeEndpoint {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    recorded: Arc<Mutex<Vec<String>>>,
    handle: Option<JoinHandle<()>>,
}

impl FakeEndpoint {
    /// Starts the fake, answering every request with `response`.
    pub fn start(response: FakeResponse) -> FakeEndpoint {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("the loopback binds");
        let address = listener.local_addr().expect("the listener has an address");
        let stop = Arc::new(AtomicBool::new(false));
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let handle = {
            let stop = Arc::clone(&stop);
            let recorded = Arc::clone(&recorded);
            thread::spawn(move || serve(listener, response, stop, recorded))
        };
        FakeEndpoint {
            address,
            stop,
            recorded,
            handle: Some(handle),
        }
    }

    /// The address the fake listens on.
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    /// The URL of a path on the fake — the base is the loopback.
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{}", self.address, path)
    }

    /// **The requests the fake was sent**, in order.
    pub fn recorded(&self) -> Vec<String> {
        self.recorded
            .lock()
            .expect("the record is not poisoned")
            .clone()
    }

    /// The last request, if there was one.
    pub fn last_request(&self) -> Option<String> {
        self.recorded().pop()
    }
}

impl Drop for FakeEndpoint {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The accept is woken by a connection to ourselves — the thread is
        // **not** left waiting for ever, and the endpoint is not left holding
        // a port.
        let _ = TcpStream::connect(self.address);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// The accept loop.
///
/// Every connection is served on its **own thread**: a connection that hangs
/// must not stop the next one, and the endpoint's own `Drop` must not wait for
/// the hang.
fn serve(
    listener: TcpListener,
    response: FakeResponse,
    stop: Arc<AtomicBool>,
    recorded: Arc<Mutex<Vec<String>>>,
) {
    for stream in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else {
            break;
        };
        let response = response.clone();
        let stop = Arc::clone(&stop);
        let recorded = Arc::clone(&recorded);
        thread::spawn(move || {
            let mut stream = stream;
            let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
            let _ = stream.set_write_timeout(Some(READ_TIMEOUT));
            if let Some(request) = read_request(&mut stream) {
                if let Ok(mut record) = recorded.lock() {
                    record.push(request);
                }
            }
            let _ = write_response(&mut stream, &response, &stop);
            let _ = stream.flush();
            let _ = stream.shutdown(std::net::Shutdown::Both);
        });
    }
}

/// Reads one request: the headers, and then the body the headers announce.
fn read_request(stream: &mut TcpStream) -> Option<String> {
    let mut buffer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 1024];
    let header_end = loop {
        if let Some(at) = find(&buffer, b"\r\n\r\n") {
            break at + 4;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            Err(_) => return None,
        }
    };
    let headers = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let length = content_length(&headers);
    while buffer.len() < header_end + length {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }
    Some(String::from_utf8_lossy(&buffer).to_string())
}

/// The `content-length` a request's headers announce.
fn content_length(headers: &str) -> usize {
    for line in headers.lines() {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                return value.trim().parse().unwrap_or(0);
            }
        }
    }
    0
}

/// The place of a byte pattern in a buffer.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|&at| &haystack[at..at + needle.len()] == needle)
}

/// Writes the answer, in the pieces the response asks for.
///
/// The three faults are honoured **here**: a hang writes **nothing at all**
/// (not even the head — a head with a `content-length` of zero is a complete
/// answer, and the client would not wait), a truncated body writes the head
/// with the **whole** length and then only a part of the body, and the
/// redirect's `location` header is written with the head.
fn write_response(
    stream: &mut TcpStream,
    response: &FakeResponse,
    stop: &AtomicBool,
) -> std::io::Result<()> {
    if response.fault == Fault::Hang {
        // The server that never answers: the connection is open, the request
        // was read, and **not one byte** comes back. The wait ends when the
        // endpoint is dropped, so the thread does not outlive the test.
        while !stop.load(Ordering::SeqCst) {
            thread::sleep(PIECE_PAUSE);
        }
        return Ok(());
    }

    let mut head = format!(
        "HTTP/1.1 {} {}\r\ncontent-type: {}\r\ncontent-length: {}\r\nconnection: close\r\n",
        response.status,
        reason(response.status),
        response.content_type,
        response.body.len()
    );
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;

    if let Fault::Truncate { after } = response.fault {
        let cut = after.min(response.body.len());
        stream.write_all(&response.body[..cut])?;
        stream.flush()?;
        // The connection is closed with the body half written: the
        // `content-length` announces more than there is.
        return Ok(());
    }

    let pieces = response.pieces.max(1);
    let size = response.body.len().div_ceil(pieces);
    let mut at = 0;
    for piece in 0..pieces {
        if at >= response.body.len() {
            break;
        }
        let end = (at + size).min(response.body.len());
        stream.write_all(&response.body[at..end])?;
        stream.flush()?;
        at = end;
        if piece + 1 < pieces {
            thread::sleep(PIECE_PAUSE);
        }
    }
    Ok(())
}

/// The reason phrase of a status.
fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        302 => "Found",
        400 => "Bad Request",
        401 => "Unauthorized",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "Answer",
    }
}

/// The fake endpoint binds the **loopback** and nothing else.
///
/// The claim is about the address the listener **really got**, not about the
/// address the code asked for: a fake that bound `0.0.0.0` would be reachable
/// from the network, and a test that used it would be a test that reaches the
/// network.
#[test]
fn the_fake_endpoint_is_loopback_only() {
    let fake = FakeEndpoint::start(FakeResponse::json("{}"));
    let address = fake.address();
    assert!(
        address.ip().is_loopback(),
        "the fake endpoint listens on {address} — it has to be the loopback, so that a test \
         never reaches the network"
    );
    assert_eq!(address.ip(), Ipv4Addr::LOCALHOST);
    assert_ne!(
        address.port(),
        0,
        "the port is 0 in the request and a real one in the answer"
    );
}

/// The fake can answer with a **redirect** — a status and a `location`.
///
/// The claim is on the bytes the fake wrote: a redirect that the fake cannot
/// produce is a redirect that no test can be written against.
#[test]
fn the_fake_can_answer_with_a_redirect() {
    let fake = FakeEndpoint::start(FakeResponse::redirect("http://127.0.0.1:1/v1/messages"));
    let mut stream = TcpStream::connect(fake.address()).expect("the fake accepts");
    stream
        .write_all(b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: 0\r\n\r\n")
        .expect("the request is written");
    let mut answer = String::new();
    stream
        .set_read_timeout(Some(READ_TIMEOUT))
        .expect("the read is bounded");
    let _ = stream.read_to_string(&mut answer);
    assert!(
        answer.starts_with("HTTP/1.1 302 Found"),
        "the status is not the redirect's: {answer}"
    );
    assert!(
        answer
            .to_lowercase()
            .contains("location: http://127.0.0.1:1/v1/messages"),
        "the redirect has no location: {answer}"
    );
}

/// The fake can **hang** — accept the connection and never answer.
///
/// The claim is that the connection is open and that **not one byte** comes
/// back: a fake that wrote a head with a `content-length` of zero would answer
/// the client, and the test of a timeout would prove nothing.
#[test]
fn the_fake_can_hang() {
    let fake = FakeEndpoint::start(FakeResponse::hanging());
    let mut stream = TcpStream::connect(fake.address()).expect("the fake accepts");
    stream
        .write_all(b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: 0\r\n\r\n")
        .expect("the request is written");
    stream
        .set_read_timeout(Some(Duration::from_millis(300)))
        .expect("the read is bounded");
    let mut answer = Vec::new();
    let read = stream.read_to_end(&mut answer);
    assert!(
        read.is_err() || answer.is_empty(),
        "the hanging fake answered something: {}",
        String::from_utf8_lossy(&answer)
    );
}

/// The fake can answer with a **truncated body** — the head announces the
/// whole of it and only a part is written.
#[test]
fn the_fake_can_truncate_the_body() {
    let fake = FakeEndpoint::start(FakeResponse::truncated(5));
    let mut stream = TcpStream::connect(fake.address()).expect("the fake accepts");
    stream
        .write_all(b"POST /v1/messages HTTP/1.1\r\nhost: x\r\ncontent-length: 0\r\n\r\n")
        .expect("the request is written");
    let mut answer = String::new();
    stream
        .set_read_timeout(Some(READ_TIMEOUT))
        .expect("the read is bounded");
    let _ = stream.read_to_string(&mut answer);
    let announced = answer
        .to_lowercase()
        .split_once("content-length: ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .and_then(|n| n.parse::<usize>().ok())
        .expect("the head announces a length");
    assert!(
        announced > 5,
        "the head does not announce the whole body: {answer}"
    );
    assert!(answer.ends_with("{\"con"), "the body was not cut: {answer}");
}
