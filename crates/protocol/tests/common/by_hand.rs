//! One side of a handshake by hand, for what this crate's own two sides never
//! send: a message 2 or 3 with any bytes as the id.

use std::io::{Read, Write};

use chorus_protocol::v2::noise::{Initiator, Keypair, Responder};
use chorus_protocol::v2::session::{prologue, read_frame};
use chorus_protocol::v2::{
    decode_frame, encode, HandshakeFinish, HandshakeInit, HandshakeResponse, Message, Outcome,
    Suite, PROTOCOL_VERSION,
};

const SUITE: Suite = Suite::NoiseXx25519ChaChaPolySha256;

/// A key pair of the test's own: `n` says which.
pub fn key(n: u8) -> Keypair {
    Keypair::from_secret([n; 32])
}

fn send(w: &mut impl Write, message: &Message) {
    w.write_all(&encode(message).unwrap()).unwrap();
}

/// The next message, which has to come.
fn receive(r: &mut impl Read) -> Message {
    let (type_byte, payload) = read_frame(r).expect("the other side answers");
    let mut frame = vec![type_byte];
    frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    frame.extend_from_slice(&payload);
    match decode_frame(&frame).outcome {
        Outcome::Decoded(m) => m,
        other => panic!("{:?}", other),
    }
}

/// The id payload, whatever `id` is (at most 255 bytes: it has one for the
/// length).
fn payload(id: &[u8]) -> Vec<u8> {
    let mut out = vec![u8::try_from(id.len()).unwrap()];
    out.extend_from_slice(id);
    out
}

/// Be a server whose id is `id`, as far as message 2, and return what the
/// endpoint at the other end of `stream` answers.
pub fn a_server_called(id: &[u8], stream: &mut (impl Read + Write)) -> Message {
    let mut noise = Responder::new(&prologue(PROTOCOL_VERSION, SUITE), key(1), key(2));
    let Message::HandshakeInit(init) = receive(stream) else {
        panic!("an endpoint opens with message 1");
    };
    noise.read_message1(&init.noise).unwrap();
    let noise = noise.write_message2(&payload(id)).unwrap();
    send(
        stream,
        &Message::HandshakeResponse(HandshakeResponse { noise }),
    );
    receive(stream)
}

/// Be an endpoint whose id is `id`, as far as message 3, and return what the
/// server at the other end of `stream` answers.
pub fn an_endpoint_called(id: &[u8], stream: &mut (impl Read + Write)) -> Message {
    let mut noise = Initiator::new(&prologue(PROTOCOL_VERSION, SUITE), key(3), key(4));
    let init = HandshakeInit {
        protocol_version: PROTOCOL_VERSION,
        suite: SUITE,
        noise: noise.write_message1(&[]).unwrap(),
    };
    send(stream, &Message::HandshakeInit(init));
    let Message::HandshakeResponse(response) = receive(stream) else {
        panic!("a server answers message 1 with message 2");
    };
    noise.read_message2(&response.noise).unwrap();
    let (noise, _) = noise.write_message3(&payload(id)).unwrap();
    send(stream, &Message::HandshakeFinish(HandshakeFinish { noise }));
    receive(stream)
}
