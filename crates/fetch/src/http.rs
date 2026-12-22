//! A blocking HTTP/1.1 client for one thing: `GET` a media URL and stream its
//! body. Hand-written over `std::net`, as the rest of chorus's HTTP is.
//!
//! One request per connection (`Connection: close`). The message syntax is RFC
//! 9112 (<https://www.rfc-editor.org/rfc/rfc9112>, read 2026-10-03): the status
//! line (section 4), header fields (section 5), and the three ways a body ends
//! (section 6.3): a chunked transfer coding (section 7.1), a `Content-Length`,
//! or the close of the connection. Redirects and `Range` are RFC 9110
//! (<https://www.rfc-editor.org/rfc/rfc9110>, sections 15.4 and 14, read
//! 2026-10-03). The one thing outside those: a SHOUTcast server's `ICY 200 OK`
//! status line, accepted as an HTTP/1.0 answer.
//!
//! Every connect goes through the fetch policy with the address the name
//! resolved to, and connects to that address.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::error::FetchError;
use crate::policy::{check_address, check_origin, is_own_address, Policy};
use crate::tls;
use crate::url::{Scheme, Url};

/// The `User-Agent` chorus sends.
pub const USER_AGENT: &str = concat!("chorus/", env!("CARGO_PKG_VERSION"));

/// How many of a name's allowed addresses are tried before giving up.
/// ASSUMED: enough for an IPv6 address that does not route and the IPv4 one
/// behind it, without multiplying the connect timeout by a long answer.
const MAX_CONNECT_ATTEMPTS: usize = 3;

/// The longest chunk-size line and the most trailer bytes accepted in a
/// chunked body. ASSUMED: a chunk size is a few hex digits and trailers are
/// rare; both bounds only stop a peer that never ends a line.
const MAX_CHUNK_LINE: usize = 256;
const MAX_TRAILER_BYTES: usize = 8 * 1024;

/// The size of the read buffer in front of the socket. ASSUMED: about one TLS
/// record; it bounds what is read ahead of the caller, it does not bound the
/// body.
const BUFFER_BYTES: usize = 16 * 1024;

/// What a fetch carries from request to request: the policy, and the TLS
/// client configuration once an https URL needed it (the roots are read once
/// per stream, not once per HLS segment).
pub(crate) struct Ctx {
    pub policy: Policy,
    tls: Option<Arc<rustls::ClientConfig>>,
    /// The caller's way to give a fetch up; `None` for a fetch nobody cancels.
    cancel: Option<Cancel>,
}

/// Asked by a cancellable fetch before every read and write of the socket, and
/// at least every [`CANCEL_SLICE`] while it waits for the network: `true` gives
/// the fetch up. It is asked often, so it should cost no more than a look at an
/// atomic or a clock.
pub type Cancel = Arc<dyn Fn() -> bool + Send + Sync>;

/// The longest a cancellable fetch waits on a connected socket (or sleeps
/// before an HLS playlist reload) between two looks at its [`Cancel`].
/// ASSUMED: 100 ms, short against anything a listener would call a delay
/// after pressing stop, long against the cost of one more `recv` call.
pub const CANCEL_SLICE: Duration = Duration::from_millis(100);

impl Ctx {
    pub fn new(policy: &Policy, cancel: Option<Cancel>) -> Ctx {
        Ctx {
            policy: policy.clone(),
            tls: None,
            cancel,
        }
    }

    /// Whether the caller gave the fetch up.
    pub fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|asked| asked())
    }

    /// Sleeps until `due`, in slices when the fetch can be cancelled.
    /// Returns `false` when it was cancelled first.
    pub fn sleep_until(&self, due: Instant) -> bool {
        loop {
            if self.cancelled() {
                return false;
            }
            let now = Instant::now();
            if due <= now {
                return true;
            }
            let left = due - now;
            std::thread::sleep(if self.cancel.is_some() {
                left.min(CANCEL_SLICE)
            } else {
                left
            });
        }
    }

    fn tls_config(&mut self) -> Result<Arc<rustls::ClientConfig>, FetchError> {
        if let Some(config) = &self.tls {
            return Ok(Arc::clone(config));
        }
        let config = tls::client_config(&self.policy)?;
        self.tls = Some(Arc::clone(&config));
        Ok(config)
    }
}

/// The words of the error a cancelled fetch ends with. Its kind is
/// `TimedOut`; a caller that cancelled knows it did and needs no more.
pub(crate) const CANCELLED: &str = "the fetch was cancelled";

/// The words of the error a read or write past [`Sock::hold_to`]'s deadline
/// ends with, over a response head. The TLS handshake has its own, and over
/// the trailers of a chunked body it is no error (`Body::read_trailers`).
const HEAD_LATE: &str = "the response headers did not arrive within the read timeout";

/// A connected socket whose reads and writes wait at most the policy's read
/// timeout, are held to a deadline while one is set, and, when the fetch can be
/// cancelled, look at the [`Cancel`] before they start and every
/// [`CANCEL_SLICE`] while they wait. It sits under TLS, so a wait that spans
/// several slices is invisible to rustls: it sees bytes, or one final timeout.
pub(crate) struct Sock {
    inner: TcpStream,
    cancel: Option<Cancel>,
    patience: Duration,
    /// The longest one wait in the kernel: the patience, or a cancel slice.
    slice: Duration,
    /// When every read and write must be over, whatever arrives meanwhile.
    deadline: Option<Instant>,
}

impl Sock {
    fn new(inner: TcpStream, patience: Duration, cancel: Option<Cancel>) -> io::Result<Sock> {
        let slice = if cancel.is_some() {
            patience.min(CANCEL_SLICE)
        } else {
            patience
        };
        inner.set_nodelay(true)?;
        let sock = Sock {
            inner,
            cancel,
            patience,
            slice,
            deadline: None,
        };
        sock.arm(slice)?;
        Ok(sock)
    }

    fn arm(&self, wait: Duration) -> io::Result<()> {
        self.inner.set_read_timeout(Some(wait))?;
        self.inner.set_write_timeout(Some(wait))
    }

    fn cancelled(&self) -> bool {
        self.cancel.as_ref().is_some_and(|asked| asked())
    }

    /// Holds every read and write from here on to `deadline`, or with `None`
    /// to the read timeout alone. It is kept here, under TLS, because one
    /// read of a TLS stream reads the socket until a whole record is in.
    pub fn hold_to(&mut self, deadline: Option<Instant>) -> io::Result<()> {
        self.deadline = deadline;
        self.arm(self.slice)
    }

    /// Runs `op` until it does something other than time out, the policy's
    /// patience runs out, the deadline passes, or the fetch is cancelled.
    fn patiently<T>(
        &mut self,
        mut op: impl FnMut(&mut TcpStream) -> io::Result<T>,
    ) -> io::Result<T> {
        let began = Instant::now();
        // Asked before the socket is touched, not only when a wait times out: a
        // peer that always has a byte ready never lets one time out, and one
        // read of a TLS stream comes back here until a whole record is in.
        if self.cancelled() {
            return Err(io::Error::new(io::ErrorKind::TimedOut, CANCELLED));
        }
        loop {
            if let Some(due) = self.deadline {
                let left = due.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, HEAD_LATE));
                }
                self.arm(self.slice.min(left))?;
            }
            match op(&mut self.inner) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    if self.cancelled() {
                        return Err(io::Error::new(io::ErrorKind::TimedOut, CANCELLED));
                    }
                    if self.deadline.is_some_and(|due| Instant::now() >= due) {
                        continue;
                    }
                    let one_wait = self.cancel.is_none() && self.deadline.is_none();
                    if one_wait || began.elapsed() >= self.patience {
                        return Err(e);
                    }
                }
                other => return other,
            }
        }
    }
}

impl Read for Sock {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.patiently(|sock| sock.read(buf))
    }
}

impl Write for Sock {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.patiently(|sock| sock.write(buf))
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// The socket, plain or under TLS.
pub(crate) enum Transport {
    Plain(Sock),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, Sock>>),
}

/// A reader whose reads can be held to a deadline as a whole.
pub(crate) trait Hold: Read {
    /// Holds every read from here on to `deadline`, or with `None` to the read
    /// timeout alone. A read past it is an error of kind `TimedOut`.
    fn hold_to(&mut self, deadline: Option<Instant>) -> io::Result<()>;
}

impl Hold for Transport {
    /// [`Sock::hold_to`] on the socket, under TLS or not.
    fn hold_to(&mut self, deadline: Option<Instant>) -> io::Result<()> {
        match self {
            Transport::Plain(sock) => sock.hold_to(deadline),
            Transport::Tls(tls) => tls.sock.hold_to(deadline),
        }
    }
}

impl Read for Transport {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let got = match self {
            Transport::Plain(sock) => sock.read(buf),
            // A peer that closes the socket without a TLS close_notify is an
            // end of stream here, as it is for plain HTTP: a body with a
            // length or a chunked coding still notices that it was cut short,
            // and a body that ends at the close has no other end to offer.
            Transport::Tls(tls) => match tls.read(buf) {
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(0),
                other => other,
            },
        };
        got.map_err(timeout_named)
    }
}

impl Write for Transport {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Transport::Plain(sock) => sock.write(buf),
            Transport::Tls(tls) => tls.write(buf),
        }
        .map_err(timeout_named)
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Transport::Plain(sock) => sock.flush(),
            Transport::Tls(tls) => tls.flush(),
        }
    }
}

/// A socket timeout surfaces as `WouldBlock` on Linux; callers see `TimedOut`.
fn timeout_named(e: io::Error) -> io::Error {
    if e.kind() == io::ErrorKind::TimedOut
        && e.get_ref()
            .is_some_and(|m| [CANCELLED, HEAD_LATE].contains(&m.to_string().as_str()))
    {
        return e;
    }
    match e.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => io::Error::new(
            io::ErrorKind::TimedOut,
            "the server sent nothing within the read timeout",
        ),
        _ => e,
    }
}

/// A reader with a buffer in front of it, so the head can be read a byte at a
/// time and what follows the head is still there for the body.
pub(crate) struct Buffered<R> {
    inner: R,
    buf: Box<[u8]>,
    start: usize,
    end: usize,
}

impl<R: Read> Buffered<R> {
    pub fn new(inner: R) -> Buffered<R> {
        Buffered {
            inner,
            buf: vec![0; BUFFER_BYTES].into_boxed_slice(),
            start: 0,
            end: 0,
        }
    }

    /// The next byte, or `None` at the end of the stream.
    fn byte(&mut self) -> io::Result<Option<u8>> {
        if self.start == self.end {
            // Emptied before the read: after one that fails, the bytes handed
            // out already must not be handed out again.
            (self.start, self.end) = (0, 0);
            self.end = loop {
                match self.inner.read(&mut self.buf) {
                    // Nothing was read and nothing is wrong. A caller that saw
                    // this would lose the line it is in the middle of.
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    read => break read?,
                }
            };
            if self.end == 0 {
                return Ok(None);
            }
        }
        let b = self.buf[self.start];
        self.start += 1;
        Ok(Some(b))
    }

    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.start < self.end {
            let n = out.len().min(self.end - self.start);
            out[..n].copy_from_slice(&self.buf[self.start..self.start + n]);
            self.start += n;
            return Ok(n);
        }
        self.inner.read(out)
    }

    /// One line without its terminator (CRLF or a bare LF), or `None` when
    /// the stream ends before a line does. `budget` is decremented by the
    /// bytes consumed; running out is `Err(None)`. A `deadline` is looked at
    /// before every read of the stream, so a line that drips in is held to it.
    fn line(
        &mut self,
        budget: &mut usize,
        deadline: Option<Instant>,
    ) -> Result<Option<Vec<u8>>, Option<io::Error>> {
        let mut line = Vec::new();
        loop {
            if *budget == 0 {
                return Err(None);
            }
            if self.start == self.end && deadline.is_some_and(|due| Instant::now() > due) {
                return Err(Some(io::Error::new(io::ErrorKind::TimedOut, HEAD_LATE)));
            }
            match self.byte().map_err(Some)? {
                None => return Ok(None),
                Some(b'\n') => {
                    *budget -= 1;
                    if line.last() == Some(&b'\r') {
                        line.pop();
                    }
                    return Ok(Some(line));
                }
                Some(b) => {
                    *budget -= 1;
                    line.push(b);
                }
            }
        }
    }
}

/// A response's header fields, names lower-cased, in the order received.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Headers(Vec<(String, String)>);

impl Headers {
    /// The first field of that (lower-case) name.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        self.0
            .iter()
            .filter(move |(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// A response's status line and header fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Head {
    pub status: u16,
    /// HTTP/1.1 or later: false for HTTP/1.0 and for `ICY`.
    pub http11: bool,
    pub headers: Headers,
}

/// Reads a response head. `deadline` bounds the whole head, so a server that
/// sends a byte now and then cannot hold a fetch for the header bound times
/// the read timeout.
pub(crate) fn read_head<R: Read>(
    conn: &mut Buffered<R>,
    max_header_bytes: usize,
    deadline: Instant,
) -> Result<Head, FetchError> {
    let mut budget = max_header_bytes;
    let mut next_line = |conn: &mut Buffered<R>| -> Result<Vec<u8>, FetchError> {
        match conn.line(&mut budget, Some(deadline)) {
            Ok(Some(line)) => Ok(line),
            Ok(None) => Err(FetchError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the connection closed before the response headers ended",
            ))),
            Err(Some(e)) => Err(FetchError::Io(e)),
            Err(None) => Err(FetchError::Refused(format!(
                "response headers larger than {max_header_bytes} bytes"
            ))),
        }
    };
    let status_line = next_line(conn)?;
    let (status, http11) = parse_status_line(&status_line)?;
    let mut fields: Vec<(String, String)> = Vec::new();
    loop {
        let line = next_line(conn)?;
        if line.is_empty() {
            break;
        }
        let text = String::from_utf8_lossy(&line);
        if line[0] == b' ' || line[0] == b'\t' {
            // A folded line (obsolete, RFC 9112 section 5.2) continues the
            // field before it.
            if let Some((_, value)) = fields.last_mut() {
                value.push(' ');
                value.push_str(text.trim());
            }
            continue;
        }
        // A line with no colon is not a field; old stream servers send them.
        if let Some((name, value)) = text.split_once(':') {
            fields.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    Ok(Head {
        status,
        http11,
        headers: Headers(fields),
    })
}

/// `HTTP/1.1 200 OK`, `HTTP/1.0 200 OK` or SHOUTcast's `ICY 200 OK`.
fn parse_status_line(line: &[u8]) -> Result<(u16, bool), FetchError> {
    let bad = || {
        FetchError::Malformed(format!(
            "http: not a status line: {:?}",
            String::from_utf8_lossy(&line[..line.len().min(40)])
        ))
    };
    let text = std::str::from_utf8(line).map_err(|_| bad())?;
    let mut parts = text.splitn(3, ' ');
    let version = parts.next().ok_or_else(bad)?;
    let http11 = match version {
        "ICY" | "HTTP/1.0" => false,
        v if v.starts_with("HTTP/1.") && v.len() == 8 && v.as_bytes()[7].is_ascii_digit() => true,
        _ => return Err(bad()),
    };
    let code = parts.next().ok_or_else(bad)?;
    if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return Err(bad());
    }
    let status: u16 = code.parse().map_err(|_| bad())?;
    if status < 100 {
        return Err(bad());
    }
    Ok((status, http11))
}

/// How a body ends (RFC 9112 section 6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Framing {
    /// This many bytes remain.
    Length(u64),
    /// Chunked transfer coding.
    Chunked(Chunk),
    /// The body is everything until the connection closes: a live stream.
    UntilClose,
    /// The body has ended.
    Done,
}

/// Where a chunked body's decoder is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Chunk {
    /// At a chunk-size line.
    Size,
    /// Inside a chunk with this many bytes left.
    Data(u64),
    /// At the CRLF after a chunk's data.
    DataEnd,
    /// Nowhere known: an error came with a line between the chunks half read,
    /// or the line made no sense. What follows cannot be told from a chunk
    /// size, so every later read is an error.
    Lost,
}

/// The framing a response head declares.
pub(crate) fn framing_of(head: &Head) -> Result<Framing, FetchError> {
    if head.status == 204 || head.status == 304 || head.status < 200 {
        return Ok(Framing::Done);
    }
    let mut codings = head
        .headers
        .all("transfer-encoding")
        .flat_map(|v| v.split(','))
        .map(|c| c.trim().to_ascii_lowercase())
        .filter(|c| !c.is_empty() && c != "identity")
        .peekable();
    if codings.peek().is_some() {
        let all: Vec<String> = codings.collect();
        if all.len() == 1 && all[0] == "chunked" {
            return Ok(Framing::Chunked(Chunk::Size));
        }
        return Err(FetchError::Unsupported(format!(
            "http: transfer coding {}",
            all.join(", ")
        )));
    }
    let mut length: Option<u64> = None;
    for value in head.headers.all("content-length") {
        for part in value.split(',') {
            let part = part.trim();
            let parsed = match part.parse::<u64>() {
                Ok(n) if part.bytes().all(|b| b.is_ascii_digit()) => n,
                _ => {
                    return Err(FetchError::Malformed(
                        "http: Content-Length is not a number".into(),
                    ))
                }
            };
            if length.is_some_and(|seen| seen != parsed) {
                return Err(FetchError::Malformed(
                    "http: two different Content-Length values".into(),
                ));
            }
            length = Some(parsed);
        }
    }
    Ok(match length {
        Some(0) => Framing::Done,
        Some(n) => Framing::Length(n),
        None => Framing::UntilClose,
    })
}

/// A response body being read: never buffered whole, read at the caller's
/// pace.
pub(crate) struct Body<R> {
    conn: Buffered<R>,
    framing: Framing,
    /// The most time the trailer section may take: the policy's read timeout.
    patience: Duration,
    /// Bytes read ahead by `peek`, handed out again first.
    ahead: Vec<u8>,
}

fn cut_short(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::UnexpectedEof, format!("http: {what}"))
}

fn bad_chunk(what: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("http: chunked body: {what}"),
    )
}

impl<R: Hold> Body<R> {
    /// `patience` bounds the trailer section of a chunked body as a whole.
    pub fn new(conn: Buffered<R>, framing: Framing, patience: Duration) -> Body<R> {
        Body {
            conn,
            framing,
            patience,
            ahead: Vec::new(),
        }
    }

    /// Up to the first `n` bytes of what is left, without consuming them
    /// (fewer only when the body ends first).
    pub fn peek(&mut self, n: usize) -> io::Result<&[u8]> {
        while self.ahead.len() < n {
            let mut more = vec![0u8; n - self.ahead.len()];
            let got = self.read_framed(&mut more)?;
            if got == 0 {
                break;
            }
            self.ahead.extend_from_slice(&more[..got]);
        }
        Ok(&self.ahead[..self.ahead.len().min(n)])
    }

    /// Reads and drops `n` bytes; an early end is an error.
    pub fn skip(&mut self, mut n: u64) -> io::Result<()> {
        let mut scratch = [0u8; 4096];
        while n > 0 {
            let want = scratch.len().min(usize::try_from(n).unwrap_or(usize::MAX));
            let got = self.read(&mut scratch[..want])?;
            if got == 0 {
                return Err(cut_short("the body ended inside a skipped range"));
            }
            n -= got as u64;
        }
        Ok(())
    }

    /// One line between the chunks. It leaves the body [`Chunk::Lost`], and a
    /// caller that made sense of the line says where the body is now. Only an
    /// error before the line's first byte, which loses nothing, leaves the body
    /// where it was, to be read again. (In the trailers that is `Lost` from the
    /// second line on, which is safe: all of the content is in.)
    fn chunk_line(&mut self, budget: &mut usize) -> io::Result<Vec<u8>> {
        let (before, whole) = (self.framing, *budget);
        self.framing = Framing::Chunked(Chunk::Lost);
        match self.conn.line(budget, None) {
            Ok(Some(line)) => Ok(line),
            Ok(None) => Err(cut_short("the connection closed inside a chunked body")),
            Err(Some(e)) => {
                if *budget == whole {
                    self.framing = before;
                }
                Err(e)
            }
            Err(None) => Err(bad_chunk("a line is too long")),
        }
    }

    /// Reads and drops the trailer section: fields until an empty line.
    ///
    /// It is held as a whole to the read timeout, as the head is, so a server
    /// that drips it cannot hold the reader for the size bound times the read
    /// timeout. Past the deadline the body has ended, and that is no error: the
    /// chunk of size 0 was read, so every byte of the content is in and was
    /// checked against its chunk sizes, the trailer fields are dropped anyway,
    /// and the connection is not used again. An error here would fail a track
    /// that arrived whole. Trailers that break a bound or are cut by a close
    /// are errors as before, and so is a fetch cancelled before the deadline.
    fn read_trailers(&mut self) -> io::Result<()> {
        let due = Instant::now() + self.patience;
        self.conn.inner.hold_to(Some(due))?;
        let mut budget = MAX_TRAILER_BYTES;
        loop {
            match self.chunk_line(&mut budget) {
                Ok(line) if line.is_empty() => return Ok(()),
                Ok(_) => {}
                // A cancel is a `TimedOut` too, but one from before the deadline.
                Err(e) if e.kind() == io::ErrorKind::TimedOut && Instant::now() >= due => {
                    return Ok(())
                }
                Err(e) => return Err(e),
            }
        }
    }

    fn read_framed(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        loop {
            match self.framing {
                Framing::Done => return Ok(0),
                Framing::UntilClose => {
                    let n = self.conn.read(out)?;
                    if n == 0 {
                        self.framing = Framing::Done;
                    }
                    return Ok(n);
                }
                Framing::Length(left) => {
                    let want = out.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                    let n = self.conn.read(&mut out[..want])?;
                    if n == 0 {
                        return Err(cut_short(
                            "the connection closed before Content-Length bytes arrived",
                        ));
                    }
                    let left = left - n as u64;
                    self.framing = if left == 0 {
                        Framing::Done
                    } else {
                        Framing::Length(left)
                    };
                    return Ok(n);
                }
                Framing::Chunked(Chunk::Size) => {
                    let mut budget = MAX_CHUNK_LINE;
                    let line = self.chunk_line(&mut budget)?;
                    let text = String::from_utf8_lossy(&line);
                    // A chunk extension (RFC 9112 section 7.1.1) is ignored.
                    let digits = text.split(';').next().unwrap_or("").trim();
                    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(bad_chunk("a chunk size is not hexadecimal"));
                    }
                    let size = u64::from_str_radix(digits, 16)
                        .map_err(|_| bad_chunk("a chunk size is too large"))?;
                    if size == 0 {
                        self.read_trailers()?;
                        self.framing = Framing::Done;
                    } else {
                        self.framing = Framing::Chunked(Chunk::Data(size));
                    }
                }
                Framing::Chunked(Chunk::Data(left)) => {
                    let want = out.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                    let n = self.conn.read(&mut out[..want])?;
                    if n == 0 {
                        return Err(cut_short("the connection closed inside a chunk"));
                    }
                    let left = left - n as u64;
                    self.framing = Framing::Chunked(if left == 0 {
                        Chunk::DataEnd
                    } else {
                        Chunk::Data(left)
                    });
                    return Ok(n);
                }
                Framing::Chunked(Chunk::DataEnd) => {
                    let mut budget = 2;
                    if !self.chunk_line(&mut budget)?.is_empty() {
                        return Err(bad_chunk("no line end after a chunk"));
                    }
                    self.framing = Framing::Chunked(Chunk::Size);
                }
                Framing::Chunked(Chunk::Lost) => {
                    return Err(bad_chunk("read on after an error between its chunks"));
                }
            }
        }
    }
}

impl<R: Hold> Read for Body<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if !self.ahead.is_empty() {
            let n = out.len().min(self.ahead.len());
            out[..n].copy_from_slice(&self.ahead[..n]);
            self.ahead.drain(..n);
            return Ok(n);
        }
        self.read_framed(out)
    }
}

/// The request chorus sends. `range_from` asks for the body from that byte on
/// (RFC 9110 section 14.1.2); `icy` says the client understands in-band
/// stream metadata.
pub(crate) fn request_bytes(url: &Url, range_from: Option<u64>, icy: bool) -> String {
    let mut request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: {}\r\nAccept: */*\r\nAccept-Encoding: identity\r\n",
        url.target,
        url.host_header(),
        USER_AGENT
    );
    if icy {
        request.push_str("Icy-MetaData: 1\r\n");
    }
    if let Some(from) = range_from {
        request.push_str(&format!("Range: bytes={from}-\r\n"));
    }
    request.push_str("Connection: close\r\n\r\n");
    request
}

/// The addresses a URL's host stands for: the literal itself, or what the
/// system resolver answers, once.
fn resolve(url: &Url) -> Result<Vec<SocketAddr>, FetchError> {
    if let Some(ip) = url.literal {
        return Ok(vec![SocketAddr::new(ip, url.port)]);
    }
    let addrs: Vec<SocketAddr> = (url.host.as_str(), url.port)
        .to_socket_addrs()
        .map_err(|e| {
            FetchError::Io(io::Error::new(
                e.kind(),
                format!("cannot resolve {}: {e}", url.host),
            ))
        })?
        .collect();
    if addrs.is_empty() {
        return Err(FetchError::Io(io::Error::new(
            io::ErrorKind::NotFound,
            format!("{} resolves to no address", url.host),
        )));
    }
    Ok(addrs)
}

/// Resolves, checks every address against the policy, and connects to an
/// address that passed: the address checked is the address connected to. A
/// refused address is never connected to; when every address is refused the
/// first refusal is the error and no socket was opened.
fn connect(ctx: &mut Ctx, url: &Url) -> Result<Transport, FetchError> {
    // (goal 18) A fetch held to origins goes nowhere else: asked here, where
    // every connection is made, so a redirect, a playlist and a segment are
    // held to it like the first URL, and before the name is resolved.
    check_origin(url, &ctx.policy)?;
    let mut refusal = None;
    let mut allowed = Vec::new();
    for addr in resolve(url)? {
        match check_address(addr, &ctx.policy, &is_own_address) {
            Ok(()) => allowed.push(addr),
            Err(e) => {
                refusal.get_or_insert(e);
            }
        }
    }
    if allowed.is_empty() {
        return Err(
            refusal.unwrap_or_else(|| FetchError::Io(io::Error::from(io::ErrorKind::NotFound)))
        );
    }
    // The roots are read before any socket is opened, so a missing bundle
    // is an error that reached no server.
    let tls_config = match url.scheme {
        Scheme::Http => None,
        Scheme::Https => Some(ctx.tls_config()?),
    };
    let mut failure = None;
    for addr in allowed.into_iter().take(MAX_CONNECT_ATTEMPTS) {
        if ctx.cancelled() {
            return Err(FetchError::Io(io::Error::new(
                io::ErrorKind::TimedOut,
                CANCELLED,
            )));
        }
        match TcpStream::connect_timeout(&addr, ctx.policy.connect_timeout) {
            Ok(sock) => {
                let mut sock = Sock::new(sock, ctx.policy.read_timeout, ctx.cancel.clone())?;
                return match tls_config {
                    None => Ok(Transport::Plain(sock)),
                    Some(config) => {
                        // The handshake as a whole, then `get` holds the head.
                        sock.hold_to(Some(Instant::now() + ctx.policy.read_timeout))?;
                        Ok(Transport::Tls(Box::new(tls::handshake(config, url, sock)?)))
                    }
                };
            }
            Err(e) => {
                failure.get_or_insert(io::Error::new(e.kind(), format!("connect to {addr}: {e}")));
            }
        }
    }
    Err(FetchError::Io(failure.unwrap_or_else(|| {
        io::Error::from(io::ErrorKind::NotFound)
    })))
}

/// A response whose status was 200 or 206, with its body still on the wire.
pub(crate) struct Response {
    /// The URL that answered, after redirects.
    pub url: Url,
    pub head: Head,
    pub body: Body<Transport>,
}

impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Response({} {})", self.head.status, self.url)
    }
}

/// `GET url`, following redirects (301, 302, 303, 307, 308; RFC 9110 section
/// 15.4) up to the policy's bound. Every hop is parsed, checked and connected
/// like the first. A status other than 200 or 206 is `FetchError::Http`.
pub(crate) fn get(
    ctx: &mut Ctx,
    url: &Url,
    range_from: Option<u64>,
    icy: bool,
) -> Result<Response, FetchError> {
    let mut url = url.clone();
    let mut redirects = 0u32;
    loop {
        let transport = connect(ctx, &url)?;
        let deadline = Instant::now() + ctx.policy.read_timeout;
        let mut conn = Buffered::new(transport);
        conn.inner.hold_to(Some(deadline))?;
        conn.inner
            .write_all(request_bytes(&url, range_from, icy).as_bytes())
            .and_then(|()| conn.inner.flush())?;
        let head = loop {
            let head = read_head(&mut conn, ctx.policy.max_header_bytes, deadline)?;
            // Interim responses (RFC 9110 section 15.2) come before the real one.
            if head.status >= 200 {
                break head;
            }
        };
        match head.status {
            200 | 206 => {
                if let Some(coding) = content_coding(&head.headers) {
                    return Err(FetchError::Unsupported(format!(
                        "http: content coding {coding}"
                    )));
                }
                let framing = framing_of(&head)?;
                // The body comes at the reader's pace: no deadline from here
                // to its trailers.
                conn.inner.hold_to(None)?;
                return Ok(Response {
                    url,
                    head,
                    body: Body::new(conn, framing, ctx.policy.read_timeout),
                });
            }
            301 | 302 | 303 | 307 | 308 => {
                redirects += 1;
                if redirects > u32::from(ctx.policy.max_redirects) {
                    return Err(FetchError::Refused(format!(
                        "more than {} redirects",
                        ctx.policy.max_redirects
                    )));
                }
                let Some(location) = head.headers.get("location") else {
                    return Err(FetchError::Malformed(format!(
                        "http: a {} redirect with no Location",
                        head.status
                    )));
                };
                url = url.join(location)?;
            }
            status => return Err(FetchError::Http(status)),
        }
    }
}

/// The content codings a response names other than `identity` (RFC 9110
/// section 8.4), or `None` when its body is as it is.
fn content_coding(headers: &Headers) -> Option<String> {
    let codings: Vec<&str> = headers
        .all("content-encoding")
        .flat_map(|v| v.split(','))
        .map(str::trim)
        .filter(|c| !c.is_empty() && !c.eq_ignore_ascii_case("identity"))
        .collect();
    (!codings.is_empty()).then(|| codings.join(", "))
}

/// The first byte position of a `Content-Range: bytes first-last/total`
/// (RFC 9110 section 14.4), and the total when it is given.
pub(crate) fn content_range(value: &str) -> Option<(u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes")?.trim_start();
    let (range, total) = rest.split_once('/')?;
    let (first, _last) = range.split_once('-')?;
    let first = first.trim().parse().ok()?;
    Some((first, total.trim().parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::time::Duration;

    /// A reader that hands out its bytes in pieces of a fixed size.
    struct Pieces {
        data: Vec<u8>,
        at: usize,
        piece: usize,
    }

    impl Read for Pieces {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            let n = self.piece.min(out.len()).min(self.data.len() - self.at);
            out[..n].copy_from_slice(&self.data[self.at..self.at + n]);
            self.at += n;
            Ok(n)
        }
    }

    impl Hold for Pieces {
        fn hold_to(&mut self, _: Option<Instant>) -> io::Result<()> {
            Ok(())
        }
    }

    /// Longer than any test here takes: `Pieces` never waits.
    const PATIENCE: Duration = Duration::from_secs(5);

    fn conn(data: &[u8], piece: usize) -> Buffered<Pieces> {
        Buffered::new(Pieces {
            data: data.to_vec(),
            at: 0,
            piece,
        })
    }

    fn head_of(text: &str) -> Result<Head, FetchError> {
        let deadline = Instant::now() + Duration::from_secs(5);
        read_head(&mut conn(text.as_bytes(), 3), 1024, deadline)
    }

    fn body_of(wire: &[u8], framing: Framing, piece: usize, read: usize) -> io::Result<Vec<u8>> {
        let mut body = Body::new(conn(wire, piece), framing, PATIENCE);
        let mut out = Vec::new();
        let mut buf = vec![0u8; read];
        loop {
            match body.read(&mut buf)? {
                0 => return Ok(out),
                n => out.extend_from_slice(&buf[..n]),
            }
        }
    }

    #[test]
    fn status_lines_parse() {
        assert_eq!(parse_status_line(b"HTTP/1.1 200 OK").unwrap(), (200, true));
        assert_eq!(
            parse_status_line(b"HTTP/1.0 302 Found").unwrap(),
            (302, false)
        );
        assert_eq!(parse_status_line(b"ICY 200 OK").unwrap(), (200, false));
        assert_eq!(parse_status_line(b"HTTP/1.1 404").unwrap(), (404, true));
        assert_eq!(
            parse_status_line(b"HTTP/1.1 206 Partial Content").unwrap(),
            (206, true)
        );
        for bad in [
            &b"HTTP/2 200 OK"[..],
            b"HTTP/1.1 20 OK",
            b"HTTP/1.1 2000 OK",
            b"HTTP/1.1 abc OK",
            b"HTTP/1.1 099 Low",
            b"SSH-2.0-OpenSSH",
            b"",
            b"ICY",
            b"\xff\xfb\x90\x00",
        ] {
            assert!(
                matches!(parse_status_line(bad), Err(FetchError::Malformed(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_head_parses_with_folded_lines_and_bare_line_feeds() {
        let head = head_of(
            "HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\nICY-Name:  Example Radio \r\n\
             X-Folded: a\r\n  b\r\nnot a field\r\nContent-Length: 5\n\nhello",
        )
        .unwrap();
        assert_eq!(head.status, 200);
        assert!(head.http11);
        assert_eq!(head.headers.get("content-type"), Some("audio/mpeg"));
        assert_eq!(head.headers.get("icy-name"), Some("Example Radio"));
        assert_eq!(head.headers.get("x-folded"), Some("a b"));
        assert_eq!(head.headers.get("content-length"), Some("5"));
        assert_eq!(head.headers.get("absent"), None);
    }

    #[test]
    fn the_body_starts_right_after_the_head() {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut c = conn(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello", 64);
        let head = read_head(&mut c, 1024, deadline).unwrap();
        let mut body = Body::new(c, framing_of(&head).unwrap(), PATIENCE);
        let mut out = Vec::new();
        body.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"hello");
    }

    #[test]
    fn oversize_headers_are_refused_by_name() {
        let big = format!("HTTP/1.1 200 OK\r\nX-Pad: {}\r\n\r\n", "a".repeat(2000));
        match head_of(&big) {
            Err(FetchError::Refused(rule)) => {
                assert_eq!(rule, "response headers larger than 1024 bytes")
            }
            other => panic!("{other:?}"),
        }
        // Exactly at the bound is accepted.
        let exact = "HTTP/1.1 200 OK\r\n\r\n";
        let deadline = Instant::now() + Duration::from_secs(5);
        assert!(read_head(&mut conn(exact.as_bytes(), 3), exact.len(), deadline).is_ok());
        assert!(matches!(
            read_head(&mut conn(exact.as_bytes(), 3), exact.len() - 1, deadline),
            Err(FetchError::Refused(_))
        ));
    }

    #[test]
    fn a_head_that_ends_early_or_late_is_an_error() {
        assert!(matches!(
            head_of("HTTP/1.1 200 OK\r\nContent-Type: a"),
            Err(FetchError::Io(e)) if e.kind() == io::ErrorKind::UnexpectedEof
        ));
        let past = Instant::now() - Duration::from_millis(1);
        assert!(matches!(
            read_head(&mut conn(b"HTTP/1.1 200 OK\r\n\r\n", 3), 1024, past),
            Err(FetchError::Io(e)) if e.kind() == io::ErrorKind::TimedOut
        ));
    }

    fn framing(text: &str) -> Result<Framing, FetchError> {
        framing_of(&head_of(text).unwrap())
    }

    #[test]
    fn framing_follows_the_head() {
        assert_eq!(
            framing("HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n").unwrap(),
            Framing::Length(10)
        );
        assert_eq!(
            framing("HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n").unwrap(),
            Framing::Done
        );
        assert_eq!(
            framing("ICY 200 OK\r\nicy-br: 128\r\n\r\n").unwrap(),
            Framing::UntilClose
        );
        assert_eq!(
            framing("HTTP/1.1 204 No Content\r\n\r\n").unwrap(),
            Framing::Done
        );
        // Chunked wins over a length (RFC 9112 section 6.3, rule 3).
        assert_eq!(
            framing("HTTP/1.1 200 OK\r\nContent-Length: 10\r\nTransfer-Encoding: Chunked\r\n\r\n")
                .unwrap(),
            Framing::Chunked(Chunk::Size)
        );
        assert_eq!(
            framing("HTTP/1.1 200 OK\r\nContent-Length: 7\r\nContent-Length: 7\r\n\r\n").unwrap(),
            Framing::Length(7)
        );
        assert!(matches!(
            framing("HTTP/1.1 200 OK\r\nContent-Length: 7\r\nContent-Length: 8\r\n\r\n"),
            Err(FetchError::Malformed(_))
        ));
        assert!(matches!(
            framing("HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n"),
            Err(FetchError::Malformed(_))
        ));
        assert!(matches!(
            framing("HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip, chunked\r\n\r\n"),
            Err(FetchError::Unsupported(what)) if what == "http: transfer coding gzip, chunked"
        ));
    }

    #[test]
    fn a_length_body_ends_at_its_length_and_notices_a_short_one() {
        for piece in [1, 2, 5, 64] {
            assert_eq!(
                body_of(b"helloEXTRA", Framing::Length(5), piece, 3).unwrap(),
                b"hello"
            );
        }
        let err = body_of(b"hel", Framing::Length(5), 2, 8).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn an_until_close_body_is_everything() {
        assert_eq!(
            body_of(b"all of it", Framing::UntilClose, 2, 4).unwrap(),
            b"all of it"
        );
        assert_eq!(body_of(b"", Framing::UntilClose, 2, 4).unwrap(), b"");
    }

    #[test]
    fn chunked_bodies_decode_at_any_piece_size() {
        let wire = b"5\r\nhello\r\n1;ext=1\r\n \r\nA\r\nworld01234\r\n0\r\nTrailer: x\r\n\r\nNEXT";
        for piece in [1, 2, 3, 7, 64] {
            for read in [1, 4, 64] {
                assert_eq!(
                    body_of(wire, Framing::Chunked(Chunk::Size), piece, read).unwrap(),
                    b"hello world01234",
                    "pieces of {piece}, reads of {read}"
                );
            }
        }
        // Bare line feeds are tolerated.
        assert_eq!(
            body_of(b"3\nabc\n0\n\n", Framing::Chunked(Chunk::Size), 2, 8).unwrap(),
            b"abc"
        );
    }

    #[test]
    fn broken_chunked_bodies_are_errors() {
        let chunked = Framing::Chunked(Chunk::Size);
        for (wire, kind) in [
            (&b"5\r\nhel"[..], io::ErrorKind::UnexpectedEof),
            (b"5\r\nhello\r\n", io::ErrorKind::UnexpectedEof),
            (b"5\r\nhello\r\n0\r\n", io::ErrorKind::UnexpectedEof),
            (b"zz\r\nhello\r\n", io::ErrorKind::InvalidData),
            (b"\r\nhello\r\n", io::ErrorKind::InvalidData),
            (b"-5\r\nhello\r\n", io::ErrorKind::InvalidData),
            (b"5\r\nhelloXX\r\n", io::ErrorKind::InvalidData),
            (b"fffffffffffffffff\r\n", io::ErrorKind::InvalidData),
        ] {
            let err = body_of(wire, chunked, 3, 8).unwrap_err();
            assert_eq!(err.kind(), kind, "{:?}", String::from_utf8_lossy(wire));
        }
        let long = vec![b'1'; MAX_CHUNK_LINE + 10];
        assert_eq!(
            body_of(&long, chunked, 64, 8).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    /// A reader that hands out its pieces in turn; an empty one is a timeout.
    struct Stalls(VecDeque<&'static [u8]>);

    impl Read for Stalls {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            match self.0.pop_front() {
                None => Ok(0),
                Some([]) => Err(io::ErrorKind::TimedOut.into()),
                Some(piece) => {
                    let n = piece.len().min(out.len());
                    out[..n].copy_from_slice(&piece[..n]);
                    if n < piece.len() {
                        self.0.push_front(&piece[n..]);
                    }
                    Ok(n)
                }
            }
        }
    }

    impl Hold for Stalls {
        fn hold_to(&mut self, _: Option<Instant>) -> io::Result<()> {
            Ok(())
        }
    }

    fn stalling(pieces: &[&'static [u8]]) -> Body<Stalls> {
        let conn = Buffered::new(Stalls(pieces.iter().copied().collect()));
        Body::new(conn, Framing::Chunked(Chunk::Size), PATIENCE)
    }

    #[test]
    fn a_chunked_body_that_lost_its_place_stays_failed() {
        // Read on, each of these came to a clean end that the server never sent
        // or that came after an error.
        let cases: [&[&'static [u8]]; 4] = [
            // Inside a chunk size: 1000 is not 10, and not 00.
            &[b"10", b"", b"00\r\n\r\n"],
            // Between a chunk size and its line end.
            &[b"5", b"", b"\r\nhello\r\n0\r\n\r\n"],
            // Inside the trailers, before a line that looks like a last chunk.
            &[b"0\r\nA: b\r\n", b"", b"0\r\n\r\n"],
            // No timeout: something other than a line end after a chunk.
            &[b"1\r\naX\n\r\n0\r\n\r\n"],
        ];
        for pieces in cases {
            let mut body = stalling(pieces);
            let mut buf = [0u8; 8];
            while let Ok(n) = body.read(&mut buf) {
                assert!(n > 0, "{pieces:?} ended before its error");
            }
            for _ in 0..8 {
                let again = body.read(&mut buf);
                assert!(again.is_err(), "{pieces:?} then read {again:?}");
            }
        }
    }

    #[test]
    fn bytes_handed_out_are_not_handed_out_again_after_a_read_that_failed() {
        let mut conn = Buffered::new(Stalls([&b"ab"[..], b"", b"c"].into()));
        assert_eq!(conn.byte().unwrap(), Some(b'a'));
        assert_eq!(conn.byte().unwrap(), Some(b'b'));
        assert_eq!(conn.byte().unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(conn.byte().unwrap(), Some(b'c'));
        assert_eq!(conn.byte().unwrap(), None);
    }

    #[test]
    fn a_timeout_that_loses_nothing_can_be_read_past() {
        // Inside a chunk's data, before its line end, before a chunk size.
        let mut body = stalling(&[b"5\r\nhe", b"", b"llo", b"", b"\r\n", b"", b"0\r\n\r\n"]);
        let (mut got, mut timeouts) = (Vec::new(), 0);
        let mut buf = [0u8; 8];
        loop {
            match body.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => got.extend_from_slice(&buf[..n]),
                Err(e) => {
                    assert_eq!(e.kind(), io::ErrorKind::TimedOut);
                    timeouts += 1;
                }
            }
        }
        assert_eq!((got.as_slice(), timeouts), (&b"hello"[..], 3));
    }

    #[test]
    fn peek_does_not_consume_and_skip_does() {
        let mut body = Body::new(
            conn(b"3\r\n#EX\r\n4\r\nTM3U\r\n2\r\n\nx\r\n0\r\n\r\n", 2),
            Framing::Chunked(Chunk::Size),
            PATIENCE,
        );
        assert_eq!(body.peek(7).unwrap(), b"#EXTM3U");
        assert_eq!(body.peek(3).unwrap(), b"#EX");
        body.skip(4).unwrap();
        let mut rest = Vec::new();
        body.read_to_end(&mut rest).unwrap();
        assert_eq!(rest, b"M3U\nx");
        let mut short = Body::new(conn(b"ab", 2), Framing::UntilClose, PATIENCE);
        assert_eq!(short.peek(7).unwrap(), b"ab");
        assert_eq!(
            short.skip(3).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn the_request_is_what_the_brief_says() {
        let url = Url::parse("http://radio.example:8000/live?x=1").unwrap();
        assert_eq!(
            request_bytes(&url, None, true),
            format!(
                "GET /live?x=1 HTTP/1.1\r\nHost: radio.example:8000\r\nUser-Agent: chorus/{}\r\n\
                 Accept: */*\r\nAccept-Encoding: identity\r\nIcy-MetaData: 1\r\nConnection: close\r\n\r\n",
                env!("CARGO_PKG_VERSION")
            )
        );
        let ranged = request_bytes(&url, Some(1234), false);
        assert!(ranged.contains("\r\nRange: bytes=1234-\r\n"));
        assert!(!ranged.contains("Icy-MetaData"));
    }

    #[test]
    fn content_range_parses() {
        assert_eq!(content_range("bytes 100-199/1000"), Some((100, Some(1000))));
        assert_eq!(content_range("bytes 0-0/*"), Some((0, None)));
        assert_eq!(content_range("bytes */1000"), None);
        assert_eq!(content_range("items 1-2/3"), None);
    }

    const LENGTH_WIRE: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nA: b\r\n\r\nhello";
    const CHUNKED_WIRE: &[u8] =
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\nT: x\r\n\r\n";

    /// A whole response as `get` reads one: head, framing, then the body.
    fn response_of(wire: &[u8]) -> Result<Vec<u8>, FetchError> {
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut conn = conn(wire, 64);
        let head = read_head(&mut conn, 1024, deadline)?;
        let mut body = Body::new(conn, framing_of(&head)?, PATIENCE);
        let mut out = Vec::new();
        body.read_to_end(&mut out)?;
        Ok(out)
    }

    #[test]
    fn a_response_cut_at_any_byte_is_an_early_end() {
        for wire in [LENGTH_WIRE, CHUNKED_WIRE] {
            assert_eq!(response_of(wire).unwrap(), b"hello");
            for cut in 0..wire.len() {
                match response_of(&wire[..cut]) {
                    Err(FetchError::Io(e)) => {
                        assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof, "cut at {cut}")
                    }
                    other => panic!("cut at {cut}: {other:?}"),
                }
            }
        }
    }

    #[test]
    fn a_response_with_any_one_byte_changed_is_read_or_refused() {
        for good in [LENGTH_WIRE, CHUNKED_WIRE] {
            for at in 0..good.len() {
                for value in 0..=u8::MAX {
                    let mut wire = good.to_vec();
                    wire[at] = value;
                    match response_of(&wire) {
                        Ok(body) => assert!(body.len() < wire.len()),
                        Err(FetchError::Malformed(_) | FetchError::Unsupported(_)) => {}
                        Err(FetchError::Io(e))
                            if matches!(
                                e.kind(),
                                io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData
                            ) => {}
                        Err(e) => panic!("byte {at} as {value}: {e}"),
                    }
                }
            }
        }
    }

    #[test]
    fn a_head_that_never_ends_is_refused_at_the_bound() {
        let deadline = Instant::now() + Duration::from_secs(5);
        // One line without an end, then short fields without an end.
        let endless = io::repeat(b'a');
        let fields = b"HTTP/1.1 200 OK\r\n".chain(io::Cursor::new(b"a:\n".repeat(1000)));
        for head in [
            read_head(&mut Buffered::new(endless), 1024, deadline),
            read_head(&mut Buffered::new(fields), 1024, deadline),
        ] {
            assert!(
                matches!(&head, Err(FetchError::Refused(rule))
                    if rule == "response headers larger than 1024 bytes"),
                "{head:?}"
            );
        }
    }

    /// A reader that sends one byte a read, the second and later ones only
    /// once `until` has passed, and never a line end.
    struct Drip {
        until: Instant,
        reads: usize,
    }

    impl Read for Drip {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            self.reads += 1;
            while self.reads > 1 && Instant::now() <= self.until {
                std::hint::spin_loop();
            }
            out[0] = b'H';
            Ok(1)
        }
    }

    #[test]
    fn the_head_deadline_holds_inside_a_line() {
        let until = Instant::now() + Duration::from_millis(20);
        let mut conn = Buffered::new(Drip { until, reads: 0 });
        match read_head(&mut conn, 1024, until) {
            Err(FetchError::Io(e)) => assert_eq!(e.kind(), io::ErrorKind::TimedOut),
            other => panic!("{other:?}"),
        }
        assert!(conn.inner.reads <= 2, "{} reads", conn.inner.reads);
    }

    #[test]
    fn odd_header_lines_do_not_become_other_fields() {
        let deadline = Instant::now() + Duration::from_secs(5);
        let wire = b"HTTP/1.1 200 OK\r\n folded onto nothing\r\n: no name\r\n\
                     X-Bytes: a\xffb\r\nX-Twice: 1\r\nX-Twice: 2\r\n\r\n";
        let head = read_head(&mut conn(wire, 64), 1024, deadline).unwrap();
        assert_eq!(head.headers.get("x-bytes"), Some("a\u{fffd}b"));
        assert_eq!(head.headers.get("x-twice"), Some("1"));
        assert_eq!(head.headers.0.len(), 4);
    }

    #[test]
    fn a_content_length_is_digits_that_fit_and_agree() {
        for bad in [
            "",
            "+5",
            "0x5",
            "5 5",
            "5,",
            "5, 6",
            "0, 5",
            "\u{ff15}",
            "18446744073709551616",
        ] {
            let got = framing(&format!("HTTP/1.1 200 OK\r\nContent-Length: {bad}\r\n\r\n"));
            assert!(
                matches!(got, Err(FetchError::Malformed(_))),
                "{bad:?}: {got:?}"
            );
        }
        for (good, want) in [("5, 5", 5), ("0005", 5), ("18446744073709551615", u64::MAX)] {
            let got = framing(&format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {good}\r\n\r\n"
            ));
            assert_eq!(got.unwrap(), Framing::Length(want));
        }
        // The largest length is a claim, not an allocation.
        let err = body_of(b"hello", Framing::Length(u64::MAX), 64, 8).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn only_a_single_chunked_coding_is_read() {
        for (fields, want) in [
            (
                "Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked",
                "chunked, chunked",
            ),
            (
                "Transfer-Encoding: chunked\r\nTransfer-Encoding: gzip",
                "chunked, gzip",
            ),
            ("Transfer-Encoding: xchunked", "xchunked"),
            ("Transfer-Encoding: chunked;q=1", "chunked;q=1"),
        ] {
            match framing(&format!("HTTP/1.1 200 OK\r\n{fields}\r\n\r\n")) {
                Err(FetchError::Unsupported(what)) => {
                    assert_eq!(what, format!("http: transfer coding {want}"))
                }
                other => panic!("{fields}: {other:?}"),
            }
        }
        // No coding named: the length still counts.
        assert_eq!(
            framing("HTTP/1.1 200 OK\r\nTransfer-Encoding: ,\r\nContent-Length: 5\r\n\r\n")
                .unwrap(),
            Framing::Length(5)
        );
    }

    #[test]
    fn chunk_sizes_at_their_limits() {
        let chunked = Framing::Chunked(Chunk::Size);
        for (wire, kind) in [
            // The largest size is a claim: the data that is there, then the cut.
            (&b"ffffffffffffffff\r\nhi"[..], io::ErrorKind::UnexpectedEof),
            (b"10000000000000000\r\nhi", io::ErrorKind::InvalidData),
            (b"0x5\r\nhello\r\n", io::ErrorKind::InvalidData),
            (b"+5\r\nhello\r\n", io::ErrorKind::InvalidData),
            (b"5 5\r\nhello\r\n", io::ErrorKind::InvalidData),
            (b";ext=5\r\nhello\r\n", io::ErrorKind::InvalidData),
            (b"5\xff\r\nhello\r\n", io::ErrorKind::InvalidData),
            // Shorter and longer data than the size says.
            (b"7\r\nhello\r\n0\r\n\r\n", io::ErrorKind::InvalidData),
            (b"4\r\nhello\r\n0\r\n\r\n", io::ErrorKind::InvalidData),
        ] {
            let err = body_of(wire, chunked, 3, 8).unwrap_err();
            assert_eq!(err.kind(), kind, "{:?}", String::from_utf8_lossy(wire));
        }
    }

    #[test]
    fn trailers_are_read_to_their_bound_and_no_further() {
        // Trailer lines of 32 bytes, then the empty line that ends them.
        let wire = |lines: usize| {
            let mut wire = b"0\r\n".to_vec();
            for _ in 0..lines {
                wire.extend_from_slice(b"X-Trailer: 0123456789abcdefghi\r\n");
            }
            wire.extend_from_slice(b"\r\n");
            wire
        };
        let chunked = Framing::Chunked(Chunk::Size);
        let fits = MAX_TRAILER_BYTES / 32 - 1;
        assert_eq!(body_of(&wire(fits), chunked, 64, 8).unwrap(), b"");
        let err = body_of(&wire(fits + 1), chunked, 64, 8).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_content_range_that_does_not_parse_is_none() {
        for bad in [
            "",
            "bytes",
            "bytes 5/10",
            "bytes 0-4",
            "bytes -5/10",
            "bytes x-5/10",
            "bytes 18446744073709551616-5/10",
        ] {
            assert_eq!(content_range(bad), None, "{bad:?}");
        }
        // A total that does not fit is a total not given.
        assert_eq!(
            content_range("bytes 5-9/18446744073709551616"),
            Some((5, None))
        );
    }

    #[test]
    fn only_a_coding_other_than_identity_is_a_content_coding() {
        for (fields, want) in [
            ("X: y", None),
            ("Content-Encoding:", None),
            ("Content-Encoding: identity, Identity", None),
            (
                "Content-Encoding: identity\r\nContent-Encoding: identity",
                None,
            ),
            ("Content-Encoding: identity, gzip", Some("gzip")),
            (
                "Content-Encoding: br\r\nContent-Encoding: gzip",
                Some("br, gzip"),
            ),
        ] {
            let head = head_of(&format!("HTTP/1.1 200 OK\r\n{fields}\r\n\r\n")).unwrap();
            assert_eq!(content_coding(&head.headers).as_deref(), want, "{fields}");
        }
    }
}
