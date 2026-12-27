//! The sockets: advertising on a link, and browsing one.
//!
//! Everything that can be decided from bytes alone is in [`crate::dnssd`] and
//! is graded against committed packets. What is here is the part that needs a
//! network, and it is deliberately thin, because it is also the part that
//! cannot be graded in a container whose link may not carry multicast at all.
//!
//! # Failing is not the same as finding nothing
//!
//! [`browse`] returns an empty list when the link carried no answer, and an
//! error when the socket could not be opened, could not join the group or
//! could not send. The endpoint treats those differently: nothing found is the
//! case the static fallback exists for, and a socket that would not open is
//! reported by name. Collapsing the two would turn "this container has no
//! multicast" into "there is no server", which is the mistake that makes a
//! fallback look like it worked.

use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use crate::dnssd::{browse_query_bytes, resolve, Advertisement, Service, MDNS_GROUP_V4, MDNS_PORT};
use crate::links::{own_addresses, towards, Links, Own};
use crate::wire::{class, rtype, Message};

/// Largest datagram this module will read. RFC 6762 section 17 allows a
/// message up to the interface MTU, and 9000 covers a jumbo frame.
pub const MAX_DATAGRAM: usize = 9_000;

/// Why a socket operation could not be done.
#[derive(Debug)]
pub struct DiscoveryError {
    /// What was being attempted.
    pub what: String,
    /// What the operating system said.
    pub cause: io::Error,
}

impl fmt::Display for DiscoveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.what, self.cause)
    }
}

impl std::error::Error for DiscoveryError {}

fn failing(what: &str, cause: io::Error) -> DiscoveryError {
    DiscoveryError {
        what: what.to_string(),
        cause,
    }
}

/// Question packets one asker is answered in a second, and all askers
/// together. A question costs its asker little and this server's network an
/// answer, so there is a bound, as there is for the renderers' searches
/// (`chorus_upnp::ssdp::SearchLimiter`). A speaker asks twice when it looks for
/// its server, and a house whose power comes back has all of them ask at once.
const ANSWERED_A_SECOND: usize = 8;
const ALL_ANSWERED_A_SECOND: usize = 64;

/// How long a network that was told something is not told it again, whoever
/// asks: RFC 6762 section 6, "at least one second" between two multicasts of a
/// record on an interface.
const TOLD_FOR_MS: u64 = 1_000;

/// The most addresses one answer carries, for an interface with a great many:
/// an endpoint reads 1472 bytes of it (`firmware/include/chorus/discovery.h`).
const MAX_ADDRESSES: usize = 8;

/// Where `service` is reached from the network that `here` is this machine's
/// address on; empty when it is not reached from there.
fn addresses_on(service: &Advertisement, here: &Own, own: &[Own]) -> Vec<IpAddr> {
    let mut addresses: Vec<IpAddr> = Vec::new();
    for listen in &service.addresses {
        if listen.is_unspecified() {
            // Every address of this machine; for this network, the ones it has
            // there. The one the asker's own route leads to goes first: a
            // resolver that takes one address takes the first.
            addresses.push(here.address.into());
            let beside = own
                .iter()
                .filter(|o| *o != here && o.interface == here.interface);
            addresses.extend(beside.map(|o| IpAddr::from(o.address)));
        } else if !own
            .iter()
            .any(|o| *listen == o.address && o.interface != here.interface)
        {
            // One address: for its own network, and for all where it is on none
            // of them (a virtual address, IPv6).
            addresses.push(*listen);
        }
    }
    addresses.truncate(MAX_ADDRESSES);
    addresses
}

/// Whether only this machine can reach `service`: it listens on loopback.
fn is_for_this_machine_only(service: &Advertisement) -> bool {
    service.addresses.iter().all(IpAddr::is_loopback)
}

fn response_on(service: &Advertisement, here: &Own, own: &[Own]) -> Option<Vec<u8>> {
    let addresses = addresses_on(service, here, own);
    if addresses.is_empty() {
        return None;
    }
    let here = Advertisement {
        addresses,
        ..service.clone()
    };
    here.response_bytes().ok()
}

/// One service somebody asked for, by its place in the list, and whether they
/// are answered directly rather than on the group.
type Asked = (usize, bool);

/// One datagram to send, and which of this machine's addresses it leaves from.
#[derive(Debug, PartialEq, Eq)]
struct Say {
    from: Ipv4Addr,
    to: SocketAddr,
    bytes: Vec<u8>,
}

/// What a server says about itself, to whom and how often: all of answering
/// that needs no socket. Times are milliseconds of a monotonic clock.
struct Answers {
    group: SocketAddrV4,
    services: Vec<Advertisement>,
    /// Who was answered within the last second, and when.
    answered: Vec<(u64, Ipv4Addr)>,
    /// Which interface was told of which service within the last second.
    told: Vec<(u64, String, usize)>,
}

impl Answers {
    /// The services `packet` asks for, each once however often it asks. None
    /// when it asks for none of them, or its sender has had its share.
    fn asked(&mut self, packet: &[u8], asker: SocketAddrV4, now_ms: u64) -> Vec<Asked> {
        let message = match crate::wire::decode(packet) {
            Ok(message) if !message.is_response() => message,
            _ => return Vec::new(),
        };
        let mut asked = Vec::new();
        for (index, advertisement) in self.services.iter().enumerate() {
            let Ok(service) = crate::wire::Name::parse(&advertisement.service) else {
                continue;
            };
            let mut questions = message
                .questions
                .iter()
                .filter(|q| q.name == service && matches!(q.qtype, rtype::PTR | rtype::ANY))
                .peekable();
            if questions.peek().is_some() {
                // Asked with the unicast-response bit (RFC 6762 section 5.4),
                // or from a port nothing on the group is heard at (section 6.7).
                let directly = asker.port() != self.group.port()
                    || questions.all(|q| q.qclass & class::UNICAST_RESPONSE != 0);
                asked.push((index, directly));
            }
        }
        if !asked.is_empty() && !self.is_within_its_share(*asker.ip(), now_ms) {
            asked.clear();
        }
        asked
    }

    /// Whether one more packet of `asker` is answered, counting it if so.
    fn is_within_its_share(&mut self, asker: Ipv4Addr, now_ms: u64) -> bool {
        self.answered
            .retain(|(at, _)| now_ms.saturating_sub(*at) < 1_000);
        let its = self.answered.iter().filter(|(_, a)| *a == asker).count();
        let within = its < ANSWERED_A_SECOND && self.answered.len() < ALL_ANSWERED_A_SECOND;
        if within {
            self.answered.push((now_ms, asker));
        }
        within
    }

    /// The answers to `asker`, who is reached from this machine's address
    /// `here`: with the addresses each service has on that network.
    fn answers(
        &mut self,
        asked: &[Asked],
        asker: SocketAddrV4,
        here: Ipv4Addr,
        own: &[Own],
        now_ms: u64,
    ) -> Vec<Say> {
        let Some(here) = own.iter().find(|o| o.address == here) else {
            return Vec::new();
        };
        self.told
            .retain(|(at, _, _)| now_ms.saturating_sub(*at) < TOLD_FOR_MS);
        let mut say = Vec::new();
        for &(index, directly) in asked {
            let service = &self.services[index];
            // Loopback is an address for this machine alone: nobody else is
            // told it, and nothing that carries it goes to the group.
            if is_for_this_machine_only(service) && !(directly && *asker.ip() == here.address) {
                continue;
            }
            let told = |t: &(u64, String, usize)| t.1 == here.interface && t.2 == index;
            if !directly && self.told.iter().any(told) {
                continue;
            }
            let Some(bytes) = response_on(service, here, own) else {
                continue;
            };
            if !directly {
                self.told.push((now_ms, here.interface.clone(), index));
            }
            say.push(Say {
                from: here.address,
                to: SocketAddr::V4(if directly { asker } else { self.group }),
                bytes,
            });
        }
        say
    }

    /// Every service, said to every network that reaches it.
    fn announcements(&self, own: &[Own]) -> Vec<Say> {
        let mut say = Vec::new();
        for (index, here) in own.iter().enumerate() {
            if own[..index].iter().any(|o| o.interface == here.interface) {
                continue;
            }
            for service in &self.services {
                if is_for_this_machine_only(service) {
                    continue;
                }
                if let Some(bytes) = response_on(service, here, own) {
                    say.push(Say {
                        from: here.address,
                        to: SocketAddr::V4(self.group),
                        bytes,
                    });
                }
            }
        }
        say
    }
}

/// The sockets a server answers browses on: one that hears the group, and one
/// on each network this machine is attached to, which what is said there leaves
/// by ([`Links`]).
///
/// Nothing sent to this machine's own port 5353 is read, only what is asked of
/// the group, which is heard on the link and nowhere else (RFC 6762 section 3).
pub struct Advertiser {
    heard: UdpSocket,
    links: Links,
    answers: Answers,
    started: Instant,
}

impl Advertiser {
    /// Open the sockets and join the group on every network.
    ///
    /// An advertisement's `addresses` are what the server listens on
    /// ([`listen_address`]). The unspecified address, "every address of this
    /// machine", is one that nobody can connect to: each network is told this
    /// machine's own address there in its place. Loopback is told to this
    /// machine alone.
    ///
    /// Either half can fail on a host that does not carry multicast, and both
    /// are reported by name rather than swallowed: a server told to advertise
    /// and unable to is a server that would otherwise look as though it had.
    pub fn open(advertisements: Vec<Advertisement>) -> Result<Advertiser, DiscoveryError> {
        let group = SocketAddrV4::new(MDNS_GROUP_V4, MDNS_PORT);
        Advertiser::open_on(group, advertisements, own_addresses())
    }

    fn open_on(
        group: SocketAddrV4,
        services: Vec<Advertisement>,
        own: Vec<Own>,
    ) -> Result<Advertiser, DiscoveryError> {
        let heard = UdpSocket::bind(group).map_err(|e| {
            failing(
                &format!("binding UDP port {} for multicast DNS", group.port()),
                e,
            )
        })?;
        heard
            .set_read_timeout(Some(Duration::from_millis(200)))
            .map_err(|e| failing("setting a read timeout on the multicast socket", e))?;
        // RFC 6762: every response comes from port 5353 (section 6), and with an
        // IP TTL of 255 (section 11).
        let mut links = Links::new(group, group.port(), 255);
        let joined = links.follow(own);
        if links.own().is_empty() {
            return Err(failing(
                &format!("joining the multicast group {}", group.ip()),
                joined.err().unwrap_or_else(|| {
                    io::Error::other("this machine has no address on any network")
                }),
            ));
        }
        Ok(Advertiser {
            heard,
            links,
            answers: Answers {
                group,
                services,
                answered: Vec::new(),
                told: Vec::new(),
            },
            started: Instant::now(),
        })
    }

    /// The service instance names this advertiser answers for.
    pub fn instances(&self) -> Vec<String> {
        let services = self.answers.services.iter();
        services.map(Advertisement::instance_name).collect()
    }

    /// Every address an endpoint may be told now, over all networks.
    pub fn addresses(&self) -> Vec<IpAddr> {
        let own = self.links.own();
        let mut addresses = Vec::new();
        for service in &self.answers.services {
            for here in &own {
                for address in addresses_on(service, here, &own) {
                    if !addresses.contains(&address) {
                        addresses.push(address);
                    }
                }
            }
        }
        addresses
    }

    /// Tell every network of every service, unasked. Returns how many
    /// announcements were sent.
    pub fn announce(&self) -> usize {
        let say = self.answers.announcements(&self.links.own());
        say.iter().filter(|s| self.send(s)).count()
    }

    /// Wait for one question, and answer it if it asks for a service of this
    /// advertiser. Returns how many answers it sent.
    ///
    /// Never blocks longer than the socket's read timeout, so the thread that
    /// runs it can notice it is no longer wanted.
    pub fn answer_pending(&mut self) -> usize {
        let mut scratch = vec![0u8; MAX_DATAGRAM];
        let (read, asker) = match self.heard.recv_from(&mut scratch) {
            Ok((read, SocketAddr::V4(asker))) => (read, asker),
            _ => return 0,
        };
        let now_ms = self.started.elapsed().as_millis() as u64;
        let asked = self.answers.asked(&scratch[..read], asker, now_ms);
        if asked.is_empty() {
            return 0;
        }
        let Some(here) = towards(*asker.ip()) else {
            return 0;
        };
        let mut own = self.links.own();
        if own.iter().all(|o| o.address != here) {
            // This machine has another address there than when the sockets were
            // opened.
            let _ = self.links.follow(own_addresses());
            own = self.links.own();
        }
        let say = self.answers.answers(&asked, asker, here, &own, now_ms);
        say.iter().filter(|s| self.send(s)).count()
    }

    fn send(&self, say: &Say) -> bool {
        self.links.send(say.from, say.to, &say.bytes)
    }
}

/// Browse the link for a service type for `window`, and report every instance
/// that answered.
///
/// The query carries the unicast-response bit, so a responder answers this
/// socket directly. That is what lets an endpoint browse without binding port
/// 5353, which it cannot do on a host already running a responder of its own.
pub fn browse(service: &str, window: Duration) -> Result<Vec<Service>, DiscoveryError> {
    let socket = UdpSocket::bind(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0))
        .map_err(|e| failing("binding a UDP socket to browse from", e))?;
    let _ = socket.set_multicast_ttl_v4(255);
    socket
        .set_read_timeout(Some(Duration::from_millis(50)))
        .map_err(|e| failing("setting a read timeout on the browse socket", e))?;

    let mut query = crate::wire::decode(&browse_query_bytes(service).map_err(|e| {
        failing(
            "encoding the browse query",
            io::Error::new(io::ErrorKind::InvalidData, e.to_string()),
        )
    })?)
    .map_err(|e| {
        failing(
            "reading back the browse query",
            io::Error::new(io::ErrorKind::InvalidData, e.to_string()),
        )
    })?;
    for question in &mut query.questions {
        question.qclass |= class::UNICAST_RESPONSE;
    }
    let bytes = encode_or(failing_bytes, &query)?;
    socket
        .send_to(&bytes, SocketAddr::from((MDNS_GROUP_V4, MDNS_PORT)))
        .map_err(|e| failing("sending the browse query to the multicast group", e))?;

    let deadline = Instant::now() + window;
    let mut services: Vec<Service> = Vec::new();
    let mut scratch = vec![0u8; MAX_DATAGRAM];
    while Instant::now() < deadline {
        let read = match socket.recv_from(&mut scratch) {
            Ok((read, _)) => read,
            Err(_) => continue,
        };
        if let Ok(found) = resolve(&scratch[..read], service) {
            for one in found {
                if !services.iter().any(|s| s.instance == one.instance) {
                    services.push(one);
                }
            }
        }
    }
    Ok(services)
}

fn failing_bytes(e: crate::wire::WireError) -> DiscoveryError {
    failing(
        "encoding the browse query",
        io::Error::new(io::ErrorKind::InvalidData, e.to_string()),
    )
}

fn encode_or(
    on_error: fn(crate::wire::WireError) -> DiscoveryError,
    message: &Message,
) -> Result<Vec<u8>, DiscoveryError> {
    crate::wire::encode(message).map_err(on_error)
}

/// Where an endpoint decided its server is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Located {
    /// Discovery answered.
    Discovered {
        /// The address to connect to.
        address: String,
        /// The instance that answered.
        instance: String,
    },
    /// Discovery answered nothing, and the configured static address is used.
    Fallback {
        /// The address to connect to.
        address: String,
        /// Why the fallback was taken, in words a log can carry.
        because: String,
    },
    /// Discovery was not attempted, and the configured static address is used.
    Configured {
        /// The address to connect to.
        address: String,
    },
}

impl Located {
    /// The address to connect to.
    pub fn address(&self) -> &str {
        match self {
            Located::Discovered { address, .. }
            | Located::Fallback { address, .. }
            | Located::Configured { address } => address,
        }
    }

    /// One line for a status report.
    pub fn line(&self) -> String {
        match self {
            Located::Discovered { address, instance } => format!(
                "server-located how=mdns address={} instance={}",
                address, instance
            ),
            Located::Fallback { address, because } => format!(
                "server-located how=static-fallback address={} because={}",
                address, because
            ),
            Located::Configured { address } => {
                format!("server-located how=configured address={}", address)
            }
        }
    }
}

/// Why an endpoint has no server address at all.
#[derive(Debug)]
pub struct NoServer {
    /// Whether discovery was attempted.
    pub browsed: bool,
    /// What discovery did, if it was attempted.
    pub discovery: Option<String>,
}

impl fmt::Display for NoServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (&self.browsed, &self.discovery) {
            (true, Some(what)) => write!(
                f,
                "this endpoint has no server address: discovery was attempted and {}, and no \
                 static address was configured. It needs one of the two: pass --server \
                 <host:port>, or put a chorus server advertising {} on this link",
                what,
                crate::dnssd::AUDIO_SERVICE
            ),
            _ => write!(
                f,
                "this endpoint has no server address: discovery was not attempted and no static \
                 address was configured. It needs one of the two: pass --server <host:port>, or \
                 pass --discover and put a chorus server advertising {} on this link",
                crate::dnssd::AUDIO_SERVICE
            ),
        }
    }
}

impl std::error::Error for NoServer {}

/// Decide where the server is: discover one, or fall back to the configured
/// static address, or say which of the two is missing.
pub fn locate(
    service: &str,
    discover: Option<Duration>,
    static_address: Option<&str>,
) -> Result<Located, NoServer> {
    let mut what_discovery_did = None;
    if let Some(window) = discover {
        match browse(service, window) {
            Ok(found) => {
                if let Some(address) = found
                    .iter()
                    .find_map(|s| s.socket_address().map(|a| (a, s.instance.clone())))
                {
                    return Ok(Located::Discovered {
                        address: address.0,
                        instance: address.1,
                    });
                }
                what_discovery_did = Some(format!("returned nothing in {} ms", window.as_millis()));
            }
            Err(e) => {
                what_discovery_did = Some(format!("could not run at all ({})", e));
            }
        }
    }
    match (static_address, what_discovery_did) {
        (Some(address), Some(because)) => Ok(Located::Fallback {
            address: address.to_string(),
            because,
        }),
        (Some(address), None) => Ok(Located::Configured {
            address: address.to_string(),
        }),
        (None, discovery) => Err(NoServer {
            browsed: discover.is_some(),
            discovery,
        }),
    }
}

/// The address in a `--listen`, as the listener itself will read it, for
/// [`Advertiser::open`]: unspecified when it says every address, or nothing
/// that can be read.
pub fn listen_address(listen: &str) -> IpAddr {
    let addresses = listen.to_socket_addrs().ok();
    addresses
        .and_then(|mut found| found.next())
        .map_or(Ipv4Addr::UNSPECIFIED.into(), |address| address.ip())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dnssd::{AUDIO_SERVICE, CONTROL_SERVICE};

    #[test]
    fn no_discovery_and_no_static_address_names_both() {
        let err = locate(crate::dnssd::AUDIO_SERVICE, None, None).unwrap_err();
        let text = err.to_string();
        assert!(text.contains("no server address"), "{}", text);
        assert!(text.contains("--server"), "{}", text);
        assert!(text.contains("--discover"), "{}", text);
    }

    #[test]
    fn a_configured_address_with_no_discovery_is_used_as_it_stands() {
        let located = locate(crate::dnssd::AUDIO_SERVICE, None, Some("127.0.0.1:4010")).unwrap();
        assert_eq!(located.address(), "127.0.0.1:4010");
        assert!(
            located.line().contains("how=configured"),
            "{}",
            located.line()
        );
    }

    /// A server's own addresses: a LAN, a second one whose interface has two
    /// addresses, and a container bridge.
    fn own() -> Vec<Own> {
        [
            ("eth0", "192.0.2.10"),
            ("docker0", "203.0.113.1"),
            ("wlan0", "198.51.100.10"),
            ("wlan0", "198.51.100.200"),
        ]
        .map(|(interface, address)| Own {
            interface: interface.to_string(),
            address: address.parse().unwrap(),
        })
        .to_vec()
    }

    /// A server advertising both its services, listening on `listen`.
    fn server(listen: &str) -> Answers {
        Answers {
            group: SocketAddrV4::new(MDNS_GROUP_V4, MDNS_PORT),
            services: [AUDIO_SERVICE, CONTROL_SERVICE]
                .map(|service| Advertisement {
                    instance: "chorus".to_string(),
                    service: service.to_string(),
                    host: "chorus.local.".to_string(),
                    port: 4010,
                    addresses: vec![listen_address(listen)],
                    txt: Vec::new(),
                })
                .to_vec(),
            answered: Vec::new(),
            told: Vec::new(),
        }
    }

    /// A packet asking for each of `services` in a question of its own.
    fn questions(services: &[&str], unicast: bool) -> Vec<u8> {
        let mut message = crate::dnssd::browse_query(AUDIO_SERVICE).unwrap();
        message.questions = services
            .iter()
            .map(|service| crate::dnssd::browse_query(service).unwrap())
            .flat_map(|query| query.questions)
            .collect();
        for question in &mut message.questions {
            question.qclass |= if unicast { class::UNICAST_RESPONSE } else { 0 };
        }
        crate::wire::encode(&message).unwrap()
    }

    /// What `packet` from `asker` is answered with at `now_ms`, the route to
    /// the asker leaving from `here`.
    fn say(server: &mut Answers, packet: &[u8], asker: &str, here: &str, now_ms: u64) -> Vec<Say> {
        let asker = asker.parse().unwrap();
        let asked = server.asked(packet, asker, now_ms);
        server.answers(&asked, asker, here.parse().unwrap(), &own(), now_ms)
    }

    /// The addresses in an answer, whichever service it is for.
    fn told(say: &Say) -> Vec<String> {
        let services = [AUDIO_SERVICE, CONTROL_SERVICE];
        let mut found = services
            .iter()
            .flat_map(|s| resolve(&say.bytes, s).unwrap());
        let one = found.next().expect("an answer names an instance");
        one.addresses.iter().map(|a| a.to_string()).collect()
    }

    /// The addresses a speaker at `asker` is told by a server listening on
    /// `listen`; empty when it is not answered.
    fn told_to(listen: &str, asker: &str, here: &str) -> Vec<String> {
        let packet = questions(&[AUDIO_SERVICE], true);
        let asker = format!("{asker}:40000");
        let say = say(&mut server(listen), &packet, &asker, here, 0);
        assert!(say.len() <= 1);
        say.iter().flat_map(told).collect()
    }

    #[test]
    fn an_asker_is_told_the_address_this_machine_has_on_its_network() {
        let every = ["0.0.0.0:4010", "[::]:4010"];
        for listen in every {
            for (asker, here, expected) in [
                ("192.0.2.50", "192.0.2.10", vec!["192.0.2.10"]),
                ("203.0.113.7", "203.0.113.1", vec!["203.0.113.1"]),
                // Both of the interface's, the one on the asker's route first.
                (
                    "198.51.100.201",
                    "198.51.100.200",
                    vec!["198.51.100.200", "198.51.100.10"],
                ),
                // This machine asks itself.
                ("192.0.2.10", "192.0.2.10", vec!["192.0.2.10"]),
                // A network this machine has no socket on.
                ("192.0.2.50", "192.0.2.99", vec![]),
            ] {
                assert_eq!(told_to(listen, asker, here), expected, "{listen} {asker}");
            }
        }
    }

    #[test]
    fn a_server_on_one_address_gives_that_one_where_it_can_be_reached() {
        let listen = "192.0.2.10:4010";
        assert_eq!(told_to(listen, "192.0.2.50", "192.0.2.10"), ["192.0.2.10"]);
        assert!(told_to(listen, "203.0.113.7", "203.0.113.1").is_empty());
        // An address of no attached network is as good on one as on another.
        for elsewhere in ["192.0.2.77:4010", "[2001:db8::7]:4010"] {
            let expected = [listen_address(elsewhere).to_string()];
            assert_eq!(told_to(elsewhere, "192.0.2.50", "192.0.2.10"), expected);
            assert_eq!(told_to(elsewhere, "203.0.113.7", "203.0.113.1"), expected);
        }
    }

    #[test]
    fn a_server_on_loopback_is_told_to_this_machine_and_to_no_network() {
        for (listen, address) in [("127.0.0.1:4010", "127.0.0.1"), ("[::1]:4010", "::1")] {
            assert_eq!(told_to(listen, "192.0.2.10", "192.0.2.10"), [address]);
            assert!(told_to(listen, "192.0.2.50", "192.0.2.10").is_empty());
            // An answer on the group is one to the network, whoever asked.
            let packet = questions(&[AUDIO_SERVICE], false);
            let mut server = server(listen);
            let asker = "192.0.2.10:5353";
            assert_eq!(say(&mut server, &packet, asker, "192.0.2.10", 0), []);
            assert_eq!(server.announcements(&own()), []);
        }
    }

    #[test]
    fn each_network_is_announced_to_with_its_own_addresses() {
        let said = |listen: &str| -> Vec<(String, Vec<String>)> {
            let say = server(listen).announcements(&own());
            let group = SocketAddr::from((MDNS_GROUP_V4, MDNS_PORT));
            assert!(say.iter().all(|s| s.to == group), "{say:?}");
            say.iter().map(|s| (s.from.to_string(), told(s))).collect()
        };
        let mut expected = Vec::new();
        for (from, addresses) in [
            ("192.0.2.10", vec!["192.0.2.10"]),
            ("203.0.113.1", vec!["203.0.113.1"]),
            ("198.51.100.10", vec!["198.51.100.10", "198.51.100.200"]),
        ] {
            let addresses: Vec<String> = addresses.iter().map(|a| a.to_string()).collect();
            // One for each of the two services.
            expected.push((from.to_string(), addresses.clone()));
            expected.push((from.to_string(), addresses));
        }
        assert_eq!(said("0.0.0.0:4010"), expected);
        assert_eq!(said("192.0.2.10:4010"), expected[..2]);
    }

    #[test]
    fn an_answer_goes_to_the_asker_or_to_the_group_as_it_was_asked_for() {
        let to = |unicast: bool, port: u16| {
            let packet = questions(&[AUDIO_SERVICE], unicast);
            let asker = format!("192.0.2.50:{port}");
            say(
                &mut server("0.0.0.0:4010"),
                &packet,
                &asker,
                "192.0.2.10",
                0,
            )[0]
            .to
        };
        let group = SocketAddr::from((MDNS_GROUP_V4, MDNS_PORT));
        assert_eq!(to(false, MDNS_PORT), group);
        assert_eq!(to(true, MDNS_PORT).to_string(), "192.0.2.50:5353");
        // From another port, the asker is not one that hears the group.
        assert_eq!(to(false, 40000).to_string(), "192.0.2.50:40000");
    }

    #[test]
    fn a_packet_gets_one_answer_for_each_service_it_asks_for() {
        let mut server = server("0.0.0.0:4010");
        let mut count = |services: &[&str]| {
            let packet = questions(services, true);
            say(&mut server, &packet, "192.0.2.50:40000", "192.0.2.10", 0).len()
        };
        assert_eq!(count(&[AUDIO_SERVICE]), 1);
        assert_eq!(count(&[AUDIO_SERVICE; 240]), 1);
        let both = [[CONTROL_SERVICE; 100], [AUDIO_SERVICE; 100]].concat();
        assert_eq!(count(&both), 2);
        assert_eq!(count(&["_http._tcp.local."]), 0);
        assert_eq!(count(&[]), 0);
    }

    #[test]
    fn an_asker_is_answered_so_many_times_in_a_second() {
        let mut server = server("0.0.0.0:4010");
        let packet = questions(&[AUDIO_SERVICE], true);
        let mut answered = |asker: u8, now_ms: u64| {
            let asker = format!("192.0.2.{asker}:40000");
            say(&mut server, &packet, &asker, "192.0.2.10", now_ms).len() == 1
        };
        for i in 0..20 {
            assert_eq!(answered(50, i), i < ANSWERED_A_SECOND as u64, "{i}");
        }
        assert!(answered(51, 20), "another asker has a share of its own");
        assert!(!answered(50, 999));
        assert!(answered(50, 1_000), "a second after its first");
        // All askers together have a bound too.
        let within = (60..=250).filter(|asker| answered(*asker, 5_000)).count();
        assert_eq!(within, ALL_ANSWERED_A_SECOND);
        assert!(answered(250, 6_000));
    }

    #[test]
    fn a_network_hears_the_same_records_once_in_a_second() {
        let mut server = server("0.0.0.0:4010");
        let mut heard = |service: &str, asker: &str, here: &str, now_ms: u64| {
            let packet = questions(&[service], false);
            say(&mut server, &packet, asker, here, now_ms).len()
        };
        let (lan, wifi) = (
            ("192.0.2.50:5353", "192.0.2.10"),
            ("198.51.100.9:5353", "198.51.100.10"),
        );
        assert_eq!(heard(AUDIO_SERVICE, lan.0, lan.1, 0), 1);
        assert_eq!(heard(AUDIO_SERVICE, "192.0.2.51:5353", lan.1, 999), 0);
        assert_eq!(heard(CONTROL_SERVICE, lan.0, lan.1, 999), 1);
        assert_eq!(heard(AUDIO_SERVICE, wifi.0, wifi.1, 999), 1);
        assert_eq!(heard(AUDIO_SERVICE, lan.0, lan.1, 1_000), 1);
    }

    /// An advertiser over real sockets on this machine's loopback interface,
    /// on a group and a port of the test's own.
    fn on_loopback(listen: &str) -> Advertiser {
        let own = vec![Own {
            interface: "lo".to_string(),
            address: Ipv4Addr::LOCALHOST,
        }];
        let mut refused = None;
        for _ in 0..20 {
            // The port is one the kernel finds free for the group; the socket
            // on loopback wants the same one, which may be taken there.
            let group = Ipv4Addr::new(239, 255, 67, 62);
            let free = UdpSocket::bind((group, 0)).unwrap();
            let group = SocketAddrV4::new(group, free.local_addr().unwrap().port());
            drop(free);
            match Advertiser::open_on(group, server(listen).services, own.clone()) {
                Ok(advertiser) => return advertiser,
                Err(e) => refused = Some(e),
            }
        }
        panic!("no port was free twenty times over: {refused:?}")
    }

    #[test]
    fn over_real_sockets_an_asker_is_answered_from_the_groups_port() {
        let mut advertiser = on_loopback("127.0.0.1:4010");
        let group = advertiser.answers.group;
        let asker = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        asker
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        asker
            .send_to(&questions(&[AUDIO_SERVICE], true), group)
            .unwrap();
        // The question is on its way to the socket, or there already.
        let deadline = Instant::now() + Duration::from_secs(10);
        while advertiser.answer_pending() == 0 {
            assert!(Instant::now() < deadline, "the question was never heard");
        }
        let mut scratch = [0u8; MAX_DATAGRAM];
        let (read, from) = asker.recv_from(&mut scratch).unwrap();
        assert_eq!(
            from,
            SocketAddr::from((Ipv4Addr::LOCALHOST, group.port())),
            "RFC 6762 section 6: a response comes from the group's port"
        );
        let found = resolve(&scratch[..read], AUDIO_SERVICE).unwrap();
        assert_eq!(found[0].socket_address().unwrap(), "127.0.0.1:4010");
    }

    #[test]
    fn over_real_sockets_an_announcement_leaves_by_the_network_it_is_for() {
        // An address of none of this machine's networks is announced on all of
        // them; here that is loopback, which is not where multicast goes by
        // itself, and the group is joined there and nowhere else.
        let advertiser = on_loopback("192.0.2.77:4010");
        assert_eq!(advertiser.addresses(), [IpAddr::from([192, 0, 2, 77])]);
        assert_eq!(advertiser.announce(), 2);
        let heard = &advertiser.heard;
        heard
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut scratch = [0u8; MAX_DATAGRAM];
        let (read, from) = heard.recv_from(&mut scratch).unwrap();
        let port = advertiser.answers.group.port();
        assert_eq!(from, SocketAddr::from((Ipv4Addr::LOCALHOST, port)));
        let found = resolve(&scratch[..read], AUDIO_SERVICE).unwrap();
        assert_eq!(found[0].socket_address().unwrap(), "192.0.2.77:4010");
    }

    #[test]
    fn a_taken_port_is_refused_by_name() {
        let first = on_loopback("127.0.0.1:4010");
        let group = first.answers.group;
        let second = Advertiser::open_on(group, Vec::new(), first.links.own());
        let refused = second.err().expect("one program has the port").to_string();
        let expected = format!("binding UDP port {} for multicast DNS: ", group.port());
        assert!(refused.starts_with(&expected), "{refused}");
    }

    #[test]
    fn a_machine_with_no_network_is_told_so() {
        let group = SocketAddrV4::new(Ipv4Addr::new(239, 255, 67, 62), 0);
        let refused = Advertiser::open_on(group, Vec::new(), Vec::new());
        assert_eq!(
            refused.err().expect("nowhere to advertise").to_string(),
            "joining the multicast group 239.255.67.62: this machine has no address on any network"
        );
    }

    #[test]
    fn a_listen_address_is_read_as_the_listener_reads_it() {
        for (listen, expected) in [
            ("0.0.0.0:4010", "0.0.0.0"),
            ("192.0.2.40:4010", "192.0.2.40"),
            ("127.0.0.1:4010", "127.0.0.1"),
            ("[::]:4010", "::"),
            ("nothing that can be read", "0.0.0.0"),
        ] {
            assert_eq!(listen_address(listen).to_string(), expected, "{listen}");
        }
        assert!(listen_address("localhost:4010").is_loopback());
    }
}
