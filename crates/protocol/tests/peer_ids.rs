//! What may be a peer's id, and what each side answers a peer whose id is not
//! one.
//!
//! `fixtures/protocol/v2/noise/peer_ids.fields` lists ids that are taken and
//! ids that are refused. The C endpoint is held to the same file by
//! `firmware/tests/test_noise.c`, and its handshake by `firmware_session.rs`.

mod common;

use std::os::unix::net::UnixStream;
use std::thread;

use chorus_protocol::v2::adoption::{id_problem, Verdict};
use chorus_protocol::v2::session::{accept, connect, id_payload, Identity, SessionError};
use chorus_protocol::v2::{Message, RefusalReason};

use common::by_hand::{a_server_called, an_endpoint_called, key};
use common::{read_fixture, Fields};

/// The ids the shared file lists under `kind`, as bytes.
fn listed(kind: &str) -> Vec<Vec<u8>> {
    let fields = Fields::parse("peer_ids.fields", &read_fixture("v2/noise/peer_ids.fields"));
    let ids: Vec<Vec<u8>> = (0..)
        .map(|i| format!("{}.{}", kind, i))
        .take_while(|key| fields.has(key))
        .map(|key| fields.bytes(&key))
        .collect();
    assert!(ids.len() > 10, "{} ids under {}", ids.len(), kind);
    ids
}

/// The refused ids that one length byte can announce at all.
fn refused_ids_that_can_be_sent() -> Vec<Vec<u8>> {
    let mut ids = listed("refuse");
    ids.retain(|id| id.len() < 256);
    ids
}

fn me(id: &str, secret: u8) -> Identity {
    Identity {
        id: id.to_string(),
        keypair: key(secret),
    }
}

fn assert_refused_over_the_id(whose: &str, id: &[u8], error: SessionError, answer: Message) {
    let Message::SessionRefused(refused) = answer else {
        panic!("{:?}: {:?}", id, answer);
    };
    assert_eq!(refused.reason, RefusalReason::HandshakeFailed, "{:?}", id);
    let detail = refused.detail;
    let said = format!("the {}'s id cannot be used: ", whose);
    assert!(detail.starts_with(&said), "{:?}: {}", id, detail);
    assert!(!detail.contains(char::is_control), "{:?}", detail);
    assert_eq!(error.to_string(), format!("protocol error: {}", detail));
}

#[test]
fn the_listed_ids_are_taken_and_refused() {
    let taken = |id: &[u8]| std::str::from_utf8(id).is_ok_and(|id| id_problem(id).is_none());
    for id in listed("take") {
        assert!(taken(&id), "{:?}", String::from_utf8_lossy(&id));
    }
    for id in listed("refuse") {
        assert!(!taken(&id), "{:?}", String::from_utf8_lossy(&id));
    }
}

#[test]
fn a_server_refuses_an_endpoint_over_its_id_and_says_why() {
    for id in refused_ids_that_can_be_sent() {
        let (mut server_end, mut endpoint_end) = UnixStream::pair().unwrap();
        let server = thread::spawn(move || {
            accept(&mut server_end, &me("srv", 1), key(2), |id, _| {
                panic!("{:?} reached the adoption store", id)
            })
            .map(|e| e.peer_id)
        });
        let answer = an_endpoint_called(&id, &mut endpoint_end);
        let error = server.join().unwrap().expect_err("no session starts");
        assert_refused_over_the_id("endpoint", &id, error, answer);
    }
}

#[test]
fn an_endpoint_refuses_a_server_over_its_id_and_says_why() {
    for id in refused_ids_that_can_be_sent() {
        let (mut endpoint_end, mut server_end) = UnixStream::pair().unwrap();
        let endpoint = thread::spawn(move || {
            connect(&mut endpoint_end, &me("den", 3), key(4), |id, _| {
                panic!("{:?} reached the pins", id)
            })
            .map(|e| e.peer_id)
        });
        let answer = a_server_called(&id, &mut server_end);
        let error = endpoint.join().unwrap().expect_err("no session starts");
        assert_refused_over_the_id("server", &id, error, answer);
    }
}

#[test]
fn each_side_learns_the_other_by_any_id_on_the_list_that_is_taken() {
    for id in listed("take") {
        let id = String::from_utf8(id).unwrap();
        let (mut server_end, mut endpoint_end) = UnixStream::pair().unwrap();
        let server_id = me(&id, 1);
        let server = thread::spawn(move || {
            accept(&mut server_end, &server_id, key(2), |_, _| Verdict::Adopted).map(|e| e.peer_id)
        });
        let endpoint_id = me(&id, 3);
        let met = connect(&mut endpoint_end, &endpoint_id, key(4), |_, _| {
            Verdict::Adopted
        });
        assert_eq!(met.unwrap().peer_id, id);
        assert_eq!(server.join().unwrap().unwrap(), id);
    }
}

#[test]
fn neither_side_sends_an_id_that_is_not_one() {
    for id in listed("refuse") {
        if let Ok(id) = std::str::from_utf8(&id) {
            assert!(id_payload(id).is_err(), "{:?}", id);
        }
    }
}
