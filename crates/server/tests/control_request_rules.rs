//! What the control channel will read from a peer, and what it will act on.
//!
//! Audit findings B-4, B-5 and B-6 (`docs/audit/2026-09-audit.md`), graded over
//! real sockets against the real binary:
//!
//! - B-4: the 16 KiB bound holds for the WHOLE request. A line with no end is
//!   refused at the bound without the server growing, a body past the bound is
//!   refused unread, and a peer that trickles its request one byte at a time is
//!   cut off at the request deadline instead of holding a worker for ever.
//! - B-6: `POST /api/command` refuses a body not declared `application/json`
//!   (`415`) and a browser `Origin` that is not the server's own (`403`), and
//!   still applies what the control page and the endpoints send.
//! - B-5: event-stream subscribers cannot take the last worker, so with every
//!   worker a stream may have held, a command is still served.
//!
//! And whom a request is addressed to (ADR 0000): every route is answered to
//! a name that can be this server's own, and none to any other.
//!
//! Every server here is started on port 0 and asked where it landed, so no
//! check hands a server a port it is not holding.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// A loopback address with the port left to the kernel.
const EPHEMERAL: &str = "127.0.0.1:0";

/// `crates/server/src/control/http.rs::REQUEST_DEADLINE`.
const REQUEST_DEADLINE: Duration = Duration::from_secs(5);

/// The longest any check here waits for something the server owes it.
const PATIENCE: Duration = Duration::from_secs(30);

const COMMAND: &str = r#"{"v":1,"t":"volume","zone":"kitchen","volume":0.250}"#;

struct Server {
    child: Child,
    control: String,
    /// What the child says, line by line. Held for the server's whole life so
    /// the pumps carrying its output never stop draining it.
    lines: mpsc::Receiver<String>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn pump<R: Read + Send + 'static>(stream: R, tx: mpsc::Sender<String>) {
    thread::spawn(move || {
        for line in BufReader::new(stream).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
}

/// Start the server on ports the kernel picks and read back where its control
/// channel landed, waiting until the audio socket is bound (which is after the
/// scheduling report, so every worker exists).
fn start(extra: &[&str]) -> Server {
    let mut command = Command::new(env!("CARGO_BIN_EXE_chorus-server"));
    command.args([
        "--listen",
        EPHEMERAL,
        "--source",
        "tone",
        "--serve-forever",
        "--allow-non-realtime",
        "--allow-unlocked-memory",
        "--ephemeral-identity",
        "--control-listen",
        EPHEMERAL,
        "--zone",
        "kitchen",
    ]);
    command.args(extra);
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the server binary runs");
    let (tx, lines) = mpsc::channel();
    pump(child.stdout.take().unwrap(), tx.clone());
    pump(child.stderr.take().unwrap(), tx);
    // Owned by the guard from here on, so every way out of this function kills
    // and reaps it unless it is handed back.
    let mut server = Server {
        child,
        control: String::new(),
        lines,
    };
    let mut said = Vec::new();
    let mut control = None;
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        let Ok(line) = server.lines.recv_timeout(Duration::from_millis(200)) else {
            continue;
        };
        if let Some(at) = line.find("control listening on=") {
            let rest = &line[at + "control listening on=".len()..];
            control = rest.split_whitespace().next().map(str::to_string);
        }
        let ready = line.starts_with("chorus-server: listening on=");
        said.push(line);
        if ready {
            if let Some(control) = control {
                server.control = control;
                return server;
            }
        }
    }
    panic!("the server never said where it is listening: {:?}", said);
}

/// Everything the peer is sent back until it closes, the read times out or it
/// is reset, keeping whatever arrived before any of those.
fn read_all(socket: &mut TcpStream) -> String {
    let mut seen = Vec::new();
    let mut scratch = [0u8; 4_096];
    loop {
        match socket.read(&mut scratch) {
            Ok(0) | Err(_) => break,
            Ok(read) => seen.extend_from_slice(&scratch[..read]),
        }
    }
    String::from_utf8_lossy(&seen).to_string()
}

fn exchange(address: &str, request: &str) -> String {
    let mut socket = TcpStream::connect(address).expect("the control channel is listening");
    socket.set_read_timeout(Some(PATIENCE)).unwrap();
    socket.set_write_timeout(Some(PATIENCE)).unwrap();
    let _ = socket.write_all(request.as_bytes());
    read_all(&mut socket)
}

/// The accept loop's own refusal, which a check that is not about the pool
/// retries past: a worker hands its slot back just after it closes the
/// connection it served, so the next connection can arrive a moment early.
fn pool_was_momentarily_full(answer: &str) -> bool {
    answer.is_empty()
        || (answer.contains("503 Service Unavailable") && !answer.contains("event streams is held"))
}

/// A request served by a worker, retried past the moment described at
/// [`pool_was_momentarily_full`] but never past anything else.
fn served(address: &str, request: &str) -> String {
    let started = Instant::now();
    loop {
        let answer = exchange(address, request);
        if !pool_was_momentarily_full(&answer) || started.elapsed() >= PATIENCE {
            return answer;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn post(address: &str, headers: &str, body: &str) -> String {
    served(
        address,
        &format!(
            "POST /api/command HTTP/1.1\r\nHost: {}\r\n{}Content-Length: {}\r\n\
             Connection: close\r\n\r\n{}",
            address,
            headers,
            body.len(),
            body
        ),
    )
}

fn state_of(address: &str) -> String {
    served(
        address,
        &format!(
            "GET /api/state HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            address
        ),
    )
}

fn status_line(answer: &str) -> &str {
    answer.lines().next().unwrap_or("nothing at all")
}

/// The server's peak resident set, from the kernel.
fn peak_rss_kib(server: &Server) -> u64 {
    let status = std::fs::read_to_string(format!("/proc/{}/status", server.child.id()))
        .expect("the server is alive and /proc is mounted");
    status
        .lines()
        .find_map(|line| {
            let rest = line.strip_prefix("VmHWM:")?;
            rest.split_whitespace().next()?.parse().ok()
        })
        .expect("a VmHWM line")
}

#[test]
fn a_line_with_no_end_is_refused_at_the_bound_without_the_server_growing() {
    let server = start(&[]);
    // Settle the baseline: the first requests are what fault the workers'
    // buffers in, and they are not what this check is about.
    assert!(state_of(&server.control).contains("200 OK"));
    let before = peak_rss_kib(&server);

    // Far more than loopback socket buffers can hold between them, so a server
    // that stops reading at the bound stops the sender well short of it.
    const SENT: usize = 64 * 1024 * 1024;
    let mut socket = TcpStream::connect(&server.control).unwrap();
    socket.set_read_timeout(Some(PATIENCE)).unwrap();
    let mut writer = socket.try_clone().unwrap();
    writer
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let sender = thread::spawn(move || {
        let mut sent = 0usize;
        if writer.write_all(b"GET /").is_err() {
            return sent;
        }
        let chunk = vec![b'a'; 64 * 1024];
        while sent < SENT {
            match writer.write(&chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => sent += n,
            }
        }
        sent
    });
    let answer = read_all(&mut socket);
    drop(socket);
    let sent = sender.join().unwrap();
    assert!(
        answer.starts_with("HTTP/1.1 431 Request Header Fields Too Large"),
        "a request line with no end has to be refused at the bound; after {} bytes the server \
         answered: {}",
        sent,
        status_line(&answer)
    );
    assert!(answer.contains("16384 bytes"), "{}", answer);
    assert!(
        sent < SENT,
        "the server kept reading all {} bytes instead of stopping at the bound",
        SENT
    );

    let after = peak_rss_kib(&server);
    assert!(
        after.saturating_sub(before) < 2 * 1024,
        "the server's peak resident set grew from {} KiB to {} KiB reading a line it should have \
         cut at 16 KiB",
        before,
        after
    );
    // And the worker came back.
    assert!(state_of(&server.control).contains("200 OK"));
}

#[test]
fn a_header_block_past_the_bound_and_a_body_past_it_are_refused() {
    let server = start(&[]);
    let mut head = format!("GET /api/state HTTP/1.1\r\nHost: {}\r\n", server.control);
    while head.len() <= 16 * 1024 {
        head.push_str("X-Padding: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n");
    }
    head.push_str("\r\n");
    let answer = served(&server.control, &head);
    assert!(
        answer.starts_with("HTTP/1.1 431 "),
        "{}",
        status_line(&answer)
    );

    let answer = served(
        &server.control,
        &format!(
            "POST /api/command HTTP/1.1\r\nHost: {}\r\nContent-Type: application/json\r\n\
             Content-Length: 20000\r\nConnection: close\r\n\r\n{}",
            server.control, COMMAND
        ),
    );
    assert!(
        answer.starts_with("HTTP/1.1 413 "),
        "a body that would take the request past the bound is refused before it is read: {}",
        status_line(&answer)
    );
}

#[test]
fn a_request_that_trickles_in_is_cut_off_at_the_deadline() {
    let server = start(&[]);
    let mut socket = TcpStream::connect(&server.control).unwrap();
    socket.set_read_timeout(Some(PATIENCE)).unwrap();
    let mut writer = socket.try_clone().unwrap();
    let began = Instant::now();
    let (stop_tx, stop) = mpsc::channel::<()>();
    let trickle = thread::spawn(move || {
        let _ = writer.write_all(b"GET /api/state HTTP/1.1\r\nX-Slow: ");
        // One byte at a time, each well inside any per-read timeout, for far
        // longer than the request deadline.
        let mut sent = 0usize;
        while stop.recv_timeout(Duration::from_millis(100)).is_err() {
            if writer.write_all(b"a").is_err() {
                break;
            }
            sent += 1;
            if sent > 600 {
                break;
            }
        }
    });
    let answer = read_all(&mut socket);
    let took = began.elapsed();
    let _ = stop_tx.send(());
    trickle.join().unwrap();
    assert!(
        answer.starts_with("HTTP/1.1 408 Request Timeout"),
        "a peer trickling one byte every 100 ms has to be cut off at the request deadline; after \
         {:?} the server answered: {}",
        took,
        status_line(&answer)
    );
    assert!(
        took >= REQUEST_DEADLINE,
        "cut off after {:?}, before the {:?} deadline",
        took,
        REQUEST_DEADLINE
    );
    // The worker it held is back.
    assert!(state_of(&server.control).contains("200 OK"));
}

#[test]
fn a_command_not_declared_json_is_refused_and_changes_nothing() {
    let server = start(&[]);
    let before = state_of(&server.control);
    for headers in ["Content-Type: text/plain\r\n", ""] {
        let answer = post(&server.control, headers, COMMAND);
        assert!(
            answer.starts_with("HTTP/1.1 415 Unsupported Media Type"),
            "a command sent with {:?} was answered: {}",
            headers,
            status_line(&answer)
        );
    }
    assert_eq!(
        state_of(&server.control),
        before,
        "a refused command changed the state"
    );
}

#[test]
fn a_command_from_another_origin_is_refused_and_changes_nothing() {
    let server = start(&[]);
    let before = state_of(&server.control);
    for origin in ["http://elsewhere.example", "null", "http://127.0.0.1:1"] {
        let answer = post(
            &server.control,
            &format!("Content-Type: application/json\r\nOrigin: {}\r\n", origin),
            COMMAND,
        );
        assert!(
            answer.starts_with("HTTP/1.1 403 Forbidden"),
            "a command from Origin {} was answered: {}",
            origin,
            status_line(&answer)
        );
    }
    assert_eq!(
        state_of(&server.control),
        before,
        "a refused command changed the state"
    );
}

#[test]
fn what_the_page_and_the_endpoints_send_is_still_applied() {
    let server = start(&[]);
    // The control page: same origin, and `fetch` adds a charset to nothing
    // here but a client may, so the parameter is allowed.
    let page = post(
        &server.control,
        &format!(
            "Content-Type: application/json; charset=utf-8\r\nOrigin: http://{}\r\n",
            server.control
        ),
        COMMAND,
    );
    assert!(page.contains("200 OK"), "{}", status_line(&page));
    assert!(page.contains(r#""volume":0.250"#), "{}", page);
    // An endpoint (`crates/client-linux/src/control.rs`): no Origin at all.
    let endpoint = post(
        &server.control,
        "Content-Type: application/json\r\n",
        r#"{"v":1,"t":"volume","zone":"kitchen","volume":0.500}"#,
    );
    assert!(endpoint.contains("200 OK"), "{}", status_line(&endpoint));
    assert!(endpoint.contains(r#""volume":0.500"#), "{}", endpoint);
}

/// The port the control channel is on.
fn port_of(server: &Server) -> &str {
    server.control.rsplit_once(':').expect("an address").1
}

#[test]
fn no_route_answers_a_request_for_a_name_that_is_not_this_servers() {
    let server = start(&[]);
    let before = state_of(&server.control);
    let host = format!("chorus.example.com:{}", port_of(&server));
    let refused = |answer: &str, asked: &str| {
        assert!(
            answer.starts_with("HTTP/1.1 421 Misdirected Request"),
            "{} was answered: {}",
            asked,
            answer
        );
        assert!(
            answer.contains("--control-host chorus.example.com"),
            "{} is not told what to do: {}",
            asked,
            answer
        );
        // A program reads an error message; a person reads the sentence.
        assert_eq!(
            answer.contains(r#""t":"error""#),
            asked.contains("/api/"),
            "{}: {}",
            asked,
            answer
        );
    };
    for route in [
        "/",
        "/chorus.js",
        "/docs/control-page.md",
        "/app",
        "/app/",
        "/metrics",
        "/no/such/route",
        "/api/server",
        "/api/state",
        "/api/report",
        "/api/events",
        "/api/controller-events",
        "/api/voice-events",
        "/api/voice-audio?run=0",
        "/api/visualizer?zone=kitchen",
        "/api/artwork?group=kitchen",
    ] {
        let request = format!("GET {} HTTP/1.1\r\nHost: {}\r\n\r\n", route, host);
        refused(&served(&server.control, &request), route);
    }
    for (route, kind, body) in [
        ("/api/command", "application/json", COMMAND),
        ("/api/leaving", "application/json", "endpoint-a"),
        ("/api/room-fit?zone=kitchen", "audio/wav", "RIFF"),
    ] {
        // What a page this server had served under that name would send.
        let request = format!(
            "POST {} HTTP/1.1\r\nHost: {}\r\nOrigin: http://{}\r\nContent-Type: {}\r\n\
             Content-Length: {}\r\n\r\n{}",
            route,
            host,
            host,
            kind,
            body.len(),
            body
        );
        refused(&served(&server.control, &request), route);
    }
    assert_eq!(
        state_of(&server.control),
        before,
        "a refused request changed the state"
    );

    // All of that is one line in the log: the next name's line is the next one
    // about a refused request.
    let other = format!(
        "GET / HTTP/1.1\r\nHost: other.example.com:{}\r\n\r\n",
        port_of(&server)
    );
    assert!(served(&server.control, &other).starts_with("HTTP/1.1 421 "));
    let mut said = Vec::new();
    let deadline = Instant::now() + PATIENCE;
    while !said
        .last()
        .is_some_and(|line: &String| line.contains("name=other.example.com"))
    {
        assert!(Instant::now() < deadline, "no line for it: {:?}", said);
        if let Ok(line) = server.lines.recv_timeout(Duration::from_millis(200)) {
            if line.contains("control request refused") {
                said.push(line);
            }
        }
    }
    assert_eq!(said.len(), 2, "{:?}", said);
    assert!(
        said[0].contains("name=chorus.example.com reason=not-a-name-of-this-server peer=127."),
        "{:?}",
        said
    );
}

#[test]
fn a_request_for_a_name_that_can_be_this_servers_is_answered() {
    let server = start(&["--control-host", "Music.example.net"]);
    let port = port_of(&server);
    for host in [
        format!("192.0.2.10:{}", port),
        format!("[2001:db8::10]:{}", port),
        format!("localhost:{}", port),
        format!("chorus:{}", port),
        format!("chorus.local:{}", port),
        format!("Chorus.Local.:{}", port),
        format!("chorus.home.arpa:{}", port),
        // Listed.
        format!("music.example.net:{}", port),
        // A reverse proxy's own name: a browser leaves the port out.
        "chorus.example.com".to_string(),
    ] {
        let state = served(
            &server.control,
            &format!("GET /api/state HTTP/1.1\r\nHost: {}\r\n\r\n", host),
        );
        assert!(state.starts_with("HTTP/1.1 200 OK"), "{}: {}", host, state);
        let command = served(
            &server.control,
            &format!(
                "POST /api/command HTTP/1.1\r\nHost: {}\r\nOrigin: http://{}\r\n\
                 Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                host,
                host,
                COMMAND.len(),
                COMMAND
            ),
        );
        assert!(
            command.starts_with("HTTP/1.1 200 OK"),
            "{}: {}",
            host,
            command
        );
    }
    for (request, status) in [
        // No Host: a script, never a browser.
        ("GET /api/state HTTP/1.0\r\n\r\n", "200"),
        // A browser at a proxy that speaks https on a port of its own.
        (
            "GET /api/state HTTP/1.1\r\nHost: chorus.example.com:8443\r\n\
             Sec-Fetch-Site: same-origin\r\n\r\n",
            "200",
        ),
        // The absolute form is read, and it is its host that counts.
        (
            "GET http://192.0.2.10/api/state HTTP/1.1\r\nHost: chorus.example.com:1\r\n\r\n",
            "200",
        ),
        (
            "GET http://chorus.example.com:1/api/state HTTP/1.1\r\nHost: 192.0.2.10\r\n\r\n",
            "421",
        ),
        // Not one Host, and not a host.
        (
            "GET /api/state HTTP/1.1\r\nHost: chorus.local\r\nHost: chorus.local\r\n\r\n",
            "400",
        ),
        (
            "GET /api/state HTTP/1.1\r\nHost: chorus.local/x\r\n\r\n",
            "400",
        ),
    ] {
        let answer = served(&server.control, request);
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {} ", status)),
            "{:?} was answered: {}",
            request,
            status_line(&answer)
        );
    }
}

/// Attach an event-stream subscriber and return the socket once its stream is
/// served, or what came back instead.
fn attach(address: &str) -> Result<TcpStream, String> {
    let started = Instant::now();
    loop {
        let mut socket = TcpStream::connect(address).expect("the control channel is listening");
        socket.set_read_timeout(Some(PATIENCE)).unwrap();
        let _ = write!(
            socket,
            "GET /api/events HTTP/1.1\r\nHost: {}\r\nAccept: text/event-stream\r\n\r\n",
            address
        );
        let mut opening = String::new();
        let mut scratch = [0u8; 4_096];
        loop {
            match socket.read(&mut scratch) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    opening.push_str(&String::from_utf8_lossy(&scratch[..read]));
                    // A refusal is read to its end, which is close by: the
                    // connection is being closed.
                    if opening.contains("\r\n\r\ndata: ") {
                        break;
                    }
                }
            }
        }
        if opening.starts_with("HTTP/1.1 200 OK") && opening.contains("\r\n\r\ndata: ") {
            return Ok(socket);
        }
        if !pool_was_momentarily_full(&opening) || started.elapsed() >= PATIENCE {
            return Err(opening);
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Audit finding B-5, closed: an event stream is held by the one event writer
/// (`crates/server/src/events.rs`), not by a worker, so a server with ONE
/// control worker holds every stream its ceiling allows and still serves a
/// command beside them; past the ceiling a stream is refused by name.
#[test]
fn subscribers_cost_no_worker_and_past_their_ceiling_are_refused_by_name() {
    const WORKERS: usize = 1;
    const STREAMS: usize = 3;
    let server = start(&[
        "--control-workers",
        &WORKERS.to_string(),
        "--event-streams",
        &STREAMS.to_string(),
    ]);
    let held: Vec<TcpStream> = (0..STREAMS)
        .map(|n| {
            attach(&server.control)
                .unwrap_or_else(|e| panic!("subscriber {} was not served: {}", n, e))
        })
        .collect();
    let refused = match attach(&server.control) {
        Ok(_) => panic!(
            "a subscriber past the ceiling of {} event streams was served",
            STREAMS
        ),
        Err(answer) => answer,
    };
    assert!(
        refused.starts_with("HTTP/1.1 503 Service Unavailable")
            && refused.contains("every one of this server's 3 event streams is held"),
        "{}",
        refused
    );
    let answer = post(
        &server.control,
        "Content-Type: application/json\r\n",
        COMMAND,
    );
    assert!(
        answer.contains("200 OK"),
        "with {} subscribers held and {} control worker a command was answered: {}",
        held.len(),
        WORKERS,
        status_line(&answer)
    );
    drop(held);
}
