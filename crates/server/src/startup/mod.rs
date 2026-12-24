//! How the server starts, one phase after another, as library code: each phase
//! returns what it made or, if it can refuse, the [`Refused`] that ends the
//! start. A phase never prints its refusal and never exits; `main` does
//! both, in one place.
//!
//! What each exit code means to the script that grades it is in the binary's
//! own documentation (`crates/server/src/main.rs`).

pub mod bind;
pub mod media;
pub mod relay;
pub mod settings;
pub mod threads;

/// The configuration was refused.
pub const EXIT_CONFIG: u8 = 2;
/// The host contract was refused.
pub const EXIT_CONTRACT: u8 = 3;
/// The socket could not be bound, the client connection failed, or a listener
/// is gone for good while the server runs (`crate::listening`).
pub const EXIT_TRANSPORT: u8 = 4;
/// The PCM source failed.
pub const EXIT_SOURCE: u8 = 5;
/// A thread runs under a real-time policy that was not reported.
pub const EXIT_UNDECLARED_THREAD: u8 = 6;
/// The inventory of this process's own threads is not complete.
pub const EXIT_INCOMPLETE_INVENTORY: u8 = 7;
/// The control channel, or the zone state it serves, was refused.
pub const EXIT_CONTROL: u8 = 8;
/// This server could not advertise itself.
pub const EXIT_ADVERTISE: u8 = 9;
/// The UPnP AV media renderers could not open their sockets.
pub const EXIT_UPNP: u8 = 10;
/// The Soloist receiver directory could not be read.
pub const EXIT_SOLOIST: u8 = 11;

/// A start refused: what is printed, and the code the process exits with.
///
/// Both texts are printed, so neither may hold a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// What was refused: the explanation's first half.
    pub what: &'static str,
    /// Why, for an operator: the explanation's second half.
    pub detail: String,
    /// The whole `chorus-server: stopped reason=...` line for standard
    /// output, printed after the explanation. Some refusals have none.
    pub stopped: Option<String>,
    /// The exit code, one of the `EXIT_` constants.
    pub code: u8,
}

impl Refused {
    /// A refusal with no `stopped` line.
    pub fn new(code: u8, what: &'static str, detail: impl Into<String>) -> Refused {
        Refused {
            what,
            detail: detail.into(),
            stopped: None,
            code,
        }
    }

    /// The same refusal, with its `stopped` line.
    pub fn stopped(mut self, line: impl Into<String>) -> Refused {
        self.stopped = Some(line.into());
        self
    }
}

/// The port out of a `host:port`, for the SRV record that advertises it.
///
/// A listen address with no port in it cannot be advertised, and zero is what
/// says so: an SRV record naming port 0 is one nothing can connect to, which is
/// the honest answer where the port is unknown.
pub fn port_of(address: &str) -> u16 {
    address
        .rsplit_once(':')
        .and_then(|(_, port)| port.parse().ok())
        .unwrap_or(0)
}
