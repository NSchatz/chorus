//! The networks this machine is attached to, and a socket on each of them.
//!
//! A machine has one address per network (its LAN, a second LAN, a container
//! bridge), and each is of use on that network and maybe nowhere else. So what
//! is said to a multicast group is said on every network separately, and names
//! this machine as that network knows it: RFC 6762 section 6.2, a response
//! "MUST NOT include addresses that are not valid on that interface".
//!
//! `std` lists no interfaces and cannot choose the one a multicast datagram
//! leaves by. What it does offer is enough on Linux, with no `unsafe`:
//!
//! - a UDP socket *connected* to an address knows which of this machine's own
//!   addresses the route to it leaves from, and sends nothing to find out
//!   ([`towards`]);
//! - `/proc/net/route` lists the subnets this machine is attached to, so asking
//!   [`towards`] about each of them gives the address on each ([`own_addresses`]);
//! - a group is joined on the network that has the address it is given, and a
//!   socket *bound* to one of those addresses sends to a group by that network
//!   ([`Links`]). `ip(7)` does not say the second; the tests of [`crate::net`]
//!   hold it, over loopback.
//!
//! IPv4 only, like the rest of discovery.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};

/// The most networks one server speaks on. A machine with more own addresses
/// than this keeps the first: see [`own_addresses`] for the order.
const MAX_LINKS: usize = 64;

/// One of this machine's own addresses, and the interface it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Own {
    /// The interface's name.
    pub interface: String,
    /// The address.
    pub address: Ipv4Addr,
}

/// This machine's own address on the way to `peer`: the one the route to it
/// leaves from. `None` when there is no route.
pub fn towards(peer: Ipv4Addr) -> Option<Ipv4Addr> {
    let probe = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // Any port will do, since nothing is sent.
    probe.connect((peer, 9)).ok()?;
    match probe.local_addr().ok()?.ip() {
        IpAddr::V4(own) => Some(own),
        IpAddr::V6(_) => None,
    }
}

/// This machine's address on every network it is attached to, now.
///
/// Never a loopback address: that one is no network's. The address multicast
/// leaves from when nobody chooses (the default route's) comes first, and
/// self-assigned ones (169.254.0.0/16) last, because a resolver that takes one
/// address takes the first.
pub fn own_addresses() -> Vec<Own> {
    let table = std::fs::read_to_string("/proc/net/route").unwrap_or_default();
    addresses_of(&table, &towards)
}

/// [`own_addresses`] over a routing table as `/proc/net/route` prints it, with
/// `towards` answering for the routes in it.
fn addresses_of(table: &str, towards: &dyn Fn(Ipv4Addr) -> Option<Ipv4Addr>) -> Vec<Own> {
    let mut own: Vec<Own> = Vec::new();
    let mut found = |interface: &str, address: Option<Ipv4Addr>| {
        let Some(address) = address.filter(|a| !a.is_loopback()) else {
            return;
        };
        if !own.iter().any(|o| o.address == address) {
            own.push(Own {
                interface: interface.to_string(),
                address,
            });
        }
    };
    for line in table.lines().skip(1) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 8 || f[0] == "lo" {
            continue;
        }
        // The file prints an address as the number its four octets make in the
        // host's own byte order.
        let bits =
            |s: &str| u32::from_str_radix(s, 16).map(|n| u32::from_be_bytes(n.to_ne_bytes()));
        let (Ok(subnet), Ok(gateway), Ok(mask)) = (bits(f[1]), bits(f[2]), bits(f[7])) else {
            continue;
        };
        // A route through a gateway is to no network of this machine's own.
        if gateway != 0 || mask == 0 {
            continue;
        }
        // Any host of the subnet will do as the peer to ask about: its first,
        // or in a subnet of one or two addresses, which are all hosts, itself.
        let host = subnet | u32::from(!mask > 1);
        found(f[0], towards(Ipv4Addr::from(host)));
    }
    // The default route's interface has a subnet in the table too, as a rule;
    // where it has not, or there is no table to read, it is still a network.
    let default = towards(crate::dnssd::MDNS_GROUP_V4);
    found("default", default);
    own.sort_by_key(|o| (o.address.is_link_local(), Some(o.address) != default));
    own.truncate(MAX_LINKS);
    own
}

/// A socket on each network, to speak to one multicast group with.
///
/// Each is bound to this machine's address there, so what it sends leaves by
/// that network with that address as its source, and each holds the group's
/// membership there. Each is connected to the group, so it only sends: a
/// connected socket receives from the address it is connected to and no other
/// (`connect(2)`), nothing ever comes *from* a group, and it can still send
/// elsewhere (`udp(7)`). Hearing the group is for one more socket, bound to the
/// group's port: by default Linux gives it what any socket of the machine
/// joined for (`IP_MULTICAST_ALL(2const)`).
pub struct Links {
    group: SocketAddrV4,
    port: u16,
    ttl: u32,
    open: Vec<(Own, UdpSocket)>,
}

impl Links {
    /// None yet. `port` is the source port of everything sent, and 0 leaves
    /// it to the kernel.
    pub fn new(group: SocketAddrV4, port: u16, ttl: u32) -> Links {
        Links {
            group,
            port,
            ttl,
            open: Vec::new(),
        }
    }

    /// Have a socket for each of `own` and for no other. An address that could
    /// have none is left out and the first reason returned; the others work.
    pub fn follow(&mut self, own: Vec<Own>) -> io::Result<()> {
        // Closed first: a new one may want the port an old one holds.
        self.open.retain(|(had, _)| own.contains(had));
        let mut refused = Ok(());
        for one in own {
            if self.open.iter().any(|(had, _)| *had == one) {
                continue;
            }
            match self.link(one.address) {
                Ok(socket) => self.open.push((one, socket)),
                Err(e) => refused = refused.and(Err(e)),
            }
        }
        refused
    }

    fn link(&self, address: Ipv4Addr) -> io::Result<UdpSocket> {
        let socket = UdpSocket::bind((address, self.port))?;
        socket.join_multicast_v4(self.group.ip(), &address)?;
        socket.set_multicast_ttl_v4(self.ttl)?;
        socket.connect(self.group)?;
        // What cannot be sent now is dropped, as the network would.
        socket.set_nonblocking(true)?;
        Ok(socket)
    }

    /// This machine's addresses that have a socket.
    pub fn own(&self) -> Vec<Own> {
        self.open.iter().map(|(own, _)| own.clone()).collect()
    }

    /// Send `bytes` to `to` through the network `own` is this machine's address
    /// on. Whether it was sent.
    pub fn send(&self, own: Ipv4Addr, to: SocketAddr, bytes: &[u8]) -> bool {
        self.open
            .iter()
            .find(|(has, _)| has.address == own)
            .is_some_and(|(_, socket)| socket.send_to(bytes, to).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str =
        "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\n";

    /// `/proc/net/route` with a line for each `(interface, subnet, gateway)`.
    fn table(routes: &[(&str, &str, &str)]) -> String {
        let hex = |bits: u32| format!("{:08X}", u32::from_ne_bytes(bits.to_be_bytes()));
        let mut out = HEAD.to_string();
        for (interface, subnet, gateway) in routes {
            let (subnet, mask) = cidr(subnet);
            out.push_str(&format!(
                "{interface}\t{}\t{}\t0001\t0\t0\t0\t{}\t0\t0\t0\n",
                hex(subnet),
                hex(gateway.parse::<Ipv4Addr>().unwrap().into()),
                hex(mask),
            ));
        }
        out
    }

    fn cidr(text: &str) -> (u32, u32) {
        let (subnet, prefix) = text.split_once('/').unwrap();
        let mask = u32::MAX.checked_shl(32 - prefix.parse::<u32>().unwrap());
        (
            subnet.parse::<Ipv4Addr>().unwrap().into(),
            mask.unwrap_or(0),
        )
    }

    const NONE: &str = "0.0.0.0";

    fn own(interface: &str, address: &str) -> Own {
        Own {
            interface: interface.to_string(),
            address: address.parse().unwrap(),
        }
    }

    /// A machine whose routes to these subnets leave from these addresses, and
    /// everything else, multicast too, from the last.
    fn towards_by(routes: &'static [(&str, &str)]) -> impl Fn(Ipv4Addr) -> Option<Ipv4Addr> {
        move |peer| {
            let route = routes.iter().find(|(subnet, _)| {
                let (subnet, mask) = cidr(subnet);
                u32::from(peer) & mask == subnet
            });
            route.map(|(_, own)| own.parse().unwrap())
        }
    }

    #[test]
    fn a_machine_has_its_own_address_on_every_network_it_is_attached_to() {
        let cases = [
            (
                "one LAN",
                table(&[
                    ("eth0", "0.0.0.0/0", "192.0.2.1"),
                    ("eth0", "192.0.2.0/24", NONE),
                ]),
                vec![own("eth0", "192.0.2.10")],
            ),
            (
                "two LANs and two container bridges: the default route's LAN first",
                table(&[
                    ("eth0", "0.0.0.0/0", "192.0.2.1"),
                    ("docker0", "203.0.113.0/25", NONE),
                    ("br-1", "203.0.113.128/25", NONE),
                    ("eth0", "192.0.2.0/24", NONE),
                    ("wlan0", "198.51.100.0/24", NONE),
                ]),
                vec![
                    own("eth0", "192.0.2.10"),
                    own("docker0", "203.0.113.1"),
                    own("br-1", "203.0.113.129"),
                    own("wlan0", "198.51.100.10"),
                ],
            ),
            (
                "a cable and Wi-Fi on one LAN: the address its routes leave from",
                table(&[
                    ("eth0", "192.0.2.0/24", NONE),
                    ("wlan0", "192.0.2.0/24", NONE),
                ]),
                vec![own("eth0", "192.0.2.10")],
            ),
            (
                "a self-assigned address after a real one",
                table(&[
                    ("eth0", "169.254.0.0/16", NONE),
                    ("eth0", "192.0.2.0/24", NONE),
                ]),
                vec![own("eth0", "192.0.2.10"), own("eth0", "169.254.7.7")],
            ),
            (
                "a subnet behind a gateway, loopback and nonsense: no networks",
                table(&[
                    ("eth0", "198.51.100.0/24", "192.0.2.1"),
                    ("lo", "127.0.0.0/8", NONE),
                    ("eth0", "192.0.2.0/24", NONE),
                ]) + "eth1\tzz\t00000000\t0001\t0\t0\t0\t00FFFFFF\t0\t0\t0\neth1\t0\n",
                vec![own("eth0", "192.0.2.10")],
            ),
            (
                "no table to read: the network multicast leaves by",
                String::new(),
                vec![own("default", "192.0.2.10")],
            ),
        ];
        let towards = towards_by(&[
            ("127.0.0.0/8", "127.0.0.1"),
            ("169.254.0.0/16", "169.254.7.7"),
            ("198.51.100.0/24", "198.51.100.10"),
            ("203.0.113.0/25", "203.0.113.1"),
            ("203.0.113.128/25", "203.0.113.129"),
            ("0.0.0.0/0", "192.0.2.10"),
        ]);
        for (name, table, expected) in cases {
            assert_eq!(addresses_of(&table, &towards), expected, "{name}");
        }
    }

    #[test]
    fn a_machine_with_no_network_has_no_address_to_give() {
        assert_eq!(addresses_of(HEAD, &|_| None), []);
        // Multicast routed to loopback, as an offline machine may have it.
        assert_eq!(addresses_of(HEAD, &|_| Some(Ipv4Addr::LOCALHOST)), []);
    }

    #[test]
    fn the_peer_a_subnet_is_asked_about_is_one_of_its_hosts() {
        let table = table(&[
            ("eth0", "192.0.2.64/26", NONE),
            ("ppp0", "198.51.100.6/31", NONE),
            ("wg0", "203.0.113.9/32", NONE),
        ]);
        let asked = std::cell::RefCell::new(Vec::new());
        addresses_of(&table, &|peer| {
            asked.borrow_mut().push(peer.to_string());
            None
        });
        // Not a subnet's own address, which a kernel before 5.14 takes for a
        // broadcast one (`ip(7)`), but where a subnet is all hosts.
        assert_eq!(
            asked.borrow()[..3],
            ["192.0.2.65", "198.51.100.6", "203.0.113.9"]
        );
    }
}
