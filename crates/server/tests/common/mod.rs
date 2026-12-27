//! What the server's end-to-end tests share: an endpoint that speaks
//! protocol v2 through the Linux client's own session code.
//!
//! Every audio connection to `chorus-server` is an encrypted v2 session, so a
//! test that wants audio off the real binary opens one exactly the way the
//! shipped client does (`chorus_client_linux::session::open`), and then reads
//! the v1 frames the session carries, unchanged.

#![allow(dead_code)]

pub mod line_in;

use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use chorus_client_linux::config::ClientConfig;
use chorus_client_linux::session::{self, EndpointIdentity, Session};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// An endpoint id no other test endpoint in this process uses, so a fresh
/// ephemeral key is never presented under an id already pinned to another.
pub fn fresh_id(stem: &str) -> String {
    format!(
        "{}-{}-{}",
        stem,
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// Connect to `address` and open a v2 session as a fresh endpoint, with a
/// read timeout of `read_timeout` once the session is up.
pub fn v2_client<A: ToSocketAddrs>(address: A, read_timeout: Duration) -> Session {
    let stream = TcpStream::connect(address).expect("the server is listening");
    stream
        .set_read_timeout(Some(read_timeout))
        .expect("a read timeout");
    let mut me = EndpointIdentity::ephemeral(&fresh_id("test-endpoint")).expect("an identity");
    session::open(stream, &mut me, &ClientConfig::default())
        .unwrap_or_else(|e| panic!("the v2 session opens: {}", e))
}

/// Read the session's audio to its end and report how many plaintext bytes
/// (v1 frames) it carried.
pub fn drain(session: &mut Session) -> usize {
    let mut total = 0usize;
    let mut scratch = vec![0u8; 65_536];
    loop {
        match session.reader.read(&mut scratch) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(_) => break,
        }
    }
    total
}

// --- the stream slots' and room volume's tests (goal 11) ----------------------

use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::Instant;

use chorus_protocol::v2::{Message as V2Message, RoomVolume};
use chorus_protocol::{decode_frame, AudioChunk, FrameOutcome, Message};

/// Which of the server's outputs a line came from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pipe {
    Stdout,
    Stderr,
}

/// A `chorus-server` on kernel-assigned ports, with its output kept.
pub struct RunningServer {
    child: Child,
    lines: mpsc::Receiver<(Pipe, String)>,
    /// Everything it has said so far, on both of its outputs.
    pub seen: Vec<String>,
    /// The part of `seen` it said on standard output, in the order it was
    /// said: for a test about what the server reports there.
    pub printed: Vec<String>,
    /// Where its audio is served.
    pub audio: String,
    /// Where its control plane listens; empty for a server without one.
    pub control: String,
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if thread::panicking() {
            while let Ok(line) = self.lines.recv_timeout(Duration::from_millis(200)) {
                self.keep(line);
            }
            eprintln!("the server said:\n{}", self.seen.join("\n"));
        }
    }
}

fn address_after(lines: &[String], marker: &str) -> Option<String> {
    lines.iter().find_map(|line| {
        let at = line.find(marker)?;
        Some(
            line[at + marker.len()..]
                .split_whitespace()
                .next()?
                .to_string(),
        )
    })
}

impl RunningServer {
    /// Start the server with a control plane and a throwaway identity, both
    /// sockets on port 0, plus `extra`; return once it is listening for audio.
    pub fn start(extra: &[&str]) -> RunningServer {
        RunningServer::start_on("127.0.0.1:0", &["--ephemeral-identity"], extra)
    }

    /// [`RunningServer::start`] with the audio address and the identity
    /// flags given: for a test that restarts the server and wants the same
    /// audio port and the same key and pins back (`--identity-dir <dir>`).
    pub fn start_on(listen: &str, identity: &[&str], extra: &[&str]) -> RunningServer {
        let control = ["--control-listen", "127.0.0.1:0"];
        let server = RunningServer::launch(listen, &[&control, identity, extra]);
        assert!(
            !server.control.is_empty(),
            "the server never said where its control plane listens; it said:\n{}",
            server.seen.join("\n")
        );
        server
    }

    /// Start the server with no control plane, its audio socket on port 0,
    /// plus the identity flags and `extra`: for a test about the server's
    /// threads, or about what it does when it holds no zone state.
    pub fn start_without_control(identity: &[&str], extra: &[&str]) -> RunningServer {
        RunningServer::launch("127.0.0.1:0", &[identity, extra])
    }

    fn launch(listen: &str, flags: &[&[&str]]) -> RunningServer {
        let mut child = Command::new(env!("CARGO_BIN_EXE_chorus-server"))
            .args(["--listen", listen])
            .args(["--allow-non-realtime", "--allow-unlocked-memory"])
            .args(flags.concat())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the server binary runs");
        let (tx, lines) = mpsc::channel();
        let stdout = Box::new(child.stdout.take().unwrap()) as Box<dyn Read + Send>;
        let stderr = Box::new(child.stderr.take().unwrap());
        for (from, pipe) in [(Pipe::Stdout, stdout), (Pipe::Stderr, stderr)] {
            let tx = tx.clone();
            thread::spawn(move || {
                for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                    if tx.send((from, line)).is_err() {
                        return;
                    }
                }
            });
        }
        let mut server = RunningServer {
            child,
            lines,
            seen: Vec::new(),
            printed: Vec::new(),
            audio: String::new(),
            control: String::new(),
        };
        server.wait_for("chorus-server: listening on=");
        server.audio = address_after(&server.seen, "chorus-server: listening on=").unwrap();
        server.control = address_after(&server.seen, "control listening on=").unwrap_or_default();
        server
    }

    /// The server's process id, for a test that reads `/proc` about it.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Wait for the server to exit by itself, and give back whether it
    /// exited with success; `None` if it has not within `limit`.
    pub fn exited(&mut self, limit: Duration) -> Option<bool> {
        let deadline = Instant::now() + limit;
        loop {
            if let Ok(Some(status)) = self.child.try_wait() {
                return Some(status.success());
            }
            if Instant::now() >= deadline {
                return None;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn keep(&mut self, (from, line): (Pipe, String)) {
        if from == Pipe::Stdout {
            self.printed.push(line.clone());
        }
        self.seen.push(line);
    }

    /// Wait for a line containing `what`, and give it back.
    pub fn wait_for(&mut self, what: &str) -> String {
        self.wait_for_all(&[what])
    }

    /// Take in everything said so far without waiting.
    pub fn drain(&mut self) {
        while let Ok(line) = self.lines.try_recv() {
            self.keep(line);
        }
    }

    /// Wait for a line containing every one of `what`, and give it back.
    pub fn wait_for_all(&mut self, what: &[&str]) -> String {
        self.wait_for_all_within(what, Duration::from_secs(15))
    }

    /// [`RunningServer::wait_for_all`] with the time allowed given.
    pub fn wait_for_all_within(&mut self, what: &[&str], limit: Duration) -> String {
        let all = |l: &String| what.iter().all(|w| l.contains(w));
        if let Some(line) = self.seen.iter().find(|l| all(l)) {
            return line.clone();
        }
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline {
            match self.lines.recv_timeout(Duration::from_millis(100)) {
                Ok((from, line)) => {
                    self.keep((from, line.clone()));
                    if all(&line) {
                        return line;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                // It closed both outputs: it has nothing more to say.
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        panic!(
            "the server never said {:?}; it said:\n{}",
            what,
            self.seen.join("\n")
        );
    }

    /// What it said on standard output up to and including the first line
    /// containing `marker`.
    pub fn printed_until(&self, marker: &str) -> Vec<String> {
        let end = self
            .printed
            .iter()
            .position(|l| l.contains(marker))
            .unwrap_or_else(|| panic!("the server never printed {:?}", marker));
        self.printed[..=end].to_vec()
    }

    /// `POST /api/command`: the status line and the body.
    #[track_caller]
    pub fn command(&self, body: &str) -> (String, String) {
        http(
            &self.control,
            &format!(
                "POST /api/command HTTP/1.1\r\nHost: chorus\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            ),
        )
    }

    /// A command that must apply; its answer, the state.
    #[track_caller]
    pub fn applied(&self, body: &str) -> String {
        let (status, answer) = self.command(body);
        assert!(
            status.contains("200"),
            "{} was answered {} {}",
            body,
            status,
            answer
        );
        answer
    }

    /// `GET /api/state`'s body.
    #[track_caller]
    pub fn state(&self) -> String {
        http(
            &self.control,
            "GET /api/state HTTP/1.1\r\nHost: chorus\r\nConnection: close\r\n\r\n",
        )
        .1
    }

    /// Wait until the state file holds every change made so far, by the
    /// server's own count: for a test that reads the file, or ends the server
    /// and starts another on it. An answer waits for the disk only a moment
    /// (`chorus_server::statefile`), and a session or a control point that
    /// changed something not at all.
    #[track_caller]
    pub fn saved(&self) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let (_, report) = http(
                &self.control,
                "GET /api/report HTTP/1.1\r\nHost: chorus\r\nConnection: close\r\n\r\n",
            );
            let unsaved = report
                .split_whitespace()
                .find_map(|word| word.strip_prefix("unsaved="))
                .unwrap_or_else(|| panic!("this server has no state file: {}", report));
            if unsaved == "0" {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the disk never took the state: {}",
                report
            );
            thread::sleep(Duration::from_millis(20));
        }
    }
}

/// One HTTP request on a fresh connection: the status line and the body.
#[track_caller]
pub fn http(address: &str, request: &str) -> (String, String) {
    let mut socket = TcpStream::connect(address).expect("the control plane listens");
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    socket.write_all(request.as_bytes()).unwrap();
    let answer = read_answer(&mut socket, request);
    let (head, body) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
    (
        head.lines().next().unwrap_or("").to_string(),
        body.to_string(),
    )
}

/// Read the answer to `request`, which has just been sent, to its end.
///
/// An answer that does not arrive whole fails the test here, and says what a
/// reader of a red run needs to know: how the read ended (a timeout, a reset
/// or a close), how long after the request, and how many bytes had arrived.
/// An answer that is whole stands, however its connection ended afterwards.
#[track_caller]
pub fn read_answer(socket: &mut TcpStream, request: &str) -> String {
    let sent = Instant::now();
    let mut answer = Vec::new();
    let ended = socket.read_to_end(&mut answer);
    let waited = sent.elapsed();
    let text = String::from_utf8_lossy(&answer).into_owned();
    if !is_whole(&answer, ended.is_ok()) {
        let how = match ended {
            Ok(_) => "the server closed the connection".to_string(),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                format!("the read timed out ({e})")
            }
            Err(e) => format!("the read failed ({e})"),
        };
        let (head, body) = request.split_once("\r\n\r\n").unwrap_or((request, ""));
        panic!(
            "no whole answer to {} {}: {}, {:.3} s after the request was sent and with {} bytes \
             of an answer arrived: {:?}",
            head.lines().next().unwrap_or(""),
            body,
            how,
            waited.as_secs_f64(),
            answer.len(),
            text
        );
    }
    text
}

/// Whether `answer` is a whole HTTP answer: a head, and as much body as its
/// `Content-Length` says or, without one, all there was before the server
/// closed the connection.
fn is_whole(answer: &[u8], closed: bool) -> bool {
    let Some(head) = answer.windows(4).position(|w| w == b"\r\n\r\n") else {
        return false;
    };
    let length = String::from_utf8_lossy(&answer[..head])
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok());
    match length {
        Some(length) => answer.len() - (head + 4) >= length,
        None => closed,
    }
}

/// A player session of a known endpoint id, reading its chunks and keeping
/// every v2 message the session carried (`room_volume`, `controller_state`).
pub struct Player {
    /// The session.
    pub session: Session,
    /// Every v2 message received, in order.
    pub messages: Arc<Mutex<Vec<V2Message>>>,
    pending: Vec<u8>,
}

impl Player {
    /// Open a session as `endpoint`, declaring the player role and `extra`
    /// roles.
    pub fn connect(address: &str, endpoint: &str, extra_roles: u16) -> Player {
        let config = ClientConfig {
            extra_roles,
            ..ClientConfig::default()
        };
        Player::connect_with(address, endpoint, &config)
    }

    /// Open a session as `endpoint` with the Linux client's `config` (its
    /// `hello` and `capabilities` are what that configuration declares).
    pub fn connect_with(address: &str, endpoint: &str, config: &ClientConfig) -> Player {
        let mut me = EndpointIdentity::ephemeral(endpoint).expect("an identity");
        Player::connect_as(address, &mut me, config)
    }

    /// Open a session as the identity `me` (its id, its key and its pins,
    /// which a test keeps in a directory as the shipped client does).
    pub fn connect_as(address: &str, me: &mut EndpointIdentity, config: &ClientConfig) -> Player {
        let stream = TcpStream::connect(address).expect("the server is listening");
        stream
            .set_read_timeout(Some(Duration::from_millis(200)))
            .unwrap();
        let mut session = session::open(stream, me, config)
            .unwrap_or_else(|e| panic!("the v2 session opens: {}", e));
        let messages = Arc::new(Mutex::new(Vec::new()));
        {
            let messages = Arc::clone(&messages);
            session::also_hand(
                &mut session.reader,
                &session.announced,
                Box::new(move |m| messages.lock().unwrap().push(m.clone())),
            );
        }
        Player {
            session,
            messages,
            pending: Vec::new(),
        }
    }

    /// The session and the messages it records, for a test that drives its
    /// reader and writer from threads of its own.
    pub fn split(self) -> (Session, Arc<Mutex<Vec<V2Message>>>) {
        (self.session, self.messages)
    }

    /// The next audio chunk, or `None` within `limit`.
    pub fn next_chunk(&mut self, limit: Duration) -> Option<AudioChunk> {
        let deadline = Instant::now() + limit;
        let mut scratch = vec![0u8; 65_536];
        loop {
            let mut at = 0usize;
            let mut found = None;
            while at < self.pending.len() {
                let d = decode_frame(&self.pending[at..]);
                if d.consumed == 0 {
                    break;
                }
                at += d.consumed;
                if let FrameOutcome::Decoded(Message::AudioChunk(c)) = d.outcome {
                    found = Some(c);
                    break;
                }
            }
            self.pending.drain(..at);
            if found.is_some() {
                return found;
            }
            if Instant::now() >= deadline {
                return None;
            }
            match self.session.reader.read(&mut scratch) {
                Ok(0) => return None,
                Ok(n) => self.pending.extend_from_slice(&scratch[..n]),
                Err(_) => {}
            }
        }
    }

    /// Every `room_volume` received so far.
    pub fn room_volumes(&self) -> Vec<RoomVolume> {
        self.messages
            .lock()
            .unwrap()
            .iter()
            .filter_map(|m| match m {
                V2Message::RoomVolume(r) => Some(*r),
                _ => None,
            })
            .collect()
    }

    /// Read chunks until `done` holds of what was received, or panic naming
    /// `what` after `limit`.
    pub fn until(&mut self, what: &str, limit: Duration, done: impl Fn(&Player) -> bool) {
        let deadline = Instant::now() + limit;
        while !done(self) {
            assert!(
                Instant::now() < deadline,
                "{}: not within {:?}; messages {:?}",
                what,
                limit,
                self.messages.lock().unwrap()
            );
            let _ = self.next_chunk(Duration::from_millis(50));
        }
    }
}
