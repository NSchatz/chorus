//! A control request that gets no answer says why.
//!
//! The tests of the control plane ask over a real socket through
//! `common::http`. An answer that never came used to look like an empty one:
//! a red run said `was answered` and nothing after it, whether the server had
//! been slow, had reset the connection or had closed it. What the helper says
//! of each is held here, against a peer that does exactly that.

mod common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::Duration;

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
