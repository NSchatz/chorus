//! Protocol v2 on the audio connection: who this server is, who it has
//! adopted, and the session each client connection runs before any audio.
//!
//! # Identity and adoption
//!
//! The server holds one long-term X25519 key, `server.key` in its identity
//! directory (64 hex digits and a newline, mode 0600, created from
//! `/dev/urandom` on first start and never printed), and the endpoints it has
//! adopted, `adopted-endpoints` beside it (the text form of
//! [`PinStore`], rewritten atomically after every adoption). The first
//! handshake under an endpoint id pins that endpoint's key; a later one under
//! the same id with another key is refused with `session_refused`
//! `key_changed` and surfaced by name, and the pin file is left as it was.
//! How many endpoints are adopted, and how fast, is bounded
//! ([`crate::newcomers`]); one that is adopted already is never held up by
//! that, nor by the file being written for another.
//!
//! # Where the handshake runs
//!
//! In the slot's reader thread ([`crate::clients`]), never in the acceptor, so
//! a slow or silent peer holds one slot for at most the handshake timeout and
//! never stalls an accept. The writer half waits for the [`Greeting`] the
//! reader hands it and sends nothing on the connection before then, so no
//! audio frame ever leaves this server outside a `secure_record`.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chorus_audio::StreamFormat as PcmFormat;
use chorus_control::catalog::Command;
use chorus_protocol::v2::adoption::{PinStore, Verdict};
use chorus_protocol::v2::negotiate::{default_preference, negotiate, Refusal, Source};
use chorus_protocol::v2::noise::{fingerprint, Keypair};
use chorus_protocol::v2::session::{
    accept, Identity, RecordSealer, SecureReader, SessionError, MAX_RECORD_PLAINTEXT,
};
use chorus_protocol::v2::{
    roles, Capabilities, ChannelPosition, Codec, Hello, Link, Message, MicGate, OutputDelay,
    StreamFormat, PROTOCOL_VERSION,
};
use chorus_schedule_runtime::Effect;

use crate::control::ControlState;
use crate::controller::ControllerAction;
use crate::firmware::Firmware;
use crate::linein::LineIns;
use crate::newcomers::{NotTaken, Pace, Refusals, MAX_ADOPTED, ONE_PER};
use crate::router::{Router, SessionStart};
use crate::stream::Fanout;
use crate::tvrelay::TvRelay;
use crate::voice::{RoomVoice, Voice};
use chorus_protocol::{CHUNK_HEADER_LEN, HEADER_LEN};

/// The file holding the server's long-term secret key.
pub const KEY_FILE: &str = "server.key";

/// The file holding the endpoints this server has adopted.
pub const ADOPTED_FILE: &str = "adopted-endpoints";

/// The id this server presents when `--server-id` is not given.
pub const DEFAULT_SERVER_ID: &str = "chorus-server";

/// How long a peer has to finish the handshake and send its `hello` and
/// `capabilities`.
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);

/// The read timeout the request reader runs with once the session is up: the
/// interval at which it looks up to see whether it is still wanted.
pub const STREAM_READ_TIMEOUT: Duration = Duration::from_millis(200);

/// 32 bytes from the kernel's random source.
pub fn random_32() -> io::Result<[u8; 32]> {
    let mut bytes = [0u8; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn parse_key_hex(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 {
        return None;
    }
    let mut key = [0u8; 32];
    for (i, k) in key.iter_mut().enumerate() {
        *k = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(key)
}

/// Read the long-term key at `path`, or create it from `/dev/urandom` with
/// mode 0600 if there is none. The secret is never printed.
pub fn load_or_create_key(path: &Path) -> io::Result<Keypair> {
    match fs::read_to_string(path) {
        Ok(text) => parse_key_hex(&text)
            .map(Keypair::from_secret)
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "{} is not a key: it must hold 64 hex digits and a newline",
                        path.display()
                    ),
                )
            }),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let secret = random_32()?;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path)?;
            file.write_all(format!("{}\n", hex(&secret)).as_bytes())?;
            file.sync_all()?;
            Ok(Keypair::from_secret(secret))
        }
        Err(e) => Err(e),
    }
}

/// Write `text` to `path` by writing a temporary beside it and renaming it
/// over the old one, so a reader never sees half a file.
pub fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    let mut temporary = PathBuf::from(path);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "pins".to_string());
    temporary.set_file_name(format!(".{}.writing", name));
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)
}

/// Where this server's identity lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentitySource {
    /// A directory holding `server.key` and `adopted-endpoints`.
    Directory(PathBuf),
    /// A key made for this process alone and an adoption store held in
    /// memory: for tests and throwaway runs, and asked for by name.
    Ephemeral,
}

/// Writes the store's text where it is kept, or says why it could not.
type Keep = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

/// The pins, and when the peer under each was last let in.
#[derive(Debug)]
struct Held {
    pins: PinStore,
    seen: BTreeMap<String, Instant>,
}

impl Held {
    /// Whether `id` was let in less than [`ONE_PER`] before `now`: a session
    /// of it may be starting, which nothing else shows yet.
    fn just_seen(&self, id: &str, now: Instant) -> bool {
        self.seen
            .get(id)
            .is_some_and(|at| now.saturating_duration_since(*at) < ONE_PER)
    }
}

/// The endpoints this server has adopted, and the file they persist to.
///
/// Two locks. Whoever changes the list holds `changing` until its write is
/// over; `held` is taken for a look or an insert in memory and never kept
/// across a write. So an endpoint on the list is answered while another's pin
/// is still being written. `changing` is taken before `held`, and the room
/// model's lock before either.
pub struct Adoptions {
    held: Mutex<Held>,
    changing: Mutex<Pace>,
    refusals: Mutex<Refusals>,
    keep: Keep,
}

impl fmt::Debug for Adoptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Adoptions")
            .field("held", &self.held)
            .finish_non_exhaustive()
    }
}

fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

impl Adoptions {
    fn kept_by(pins: PinStore, keep: Keep) -> Adoptions {
        Adoptions {
            held: Mutex::new(Held {
                pins,
                seen: BTreeMap::new(),
            }),
            changing: Mutex::new(Pace::default()),
            refusals: Mutex::new(Refusals::default()),
            keep,
        }
    }

    /// An empty store kept in memory only.
    pub fn in_memory() -> Adoptions {
        Adoptions::kept_by(PinStore::new(), Box::new(|_| Ok(())))
    }

    /// Load the store at `path`, or start an empty one if there is no file.
    pub fn load(path: &Path) -> Result<Adoptions, String> {
        let store = match fs::read_to_string(path) {
            Ok(text) => {
                PinStore::from_text(&text).map_err(|e| format!("{}: {}", path.display(), e))?
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => PinStore::new(),
            Err(e) => return Err(format!("{}: {}", path.display(), e)),
        };
        let path = path.to_path_buf();
        Ok(Adoptions::kept_by(
            store,
            Box::new(move |text| {
                write_atomically(&path, text).map_err(|e| format!("{}: {}", path.display(), e))
            }),
        ))
    }

    /// The store's verdict on a handshake, pinning a new id and persisting
    /// the pin before the session goes on. An id on the list is answered from
    /// memory, whatever becomes of the new ones; a new one is taken only when
    /// its time has come and there is a place for it.
    pub fn check(&self, id: &str, key: &[u8; 32]) -> Result<Verdict, NotTaken> {
        self.check_at(id, key, Instant::now())
    }

    fn check_at(&self, id: &str, key: &[u8; 32], now: Instant) -> Result<Verdict, NotTaken> {
        if let Some(verdict) = self.check_held(id, key, now) {
            return Ok(verdict);
        }
        let mut pace = locked(&self.changing);
        // Another session of the same id may have been taken meanwhile.
        if let Some(verdict) = self.check_held(id, key, now) {
            return Ok(verdict);
        }
        // The pace before the place: a full list is not looked through for a
        // place (`SessionContext::adopt`) more often than one may be taken.
        if !pace.allows(now) {
            return Err(NotTaken::TooMany);
        }
        let mut next = {
            let held = locked(&self.held);
            if held.pins.count() >= MAX_ADOPTED {
                return Err(NotTaken::ListFull);
            }
            held.pins.clone()
        };
        let verdict = next.check(id, key);
        if verdict == Verdict::Adopted {
            // A pin that could not be kept is not an adoption: the next
            // start would adopt whatever key came first.
            (self.keep)(&next.to_text()).map_err(|e| {
                NotTaken::NotSaved(format!(
                    "the adoption of {} could not be written to {}",
                    id, e
                ))
            })?;
            let mut held = locked(&self.held);
            held.pins.check(id, key);
            held.seen.insert(id.to_string(), now);
            pace.took(now);
        }
        Ok(verdict)
    }

    /// The verdict on an id that is on the list, `None` for a new one.
    fn check_held(&self, id: &str, key: &[u8; 32], now: Instant) -> Option<Verdict> {
        let mut held = locked(&self.held);
        if !held.pins.holds(id) {
            return None;
        }
        let verdict = held.pins.check(id, key);
        if verdict.admits() {
            held.seen.insert(id.to_string(), now);
        }
        Some(verdict)
    }

    /// Forget every id that `unclaimed` says nobody would miss, but for one
    /// that was let in less than a minute ago. Returns the ids that went.
    fn make_room(
        &self,
        now: Instant,
        unclaimed: impl Fn(&str) -> bool,
    ) -> Result<Vec<String>, String> {
        self.take_out(|held, id| !held.just_seen(id, now) && unclaimed(id))
    }

    /// Take every id that `goes` picks off the list, in one write, or none
    /// when that fails. Each is off the list from the moment it is picked, so
    /// that a session starting under it meanwhile waits for the outcome
    /// instead of being let in under a pin that is going. Returns the ids
    /// that went.
    fn take_out(&self, goes: impl Fn(&Held, &str) -> bool) -> Result<Vec<String>, String> {
        let _changing = locked(&self.changing);
        let mut held = locked(&self.held);
        let mut gone = held.pins.ids();
        gone.retain(|id| goes(&held, id));
        if gone.is_empty() {
            return Ok(gone);
        }
        let before = held.pins.clone();
        for id in &gone {
            held.pins.forget(id);
        }
        let text = held.pins.to_text();
        drop(held);
        let kept = (self.keep)(&text);
        let mut held = locked(&self.held);
        match kept {
            Ok(()) => {
                held.seen.retain(|id, _| !gone.contains(id));
                Ok(gone)
            }
            Err(e) => {
                held.pins = before;
                Err(e)
            }
        }
    }

    /// Count a new endpoint that was not taken. The line to log, once a burst.
    fn refused(&self, why: &NotTaken, peer: SocketAddr, id: &str, now: Instant) -> Option<String> {
        locked(&self.refusals).count(why, peer, id, now)
    }

    /// The Prometheus text of the new endpoints not taken (`GET /metrics`).
    pub fn metrics(&self) -> String {
        locked(&self.refusals).metrics()
    }

    /// Every id with a pinned key, in order, with the key's fingerprint.
    pub fn pins(&self) -> Vec<(String, String)> {
        let held = locked(&self.held);
        held.pins
            .ids()
            .into_iter()
            .filter_map(|id| held.pins.pinned(&id).map(|key| (id, fingerprint(&key))))
            .collect()
    }

    /// The owner's act (`speaker_forget`): forget this id entirely, so it is
    /// adopted afresh on its next handshake. The file is rewritten before the
    /// answer; when it cannot be, the pin is put back and the reason comes
    /// back, so a pin the disk still holds is never reported forgotten.
    /// `Ok(false)` where there was no pin.
    pub fn forget(&self, id: &str) -> Result<bool, String> {
        self.take_out(|_, pinned| pinned == id)
            .map(|gone| !gone.is_empty())
            .map_err(|e| format!("its pin could not be removed from {}", e))
    }

    /// The latest key change refused under each id since this store was loaded.
    pub fn key_changes(&self) -> Vec<chorus_protocol::v2::adoption::KeyChange> {
        locked(&self.held).pins.key_changes().to_vec()
    }
}

/// The explicit channel map for a channel count, or `None` for a count this
/// server has no layout for.
pub fn channel_map(channels: u16) -> Option<Vec<ChannelPosition>> {
    use ChannelPosition::*;
    Some(match channels {
        1 => vec![Mono],
        2 => vec![FrontLeft, FrontRight],
        3 => vec![FrontLeft, FrontRight, FrontCenter],
        4 => vec![FrontLeft, FrontRight, BackLeft, BackRight],
        6 => vec![
            FrontLeft,
            FrontRight,
            FrontCenter,
            LowFrequency,
            BackLeft,
            BackRight,
        ],
        8 => vec![
            FrontLeft,
            FrontRight,
            FrontCenter,
            LowFrequency,
            BackLeft,
            BackRight,
            SideLeft,
            SideRight,
        ],
        _ => return None,
    })
}

/// Why a stream this server was configured with cannot be offered in v2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfferRefused {
    /// The channel count has no layout.
    NoChannelMap {
        /// The configured channel count.
        channels: u16,
    },
    /// One `audio_chunk` frame is larger than a `secure_record` can carry.
    ChunkTooLarge {
        /// Bytes in one whole `audio_chunk` frame at this configuration.
        frame_len: usize,
        /// The configured chunk duration.
        chunk_us: u64,
    },
}

impl fmt::Display for OfferRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OfferRefused::NoChannelMap { channels } => write!(
                f,
                "{} channels has no channel map: protocol v2 announces every stream with one, \
                 and this server has layouts for 1, 2, 3, 4, 6 and 8 channels",
                channels
            ),
            OfferRefused::ChunkTooLarge {
                frame_len,
                chunk_us,
            } => write!(
                f,
                "a {} byte audio chunk does not fit a v2 record ({} bytes); shorten --chunk-us \
                 (now {})",
                frame_len, MAX_RECORD_PLAINTEXT, chunk_us
            ),
        }
    }
}

impl std::error::Error for OfferRefused {}

/// Bytes in one whole `audio_chunk` frame carrying `frames` frames.
pub fn audio_chunk_frame_len(format: &PcmFormat, frames: usize) -> usize {
    HEADER_LEN + CHUNK_HEADER_LEN + frames * format.frame_len()
}

/// What this server offers every endpoint: the configured stream, announced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// The stream format announcement.
    pub stream_format: StreamFormat,
    /// The output delay announced to every endpoint.
    pub output_delay_ns: u64,
    /// The software string in this server's `hello`.
    pub software: String,
}

impl Offer {
    /// The offer for the configured stream, refused by name when the channel
    /// count has no map.
    ///
    /// Every `audio_chunk` travels inside one `secure_record`, whose plaintext
    /// is at most [`MAX_RECORD_PLAINTEXT`] bytes of whole frames, so a chunk
    /// duration whose frame is larger is refused here rather than failing on
    /// the first chunk.
    pub fn new(format: &PcmFormat, chunk_us: u64) -> Result<Offer, OfferRefused> {
        let channel_map = channel_map(format.channels).ok_or(OfferRefused::NoChannelMap {
            channels: format.channels,
        })?;
        let frames = format.frames_in(chunk_us).unwrap_or(0);
        let frame_len = audio_chunk_frame_len(format, frames);
        if frame_len > MAX_RECORD_PLAINTEXT {
            return Err(OfferRefused::ChunkTooLarge {
                frame_len,
                chunk_us,
            });
        }
        let frames_per_chunk = frames as u32;
        Ok(Offer {
            stream_format: StreamFormat {
                codec: Codec::Pcm,
                sample_format: format.sample_format,
                sample_rate_hz: format.sample_rate_hz,
                channel_map,
                frames_per_chunk,
                codec_config: Vec::new(),
            },
            output_delay_ns: 0,
            software: format!("chorus-server {}", env!("CARGO_PKG_VERSION")),
        })
    }

    /// Whether an endpoint with these capabilities can play this stream, and
    /// if not, the reason by name and the negotiation's own sentence.
    ///
    /// The choice is `chorus_protocol::v2::negotiate`
    /// (`docs/decisions/0040-codec-negotiation.md`): the wired preference,
    /// since the endpoint's link is not known before its first telemetry, and
    /// PCM as the only codec this server can send today.
    pub fn negotiate(&self, caps: &Capabilities) -> Result<Codec, (&'static str, String)> {
        let f = &self.stream_format;
        let source = Source {
            sample_rate_hz: f.sample_rate_hz,
            channels: f.channel_map.len() as u8,
            sample_format: f.sample_format,
        };
        negotiate(
            &source,
            &default_preference(Link::Wired),
            &[Codec::Pcm],
            caps,
        )
        .map_err(|r| {
            let name = match r {
                Refusal::Rate { .. } => "rate-not-playable",
                Refusal::Channels { .. } => "too-many-channels",
                Refusal::SampleFormat { .. } => "sample-format-not-playable",
                Refusal::NoCommonCodec { .. } => "no-common-codec",
            };
            (name, r.to_string())
        })
    }

    /// What the writer sends first inside the session, in order.
    pub fn greeting(&self) -> Vec<Message> {
        vec![
            Message::Hello(Hello {
                protocol_version: PROTOCOL_VERSION,
                roles: 0,
                name: String::new(),
                software: self.software.clone(),
            }),
            Message::StreamFormat(self.stream_format.clone()),
            Message::OutputDelay(OutputDelay {
                delay_ns: self.output_delay_ns,
            }),
        ]
    }
}

/// Everything a slot needs to run a session: identity, adoptions, the offer
/// and where to say what happened.
pub struct SessionContext {
    /// This server's id and long-term key.
    pub identity: Identity,
    /// The endpoints it has adopted. Shared with the control plane, whose
    /// `speaker_forget` removes a pin (goal 14).
    pub adoptions: Arc<Adoptions>,
    /// The stream it offers.
    pub offer: Offer,
    /// Where status lines go (`key=value` lines, one per event).
    pub log: Box<dyn Fn(&str) + Send + Sync>,
    /// Called once per session that is up and negotiated, with the router's
    /// id for it and after it is attached to its fanout: the stream may start
    /// for it.
    pub on_session: Box<dyn Fn(u64) + Send + Sync>,
    /// `hello` messages received from endpoints inside sessions.
    pub hellos: AtomicU64,
    /// `telemetry` messages received from endpoints inside sessions.
    pub telemetry: AtomicU64,
    /// The control plane an endpoint's `controller_command` is applied
    /// through, or `None` when this server runs without one (the command is
    /// then refused by name).
    pub control: Option<Arc<ControlState>>,
    /// Which stream each session hears (`crate::router`): every session is
    /// registered with it once it is up, and leaves it when it ends.
    pub router: Arc<Router>,
    /// Where a source-role session's line-in goes (`crate::linein`), or
    /// `None` when this server plays no line-in (no control plane, or the
    /// one-stream shape): its source messages are then ignored, as before.
    pub line_ins: Option<Arc<LineIns>>,
    /// (goal 13) The TV relay a `low_latency_accept` (0x17) goes to
    /// (`crate::tvrelay`), or `None` when this server relays no TV (no
    /// line-ins): an accept is then ignored.
    pub tv_relay: Option<Arc<TvRelay>>,
    /// (goal 14) The firmware images and the installs in progress
    /// (`crate::firmware`), or `None` when this server runs no control plane
    /// (no command could start an install): an endpoint's `firmware_status`
    /// is then not read.
    pub firmware: Option<Arc<Firmware>>,
    /// What becomes of a voice endpoint's microphone audio (`crate::voice`):
    /// kept in memory only while its room has voice switched on and its gate
    /// is live, dropped and counted otherwise. Shared with the conductor,
    /// which sends `voice_control`.
    pub voice: Arc<Voice>,
}

impl fmt::Debug for SessionContext {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionContext")
            .field("id", &self.identity.id)
            .field("key", &fingerprint(&self.identity.keypair.public))
            .finish_non_exhaustive()
    }
}

impl SessionContext {
    /// A context that logs nowhere and signals nothing, for tests.
    pub fn quiet(identity: Identity, offer: Offer) -> SessionContext {
        SessionContext {
            identity,
            adoptions: Arc::new(Adoptions::in_memory()),
            offer,
            log: Box::new(|_| {}),
            on_session: Box::new(|_| {}),
            hellos: AtomicU64::new(0),
            telemetry: AtomicU64::new(0),
            control: None,
            router: Arc::new(Router::single(Arc::new(Fanout::new()))),
            line_ins: None,
            tv_relay: None,
            firmware: None,
            voice: Arc::new(Voice::new()),
        }
    }

    /// The verdict on a handshake at `now`. When the list is full, the
    /// speakers nobody would miss (`Zones::speaker_unclaimed`, and no session)
    /// go first, their records with their pins, and only if that makes no
    /// place is a new one refused. A server with no control plane has nobody
    /// to say which those are, and drops none.
    fn adopt(&self, id: &str, key: &[u8; 32], now: Instant) -> Result<Verdict, NotTaken> {
        let verdict = self.adoptions.check_at(id, key, now);
        let (Err(NotTaken::ListFull), Some(control)) = (&verdict, &self.control) else {
            return verdict;
        };
        let sessions = self.router.sessions();
        let mut dropped = Ok(Vec::new());
        control.runtime(|zones| {
            dropped = self.adoptions.make_room(now, |id| {
                zones.speaker_unclaimed(id) && !sessions.iter().any(|s| s.endpoint == id)
            });
            let gone = dropped.as_deref().unwrap_or_default();
            for speaker in gone {
                // Refused for a pin the room model never listed, which has
                // no record to go with it.
                let _ = zones.apply(&Command::SpeakerForget {
                    speaker: speaker.clone(),
                });
            }
            if gone.is_empty() {
                Vec::new()
            } else {
                vec![Effect::Persist]
            }
        });
        match dropped {
            Ok(ids) if ids.is_empty() => verdict,
            Ok(ids) => {
                self.say(&format!(
                    "speakers dropped count={} reason=speaker-list-full detail=\"each was unnamed, \
                     in no room and not connected; one that comes back is adopted again\"",
                    ids.len()
                ));
                self.adoptions.check_at(id, key, now)
            }
            Err(e) => Err(NotTaken::NotSaved(format!(
                "no place could be made on the full list of speakers: {}",
                e
            ))),
        }
    }

    /// Where a session that just came up starts, and what its greeting tells
    /// it: from the room model when this server runs a control plane, else
    /// the one stream and nothing more (there is no room to have a volume).
    pub fn start_for(&self, greeting: &Greeting) -> SessionStart {
        let start = match &self.control {
            Some(control) => {
                control.session_start(&greeting.endpoint_id, greeting.roles, self.router.idle())
            }
            None => SessionStart {
                route: self.router.idle(),
                ..SessionStart::default()
            },
        };
        SessionStart {
            visualizer_bands: greeting.visualizer_bands,
            ..start
        }
    }

    /// (goal 14) Tell the control plane a session is up, before it is given
    /// its start: the speaker is listed if this is the first the server has
    /// seen of it, and marked present (in its assigned room, if it has one).
    pub fn session_up(&self, greeting: &Greeting) {
        if let Some(control) = &self.control {
            for line in control.speaker_session_up(
                &greeting.endpoint_id,
                &greeting.key,
                &greeting.software,
                greeting.roles,
            ) {
                self.say(&line);
            }
        }
    }

    /// (goal 14) Tell the control plane a session has ended. `session` is
    /// the router's id for it: an install travelling in it ends with it and
    /// is shown `interrupted` (`crate::firmware`: never resumed).
    pub fn session_down(&self, endpoint_id: &str, session: u64) {
        // Its microphone buffer is wiped with it, and its gate is no longer
        // the room's word unless another session of the endpoint is live.
        // The room model is told before the line is said, as for a gate.
        let (still_live, line) = self.voice.session_down(session);
        if let Some(control) = &self.control {
            control.speaker_mic_gate(endpoint_id, still_live);
        }
        if let Some(line) = line {
            self.say(&line);
        }
        if let Some(control) = &self.control {
            if let Some(speaker) = self.firmware.as_ref().and_then(|f| f.session_down(session)) {
                control.firmware_interrupted(&speaker);
            }
            control.speaker_session_down(endpoint_id);
        }
    }

    /// (goal 14) What the session's reader does every time it looks up from
    /// its socket: top up the transfer travelling in this session, if any
    /// (`crate::firmware::Firmware::pump`; never blocks, takes no lock when
    /// there is none).
    pub fn pump_firmware(&self, session: u64) {
        if let Some(firmware) = &self.firmware {
            firmware.pump(session);
        }
    }

    fn say(&self, line: &str) {
        (self.log)(line)
    }
}

/// What the reader hands the writer once a session is up.
pub struct Greeting {
    /// Seals everything the writer sends.
    pub sealer: RecordSealer,
    /// The first messages inside the session: the offer's, then (with a
    /// control plane) the room's `room_volume` for a player and its
    /// `controller_state` for a controller, before the first audio
    /// (docs/decisions/0074-*).
    pub messages: Vec<Message>,
    /// The endpoint's authenticated id.
    pub endpoint_id: String,
    /// The roles its `hello` declared.
    pub roles: u16,
    /// The most visualizer bands its `capabilities` asked for (0 to 64,
    /// validated by the decoder); what its `visualizer_frame`s carry.
    pub visualizer_bands: u8,
    /// Its `capabilities.features` (goal 13: `low_latency`).
    pub features: u8,
    /// (goal 14) The software string its `hello` named.
    pub software: String,
    /// (goal 14) The fingerprint of its authenticated key.
    pub key: String,
}

/// The session the reader runs its requests over.
pub type SessionReader<'a> = SecureReader<&'a TcpStream>;

fn refusal_reason(e: &SessionError) -> &'static str {
    match e {
        SessionError::PeerSpeaksV1 { .. } => "protocol-v1",
        SessionError::UnsupportedVersion { .. } => "unsupported-version",
        SessionError::Refused { .. } => "refused-by-peer",
        SessionError::KeyChanged(_) => "key-changed",
        SessionError::Removed { .. } => "removed",
        SessionError::NotTaken { .. } => "not-taken",
        SessionError::Noise(_) => "handshake-failed",
        SessionError::Protocol(_) => "handshake-failed",
        SessionError::NoV2Answer(_) => "no-answer",
        SessionError::Io(e)
            if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut =>
        {
            "handshake-timeout"
        }
        SessionError::Io(_) => "handshake-io",
    }
}

/// Run the server's side of a session on `source`: the handshake with
/// adoption, then the endpoint's `hello` and `capabilities`, then the
/// negotiation. On success the connection's read timeout is back to
/// [`STREAM_READ_TIMEOUT`] and the caller gets the reader to serve requests
/// over and the greeting for the writer. Every failure has been logged by
/// name and the caller only has to close.
pub fn establish<'a>(
    source: &'a TcpStream,
    peer: SocketAddr,
    ctx: &Arc<SessionContext>,
) -> Option<(SessionReader<'a>, Greeting)> {
    let _ = source.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
    let ephemeral = match random_32() {
        Ok(bytes) => Keypair::from_secret(bytes),
        Err(e) => {
            ctx.say(&format!(
                "client refused peer={} reason=no-randomness detail=\"{}\"",
                peer, e
            ));
            return None;
        }
    };
    let mut adoption_failure = None;
    let mut stream = source;
    let established = accept(&mut stream, &ctx.identity, ephemeral, |id, key| {
        match ctx.adopt(id, key, Instant::now()) {
            Ok(v) => v,
            Err(why) => {
                let verdict = why.verdict();
                adoption_failure = Some((id.to_string(), why));
                verdict
            }
        }
    });
    let established = match established {
        Ok(e) => e,
        Err(e) => {
            if let Some((id, why)) = adoption_failure {
                if let Some(line) = ctx.adoptions.refused(&why, peer, &id, Instant::now()) {
                    ctx.say(&line);
                }
            } else if let SessionError::KeyChanged(change) = &e {
                ctx.say(&format!(
                    "endpoint key changed id={} pinned={} offered={}; refused",
                    change.id, change.pinned, change.offered
                ));
                // And where the app reads it (goal 14): the state message's
                // `key_changes`. The pin is not moved by this or anything
                // but the owner's `speaker_forget`.
                if let Some(control) = &ctx.control {
                    control.speaker_key_changed(&change.id, &change.pinned, &change.offered);
                }
            } else {
                ctx.say(&format!(
                    "client refused peer={} reason={} detail=\"{}\"",
                    peer,
                    refusal_reason(&e),
                    e
                ));
            }
            return None;
        }
    };
    let key = fingerprint(&established.peer_key);
    if established.verdict == Verdict::Adopted {
        ctx.say(&format!(
            "endpoint adopted id={} key={}",
            established.peer_id, key
        ));
    }
    let mut reader = SecureReader::new(source, established.opener);
    let mut hello = None;
    let mut caps = None;
    while hello.is_none() || caps.is_none() {
        match reader.next_message() {
            Ok(Message::Hello(h)) if hello.is_none() => hello = Some(h),
            Ok(Message::Capabilities(c)) if caps.is_none() => caps = Some(c),
            Ok(other) => {
                ctx.say(&format!(
                    "client refused peer={} id={} reason=no-hello-and-capabilities \
                     detail=\"expected hello and capabilities, got {}\"",
                    peer,
                    established.peer_id,
                    other.message_type().name()
                ));
                return None;
            }
            Err(e) => {
                let reason = if e.kind() == io::ErrorKind::WouldBlock
                    || e.kind() == io::ErrorKind::TimedOut
                {
                    "handshake-timeout"
                } else {
                    "handshake-io"
                };
                ctx.say(&format!(
                    "client refused peer={} id={} reason={} detail=\"waiting for hello and \
                     capabilities: {}\"",
                    peer, established.peer_id, reason, e
                ));
                return None;
            }
        }
    }
    let (hello, caps) = match (hello, caps) {
        (Some(h), Some(c)) => (h, c),
        _ => return None,
    };
    ctx.hellos.fetch_add(1, Ordering::Relaxed);
    if let Err((reason, detail)) = ctx.offer.negotiate(&caps) {
        ctx.say(&format!(
            "client refused peer={} id={} reason={} detail=\"{}\"",
            peer, established.peer_id, reason, detail
        ));
        return None;
    }
    let _ = source.set_read_timeout(Some(STREAM_READ_TIMEOUT));
    let f = &ctx.offer.stream_format;
    ctx.say(&format!(
        "client session peer={} id={} key={} verdict={} roles={} software=\"{}\" codec=pcm \
         rate_hz={} channels={} sample_format={} visualizer_bands={}",
        peer,
        established.peer_id,
        key,
        if established.verdict == Verdict::Adopted {
            "adopted"
        } else {
            "known"
        },
        hello.roles,
        hello.software,
        f.sample_rate_hz,
        f.channel_map.len(),
        f.sample_format.name(),
        caps.visualizer_bands
    ));
    // What the endpoint says from now on (its telemetry, a later hello) is
    // counted; none of it reaches the v1 request reader.
    let counting = Arc::clone(ctx);
    reader.set_handler(Box::new(move |m| count(&counting, &m)));
    Some((
        reader,
        Greeting {
            sealer: established.sealer,
            messages: ctx.offer.greeting(),
            endpoint_id: established.peer_id,
            roles: hello.roles,
            visualizer_bands: caps.visualizer_bands,
            features: caps.features,
            software: hello.software,
            key,
        },
    ))
}

fn count(ctx: &SessionContext, m: &Message) {
    match m {
        Message::Telemetry(_) => {
            ctx.telemetry.fetch_add(1, Ordering::Relaxed);
        }
        Message::Hello(_) => {
            ctx.hellos.fetch_add(1, Ordering::Relaxed);
        }
        _ => {}
    }
}

/// From now on, route what the endpoint of `greeting` says: counted as
/// [`establish`] counts it, and each `controller_command` applied through
/// the control plane ([`ControlState::controller`], which translates it with
/// `crate::controller::translate` and applies it with the zones' own checks)
/// and answered with a `controller_state` on the endpoint's own outbound
/// queue, through the router so the conductor's pushes are deduped against
/// it (`session` is the router's id for this session; docs/protocol.md "The
/// four roles": only to a peer that declared the controller role). A command
/// from a peer that did not declare the role, or with no control plane to
/// apply it, is refused by name in the log and changes nothing.
pub fn route_controller(
    reader: &mut SessionReader<'_>,
    ctx: &Arc<SessionContext>,
    greeting: &Greeting,
    session: u64,
) {
    let ctx = Arc::clone(ctx);
    let endpoint = greeting.endpoint_id.clone();
    let is_controller = greeting.roles & roles::CONTROLLER != 0;
    let is_source = greeting.roles & roles::SOURCE != 0;
    // (voice, P8) Known to the intake from here on, with or without the
    // voice role: one that did not declare it is refused by name, once.
    ctx.voice
        .session_up(session, &endpoint, greeting.roles & roles::VOICE != 0);
    // (goal 14) Only an endpoint that declared the `ota` feature is read
    // for its firmware, and only such a one is ever offered an image.
    let takes_updates = greeting.features & chorus_protocol::v2::features::OTA != 0;
    reader.set_handler(Box::new(move |m| {
        count(&ctx, &m);
        // (goal 15) The endpoint's report is kept as its latest, for
        // `GET /metrics`. Kept beside the room model: no state is published.
        if let Message::Telemetry(report) = &m {
            if let Some(control) = ctx.control.as_ref() {
                control.telemetry_reported(&endpoint, report);
            }
            return;
        }
        // An endpoint's firmware state (goal 14): the acknowledgement that
        // moves its transfer on, and what the control plane shows of it.
        if let Message::FirmwareStatus(status) = &m {
            if let (true, Some(firmware), Some(control)) =
                (takes_updates, ctx.firmware.as_ref(), ctx.control.as_ref())
            {
                let report = firmware.status(session, &endpoint, status);
                control.firmware_reported(&endpoint, &report);
            }
            return;
        }
        // A source's offer and its started input's format (ADR 0066) go to
        // the line-ins (`crate::linein`); its chunks arrive on the v1 path,
        // through `read_requests_and_upstream`.
        if let (true, Some(line_ins)) = (is_source, ctx.line_ins.as_ref()) {
            match &m {
                Message::SourceOffer(offer) => {
                    line_ins.offer(&endpoint, session, offer);
                    return;
                }
                Message::StreamFormat(format) => {
                    line_ins.stream_format(session, format);
                    return;
                }
                _ => {}
            }
        }
        // A voice endpoint's gate and its microphone audio (P8, ADR 0166).
        // The audio goes to `crate::voice` and nowhere else: it is never an
        // `audio_chunk`, so nothing that plays a source can be handed it
        // (I4), and what is said of it is a count.
        match &m {
            Message::MicState(state) => {
                let live = state.gate == MicGate::Live;
                match ctx.voice.gate(session, live) {
                    Some((changed, line)) => {
                        // The room model first, the line second: whoever
                        // reads the line finds the room's `mic_muted`
                        // already following the gate it names.
                        if let (true, Some(control)) = (changed, ctx.control.as_ref()) {
                            control.speaker_mic_gate(&endpoint, live);
                        }
                        if let Some(line) = line {
                            ctx.say(&line);
                        }
                    }
                    None => ctx.say(&format!(
                        "voice mic id={} mic_state refused reason=no-voice-role",
                        endpoint
                    )),
                }
                return;
            }
            Message::MicAudio(frame) => {
                let room = ctx
                    .control
                    .as_ref()
                    .and_then(|control| control.voice_room(&endpoint));
                let room = room.as_ref().map(|(room, enabled)| RoomVoice {
                    room,
                    enabled: *enabled,
                });
                if let (_, Some(line)) = ctx.voice.audio(session, room, frame) {
                    ctx.say(&line);
                }
                return;
            }
            _ => {}
        }
        // A player's or a hub's answer to a low-latency offer (goal 13).
        if let Message::LowLatencyAccept(accept) = &m {
            if let Some(relay) = ctx.tv_relay.as_ref() {
                relay.accept(session, accept);
            }
            return;
        }
        let Message::ControllerCommand(command) = m else {
            return;
        };
        let refused = |reason: &str, detail: &str| {
            ctx.say(&format!(
                "controller refused id={} command={} reason={} detail=\"{}\"",
                endpoint,
                command.command.name(),
                reason,
                detail
            ))
        };
        if !is_controller {
            refused(
                "no-controller-role",
                "the endpoint's hello did not declare the controller role",
            );
            return;
        }
        let Some(control) = ctx.control.as_ref() else {
            refused(
                "no-control-plane",
                "this server runs without --control-listen, so it holds no zone to change",
            );
            return;
        };
        match control.controller(&endpoint, &command) {
            Ok(applied) => {
                let did = match &applied.action {
                    ControllerAction::Apply(_) => "applied".to_string(),
                    ControllerAction::Transport(request) => {
                        format!("transport-{:?}-waits-for-an-input", request).to_lowercase()
                    }
                };
                ctx.say(&format!(
                    "controller id={} zone={} command={} value={} target={} {} volume={} \
                     muted={} group={}",
                    endpoint,
                    applied.zone,
                    command.command.name(),
                    command.value,
                    if command.target.is_empty() {
                        "-"
                    } else {
                        &command.target
                    },
                    did,
                    applied.state.volume,
                    u8::from(applied.state.muted),
                    applied.state.group
                ));
                // Never blocks the reader on an endpoint that is not
                // reading; a state it misses is superseded by the next.
                let _ = ctx
                    .router
                    .push_controller_state(session, &applied.state, true);
            }
            Err(refusal) => refused(&refusal.field, &refusal.detail),
        }
    }));
}

/// Resolve the identity source from the flags: `--ephemeral-identity`, else
/// `--identity-dir`, else the directory of `--state-file`.
pub fn identity_source(
    identity_dir: Option<&str>,
    state_file: Option<&str>,
    ephemeral: bool,
) -> Option<IdentitySource> {
    if ephemeral {
        return Some(IdentitySource::Ephemeral);
    }
    if let Some(dir) = identity_dir {
        return Some(IdentitySource::Directory(PathBuf::from(dir)));
    }
    let state = Path::new(state_file?);
    let dir = match state.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    Some(IdentitySource::Directory(dir))
}

/// Load (or create) the identity and the adoption store.
pub fn load_identity(source: &IdentitySource, id: &str) -> Result<(Identity, Adoptions), String> {
    match source {
        IdentitySource::Ephemeral => {
            let secret = random_32().map_err(|e| format!("/dev/urandom: {}", e))?;
            Ok((
                Identity {
                    id: id.to_string(),
                    keypair: Keypair::from_secret(secret),
                },
                Adoptions::in_memory(),
            ))
        }
        IdentitySource::Directory(dir) => {
            if let Err(e) = fs::create_dir_all(dir) {
                return Err(format!("{}: {}", dir.display(), e));
            }
            let key_path = dir.join(KEY_FILE);
            let keypair = load_or_create_key(&key_path)
                .map_err(|e| format!("{}: {}", key_path.display(), e))?;
            let adoptions = Adoptions::load(&dir.join(ADOPTED_FILE))?;
            Ok((
                Identity {
                    id: id.to_string(),
                    keypair,
                },
                adoptions,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "chorus-server-session-{}-{}",
            name,
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_key_is_created_once_with_mode_0600_and_read_back_unchanged() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("key");
        let source = IdentitySource::Directory(dir.clone());
        let (first, _) = load_identity(&source, "s").unwrap();
        let mode = fs::metadata(dir.join(KEY_FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let text = fs::read_to_string(dir.join(KEY_FILE)).unwrap();
        assert_eq!(text.len(), 65);
        assert!(text.ends_with('\n'));
        let (second, _) = load_identity(&source, "s").unwrap();
        assert_eq!(first.keypair.public, second.keypair.public);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_adoption_is_persisted_and_a_changed_key_leaves_the_file_alone() {
        let dir = scratch("pins");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(ADOPTED_FILE);
        let a = Adoptions::load(&path).unwrap();
        assert_eq!(a.check("den", &[1; 32]).unwrap(), Verdict::Adopted);
        let written = fs::read_to_string(&path).unwrap();
        assert!(written.contains(" den\n"));
        let b = Adoptions::load(&path).unwrap();
        assert!(!b.check("den", &[2; 32]).unwrap().admits());
        assert_eq!(fs::read_to_string(&path).unwrap(), written);
        assert_eq!(b.key_changes().len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    /// A store that keeps every text it is asked to write.
    fn kept_in_a_list(pins: PinStore) -> (Adoptions, Arc<Mutex<Vec<String>>>) {
        let written = Arc::new(Mutex::new(Vec::new()));
        let list = Arc::clone(&written);
        let keep = move |text: &str| {
            locked(&list).push(text.to_string());
            Ok(())
        };
        (Adoptions::kept_by(pins, Box::new(keep)), written)
    }

    /// Thousands of new ids, at once and then for an hour: the list takes
    /// what it holds, is written once for each it took and stays small, and a
    /// speaker that was on it is let in all along.
    #[test]
    fn thousands_of_new_ids_fill_the_list_and_cost_no_more_than_that() {
        let (adoptions, written) = kept_in_a_list(PinStore::new());
        let start = Instant::now();
        assert_eq!(
            adoptions.check_at("den", &[1; 32], start),
            Ok(Verdict::Adopted)
        );
        for n in 0..5_000 {
            let new = adoptions.check_at(&format!("new-{n}"), &[2; 32], start);
            if n < MAX_ADOPTED - 1 {
                assert_eq!(new, Ok(Verdict::Adopted), "{n}");
            } else {
                assert_eq!(new, Err(NotTaken::TooMany), "{n}");
            }
            assert_eq!(
                adoptions.check_at("den", &[1; 32], start),
                Ok(Verdict::Known)
            );
        }
        for minute in 1..=60 {
            for n in 0..100 {
                let now = start + ONE_PER * minute;
                assert_eq!(
                    adoptions.check_at(&format!("later-{minute}-{n}"), &[2; 32], now),
                    Err(NotTaken::ListFull)
                );
            }
        }
        assert_eq!(adoptions.pins().len(), MAX_ADOPTED);
        let written = locked(&written);
        assert_eq!(written.len(), MAX_ADOPTED, "one write for each it took");
        let last = written.last().unwrap();
        assert_eq!(
            last.lines().count(),
            MAX_ADOPTED + 1,
            "a line each, a header"
        );
        assert!(last.contains(" den\n") && last.len() < 8 * 1024, "{last}");
    }

    /// A list of more than its bound, from before there was one, is read
    /// whole: everyone on it is known, and nobody new is taken.
    #[test]
    fn a_list_longer_than_its_bound_keeps_everyone_on_it() {
        let mut pins = PinStore::new();
        for n in 0..MAX_ADOPTED * 2 {
            pins.check(&format!("s-{n}"), &[1; 32]);
        }
        let (adoptions, written) = kept_in_a_list(pins);
        let now = Instant::now();
        for n in 0..MAX_ADOPTED * 2 {
            let known = adoptions.check_at(&format!("s-{n}"), &[1; 32], now);
            assert_eq!(known, Ok(Verdict::Known));
        }
        assert_eq!(
            adoptions.check_at("new", &[2; 32], now),
            Err(NotTaken::ListFull)
        );
        assert!(locked(&written).is_empty());
    }

    /// The write for a new speaker is held up half way; one that is on the
    /// list is answered meanwhile. (The 30 s are how long a store that waits
    /// takes to fail here; one that does not wait answers at once.)
    #[test]
    fn a_known_speaker_is_let_in_while_a_new_one_is_being_written() {
        let mut pins = PinStore::new();
        pins.check("den", &[1; 32]);
        let (at_the_write, writing) = mpsc::channel();
        let (finish, finished) = mpsc::channel::<()>();
        let finished = Mutex::new(finished);
        let adoptions = Arc::new(Adoptions::kept_by(
            pins,
            Box::new(move |_| {
                at_the_write.send(()).unwrap();
                let _ = locked(&finished).recv();
                Ok(())
            }),
        ));
        let now = Instant::now();
        let ask = |id: &'static str, key: [u8; 32]| {
            let adoptions = Arc::clone(&adoptions);
            let (answer, answered) = mpsc::channel();
            std::thread::spawn(move || answer.send(adoptions.check_at(id, &key, now)));
            answered
        };
        let new = ask("hall", [2; 32]);
        writing.recv().unwrap();
        let known = ask("den", [1; 32]).recv_timeout(Duration::from_secs(30));
        let waits = new.try_recv();
        finish.send(()).unwrap();
        assert_eq!(known, Ok(Ok(Verdict::Known)));
        assert_eq!(waits, Err(mpsc::TryRecvError::Empty));
        assert_eq!(new.recv().unwrap(), Ok(Verdict::Adopted));
    }

    /// A full disk: a new speaker is not taken, for as long as it lasts and
    /// by that name, whoever is on the list gets in, and once there is room
    /// the new one is taken at once.
    #[test]
    fn a_pin_that_cannot_be_written_takes_nobody_and_uses_up_no_turn() {
        let full = Arc::new(AtomicBool::new(false));
        let disk = Arc::clone(&full);
        let adoptions = Adoptions::kept_by(
            PinStore::new(),
            Box::new(move |_| {
                if disk.load(Ordering::SeqCst) {
                    return Err("/x/adopted-endpoints: no space left".to_string());
                }
                Ok(())
            }),
        );
        let now = Instant::now();
        assert_eq!(
            adoptions.check_at("den", &[1; 32], now),
            Ok(Verdict::Adopted)
        );
        full.store(true, Ordering::SeqCst);
        for _ in 0..MAX_ADOPTED * 2 {
            match adoptions.check_at("hall", &[2; 32], now) {
                Err(NotTaken::NotSaved(why)) => assert_eq!(
                    why,
                    "the adoption of hall could not be written to /x/adopted-endpoints: no space \
                     left"
                ),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(adoptions.check_at("den", &[1; 32], now), Ok(Verdict::Known));
        let refusal = adoptions.forget("den").unwrap_err();
        assert!(refusal.contains("could not be removed"), "{refusal}");
        assert_eq!(adoptions.check_at("den", &[1; 32], now), Ok(Verdict::Known));
        full.store(false, Ordering::SeqCst);
        assert_eq!(
            adoptions.check_at("hall", &[2; 32], now),
            Ok(Verdict::Adopted)
        );
    }

    /// A context over a room model with one room, whose list is full of
    /// speakers `s-0` and on that came, were listed and went again.
    fn a_full_house(start: Instant) -> (SessionContext, Arc<Mutex<Vec<String>>>) {
        let mut zones = chorus_control::zones::Zones::new("127.0.0.1:4010");
        zones
            .add(chorus_control::zones::Zone::new("kitchen"))
            .unwrap();
        let control = Arc::new(ControlState::new(zones, None));
        let (adoptions, written) = kept_in_a_list(PinStore::new());
        let adoptions = Arc::new(adoptions);
        assert!(control.adopt_through(Arc::clone(&adoptions)).is_empty());
        let (identity, _) = load_identity(&IdentitySource::Ephemeral, "s").unwrap();
        let offer = Offer::new(&PcmFormat::new(48_000, 2, "pcm_s16le").unwrap(), 20_000).unwrap();
        let ctx = SessionContext {
            adoptions,
            control: Some(control),
            ..SessionContext::quiet(identity, offer)
        };
        for n in 0..MAX_ADOPTED {
            let id = format!("s-{n}");
            assert_eq!(ctx.adopt(&id, &[1; 32], start), Ok(Verdict::Adopted));
            come_and_go(&ctx, &id);
        }
        (ctx, written)
    }

    fn come_and_go(ctx: &SessionContext, id: &str) {
        let control = ctx.control.as_ref().unwrap();
        control.speaker_session_up(id, "aaaa:bbbb:cccc:dddd", "sw 1", roles::PLAYER);
        control.speaker_session_down(id);
    }

    fn on_the_list(ctx: &SessionContext) -> Vec<String> {
        ctx.adoptions.pins().into_iter().map(|(id, _)| id).collect()
    }

    #[test]
    fn a_full_list_makes_a_place_by_dropping_only_whom_nobody_would_miss() {
        let start = Instant::now();
        let (ctx, written) = a_full_house(start);
        let control = ctx.control.as_ref().unwrap();
        for command in [
            r#"{"v":2,"t":"speaker_name","speaker":"s-0","name":"Den"}"#,
            r#"{"v":2,"t":"speaker_room","speaker":"s-1","room":"kitchen"}"#,
        ] {
            control.apply(command).unwrap();
        }
        // Connected, by either of the two that know.
        control.speaker_session_up("s-2", "aaaa:bbbb:cccc:dddd", "sw 1", roles::PLAYER);
        let (queue, _outbound) = mpsc::sync_channel(1);
        ctx.router
            .register("s-3", roles::PLAYER, queue, &SessionStart::default());
        let writes = locked(&written).len();

        // Everyone has only just come: nobody is dropped yet.
        let new = ctx.adopt("new-a", &[2; 32], start);
        assert_eq!(new, Err(NotTaken::TooMany));
        assert_eq!(on_the_list(&ctx).len(), MAX_ADOPTED);

        // A minute on there is a turn, and a place: `s-4` has just come back.
        let later = start + ONE_PER;
        assert_eq!(ctx.adopt("s-4", &[1; 32], later), Ok(Verdict::Known));
        assert_eq!(ctx.adopt("new-a", &[2; 32], later), Ok(Verdict::Adopted));
        assert_eq!(
            on_the_list(&ctx),
            ["new-a", "s-0", "s-1", "s-2", "s-3", "s-4"]
        );
        assert_eq!(
            locked(&written).len(),
            writes + 2,
            "one to drop, one to take"
        );
        // The app's list says the same: `new-a` is on it once it has a session.
        come_and_go(&ctx, "new-a");
        let state = control.encoded_state();
        for id in ["new-a", "s-0", "s-1", "s-2", "s-3", "s-4"] {
            assert!(
                state.contains(&format!(r#"{{"id":"{id}","name":"#)),
                "{state}"
            );
        }
        assert!(!state.contains(r#"{"id":"s-5","name":"#), "{state}");
        // One that was dropped comes back as it was: new, and taken.
        assert_eq!(
            ctx.adopt("s-5", &[1; 32], later + ONE_PER),
            Ok(Verdict::Adopted)
        );
    }

    #[test]
    fn a_list_full_of_named_speakers_takes_no_new_one_until_one_is_forgotten() {
        let start = Instant::now();
        let (ctx, written) = a_full_house(start);
        let control = ctx.control.as_ref().unwrap();
        for n in 0..MAX_ADOPTED {
            control
                .apply(&format!(
                    r#"{{"v":2,"t":"speaker_name","speaker":"s-{n}","name":"Speaker {n}"}}"#
                ))
                .unwrap();
        }
        let writes = locked(&written).len();
        let later = start + ONE_PER * 5;
        let peer: SocketAddr = "192.0.2.7:50000".parse().unwrap();
        let mut said = Vec::new();
        for n in 0..200 {
            let why = ctx.adopt(&format!("new-{n}"), &[2; 32], later).unwrap_err();
            assert_eq!(why, NotTaken::ListFull);
            said.extend(ctx.adoptions.refused(&why, peer, "new", later));
        }
        assert_eq!(said.len(), 1, "{said:?}");
        assert_eq!(locked(&written).len(), writes, "and nothing is written");
        assert!(control
            .metrics()
            .contains("chorus_adoptions_refused_total{reason=\"speaker-list-full\"} 200\n"));
        control
            .apply(r#"{"v":2,"t":"speaker_forget","speaker":"s-9"}"#)
            .unwrap();
        assert_eq!(ctx.adopt("new-0", &[2; 32], later), Ok(Verdict::Adopted));
    }

    #[test]
    fn every_supported_channel_count_has_an_explicit_map_and_others_are_refused() {
        for (n, names) in [
            (1u16, "MONO"),
            (2, "FL FR"),
            (3, "FL FR FC"),
            (4, "FL FR BL BR"),
            (6, "FL FR FC LFE BL BR"),
            (8, "FL FR FC LFE BL BR SL SR"),
        ] {
            let map = channel_map(n).unwrap();
            let got: Vec<&str> = map.iter().map(|p| p.name()).collect();
            assert_eq!(got.join(" "), names);
        }
        for n in [5u16, 7] {
            assert!(channel_map(n).is_none());
        }
    }

    #[test]
    fn a_chunk_that_does_not_fit_a_record_is_refused_at_startup_by_name() {
        // 8 kHz stereo pcm_s16le, 4 bytes a frame, and long chunks so the
        // numbers land in the window between the two bounds.
        let f = PcmFormat::new(8_000, 2, "pcm_s16le").unwrap();
        // 2.046 s is 16368 frames: 65472 bytes of PCM, a 65507 byte frame. It fits.
        assert!(Offer::new(&f, 2_046_000).is_ok());
        // 2.046875 s is 16375 frames: 65500 bytes of PCM, a 65532 byte
        // payload the v1 chunker accepts (its bound is 65535), and a 65535
        // byte frame a record does not carry. 2.1 s is past both bounds.
        for (chunk_us, want) in [(2_046_875u64, 65_535usize), (2_100_000, 67_235)] {
            match Offer::new(&f, chunk_us) {
                Err(OfferRefused::ChunkTooLarge { frame_len, .. }) => assert_eq!(frame_len, want),
                other => panic!("expected a refusal at {} us, got {:?}", chunk_us, other),
            }
        }
        let text = Offer::new(&f, 2_046_875).unwrap_err().to_string();
        assert!(
            text.starts_with(
                "a 65535 byte audio chunk does not fit a v2 record (65519 bytes); shorten --chunk-us"
            ),
            "{}",
            text
        );
    }

    #[test]
    fn negotiation_names_what_the_endpoint_cannot_play() {
        let offer = Offer::new(&PcmFormat::new(48_000, 2, "pcm_s16le").unwrap(), 20_000).unwrap();
        assert_eq!(offer.stream_format.frames_per_chunk, 960);
        let caps = Capabilities {
            codecs: Codec::Pcm.bit(),
            sample_formats: 0b111,
            max_channels: 8,
            sample_rates_hz: vec![44_100, 48_000],
            buffer_ms: 300,
            intrinsic_latency_ns: 0,
            led_count: 0,
            visualizer_bands: 0,
            features: 0,
        };
        assert!(offer.negotiate(&caps).is_ok());
        let no_rate = Capabilities {
            sample_rates_hz: vec![44_100],
            ..caps.clone()
        };
        assert_eq!(
            offer.negotiate(&no_rate).unwrap_err().0,
            "rate-not-playable"
        );
        let mono = Capabilities {
            max_channels: 1,
            ..caps.clone()
        };
        assert_eq!(offer.negotiate(&mono).unwrap_err().0, "too-many-channels");
        let no_s16 = Capabilities {
            sample_formats: 0b110,
            ..caps.clone()
        };
        assert_eq!(
            offer.negotiate(&no_s16).unwrap_err().0,
            "sample-format-not-playable"
        );
    }

    /// The Linux client lists FLAC and Opus once it decodes them (goal 6), and
    /// this server still sends only PCM: the negotiation picks from what the
    /// server can send, so a client that decodes more still gets PCM.
    #[test]
    fn an_endpoint_that_also_decodes_flac_and_opus_still_gets_pcm() {
        let offer = Offer::new(&PcmFormat::new(48_000, 2, "pcm_s16le").unwrap(), 20_000).unwrap();
        let caps = Capabilities {
            codecs: Codec::Pcm.bit() | Codec::Flac.bit() | Codec::Opus.bit(),
            sample_formats: 0b111,
            max_channels: 8,
            sample_rates_hz: vec![44_100, 48_000],
            buffer_ms: 300,
            intrinsic_latency_ns: 0,
            led_count: 0,
            visualizer_bands: 0,
            features: 0,
        };
        assert_eq!(offer.negotiate(&caps), Ok(Codec::Pcm));
    }
}
