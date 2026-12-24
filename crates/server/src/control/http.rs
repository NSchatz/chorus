//! The control channel's HTTP: the bounds a peer is held to, one request read
//! through them, the rules a `POST` must pass, and the response.

use std::io::{self, BufRead, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// Longest request the control channel will read: request line, headers and
/// body together.
///
/// A control message is a few hundred bytes and the largest legitimate request
/// here is a `POST` of one. This is what stops a peer that opens a connection
/// and never stops typing from being an allocation. It holds because every byte
/// of a request is read through one `take` of this many bytes plus one, so a
/// line with no end is cut at the bound rather than grown until an allocation
/// fails (under `mlockall` that failure is the whole process, audio included).
pub const MAX_REQUEST_BYTES: usize = 16 * 1024;

/// How long a worker gives one peer to deliver its whole request, counted from
/// the moment the worker picks the connection up.
///
/// A read timeout alone is per `read` call, so a peer sending one byte just
/// inside it would keep its worker for ever, and a handful of such peers would
/// hold the whole fixed pool. This is a deadline for the REQUEST: every read is
/// given only what is left of it, on the monotonic clock, and a request not
/// complete by then is answered `408` and the slot comes back. A real request
/// arrives in one segment on a LAN, so this is generous by orders of magnitude.
pub const REQUEST_DEADLINE: Duration = Duration::from_secs(5);

/// How long, after refusing a request it did not finish reading, a worker keeps
/// reading and discarding what the peer is still sending before it closes.
///
/// Closing a socket with unread data in it makes the kernel answer with a
/// reset, and a reset can cost the peer the refusal that said why. A short,
/// bounded drain after the answer is what keeps a `413` or `431` readable; it
/// is bounded in time and in bytes so it cannot become the hold it prevents.
const LINGER: Duration = Duration::from_millis(250);
const LINGER_BYTES: usize = 64 * 1024;

/// How often a held-open event stream sends a comment line.
///
/// A server-sent event stream that says nothing looks identical to one whose
/// connection has died, to a proxy and to a browser both. A `:` line is a
/// comment in the event-stream format and is what keeps it visibly alive; it
/// is also what makes the event writer notice a peer that has gone, because
/// writing to a closed socket is the only way this end learns.
pub const KEEPALIVE: Duration = Duration::from_secs(15);

/// How long a write to a control peer may block before that peer is dropped.
///
/// [`chorus_control::fanout::ControlFanout`] answers the slow subscriber at the
/// APPLICATION layer: every subscriber's queue is bounded, and one that stops
/// consuming is removed at the ceiling with what it missed counted. That is the
/// whole of the criterion and it holds. It is not the whole of the hazard.
///
/// A peer that stops draining its TCP receive window - rather than closing -
/// blocks its worker inside `write` for as long as the kernel is willing to
/// wait, which is indefinitely. The fanout still drops the subscriber, but the
/// WORKER never gets back to `recv_timeout`, so its slot in the fixed pool is
/// never returned; enough such peers and the accept loop answers everyone
/// `503`, which is a fixed thread pool being denied to the people entitled to
/// it. The pool is fixed on purpose (`crates/server/src/main.rs`: every thread
/// exists before the scheduling report), so a stuck slot cannot be replaced by
/// growing the pool and has to be reclaimed instead.
///
/// This bounds it. A write that cannot make progress in this long is an error,
/// the connection is dropped and the slot comes back. Deliberately far longer
/// than any legitimate write here needs - a state message is a few hundred
/// bytes and the largest this server can build is tens of kilobytes - so a
/// merely slow peer is not cut off, and shorter than [`KEEPALIVE`] so a stuck
/// stream is reclaimed before the next comment line would have been due.
///
/// The event writer (`crate::events`) holds every event stream to the same
/// bound, counted as time without write progress, because it writes them all
/// and one that could block it would delay every other.
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// The policy the browser is handed with the page and with every asset the page
/// loads.
///
/// Tight enough to be worth having: nothing loads from anywhere but this origin,
/// there is no inline script or inline style for anything to be smuggled into,
/// and the page cannot be framed. Wide enough that the page still works: the
/// stylesheet and the script are served from here, and `connect-src` is what the
/// state request and the event stream travel on, and `manifest-src` is the
/// app's web manifest (`web/src/manifest.webmanifest`, served under `/app/`),
/// which `default-src 'none'` would otherwise refuse and with it the install
/// (`docs/decisions/0190-the-app-installs-behind-the-login.md`). The app's
/// service worker needs no directive of its own: `worker-src` falls back to
/// `script-src`. A policy that silenced the page
/// would be a failure and not a pass, which is why the check that grades this
/// asserts the page still renders its zones and still updates under it.
///
/// It says nothing about what `POST /api/command` accepts. A Content-Security-
/// Policy constrains what a BROWSER may load and connect to; the control
/// listener's acceptance rules are `docs/control-plane.md`'s, and this listener
/// has no authentication either before or after this header, which is a fact
/// about the deployment and not something a response header can change.
pub(super) const CONTENT_SECURITY_POLICY: &str =
    "default-src 'none'; script-src 'self'; style-src 'self'; \
     connect-src 'self'; img-src 'self' data:; manifest-src 'self'; base-uri 'none'; \
     form-action 'none'; frame-ancestors 'none'";

/// One HTTP request, and the response to it.
pub(super) struct Request {
    pub(super) method: String,
    pub(super) path: String,
    /// The `Content-Type` header, as sent, if there was one.
    content_type: Option<String>,
    /// The `Origin` header, as sent, if there was one.
    origin: Option<String>,
    /// What the request was sent to: the `Host` header, or the host of a
    /// target in absolute form, as sent, if there was one.
    pub(super) host: Option<String>,
    /// Whether a browser sent this for an `https` address. It adds
    /// `Sec-Fetch-Site` for those and this machine's own only (W3C Fetch
    /// Metadata), and no page's script can set a `Sec-` header.
    pub(super) over_https: bool,
    /// The `If-None-Match` header, as sent, if there was one: the validator a
    /// browser holds for a file of the app (`crate::app`).
    pub(super) if_none_match: Option<String>,
    pub(super) body: String,
    /// (ADR 0200) For the one route whose body has a bound of its own
    /// (`POST /api/room-fit`): the length the request declared, or `None`
    /// where it declared none. The body is then NOT read by
    /// [`read_request`] and `body` is empty: the route reads it itself, after
    /// its rules and its bound have been checked against the head alone.
    pub(super) upload: Option<Option<usize>>,
}

/// Whether this request line is the recording upload's, whose body is held
/// to [`crate::roomfit::MAX_RECORDING_BYTES`] and not to
/// [`MAX_REQUEST_BYTES`]. Every other route keeps the one bound.
fn is_upload(method: &str, target: &str) -> bool {
    method == "POST" && target.split('?').next() == Some(crate::roomfit::ROUTE)
}

/// A request target's host, when it is in absolute form (`http://host/path`,
/// which every server has to take, RFC 9112 section 3.2.2), and its path.
fn split_target(target: &str) -> (Option<&str>, &str) {
    let absolute = ["http://", "https://"].into_iter().find_map(|scheme| {
        let (head, rest) = target.split_at_checked(scheme.len())?;
        head.eq_ignore_ascii_case(scheme).then_some(rest)
    });
    match absolute {
        None => (None, target),
        Some(rest) => match rest.find('/') {
            Some(at) => (Some(&rest[..at]), &rest[at..]),
            None => (Some(rest), "/"),
        },
    }
}

/// Why a request could not be read, each with the answer it gets.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unreadable {
    /// Not HTTP this server can parse, or the peer went before finishing.
    Malformed,
    /// The request line and headers passed [`MAX_REQUEST_BYTES`].
    HeadTooLarge,
    /// The body would have taken the request past [`MAX_REQUEST_BYTES`].
    BodyTooLarge,
    /// The request was not complete by [`REQUEST_DEADLINE`].
    TimedOut,
}

impl Unreadable {
    pub(super) fn status(&self) -> &'static str {
        match self {
            Unreadable::Malformed => "400 Bad Request",
            Unreadable::HeadTooLarge => "431 Request Header Fields Too Large",
            Unreadable::BodyTooLarge => "413 Content Too Large",
            Unreadable::TimedOut => "408 Request Timeout",
        }
    }

    pub(super) fn detail(&self) -> String {
        match self {
            Unreadable::Malformed => "this is not an HTTP request this server can read".to_string(),
            Unreadable::HeadTooLarge | Unreadable::BodyTooLarge => format!(
                "a request to this server is at most {} bytes, request line, headers and body \
                 together",
                MAX_REQUEST_BYTES
            ),
            Unreadable::TimedOut => format!(
                "the request was not complete within {} ms of the connection being picked up",
                REQUEST_DEADLINE.as_millis()
            ),
        }
    }

    pub(super) fn from_io(error: &io::Error) -> Unreadable {
        match error.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => Unreadable::TimedOut,
            _ => Unreadable::Malformed,
        }
    }
}

/// A socket whose every read is given only what is left of one deadline.
///
/// This is what turns a per-read timeout into a per-request one. The deadline
/// is an [`Instant`], so a wall clock being stepped cannot lengthen or shorten
/// it.
pub(super) struct DeadlineReader {
    pub(super) socket: TcpStream,
    pub(super) until: Instant,
}

impl Read for DeadlineReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the request deadline has passed",
            ));
        }
        self.socket.set_read_timeout(Some(left))?;
        self.socket.read(buf)
    }
}

/// Read one request, every byte of it through a single bound.
///
/// The request line, each header and the body all come out of one `take` of
/// [`MAX_REQUEST_BYTES`] plus one, so no line can grow past the bound however
/// long the peer keeps typing: reaching the extra byte is the overflow, and it
/// is refused rather than read further.
pub(super) fn read_request<R: BufRead>(reader: &mut R) -> Result<Request, Unreadable> {
    fn next_line<B: BufRead>(limited: &mut io::Take<B>) -> Result<String, Unreadable> {
        let mut line = Vec::new();
        limited
            .read_until(b'\n', &mut line)
            .map_err(|e| Unreadable::from_io(&e))?;
        if limited.limit() == 0 {
            return Err(Unreadable::HeadTooLarge);
        }
        if line.last() != Some(&b'\n') {
            // The peer closed partway through a line, or before sending one.
            return Err(Unreadable::Malformed);
        }
        String::from_utf8(line).map_err(|_| Unreadable::Malformed)
    }
    let mut limited = reader.take(MAX_REQUEST_BYTES as u64 + 1);
    let line = next_line(&mut limited)?;
    let mut parts = line.split_whitespace();
    let method = parts.next().ok_or(Unreadable::Malformed)?.to_string();
    let (named, path) = split_target(parts.next().ok_or(Unreadable::Malformed)?);
    let (named, path) = (named.map(str::to_string), path.to_string());
    let mut length = 0usize;
    let mut declared = false;
    let mut content_type = None;
    let mut origin = None;
    let mut host = None;
    let mut over_https = false;
    let mut if_none_match = None;
    loop {
        let header = next_line(&mut limited)?;
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            let name = name.trim();
            let value = value.trim().to_string();
            if name.eq_ignore_ascii_case("content-length") {
                length = value.parse().map_err(|_| Unreadable::Malformed)?;
                declared = true;
            } else if name.eq_ignore_ascii_case("content-type") {
                content_type = Some(value);
            } else if name.eq_ignore_ascii_case("origin") {
                origin = Some(value);
            } else if name.eq_ignore_ascii_case("host") {
                // Two are refused, not chosen between (RFC 9112 section 3.2).
                if host.replace(value).is_some() {
                    return Err(Unreadable::Malformed);
                }
            } else if name.eq_ignore_ascii_case("sec-fetch-site") {
                over_https = true;
            } else if name.eq_ignore_ascii_case("if-none-match") {
                if_none_match = Some(value);
            }
        }
    }
    // The host in a target counts, and the header beside it does not.
    let host = named.or(host);
    // (ADR 0200) The recording upload's body is not read here at all: its
    // head came through the one bound like every request's, and its body
    // has a bound of its own, checked by the route before a byte of it is
    // read.
    if is_upload(&method, &path) {
        return Ok(Request {
            method,
            path,
            content_type,
            origin,
            host,
            over_https,
            if_none_match,
            body: String::new(),
            upload: Some(declared.then_some(length)),
        });
    }
    // What is left of the bound, less the one byte that only ever detects an
    // overflow. A body that does not fit is refused unread.
    if length as u64 >= limited.limit() {
        return Err(Unreadable::BodyTooLarge);
    }
    let mut body = vec![0u8; length];
    if length > 0 {
        limited.read_exact(&mut body).map_err(|e| match e.kind() {
            io::ErrorKind::UnexpectedEof => Unreadable::Malformed,
            _ => Unreadable::from_io(&e),
        })?;
    }
    Ok(Request {
        method,
        path,
        content_type,
        origin,
        host,
        over_https,
        if_none_match,
        body: String::from_utf8_lossy(&body).to_string(),
        upload: None,
    })
}

/// Why a state-changing `POST` is refused before its body is looked at, or
/// `None` when it may go on.
///
/// There is no authentication here by design, so what stands between a web
/// page some LAN browser has open and this server's zones is the browser's
/// own rules, and these two are what make them apply:
///
/// - A body that is not declared `application/json` is refused `415`. A
///   cross-site page can send `text/plain` with no preflight; it cannot send
///   `application/json` without one, and a preflight is an `OPTIONS` request
///   this server never approves.
/// - An `Origin` that is present and names anywhere but this server is refused
///   `403`. A browser sends one on every `POST`; the page this server serves
///   posts from this server's own origin, which is the scheme and the `Host`
///   the request was sent to. A client that is not a browser sends none, and
///   is not refused for that.
///
/// (ADR 0200) The recording upload is held to the same two rules with its own
/// content type, `audio/wav`, which a cross-site page cannot send without a
/// preflight either.
pub(super) fn post_refusal(request: &Request) -> Option<(&'static str, String)> {
    let wanted = if request.upload.is_some() {
        crate::roomfit::CONTENT_TYPE
    } else {
        "application/json"
    };
    let declared = request.content_type.as_deref().is_some_and(|value| {
        value
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case(wanted)
    });
    if !declared {
        return Some((
            "415 Unsupported Media Type",
            if request.upload.is_some() {
                format!(
                    "a recording is sent with Content-Type: {}, and this one was not",
                    wanted
                )
            } else {
                "a command is sent with Content-Type: application/json, and this one was not"
                    .to_string()
            },
        ));
    }
    if let Some(origin) = &request.origin {
        if !same_origin(origin, request.host.as_deref()) {
            return Some((
                "403 Forbidden",
                "a command from a page is accepted only from this server's own origin".to_string(),
            ));
        }
    }
    None
}

/// Whether `origin` names the server this request was sent to.
///
/// The origin's host and port are compared with the `Host` header, which is
/// what the browser addressed. The scheme is not compared: behind a proxy that
/// terminates TLS the page's origin is `https` while this listener speaks plain
/// HTTP, and the host it was addressed by is the same either way.
fn same_origin(origin: &str, host: Option<&str>) -> bool {
    let Some(host) = host else {
        return false;
    };
    let authority = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"));
    match authority {
        Some(authority) => {
            !authority.is_empty()
                && !authority.contains('/')
                && authority.eq_ignore_ascii_case(host.trim())
        }
        // `null`, or anything else that is not an http(s) origin.
        None => false,
    }
}

/// Refuse a request, then drain what the peer is still sending for a short,
/// bounded time so the refusal is not lost to a reset. See [`LINGER`].
pub(super) fn refuse_unread(connection: &mut TcpStream, status: &str, detail: &str) {
    refuse_unread_with(connection, status, &error_body(detail));
}

/// [`refuse_unread`] with the body already written.
pub(super) fn refuse_unread_with(connection: &mut TcpStream, status: &str, body: &str) {
    respond(connection, status, "application/json", body);
    let _ = connection.shutdown(std::net::Shutdown::Write);
    let until = Instant::now() + LINGER;
    let mut scratch = [0u8; 4_096];
    let mut drained = 0usize;
    while drained < LINGER_BYTES {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || connection.set_read_timeout(Some(left)).is_err() {
            break;
        }
        match connection.read(&mut scratch) {
            Ok(0) | Err(_) => break,
            Ok(read) => drained += read,
        }
    }
}

/// The error message every refusal of the control channel is written as.
pub(super) fn error_body(detail: &str) -> String {
    format!(
        "{{\"v\":1,\"t\":\"error\",\"field\":\"\",\"detail\":\"{}\"}}",
        detail.replace('\\', "\\\\").replace('"', "\\\"")
    )
}

pub(super) fn respond(connection: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    respond_with(connection, status, content_type, body, "");
}

/// The same response, carrying the Content-Security-Policy. Everything a
/// BROWSER is handed goes through this one: the page, its stylesheet, its
/// script and the document its regions link to.
pub(super) fn respond_to_browser(
    connection: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &str,
) {
    respond_with(
        connection,
        status,
        content_type,
        body,
        CONTENT_SECURITY_POLICY,
    );
}

fn respond_with(
    connection: &mut TcpStream,
    status: &str,
    content_type: &str,
    body: &str,
    policy: &str,
) {
    let policy_header = if policy.is_empty() {
        String::new()
    } else {
        format!("Content-Security-Policy: {}\r\n", policy)
    };
    let _ = write!(
        connection,
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\n{}Connection: close\r\n\r\n{}",
        status,
        content_type,
        body.len(),
        policy_header,
        body
    );
    let _ = connection.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_with_no_end_is_cut_at_the_bound_and_not_read_past_it() {
        let endless = vec![b'a'; 4 * MAX_REQUEST_BYTES];
        let mut reader: &[u8] = &endless;
        assert_eq!(
            read_request(&mut reader).err(),
            Some(Unreadable::HeadTooLarge)
        );
        assert_eq!(
            reader.len(),
            endless.len() - MAX_REQUEST_BYTES - 1,
            "exactly the bound plus the one byte that detects the overflow is read"
        );
    }

    #[test]
    fn the_bound_covers_the_body_as_well_as_the_head() {
        let head = "POST /api/command HTTP/1.1\r\nContent-Type: application/json\r\n";
        let fits = MAX_REQUEST_BYTES - head.len() - "Content-Length: 99999\r\n\r\n".len();
        let at_the_bound = format!(
            "{}Content-Length: {:05}\r\n\r\n{}",
            head,
            fits,
            "x".repeat(fits)
        );
        assert_eq!(at_the_bound.len(), MAX_REQUEST_BYTES);
        let request = read_request(&mut at_the_bound.as_bytes()).expect("a request at the bound");
        assert_eq!(request.body.len(), fits);
        assert_eq!(request.content_type.as_deref(), Some("application/json"));
        let one_over = format!(
            "{}Content-Length: {:05}\r\n\r\n{}",
            head,
            fits + 1,
            "x".repeat(fits + 1)
        );
        assert_eq!(
            read_request(&mut one_over.as_bytes()).err(),
            Some(Unreadable::BodyTooLarge)
        );
    }

    #[test]
    fn a_request_cut_short_is_malformed() {
        for text in ["", "GET / HTTP/1.1", "GET / HTTP/1.1\r\nHost: x"] {
            assert_eq!(
                read_request(&mut text.as_bytes()).err(),
                Some(Unreadable::Malformed),
                "{:?}",
                text
            );
        }
        let short_body = "POST /api/command HTTP/1.1\r\nContent-Length: 10\r\n\r\nabc";
        assert_eq!(
            read_request(&mut short_body.as_bytes()).err(),
            Some(Unreadable::Malformed)
        );
    }

    #[test]
    fn a_request_names_one_host_in_its_header_or_its_target() {
        for (head, host, path) in [
            ("GET /api/state HTTP/1.1\r\n", None, "/api/state"),
            (
                "GET /api/state HTTP/1.1\r\nhOST:  Chorus.local:4020 \r\n",
                Some("Chorus.local:4020"),
                "/api/state",
            ),
            // The absolute form: its host counts, and the header does not.
            (
                "GET http://192.0.2.10:4020/api/state?v=1 HTTP/1.1\r\nHost: chorus.local\r\n",
                Some("192.0.2.10:4020"),
                "/api/state?v=1",
            ),
            (
                "GET HTTPS://chorus.example.com HTTP/1.1\r\nHost: chorus.local\r\n",
                Some("chorus.example.com"),
                "/",
            ),
        ] {
            let request = read_request(&mut format!("{}\r\n", head).as_bytes()).expect(head);
            assert_eq!(request.host.as_deref(), host, "{:?}", head);
            assert_eq!(request.path, path, "{:?}", head);
            assert!(!request.over_https, "{:?}", head);
        }
        let upload = "POST http://192.0.2.10/api/room-fit?zone=a HTTP/1.1\r\n\r\n";
        let upload = read_request(&mut upload.as_bytes()).expect("an upload");
        assert_eq!(upload.upload, Some(None), "its body is left to the route");
        for twice in ["Host: a\r\nHost: a\r\n", "Host:\r\nhost: a\r\n"] {
            let request = format!("GET / HTTP/1.1\r\n{}\r\n", twice);
            assert_eq!(
                read_request(&mut request.as_bytes()).err(),
                Some(Unreadable::Malformed),
                "{:?}",
                twice
            );
        }
        let browser = "GET / HTTP/1.1\r\nHost: a\r\nSec-Fetch-Site: none\r\n\r\n";
        let browser = read_request(&mut browser.as_bytes()).expect("a browser's request");
        assert!(browser.over_https);
    }

    fn command_request(content_type: Option<&str>, origin: Option<&str>) -> Request {
        Request {
            method: "POST".to_string(),
            path: "/api/command".to_string(),
            content_type: content_type.map(str::to_string),
            upload: None,
            origin: origin.map(str::to_string),
            host: Some("chorus.example:4011".to_string()),
            over_https: false,
            if_none_match: None,
            body: String::new(),
        }
    }

    #[test]
    fn a_command_must_be_declared_json_and_come_from_here_if_from_a_page() {
        let json = Some("application/json");
        for (content_type, origin, status) in [
            (json, None, None),
            (Some("Application/JSON; charset=utf-8"), None, None),
            (json, Some("http://chorus.example:4011"), None),
            (json, Some("https://CHORUS.example:4011"), None),
            (Some("text/plain"), None, Some("415")),
            (None, None, Some("415")),
            (Some("application/jsonx"), None, Some("415")),
            (json, Some("http://elsewhere.example"), Some("403")),
            (json, Some("http://chorus.example"), Some("403")),
            (json, Some("null"), Some("403")),
            (json, Some("http://chorus.example:4011/x"), Some("403")),
        ] {
            let refusal = post_refusal(&command_request(content_type, origin));
            assert_eq!(
                refusal.map(|(s, _)| &s[..3]),
                status,
                "{:?} {:?}",
                content_type,
                origin
            );
        }
        let mut no_host = command_request(json, Some("http://chorus.example:4011"));
        no_host.host = None;
        assert!(post_refusal(&no_host).is_some());
    }
}
