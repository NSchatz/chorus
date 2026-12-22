//! HTTPS against an in-test rustls server whose certificates are made at run
//! time (`common/pki.rs`): a trusted certificate works, by address and by
//! name; a certificate for another host and one from an untrusted root are
//! both refused before any request is sent; a missing or empty CA bundle is
//! the named error and opens no socket.

mod common;

use std::io::{ErrorKind, Read, SeekFrom, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use chorus_fetch::{open, open_cancellable, FetchError, Policy};
use common::pki::Authority;
use common::{pattern, policy, read_all, redirect, respond, status, Server};

fn tls_error(result: Result<chorus_fetch::Stream, FetchError>) -> String {
    match result {
        Err(FetchError::Tls(why)) => why,
        Err(other) => panic!("expected a tls error, got {other:?}"),
        Ok(_) => panic!("expected a tls error, got a stream"),
    }
}

#[test]
fn a_trusted_certificate_is_accepted_by_address_and_by_name() {
    let authority = Authority::new("chorus test root A");
    let bundle = authority.bundle("trusted");
    let body = pattern(200_000, 11);
    let served = body.clone();
    let server = Server::start_tls(
        authority.server(&["localhost"], &[[127, 0, 0, 1]]),
        move |request, out| match request.target.as_str() {
            "/moved" => redirect(out, 302, "/track.mp3"),
            _ => respond(out, "audio/mpeg", &served),
        },
    );
    let trusting = Policy {
        ca_bundle: Some(bundle.clone()),
        ..policy()
    };

    let mut stream = open(&server.https_url("/track.mp3"), &trusting).unwrap();
    assert_eq!(stream.opened().byte_len, Some(200_000));
    assert_eq!(stream.opened().final_url, server.https_url("/track.mp3"));
    assert!(read_all(&mut stream).unwrap() == body);

    let by_name = format!("https://localhost:{}/moved", server.port());
    let mut stream = open(&by_name, &trusting).unwrap();
    assert_eq!(
        stream.opened().final_url,
        format!("https://localhost:{}/track.mp3", server.port())
    );
    assert!(read_all(&mut stream).unwrap() == body);
    assert_eq!(server.targets(), ["/track.mp3", "/moved", "/track.mp3"]);
    std::fs::remove_file(bundle).unwrap();
}

#[test]
fn a_seek_over_https_reconnects_with_a_range() {
    let authority = Authority::new("chorus test root B");
    let bundle = authority.bundle("range");
    let body = pattern(700_000, 12);
    let served = body.clone();
    let server = Server::start_tls(
        authority.server(&[], &[[127, 0, 0, 1]]),
        move |request, out| {
            let from = request
                .header("Range")
                .and_then(|r| r.strip_prefix("bytes="))
                .and_then(|r| r.strip_suffix('-'))
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(0);
            let code = if request.header("Range").is_some() {
                "206 Partial Content"
            } else {
                "200 OK"
            };
            let _ = write!(
                out,
                "HTTP/1.1 {code}\r\nAccept-Ranges: bytes\r\nContent-Range: bytes {from}-{}/{}\r\n\
             Content-Length: {}\r\n\r\n",
                served.len() - 1,
                served.len(),
                served.len() - from
            );
            let _ = out.write_all(&served[from..]);
        },
    );
    let trusting = Policy {
        ca_bundle: Some(bundle.clone()),
        ..policy()
    };
    let mut stream = open(&server.https_url("/a.m4a"), &trusting).unwrap();
    assert!(stream.opened().seekable);
    stream.seek(SeekFrom::End(-5000)).unwrap();
    assert!(read_all(&mut stream).unwrap() == body[695_000..]);
    stream.seek(SeekFrom::Start(10)).unwrap();
    let mut head = [0u8; 20];
    stream.read_exact(&mut head).unwrap();
    assert_eq!(head, body[10..30]);
    std::fs::remove_file(bundle).unwrap();
}

#[test]
fn a_certificate_for_another_host_is_refused() {
    let authority = Authority::new("chorus test root C");
    let bundle = authority.bundle("wrong-host");
    let server = Server::start_tls(
        authority.server(&["radio.example"], &[[192, 0, 2, 1]]),
        |_, out| respond(out, "audio/mpeg", b"never served"),
    );
    let trusting = Policy {
        ca_bundle: Some(bundle.clone()),
        ..policy()
    };
    let why = tls_error(open(&server.https_url("/stream"), &trusting));
    assert!(why.starts_with("127.0.0.1: "), "{why}");
    assert!(
        why.contains("certificate not valid for name \"127.0.0.1\""),
        "{why}"
    );
    let by_name = format!("https://localhost:{}/stream", server.port());
    let why = tls_error(open(&by_name, &trusting));
    assert!(
        why.contains("certificate not valid for name \"localhost\""),
        "{why}"
    );
    assert!(
        server.requests().is_empty(),
        "no request was sent to a server that is not the one named"
    );
    std::fs::remove_file(bundle).unwrap();
}

#[test]
fn a_certificate_from_an_untrusted_root_is_refused() {
    let trusted = Authority::new("chorus test root D");
    let other = Authority::new("chorus test root E");
    let bundle = trusted.bundle("untrusted");
    let server = Server::start_tls(other.server(&["localhost"], &[[127, 0, 0, 1]]), |_, out| {
        respond(out, "audio/mpeg", b"never served")
    });
    let trusting = Policy {
        ca_bundle: Some(bundle.clone()),
        ..policy()
    };
    let why = tls_error(open(&server.https_url("/stream"), &trusting));
    assert!(why.contains("UnknownIssuer"), "{why}");
    assert!(server.requests().is_empty());
    std::fs::remove_file(bundle).unwrap();
}

#[test]
fn a_missing_or_empty_bundle_is_the_named_error_and_opens_no_socket() {
    let authority = Authority::new("chorus test root F");
    let server = Server::start_tls(authority.server(&[], &[[127, 0, 0, 1]]), |_, out| {
        status(out, 200)
    });
    let missing = std::env::temp_dir().join(format!(
        "chorus-fetch-test-{}-no-such-bundle.pem",
        std::process::id()
    ));
    let policy_missing = Policy {
        ca_bundle: Some(missing.clone()),
        ..policy()
    };
    let why = tls_error(open(&server.https_url("/"), &policy_missing));
    assert!(
        why.starts_with(&format!("ca bundle {}: cannot be read", missing.display())),
        "{why}"
    );

    let empty = std::env::temp_dir().join(format!(
        "chorus-fetch-test-{}-empty-bundle.pem",
        std::process::id()
    ));
    std::fs::write(&empty, "").unwrap();
    let policy_empty = Policy {
        ca_bundle: Some(empty.clone()),
        ..policy()
    };
    assert_eq!(
        tls_error(open(&server.https_url("/"), &policy_empty)),
        format!("ca bundle {}: holds no usable certificate", empty.display())
    );
    std::fs::remove_file(empty).unwrap();
    assert_eq!(server.connections(), 0);

    // The same bundle is not needed for plain http.
    let plain = Server::start(|_, out| respond(out, "audio/mpeg", b"plain"));
    let mut stream = open(&plain.url("/"), &policy_missing).unwrap();
    assert_eq!(read_all(&mut stream).unwrap(), b"plain");
}

#[test]
fn a_server_that_does_not_speak_tls_is_a_tls_error() {
    let authority = Authority::new("chorus test root G");
    let bundle = authority.bundle("not-tls");
    let plain = Server::start(|_, out| respond(out, "audio/mpeg", b"plain"));
    let trusting = Policy {
        ca_bundle: Some(bundle.clone()),
        read_timeout: std::time::Duration::from_millis(500),
        ..policy()
    };
    assert!(matches!(
        open(&format!("https://{}/", plain.addr), &trusting),
        Err(FetchError::Tls(_) | FetchError::Io(_))
    ));
    std::fs::remove_file(bundle).unwrap();
}

/// Which part of a TLS connection a dripping server sends a byte at a time.
#[derive(Clone, Copy, PartialEq)]
enum Dripped {
    Handshake,
    Head,
    /// The record that holds the body.
    Body,
    /// The record that holds the trailer section, after a whole chunked body.
    Trailers,
}

/// Sends what the connection has to send, a byte every 20 ms when `slowly`.
/// `false` once the client is gone.
fn send(tls: &mut rustls::ServerConnection, sock: &mut TcpStream, slowly: bool) -> bool {
    let mut wire = Vec::new();
    while tls.wants_write() {
        tls.write_tls(&mut wire).unwrap();
    }
    if !slowly {
        return sock.write_all(&wire).is_ok();
    }
    wire.iter().all(|byte| {
        thread::sleep(Duration::from_millis(20));
        sock.write_all(&[*byte]).is_ok()
    })
}

/// A TLS server for one connection that drips one part of it. Every part is
/// over 600 bytes, so more than 12 s of dripping.
fn dripping_server(config: Arc<rustls::ServerConfig>, dripped: Dripped) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        sock.set_nodelay(true).unwrap();
        let mut tls = rustls::ServerConnection::new(config).unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            if !matches!(tls.read_tls(&mut sock), Ok(1..)) {
                return;
            }
            let Ok(state) = tls.process_new_packets() else {
                return;
            };
            let mut plain = vec![0; state.plaintext_bytes_to_read()];
            tls.reader().read_exact(&mut plain).unwrap();
            request.extend_from_slice(&plain);
            if !send(&mut tls, &mut sock, dripped == Dripped::Handshake) {
                return;
            }
        }
        let pad = "p".repeat(600);
        // What comes at once, then what drips, each in a record of its own.
        let (whole, slow) = match dripped {
            Dripped::Handshake => (format!("HTTP/1.1 200 OK\r\nX-Pad: {pad}\r\n\r\n"), None),
            Dripped::Head => (
                String::new(),
                Some(format!("HTTP/1.1 200 OK\r\nX-Pad: {pad}\r\n\r\n")),
            ),
            Dripped::Body => (
                "HTTP/1.1 200 OK\r\nContent-Length: 610\r\n\r\nfirst half".into(),
                Some(pad),
            ),
            Dripped::Trailers => (
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                 a\r\nfirst half\r\na\r\nother half\r\n0\r\n"
                    .into(),
                Some(format!("X-Pad: {pad}\r\n\r\n")),
            ),
        };
        tls.writer().write_all(whole.as_bytes()).unwrap();
        if !send(&mut tls, &mut sock, false) {
            return;
        }
        if let Some(slow) = slow {
            tls.writer().write_all(slow.as_bytes()).unwrap();
            send(&mut tls, &mut sock, true);
        }
    });
    addr
}

/// Every byte arrives well inside the read timeout, the record they make up
/// does not: the handshake and the head are each held to it as a whole.
#[test]
fn a_tls_record_dripped_slowly_is_bounded_as_a_whole() {
    let authority = Authority::new("chorus test root H");
    let bundle = authority.bundle("dripped");
    let impatient = Policy {
        ca_bundle: Some(bundle.clone()),
        read_timeout: Duration::from_secs(2),
        ..policy()
    };
    for (dripped, why) in [
        (
            Dripped::Handshake,
            "the tls handshake did not finish within the read timeout",
        ),
        (
            Dripped::Head,
            "the response headers did not arrive within the read timeout",
        ),
    ] {
        let addr = dripping_server(authority.server(&[], &[[127, 0, 0, 1]]), dripped);
        let began = Instant::now();
        match open(&format!("https://{addr}/"), &impatient) {
            Err(FetchError::Io(e)) => {
                assert_eq!(e.kind(), ErrorKind::TimedOut);
                assert_eq!(e.to_string(), why);
            }
            other => panic!("{why}: {:?}", other.map(|_| ())),
        }
        assert!(
            began.elapsed() < Duration::from_secs(6),
            "{why}: {:?}",
            began.elapsed()
        );
    }
    std::fs::remove_file(bundle).unwrap();
}

/// Trailers that drip in are given up at the read timeout, counted for all of
/// them, and the body, whose last chunk had arrived, is a whole one.
#[test]
fn trailers_dripped_slowly_end_the_body_at_the_read_timeout() {
    let authority = Authority::new("chorus test root J");
    let bundle = authority.bundle("trailers");
    let impatient = Policy {
        ca_bundle: Some(bundle.clone()),
        read_timeout: Duration::from_secs(2),
        ..policy()
    };
    let config = authority.server(&[], &[[127, 0, 0, 1]]);
    let addr = dripping_server(config, Dripped::Trailers);
    let mut stream = open(&format!("https://{addr}/"), &impatient).unwrap();
    let began = Instant::now();
    assert_eq!(read_all(&mut stream).unwrap(), b"first halfother half");
    assert!(
        began.elapsed() < Duration::from_secs(8),
        "{:?}",
        began.elapsed()
    );
    std::fs::remove_file(bundle).unwrap();
}

/// A record whose bytes come faster than a cancel slice never lets a wait on
/// the socket time out, and a stop is seen all the same.
#[test]
fn a_stop_is_seen_while_a_record_drips_in() {
    let authority = Authority::new("chorus test root K");
    let bundle = authority.bundle("stopped");
    let trusting = Policy {
        ca_bundle: Some(bundle.clone()),
        ..policy()
    };
    let config = authority.server(&[], &[[127, 0, 0, 1]]);
    let addr = dripping_server(config, Dripped::Body);
    let stop = Arc::new(AtomicBool::new(false));
    let asked = Arc::clone(&stop);
    let cancel = Arc::new(move || asked.load(Ordering::SeqCst));
    let mut stream = open_cancellable(&format!("https://{addr}/"), &trusting, cancel).unwrap();
    let mut half = [0u8; 10];
    stream.read_exact(&mut half).unwrap();
    assert_eq!(&half, b"first half");
    let stopper = thread::spawn(move || {
        thread::sleep(Duration::from_millis(200));
        stop.store(true, Ordering::SeqCst);
        Instant::now()
    });
    let error = stream.read(&mut half).unwrap_err();
    let ended = Instant::now();
    let late = ended.saturating_duration_since(stopper.join().unwrap());
    assert_eq!(error.kind(), ErrorKind::TimedOut);
    assert_eq!(error.to_string(), "the fetch was cancelled");
    assert!(late < Duration::from_secs(3), "{late:?}");
    std::fs::remove_file(bundle).unwrap();
}

/// The head's deadline ends with the head: a body still arriving after it is
/// read, over TLS and without.
#[test]
fn a_body_outlives_the_deadline_of_its_head() {
    let authority = Authority::new("chorus test root I");
    let bundle = authority.bundle("outlives");
    let patience = Duration::from_millis(1_500);
    let patient = Policy {
        ca_bundle: Some(bundle.clone()),
        read_timeout: patience,
        ..policy()
    };
    let (go, gone) = mpsc::channel();
    let gone = Mutex::new(gone);
    let handler = move |_: &common::Request, out: &mut dyn Write| {
        let _ = out.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\nfirst half");
        let _ = out.flush();
        let _ = gone.lock().unwrap().recv_timeout(Duration::from_secs(10));
        let _ = out.write_all(b"other half");
    };
    let handler = Arc::new(handler);
    let plainly = Arc::clone(&handler);
    let secure = Server::start_tls(
        authority.server(&[], &[[127, 0, 0, 1]]),
        move |request, out| handler(request, out),
    );
    let plain = Server::start(move |request, out| plainly(request, out));
    for url in [secure.https_url("/"), plain.url("/")] {
        let mut stream = open(&url, &patient).unwrap();
        thread::sleep(patience + Duration::from_millis(20));
        go.send(()).unwrap();
        assert_eq!(read_all(&mut stream).unwrap(), b"first halfother half");
    }
    std::fs::remove_file(bundle).unwrap();
}
