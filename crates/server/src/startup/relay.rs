//! The TV relay's phase of a start (goal 13, [`crate::tvrelay`]): its UDP
//! socket and the relay on it. `main` runs it once the audio thread has taken
//! its contract, and creates the relay's one thread afterwards, with the rest
//! of the population.

use std::sync::Arc;

use chorus_audio::{MonotonicTimeline, StreamFormat};

use super::{Refused, EXIT_CONFIG, EXIT_TRANSPORT};
use crate::config::ServerConfig;
use crate::control::ControlState;
use crate::linein::LineIns;
use crate::router::Router;
use crate::status::Status;
use crate::tvrelay::{RelaySetup, TvRelay};

/// The TV relay, its socket bound: with line-ins (the slot shape and a control
/// plane), one UDP socket beside the audio listener. Without line-ins there is
/// no TV to relay and it does not exist. `timeline` is the process's one
/// timeline. Prints nothing and starts no thread; the relay speaks through
/// `status` once it runs.
pub fn open_relay(
    config: &ServerConfig,
    format: &StreamFormat,
    timeline: MonotonicTimeline,
    line_ins: Option<&LineIns>,
    control: Option<&Arc<ControlState>>,
    router: &Arc<Router>,
    status: &Status,
) -> Result<Option<Arc<TvRelay>>, Refused> {
    let (Some(_), Some(state)) = (line_ins, control) else {
        return Ok(None);
    };
    if let Err(e) = config.check_low_latency() {
        return Err(
            Refused::new(EXIT_CONFIG, "configuration refused", e.to_string()).stopped(
                "chorus-server: stopped reason=configuration-refused chunks_sent=0 played=0",
            ),
        );
    }
    let address = match udp_address(&config.listen, config.low_latency_port) {
        Some(a) => a,
        None => {
            return Err(Refused::new(
                EXIT_TRANSPORT,
                "the low-latency socket could not be bound",
                format!("{} names no address", config.listen),
            )
            .stopped("chorus-server: stopped reason=bind-failed chunks_sent=0 played=0"));
        }
    };
    let socket = match std::net::UdpSocket::bind(address) {
        Ok(s) => s,
        Err(e) => {
            return Err(Refused::new(
                EXIT_TRANSPORT,
                "the low-latency socket could not be bound",
                format!("{}: {}", address, e),
            )
            .stopped("chorus-server: stopped reason=bind-failed chunks_sent=0 played=0"));
        }
    };
    let relay = {
        let router = Arc::clone(router);
        let wake = Arc::clone(state);
        let say = status.clone();
        TvRelay::new(RelaySetup {
            socket,
            plan: config.low_latency_plan(),
            shape: (format.sample_rate_hz, format.channels, format.sample_format),
            timeline,
            send: Box::new(move |id, m| router.push_message(id, m)),
            wake: Box::new(move || wake.wake_conductor()),
            say: Box::new(move |line| say.say(line)),
            key: Box::new(|| crate::session::random_32().ok()),
            loss: config.udp_loss,
        })
    };
    match relay {
        Ok(r) => Ok(Some(Arc::new(r))),
        Err(e) => Err(Refused::new(
            EXIT_TRANSPORT,
            "the low-latency relay could not start",
            e.to_string(),
        )
        .stopped("chorus-server: stopped reason=bind-failed chunks_sent=0 played=0")),
    }
}

/// The TV relay's UDP address: the audio listener's address, on
/// `--low-latency-port` or, by default, the audio port plus one (ASSUMED; an
/// ephemeral audio port gives an ephemeral UDP port).
fn udp_address(listen: &str, port: Option<u16>) -> Option<std::net::SocketAddr> {
    use std::net::ToSocketAddrs;
    let mut audio = listen.to_socket_addrs().ok()?.next()?;
    let port = match (port, audio.port()) {
        (Some(p), _) => p,
        (None, 0) => 0,
        (None, p) => p.checked_add(1)?,
    };
    audio.set_port(port);
    Some(audio)
}
