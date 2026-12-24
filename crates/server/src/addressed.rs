//! Whom a request is addressed to.
//!
//! The control listener and the UPnP one answer only a request whose `Host`
//! names this server by something that can be its own: an IP address, a name
//! only the network it stands on can answer for, the public name of a reverse
//! proxy in front of it, or a name its owner listed (`--control-host`). The
//! reasons, and what this refuses that it need not, are ADR 0330.

use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::{Mutex, PoisonError};

/// The suffixes public DNS has no names under, so whoever answered for a name
/// that ends in one is on this network. ADR 0330 has the source of each, and
/// why others (`fritz.box`, `ts.net`, `corp`) are not here.
const LOCAL_SUFFIXES: [&str; 8] = [
    "local",
    "localhost",
    "test",
    "home.arpa",
    "internal",
    "lan",
    "home",
    "localdomain",
];

/// The longest a host name and one of its labels may be (RFC 1035 2.3.4).
const MAX_NAME: usize = 253;
const MAX_LABEL: usize = 63;

/// How many refused names get a log line each. Whoever sends the requests
/// chooses the names, so the memory of them is bounded; past it one line says
/// that no further name gets one.
const NAMES_LOGGED: usize = 32;

/// What the `Host` of a request says the request was sent to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Addressed {
    /// This server: by an IP address, by a name only this network can answer
    /// for, or by nothing at all, which a browser never does.
    Here,
    /// A name public DNS can serve, lower-case and without its final dot, and
    /// the port, if one was given.
    PublicName(String, Option<u16>),
    /// Not a name or an address with an optional port.
    Unreadable,
}

impl Addressed {
    /// Read a `Host` value, or its absence.
    pub(crate) fn read(host: Option<&str>) -> Addressed {
        let host = host.unwrap_or("");
        if host.is_empty() {
            return Addressed::Here;
        }
        let (name, port) = match host.rsplit_once(':') {
            // The colons of an IPv6 address are inside its brackets.
            Some((name, port)) if !port.ends_with(']') => (name, port),
            _ => (host, ""),
        };
        let port = match port {
            "" => None,
            digits if digits.bytes().all(|b| b.is_ascii_digit()) => match digits.parse() {
                Ok(port) => Some(port),
                Err(_) => return Addressed::Unreadable,
            },
            _ => return Addressed::Unreadable,
        };
        let name = name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase();
        if is_address(&name) {
            Addressed::Here
        } else if !is_name(&name) {
            Addressed::Unreadable
        } else if is_local(&name) {
            Addressed::Here
        } else {
            Addressed::PublicName(name, port)
        }
    }
}

fn is_address(name: &str) -> bool {
    match name.strip_prefix('[').and_then(|n| n.strip_suffix(']')) {
        // A link-local address may carry its zone after a `%`.
        Some(v6) => v6
            .split('%')
            .next()
            .is_some_and(|address| address.parse::<Ipv6Addr>().is_ok()),
        None => name.parse::<Ipv4Addr>().is_ok(),
    }
}

/// Letters, digits and hyphens, and the underscore container names have.
fn is_name(name: &str) -> bool {
    name.len() <= MAX_NAME
        && name.split('.').all(|label| {
            (1..=MAX_LABEL).contains(&label.len())
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

/// Whether only this network can have answered for `name`: it is one label (a
/// container, a machine, `localhost`), where public DNS has a host only for a
/// few registries themselves, or it ends in one of [`LOCAL_SUFFIXES`].
fn is_local(name: &str) -> bool {
    !name.contains('.')
        || LOCAL_SUFFIXES.iter().any(|suffix| {
            name.strip_suffix(suffix)
                .is_some_and(|before| before.ends_with('.'))
        })
}

/// A `--control-host` value as the rule compares it: lower-case, without a
/// final dot. `Err` says what is wrong with it.
pub(crate) fn listed_name(value: &str) -> Result<String, String> {
    let name = value
        .strip_suffix('.')
        .unwrap_or(value)
        .to_ascii_lowercase();
    if is_name(&name) {
        Ok(name)
    } else {
        Err(format!(
            "'{}' is not a host name; it is the name alone, without a scheme, a port or a \
             wildcard, for example --control-host chorus.example.com",
            value
        ))
    }
}

/// Whether a request for a public name came by way of a reverse proxy, and not
/// straight to this listener.
///
/// A client leaves the port it dialled out of `Host` only when it is its
/// scheme's own. So one that dialled this listener names this listener's port,
/// or the one a container maps to it. A proxy's client dialled the proxy: on
/// port 80 or 443, which leaves no port, or on any port over `https`, which
/// this listener does not speak and a browser's request shows (`over_https`).
/// `X-Forwarded-*` is not looked at: any client can set it.
fn through_a_proxy(port: Option<u16>, over_https: bool, own_port: u16) -> bool {
    let dialled = port.unwrap_or(if over_https { 443 } else { 80 });
    dialled != own_port && (over_https || dialled == 80)
}

/// Why a request to the control plane is not answered.
#[derive(Debug)]
pub(crate) struct Refusal {
    /// The status line's code and reason.
    pub(crate) status: &'static str,
    /// What is wrong and what to do about it, for a person.
    pub(crate) detail: String,
    /// The line for the log, the first time a name is refused.
    pub(crate) log: Option<String>,
}

/// The names the control plane answers to beyond the ones that need no list.
#[derive(Default)]
pub(crate) struct ControlHosts {
    listed: Vec<String>,
    logged: Logged,
}

impl ControlHosts {
    /// The names `--control-host` gave, as [`listed_name`] returns them.
    pub(crate) fn new(listed: Vec<String>) -> ControlHosts {
        ControlHosts {
            listed,
            logged: Logged::default(),
        }
    }

    /// Why a request for `host` is refused, or `None` when it may go on to its
    /// route. `own_port` is the port of this listener it arrived on.
    pub(crate) fn refusal(
        &self,
        host: Option<&str>,
        over_https: bool,
        own_port: u16,
    ) -> Option<Refusal> {
        let (name, port) = match Addressed::read(host) {
            Addressed::Here => return None,
            Addressed::PublicName(name, port) => (name, port),
            Addressed::Unreadable => {
                return Some(Refusal {
                    status: "400 Bad Request",
                    detail: "the Host of this request is not a name or an address with an \
                             optional port"
                        .to_string(),
                    log: None,
                })
            }
        };
        if self.listed.contains(&name) || through_a_proxy(port, over_https, own_port) {
            return None;
        }
        Some(Refusal {
            status: "421 Misdirected Request",
            detail: format!(
                "this chorus server does not answer to the name {name}: open it by its IP \
                 address or its .local name, or start it with --control-host {name}"
            ),
            log: self.logged.line("control", &name),
        })
    }
}

/// The refused names that have had their log line.
#[derive(Default)]
pub(crate) struct Logged(Mutex<Vec<String>>);

impl Logged {
    /// The line that says `listener` refused a request for `name`, or `None`
    /// when that has been said.
    pub(crate) fn line(&self, listener: &str, name: &str) -> Option<String> {
        let mut names = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if names.len() > NAMES_LOGGED || names.iter().any(|known| known == name) {
            return None;
        }
        names.push(name.to_string());
        Some(if names.len() > NAMES_LOGGED {
            format!(
                "{listener} requests refused for {NAMES_LOGGED} names and more; no further name \
                 gets a line"
            )
        } else {
            format!("{listener} request refused name={name} reason=not-a-name-of-this-server")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OWN: u16 = 4020;

    /// The first three characters of the status a request for `host` is
    /// refused with, or `answered`.
    fn verdict(rule: &ControlHosts, host: Option<&str>, over_https: bool, own: u16) -> String {
        rule.refusal(host, over_https, own)
            .map_or("answered".to_string(), |r| r.status[..3].to_string())
    }

    #[test]
    fn an_address_a_local_name_and_no_host_are_answered_on_any_port() {
        let rule = ControlHosts::default();
        let mut hosts = vec![
            // Addresses, written as clients write them.
            "192.0.2.10",
            "192.0.2.10.",
            "[2001:db8::10]",
            "[2001:DB8::10]",
            "[::1]",
            "[::ffff:192.0.2.10]",
            "[fe80::1%eth0]",
            "[fe80::1%25eth0]",
            // One label: a machine, a container, what the endpoints send.
            "localhost",
            "LocalHost",
            "chorus",
            "chorus.",
            "chorus_server-1",
            // Names only this network answers for.
            "chorus.local",
            "Chorus.LOCAL",
            "chorus.local.",
            "living.room.chorus.local",
        ]
        .into_iter()
        .map(str::to_string)
        .collect::<Vec<_>>();
        hosts.extend(LOCAL_SUFFIXES.iter().map(|s| format!("chorus.{s}")));
        for host in hosts {
            for port in ["", ":", ":80", ":443", ":4020", ":04020", ":8080", ":65535"] {
                let host = format!("{host}{port}");
                assert_eq!(
                    verdict(&rule, Some(&host), false, OWN),
                    "answered",
                    "{host}"
                );
            }
        }
        assert_eq!(verdict(&rule, None, false, OWN), "answered");
        assert_eq!(verdict(&rule, Some(""), false, OWN), "answered");
    }

    #[test]
    fn a_public_name_is_answered_through_a_proxy_and_not_on_this_listeners_port() {
        let rule = ControlHosts::default();
        for (host, over_https, own, expected) in [
            // A proxy on 80 or 443: no port, whatever the client is.
            ("chorus.example.com", false, OWN, "answered"),
            ("chorus.example.com", true, OWN, "answered"),
            ("chorus.example.com:80", false, OWN, "answered"),
            // A proxy that speaks https on a port of its own, to a browser.
            ("chorus.example.com:8443", true, OWN, "answered"),
            // This listener's port, however it is written.
            ("chorus.example.com:4020", false, OWN, "421"),
            ("CHORUS.Example.com.:4020", false, OWN, "421"),
            ("chorus.example.com:04020", false, OWN, "421"),
            ("chorus.example.com:4020", true, OWN, "421"),
            // A port nothing shows to be a proxy's: it can be a container's.
            ("chorus.example.com:8080", false, OWN, "421"),
            ("chorus.example.com:443", false, OWN, "421"),
            // A listener on a scheme's own port is what "no port" then names.
            ("chorus.example.com", false, 80, "421"),
            ("chorus.example.com:80", false, 80, "421"),
            ("chorus.example.com", true, 443, "421"),
            ("chorus.example.com", true, 80, "answered"),
            // Not a local name for holding one, or for ending like one.
            ("local.example.com:4020", false, OWN, "421"),
            ("chorus.local.example.com:4020", false, OWN, "421"),
            ("chorus.notlocal:4020", false, OWN, "421"),
            ("home.arpa:4020", false, OWN, "421"),
            ("chorus.arpa:4020", false, OWN, "421"),
            ("192.0.2.10.example.com:4020", false, OWN, "421"),
            ("192.0.2:4020", false, OWN, "421"),
            ("chorus.fritz.box:4020", false, OWN, "421"),
        ] {
            assert_eq!(
                verdict(&rule, Some(host), over_https, own),
                expected,
                "{host} over_https={over_https} own={own}"
            );
        }
    }

    #[test]
    fn a_host_that_is_none_is_a_bad_request() {
        let rule = ControlHosts::default();
        let long_label = format!("{}.local", "a".repeat(MAX_LABEL + 1));
        let long_name = format!("{}local", "a.".repeat(MAX_NAME / 2));
        for host in [
            "chorus.local:port",
            "chorus.local:65536",
            "chorus.local:-1",
            "chorus.local:+80",
            "chorus.local:4020:4020",
            "::1",
            "[::1",
            "[::1]4020",
            "[::1]x:4020",
            "[chorus]:4020",
            "[]",
            ":4020",
            ".",
            ".local",
            "chorus..local",
            "chorus.local..",
            "chorus local",
            "chorus.local/",
            "http://chorus.local",
            "someone@chorus.local",
            "chorus.local, chorus.local",
            "*.local",
            "%63horus.local",
            "ch\u{f6}rus.local",
            &long_label,
            &long_name,
        ] {
            for over_https in [false, true] {
                assert_eq!(
                    verdict(&rule, Some(host), over_https, OWN),
                    "400",
                    "{host:?}"
                );
            }
        }
    }

    #[test]
    fn a_listed_name_is_answered_on_any_port_and_no_other_is() {
        let rule = ControlHosts::new(vec![listed_name("Chorus.Example.com.").unwrap()]);
        for host in [
            "chorus.example.com:4020",
            "CHORUS.example.com.:4020",
            "chorus.example.com:8080",
            "chorus.example.com",
        ] {
            assert_eq!(verdict(&rule, Some(host), false, OWN), "answered", "{host}");
        }
        for host in ["example.com:4020", "x.chorus.example.com:4020"] {
            assert_eq!(verdict(&rule, Some(host), false, OWN), "421", "{host}");
        }
        for value in [
            "",
            "http://chorus.example.com",
            "chorus.example.com:4020",
            "*.example.com",
            "chorus.example.com,other.example.com",
        ] {
            assert!(listed_name(value).is_err(), "{value:?}");
        }
    }

    #[test]
    fn a_refusal_says_what_to_do_and_is_logged_once_a_name_for_a_bounded_number() {
        let rule = ControlHosts::default();
        let ask = |host: &str| rule.refusal(Some(host), false, OWN).unwrap();
        let first = ask("Chorus.example.com:4020");
        assert!(
            first.detail.contains("--control-host chorus.example.com"),
            "{}",
            first.detail
        );
        assert_eq!(
            first.log.as_deref(),
            Some(
                "control request refused name=chorus.example.com reason=not-a-name-of-this-server"
            )
        );
        // The same name again, on another port too, has had its line.
        for host in ["chorus.example.com:4020", "chorus.example.com:8080"] {
            assert_eq!(ask(host).log, None, "{host}");
        }
        for n in 1..NAMES_LOGGED {
            assert!(ask(&format!("n{n}.example.com:4020")).log.is_some(), "{n}");
        }
        let last = ask("one-more.example.com:4020").log.expect("one last line");
        assert!(last.contains("no further name gets a line"), "{last}");
        assert_eq!(ask("and-another.example.com:4020").log, None);
        assert_eq!(rule.logged.0.lock().unwrap().len(), NAMES_LOGGED + 1);
    }
}
