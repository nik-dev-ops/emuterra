//! The **transport's** own tests — over a **real socket**, on the loopback.
//!
//! The bytes travel over a `TcpListener` on `127.0.0.1:0`, so the transport is
//! exercised the way the product uses it: a request on the wire and an answer
//! on the wire. Nothing here reaches the outside world, and no host is
//! contacted.

use emuterra_update::{FetchError, Transport};
use emuterra_update_http::HttpTransport;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::time::Duration;

/// Serves one answer on the loopback and returns the URL of it.
///
/// The server answers with the bytes it is given and then closes the
/// connection — which is what a file server does.
fn serve(answer: &'static [u8]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("the loopback is bindable");
    let port = listener
        .local_addr()
        .expect("the listener has an address")
        .port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            // The request is read first, so the client is not answered while
            // it is still writing.
            let mut buffer = [0u8; 1024];
            let _ = stream.read(&mut buffer);
            let _ = stream.write_all(answer);
            let _ = stream.flush();
        }
    });
    format!("http://127.0.0.1:{port}/stable/manifest.json")
}

/// The transport reads the body the server sent.
#[test]
fn the_transport_reads_the_body_the_server_sent() {
    let url = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello");
    let body = HttpTransport::with_default_timeout()
        .get(&url)
        .expect("the answer is read");
    assert_eq!(body, b"hello");
}

/// A status that is not a success is **data**, not a fault of the transport.
#[test]
fn a_status_that_is_not_a_success_is_named() {
    let url = serve(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
    let error = HttpTransport::with_default_timeout()
        .get(&url)
        .expect_err("a 404 is not a body");
    match error {
        FetchError::Status { status, .. } => assert_eq!(status, 404),
        other => panic!("a status is not another kind of failure: {other:?}"),
    }
}

/// A body that ends when the connection ends is read whole.
#[test]
fn a_body_without_a_length_is_read_until_the_connection_ends() {
    let url = serve(b"HTTP/1.1 200 OK\r\n\r\nthe whole body");
    let body = HttpTransport::with_default_timeout()
        .get(&url)
        .expect("the answer is read");
    assert_eq!(body, b"the whole body");
}

/// A **chunked** body is put back together.
#[test]
fn a_chunked_body_is_put_back_together() {
    let url = serve(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n",
    );
    let body = HttpTransport::with_default_timeout()
        .get(&url)
        .expect("the answer is read");
    assert_eq!(body, b"hello world");
}

/// An answer that is **not HTTP** is refused with a sentence.
#[test]
fn an_answer_that_is_not_http_is_refused() {
    let url = serve(b"this is not a status line\r\n\r\n");
    let error = HttpTransport::with_default_timeout()
        .get(&url)
        .expect_err("a body that is not HTTP is not an answer");
    match error {
        FetchError::Transport { message, .. } => {
            assert!(
                message.contains("HTTP"),
                "the sentence says what is wrong: {message}"
            )
        }
        other => panic!("a malformed answer is a transport fault: {other:?}"),
    }
}

/// A body that is **shorter** than the length it announced is refused.
#[test]
fn a_body_that_is_shorter_than_it_announced_is_refused() {
    let url = serve(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nshort");
    let error = HttpTransport::with_default_timeout()
        .get(&url)
        .expect_err("a truncated body is not a body");
    match error {
        FetchError::Transport { message, .. } => assert!(
            message.contains("shorter"),
            "the sentence says what is wrong: {message}"
        ),
        other => panic!("a truncated body is a transport fault: {other:?}"),
    }
}

/// An **`https://` URL** is refused with a sentence — never fetched in the
/// clear — by a build without the `tls` feature. A build with it (the window
/// turns it on, and a workspace build unifies the feature) fetches https; that
/// half is the next test.
#[cfg(not(feature = "tls"))]
#[test]
fn an_https_url_is_refused_with_a_sentence() {
    let error = HttpTransport::with_default_timeout()
        .get("https://updates.example.invalid/stable/manifest.json")
        .expect_err("this transport does not speak https");
    match error {
        FetchError::Transport { message, .. } => {
            assert!(
                message.contains("plain HTTP"),
                "the sentence says why: {message}"
            );
            assert!(
                message.contains("signature"),
                "and it says where the trust is: {message}"
            );
        }
        other => panic!("a scheme this transport does not speak is a transport fault: {other:?}"),
    }
}

/// A URL that is not a URL is refused with a sentence.
#[test]
fn a_url_that_is_not_a_url_is_refused() {
    let error = HttpTransport::with_default_timeout()
        .get("not a url")
        .expect_err("this is not a URL");
    match error {
        FetchError::Transport { message, .. } => assert!(
            message.contains("http://"),
            "the sentence says what is wanted: {message}"
        ),
        other => panic!("a URL that is not one is a transport fault: {other:?}"),
    }
}

/// A host that cannot be reached is a transport fault and not a status.
#[test]
fn a_host_that_cannot_be_reached_is_a_transport_fault() {
    // The port 1 on the loopback: nothing listens there.
    let error = HttpTransport::new(Duration::from_millis(500))
        .get("http://127.0.0.1:1/manifest.json")
        .expect_err("nothing listens there");
    match error {
        FetchError::Transport { message, .. } => assert!(
            message.contains("connect"),
            "the sentence says what failed: {message}"
        ),
        other => panic!("a host that is not there is a transport fault: {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// The edges of the wire format: the chunked body's sizes, the headers that
// are not headers, and the server that answers a byte at a time.
// ---------------------------------------------------------------------------

/// A chunk's size that is **not a number** is refused with a sentence.
#[test]
fn a_chunk_size_that_is_not_a_number_is_refused() {
    let url =
        serve(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\nhello\r\n0\r\n\r\n");
    let error = HttpTransport::with_default_timeout()
        .get(&url)
        .expect_err("a size that is not a size is not a body");
    match error {
        FetchError::Transport { message, .. } => assert!(
            message.contains("chunk"),
            "the sentence says what is wrong: {message}"
        ),
        other => panic!("a malformed chunk size is a transport fault: {other:?}"),
    }
}

/// A chunk's size that is **negative** is refused: a size is not a number
/// with a sign.
#[test]
fn a_negative_chunk_size_is_refused() {
    let url =
        serve(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n-1\r\nhello\r\n0\r\n\r\n");
    let error = HttpTransport::with_default_timeout()
        .get(&url)
        .expect_err("a negative size is not a size");
    match error {
        FetchError::Transport { message, .. } => assert!(
            message.contains("chunk"),
            "the sentence says what is wrong: {message}"
        ),
        other => panic!("a negative chunk size is a transport fault: {other:?}"),
    }
}

/// A chunk's size that is **huge** is refused before the bytes are read: the
/// ceiling of the body is the ceiling of one chunk too.
#[test]
fn a_chunk_size_that_is_huge_is_refused() {
    let url = serve(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffff\r\n");
    let error = HttpTransport::with_default_timeout()
        .get(&url)
        .expect_err("a chunk of four gigabytes is not read");
    match error {
        FetchError::Transport { message, .. } => assert!(
            message.contains("longer than the ceiling"),
            "the sentence says what is wrong: {message}"
        ),
        other => panic!("an oversized chunk is a transport fault: {other:?}"),
    }
}

/// A chunk's size may carry **extensions**: the size is the first word.
#[test]
fn a_chunk_size_with_an_extension_is_read() {
    let url = serve(
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5;name=value\r\nhello\r\n0\r\n\r\n",
    );
    let body = HttpTransport::with_default_timeout()
        .get(&url)
        .expect("the answer is read");
    assert_eq!(body, b"hello");
}

/// A header line that carries **no colon** is not a header: it is skipped,
/// and the answer is still read.
#[test]
fn a_header_line_without_a_colon_is_skipped() {
    let url = serve(b"HTTP/1.1 200 OK\r\nnot a header\r\nContent-Length: 5\r\n\r\nhello");
    let body = HttpTransport::with_default_timeout()
        .get(&url)
        .expect("the answer is read");
    assert_eq!(body, b"hello");
}

/// A server that answers **a byte at a time** is read whole: the answer is
/// slow, not broken.
///
/// The gaps are short and the client's own timeout is generous, so the test
/// measures the reader and not the clock.
#[test]
fn a_server_that_trickles_its_answer_byte_by_byte_is_read_whole() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("the loopback is bindable");
    let port = listener
        .local_addr()
        .expect("the listener has an address")
        .port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buffer = [0u8; 1024];
            let _ = stream.read(&mut buffer);
            let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\n\r\nhello world";
            for byte in answer {
                let _ = stream.write_all(&[*byte]);
                let _ = stream.flush();
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    });
    let url = format!("http://127.0.0.1:{port}/stable/manifest.json");
    let body = HttpTransport::new(Duration::from_secs(30))
        .get(&url)
        .expect("the answer is read");
    assert_eq!(body, b"hello world");
}

/// A server that trickles bytes is stopped by the **total** deadline even
/// though every single read is within the per-read timeout.
#[test]
fn a_slow_drip_is_stopped_by_the_total_deadline() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("the loopback is bindable");
    let port = listener.local_addr().expect("address").port();
    std::thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut buffer = [0u8; 1024];
            let _ = stream.read(&mut buffer);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\n");
            for _ in 0..100 {
                if stream.write_all(b"x").is_err() {
                    return;
                }
                let _ = stream.flush();
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    });
    let started = std::time::Instant::now();
    let error = HttpTransport::new(Duration::from_secs(5))
        .with_total_deadline(Duration::from_millis(600))
        .get(&format!("http://127.0.0.1:{port}/m.json"))
        .expect_err("a trickle must not be waited for");
    assert!(matches!(error, FetchError::Transport { .. }), "{error:?}");
    assert!(started.elapsed() < Duration::from_secs(4));
}

/// With the `tls` feature an **`https://` URL is fetched over TLS**, never in
/// the clear: a host that does not exist is a transport fault of the TLS
/// client, not the plain-HTTP refusal and not a plain-HTTP attempt.
#[cfg(feature = "tls")]
#[test]
fn an_https_url_goes_through_tls_when_the_build_has_it() {
    let error = HttpTransport::with_default_timeout()
        .get("https://updates.example.invalid/stable/manifest.json")
        .expect_err("the host does not exist");
    match error {
        FetchError::Transport { message, .. } => assert!(
            !message.contains("plain HTTP"),
            "a tls build does not refuse https: {message}"
        ),
        other => panic!("an unreachable https host is a transport fault: {other:?}"),
    }
}
