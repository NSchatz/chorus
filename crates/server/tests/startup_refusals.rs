//! How the server refuses to start: the exit code, the `stopped reason=` line, the explanation
//! and the order in which problems are found, over the real binary.
//!
//! Scripts read all four, so this pins what `main()` does TODAY, before it is split into startup
//! phases. A row that looks odd is pinned as it is and says so in a comment: a change to one is a
//! decision, never a side effect of moving code. `tools/refusals.sh` covers a few of the same
//! refusals from a shell, without the exact codes.
//!
//! Not here, because no unprivileged test can cause them reliably: exits 6 and 7 (a real-time
//! thread nobody declared, an incomplete thread inventory), the audio thread dying before it
//! reports, a limit the kernel will not read or set, and a TV relay that fails after its socket
//! was bound. `main()`'s own `--mqtt-prefix` refusal cannot be reached at all: the argument
//! check makes the same call first. Nor is a source that goes away between its check and its
//! opening here, the audio listener's thread stopping before it takes its socket, or a multicast
//! group that cannot be joined.
//!
//! The argument check has a row for each kind of mistake, not for each flag: it is a function of
//! its own (`ServerConfig::from_args`) with its own tests in `crates/server/src/config.rs`.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io::{ErrorKind, Read};
use std::net::{TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// How long a refused start may take before it is killed and its row fails.
const LIMIT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stream {
    Out,
    Err,
}

/// One refusal, exactly as it is today.
///
/// `args`, `phrase` and `stopped` may name what [`Scratch`] made: `{dir}`, `{tcp}` (an address
/// this test listens on), `{udp}` and `{udp-port}`. In `args`, split at whitespace, these stand
/// for more: `{empty}` (an empty argument), `@control`, `@throwaway`, `@kept` and `@relaxed`
/// ([`expand`]).
struct Refusal {
    name: &'static str,
    args: &'static str,
    /// Shell commands that lower this process's limits before the server replaces the shell.
    limits: &'static str,
    /// `$TZ`, given in every row so that no row reads the machine's own zone.
    tz: &'static str,
    code: i32,
    /// The one `stopped reason=` line on standard output, or `None` where today there is none.
    stopped: Option<&'static str>,
    /// Part of the explanation, which is on `stream` and not on the other one.
    phrase: &'static str,
    stream: Stream,
    /// How far the start says it got: names from [`MILESTONES`], in order.
    reached: &'static str,
    /// What it leaves in its directory that was not there before, sorted.
    leaves: &'static str,
}

/// An argument refused: exit 2, said on standard error, nothing begun, nothing left behind, and
/// (today) no `stopped` line. Every row says only how it differs from this.
const ARGUMENT: Refusal = Refusal {
    name: "",
    args: "",
    limits: "",
    tz: "UTC0",
    code: 2,
    stopped: None,
    phrase: "",
    stream: Stream::Err,
    reached: "",
    leaves: "",
};

/// What a start says as it gets further, all on standard output. `listening` and `source` are
/// the claims a refused start must not make.
const MILESTONES: [(&str, &str); 6] = [
    ("control", "chorus-server: control listening on="),
    ("advertising", "chorus-server: advertising "),
    ("low-latency", "chorus-server: low-latency listening "),
    ("starting", "chorus-server: starting listen="),
    ("listening", "chorus-server: listening on="),
    ("source", "chorus-server: source "),
];

const UNSUPPORTED_FORMAT: Option<&str> =
    Some("chorus-server: stopped reason=unsupported-format chunks_sent=0");
const CHIRP_REFUSED: Option<&str> =
    Some("chorus-server: stopped reason=chirp-refused chunks_sent=0");
const SOURCE_REFUSED: Option<&str> =
    Some("chorus-server: stopped reason=source-refused chunks_sent=0");
const TZ_REFUSED: Option<&str> =
    Some("chorus-server: stopped reason=tz-refused chunks_sent=0 played=0");
const CONTROL_REFUSED: Option<&str> =
    Some("chorus-server: stopped reason=control-refused chunks_sent=0 played=0");
const IDENTITY_REFUSED: Option<&str> =
    Some("chorus-server: stopped reason=identity-refused chunks_sent=0 played=0");
const UPNP_REFUSED: Option<&str> =
    Some("chorus-server: stopped reason=upnp-refused chunks_sent=0 played=0");
const BIND_FAILED: Option<&str> =
    Some("chorus-server: stopped reason=bind-failed chunks_sent=0 played=0");

/// Every refusal, in the order `main()` reaches them.
const REFUSALS: &[Refusal] = &[
    // --- modes that exit early ----------------------------------------------
    Refusal {
        name: "help",
        args: "--help",
        code: 0,
        phrase: "usage: chorus-server [options]",
        stream: Stream::Out,
        ..ARGUMENT
    },
    Refusal {
        name: "stage-firmware without an image",
        args: "stage-firmware",
        phrase: "staging refused: stage-firmware needs --image <file.bin>",
        ..ARGUMENT
    },
    Refusal {
        name: "stage-firmware, image missing",
        args: "stage-firmware --image {dir}/none.bin --board den --firmware-dir {dir}/images",
        phrase: "staging refused: {dir}/none.bin: ",
        ..ARGUMENT
    },
    // 1 and not 2: Docker reserves a health check's exit 2.
    Refusal {
        name: "health check without an address",
        args: "--health-check",
        code: 1,
        phrase: "configuration refused: --health-check takes exactly one <addr:port>",
        ..ARGUMENT
    },
    // The one explanation on standard output: it is the health check's answer.
    Refusal {
        name: "health check, nothing there",
        args: "--health-check 127.0.0.1:1",
        code: 1,
        phrase: "unhealthy: cannot connect to 127.0.0.1:1: ",
        stream: Stream::Out,
        ..ARGUMENT
    },
    // A mode is one only as the first argument; anywhere else it is unknown.
    Refusal {
        name: "health check, not first",
        args: "--serve-forever --health-check 127.0.0.1:1",
        phrase: "configuration refused: unknown argument '--health-check'",
        ..ARGUMENT
    },
    Refusal {
        name: "probe-media without a path",
        args: "--probe-media",
        code: 1,
        phrase: "configuration refused: --probe-media takes exactly one <path>",
        ..ARGUMENT
    },
    Refusal {
        name: "probe-media, file missing",
        args: "--probe-media {dir}/none.wav",
        code: 1,
        phrase: "probe-media refused: {dir}/none.wav: No such file",
        ..ARGUMENT
    },
    // --- one argument, refused as it is read ----------------------------------
    Refusal {
        name: "unknown argument",
        args: "--pretend",
        phrase: "configuration refused: unknown argument '--pretend'",
        ..ARGUMENT
    },
    Refusal {
        name: "missing value",
        args: "--listen",
        phrase: "configuration refused: argument '--listen' needs a value",
        ..ARGUMENT
    },
    Refusal {
        name: "not a number",
        args: "--chunk-us many",
        phrase: "configuration refused: argument '--chunk-us' got 'many', which is not a number",
        ..ARGUMENT
    },
    // 2^32 + 48000, which 32 bits would cut to 48000.
    Refusal {
        name: "number too large",
        args: "--rate 4295015296",
        phrase: "configuration refused: argument '--rate' got '4295015296', which is more than \
                 the 4294967295 it can take",
        ..ARGUMENT
    },
    // The one argument refusal that says it stopped (WIFI-7).
    Refusal {
        name: "unknown transport",
        args: "@control --zone kitchen=carrier",
        stopped: Some(
            "chorus-server: stopped reason=unknown-transport chunks_sent=0 zones_served=0",
        ),
        phrase: "is declared with the transport 'carrier'",
        ..ARGUMENT
    },
    Refusal {
        name: "not a zone",
        args: "@control --zone Kitchen",
        phrase: "configuration refused: 'Kitchen' is not a zone identifier",
        ..ARGUMENT
    },
    Refusal {
        name: "not a group address",
        args: "--group-audio den",
        phrase: "configuration refused: 'den' is not 'group=address'",
        ..ARGUMENT
    },
    Refusal {
        name: "not an origin",
        args: "--announce-origin nowhere",
        phrase: "configuration refused: 'nowhere' is not an origin",
        ..ARGUMENT
    },
    Refusal {
        name: "not a voice address",
        args: "--voice-integration nobody",
        phrase: "configuration refused: --voice-integration: 'nobody' is not an IP address",
        ..ARGUMENT
    },
    Refusal {
        name: "not a civil time",
        args: "--civil-time noon",
        phrase: "configuration refused: 'noon' is not a civil time",
        ..ARGUMENT
    },
    Refusal {
        name: "not an instant",
        args: "--civil-time-from noon",
        phrase: "configuration refused: 'noon' is not an instant",
        ..ARGUMENT
    },
    Refusal {
        name: "not a time scale",
        args: "--schedule-time-scale 0",
        phrase: "configuration refused: --schedule-time-scale 0 is not 1 to 60",
        ..ARGUMENT
    },
    Refusal {
        name: "not a loss",
        args: "--udp-loss some",
        phrase: "configuration refused: argument '--udp-loss' refused: 'some' is not <ppm>,<seed>",
        ..ARGUMENT
    },
    // --- the arguments together, once all are read ------------------------------
    Refusal {
        name: "no CPU time",
        args: "--rttime-us 0",
        phrase: "configuration refused: a CPU-time bound of 0 us",
        ..ARGUMENT
    },
    Refusal {
        name: "CPU time without a bound",
        args: "--rttime-us 18446744073709551615",
        phrase: "configuration refused: a CPU-time bound of 18446744073709551615 us is no bound",
        ..ARGUMENT
    },
    Refusal {
        name: "no clients",
        args: "--max-clients 0",
        phrase: "configuration refused: a ceiling of 0 clients",
        ..ARGUMENT
    },
    Refusal {
        name: "no control workers",
        args: "@control --control-workers 0",
        phrase: "configuration refused: a control channel with 0 workers",
        ..ARGUMENT
    },
    Refusal {
        name: "too many slots",
        args: "@control --slots 33",
        phrase: "configuration refused: --slots 33 is more than the 32 stream slots",
        ..ARGUMENT
    },
    Refusal {
        name: "slots without control",
        args: "--slots 1",
        phrase: "configuration refused: --slots needs --control-listen",
        ..ARGUMENT
    },
    Refusal {
        name: "firmware without control",
        args: "--firmware-dir {dir}/images",
        phrase: "configuration refused: --firmware-dir needs --control-listen",
        ..ARGUMENT
    },
    Refusal {
        name: "slots with group audio",
        args: "@control --slots 1 --group-audio den=127.0.0.1:1",
        phrase: "configuration refused: --slots and --group-audio are two ways",
        ..ARGUMENT
    },
    Refusal {
        name: "mqtt without a broker",
        args: "--mqtt-user house",
        phrase: "configuration refused: argument '--mqtt-user' refused: it configures the MQTT publisher",
        ..ARGUMENT
    },
    Refusal {
        name: "upnp flag without upnp",
        args: "--upnp-workers 2",
        phrase: "configuration refused: argument '--upnp-workers' refused: it configures the UPnP AV",
        ..ARGUMENT
    },
    Refusal {
        name: "players without slots",
        args: "--players 1",
        phrase: "configuration refused: argument '--players' refused: a player is heard as a stream slot's",
        ..ARGUMENT
    },
    Refusal {
        name: "soloist flag without receivers",
        args: "--soloist-alarms",
        phrase: "configuration refused: argument '--soloist-alarms' refused",
        ..ARGUMENT
    },
    Refusal {
        name: "voice without control",
        args: "--voice-integration 192.0.2.10",
        phrase: "configuration refused: --voice-integration: it says who may read",
        ..ARGUMENT
    },
    Refusal {
        name: "announce without control",
        args: "--announce-origin http://192.0.2.10:8123",
        phrase: "configuration refused: --announce-origin says where",
        ..ARGUMENT
    },
    Refusal {
        name: "media loopback without players",
        args: "--media-allow-loopback",
        phrase: "configuration refused: argument '--media-allow-loopback' refused",
        ..ARGUMENT
    },
    Refusal {
        name: "two civil clocks",
        args: "--civil-time mon-07:00 --civil-time-from 2026-10-05T06:59:50Z",
        phrase: "configuration refused: --civil-time holds the civil clock fixed",
        ..ARGUMENT
    },
    Refusal {
        name: "no event streams",
        args: "--event-streams 0",
        phrase: "configuration refused: an event-stream ceiling of 0",
        ..ARGUMENT
    },
    Refusal {
        name: "mqtt password file missing",
        args: "@control --mqtt-broker 127.0.0.1:1 --mqtt-user house \
               --mqtt-password-file {dir}/none",
        phrase: "configuration refused: --mqtt-password-file {dir}/none: No such file",
        ..ARGUMENT
    },
    // --- the stream -----------------------------------------------------------
    Refusal {
        name: "unsupported sample format",
        args: "--format pcm_s20le",
        stopped: UNSUPPORTED_FORMAT,
        phrase: "stream format refused: unsupported sample format 'pcm_s20le'",
        ..ARGUMENT
    },
    Refusal {
        name: "unsupported rate",
        args: "--rate 4000",
        stopped: UNSUPPORTED_FORMAT,
        phrase: "stream format refused: unsupported sample rate 4000 Hz",
        ..ARGUMENT
    },
    Refusal {
        name: "unsupported channel count",
        args: "--channels 9",
        stopped: UNSUPPORTED_FORMAT,
        phrase: "stream format refused: unsupported channel count 9",
        ..ARGUMENT
    },
    // The chunk duration shares the format's reason.
    Refusal {
        name: "chunk is no whole number of frames",
        args: "--chunk-us 1",
        stopped: UNSUPPORTED_FORMAT,
        phrase: "chunk duration refused: chunk duration 1 us is not a whole number of frames",
        ..ARGUMENT
    },
    Refusal {
        name: "no channel map",
        args: "--channels 5",
        stopped: Some("chorus-server: stopped reason=no-channel-map chunks_sent=0"),
        phrase: "stream format refused: 5 channels has no channel map",
        ..ARGUMENT
    },
    Refusal {
        name: "chunk too large for a record",
        args: "--chunk-us 400000",
        stopped: Some("chorus-server: stopped reason=chunk-too-large-for-a-record chunks_sent=0"),
        phrase: "byte audio chunk does not fit a v2 record",
        ..ARGUMENT
    },
    Refusal {
        name: "chirp configuration missing",
        args: "--source chirp",
        stopped: CHIRP_REFUSED,
        phrase: "the chirp source was refused: the measurement configuration \
                 'config/measure.conf' could not be read",
        ..ARGUMENT
    },
    // 5 and not 2: it is the source's code whenever the source fails.
    Refusal {
        name: "source missing",
        args: "--source {dir}/none.pcm",
        code: 5,
        stopped: SOURCE_REFUSED,
        phrase: "the PCM source could not be opened: {dir}/none.pcm: No such file",
        ..ARGUMENT
    },
    Refusal {
        name: "source is a directory",
        args: "--source {dir}/bad-key",
        code: 5,
        stopped: SOURCE_REFUSED,
        phrase: "the PCM source could not be opened: {dir}/bad-key: is a directory",
        ..ARGUMENT
    },
    Refusal {
        name: "source is no pipe",
        args: "--source fifo:{dir}/plain-file",
        code: 5,
        stopped: SOURCE_REFUSED,
        phrase: "the PCM source could not be opened: fifo:{dir}/plain-file: \
                 fifo:{dir}/plain-file is not a FIFO",
        ..ARGUMENT
    },
    // --- the control plane ------------------------------------------------------
    Refusal {
        name: "time zone file missing",
        args: "@control --tz {dir}/none.tz",
        stopped: TZ_REFUSED,
        phrase: "the time zone was refused: {dir}/none.tz (--tz): No such file",
        ..ARGUMENT
    },
    Refusal {
        name: "time zone file is no zone",
        args: "@control --tz {dir}/plain-file",
        stopped: TZ_REFUSED,
        phrase: "the time zone was refused: {dir}/plain-file (--tz) is not a TZif zone",
        ..ARGUMENT
    },
    Refusal {
        name: "$TZ is no zone",
        args: "@control",
        tz: "nowhere at all",
        stopped: TZ_REFUSED,
        phrase: "the time zone was refused: $TZ is 'nowhere at all'",
        ..ARGUMENT
    },
    Refusal {
        name: "state file refused",
        args: "@control --state-file {dir}/bad.state",
        code: 8,
        stopped: CONTROL_REFUSED,
        phrase: "the control plane refused to start: the persisted zone state at {dir}/bad.state \
                 could not be read",
        ..ARGUMENT
    },
    // A mistake on the command line alone, and yet exit 8 and not 2: the zone model finds it.
    Refusal {
        name: "zone declared twice",
        args: "@control --zone kitchen --zone kitchen",
        code: 8,
        stopped: CONTROL_REFUSED,
        phrase: "the control plane refused to start: the zone 'kitchen' was refused",
        ..ARGUMENT
    },
    Refusal {
        name: "control address taken",
        args: "--control-listen {tcp}",
        code: 8,
        stopped: CONTROL_REFUSED,
        phrase: "the control plane refused to start: the control channel address {tcp} could \
                 not be bound: Address already in use",
        ..ARGUMENT
    },
    Refusal {
        name: "control address is none",
        args: "--control-listen nowhere",
        code: 8,
        stopped: CONTROL_REFUSED,
        phrase: "the control plane refused to start: the control channel address nowhere could \
                 not be bound",
        ..ARGUMENT
    },
    // --- the identity -----------------------------------------------------------
    Refusal {
        name: "no identity",
        stopped: Some("chorus-server: stopped reason=no-identity chunks_sent=0 played=0"),
        phrase: "configuration refused: this server has no identity to present",
        ..ARGUMENT
    },
    // From here on a server with a control plane has already said it listens there: the control
    // socket is bound (and answers nobody) when the later refusals are found.
    Refusal {
        name: "no identity, with control",
        args: "@control",
        stopped: Some("chorus-server: stopped reason=no-identity chunks_sent=0 played=0"),
        phrase: "configuration refused: this server has no identity to present",
        reached: "control",
        ..ARGUMENT
    },
    Refusal {
        name: "empty server id",
        args: "@kept --server-id {empty}",
        stopped: IDENTITY_REFUSED,
        phrase: "configuration refused: --server-id is 1 to 255 bytes, not 0",
        ..ARGUMENT
    },
    Refusal {
        name: "identity directory cannot be made",
        args: "@control --identity-dir {dir}/plain-file/id",
        stopped: IDENTITY_REFUSED,
        phrase: "the server identity could not be loaded: {dir}/plain-file/id: ",
        reached: "control",
        ..ARGUMENT
    },
    Refusal {
        name: "key is no key",
        args: "--identity-dir {dir}/bad-key",
        stopped: IDENTITY_REFUSED,
        phrase: "bad-key/server.key is not a key: it must hold 64 hex digits",
        ..ARGUMENT
    },
    // The key is made before the pins are read, so this refusal leaves a new key behind.
    Refusal {
        name: "adoptions refused",
        args: "--identity-dir {dir}/bad-pins",
        stopped: IDENTITY_REFUSED,
        phrase: "the server identity could not be loaded: {dir}/bad-pins/adopted-endpoints: ",
        leaves: "bad-pins/server.key",
        ..ARGUMENT
    },
    // --- the other sockets and directories, each after the key was written -------
    Refusal {
        name: "advertise, port taken",
        args: "@control @kept --advertise",
        code: 9,
        stopped: Some("chorus-server: stopped reason=advertise-refused chunks_sent=0 played=0"),
        phrase: "this server could not advertise itself: binding UDP port 5353 for multicast \
                 DNS: Address already in use",
        reached: "control",
        leaves: "id id/server.key",
        ..ARGUMENT
    },
    Refusal {
        name: "upnp address taken",
        args: "@control @kept --slots 1 --players 1 --upnp --upnp-listen {tcp}",
        code: 10,
        stopped: UPNP_REFUSED,
        phrase: "the UPnP AV media renderers could not start: --upnp-listen {tcp}: Address \
                 already in use",
        reached: "control",
        leaves: "id id/server.key",
        ..ARGUMENT
    },
    Refusal {
        name: "upnp discovery port taken",
        args: "@control @kept --slots 1 --players 1 --upnp --upnp-listen 127.0.0.1:0 \
               --upnp-ssdp-port {udp-port}",
        code: 10,
        stopped: UPNP_REFUSED,
        phrase: "the UPnP AV media renderers could not start: the SSDP socket, UDP port \
                 {udp-port}: Address already in use",
        reached: "control",
        leaves: "id id/server.key",
        ..ARGUMENT
    },
    // The state file's directory holds the key; the state file itself is not written.
    Refusal {
        name: "soloist directory missing",
        args: "@control @relaxed --slots 1 --state-file {dir}/zones.state \
               --soloist-receivers 1 --soloist-dir {dir}/none",
        code: 11,
        stopped: Some("chorus-server: stopped reason=soloist-refused chunks_sent=0 played=0"),
        phrase: "the Soloist receivers could not start: the receiver directory '{dir}/none' \
                 cannot be read",
        reached: "control",
        leaves: "server.key",
        ..ARGUMENT
    },
    // --- the host contract ------------------------------------------------------
    // The server compares the limit it reads with what it wants before it asks the kernel, so
    // a lowered limit is refused for root too.
    Refusal {
        name: "memory lock denied",
        args: "@throwaway",
        limits: "ulimit -l 64",
        code: 3,
        stopped: Some("chorus-server: stopped reason=memory-lock-denied chunks_sent=0 played=0"),
        phrase: "host contract refused: locking audio-path memory was denied: the locked-memory \
                 limit read is 65536 bytes and 67108864 bytes were wanted",
        ..ARGUMENT
    },
    Refusal {
        name: "real-time denied",
        args: "@control @throwaway --no-lock-memory",
        limits: "ulimit -r 0",
        code: 3,
        stopped: Some("chorus-server: stopped reason=real-time-denied chunks_sent=0 played=0"),
        phrase: "host contract refused: the granted rtprio ceiling is 0",
        reached: "control",
        ..ARGUMENT
    },
    // --- the low-latency socket, once the audio thread is up -----------------------
    // An argument refused this late, after the identity and the host contract.
    Refusal {
        name: "tv latency refused",
        args: "@control @throwaway @relaxed --slots 1 --tv-latency-ms 1",
        stopped: Some("chorus-server: stopped reason=configuration-refused chunks_sent=0 played=0"),
        phrase: "configuration refused: argument '--tv-latency-ms' refused: a TV latency of \
                 1000000 ns is outside",
        reached: "control",
        ..ARGUMENT
    },
    Refusal {
        name: "low-latency port taken",
        args: "@control @throwaway @relaxed --slots 1 --low-latency-port {udp-port}",
        code: 4,
        stopped: BIND_FAILED,
        phrase: "the low-latency socket could not be bound: {udp}: Address already in use",
        reached: "control",
        ..ARGUMENT
    },
    Refusal {
        name: "low-latency address is none",
        args: "@control @throwaway @relaxed --slots 1 --listen nowhere",
        code: 4,
        stopped: BIND_FAILED,
        phrase: "the low-latency socket could not be bound: nowhere names no address",
        reached: "control",
        ..ARGUMENT
    },
    // --- the audio socket ---------------------------------------------------------
    // Looks like a bug, pinned as it is: the low-latency socket says `stopped
    // reason=bind-failed`, and the audio socket, with the same exit code, says no such line.
    Refusal {
        name: "listen address taken",
        args: "@throwaway @relaxed --listen {tcp}",
        code: 4,
        phrase: "the listen address could not be bound: {tcp}: Address already in use",
        reached: "starting",
        ..ARGUMENT
    },
    Refusal {
        name: "listen address taken, with slots",
        args: "@control @throwaway @relaxed --slots 1 --low-latency-port 0 --listen {tcp}",
        code: 4,
        phrase: "the listen address could not be bound: {tcp}: Address already in use",
        reached: "control low-latency starting",
        ..ARGUMENT
    },
    Refusal {
        name: "listen address is none",
        args: "@throwaway @relaxed --listen nowhere",
        code: 4,
        phrase: "the listen address could not be bound: nowhere: ",
        reached: "starting",
        ..ARGUMENT
    },
];

/// Arguments wrong in two ways: `first` is refused exactly as its own row above says, and
/// nothing is said of `later`.
struct Order {
    first: &'static str,
    later: &'static str,
    args: &'static str,
    limits: &'static str,
}

const fn order(first: &'static str, later: &'static str, args: &'static str) -> Order {
    Order {
        first,
        later,
        args,
        limits: "",
    }
}

/// Each refusal against the next one `main()` can reach, in its order.
const ORDER: &[Order] = &[
    order("help", "unknown argument", "--pretend --help"),
    order(
        "help",
        "stage-firmware without an image",
        "stage-firmware --help",
    ),
    // Arguments are read left to right, whichever is wrong.
    order(
        "unknown argument",
        "not a number",
        "--pretend --chunk-us many",
    ),
    order(
        "not a number",
        "unknown argument",
        "--chunk-us many --pretend",
    ),
    order(
        "unknown transport",
        "not a zone",
        "@control --zone Kitchen=carrier",
    ),
    // All of them are read before any two are held against each other.
    order("unknown argument", "no CPU time", "--rttime-us 0 --pretend"),
    order("no CPU time", "no clients", "--max-clients 0 --rttime-us 0"),
    order(
        "CPU time without a bound",
        "no clients",
        "--max-clients 0 --rttime-us 18446744073709551615",
    ),
    order(
        "no clients",
        "no control workers",
        "@control --control-workers 0 --max-clients 0",
    ),
    order(
        "no control workers",
        "too many slots",
        "@control --slots 33 --control-workers 0",
    ),
    order("too many slots", "slots without control", "--slots 33"),
    order(
        "slots without control",
        "firmware without control",
        "--firmware-dir {dir}/images --slots 1",
    ),
    order(
        "firmware without control",
        "mqtt without a broker",
        "--mqtt-user house --firmware-dir {dir}/images",
    ),
    order(
        "slots with group audio",
        "mqtt without a broker",
        "@control --mqtt-user house --slots 1 --group-audio den=127.0.0.1:1",
    ),
    order(
        "mqtt without a broker",
        "upnp flag without upnp",
        "--upnp-workers 2 --mqtt-user house",
    ),
    order(
        "upnp flag without upnp",
        "players without slots",
        "--players 1 --upnp-workers 2",
    ),
    order(
        "players without slots",
        "soloist flag without receivers",
        "--soloist-alarms --players 1",
    ),
    order(
        "soloist flag without receivers",
        "voice without control",
        "--voice-integration 192.0.2.10 --soloist-alarms",
    ),
    order(
        "voice without control",
        "announce without control",
        "--announce-origin http://192.0.2.10:8123 --voice-integration 192.0.2.10",
    ),
    order(
        "announce without control",
        "media loopback without players",
        "--media-allow-loopback --announce-origin http://192.0.2.10:8123",
    ),
    order(
        "media loopback without players",
        "two civil clocks",
        "--civil-time mon-07:00 --civil-time-from 2026-10-05T06:59:50Z --media-allow-loopback",
    ),
    order(
        "two civil clocks",
        "no event streams",
        "--event-streams 0 --civil-time mon-07:00 --civil-time-from 2026-10-05T06:59:50Z",
    ),
    // From here on, the order of main() itself.
    order(
        "no event streams",
        "mqtt password file missing",
        "@control --mqtt-broker 127.0.0.1:1 --mqtt-user house --mqtt-password-file {dir}/none \
         --event-streams 0",
    ),
    order(
        "mqtt password file missing",
        "unsupported sample format",
        "@control --mqtt-broker 127.0.0.1:1 --mqtt-user house --mqtt-password-file {dir}/none \
         --format pcm_s20le",
    ),
    order(
        "unsupported sample format",
        "unsupported rate",
        "--rate 4000 --format pcm_s20le",
    ),
    order(
        "unsupported rate",
        "unsupported channel count",
        "--channels 9 --rate 4000",
    ),
    order(
        "unsupported channel count",
        "chunk is no whole number of frames",
        "--chunk-us 1 --channels 9",
    ),
    order(
        "chunk is no whole number of frames",
        "no channel map",
        "--channels 5 --chunk-us 1",
    ),
    order(
        "no channel map",
        "chunk too large for a record",
        "--chunk-us 400000 --channels 5",
    ),
    order(
        "chunk too large for a record",
        "chirp configuration missing",
        "--source chirp --chunk-us 400000",
    ),
    order(
        "chirp configuration missing",
        "time zone file missing",
        "@control --tz {dir}/none.tz --source chirp",
    ),
    order(
        "chunk too large for a record",
        "source missing",
        "--source {dir}/none.pcm --chunk-us 400000",
    ),
    order(
        "source missing",
        "time zone file missing",
        "@control --tz {dir}/none.tz --source {dir}/none.pcm",
    ),
    order(
        "time zone file missing",
        "state file refused",
        "@control --state-file {dir}/bad.state --tz {dir}/none.tz",
    ),
    order(
        "state file refused",
        "control address taken",
        "--control-listen {tcp} --state-file {dir}/bad.state",
    ),
    order(
        "zone declared twice",
        "control address taken",
        "--control-listen {tcp} --zone kitchen --zone kitchen",
    ),
    order(
        "control address taken",
        "no identity",
        "--control-listen {tcp}",
    ),
    // Without a control plane the time zone is not looked at, wrong or not.
    order(
        "no identity",
        "time zone file missing",
        "--tz {dir}/none.tz",
    ),
    order("no identity", "empty server id", "--server-id {empty}"),
    order(
        "empty server id",
        "identity directory cannot be made",
        "--identity-dir {dir}/plain-file/id --server-id {empty}",
    ),
    order(
        "identity directory cannot be made",
        "advertise, port taken",
        "@control --advertise --identity-dir {dir}/plain-file/id",
    ),
    order(
        "advertise, port taken",
        "upnp address taken",
        "@control @kept --slots 1 --players 1 --upnp --upnp-listen {tcp} --advertise",
    ),
    order(
        "upnp address taken",
        "soloist directory missing",
        "@control @kept --slots 1 --players 1 --soloist-receivers 1 --soloist-dir {dir}/none \
         --upnp --upnp-listen {tcp}",
    ),
    Order {
        first: "soloist directory missing",
        later: "memory lock denied",
        args: "@control --slots 1 --state-file {dir}/zones.state --soloist-receivers 1 \
               --soloist-dir {dir}/none",
        limits: "ulimit -l 64",
    },
    Order {
        first: "memory lock denied",
        later: "real-time denied",
        args: "@throwaway",
        limits: "ulimit -l 64 && ulimit -r 0",
    },
    Order {
        first: "real-time denied",
        later: "tv latency refused",
        args: "@control @throwaway --no-lock-memory --slots 1 --tv-latency-ms 1",
        limits: "ulimit -r 0",
    },
    order(
        "tv latency refused",
        "low-latency port taken",
        "@control @throwaway @relaxed --slots 1 --low-latency-port {udp-port} --tv-latency-ms 1",
    ),
    order(
        "low-latency port taken",
        "listen address taken, with slots",
        "@control @throwaway @relaxed --slots 1 --listen {tcp} --low-latency-port {udp-port}",
    ),
];

/// One row's own directory, which is the server's working directory, and the ports it finds
/// taken: held open, never picked and let go. All of it goes when the row ends.
struct Scratch {
    dir: PathBuf,
    tcp: TcpListener,
    udp: UdpSocket,
}

impl Scratch {
    fn new() -> Scratch {
        let dir = std::env::temp_dir().join(common::fresh_id("chorus-startup-refusal"));
        fs::create_dir(&dir).expect("a directory of the row's own");
        let scratch = Scratch {
            dir,
            tcp: TcpListener::bind("127.0.0.1:0").expect("a loopback TCP port"),
            udp: UdpSocket::bind("127.0.0.1:0").expect("a loopback UDP port"),
        };
        for (file, text) in [
            ("plain-file", "neither a directory nor a time zone\n"),
            (
                "bad.state",
                "format = 1\nserial = 1\n\n[zone kitchen]\nname = K\n",
            ),
            ("bad-key/server.key", "no key\n"),
            ("bad-pins/adopted-endpoints", "no pin here\n"),
        ] {
            let path = scratch.dir.join(file);
            fs::create_dir_all(path.parent().expect("a parent")).expect("its directory");
            fs::write(path, text).expect("a file the server refuses");
        }
        scratch
    }

    /// `text` with what this scratch holds in place of the names in braces.
    fn fill(&self, text: &str) -> String {
        let udp = self.udp.local_addr().expect("its address");
        text.replace("{dir}", &self.dir.display().to_string())
            .replace("{tcp}", &self.tcp.local_addr().unwrap().to_string())
            .replace("{udp}", &udp.to_string())
            .replace("{udp-port}", &udp.port().to_string())
    }

    /// Everything under the directory: a file with its bytes, a directory with `None`.
    fn holds(&self) -> BTreeMap<String, Option<Vec<u8>>> {
        fn walk(top: &Path, dir: &Path, held: &mut BTreeMap<String, Option<Vec<u8>>>) {
            for entry in fs::read_dir(dir).expect("the row's directory is listed") {
                let path = entry.expect("an entry").path();
                let name = path.strip_prefix(top).unwrap().display().to_string();
                if path.is_dir() {
                    held.insert(name, None);
                    walk(top, &path, held);
                } else {
                    held.insert(name, Some(fs::read(&path).expect("a readable file")));
                }
            }
        }
        let mut held = BTreeMap::new();
        walk(&self.dir, &self.dir, &mut held);
        held
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The arguments one word of a row stands for.
fn expand(word: &str, scratch: &Scratch) -> Vec<String> {
    let words: &[&str] = match word {
        "{empty}" => &[""],
        "@control" => &["--control-listen", "127.0.0.1:0"],
        "@throwaway" => &["--ephemeral-identity"],
        "@kept" => &["--identity-dir", "{dir}/id"],
        // Past the host contract on any machine, to a port of the kernel's choosing.
        "@relaxed" => &[
            "--allow-non-realtime",
            "--no-lock-memory",
            "--listen",
            "127.0.0.1:0",
        ],
        _ => &[word],
    };
    words.iter().map(|w| scratch.fill(w)).collect()
}

/// Hold the multicast DNS port while one row runs. The server binds it without address reuse,
/// so it is refused whoever holds the port. The other test of this file may be holding it (the
/// gate gives each test a process of its own) and let go of it soon, so a taken port is tried
/// again; one still taken after 3 s belongs to another program of this machine, and `None`
/// leaves it there.
fn hold_mdns_port() -> Option<UdpSocket> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match UdpSocket::bind("0.0.0.0:5353") {
            Ok(socket) => return Some(socket),
            Err(e) if e.kind() != ErrorKind::AddrInUse => {
                panic!("the multicast DNS port can be neither held nor found taken: {e}")
            }
            Err(_) if Instant::now() >= deadline => return None,
            Err(_) => thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// What one start did. `code` is `None` when a signal ended it.
struct Ran {
    code: Option<i32>,
    killed: bool,
    out: String,
    err: String,
}

/// Start the server in `scratch`, and wait for it to end or kill it at [`LIMIT`].
fn start(args: &str, limits: &str, tz: &str, scratch: &Scratch) -> Ran {
    let server = env!("CARGO_BIN_EXE_chorus-server");
    let mut command = if limits.is_empty() {
        Command::new(server)
    } else {
        // bash, as in tools/refusals.sh: not every sh has `ulimit -r`.
        let mut shell = Command::new("bash");
        shell.args(["-c", &format!("{limits} && exec \"$0\" \"$@\""), server]);
        shell
    };
    let mut child = command
        .args(args.split_whitespace().flat_map(|w| expand(w, scratch)))
        .current_dir(&scratch.dir)
        .env("TZ", tz)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the server binary runs");
    fn read_all(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<String> {
        thread::spawn(move || {
            let mut said = Vec::new();
            let _ = pipe.read_to_end(&mut said);
            String::from_utf8_lossy(&said).into_owned()
        })
    }
    let out = read_all(child.stdout.take().expect("its standard output"));
    let err = read_all(child.stderr.take().expect("its standard error"));
    let deadline = Instant::now() + LIMIT;
    let mut killed = false;
    let status = loop {
        if let Some(status) = child.try_wait().expect("its status") {
            break status;
        }
        if Instant::now() >= deadline {
            killed = true;
            let _ = child.kill();
            break child.wait().expect("its status");
        }
        thread::sleep(Duration::from_millis(5));
    };
    Ran {
        code: status.code(),
        killed,
        out: out.join().expect("its standard output"),
        err: err.join().expect("its standard error"),
    }
}

/// Start the server with `args` and hold what it did to `row`; `not_said` is a phrase it must
/// not say. `None` when all of it holds, else what does not and everything the server printed.
fn wrong(row: &Refusal, args: &str, limits: &str, not_said: Option<&str>) -> Option<String> {
    let _mdns = args.contains("--advertise").then(hold_mdns_port);
    let scratch = Scratch::new();
    let before = scratch.holds();
    let ran = start(args, limits, row.tz, &scratch);
    let mut after = scratch.holds();
    let mut problems = Vec::new();

    if ran.killed {
        problems.push(format!("still running after {LIMIT:?}, killed"));
    } else if ran.code != Some(row.code) {
        problems.push(format!("exit {:?}, not {}", ran.code, row.code));
    }

    let stopped: Vec<&str> = [&ran.out, &ran.err]
        .into_iter()
        .flat_map(|said| said.lines())
        .filter(|line| line.contains("stopped reason="))
        .collect();
    if stopped != Vec::from_iter(row.stopped) {
        problems.push(format!("stopped lines {stopped:?}, not {:?}", row.stopped));
    }
    if ran.err.contains("stopped reason=") {
        problems.push("a stopped line on standard error".to_string());
    }

    let phrase = scratch.fill(row.phrase);
    let (right, other) = match row.stream {
        Stream::Out => (&ran.out, &ran.err),
        Stream::Err => (&ran.err, &ran.out),
    };
    if !right.contains(&phrase) {
        problems.push(format!("never said {phrase:?} where it should"));
    }
    if other.contains(&phrase) {
        problems.push(format!("said {phrase:?} on the wrong stream"));
    }
    if let Some(later) = not_said.map(|p| scratch.fill(p)) {
        if ran.out.contains(&later) || ran.err.contains(&later) {
            problems.push(format!("also said {later:?}, which comes later"));
        }
    }

    let reached: Vec<&str> = ran
        .out
        .lines()
        .filter_map(|line| MILESTONES.iter().find(|(_, said)| line.starts_with(said)))
        .map(|(name, _)| *name)
        .collect();
    if reached.join(" ") != row.reached {
        problems.push(format!("reached {reached:?}, not {:?}", row.reached));
    }

    for (name, held) in &before {
        if after.remove(name).as_ref() != Some(held) {
            problems.push(format!("changed or removed {name}"));
        }
    }
    let left = Vec::from_iter(after.into_keys()).join(" ");
    if left != row.leaves {
        problems.push(format!("left behind {left:?}, not {:?}", row.leaves));
    }

    (!problems.is_empty()).then(|| {
        format!(
            "  {}\n  arguments: {args}\n  standard output:\n{}\n  standard error:\n{}",
            problems.join("\n  "),
            ran.out,
            ran.err
        )
    })
}

/// Fail once, with every row that is wrong.
fn report(rows: usize, failed: &[String]) {
    assert!(
        failed.is_empty(),
        "{} of {rows} rows are wrong\n\n{}",
        failed.len(),
        failed.join("\n\n")
    );
}

#[test]
fn every_refusal_keeps_its_code_its_reason_and_its_words() {
    let failed: Vec<String> = REFUSALS
        .iter()
        .filter_map(|row| {
            let why = wrong(row, row.args, row.limits, None)?;
            Some(format!("{}:\n{why}", row.name))
        })
        .collect();
    report(REFUSALS.len(), &failed);
}

#[test]
fn of_two_problems_the_one_main_finds_first_is_the_one_reported() {
    let named = |name: &str| {
        REFUSALS
            .iter()
            .find(|row| row.name == name)
            .unwrap_or_else(|| panic!("no refusal is named {name:?}"))
    };
    let failed: Vec<String> = ORDER
        .iter()
        .filter_map(|pair| {
            let (first, later) = (named(pair.first), named(pair.later));
            let why = wrong(first, pair.args, pair.limits, Some(later.phrase))?;
            Some(format!("{}, then {}:\n{why}", pair.first, pair.later))
        })
        .collect();
    report(ORDER.len(), &failed);
}
