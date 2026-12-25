//! The IPC transport, on a real socket.
//!
//! Every test here runs over a **real** endpoint in a **temporary**
//! directory: no host, no network beyond the loopback of the file system, and
//! nothing of the person's own machine is touched. The endpoint's name is the
//! test's own, so two tests never meet.
//!
//! * **another user must not be able to drive the window** — the peer check
//!   and the socket's mode;
//! * **a hostile or broken client must not crash or stall the window** — the
//!   timeout and the version answer;
//! * **a retried request does not act twice** — the dedup table.

use std::io::{BufRead, Write};
use std::process::{Command as OsCommand, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emuterra_ipc::platform;
use emuterra_ipc::protocol::{read_frame, write_frame, Answer, Command, Request, Response};
use emuterra_ipc::{peer_allowed, Client, Dedup, Endpoint, ErrorCode, IpcError, Server};
use serde_json::json;
use tempfile::TempDir;

/// The bound the tests use for one frame — the schema's default, and a number
/// no test needs to be small.
const MAX_MESSAGE: u64 = 1024 * 1024;

/// The number of endpoints handed out, so that two tests never share one.
///
/// It is only used on Windows, where the endpoint is a pipe and its name has
/// to be different from every other test's.
#[cfg(windows)]
static ENDPOINTS: AtomicUsize = AtomicUsize::new(0);

/// An endpoint of this test's own, in a temporary directory.
///
/// On Unix it is a socket file; on Windows it is a named pipe whose name
/// carries the process's id, so that two tests running at the same time do
/// not meet.
fn endpoint_in(dir: &TempDir) -> (Endpoint, std::path::PathBuf) {
    let path = dir.path().join("ipc.sock");
    #[cfg(unix)]
    let endpoint = Endpoint::Unix(path.clone());
    #[cfg(windows)]
    let endpoint = {
        let number = ENDPOINTS.fetch_add(1, Ordering::SeqCst);
        Endpoint::Pipe(format!(
            r"\\.\pipe\emuterra-test-{}-{number}",
            std::process::id()
        ))
    };
    (endpoint, path)
}

/// A server that answers every request with the same thing, on its own thread.
fn spawn_server(endpoint: &Endpoint) -> std::thread::JoinHandle<()> {
    let server = Server::bind(endpoint, MAX_MESSAGE, 16, Duration::from_secs(5)).expect("binds");
    std::thread::spawn(move || {
        server.accept_loop(|request| Answer::ok_value(request.id, json!({"pong": true})))
    })
}

#[test]
fn a_call_reaches_the_server_and_the_answer_comes_back() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, _path) = endpoint_in(&dir);
    let _server = spawn_server(&endpoint);

    let mut client = Client::new(endpoint, Duration::from_secs(2), 0, MAX_MESSAGE);
    let answer = client.call(Command::Ping).expect("the call is answered");
    match answer.response {
        Response::Ok(data) => {
            let payload = serde_json::to_value(&data).expect("the payload is JSON");
            assert_eq!(payload, json!({"pong": true}));
        }
        Response::Err { code, message } => {
            panic!("the call was refused: {code}: {message}")
        }
    }
}

#[test]
fn the_socket_file_is_0600_before_the_first_accept() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, path) = endpoint_in(&dir);
    // The server is bound and **nothing has been accepted**: the mode is read
    // in the window between the bind and the first connection, which is the
    // window a `chmod` after the bind would leave open.
    let _server =
        Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(5)).expect("the server binds");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path)
            .expect("the socket file is there")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(
            mode, 0o600,
            "the socket file is not owner-only (mode {mode:o})"
        );
    }
    #[cfg(windows)]
    {
        // On Windows there is no socket file: the endpoint is a named pipe
        // whose name carries the user's SID, and whose descriptor grants that
        // SID and nobody else. The pipe's name is checked by
        // `the_pipe_name_carries_the_sid`.
        assert!(!path.exists(), "a named pipe leaves no file behind");
    }
}

#[test]
fn a_peer_with_another_uid_is_refused() {
    // The decision is a **pure function with the ids as arguments**, so the
    // question "may another user drive this window?" is asked with another
    // user's id — on a machine with one user and on a machine with two.
    assert!(
        !peer_allowed("1001", "1000"),
        "a peer that is not this user must be refused"
    );
    assert!(peer_allowed("1000", "1000"), "our own peer is allowed");
}

#[cfg(unix)]
#[test]
fn a_stale_socket_is_removed_only_when_nobody_listens() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, path) = endpoint_in(&dir);

    // A socket file that is there and that nobody listens on: the remains of
    // a window that died. It may be taken away.
    {
        let _server = Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(5))
            .expect("the server binds");
    }
    assert!(path.exists(), "the socket file outlives the server");

    let _server = Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(5))
        .expect("a stale socket is taken away");
    drop(_server);

    // And now a socket that **is** listened on: it may not be taken away.
    let (live, _path) = endpoint_in(&dir);
    let _live = Server::bind(&live, MAX_MESSAGE, 16, Duration::from_secs(5)).expect("binds");
    let again = Server::bind(&live, MAX_MESSAGE, 16, Duration::from_secs(5));
    assert!(
        again.is_err(),
        "a socket that is being listened on must not be taken away"
    );
    if let Err(IpcError::Io(e)) = again {
        assert_eq!(e.kind(), std::io::ErrorKind::AddrInUse, "{e}");
    }
}

#[test]
fn a_second_lock_is_refused_while_the_first_is_held() {
    let dir = TempDir::new().expect("a temporary directory");
    let path = dir.path().join("emuterra.lock");

    let first = emuterra_ipc::InstanceLock::try_take(&path).expect("the lock is taken");
    assert!(first.is_some(), "the first lock is taken");

    let second = emuterra_ipc::InstanceLock::try_take(&path).expect("the second is refused");
    assert!(
        second.is_none(),
        "a second lock must be refused while the first is held"
    );

    // And when the first is dropped, the lock is free again.
    drop(first);
    let third = emuterra_ipc::InstanceLock::try_take(&path).expect("the lock is free again");
    assert!(third.is_some(), "the lock is free once it is dropped");
}

/// The lock is taken even when its **directory** is not there yet.
///
/// A second instance could then start, and its bind would take the socket
/// over.
///
/// So the lock creates the directory it lives in, with the socket's own rule
/// (`0700`): one directory, one mode, one place.
#[test]
fn the_lock_is_taken_when_its_directory_is_not_there_yet() {
    let dir = TempDir::new().expect("a temporary directory");
    // The target's **parent** does not exist yet.
    let path = dir.path().join("emuterra/emuterra");

    let lock = emuterra_ipc::InstanceLock::try_take(&path).expect("the lock is taken");
    assert!(lock.is_some(), "the lock must be taken on a first run");

    let parent = path.parent().expect("the target has a parent");
    assert!(
        parent.is_dir(),
        "the lock's directory must exist afterwards: {parent:?}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(parent)
            .expect("the directory's metadata")
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o777,
            0o700,
            "the lock's directory must be private, and it is {mode:o}"
        );
    }
}

#[test]
fn a_lock_whose_holder_is_gone_is_taken_over() {
    let dir = TempDir::new().expect("a temporary directory");
    let path = dir.path().join("emuterra.lock");

    // A lock file whose holder is a process that does not exist: the remains
    // of a window that was killed. The pid is the largest a system can hold,
    // so it is not running.
    std::fs::write(emuterra_ipc::InstanceLock::lock_path(&path), "4194303")
        .expect("the lock file is written");

    let taken = emuterra_ipc::InstanceLock::try_take(&path).expect("the lock is taken");
    assert!(
        taken.is_some(),
        "a lock whose holder is gone must be taken over"
    );
}

#[test]
fn a_lock_whose_holder_cannot_be_proven_alive_is_taken_over() {
    let dir = TempDir::new().expect("a temporary directory");
    let path = dir.path().join("emuterra.lock");

    // A lock file with no pid in it: the holder cannot be proven alive, and a
    // lock whose holder cannot be proven alive is a lock whose holder is
    // gone. It is taken over — the old rule left it alone for ever, and a
    // window killed in the moment between creating the lock file and writing
    // its pid then refused every later start.
    std::fs::write(emuterra_ipc::InstanceLock::lock_path(&path), "").expect("the file is written");

    let taken = emuterra_ipc::InstanceLock::try_take(&path).expect("the lock is taken");
    assert!(
        taken.is_some(),
        "a lock whose holder cannot be proven alive must be taken over"
    );
}

#[test]
fn a_dead_server_is_a_timeout_with_a_sentence_not_a_hang() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, _path) = endpoint_in(&dir);

    // A listener that accepts and says **nothing**: the shape of a window
    // that has stopped answering.
    let mut listener = platform::Listener::bind(&endpoint).expect("the dead server binds");
    std::thread::spawn(move || {
        if let Ok(stream) = listener.accept() {
            // Hold the connection open and say nothing at all.
            std::thread::sleep(Duration::from_secs(2));
            drop(stream);
        }
    });

    let mut client = Client::new(endpoint, Duration::from_millis(200), 0, MAX_MESSAGE);
    let start = std::time::Instant::now();
    let answer = client.call(Command::Ping);
    let elapsed = start.elapsed();

    match answer {
        Err(IpcError::Timeout { endpoint, waited }) => {
            assert!(!endpoint.is_empty(), "the timeout names the endpoint");
            assert_eq!(waited, Duration::from_millis(200));
            let message = IpcError::Timeout { endpoint, waited }.to_string();
            assert!(message.contains("did not answer"), "{message}");
        }
        Err(other) => panic!("a dead server must be a timeout, and it was: {other}"),
        Ok(answer) => panic!("the dead server answered: {answer}"),
    }
    assert!(
        elapsed < Duration::from_secs(2),
        "the call must give up at the deadline, and it took {elapsed:?}"
    );
}

#[test]
fn the_same_id_is_answered_from_the_dedup_table() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, _path) = endpoint_in(&dir);

    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let server = Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(5)).expect("binds");
    std::thread::spawn(move || {
        server.accept_loop(move |request| {
            counted.fetch_add(1, Ordering::SeqCst);
            Answer::ok_value(request.id, json!({"n": 1}))
        })
    });

    let mut client = Client::new(endpoint, Duration::from_secs(2), 0, MAX_MESSAGE);
    let first = client
        .call_with_id(7, Command::Ping)
        .expect("the first call");
    let second = client
        .call_with_id(7, Command::Ping)
        .expect("the second call");

    assert_eq!(first, second, "the retry is answered with the first answer");
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "a retried request must not act twice"
    );
}

#[test]
fn the_dedup_table_forgets_the_oldest_answer_when_it_is_full() {
    let table = Dedup::new(2);
    table.remember(1, Answer::ok_value(1, json!(1)));
    table.remember(2, Answer::ok_value(2, json!(2)));
    assert!(table.lookup(1).is_some());
    table.remember(3, Answer::ok_value(3, json!(3)));
    assert!(
        table.lookup(1).is_none(),
        "the oldest answer is forgotten when the table is full"
    );
    assert!(table.lookup(3).is_some());
    assert_eq!(table.len(), 2);
}

#[test]
fn a_dedup_table_of_no_entries_remembers_nothing() {
    let table = Dedup::new(0);
    table.remember(1, Answer::ok_value(1, json!(1)));
    assert!(table.lookup(1).is_none());
    assert!(table.is_empty());
}

#[test]
fn an_unknown_version_is_answered_with_the_versions_this_build_speaks() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, _path) = endpoint_in(&dir);
    let _server = spawn_server(&endpoint);

    // A request that speaks another version, written by hand.
    let request = Request {
        v: 99,
        id: 5,
        cmd: Command::Ping,
    };
    let mut stream = platform::connect(&endpoint, Duration::from_secs(2)).expect("the connection");
    write_frame(&mut stream, &request, MAX_MESSAGE).expect("the request is written");
    let answer: Answer = read_frame(&mut stream, MAX_MESSAGE).expect("the answer comes back");

    match answer.response {
        Response::Err { code, message } => {
            assert_eq!(code, ErrorCode::Version, "{message}");
            assert!(
                message.contains("1"),
                "the answer names the versions this build speaks: {message}"
            );
        }
        Response::Ok(_) => panic!("a request of another version must be refused"),
    }
}

#[test]
fn a_client_that_says_nothing_is_dropped_and_the_server_carries_on() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, _path) = endpoint_in(&dir);
    let server = Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_millis(200))
        .expect("the server binds");
    let server_thread = std::thread::spawn(move || {
        server.accept_loop(|request| Answer::ok_value(request.id, json!(null)))
    });

    // A client that connects and says nothing at all.
    {
        let _silent = platform::connect(&endpoint, Duration::from_millis(200)).expect("connects");
        std::thread::sleep(Duration::from_millis(400));
    }

    // The server is still there and still answers.
    let mut client = Client::new(endpoint, Duration::from_secs(2), 0, MAX_MESSAGE);
    let answer = client
        .call(Command::Ping)
        .expect("the server still answers");
    assert!(matches!(answer.response, Response::Ok(_)));
    drop(server_thread);
}

#[test]
fn a_handler_that_panics_is_answered_and_the_server_carries_on() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, _path) = endpoint_in(&dir);
    let server = Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(5)).expect("binds");
    std::thread::spawn(move || {
        server.accept_loop(|request| {
            if request.id == 1 {
                panic!("the handler is asked to fail");
            }
            Answer::ok_value(request.id, json!({"n": 1}))
        })
    });

    let mut client = Client::new(endpoint, Duration::from_secs(2), 0, MAX_MESSAGE);
    let failed = client
        .call_with_id(1, Command::Ping)
        .expect("the call is answered");
    match failed.response {
        Response::Err { code, message } => {
            assert_eq!(code, ErrorCode::Internal, "{message}");
            assert!(!message.is_empty(), "the refusal has a sentence");
        }
        Response::Ok(_) => panic!("a handler that panicked must not answer with a success"),
    }

    // And the server is still there: the panic did not take the accept loop
    // with it.
    let answer = client
        .call_with_id(2, Command::Ping)
        .expect("the server still answers");
    assert!(matches!(answer.response, Response::Ok(_)));
}

/// A slow handler must not hold every other client.
///
/// The handler **waits** on a channel — which is what the window's own
/// handler does when it hands a request to the window and waits for the
/// answer — and the second client is answered **while the first is still
/// waiting**.
#[test]
fn a_slow_handler_does_not_stop_the_next_client() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, _path) = endpoint_in(&dir);

    let (entered_tx, entered_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = Arc::new(Mutex::new(release_rx));

    let server = Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(10)).expect("binds");
    std::thread::spawn(move || {
        server.accept_loop(move |request| {
            if request.id == 1 {
                let _ = entered_tx.send(());
                let guard = release_rx.lock().unwrap_or_else(|e| e.into_inner());
                let _ = guard.recv();
                drop(guard);
            }
            Answer::ok_value(request.id, json!({"n": request.id}))
        })
    });

    // The first client asks for the slow thing and waits for it.
    let slow_endpoint = endpoint.clone();
    let slow = std::thread::spawn(move || {
        let mut client = Client::new(slow_endpoint, Duration::from_secs(10), 0, MAX_MESSAGE);
        client.call_with_id(1, Command::Ping)
    });
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the handler is running and waiting");

    // The second client is answered while the first is still waiting.
    let mut quick = Client::new(endpoint.clone(), Duration::from_secs(5), 0, MAX_MESSAGE);
    let answer = quick
        .call_with_id(2, Command::Ping)
        .expect("the second client is answered");
    assert!(
        matches!(answer.response, Response::Ok(_)),
        "the second client is answered while the first is waiting: {answer:?}"
    );

    // And the first one is answered when the handler is let go.
    release_tx.send(()).ok();
    let first = slow
        .join()
        .expect("the first client's thread ended")
        .expect("the first client is answered");
    assert!(matches!(first.response, Response::Ok(_)));
}

/// A client that connects and says nothing must not hold the next client.
///
/// The silent client's own `idle_timeout` is **its own business**: the server
/// waits for it, but it waits on **its own worker**, so the next client is
/// answered at once.
#[test]
fn a_client_that_connects_and_sends_nothing_does_not_stop_the_next_client() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, _path) = endpoint_in(&dir);

    // The idle timeout is long: a server that waited for it on the accept
    // thread would hold the next client for two seconds.
    let server = Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(2)).expect("binds");
    std::thread::spawn(move || {
        server.accept_loop(|request| Answer::ok_value(request.id, json!({"n": 1})))
    });

    // A client that connects and says nothing at all. The connection is kept
    // open for the whole test.
    let _silent = platform::connect(&endpoint, Duration::from_millis(500)).expect("connects");

    let mut client = Client::new(endpoint.clone(), Duration::from_secs(5), 0, MAX_MESSAGE);
    let start = std::time::Instant::now();
    let answer = client
        .call(Command::Ping)
        .expect("the next client is answered");
    let elapsed = start.elapsed();
    assert!(matches!(answer.response, Response::Ok(_)));
    assert!(
        elapsed < Duration::from_millis(1000),
        "the silent client must not hold the next one, and it held it for {elapsed:?}"
    );
}

/// Two connections with the same id act **once**.
///
/// The second connection's request is written **while the first handler is
/// still running**, so the claim is what makes the second one wait instead of
/// acting again — and the client reuses the id across a retry, so this is the
/// difference between one tab and two.
#[test]
fn two_connections_with_the_same_id_act_once() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, _path) = endpoint_in(&dir);

    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let (entered_tx, entered_rx) = mpsc::channel::<()>();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let release_rx = Arc::new(Mutex::new(release_rx));

    let server = Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(10)).expect("binds");
    std::thread::spawn(move || {
        server.accept_loop(move |request| {
            counted.fetch_add(1, Ordering::SeqCst);
            if request.id == 7 {
                let _ = entered_tx.send(());
                let guard = release_rx.lock().unwrap_or_else(|e| e.into_inner());
                let _ = guard.recv();
                drop(guard);
            }
            Answer::ok_value(request.id, json!({"n": 7}))
        })
    });

    // The first connection asks for the id and its handler waits.
    let first_endpoint = endpoint.clone();
    let first = std::thread::spawn(move || {
        let mut client = Client::new(first_endpoint, Duration::from_secs(10), 0, MAX_MESSAGE);
        client.call_with_id(7, Command::Ping)
    });
    entered_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the first handler is running");

    // The second connection carries **the same id** and its request is
    // written while the first handler is still waiting.
    let mut second = platform::connect(&endpoint, Duration::from_secs(10)).expect("connects");
    let request = Request {
        v: emuterra_ipc::PROTOCOL_VERSION,
        id: 7,
        cmd: Command::Ping,
    };
    write_frame(&mut second, &request, MAX_MESSAGE).expect("the second request is written");

    // The second request is on the wire while the first handler is running:
    // the handler must not be called a second time.
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "the second connection must wait for the first's answer, and not act again"
    );

    // The first handler is let go, and both connections are answered — with
    // the same answer.
    release_tx.send(()).ok();
    let first_answer = first
        .join()
        .expect("the first client's thread ended")
        .expect("the first client is answered");
    let second_answer: Answer =
        read_frame(&mut second, MAX_MESSAGE).expect("the second is answered");
    assert_eq!(
        first_answer, second_answer,
        "both connections must be answered with the same answer"
    );
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "two connections with the same id must act once"
    );
}

/// A handler that panics must not take the server with it.
///
/// The panic is caught **on the worker's thread**, so the accept loop is
/// untouched — and the id of the failed request is released, so a retry of it
/// is answered with the same fault instead of hanging.
#[test]
fn a_panicking_handler_does_not_take_the_server_with_it() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, _path) = endpoint_in(&dir);
    let server = Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(5)).expect("binds");
    std::thread::spawn(move || {
        server.accept_loop(|request| {
            if request.id == 1 {
                panic!("the handler is asked to fail");
            }
            Answer::ok_value(request.id, json!({"n": 1}))
        })
    });

    let mut client = Client::new(endpoint.clone(), Duration::from_secs(5), 0, MAX_MESSAGE);
    let failed = client
        .call_with_id(1, Command::Ping)
        .expect("the call is answered");
    match failed.response {
        Response::Err { code, message } => {
            assert_eq!(code, ErrorCode::Internal, "{message}");
            assert!(!message.is_empty(), "the refusal has a sentence");
        }
        Response::Ok(_) => panic!("a handler that panicked must not answer with a success"),
    }

    // The server is still there: the panic did not take the accept loop with
    // it, and it did not leave the id claimed.
    let answer = client
        .call_with_id(2, Command::Ping)
        .expect("the server still answers");
    assert!(matches!(answer.response, Response::Ok(_)));

    // And the failed id is free: a retry of it is answered with the same
    // fault, and does not hang.
    let retried = client
        .call_with_id(1, Command::Ping)
        .expect("the retry is answered");
    assert!(
        matches!(retried.response, Response::Err { .. }),
        "the retry of a failed request is answered with the same fault"
    );
}

#[cfg(windows)]
#[test]
fn the_pipe_name_carries_the_sid() {
    let dir = TempDir::new().expect("a temporary directory");
    // On Windows the endpoint is a named pipe, and its name carries the
    // user's SID — the pipe is a machine-wide namespace, and a name without
    // the SID can be opened from another user's session.
    let pipe = Endpoint::resolve("", &dir.path().join("ipc.sock"));
    let name = pipe.pipe_name().expect("a pipe's name");
    let sid = emuterra_ipc::windows::user_sid().expect("the current user's SID");
    assert!(
        name.contains(&sid),
        "the pipe's name {name} does not carry {sid}"
    );
}

// ---------------------------------------------------------------------------
// The endpoint, after the process that held it is gone
// ---------------------------------------------------------------------------

/// The endpoint the parent hands to its child.
const CHILD_ENDPOINT_KEY: &str = "EMUTERRA_TEST_IPC_ENDPOINT";

/// The word the child says once the endpoint is bound.
const CHILD_READY: &str = "listening";

/// The endpoint in the one text form both halves of this test speak: a socket
/// path on Unix, a pipe name on Windows.
fn endpoint_of_text(text: &str) -> Endpoint {
    #[cfg(unix)]
    return Endpoint::Unix(std::path::PathBuf::from(text));
    #[cfg(windows)]
    return Endpoint::Pipe(text.to_string());
}

/// The text form of an endpoint, for the environment.
fn text_of_endpoint(endpoint: &Endpoint) -> String {
    match endpoint {
        Endpoint::Unix(path) => path.display().to_string(),
        Endpoint::Pipe(name) => name.clone(),
    }
}

/// The **child**: it binds the endpoint the parent named, answers on it, and
/// ends when the parent closes the pipe.
///
/// It holds the endpoint in the accept loop, which is the window's own shape —
/// `accept_loop` takes the server and serves until the **process** ends. The
/// release is therefore the process exit and not a `drop` the test arranged,
/// which is the thing the row asks about.
#[test]
#[ignore = "the child half of the endpoint-release test: it runs as a process of its own"]
fn the_child_holds_the_endpoint_until_its_parent_ends_it() {
    let Some(text) = std::env::var(CHILD_ENDPOINT_KEY).ok() else {
        eprintln!("the helper runs only as the child of its own test");
        return;
    };
    let endpoint = endpoint_of_text(&text);
    let server = Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(5))
        .expect("the child binds the endpoint it was handed");
    println!("{CHILD_READY} {}", text_of_endpoint(server.endpoint()));
    std::io::stdout().flush().expect("the line is written");

    std::thread::spawn(move || {
        server.accept_loop(|request| Answer::ok_value(request.id, json!({"child": true})))
    });

    // The parent's half of the pipe closing **is** the end of the app.
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
}

/// Reads the child's `listening <endpoint>` line, with a bound.
fn the_endpoint_the_child_named(child: &mut std::process::Child) -> String {
    let stdout = child
        .stdout
        .take()
        .expect("the child's standard output is a pipe");
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(stdout);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 {
            let _ = sender.send(line.trim().to_string());
            line.clear();
        }
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        let waited = deadline.saturating_duration_since(std::time::Instant::now());
        assert!(
            !waited.is_zero(),
            "the child never said it was listening on the endpoint it was given"
        );
        let Ok(line) = receiver.recv_timeout(waited) else {
            continue;
        };
        if let Some(endpoint) = line.strip_prefix(&format!("{CHILD_READY} ")) {
            return endpoint.to_string();
        }
    }
}

/// The endpoint a process listened **and answered** on is free again once that
/// process is gone — and the next start takes the very same name, twice.
///
/// **What this proves, and what it does not.** The bind and the answer are the
/// product's own `Server`; the request is a real frame round trip; the release
/// is a process exit, so on Windows the pipe's name goes with its handles and
/// on Unix the leftover socket file is met by the crate's own stale-socket rule
/// (a file is the remains of a window, not a window, and only a failed connect
/// says which). Two turns, because the row's claim is about the **restart**.
#[test]
fn the_endpoint_is_free_again_after_the_process_that_held_it_exits() {
    let dir = TempDir::new().expect("a temporary directory");
    let (endpoint, _path) = endpoint_in(&dir);
    let text = text_of_endpoint(&endpoint);

    for generation in 1..=2 {
        let mut child = OsCommand::new(std::env::current_exe().expect("this test binary"))
            .args([
                "the_child_holds_the_endpoint_until_its_parent_ends_it",
                "--exact",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD_ENDPOINT_KEY, &text)
            .env("NO_COLOR", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the child starts");

        let named = the_endpoint_the_child_named(&mut child);
        assert_eq!(
            named, text,
            "generation {generation}: the child bound the endpoint it was handed"
        );

        // The endpoint is the child's, and it **answers** a real frame.
        let mut client = Client::new(endpoint.clone(), Duration::from_secs(10), 0, MAX_MESSAGE);
        let answer = client
            .call(Command::Ping)
            .expect("the child answers a real call");
        assert!(
            matches!(answer.response, Response::Ok(_)),
            "generation {generation}: the child refused: {answer:?}"
        );

        // The app ends.
        drop(child.stdin.take());
        let ended = child.wait().expect("the child finishes");
        assert!(
            ended.success(),
            "the child of generation {generation} ended badly: {ended}"
        );

        // **The endpoint went with it.** On Windows the pending instance is a
        // handle and the process owned it; on Unix the file is still there but
        // nobody listens behind it. Either way a connect now fails, and that is
        // the half a leftover handle would break.
        let after = platform::connect(&endpoint, Duration::from_millis(500));
        assert!(
            after.is_err(),
            "generation {generation}: `{text}` still answered after the process that served on it exited"
        );

        // And the next start takes the same endpoint with the product's own bind
        // — on Unix that bind has to meet the socket file the dead process left,
        // which is the crate's own stale-socket rule and the reason a restarted
        // window can take its own name back.
        let again = Server::bind(&endpoint, MAX_MESSAGE, 16, Duration::from_secs(5))
            .unwrap_or_else(|error| {
                panic!(
                    "generation {generation}: `{text}` was not given back by the process that \
                     answered on it: {error}"
                )
            });
        assert_eq!(
            text_of_endpoint(again.endpoint()),
            text,
            "the endpoint came back under the same name"
        );
        // This process only *binds* the name and lets it go again: the accept
        // loop takes the server and never gives it back, and a server held past
        // its test would answer the next generation's client. The next
        // generation is itself a fresh process that binds the same name and
        // answers on it, which is the restart this row is about.
        drop(again);
    }
}
