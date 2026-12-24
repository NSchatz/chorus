//! What a server run is configured with.
//!
//! Everything the server needs to know is here, and nothing is guessed. In
//! particular a stream format is refused at start, by name, rather than being
//! interpreted under an assumption: bytes read under the wrong format still
//! produce sound, which is exactly what makes guessing dangerous.

use std::fmt;

use chorus_audio::UnsupportedFormat;
use chorus_control::rooms::{CivilTime, ClockTime, DAY_NAMES};
use chorus_control::transport::{Transport, DEFAULT_TRANSPORT};
use chorus_hostctl::LARGEST_CPU_TIME_BOUND_US;
use chorus_protocol::MAX_SAMPLE_RATE_HZ;

/// The most stream slots one server serves. ASSUMED: a large house's rooms
/// with room to spare (a slot costs one broadcast per chunk on the audio
/// thread, never a thread); not a measured bound.
pub const MAX_SLOTS: usize = 32;

/// How a server run is configured.
#[derive(Debug, Clone, PartialEq)]
pub struct ServerConfig {
    /// Address to listen on.
    pub listen: String,
    /// Where the PCM comes from: a file path, `fifo:<path>` (or a path that is
    /// a named pipe) for a pipe held open across writers, `tone` for a
    /// generated 440 Hz tone, `silence`, or `chirp` for the measurement rig's
    /// chirp. A room that nothing plays in hears it.
    pub source: String,
    /// Where the rig's declared values are read from for `--source chirp`:
    /// the band, the period and the amplitude ceiling.
    pub measure_config: String,
    /// The chirp amplitude, in full-scale units, or `None` for the ceiling
    /// `measure_config` declares. Above the ceiling is refused at start.
    pub chirp_amplitude: Option<f64>,
    /// Frames per second.
    pub sample_rate_hz: u32,
    /// Channels per frame.
    pub channels: u32,
    /// Sample layout, by protocol name.
    pub sample_format: String,
    /// Chunk duration, microseconds.
    pub chunk_us: u64,
    /// How much faster than real time chunks are emitted, in parts per
    /// million. Zero is the ordinary case; the overflow verification sets it
    /// deliberately so that a client's buffer climbs to its ceiling inside a
    /// bounded run.
    pub rate_skew_ppm: u64,
    /// Length of a generated tone or chirp, milliseconds. Zero means endless.
    pub tone_ms: u64,
    /// Real-time priority to ask for, clamped to the granted ceiling.
    pub rt_priority: u32,
    /// CPU-time bound applied to every real-time thread, microseconds.
    pub rttime_us: u64,
    /// Start without a real-time policy when the host grants none.
    pub allow_non_realtime: bool,
    /// Whether to attempt to lock audio-path memory.
    pub lock_memory: bool,
    /// How much locked memory the server wants, bytes.
    pub memlock_wanted_bytes: u64,
    /// Start unlocked when the host denies locking.
    pub allow_unlocked_memory: bool,
    /// Serve one client and exit, rather than serving one client after
    /// another.
    pub once: bool,
    /// How many clients may be attached at once.
    ///
    /// A ceiling rather than a target. Two threads exist for each of these
    /// from the moment the process starts, so this number is also what fixes
    /// the process's thread population: a client is served by a thread that
    /// already existed when the scheduling report was taken, or it is refused.
    pub max_clients: usize,
    /// Where the control channel listens, or `None` for a server with no
    /// control plane at all.
    ///
    /// Opt-in rather than defaulted, and
    /// `docs/decisions/0016-the-control-catalog.md` records why: a fixed
    /// default port would be bound by several of this repository's own
    /// verification runs at once, and `deploy/` is not this phase's to change.
    pub control_listen: Option<String>,
    /// How many control connections may be served at once.
    ///
    /// A ceiling, and the same argument `max_clients` makes: one thread exists
    /// for each of these from the moment the process starts, so this number is
    /// part of what fixes the thread population.
    pub control_workers: usize,
    /// Where the zone state is persisted, or `None` for a run that keeps
    /// nothing across a restart.
    pub state_file: Option<String>,
    /// The zones this server has, in the order they were configured.
    ///
    /// Read only when there is no persisted state to load; see
    /// `docs/decisions/0018-the-persisted-zone-state.md`.
    pub zones: Vec<String>,
    /// The transport each zone was declared with, in the same order.
    ///
    /// From `--zone <id>=<transport>`. A zone declared with no transport is
    /// wired, which is `chorus_control::transport::DEFAULT_TRANSPORT` and is
    /// recorded here explicitly so that no zone's tier is implicit: a reader of
    /// this list never has to know the default to know what a zone is.
    ///
    /// The transport is NOT part of the persisted state and NOT part of the
    /// control catalog. It is declared where the set of zones is declared,
    /// because `docs/control-plane.md` says that set is configured and not
    /// commanded, and which wire a room is on is the same kind of fact.
    pub zone_transports: Vec<(String, Transport)>,
    /// Where each group's audio stream is served, as `group=address`.
    pub group_audio: Vec<(String, String)>,
    /// Whether to advertise this server by multicast DNS.
    pub advertise: bool,
    /// The DNS-SD instance label this server advertises under.
    pub instance: String,
    /// Where the server's long-term key (`server.key`) and its adopted
    /// endpoints (`adopted-endpoints`) live. `None` uses the directory of
    /// `state_file`; with neither, the server refuses to start unless
    /// `ephemeral_identity` is set.
    pub identity_dir: Option<String>,
    /// (goal 14) Where firmware images are staged (`<name>.bin` and
    /// `<name>.manifest`; `crate::firmware`). `None`: nothing is staged and
    /// nothing can be installed. Needs the control plane, whose
    /// `firmware_install` is the only thing that starts a transfer.
    pub firmware_dir: Option<String>,
    /// The id this server presents in the protocol v2 handshake.
    pub server_id: String,
    /// Use a key made for this process alone and keep adoptions in memory:
    /// for tests and throwaway runs, never for a house.
    pub ephemeral_identity: bool,
    /// Stream slots (goal 11): how many groups' streams this one process
    /// cuts at once on its one audio thread, each session routed to its
    /// group's inside its own session. `0` is the one-stream shape every run
    /// before goal 11 had, byte for byte. Needs the control plane (the room
    /// model is what routes), and is not combined with `--group-audio`.
    pub slots: usize,
    /// How many `GET /api/events` streams the event writer holds at once.
    pub event_streams: usize,
    /// Hold the schedule's civil clock at this weekday and time for the run
    /// (`--civil-time mon-23:30`), which decides the quiet hours and when an
    /// alarm rings. For tests and a server with no time source. `None` runs
    /// the civil clock from the host's wall clock (or `--civil-time-from`).
    pub civil_time: Option<CivilTime>,
    /// The time zone file the schedule keeps civil time in (`--tz <path>`, a
    /// TZif file). `None`: `$TZ`, then `/etc/localtime`, else UTC, decided at
    /// start (`crate::startup::bind`).
    pub tz: Option<String>,
    /// Run the civil clock from this UTC instant, seconds since the epoch,
    /// plus the schedule time elapsed since start (`--civil-time-from
    /// 2026-10-05T06:59:50Z`). For tests: alarms ring at a civil time the
    /// test chose, on whatever day the test runs.
    pub civil_time_from: Option<i64>,
    /// Run the schedule's durations this many times faster (ramps, fades,
    /// holds, sleep timers, and the civil clock `--civil-time-from` runs).
    /// For tests only; the audio thread's pace is never scaled. 1 is real
    /// time.
    pub schedule_time_scale: u32,
    /// (goal 13) The TV relay's UDP port (`crate::tvrelay`), bound on the
    /// audio listener's address. `None`: the audio port plus one (ASSUMED),
    /// so an ephemeral audio port (`--listen <addr>:0`, the tests') gives an
    /// ephemeral UDP port too; `Some(0)` asks for an ephemeral one.
    pub low_latency_port: Option<u16>,
    /// (goal 13) `L_tv`, the TV relay's stamp lead before the room's A/V trim,
    /// in ns; `None` is `chorus_protocol::v2::lowlat::DEFAULTS.l_tv_ns`. A
    /// value outside the plan's range or below its floor is refused.
    pub tv_latency_ns: Option<u64>,
    /// (goal 13) For tests only (`--test-tv-latency-ms`): `tv_latency_ns`
    /// may leave the plan's 10..40 ms range (up to the offer's 5 s), still
    /// never below the floor. A shared, loaded test host does not keep a
    /// 20 ms deadline; the end-to-end tests grade stamps, maps and counts,
    /// which this does not change.
    pub tv_latency_test: bool,
    /// (goal 13) The low-latency streams' FEC: data chunks per parity (0 for
    /// none, the tests' negative control) and the interleave depth.
    pub fec_k: u8,
    /// See [`ServerConfig::fec_k`].
    pub fec_depth: u8,
    /// (goal 13) For tests only: drop this many datagrams per million, drawn
    /// from a generator seeded with the second value, on BOTH UDP legs (each
    /// datagram the relay receives from a hub and each it sends to a player).
    /// Never set in a deployment; the flag says so in its name's
    /// documentation and in `docs/control-plane.md`.
    pub udp_loss: Option<(u32, u64)>,
    /// (goal 15) The MQTT publisher's flags (`crate::mqtt`, `docs/mqtt.md`).
    /// Off unless `--mqtt-broker` is given.
    pub mqtt: MqttFlags,
    /// (goal 16) Network media players (`--players <N>`): N player ports and
    /// N `player-<i>` threads, created at start (`crate::player`). `0`, the
    /// default, creates neither. Needs `--slots` of at least 1, because a
    /// player is heard only as a stream slot's input.
    pub players: usize,
    /// (goal 16) `--media-allow-loopback`: the players' fetch policy lets a
    /// media URL name this machine's loopback. For tests and development
    /// only (the scripted control point serves its media from loopback);
    /// never in a deployment, where it would let a control point make the
    /// server fetch from its own host. Needs `--players` of at least 1. The
    /// server's own listeners stay refused either way.
    pub media_allow_loopback: bool,
    /// (goal 18) `--announce-origin <scheme://host[:port]>`, repeatable: the
    /// origins an `announce` command's URL may come from (the home
    /// automation's own address, brief section 4.8). Empty, the default,
    /// refuses every `announce` by name. Needs `--control-listen`, because
    /// `announce` is a control command.
    pub announce_origins: Vec<chorus_control::rooms::Origin>,
    /// `--control-host <name>`, repeatable: public DNS names the control plane
    /// is reached by directly, with no reverse proxy in front of it
    /// (`crate::addressed`). Its addresses, local names and a proxy's name
    /// need no listing. Needs `--control-listen`.
    pub control_hosts: Vec<String>,
    /// (voice, P8) `--voice-integration <ip address>`: the one address a
    /// voice run's microphone audio is served to (the home automation's
    /// own). `None`, the default, opens no run: every `voice_start` is
    /// refused by name. Needs `--control-listen`.
    pub voice_integration: Option<std::net::IpAddr>,
    /// (voice, P8) `--voice-run-limit-ms <n>`: the longest a voice run
    /// lasts, 1 to `crate::voice::RUN_LIMIT_MAX`; the default is
    /// `crate::voice::RUN_LIMIT`.
    pub voice_run_limit_ms: u64,
    /// (goal 16) The UPnP AV media renderers' flags (`crate::upnp`,
    /// `docs/upnp.md`). Off unless `--upnp` is given.
    pub upnp: UpnpFlags,
    /// (goal 17) The Soloist receivers' flags (`crate::soloist`,
    /// `docs/soloist.md`). Off unless `--soloist-receivers` is above 0.
    pub soloist: SoloistFlags,
}

/// (goal 17) What the `--soloist-*` flags said. The server runs no Soloist
/// code, and no thread of it exists, unless `receivers` is above 0. The
/// other flags are refused when `--soloist-receivers` is absent (a flag
/// about something this server was never told to have), and are inert
/// beside an explicit `--soloist-receivers 0`, which is how a deployment
/// switches the receivers off without rewriting its command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoloistFlags {
    /// `--soloist-receivers <N>`: how many receivers, `r0` to `r<N-1>`.
    pub receivers: usize,
    /// Whether `--soloist-receivers` was given at all.
    pub receivers_given: bool,
    /// `--soloist-dir <dir>`: the receiver directory, shared with the
    /// receiver containers.
    pub dir: Option<String>,
    /// `--soloist-alarms`: let an alarm play a stored Spotify URI. Off by
    /// default (P7: the Developer Policy's alarm clause is the owner's to
    /// read first).
    pub alarms: bool,
    /// `--soloist-grace <seconds>`: how long a dissolved, idle live group
    /// keeps its receiver.
    pub grace_s: u64,
    /// `--soloist-volume <chorus|receiver>`: which gain stage a Spotify
    /// volume drives.
    pub volume: crate::soloist::VolumeMapping,
    /// The first `--soloist-*` flag other than `--soloist-receivers` that
    /// was given, to name in a refusal.
    pub given: Option<String>,
}

impl Default for SoloistFlags {
    fn default() -> SoloistFlags {
        SoloistFlags {
            receivers: 0,
            receivers_given: false,
            dir: None,
            alarms: false,
            grace_s: crate::soloist::DEFAULT_GRACE.as_secs(),
            volume: crate::soloist::VolumeMapping::default(),
            given: None,
        }
    }
}

impl SoloistFlags {
    /// Whether these flags are something a server with `slots` stream slots
    /// and (`control`) a control plane can run.
    fn check(&self, control: bool, slots: usize) -> Result<(), ServerConfigError> {
        let refused = |argument: &str, detail: String| {
            Err(ServerConfigError::Soloist {
                argument: argument.to_string(),
                detail,
            })
        };
        if self.receivers == 0 {
            return match &self.given {
                Some(_) if self.receivers_given => Ok(()),
                Some(flag) => refused(
                    flag,
                    "it is about the Soloist receivers, and this server runs none: give \
                     --soloist-receivers <N> of at least 1"
                        .to_string(),
                ),
                None => Ok(()),
            };
        }
        if self.receivers > crate::soloist::MAX_RECEIVERS {
            return refused(
                "--soloist-receivers",
                format!(
                    "{} receivers is past the ceiling of {}: each is a thread and a ring of \
                     audio held for the life of the process",
                    self.receivers,
                    crate::soloist::MAX_RECEIVERS
                ),
            );
        }
        if self.dir.is_none() {
            return refused(
                "--soloist-receivers",
                "the receivers are reached through one shared directory: give --soloist-dir \
                 <dir>"
                    .to_string(),
            );
        }
        if !control || slots == 0 {
            return refused(
                "--soloist-receivers",
                "a receiver is heard as a stream slot's input and follows the rooms and \
                 groups: give --control-listen and --slots <S> of at least 1"
                    .to_string(),
            );
        }
        Ok(())
    }
}

/// (goal 16) What the `--upnp*` flags said. The renderers are off unless
/// `on` is set, and every other flag here is refused without it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpnpFlags {
    /// `--upnp`: every room, saved group and live group is a UPnP AV media
    /// renderer. Off: no thread, no socket.
    pub on: bool,
    /// `--upnp-listen <addr:port>`: the one HTTP listener of every renderer
    /// (descriptions, control, eventing).
    pub listen: String,
    /// `--upnp-workers <n>`: the HTTP worker threads.
    pub workers: usize,
    /// `--upnp-callback-subnet <cidr>` (repeatable): where event callbacks
    /// may point. Empty: the subnets of this host's own interfaces, read at
    /// start (`crate::upnp::on_link_subnets`).
    pub callback_subnets: Vec<String>,
    /// `--upnp-ssdp-port <port>`: the UDP port the discovery socket binds.
    /// 1900 is the standard; anything else is for tests, or for a host whose
    /// port 1900 another program holds (`docs/upnp.md`).
    pub ssdp_port: u16,
    /// `--upnp-ssdp-group <addr:port>`: where discovery notifications are
    /// sent. `None` is the standard group, 239.255.255.250:1900; anything
    /// else is for tests.
    pub ssdp_group: Option<String>,
    /// `--upnp-openhome <on|off>` (goal 17): whether every renderer also
    /// offers the OpenHome services Product, Volume, Info, Time and Playlist
    /// on the same device (`docs/upnp.md`). On when `--upnp` is given.
    pub openhome: bool,
    /// The first `--upnp-*` flag given other than `--upnp`, so a run that
    /// set one and forgot `--upnp` is told which.
    given: Option<String>,
}

impl Default for UpnpFlags {
    fn default() -> Self {
        UpnpFlags {
            on: false,
            listen: format!("0.0.0.0:{}", crate::upnp::DEFAULT_HTTP_PORT),
            workers: crate::upnp::DEFAULT_WORKERS,
            callback_subnets: Vec::new(),
            ssdp_port: crate::upnp::SSDP_PORT,
            ssdp_group: None,
            openhome: true,
            given: None,
        }
    }
}

/// What `--upnp` needs of the rest of the configuration.
struct UpnpNeeds {
    control: bool,
    slots: usize,
    players: usize,
    ephemeral_identity: bool,
}

impl UpnpFlags {
    /// Whether these flags are renderers this server can run.
    fn check(&self, needs: &UpnpNeeds) -> Result<(), ServerConfigError> {
        let refused = |argument: &str, detail: String| {
            Err(ServerConfigError::Upnp {
                argument: argument.to_string(),
                detail,
            })
        };
        if !self.on {
            return match &self.given {
                Some(argument) => refused(
                    argument,
                    "it configures the UPnP AV media renderers, which are off without --upnp"
                        .to_string(),
                ),
                None => Ok(()),
            };
        }
        if !needs.control {
            return refused(
                "--upnp",
                "a renderer stands for a room or a group of the control plane, and a server \
                 with no --control-listen has none"
                    .to_string(),
            );
        }
        if needs.slots == 0 {
            return refused(
                "--upnp",
                "what a renderer plays is heard through a stream slot: give --slots <S> of at \
                 least 1"
                    .to_string(),
            );
        }
        if needs.players == 0 {
            return refused(
                "--upnp",
                "a renderer plays through one of the server's network media players: give \
                 --players <P> of at least 1"
                    .to_string(),
            );
        }
        if needs.ephemeral_identity {
            return refused(
                "--upnp",
                "a renderer's identity (its UDN) is derived from this server's persisted key, \
                 so that control points find the same devices after a restart; \
                 --ephemeral-identity makes a new key every run: give --identity-dir <dir> (or \
                 --state-file) instead"
                    .to_string(),
            );
        }
        match self.listen.parse::<std::net::SocketAddr>() {
            Ok(address) if address.port() != 0 || address.ip().is_loopback() => {}
            Ok(_) => {
                return refused(
                    "--upnp-listen",
                    "port 0 is allowed on a loopback address only (tests): control points and \
                     the host firewall need a port that stays the same"
                        .to_string(),
                )
            }
            Err(_) => {
                return refused(
                    "--upnp-listen",
                    format!(
                        "'{}' is not <address:port> with a literal address",
                        self.listen
                    ),
                )
            }
        }
        if self.workers == 0 || self.workers > crate::upnp::MAX_WORKERS {
            return refused(
                "--upnp-workers",
                format!(
                    "{} is not 1 to {}: each is a thread held for the life of the process",
                    self.workers,
                    crate::upnp::MAX_WORKERS
                ),
            );
        }
        for subnet in &self.callback_subnets {
            if chorus_upnp::gena::Cidr::parse(subnet).is_none() {
                return refused(
                    "--upnp-callback-subnet",
                    format!("'{}' is not <address>/<prefix length>", subnet),
                );
            }
        }
        if let Some(group) = &self.ssdp_group {
            if !matches!(group.parse::<std::net::SocketAddr>(), Ok(a) if a.is_ipv4() && a.port() != 0)
            {
                return refused(
                    "--upnp-ssdp-group",
                    format!("'{}' is not <IPv4 address:port>", group),
                );
            }
        }
        Ok(())
    }
}

/// (goal 16) Whether `--players <players>` is something a server with
/// `slots` stream slots can run.
fn check_players(players: usize, slots: usize) -> Result<(), ServerConfigError> {
    let refused = |detail: String| {
        Err(ServerConfigError::Players {
            argument: "--players".to_string(),
            detail,
        })
    };
    if players > crate::player::MAX_PLAYERS {
        return refused(format!(
            "{} players is past the ceiling of {}: each is a thread and a ring of audio held \
             for the life of the process",
            players,
            crate::player::MAX_PLAYERS
        ));
    }
    if players > 0 && slots == 0 {
        return refused(
            "a player is heard as a stream slot's input, and this server has none: give \
             --slots <S> of at least 1 (which needs --control-listen)"
                .to_string(),
        );
    }
    Ok(())
}

/// (goal 15) What the `--mqtt-*` flags said. The publisher is off unless
/// `broker` is set, and every other flag here is refused without it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MqttFlags {
    /// `--mqtt-broker <host:port>`: the broker to publish to. `None`: no
    /// publisher, no thread, no connection.
    pub broker: Option<String>,
    /// `--mqtt-user <name>`.
    pub user: Option<String>,
    /// `--mqtt-password-file <path>`: where the password is read from at
    /// start. The password itself is never an argument, so it is never in a
    /// process list, and it is never printed.
    pub password_file: Option<String>,
    /// `--mqtt-prefix <topic prefix>`.
    pub prefix: String,
    /// `--mqtt-client-id <id>`.
    pub client_id: String,
    /// `--mqtt-keepalive-s <seconds>`.
    pub keepalive_s: u16,
    /// The first `--mqtt-*` flag given other than the broker, so a run that
    /// set one and forgot the broker is told which.
    given: Option<String>,
}

impl Default for MqttFlags {
    fn default() -> Self {
        MqttFlags {
            broker: None,
            user: None,
            password_file: None,
            prefix: chorus_mqtt::topic::DEFAULT_PREFIX.to_string(),
            client_id: chorus_mqtt::topic::DEFAULT_CLIENT_ID.to_string(),
            keepalive_s: crate::mqtt::DEFAULT_KEEP_ALIVE_S,
            given: None,
        }
    }
}

impl MqttFlags {
    /// Whether these flags are a publisher this server can run; `control`
    /// says whether the control plane is on.
    fn check(&self, control: bool) -> Result<(), ServerConfigError> {
        let refused = |argument: &str, detail: String| {
            Err(ServerConfigError::Mqtt {
                argument: argument.to_string(),
                detail,
            })
        };
        let Some(broker) = &self.broker else {
            return match &self.given {
                Some(argument) => refused(
                    argument,
                    "it configures the MQTT publisher, which is off without --mqtt-broker \
                     <host:port>"
                        .to_string(),
                ),
                None => Ok(()),
            };
        };
        if !control {
            return refused(
                "--mqtt-broker",
                "the publisher publishes the control plane's state, and a server with no \
                 --control-listen has none"
                    .to_string(),
            );
        }
        let port = broker
            .rsplit_once(':')
            .filter(|(host, _)| !host.is_empty())
            .and_then(|(_, port)| port.parse::<u16>().ok());
        if !matches!(port, Some(p) if p > 0) {
            return refused(
                "--mqtt-broker",
                format!(
                    "'{}' is not <host:port> with a port from 1 to 65535",
                    broker
                ),
            );
        }
        if self.password_file.is_some() && self.user.is_none() {
            return refused(
                "--mqtt-password-file",
                "MQTT carries a password only with a user name: give --mqtt-user too".to_string(),
            );
        }
        if let Some(user) = &self.user {
            if user.is_empty() || user.chars().any(char::is_control) {
                return refused(
                    "--mqtt-user",
                    "the user name is empty or holds a control character".to_string(),
                );
            }
        }
        if let Err(why) = chorus_mqtt::topic::Topics::new(&self.prefix) {
            return refused("--mqtt-prefix", why);
        }
        if let Err(why) = chorus_mqtt::topic::check_client_id(&self.client_id) {
            return refused("--mqtt-client-id", why);
        }
        if self.keepalive_s == 0 {
            return refused(
                "--mqtt-keepalive-s",
                "0 turns MQTT's keep alive off, and the broker would then never notice this \
                 server gone; 1 to 65535"
                    .to_string(),
            );
        }
        Ok(())
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        ServerConfig {
            listen: "127.0.0.1:4010".to_string(),
            source: "tone".to_string(),
            measure_config: chorus_measure::config::CONFIG_FILE.to_string(),
            chirp_amplitude: None,
            sample_rate_hz: 48_000,
            channels: 2,
            sample_format: "pcm_s16le".to_string(),
            chunk_us: 20_000,
            rate_skew_ppm: 0,
            tone_ms: 0,
            rt_priority: 20,
            rttime_us: 200_000,
            allow_non_realtime: false,
            lock_memory: true,
            memlock_wanted_bytes: 64 * 1024 * 1024,
            allow_unlocked_memory: false,
            once: true,
            max_clients: 4,
            control_listen: None,
            control_workers: 8,
            state_file: None,
            zones: Vec::new(),
            zone_transports: Vec::new(),
            group_audio: Vec::new(),
            advertise: false,
            instance: "chorus".to_string(),
            identity_dir: None,
            firmware_dir: None,
            server_id: crate::session::DEFAULT_SERVER_ID.to_string(),
            ephemeral_identity: false,
            slots: 0,
            event_streams: crate::events::DEFAULT_EVENT_STREAMS,
            civil_time: None,
            tz: None,
            civil_time_from: None,
            schedule_time_scale: 1,
            low_latency_port: None,
            tv_latency_ns: None,
            tv_latency_test: false,
            fec_k: chorus_protocol::v2::lowlat::DEFAULTS.fec_k,
            fec_depth: chorus_protocol::v2::lowlat::DEFAULTS.fec_depth,
            udp_loss: None,
            mqtt: MqttFlags::default(),
            players: 0,
            media_allow_loopback: false,
            announce_origins: Vec::new(),
            control_hosts: Vec::new(),
            voice_integration: None,
            voice_run_limit_ms: crate::voice::RUN_LIMIT.as_millis() as u64,
            upnp: UpnpFlags::default(),
            soloist: SoloistFlags::default(),
        }
    }
}

/// Why a server configuration was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerConfigError {
    /// The stream format is not one this server carries.
    Format(UnsupportedFormat),
    /// An argument this binary does not have.
    UnknownArgument {
        /// The argument as it was given.
        argument: String,
    },
    /// An argument that needs a value and did not get one.
    MissingValue {
        /// The argument as it was given.
        argument: String,
    },
    /// A value that is not a number.
    NotANumber {
        /// The argument as it was given.
        argument: String,
        /// The value as it was given.
        value: String,
    },
    /// A number too large for what it sets, or for the arithmetic done on it.
    NumberTooLarge {
        /// The argument as it was given.
        argument: String,
        /// The value as it was read.
        value: u64,
        /// The largest value taken.
        most: u64,
    },
    /// A CPU-time bound of zero would kill a real-time thread immediately.
    RtTimeIsZero,
    /// A CPU-time bound the kernel reads as none would let a runaway real-time
    /// thread keep its processor for ever.
    RtTimeIsUnlimited {
        /// The bound as it was read.
        rttime_us: u64,
    },
    /// A ceiling of zero clients would refuse every connection.
    NoClientsAllowed,
    /// A control channel with no worker would refuse every connection.
    NoControlWorkersAllowed,
    /// Stream slots without the room model that routes them.
    SlotsNeedTheControlPlane,
    /// (goal 14) A firmware directory with no control plane to install from.
    FirmwareNeedsTheControlPlane,
    /// Stream slots and the legacy one-process-per-group shape together.
    SlotsWithGroupAudio,
    /// More stream slots than this server serves.
    TooManySlots {
        /// What was asked for.
        slots: usize,
    },
    /// An event-stream ceiling of zero would refuse every stream.
    NoEventStreamsAllowed,
    /// A `--civil-time` that is not `<day>-<HH:MM>`.
    NotACivilTime {
        /// The value as it was given.
        value: String,
    },
    /// A `--civil-time-from` that is not a UTC RFC 3339 instant.
    NotAnInstant {
        /// The value as it was given.
        value: String,
    },
    /// A schedule time scale of 0 or above the ceiling.
    NotATimeScale {
        /// The value as it was given.
        value: u64,
    },
    /// Two ways of setting the civil clock at once.
    TwoCivilClocks,
    /// A `--group-audio` argument that is not `group=address`.
    NotAGroupAddress {
        /// The value as it was given.
        value: String,
    },
    /// (voice, P8) A `--voice-integration` that is not an IP address, or
    /// one given without a control plane, or a `--voice-run-limit-ms`
    /// outside its range.
    Voice {
        /// The argument at fault.
        argument: String,
        /// What is wrong.
        detail: String,
    },
    /// A `--control-host` that is not a bare host name, or one given without
    /// a control plane to answer to it.
    ControlHost {
        /// What is wrong.
        detail: String,
    },
    /// (goal 18) An `--announce-origin` that is not `scheme://host[:port]`.
    NotAnOrigin {
        /// The value as it was given.
        value: String,
        /// What is wrong with it.
        detail: String,
    },
    /// (goal 18) Announce origins with no control plane to announce through.
    AnnounceNeedsTheControlPlane,
    /// A zone identifier the catalog does not allow.
    NotAZone {
        /// The value as it was given.
        value: String,
    },
    /// A zone declared with a transport the committed configuration does not
    /// name.
    NotATransport {
        /// The zone that declared it.
        zone: String,
        /// The value as it was read.
        value: String,
        /// Every transport the committed configuration names.
        permitted: String,
    },
    /// (goal 15) An `--mqtt-*` flag the publisher cannot run with.
    Mqtt {
        /// The argument as it was given.
        argument: String,
        /// Why.
        detail: String,
    },
    /// (goal 16) A `--players` the server cannot run.
    Players {
        /// The argument as it was given.
        argument: String,
        /// Why.
        detail: String,
    },
    /// (goal 17) A `--soloist-*` flag the receivers cannot run with.
    Soloist {
        /// The argument as it was given.
        argument: String,
        /// Why.
        detail: String,
    },
    /// (goal 16) An `--upnp*` flag the renderers cannot run with.
    Upnp {
        /// The argument as it was given.
        argument: String,
        /// Why.
        detail: String,
    },
    /// (goal 13) A low-latency flag the plan refuses: an `L_tv` out of range
    /// or below the floor, an FEC shape the offer cannot carry, a loss
    /// specification that is not `<ppm>,<seed>`.
    LowLatency {
        /// The argument as it was given.
        argument: String,
        /// Why.
        detail: String,
    },
}

impl fmt::Display for ServerConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServerConfigError::Format(e) => write!(f, "{}", e),
            ServerConfigError::LowLatency { argument, detail }
            | ServerConfigError::Players { argument, detail }
            | ServerConfigError::Soloist { argument, detail }
            | ServerConfigError::Upnp { argument, detail }
            | ServerConfigError::Mqtt { argument, detail } => {
                write!(f, "argument '{}' refused: {}", argument, detail)
            }
            ServerConfigError::UnknownArgument { argument } => {
                write!(f, "unknown argument '{}'", argument)
            }
            ServerConfigError::MissingValue { argument } => {
                write!(f, "argument '{}' needs a value", argument)
            }
            ServerConfigError::NotANumber { argument, value } => write!(
                f,
                "argument '{}' got '{}', which is not a number",
                argument, value
            ),
            ServerConfigError::NumberTooLarge {
                argument,
                value,
                most,
            } => write!(
                f,
                "argument '{}' got '{}', which is more than the {} it can take",
                argument, value, most
            ),
            ServerConfigError::RtTimeIsZero => write!(
                f,
                "a CPU-time bound of 0 us would terminate a real-time thread the instant it \
                 started"
            ),
            ServerConfigError::RtTimeIsUnlimited { rttime_us } => write!(
                f,
                "a CPU-time bound of {} us is no bound to the kernel, and nothing would stop a \
                 runaway real-time thread",
                rttime_us
            ),
            ServerConfigError::NoClientsAllowed => write!(
                f,
                "a ceiling of 0 clients would bind a socket and refuse every connection that \
                 arrived on it"
            ),
            ServerConfigError::NoControlWorkersAllowed => write!(
                f,
                "a control channel with 0 workers would bind a socket and refuse every \
                 connection that arrived on it"
            ),
            ServerConfigError::SlotsNeedTheControlPlane => write!(
                f,
                "--slots needs --control-listen: the room model is what routes each session to \
                 its group's stream, and a server with no control plane has none"
            ),
            ServerConfigError::FirmwareNeedsTheControlPlane => write!(
                f,
                "--firmware-dir needs --control-listen: an image is installed only by the \
                 control plane's firmware_install command, and a server with no control plane \
                 has no way to say it"
            ),
            ServerConfigError::SlotsWithGroupAudio => write!(
                f,
                "--slots and --group-audio are two ways to serve groups and are not combined: \
                 --slots serves every group from this process on its one audio port, \
                 --group-audio points a group at another process (the legacy shape, for Linux \
                 clients only)"
            ),
            ServerConfigError::TooManySlots { slots } => write!(
                f,
                "--slots {} is more than the {} stream slots one server serves",
                slots, MAX_SLOTS
            ),
            ServerConfigError::NoEventStreamsAllowed => write!(
                f,
                "an event-stream ceiling of 0 would refuse every GET /api/events"
            ),
            ServerConfigError::NotACivilTime { value } => write!(
                f,
                "'{}' is not a civil time; --civil-time takes <day>-<HH:MM>, the day one of {}, \
                 for example mon-23:30",
                value,
                DAY_NAMES.join(" ")
            ),
            ServerConfigError::NotAnInstant { value } => write!(
                f,
                "'{}' is not an instant; --civil-time-from takes a UTC RFC 3339 instant, \
                 YYYY-MM-DDTHH:MM:SSZ, for example 2026-10-05T06:59:50Z",
                value
            ),
            ServerConfigError::NotATimeScale { value } => write!(
                f,
                "--schedule-time-scale {} is not 1 to {}",
                value, MAX_TIME_SCALE
            ),
            ServerConfigError::TwoCivilClocks => write!(
                f,
                "--civil-time holds the civil clock fixed and --civil-time-from runs it from an \
                 instant; give one of them"
            ),
            ServerConfigError::NotAGroupAddress { value } => write!(
                f,
                "'{}' is not 'group=address'; --group-audio says where one group's audio stream \
                 is served, for example --group-audio downstairs=127.0.0.1:4011",
                value
            ),
            ServerConfigError::Voice { argument, detail } => {
                write!(f, "{}: {}", argument, detail)
            }
            ServerConfigError::ControlHost { detail } => write!(f, "--control-host: {}", detail),
            ServerConfigError::NotAnOrigin { value, detail } => write!(
                f,
                "'{}' is not an origin: {}; --announce-origin names where announcements may \
                 come from as scheme://host[:port], for example \
                 --announce-origin http://homeassistant.example:8123",
                value, detail
            ),
            ServerConfigError::AnnounceNeedsTheControlPlane => write!(
                f,
                "--announce-origin says where the control API's announce command may fetch \
                 from, and this server has no control API: give --control-listen <address>"
            ),
            ServerConfigError::NotAZone { value } => write!(
                f,
                "'{}' is not a zone identifier; the control catalog declares 1 to {} characters \
                 of lower-case letters, digits and hyphens",
                value,
                chorus_control::catalog::MAX_IDENTIFIER_LEN
            ),
            ServerConfigError::NotATransport {
                zone,
                value,
                permitted,
            } => write!(
                f,
                "the zone '{}' is declared with the transport '{}', and the transports the \
                 committed configuration names are {}. config/transport.conf declares them and \
                 what each is held to; nothing is served, because a zone whose tier nobody chose \
                 would be a zone held to a bound nobody chose",
                zone, value, permitted
            ),
        }
    }
}

impl std::error::Error for ServerConfigError {}

impl From<UnsupportedFormat> for ServerConfigError {
    fn from(e: UnsupportedFormat) -> ServerConfigError {
        ServerConfigError::Format(e)
    }
}

impl ServerConfig {
    /// Parse a command line, leaving anything unrecognised as an error rather
    /// than a default.
    pub fn from_args<I: IntoIterator<Item = String>>(
        args: I,
    ) -> Result<ServerConfig, ServerConfigError> {
        let mut config = ServerConfig::default();
        let mut it = args.into_iter();
        while let Some(arg) = it.next() {
            let mut value = || -> Result<String, ServerConfigError> {
                it.next().ok_or_else(|| ServerConfigError::MissingValue {
                    argument: arg.clone(),
                })
            };
            match arg.as_str() {
                "--listen" => config.listen = value()?,
                "--source" => config.source = value()?,
                "--measure-config" => config.measure_config = value()?,
                "--chirp-amplitude" => {
                    let text = value()?;
                    let amplitude =
                        text.parse::<f64>()
                            .map_err(|_| ServerConfigError::NotANumber {
                                argument: arg.clone(),
                                value: text.clone(),
                            })?;
                    config.chirp_amplitude = Some(amplitude);
                }
                "--format" => config.sample_format = value()?,
                "--rate" => config.sample_rate_hz = number_u32(&arg, &value()?)?,
                "--channels" => config.channels = number_u32(&arg, &value()?)?,
                "--chunk-us" => config.chunk_us = number(&arg, &value()?)?,
                "--rate-skew-ppm" => {
                    // The emit interval divides by a million plus this.
                    let skew = number(&arg, &value()?)?;
                    config.rate_skew_ppm = at_most(&arg, skew, u64::MAX - 1_000_000)?;
                }
                "--tone-ms" => config.tone_ms = number(&arg, &value()?)?,
                "--rt-priority" => config.rt_priority = number_u32(&arg, &value()?)?,
                "--rttime-us" => config.rttime_us = number(&arg, &value()?)?,
                "--allow-non-realtime" => config.allow_non_realtime = true,
                "--no-lock-memory" => config.lock_memory = false,
                "--memlock-wanted-bytes" => config.memlock_wanted_bytes = number(&arg, &value()?)?,
                "--allow-unlocked-memory" => config.allow_unlocked_memory = true,
                "--serve-forever" => config.once = false,
                "--max-clients" => config.max_clients = number_usize(&arg, &value()?)?,
                "--control-listen" => config.control_listen = Some(value()?),
                "--control-workers" => config.control_workers = number_usize(&arg, &value()?)?,
                "--state-file" => config.state_file = Some(value()?),
                "--identity-dir" => config.identity_dir = Some(value()?),
                "--firmware-dir" => config.firmware_dir = Some(value()?),
                "--mqtt-broker" => config.mqtt.broker = Some(value()?),
                "--mqtt-user"
                | "--mqtt-password-file"
                | "--mqtt-prefix"
                | "--mqtt-client-id"
                | "--mqtt-keepalive-s" => {
                    let text = value()?;
                    config.mqtt.given.get_or_insert_with(|| arg.clone());
                    match arg.as_str() {
                        "--mqtt-user" => config.mqtt.user = Some(text),
                        "--mqtt-password-file" => config.mqtt.password_file = Some(text),
                        "--mqtt-prefix" => config.mqtt.prefix = text,
                        "--mqtt-client-id" => config.mqtt.client_id = text,
                        _ => {
                            config.mqtt.keepalive_s =
                                u16::try_from(number(&arg, &text)?).map_err(|_| {
                                    ServerConfigError::Mqtt {
                                        argument: arg.clone(),
                                        detail: format!("{} is past 65535 seconds", text),
                                    }
                                })?
                        }
                    }
                }
                "--server-id" => config.server_id = value()?,
                "--ephemeral-identity" => config.ephemeral_identity = true,
                // `--zone <id>` or `--zone <id>=<transport>`. One declaration
                // site, because a zone's transport is a fact about the zone and
                // `docs/control-plane.md` puts the set of zones on this command
                // line. `=` is not an identifier character, so a bare `--zone
                // kitchen` is unambiguous and unchanged.
                "--zone" => {
                    let declaration = value()?;
                    let (id, transport) = match declaration.split_once('=') {
                        Some((id, word)) => {
                            let transport = Transport::parse(word).ok_or_else(|| {
                                ServerConfigError::NotATransport {
                                    zone: id.to_string(),
                                    value: word.to_string(),
                                    permitted: Transport::permitted(),
                                }
                            })?;
                            (id.to_string(), transport)
                        }
                        None => (declaration.clone(), DEFAULT_TRANSPORT),
                    };
                    if !chorus_control::catalog::is_identifier(&id) {
                        return Err(ServerConfigError::NotAZone { value: id });
                    }
                    config.zones.push(id.clone());
                    config.zone_transports.push((id, transport));
                }
                "--group-audio" => {
                    let pair = value()?;
                    let (group, address) = pair.split_once('=').ok_or_else(|| {
                        ServerConfigError::NotAGroupAddress {
                            value: pair.clone(),
                        }
                    })?;
                    if !chorus_control::catalog::is_identifier(group) || address.is_empty() {
                        return Err(ServerConfigError::NotAGroupAddress {
                            value: pair.clone(),
                        });
                    }
                    config
                        .group_audio
                        .push((group.to_string(), address.to_string()));
                }
                "--slots" => config.slots = number_usize(&arg, &value()?)?,
                "--players" => {
                    config.players = usize::try_from(number(&arg, &value()?)?).unwrap_or(usize::MAX)
                }
                "--media-allow-loopback" => config.media_allow_loopback = true,
                "--announce-origin" => {
                    let text = value()?;
                    let origin = chorus_control::rooms::Origin::parse(&text).map_err(|detail| {
                        ServerConfigError::NotAnOrigin {
                            value: text.clone(),
                            detail,
                        }
                    })?;
                    if !config.announce_origins.contains(&origin) {
                        config.announce_origins.push(origin);
                    }
                }
                "--control-host" => {
                    let name = crate::addressed::listed_name(&value()?)
                        .map_err(|detail| ServerConfigError::ControlHost { detail })?;
                    if !config.control_hosts.contains(&name) {
                        config.control_hosts.push(name);
                    }
                }
                "--voice-integration" => {
                    let text = value()?;
                    let address: std::net::IpAddr =
                        text.parse().map_err(|_| ServerConfigError::Voice {
                            argument: arg.clone(),
                            detail: format!(
                                "'{}' is not an IP address; it names the one address a voice \
                                 run's microphone audio is served to (the home automation's \
                                 own), for example --voice-integration 192.0.2.10",
                                text
                            ),
                        })?;
                    config.voice_integration = Some(address.to_canonical());
                }
                "--voice-run-limit-ms" => {
                    let limit = number(&arg, &value()?)?;
                    let most = crate::voice::RUN_LIMIT_MAX.as_millis() as u64;
                    if limit == 0 || limit > most {
                        return Err(ServerConfigError::Voice {
                            argument: arg.clone(),
                            detail: format!(
                                "a voice run lasts 1 to {} ms and {} is not in that range",
                                most, limit
                            ),
                        });
                    }
                    config.voice_run_limit_ms = limit;
                }
                "--soloist-receivers" => {
                    config.soloist.receivers_given = true;
                    config.soloist.receivers =
                        usize::try_from(number(&arg, &value()?)?).unwrap_or(usize::MAX)
                }
                "--soloist-dir" => {
                    config.soloist.given.get_or_insert_with(|| arg.clone());
                    config.soloist.dir = Some(value()?);
                }
                "--soloist-alarms" => {
                    config.soloist.given.get_or_insert_with(|| arg.clone());
                    config.soloist.alarms = true;
                }
                "--soloist-grace" => {
                    config.soloist.given.get_or_insert_with(|| arg.clone());
                    config.soloist.grace_s = number(&arg, &value()?)?;
                }
                "--soloist-volume" => {
                    config.soloist.given.get_or_insert_with(|| arg.clone());
                    let text = value()?;
                    config.soloist.volume = crate::soloist::VolumeMapping::parse(&text)
                        .ok_or_else(|| ServerConfigError::Soloist {
                            argument: arg.clone(),
                            detail: format!(
                                "'{}' is not a volume mapping: 'chorus' (a Spotify volume sets \
                                 the room's or group's volume in chorus) or 'receiver' \
                                 (Soloist's own volume is the group gain and chorus only clamps)",
                                text
                            ),
                        })?;
                }
                "--upnp" => config.upnp.on = true,
                "--upnp-listen"
                | "--upnp-workers"
                | "--upnp-callback-subnet"
                | "--upnp-ssdp-port"
                | "--upnp-ssdp-group"
                | "--upnp-openhome" => {
                    let text = value()?;
                    config.upnp.given.get_or_insert_with(|| arg.clone());
                    match arg.as_str() {
                        "--upnp-listen" => config.upnp.listen = text,
                        "--upnp-workers" => {
                            config.upnp.workers =
                                usize::try_from(number(&arg, &text)?).unwrap_or(usize::MAX)
                        }
                        "--upnp-callback-subnet" => config.upnp.callback_subnets.push(text),
                        "--upnp-openhome" => {
                            config.upnp.openhome = match text.as_str() {
                                "on" => true,
                                "off" => false,
                                _ => {
                                    return Err(ServerConfigError::Upnp {
                                        argument: arg.clone(),
                                        detail: format!("'{}' is not on or off", text),
                                    })
                                }
                            }
                        }
                        "--upnp-ssdp-port" => {
                            config.upnp.ssdp_port =
                                u16::try_from(number(&arg, &text)?).map_err(|_| {
                                    ServerConfigError::Upnp {
                                        argument: arg.clone(),
                                        detail: format!("{} is not a port, 0 to 65535", text),
                                    }
                                })?
                        }
                        _ => config.upnp.ssdp_group = Some(text),
                    }
                }
                "--event-streams" => config.event_streams = number_usize(&arg, &value()?)?,
                "--civil-time" => {
                    let text = value()?;
                    config.civil_time =
                        Some(civil_time(&text).ok_or(ServerConfigError::NotACivilTime {
                            value: text.clone(),
                        })?);
                }
                "--tz" => config.tz = Some(value()?),
                "--civil-time-from" => {
                    let text = value()?;
                    config.civil_time_from =
                        Some(utc_instant(&text).ok_or(ServerConfigError::NotAnInstant {
                            value: text.clone(),
                        })?);
                }
                "--schedule-time-scale" => {
                    let n = number(&arg, &value()?)?;
                    if n == 0 || n > u64::from(MAX_TIME_SCALE) {
                        return Err(ServerConfigError::NotATimeScale { value: n });
                    }
                    config.schedule_time_scale = n as u32;
                }
                "--low-latency-port" => {
                    let n = number(&arg, &value()?)?;
                    config.low_latency_port =
                        Some(u16::try_from(n).map_err(|_| ServerConfigError::LowLatency {
                            argument: arg.clone(),
                            detail: format!("{} is not a UDP port", n),
                        })?);
                }
                "--tv-latency-ms" => {
                    config.tv_latency_ns = Some(number(&arg, &value()?)?.saturating_mul(1_000_000))
                }
                "--test-tv-latency-ms" => {
                    config.tv_latency_ns = Some(number(&arg, &value()?)?.saturating_mul(1_000_000));
                    config.tv_latency_test = true;
                }
                "--fec-k" => {
                    config.fec_k = u8::try_from(number(&arg, &value()?)?).unwrap_or(u8::MAX)
                }
                "--fec-depth" => {
                    config.fec_depth = u8::try_from(number(&arg, &value()?)?).unwrap_or(u8::MAX)
                }
                "--udp-loss" => {
                    let text = value()?;
                    let parsed = text.split_once(',').and_then(|(ppm, seed)| {
                        Some((ppm.parse::<u32>().ok()?, seed.parse::<u64>().ok()?))
                    });
                    match parsed {
                        Some((ppm, seed)) if ppm <= 1_000_000 => {
                            config.udp_loss = Some((ppm, seed))
                        }
                        _ => {
                            return Err(ServerConfigError::LowLatency {
                                argument: arg.clone(),
                                detail: format!(
                                    "'{}' is not <ppm>,<seed> with ppm at most 1000000",
                                    text
                                ),
                            })
                        }
                    }
                }
                "--advertise" => config.advertise = true,
                "--instance" => config.instance = value()?,
                other => {
                    return Err(ServerConfigError::UnknownArgument {
                        argument: other.to_string(),
                    })
                }
            }
        }
        if config.rttime_us == 0 {
            return Err(ServerConfigError::RtTimeIsZero);
        }
        if config.rttime_us > LARGEST_CPU_TIME_BOUND_US {
            return Err(ServerConfigError::RtTimeIsUnlimited {
                rttime_us: config.rttime_us,
            });
        }
        if config.max_clients == 0 {
            return Err(ServerConfigError::NoClientsAllowed);
        }
        if config.control_listen.is_some() && config.control_workers == 0 {
            return Err(ServerConfigError::NoControlWorkersAllowed);
        }
        if config.slots > MAX_SLOTS {
            return Err(ServerConfigError::TooManySlots {
                slots: config.slots,
            });
        }
        if config.slots > 0 && config.control_listen.is_none() {
            return Err(ServerConfigError::SlotsNeedTheControlPlane);
        }
        if config.firmware_dir.is_some() && config.control_listen.is_none() {
            return Err(ServerConfigError::FirmwareNeedsTheControlPlane);
        }
        if config.slots > 0 && !config.group_audio.is_empty() {
            return Err(ServerConfigError::SlotsWithGroupAudio);
        }
        config.mqtt.check(config.control_listen.is_some())?;
        // Before the players' own rule, so that a `--upnp` missing its slots
        // is told so by its own name.
        config.upnp.check(&UpnpNeeds {
            control: config.control_listen.is_some(),
            slots: config.slots,
            players: config.players,
            ephemeral_identity: config.ephemeral_identity,
        })?;
        check_players(config.players, config.slots)?;
        config
            .soloist
            .check(config.control_listen.is_some(), config.slots)?;
        if config.voice_integration.is_some() && config.control_listen.is_none() {
            return Err(ServerConfigError::Voice {
                argument: "--voice-integration".to_string(),
                detail: "it says who may read a voice run's audio on the control API, and \
                         this server has no control API: give --control-listen <address>"
                    .to_string(),
            });
        }
        if !config.control_hosts.is_empty() && config.control_listen.is_none() {
            return Err(ServerConfigError::ControlHost {
                detail: "it is a name the control API answers to, and this server has no control \
                         API: give --control-listen <address>"
                    .to_string(),
            });
        }
        if !config.announce_origins.is_empty() && config.control_listen.is_none() {
            return Err(ServerConfigError::AnnounceNeedsTheControlPlane);
        }
        if config.media_allow_loopback && config.players == 0 {
            return Err(ServerConfigError::Players {
                argument: "--media-allow-loopback".to_string(),
                detail: "it changes what the network media players may fetch, and this server \
                         has none: give --players <P> of at least 1"
                    .to_string(),
            });
        }
        if config.civil_time.is_some() && config.civil_time_from.is_some() {
            return Err(ServerConfigError::TwoCivilClocks);
        }
        if config.event_streams == 0 {
            return Err(ServerConfigError::NoEventStreamsAllowed);
        }
        // It is multiplied by the rate to count frames. A rate past the
        // band is refused as that later, so it does not tighten this.
        let rate = config.sample_rate_hz.clamp(1, MAX_SAMPLE_RATE_HZ);
        let most = u64::MAX / u64::from(rate);
        at_most("--chunk-us", config.chunk_us, most)?;
        Ok(config)
    }
}

impl ServerConfig {
    /// The low-latency plan these flags make must be one the offer can carry
    /// and the floor rule allows (ADR 0091): refused, never raised. Checked
    /// where the TV relay is built, after the stream format was accepted (a
    /// rate this server cannot carry is refused as that first).
    pub fn check_low_latency(&self) -> Result<(), ServerConfigError> {
        let plan = self.low_latency_plan();
        if let Err(e) = plan.fec() {
            return Err(ServerConfigError::LowLatency {
                argument: "--fec-k/--fec-depth".to_string(),
                detail: e.to_string(),
            });
        }
        if let Err(e) = plan.check_latency(plan.l_tv_ns) {
            return Err(ServerConfigError::LowLatency {
                argument: "--tv-latency-ms".to_string(),
                detail: e.to_string(),
            });
        }
        Ok(())
    }

    /// The low-latency plan this configuration runs (goal 13): the protocol's
    /// defaults with this server's rate, `L_tv` and FEC shape.
    pub fn low_latency_plan(&self) -> chorus_protocol::v2::lowlat::Plan {
        let mut plan = chorus_protocol::v2::lowlat::DEFAULTS;
        plan.sample_rate_hz = self.sample_rate_hz;
        plan.fec_k = self.fec_k;
        plan.fec_depth = self.fec_depth;
        if let Some(l) = self.tv_latency_ns {
            plan.l_tv_ns = l;
        }
        if self.tv_latency_test {
            plan.l_tv_range_ns = (0, chorus_protocol::v2::LOW_LATENCY_MAX_LATENCY_NS);
        }
        plan
    }
}

/// The largest `--schedule-time-scale`. ASSUMED: a minute of schedule a
/// second, enough to run a 30 s ramp in half a second.
pub const MAX_TIME_SCALE: u32 = 60;

/// `YYYY-MM-DDTHH:MM:SSZ` (RFC 3339, UTC, whole seconds) as seconds since
/// the Unix epoch.
pub fn utc_instant(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return None;
    }
    let field = |from: usize, to: usize| -> Option<i64> {
        let digits = &text[from..to];
        digits
            .bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| digits.parse().ok())?
    };
    let (year, month, day) = (field(0, 4)?, field(5, 7)? as u32, field(8, 10)? as u32);
    let (hour, minute, second) = (field(11, 13)?, field(14, 16)?, field(17, 19)?);
    if !(1..=12).contains(&month)
        || day == 0
        || day > chorus_schedule::civil::days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    Some(
        chorus_schedule::civil::days_from_civil(year, month, day) * 86_400
            + hour * 3_600
            + minute * 60
            + second,
    )
}

/// `<day>-<HH:MM>`: a weekday as the catalog spells it and a time of day.
fn civil_time(text: &str) -> Option<CivilTime> {
    let (day, time) = text.split_once('-')?;
    let weekday = DAY_NAMES.iter().position(|d| *d == day)? as u8;
    Some(CivilTime {
        weekday,
        time: ClockTime::parse(time)?,
    })
}

fn number(argument: &str, value: &str) -> Result<u64, ServerConfigError> {
    value.parse().map_err(|_| ServerConfigError::NotANumber {
        argument: argument.to_string(),
        value: value.to_string(),
    })
}

/// `value`, refused when it is more than `most`.
fn at_most(argument: &str, value: u64, most: u64) -> Result<u64, ServerConfigError> {
    if value > most {
        return Err(ServerConfigError::NumberTooLarge {
            argument: argument.to_string(),
            value,
            most,
        });
    }
    Ok(value)
}

/// A number for a 32-bit field, refused rather than cut when it does not fit.
fn number_u32(argument: &str, value: &str) -> Result<u32, ServerConfigError> {
    Ok(at_most(argument, number(argument, value)?, u64::from(u32::MAX))? as u32)
}

/// A count, refused rather than cut on a host whose `usize` cannot hold it.
fn number_usize(argument: &str, value: &str) -> Result<usize, ServerConfigError> {
    Ok(at_most(argument, number(argument, value)?, usize::MAX as u64)? as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mqtt_publisher_is_off_by_default_and_its_flags_need_a_broker() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let refused = |list: &[&str]| match ServerConfig::from_args(args(list)).unwrap_err() {
            ServerConfigError::Mqtt { argument, .. } => argument,
            other => panic!("{:?}: {:?}", list, other),
        };
        let default = ServerConfig::default();
        assert_eq!(default.mqtt.broker, None, "off by default");
        assert_eq!(default.mqtt.prefix, "chorus/v1");
        assert_eq!(default.mqtt.client_id, "chorus");
        assert_eq!(default.mqtt.keepalive_s, 60);
        let control = ["--control-listen", "127.0.0.1:0"];
        fn joined<'a>(parts: &[&[&'a str]]) -> Vec<&'a str> {
            parts.concat()
        }
        let with = |extra: &[&'static str]| joined(&[&control, extra]);
        // Every other flag is refused without the broker, by its own name.
        for flag in [
            "--mqtt-user",
            "--mqtt-password-file",
            "--mqtt-prefix",
            "--mqtt-client-id",
            "--mqtt-keepalive-s",
        ] {
            let value = if flag == "--mqtt-keepalive-s" {
                "30"
            } else {
                "x"
            };
            assert_eq!(refused(&with(&[flag, value])), flag);
        }
        // The broker needs the control plane, and is a host and a port.
        assert_eq!(
            refused(&["--mqtt-broker", "127.0.0.1:1883"]),
            "--mqtt-broker"
        );
        for broker in ["127.0.0.1", "127.0.0.1:0", ":1883", "127.0.0.1:port", ""] {
            assert_eq!(refused(&with(&["--mqtt-broker", broker])), "--mqtt-broker");
        }
        let broker = ["--mqtt-broker", "127.0.0.1:1883"];
        let on = |extra: &[&'static str]| joined(&[&control, &broker, extra]);
        let c = ServerConfig::from_args(args(&on(&[]))).unwrap();
        assert_eq!(c.mqtt.broker.as_deref(), Some("127.0.0.1:1883"));
        assert_eq!((c.mqtt.user, c.mqtt.password_file), (None, None));
        let c = ServerConfig::from_args(args(&on(&[
            "--mqtt-user",
            "chorus",
            "--mqtt-password-file",
            "/run/secrets/mqtt",
            "--mqtt-prefix",
            "house/audio",
            "--mqtt-client-id",
            "chorus2",
            "--mqtt-keepalive-s",
            "30",
        ])))
        .unwrap();
        assert_eq!(c.mqtt.user.as_deref(), Some("chorus"));
        assert_eq!(c.mqtt.password_file.as_deref(), Some("/run/secrets/mqtt"));
        assert_eq!(c.mqtt.prefix, "house/audio");
        assert_eq!(c.mqtt.client_id, "chorus2");
        assert_eq!(c.mqtt.keepalive_s, 30);
        // A password with no user, a prefix that is not one or that is Home
        // Assistant's, a client id outside the portable set, no keep alive.
        assert_eq!(
            refused(&on(&["--mqtt-password-file", "/run/secrets/mqtt"])),
            "--mqtt-password-file"
        );
        for prefix in [
            "",
            "chorus/#",
            "/chorus",
            "homeassistant",
            "homeassistant/chorus",
        ] {
            assert_eq!(refused(&on(&["--mqtt-prefix", prefix])), "--mqtt-prefix");
        }
        assert_eq!(
            refused(&on(&["--mqtt-client-id", "chorus-server"])),
            "--mqtt-client-id"
        );
        for keepalive in ["0", "65536"] {
            assert_eq!(
                refused(&on(&["--mqtt-keepalive-s", keepalive])),
                "--mqtt-keepalive-s"
            );
        }
        // There is no flag that takes the password itself.
        assert_eq!(
            ServerConfig::from_args(args(&on(&["--mqtt-password", "x"]))).unwrap_err(),
            ServerConfigError::UnknownArgument {
                argument: "--mqtt-password".to_string()
            }
        );
    }

    #[test]
    fn an_unknown_argument_is_an_error_and_not_a_default() {
        let err =
            ServerConfig::from_args(["--pretend".to_string(), "yes".to_string()]).unwrap_err();
        assert_eq!(
            err,
            ServerConfigError::UnknownArgument {
                argument: "--pretend".to_string()
            }
        );
    }

    #[test]
    fn a_number_that_does_not_fit_is_refused_by_name_and_never_cut() {
        const U32: u64 = u32::MAX as u64;
        const SKEW: u64 = u64::MAX - 1_000_000;
        // The rate, the flag, the most it takes. The next number is refused.
        let table = [
            ("48000", "--rate", U32),
            ("48000", "--channels", U32),
            ("48000", "--rt-priority", U32),
            ("48000", "--rate-skew-ppm", SKEW),
            ("48000", "--chunk-us", u64::MAX / 48_000),
            ("384000", "--chunk-us", u64::MAX / 384_000),
            // A longer tone than can be counted is one that does not end.
            ("48000", "--tone-ms", u64::MAX),
            // A rate out of the band is refused later, as that.
            ("0", "--chunk-us", u64::MAX),
            ("4294967295", "--chunk-us", u64::MAX / 384_000),
        ];
        let parse = |rate: &str, flag: &str, value: u64| {
            let value = value.to_string();
            // The rate comes last where it is not the flag under test: the
            // order of the two does not matter.
            let mut args = vec![flag, value.as_str()];
            if flag != "--rate" {
                args.extend(["--rate", rate]);
            }
            ServerConfig::from_args(args.into_iter().map(str::to_string))
        };
        for (rate, flag, most) in table {
            let taken = parse(rate, flag, most);
            assert!(taken.is_ok(), "{flag} {most} at {rate}: {taken:?}");
            let Some(value) = most.checked_add(1) else {
                continue;
            };
            let err = parse(rate, flag, value).unwrap_err();
            assert_eq!(
                err.to_string(),
                format!(
                    "argument '{flag}' got '{value}', which is more than the {most} it can take"
                ),
                "at {rate}"
            );
        }
        // 2^32 + 48000 was taken for 48000.
        assert!(parse("48000", "--rate", 4_295_015_296).is_err());
    }

    #[test]
    fn the_defaults_are_the_documented_ones() {
        let c = ServerConfig::default();
        assert_eq!(c.chunk_us, 20_000);
        assert_eq!(c.sample_rate_hz, 48_000);
        assert_eq!(c.channels, 2);
        assert_eq!(c.sample_format, "pcm_s16le");
        assert_eq!(c.rate_skew_ppm, 0);
        assert!(c.lock_memory);
        assert!(!c.allow_non_realtime);
        assert!(!c.allow_unlocked_memory);
    }

    #[test]
    fn a_zero_cpu_time_bound_is_refused() {
        let err =
            ServerConfig::from_args(["--rttime-us".to_string(), "0".to_string()]).unwrap_err();
        assert_eq!(err, ServerConfigError::RtTimeIsZero);
    }

    #[test]
    fn a_cpu_time_bound_the_kernel_reads_as_none_is_refused() {
        let bound = |us: u64| ServerConfig::from_args(["--rttime-us".to_string(), us.to_string()]);
        assert_eq!(
            bound(u64::MAX).unwrap_err(),
            ServerConfigError::RtTimeIsUnlimited {
                rttime_us: u64::MAX
            }
        );
        assert!(bound(LARGEST_CPU_TIME_BOUND_US).is_ok());
    }

    #[test]
    fn a_client_ceiling_of_zero_is_refused_rather_than_bound_to_a_socket() {
        let err =
            ServerConfig::from_args(["--max-clients".to_string(), "0".to_string()]).unwrap_err();
        assert_eq!(err, ServerConfigError::NoClientsAllowed);
    }

    #[test]
    fn the_control_plane_is_off_unless_an_address_is_given_for_it() {
        assert_eq!(ServerConfig::default().control_listen, None);
        let c =
            ServerConfig::from_args(["--control-listen".to_string(), "127.0.0.1:0".to_string()])
                .unwrap();
        assert_eq!(c.control_listen.as_deref(), Some("127.0.0.1:0"));
        assert_eq!(c.control_workers, 8, "docs/decisions/0016 records why 8");
    }

    #[test]
    fn a_control_channel_with_no_worker_is_refused_rather_than_bound() {
        let err = ServerConfig::from_args([
            "--control-listen".to_string(),
            "127.0.0.1:0".to_string(),
            "--control-workers".to_string(),
            "0".to_string(),
        ])
        .unwrap_err();
        assert_eq!(err, ServerConfigError::NoControlWorkersAllowed);
        // With no control channel the number is not consulted at all, so it is
        // not a reason to refuse a configuration that never uses it.
        assert!(
            ServerConfig::from_args(["--control-workers".to_string(), "0".to_string()]).is_ok()
        );
    }

    #[test]
    fn a_zone_or_a_group_address_that_is_not_one_is_refused_at_start() {
        let err = ServerConfig::from_args(["--zone".to_string(), "Kitchen Zone".to_string()])
            .unwrap_err();
        assert!(
            matches!(err, ServerConfigError::NotAZone { .. }),
            "{:?}",
            err
        );
        let err = ServerConfig::from_args(["--group-audio".to_string(), "downstairs".to_string()])
            .unwrap_err();
        assert!(
            matches!(err, ServerConfigError::NotAGroupAddress { .. }),
            "{:?}",
            err
        );
        let c = ServerConfig::from_args([
            "--zone".to_string(),
            "kitchen".to_string(),
            "--zone".to_string(),
            "study".to_string(),
            "--group-audio".to_string(),
            "downstairs=127.0.0.1:4011".to_string(),
        ])
        .unwrap();
        assert_eq!(c.zones, vec!["kitchen".to_string(), "study".to_string()]);
        assert_eq!(
            c.group_audio,
            vec![("downstairs".to_string(), "127.0.0.1:4011".to_string())]
        );
    }

    #[test]
    fn a_zone_declares_its_transport_where_it_is_declared_and_wired_is_the_default() {
        let c = ServerConfig::from_args([
            "--zone".to_string(),
            "kitchen".to_string(),
            "--zone".to_string(),
            "bedroom=wireless".to_string(),
            "--zone".to_string(),
            "study=wired".to_string(),
        ])
        .unwrap();
        assert_eq!(
            c.zones,
            vec![
                "kitchen".to_string(),
                "bedroom".to_string(),
                "study".to_string()
            ]
        );
        assert_eq!(
            c.zone_transports,
            vec![
                ("kitchen".to_string(), Transport::Wired),
                ("bedroom".to_string(), Transport::Wireless),
                ("study".to_string(), Transport::Wired),
            ],
            "a zone declaring no transport is wired, and it is recorded rather than inferred"
        );
    }

    #[test]
    fn a_transport_the_committed_configuration_does_not_name_is_refused_at_start() {
        for word in ["wifi", "Wireless", "", "wired-ish"] {
            let err = ServerConfig::from_args(["--zone".to_string(), format!("bedroom={}", word)])
                .unwrap_err();
            match &err {
                ServerConfigError::NotATransport {
                    zone,
                    value,
                    permitted,
                } => {
                    assert_eq!(zone, "bedroom");
                    assert_eq!(value, word);
                    assert_eq!(permitted, "wired, wireless");
                }
                other => panic!("'{}' was not refused as a transport: {:?}", word, other),
            }
            let said = err.to_string();
            assert!(said.contains("bedroom"), "{}", said);
            assert!(said.contains("wired, wireless"), "{}", said);
        }
        // And the zone identifier is still checked on the other side of the `=`.
        let err = ServerConfig::from_args(["--zone".to_string(), "Bed Room=wireless".to_string()])
            .unwrap_err();
        assert!(
            matches!(err, ServerConfigError::NotAZone { .. }),
            "{:?}",
            err
        );
    }

    #[test]
    fn the_upnp_renderers_are_off_by_default_and_refused_by_name_without_what_they_need() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let refused = |list: &[&str]| match ServerConfig::from_args(args(list)).unwrap_err() {
            ServerConfigError::Upnp { argument, detail } => (argument, detail),
            other => panic!("{:?}: {:?}", list, other),
        };
        let default = ServerConfig::default();
        assert!(!default.upnp.on, "off by default");
        assert_eq!(default.upnp.listen, "0.0.0.0:4030");
        assert_eq!(default.upnp.workers, 4);
        assert_eq!(default.upnp.ssdp_port, 1900);
        assert_eq!(default.upnp.ssdp_group, None);
        assert!(default.upnp.callback_subnets.is_empty());
        assert!(
            default.upnp.openhome,
            "the OpenHome services come with --upnp"
        );
        assert!(!default.media_allow_loopback);

        // Every other flag of the family is refused without --upnp, by its
        // own name.
        for (flag, value) in [
            ("--upnp-listen", "127.0.0.1:4030"),
            ("--upnp-workers", "2"),
            ("--upnp-callback-subnet", "192.0.2.0/24"),
            ("--upnp-ssdp-port", "1900"),
            ("--upnp-ssdp-group", "127.0.0.1:1900"),
            ("--upnp-openhome", "off"),
        ] {
            let (argument, detail) = refused(&["--control-listen", "127.0.0.1:0", flag, value]);
            assert_eq!(argument, flag);
            assert!(detail.contains("--upnp"), "{detail}");
        }

        // What --upnp needs, each named in the refusal.
        let base = [
            "--control-listen",
            "127.0.0.1:0",
            "--slots",
            "2",
            "--players",
            "1",
            "--identity-dir",
            "/var/lib/chorus",
            "--upnp",
        ];
        let without = |drop: &str| -> Vec<&str> {
            let at = base.iter().position(|a| *a == drop).unwrap();
            let mut v = base.to_vec();
            v.drain(at..at + 2);
            v
        };
        for (dropped, named) in [
            ("--control-listen", "--control-listen"),
            ("--slots", "--slots"),
            ("--players", "--players"),
        ] {
            // Without the control plane, --slots is refused first by its own
            // rule; with it, --upnp names what is missing.
            let list = without(dropped);
            match ServerConfig::from_args(args(&list)) {
                Err(ServerConfigError::Upnp { argument, detail }) => {
                    assert_eq!(argument, "--upnp");
                    assert!(detail.contains(named), "{dropped}: {detail}");
                }
                Err(other) => assert_eq!(dropped, "--control-listen", "{other:?}"),
                Ok(_) => panic!("--upnp without {dropped} was accepted"),
            }
        }
        let (argument, detail) = refused(&[
            "--control-listen",
            "127.0.0.1:0",
            "--slots",
            "2",
            "--players",
            "1",
            "--ephemeral-identity",
            "--upnp",
        ]);
        assert_eq!(argument, "--upnp");
        assert!(detail.contains("--ephemeral-identity") && detail.contains("--identity-dir"));

        // On, with its defaults and with every flag given.
        fn joined<'a>(parts: &[&[&'a str]]) -> Vec<&'a str> {
            parts.concat()
        }
        let on = |extra: &[&'static str]| joined(&[&base, extra]);
        let c = ServerConfig::from_args(args(&on(&[]))).unwrap();
        assert!(c.upnp.on);
        assert_eq!(
            (c.upnp.listen.as_str(), c.upnp.workers),
            ("0.0.0.0:4030", 4)
        );
        let c = ServerConfig::from_args(args(&on(&[
            "--upnp-listen",
            "192.0.2.10:4031",
            "--upnp-workers",
            "8",
            "--upnp-callback-subnet",
            "192.0.2.0/24",
            "--upnp-callback-subnet",
            "198.51.100.0/24",
            "--upnp-ssdp-port",
            "49200",
            "--upnp-ssdp-group",
            "127.0.0.1:49300",
            "--media-allow-loopback",
        ])))
        .unwrap();
        assert_eq!(c.upnp.listen, "192.0.2.10:4031");
        assert_eq!(c.upnp.workers, 8);
        assert_eq!(c.upnp.callback_subnets, ["192.0.2.0/24", "198.51.100.0/24"]);
        assert_eq!(c.upnp.ssdp_port, 49200);
        assert_eq!(c.upnp.ssdp_group.as_deref(), Some("127.0.0.1:49300"));
        assert!(c.media_allow_loopback);

        // Values the renderers cannot run with, each by its flag's name.
        for (flag, value) in [
            ("--upnp-listen", "kitchen:4030"),
            ("--upnp-listen", "192.0.2.10:0"),
            ("--upnp-workers", "0"),
            ("--upnp-workers", "17"),
            ("--upnp-callback-subnet", "192.0.2.0/40"),
            ("--upnp-callback-subnet", "the-lan"),
            ("--upnp-ssdp-port", "70000"),
            ("--upnp-ssdp-group", "239.255.255.250"),
        ] {
            assert_eq!(refused(&on(&[flag, value])).0, flag, "{value}");
        }
        // Port 0 is for a loopback listener (tests) only.
        assert!(ServerConfig::from_args(args(&on(&["--upnp-listen", "127.0.0.1:0"]))).is_ok());

        // (voice, P8) --voice-integration and --voice-run-limit-ms.
        let c = ServerConfig::from_args(args(&[
            "--control-listen",
            "127.0.0.1:0",
            "--voice-integration",
            "192.0.2.10",
            "--voice-run-limit-ms",
            "1500",
        ]))
        .unwrap();
        assert_eq!(c.voice_integration, Some("192.0.2.10".parse().unwrap()));
        assert_eq!(c.voice_run_limit_ms, 1500);
        assert_eq!(ServerConfig::default().voice_integration, None);
        assert_eq!(ServerConfig::default().voice_run_limit_ms, 30_000);
        for bad in [
            &["--voice-integration", "ha.example"][..],
            &["--voice-integration", "192.0.2.10"][..],
            &[
                "--control-listen",
                "127.0.0.1:0",
                "--voice-run-limit-ms",
                "0",
            ][..],
            &[
                "--control-listen",
                "127.0.0.1:0",
                "--voice-run-limit-ms",
                "120001",
            ][..],
        ] {
            assert!(
                matches!(
                    ServerConfig::from_args(args(bad)).unwrap_err(),
                    ServerConfigError::Voice { .. }
                ),
                "{bad:?}"
            );
        }
        // (goal 18) --announce-origin: repeatable, one spelling each, a
        // repeat is one origin; refused by name when it is not an origin and
        // when there is no control API to announce through.
        let c = ServerConfig::from_args(args(&[
            "--control-listen",
            "127.0.0.1:0",
            "--announce-origin",
            "http://HA.example:8123",
            "--announce-origin",
            "https://homeassistant.example:443/",
            "--announce-origin",
            "http://ha.example:8123",
        ]))
        .unwrap();
        let origins: Vec<String> = c.announce_origins.iter().map(|o| o.literal()).collect();
        assert_eq!(
            origins,
            ["http://ha.example:8123", "https://homeassistant.example"]
        );
        assert!(ServerConfig::default().announce_origins.is_empty());
        match ServerConfig::from_args(args(&[
            "--control-listen",
            "127.0.0.1:0",
            "--announce-origin",
            "http://ha.example:8123/api",
        ]))
        .unwrap_err()
        {
            ServerConfigError::NotAnOrigin { value, .. } => {
                assert_eq!(value, "http://ha.example:8123/api")
            }
            other => panic!("{:?}", other),
        }
        assert!(matches!(
            ServerConfig::from_args(args(&["--announce-origin", "http://ha.example:8123"]))
                .unwrap_err(),
            ServerConfigError::AnnounceNeedsTheControlPlane
        ));

        // --control-host: repeatable, one spelling each; refused by name when
        // it is not a bare name and when there is no control API.
        let c = ServerConfig::from_args(args(&[
            "--control-listen",
            "127.0.0.1:0",
            "--control-host",
            "Chorus.example.com",
            "--control-host",
            "music.example.net",
            "--control-host",
            "chorus.example.com.",
        ]))
        .unwrap();
        assert_eq!(c.control_hosts, ["chorus.example.com", "music.example.net"]);
        assert!(ServerConfig::default().control_hosts.is_empty());
        for (bad, said) in [
            (
                &[
                    "--control-listen",
                    "127.0.0.1:0",
                    "--control-host",
                    "a.example.com:4020",
                ][..],
                "'a.example.com:4020' is not a host name",
            ),
            (&["--control-host", "a.example.com"][..], "--control-listen"),
        ] {
            let error = ServerConfig::from_args(args(bad)).unwrap_err();
            assert!(
                matches!(error, ServerConfigError::ControlHost { .. })
                    && error.to_string().contains(said),
                "{bad:?}: {error}"
            );
        }

        // --media-allow-loopback is about the players, and needs some.
        match ServerConfig::from_args(args(&["--media-allow-loopback"])).unwrap_err() {
            ServerConfigError::Players { argument, .. } => {
                assert_eq!(argument, "--media-allow-loopback")
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn players_are_off_by_default_bounded_and_need_a_stream_slot() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let refused = |list: &[&str]| match ServerConfig::from_args(args(list)).unwrap_err() {
            ServerConfigError::Players { argument, detail } => {
                assert_eq!(argument, "--players");
                detail
            }
            other => panic!("{:?}: {:?}", list, other),
        };
        assert_eq!(ServerConfig::default().players, 0, "off by default");
        let on = ServerConfig::from_args(args(&[
            "--control-listen",
            "127.0.0.1:0",
            "--slots",
            "2",
            "--players",
            "3",
        ]))
        .unwrap();
        assert_eq!(
            (on.slots, on.players),
            (2, 3),
            "more players than slots is allowed"
        );
        // `--players 0` is the default said out loud, with or without slots.
        assert_eq!(
            ServerConfig::from_args(args(&["--players", "0"]))
                .unwrap()
                .players,
            0
        );
        // Without a stream slot a player could never be heard: refused by
        // name, in the one-stream shape with or without a control plane.
        assert!(refused(&["--players", "1"]).contains("--slots"));
        assert!(
            refused(&["--control-listen", "127.0.0.1:0", "--players", "1"]).contains("--slots")
        );
        // The ceiling.
        let most = crate::player::MAX_PLAYERS.to_string();
        assert!(ServerConfig::from_args(args(&[
            "--control-listen",
            "127.0.0.1:0",
            "--slots",
            "1",
            "--players",
            &most,
        ]))
        .is_ok());
        let detail = refused(&[
            "--control-listen",
            "127.0.0.1:0",
            "--slots",
            "1",
            "--players",
            "17",
        ]);
        assert!(detail.contains("17") && detail.contains("16"), "{}", detail);
        assert_eq!(
            ServerConfig::from_args(args(&["--players", "many"])).unwrap_err(),
            ServerConfigError::NotANumber {
                argument: "--players".to_string(),
                value: "many".to_string()
            }
        );
        let said = ServerConfig::from_args(args(&["--players", "1"]))
            .unwrap_err()
            .to_string();
        assert!(
            said.starts_with("argument '--players' refused: "),
            "{}",
            said
        );
    }

    #[test]
    fn slots_need_the_control_plane_and_are_not_combined_with_group_audio() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            ServerConfig::default().slots,
            0,
            "the one-stream shape is the default"
        );
        assert_eq!(
            ServerConfig::from_args(args(&["--slots", "2"])).unwrap_err(),
            ServerConfigError::SlotsNeedTheControlPlane
        );
        assert_eq!(
            ServerConfig::from_args(args(&["--firmware-dir", "/srv/firmware"])).unwrap_err(),
            ServerConfigError::FirmwareNeedsTheControlPlane
        );
        let c = ServerConfig::from_args(args(&[
            "--firmware-dir",
            "/srv/firmware",
            "--control-listen",
            "127.0.0.1:0",
        ]))
        .unwrap();
        assert_eq!(c.firmware_dir.as_deref(), Some("/srv/firmware"));
        assert_eq!(ServerConfig::default().firmware_dir, None);
        assert_eq!(
            ServerConfig::from_args(args(&[
                "--slots",
                "2",
                "--control-listen",
                "127.0.0.1:0",
                "--group-audio",
                "g=127.0.0.1:4011"
            ]))
            .unwrap_err(),
            ServerConfigError::SlotsWithGroupAudio
        );
        assert_eq!(
            ServerConfig::from_args(args(&["--slots", "33", "--control-listen", "127.0.0.1:0"]))
                .unwrap_err(),
            ServerConfigError::TooManySlots { slots: 33 }
        );
        let c = ServerConfig::from_args(args(&["--slots", "8", "--control-listen", "127.0.0.1:0"]))
            .unwrap();
        assert_eq!(c.slots, 8);
        assert_eq!(c.event_streams, 64);
        assert_eq!(
            ServerConfig::from_args(args(&["--event-streams", "0"])).unwrap_err(),
            ServerConfigError::NoEventStreamsAllowed
        );
        let c = ServerConfig::from_args(args(&["--civil-time", "sun-07:05"])).unwrap();
        let t = c.civil_time.unwrap();
        assert_eq!((t.weekday, t.time.literal()), (6, "07:05".to_string()));
        for bad in ["sunday-07:05", "sun 07:05", "sun-25:00"] {
            assert!(
                matches!(
                    ServerConfig::from_args(args(&["--civil-time", bad])),
                    Err(ServerConfigError::NotACivilTime { .. })
                ),
                "{}",
                bad
            );
        }
    }

    #[test]
    fn the_client_ceiling_is_what_fixes_the_thread_population() {
        let c = ServerConfig::default();
        assert_eq!(c.max_clients, 4, "docs/decisions/0014 records why 4");
        let c = ServerConfig::from_args(["--max-clients".to_string(), "2".to_string()]).unwrap();
        assert_eq!(c.max_clients, 2);
    }

    #[test]
    fn the_schedule_test_clocks_are_parsed_and_refused_by_name() {
        let args = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let c = ServerConfig::from_args(args(&[
            "--civil-time-from",
            "2026-10-05T06:59:50Z",
            "--schedule-time-scale",
            "10",
            "--tz",
            "/x",
        ]))
        .unwrap();
        // 2026-10-05 is 20731 days after 1970-01-01.
        assert_eq!(
            c.civil_time_from,
            Some(20_731 * 86_400 + 6 * 3_600 + 59 * 60 + 50)
        );
        assert_eq!(c.schedule_time_scale, 10);
        assert_eq!(c.tz.as_deref(), Some("/x"));
        assert_eq!(ServerConfig::default().schedule_time_scale, 1);
        for bad in [
            "2026-10-05 06:59:50Z",
            "2026-13-05T06:59:50Z",
            "2026-02-30T00:00:00Z",
            "x",
        ] {
            assert!(
                matches!(
                    ServerConfig::from_args(args(&["--civil-time-from", bad])),
                    Err(ServerConfigError::NotAnInstant { .. })
                ),
                "{}",
                bad
            );
        }
        for bad in ["0", "61"] {
            assert!(matches!(
                ServerConfig::from_args(args(&["--schedule-time-scale", bad])),
                Err(ServerConfigError::NotATimeScale { .. })
            ));
        }
        assert_eq!(
            ServerConfig::from_args(args(&[
                "--civil-time",
                "mon-07:00",
                "--civil-time-from",
                "2026-10-05T06:59:50Z"
            ]))
            .unwrap_err(),
            ServerConfigError::TwoCivilClocks
        );
    }

    #[test]
    fn the_soloist_receivers_are_off_by_default_and_every_flag_needs_them() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        let d = ServerConfig::default().soloist;
        assert_eq!((d.receivers, d.alarms, d.grace_s), (0, false, 60));
        assert_eq!(d.volume, crate::soloist::VolumeMapping::Chorus);
        let refused = |a: &[&str]| match ServerConfig::from_args(args(a)) {
            Err(e @ ServerConfigError::Soloist { .. }) => e.to_string(),
            other => panic!("{:?}", other),
        };
        for flags in [
            &["--soloist-dir", "/run/chorus"][..],
            &["--soloist-alarms"][..],
            &["--soloist-grace", "5"][..],
            &["--soloist-volume", "receiver"][..],
        ] {
            let said = refused(flags);
            assert!(
                said.contains(flags[0]) && said.contains("--soloist-receivers"),
                "{}",
                said
            );
        }
        assert!(refused(&["--soloist-receivers", "2"]).contains("--soloist-dir"));
        // Switched off out loud: the other flags stay and do nothing.
        let off = ServerConfig::from_args(args(&[
            "--soloist-receivers",
            "0",
            "--soloist-dir",
            "/run/chorus",
            "--soloist-alarms",
        ]))
        .unwrap()
        .soloist;
        assert_eq!(off.receivers, 0);
        assert!(
            refused(&["--soloist-receivers", "2", "--soloist-dir", "/run/chorus"])
                .contains("--slots")
        );
        assert!(refused(&[
            "--control-listen",
            "127.0.0.1:0",
            "--slots",
            "2",
            "--soloist-dir",
            "/run/chorus",
            "--soloist-receivers",
            "33"
        ])
        .contains("ceiling of 32"));
        assert!(
            refused(&["--soloist-receivers", "1", "--soloist-volume", "loud"]).contains("'chorus'")
        );
        let on = ServerConfig::from_args(args(&[
            "--control-listen",
            "127.0.0.1:0",
            "--slots",
            "2",
            "--soloist-dir",
            "/run/chorus",
            "--soloist-receivers",
            "3",
            "--soloist-alarms",
            "--soloist-grace",
            "5",
            "--soloist-volume",
            "receiver",
        ]))
        .unwrap()
        .soloist;
        assert_eq!((on.receivers, on.alarms, on.grace_s), (3, true, 5));
        assert_eq!(on.dir.as_deref(), Some("/run/chorus"));
        assert_eq!(on.volume, crate::soloist::VolumeMapping::Receiver);
    }
}
