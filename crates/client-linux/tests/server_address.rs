//! Where a Linux speaker with `--control` dials for its audio when the state
//! names no machine, by running the real `chorus-client`.
//!
//! A server started with `--listen 0.0.0.0:4010` puts exactly that text in the
//! state it sends to every speaker, and dialled on a speaker it is the speaker
//! itself. The server here is at 127.0.0.2: this machine too, as all of
//! 127.0.0.0/8 is, but not where `0.0.0.0` leads. A client that dials itself
//! finds nothing there.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const SERVER: &str = "127.0.0.2:0";

/// Answer one control-plane request, whatever it asks, with `state`.
fn answer(mut connection: TcpStream, state: &str) -> std::io::Result<()> {
    let mut request = BufReader::new(connection.try_clone()?);
    let mut length = 0;
    loop {
        let mut line = String::new();
        request.read_line(&mut line)?;
        if let Some(n) = line.strip_prefix("Content-Length: ") {
            length = n.trim().parse().unwrap_or(0);
        }
        if line.trim().is_empty() {
            break;
        }
    }
    std::io::copy(&mut request.take(length), &mut std::io::sink())?;
    write!(
        connection,
        "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{state}"
    )
}

#[test]
fn a_state_that_names_no_machine_is_played_from_the_host_of_the_control_plane() {
    let audio = TcpListener::bind(SERVER).unwrap();
    let port = audio.local_addr().unwrap().port();
    // The server's audio port takes a speaker and hangs up: who came is the
    // question here, not what they would hear. It counts before it hangs up,
    // which is what ends the client, so no client exits uncounted.
    let speakers = Arc::new(AtomicUsize::new(0));
    {
        let speakers = Arc::clone(&speakers);
        std::thread::spawn(move || {
            for connection in audio.incoming() {
                speakers.fetch_add(1, Ordering::SeqCst);
                drop(connection);
            }
        });
    }

    let control = TcpListener::bind(SERVER).unwrap();
    let control_address = control.local_addr().unwrap().to_string();
    let state = format!(
        r#"{{"v":1,"t":"state","serial":1,"zones":[{{"id":"kitchen","name":"Kitchen","group":"kitchen","volume":0.500,"muted":false,"endpoints":["speaker"],"present":["speaker"],"audio":"0.0.0.0:{port}"}}]}}"#
    );
    std::thread::spawn(move || {
        for connection in control.incoming().flatten() {
            let _ = answer(connection, &state);
        }
    });

    // One session (no `--rejoin`), and it ends before a device is opened.
    let output = Command::new(env!("CARGO_BIN_EXE_chorus-client"))
        .args(["--endpoint", "speaker", "--ephemeral-identity"])
        .args(["--zone", "kitchen", "--control", &control_address])
        .args(["--device", "chorus-no-such-device", "--no-delay-log"])
        .output()
        .expect("the client binary runs");
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        speakers.load(Ordering::SeqCst),
        1,
        "the speaker did not come to the server's audio port 127.0.0.2:{port}: {said}"
    );
    assert!(
        said.contains(&format!("starting server=127.0.0.2:{port} ")),
        "and its log names the address it dialled: {said}"
    );
    assert!(
        said.contains(&format!(
            "server-located how=control-host address=127.0.0.2:{port} \
             because=the server says 0.0.0.0:{port}, "
        )),
        "and where it has that address from: {said}"
    );
}
