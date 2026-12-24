//! A control command gets its answer, whatever the disk does; and a control
//! request that gets no answer says why.
//!
//! # The disk
//!
//! The server keeps the house's state in a file. It used to write it, and wait
//! for the disk, before it answered a command and with the room model locked:
//! on a disk that did not answer for seconds the command had no answer, and
//! neither had anybody else. Here the disk does not answer at all, and the
//! real server is asked.
//!
//! # The helper
//!
//! The tests of the control plane ask over a real socket through
//! `common::http`. An answer that never came used to look like an empty one:
//! a red run said `was answered` and nothing after it, whether the server had
//! been slow, had reset the connection or had closed it. What the helper says
//! of each is held here, against a peer that does exactly that.

mod common;

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use common::RunningServer;

const REQUEST: &str = "POST /api/command HTTP/1.1\r\nHost: chorus\r\n\r\n{\"t\":\"asked\"}";

const WHOLE: &str = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nwhole";

/// `common::read_answer` over a connection whose far end has done `peer` with
/// it, or what it panicked with. The far end is kept until the read is over.
fn answer(timeout: Duration, peer: fn(TcpStream) -> Option<TcpStream>) -> Result<String, String> {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut asking = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    asking.set_read_timeout(Some(timeout)).unwrap();
    asking.write_all(REQUEST.as_bytes()).unwrap();
    let (asked, _) = listener.accept().unwrap();
    // The whole request has arrived before the far end does anything.
    let mut arrived = [0u8; REQUEST.len()];
    while asked.peek(&mut arrived).unwrap() < REQUEST.len() {}
    let far_end = peer(asked);
    let said = catch_unwind(AssertUnwindSafe(|| {
        common::read_answer(&mut asking, REQUEST)
    }));
    drop(far_end);
    said.map_err(|panicked| *panicked.downcast::<String>().expect("a formatted message"))
}

fn read_the_request(asked: &mut TcpStream) {
    asked.read_exact(&mut [0u8; REQUEST.len()]).unwrap();
}

#[test]
fn an_answer_that_does_not_arrive_whole_says_how_the_read_ended_and_what_had_arrived() {
    const PATIENCE: Duration = Duration::from_secs(30);

    let silent = answer(Duration::from_millis(50), Some).unwrap_err();
    assert!(
        silent.contains("the read timed out") && silent.contains("with 0 bytes"),
        "{silent}"
    );
    assert!(
        silent.contains("POST /api/command HTTP/1.1 {\"t\":\"asked\"}"),
        "the request is named: {silent}"
    );

    // Closed with the request unread, which resets the connection.
    let reset = answer(PATIENCE, |asked| {
        drop(asked);
        None
    })
    .unwrap_err();
    assert!(
        reset.contains("the read failed (Connection reset by peer") && reset.contains("0 bytes"),
        "{reset}"
    );

    let cut_short = answer(PATIENCE, |mut asked| {
        read_the_request(&mut asked);
        asked
            .write_all(&WHOLE.as_bytes()[..WHOLE.len() - 1])
            .unwrap();
        None
    })
    .unwrap_err();
    assert!(
        cut_short.contains("the server closed the connection")
            && cut_short.contains(&format!("with {} bytes", WHOLE.len() - 1)),
        "{cut_short}"
    );
}

#[test]
fn an_answer_that_is_whole_stands_whatever_its_connection_ends_with() {
    // The far end answers and closes with the request unread: the whole
    // answer, and then a reset. That is how a connection past the pool's
    // ceiling is refused.
    let refused = answer(Duration::from_secs(30), |mut asked| {
        asked.write_all(WHOLE.as_bytes()).unwrap();
        None
    });
    assert_eq!(refused.as_deref(), Ok(WHOLE));
}

fn volume(of: &str) -> String {
    format!(r#"{{"v":2,"t":"volume","zone":"kitchen","volume":{of}}}"#)
}

/// Wait until the state file at `file` says the kitchen's volume is `of`.
fn wait_until_written(file: &Path, of: &str) {
    let line = format!("volume = {of}\n");
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let written = fs::read_to_string(file).unwrap_or_default();
        if written.contains(&line) {
            return;
        }
        assert!(Instant::now() < deadline, "no {line:?} in:\n{written}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// The disk under the state file stops answering. A change is in force at
/// once, its answer comes, and nobody else waits either; when the disk is
/// back, the file has the newest state and a server killed then comes back
/// with it.
#[test]
fn a_command_is_answered_and_nobody_waits_while_the_state_files_disk_does_not_answer() {
    let dir = std::env::temp_dir().join(format!("chorus-stuck-disk-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("state");
    let flags = [
        "--source",
        "tone",
        "--serve-forever",
        "--zone",
        "kitchen",
        "--state-file",
        file.to_str().unwrap(),
    ];
    let server = RunningServer::start(&flags);
    server.applied(&volume("0.100"));
    wait_until_written(&file, "0.100");

    // What the server opens to write the file (`persist::write_file`) is now
    // a FIFO that nobody reads: the open waits, for as long as nobody does.
    let stuck = dir.join(".state.writing");
    let made = Command::new("mkfifo").arg(&stuck).status().unwrap();
    assert!(made.success(), "mkfifo made {}", stuck.display());
    for of in ["0.200", "0.300"] {
        let answer = server.applied(&volume(of));
        let now = format!(r#""volume":{of}"#);
        assert!(answer.contains(&now), "{answer}");
        assert!(server.state().contains(&now), "and so is anybody who asks");
    }

    // The disk is back: the FIFO out of the way, and then read, so that the
    // open that waits in it ends too. Opened both ways, which never waits.
    let aside = dir.join("aside");
    fs::rename(&stuck, &aside).unwrap();
    let released = OpenOptions::new().read(true).write(true).open(&aside);
    server.applied(&volume("0.400"));
    wait_until_written(&file, "0.400");
    drop(server);
    let again = RunningServer::start(&flags);
    assert!(again.state().contains(r#""volume":0.400"#));

    drop(released.unwrap());
    drop(again);
    let _ = fs::remove_dir_all(&dir);
}
