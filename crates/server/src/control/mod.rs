//! The control channel: subscribers attach, commands apply, and the resulting
//! state goes to everybody.
//!
//! # Every thread this needs exists before the scheduling report
//!
//! This is the hazard `crates/server/src/main.rs` names in its own module
//! documentation and the one AC-12 is written about. `std::thread::spawn`
//! inherits the creating thread's scheduling policy, and
//! `deploy/run-server.sh` runs this binary with `--ulimit rtprio=20`, so a
//! control plane that spawned a thread per subscriber would be putting
//! real-time threads on a host that also runs Home Assistant and MQTT, none of
//! which the report the host contract is graded on had ever seen.
//!
//! So the shape here is `crates/server/src/clients.rs`'s shape, for the same
//! reason: a FIXED pool of worker threads, created before the report is taken,
//! each registering itself, and a connection arriving with every worker busy is
//! refused by name rather than served by a thread nobody declared. Two more
//! threads serve it, created with the pool: the **event writer**
//! (`crate::events`), which holds every `GET /api/events` stream so that a
//! subscriber costs no worker (audit finding B-5), and the **conductor**
//! (`crate::conductor`), which carries every change to the sessions it
//! concerns (`room_volume`, `controller_state`, which stream slot a session
//! hears). The whole process is `6 + 2N + M` threads with the control plane
//! on, against `3 + 2N` with it off, plus the TV relay's one with any
//! `--slots` (goal 13, `crate::tvrelay`) whatever their number, plus the MQTT
//! publisher's one with `--mqtt-broker` and none without (goal 15,
//! `crate::mqtt`), and
//! `crates/server/tests/control_thread_population.rs` grades that against
//! `/proc`.
//!
//! # It speaks HTTP, and why
//!
//! One port, three routes that matter: the page, `POST /api/command` carrying
//! one control message, and `GET /api/events`, which is a server-sent event
//! stream carrying one state message per change. A browser can open the last of
//! those with nothing but `EventSource`, and a shell script can open it with a
//! socket and a `GET` line, so THE UI AND THE VERIFICATION SCRIPTS ARE THE SAME
//! SUBSCRIBER. That is deliberate: a check that exercised a second, private
//! subscriber protocol would not be checking the thing the browser uses.
//!
//! `GET /api/controller-events` is the same subscriber for a different
//! payload: one `controller_event` message per controller command accepted (a
//! speaker's button press), nothing at the start and nothing replayed. An
//! event is not a state change, so it rides in no state message.
//!
//! The catalog is unchanged by that choice. `docs/control-plane.md` defines the
//! messages, `fixtures/control/` pins their bytes, and HTTP is the envelope
//! they arrive in.
//!
//! # What it is not
//!
//! There is no authentication, no authorisation and no TLS here, and the
//! listen address is configured rather than defaulted to anything reachable.
//! `docs/control-plane.md` says so out loud rather than leaving it to be
//! discovered.
//!
//! # Where the rest of it is
//!
//! This file holds [`ControlState`]. The request, the rules it is held to and
//! the response are in `http.rs`, the routes in `routes.rs`, the listener and
//! its workers in `plane.rs`, and what the conductor reads of the room model
//! in `snapshot.rs`.

use std::io;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use chorus_control::catalog::{decode_message, ControllerEvent, Refusal, VoiceRun, VoiceWake};
use chorus_control::fanout::ControlFanout;
use chorus_control::persist;
use chorus_control::rooms::{CivilTime, NowPlaying, Source};
use chorus_control::speakers::{KeyChange, NotListed, SpeakerNow};
use chorus_control::zones::Zones;
use chorus_control::Command;
use chorus_protocol::v2::{roles, ControllerCommand, ControllerState};
use chorus_schedule_runtime::Effect;

use crate::addressed::ControlHosts;
use crate::controller::{translate, ControllerAction};
use crate::events::EventStreams;
use crate::firmware::Firmware;
use crate::router::SessionStart;
use crate::session::Adoptions;
use crate::slot_table::SlotTable;

mod http;
mod plane;
mod routes;
mod snapshot;

pub use http::{KEEPALIVE, MAX_REQUEST_BYTES, REQUEST_DEADLINE, WRITE_TIMEOUT};
pub use plane::ControlPlane;
pub use routes::{VOICE_AUDIO_CONTENT_TYPE, VOICE_AUDIO_FORMAT};
pub use snapshot::{
    controller_state_of, fold_of, room_volume_of, sound_of, RoomView, SlotGroup, Snapshot,
};

/// Why the control channel could not start.
#[derive(Debug)]
pub enum ControlRefused {
    /// The configured address could not be bound, or was denied.
    Bind {
        /// The address that was asked for.
        address: String,
        /// What the operating system said.
        cause: io::Error,
    },
    /// The persisted state file could not be read, or is not this format.
    State {
        /// The file that was read.
        path: String,
        /// What was wrong with it.
        detail: String,
    },
    /// The zones named on the command line are not a set of zones.
    Zones {
        /// What was wrong.
        detail: String,
    },
}

impl std::fmt::Display for ControlRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ControlRefused::Bind { address, cause } => write!(
                f,
                "the control channel address {} could not be bound: {}. This server will not \
                 serve audio while reporting itself as controllable, so it is stopping instead",
                address, cause
            ),
            ControlRefused::State { path, detail } => write!(
                f,
                "the persisted zone state at {} could not be read: {}. Starting with defaults \
                 would silently discard whatever a person had already set, so it is stopping \
                 instead",
                path, detail
            ),
            ControlRefused::Zones { detail } => write!(f, "{}", detail),
        }
    }
}

impl std::error::Error for ControlRefused {}

/// The room model and the stream slots it is served on, under one lock so a
/// change and its slot plan commit together or not at all.
struct Held {
    zones: Zones,
    /// The stream slots (`--slots S`), or `None` in the one-stream shape,
    /// where every group is served the one stream and nothing needs a slot.
    slots: Option<SlotTable>,
}

/// Everything the control plane holds, shared by every worker.
pub struct ControlState {
    held: Mutex<Held>,
    fanout: Arc<ControlFanout>,
    /// The second fanout: one `controller_event` per controller command
    /// accepted, to every `GET /api/controller-events` stream. The same
    /// bounded queue and the same drop of a subscriber at its ceiling as the
    /// state's, and nothing kept: a broadcast with nobody attached is gone,
    /// so a stream opened afterwards is never sent a past press.
    presses: Arc<ControlFanout>,
    /// (voice, P8) The third fanout: one `voice_wake` per wake word heard,
    /// to every `GET /api/voice-events` stream, under the rules of the
    /// second: bounded, and nothing kept for a stream opened later.
    voice_events: Arc<ControlFanout>,
    /// (voice, P8) The voice path ([`ControlState::voice_through`]): where a
    /// `voice_start` opens a run and the reader of one is handed its audio.
    /// Unset, every `voice_start` is refused by name.
    voice: OnceLock<Arc<crate::voice::Voice>>,
    /// (voice, P8) The one address a run's audio is served to
    /// (`--voice-integration`, the home automation's own). Unset, no run
    /// opens, because nothing could read it.
    voice_integration: OnceLock<IpAddr>,
    /// The visualizer stream's tap (`crate::lights`), which the router owns:
    /// what a `GET /api/visualizer` stream subscribes to. Set once, at start.
    lights: OnceLock<Arc<crate::lights::LightTap>>,
    state_file: Option<PathBuf>,
    /// Commands applied since the process started.
    applied: AtomicU64,
    /// Commands refused since the process started.
    refused: AtomicU64,
    /// (ADR 0200) Whether a recording is being fitted now. The fit is the
    /// one piece of work on this listener that takes a core for a while, so
    /// one runs at a time and a second upload is refused `busy` by name.
    fitting: AtomicBool,
    /// Connections turned away because every worker was busy, and event
    /// streams turned away because every one the event writer may hold was
    /// held.
    turned_away: AtomicU64,
    /// The event streams the event writer holds, and how one is handed to it.
    events: EventStreams,
    /// Whom a request may be addressed to ([`ControlState::set_control_hosts`]).
    hosts: ControlHosts,
    /// Poked after every change, so the conductor carries it to the sessions
    /// it concerns. Bounded at one: a poke already waiting covers every
    /// change made before the conductor next looks.
    conductor_wake: SyncSender<()>,
    conductor_woken: Mutex<Option<Receiver<()>>>,
    /// Every person's command applied since the conductor last looked, in
    /// order: the schedule runtime is told of each (`on_command_applied`),
    /// and never of a change it made itself.
    applied_commands: Mutex<Vec<Command>>,
    /// What the page is served with, so the UI is one artifact and not three.
    ui: Ui,
    /// (goal 14) The pins the audio sessions adopt through, once the server
    /// has an identity ([`ControlState::adopt_through`]): `speaker_forget`
    /// removes a speaker's pin here, and nothing else in the control plane
    /// touches it.
    adoptions: OnceLock<Arc<Adoptions>>,
    /// (goal 14) The staged firmware images and the installs in progress,
    /// once the server has made them ([`ControlState::firmware_through`]):
    /// `firmware_install` starts a transfer here, inside the command's own
    /// commit, and nothing else in the control plane does.
    firmware: OnceLock<Arc<Firmware>>,
    /// (goal 15) Each speaker's latest `telemetry`, for `GET /metrics`
    /// (`crate::metrics`). Under its own lock and outside the room model: a
    /// report about once a second per speaker never fans a state out.
    telemetry: crate::metrics::TelemetryStore,
    /// (goal 15) Where accepted controller commands are left for the MQTT
    /// publisher, once the server has made one
    /// ([`ControlState::publish_events_through`]); empty with the publisher
    /// off, and then nothing is left anywhere.
    mqtt_events: OnceLock<crate::mqtt::EventTap>,
    /// (goal 16) How many network media players this server runs
    /// (`--players`; [`ControlState::set_players`]): a `take` whose source
    /// names a player it does not run is refused by name.
    players: AtomicUsize,
    /// (goal 17) The Soloist receivers' link ([`ControlState::soloist_through`]):
    /// where `soloist_restart` and `playback` go, and whose numbers the
    /// metrics endpoint prints. Unset on a server without
    /// `--soloist-receivers`.
    soloist: OnceLock<Arc<crate::soloist::Link>>,
    /// (goal 18) Who this server is, for `GET /api/server`
    /// ([`ControlState::set_server`]): its `id` and its version string.
    server: OnceLock<(String, String)>,
    /// (goal 18) What carries out an `announce`
    /// ([`ControlState::announce_through`]); a state without one refuses
    /// the command by name.
    announcer: OnceLock<Arc<crate::announce::Announcer>>,
    /// (room correction, ADR 0195) What carries out a `measure_sweep`
    /// ([`ControlState::measure_through`]); a state without one refuses the
    /// command by name.
    measurer: OnceLock<Arc<crate::measure::Measurer>>,
    /// What fetches a group's now-playing artwork for `GET /api/artwork`
    /// ([`ControlState::artwork_through`], `crate::artwork`); a state
    /// without one answers that route `503`.
    artwork: OnceLock<crate::artwork::Artwork>,
    /// What a test runs, once, between a state's encoding and its fanout.
    #[cfg(test)]
    before_broadcast: Mutex<Option<BeforeBroadcast>>,
}

#[cfg(test)]
type BeforeBroadcast = Box<dyn FnOnce(&ControlState) + Send>;

/// The files the browser is served: the page, what it loads, and the document
/// every region of the page links to. The document is served rather than only
/// committed, because a link to an explanation that answers 404 in a browser is
/// a link to nothing.
struct Ui {
    html: &'static str,
    tokens: &'static str,
    css: &'static str,
    js: &'static str,
    doc: &'static str,
}

impl ControlState {
    /// Build the shared state.
    pub fn new(zones: Zones, state_file: Option<PathBuf>) -> ControlState {
        let (conductor_wake, woken) = mpsc::sync_channel(1);
        ControlState {
            held: Mutex::new(Held { zones, slots: None }),
            fanout: Arc::new(ControlFanout::new()),
            presses: Arc::new(ControlFanout::new()),
            voice_events: Arc::new(ControlFanout::new()),
            voice: OnceLock::new(),
            voice_integration: OnceLock::new(),
            lights: OnceLock::new(),
            state_file,
            applied: AtomicU64::new(0),
            refused: AtomicU64::new(0),
            fitting: AtomicBool::new(false),
            turned_away: AtomicU64::new(0),
            events: EventStreams::new(crate::events::DEFAULT_EVENT_STREAMS),
            hosts: ControlHosts::default(),
            conductor_wake,
            conductor_woken: Mutex::new(Some(woken)),
            applied_commands: Mutex::new(Vec::new()),
            ui: Ui {
                html: include_str!("../ui/index.html"),
                tokens: include_str!("../ui/tokens.css"),
                css: include_str!("../ui/chorus.css"),
                js: include_str!("../ui/chorus.js"),
                doc: include_str!("../../../../docs/control-page.md"),
            },
            adoptions: OnceLock::new(),
            firmware: OnceLock::new(),
            telemetry: crate::metrics::TelemetryStore::new(),
            mqtt_events: OnceLock::new(),
            players: AtomicUsize::new(0),
            soloist: OnceLock::new(),
            server: OnceLock::new(),
            announcer: OnceLock::new(),
            measurer: OnceLock::new(),
            artwork: OnceLock::new(),
            #[cfg(test)]
            before_broadcast: Mutex::new(None),
        }
    }

    /// The names of `--control-host`: what this server answers to beside its
    /// addresses, local names and a reverse proxy's (`crate::addressed`).
    pub fn set_control_hosts(&mut self, listed: Vec<String>) {
        self.hosts = ControlHosts::new(listed);
    }

    /// (goal 18) Say who this server is: its stable `id`
    /// (`chorus_control::catalog::is_server_id`) and its version string.
    /// Called once, at start, before any request is served.
    pub fn set_server(&self, id: &str, software: &str) {
        let _ = self.server.set((id.to_string(), software.to_string()));
    }

    /// (goal 18) The `server` message `GET /api/server` answers with, or
    /// `None` on a state nobody gave an identity.
    pub fn server_info(&self) -> Option<String> {
        let (id, software) = self.server.get()?;
        let announce_origins = self
            .locked()
            .zones
            .announce_origins()
            .iter()
            .map(|origin| origin.literal())
            .collect();
        Some(
            chorus_control::catalog::ServerInfo {
                id: id.clone(),
                software: software.clone(),
                catalogs: chorus_control::catalog::IMPLEMENTED_VERSIONS.to_vec(),
                announce_origins,
            }
            .encode(),
        )
    }

    /// (goal 18) Carry out `announce` commands through `announcer`. Called
    /// once, at start, before any command is served.
    pub fn announce_through(&self, announcer: Arc<crate::announce::Announcer>) {
        let _ = self.announcer.set(announcer);
    }

    /// (goal 18) Whether the room model would let `url` be announced on
    /// `target` (`Zones::announce_check`).
    pub fn announce_check(&self, target: &str, url: &str) -> Result<(), Refusal> {
        self.locked().zones.announce_check(target, url)
    }

    /// (goal 18) The formed group an announcement to `target` would play in
    /// as things stand (`Zones::announce_group`).
    pub fn announce_group(&self, target: &str) -> Option<String> {
        self.locked().zones.announce_group(target)
    }

    /// (goal 18) The room model's half of starting an announcement
    /// (`Zones::announce_begin`), committed like a command: planned onto the
    /// stream slots (refused by name when none is free), persisted, fanned
    /// out and counted as applied. The schedule runtime is NOT told, as it
    /// is of a person's command: an announcement is temporary and puts back
    /// what it changed, so it ends no autoplay and detaches no room.
    pub fn announce_begin(
        &self,
        target: &str,
        player: Source,
        volume: Option<chorus_control::Volume>,
    ) -> Result<chorus_control::zones::Announced, Refusal> {
        let announced = {
            let mut held = self.locked();
            let mut announced = None;
            Self::commit(&mut held, |zones| {
                announced = Some(zones.announce_begin(target, player, volume)?);
                Ok(())
            })?;
            self.persist(&held.zones);
            self.applied.fetch_add(1, Ordering::Relaxed);
            self.publish(&held);
            announced
        };
        announced
            .ok_or_else(|| Refusal::rejected("t", "the announcement did not start".to_string()))
    }

    /// (ADR 0175) The rooms an announcement to `target` would be mixed over
    /// (`Zones::announce_over_rooms`), and what the group it would play in
    /// plays now (`Zones::announce_source`), read together.
    pub fn announce_over_plan(&self, target: &str) -> (Vec<String>, Option<Source>) {
        let held = self.locked();
        (
            held.zones.announce_over_rooms(target),
            held.zones.announce_source(target),
        )
    }

    /// (ADR 0175) The room model's half of starting an announcement that is
    /// mixed over what its rooms play (`Zones::announce_over_begin`),
    /// committed as [`ControlState::announce_begin`] is.
    pub fn announce_over_begin(
        &self,
        target: &str,
        volume: Option<chorus_control::Volume>,
    ) -> Result<chorus_control::zones::Announced, Refusal> {
        let announced = {
            let mut held = self.locked();
            let mut announced = None;
            Self::commit(&mut held, |zones| {
                announced = Some(zones.announce_over_begin(target, volume)?);
                Ok(())
            })?;
            self.persist(&held.zones);
            self.applied.fetch_add(1, Ordering::Relaxed);
            self.publish(&held);
            announced
        };
        announced
            .ok_or_else(|| Refusal::rejected("t", "the announcement did not start".to_string()))
    }

    /// (ADR 0175) Whether an announcement mixed over `rooms`, started in
    /// `group`, still has them (`Zones::announce_watch`).
    pub fn announce_watch(
        &self,
        rooms: &[String],
        group: &str,
    ) -> chorus_control::zones::AnnounceWatch {
        self.locked().zones.announce_watch(rooms, group)
    }

    /// (ADR 0175) Say which announcements are playing and how the last few
    /// ended (`Zones::set_announcements`): the announcer's hook. Fanned out
    /// only when something changed; nothing is persisted.
    pub fn set_announcements(
        &self,
        announcements: Vec<chorus_control::zones::Announcement>,
    ) -> bool {
        let mut held = self.locked();
        if !held.zones.set_announcements(announcements) {
            return false;
        }
        self.publish(&held);
        true
    }

    /// (goal 18) The end of an announcement: the group that plays `player`
    /// now, if one still does, goes back to `back` (to `none` when the room
    /// model refuses `back`), and every room in `volumes` (the room, the
    /// volume it had, the volume the announcement gave it) whose volume is
    /// still the announcement's goes back to the one it had, clamped like
    /// every volume. Never refused for want of a slot
    /// ([`ControlState::runtime`]). Returns what the group was put back on,
    /// or `None` when no group played the player any more.
    pub fn announce_end(
        &self,
        player: &Source,
        back: &Source,
        volumes: &[(String, chorus_control::Volume, chorus_control::Volume)],
    ) -> Option<Source> {
        let mut restored = None;
        self.runtime(|zones| {
            if let Some(group) = zones.source_group(player) {
                let source = match zones.set_group_source(&group, back.clone()) {
                    Ok(()) => back.clone(),
                    Err(_) => {
                        let _ = zones.set_group_source(&group, Source::None);
                        Source::None
                    }
                };
                restored = Some(source);
            }
            for (room, before, set) in volumes {
                if zones.zone(room).is_some_and(|z| z.volume == *set) {
                    let _ = zones.runtime_volume(room, *before);
                }
            }
            vec![Effect::Persist]
        });
        restored
    }

    /// (ADR 0195) Carry out `measure_sweep` commands through `measurer`.
    /// Called once, at start, before any command is served.
    pub fn measure_through(&self, measurer: Arc<crate::measure::Measurer>) {
        let _ = self.measurer.set(measurer);
    }

    /// (ADR 0195) Whether the room model would let a measurement sweep play
    /// in room `zone` (`Zones::measure_check`).
    pub fn measure_check(&self, zone: &str) -> Result<(), Refusal> {
        self.locked().zones.measure_check(zone)
    }

    /// (ADR 0200) Whether a recording made in room `zone` can be fitted
    /// now: the room exists, and its correction is not switched on with
    /// filters to apply, which would make the recording one of the corrected
    /// room. Nothing is changed.
    pub fn room_fit_check(&self, zone: &str) -> Result<(), crate::roomfit::Refused> {
        let held = self.locked();
        let Some(room) = held.zones.zone(zone) else {
            return Err(crate::roomfit::Refused::unknown_room(
                zone,
                &held.zones.zone_list(),
            ));
        };
        if room.room_eq.enabled && !room.room_eq.filters.is_empty() {
            return Err(crate::roomfit::Refused::correction_on(zone));
        }
        Ok(())
    }

    /// (ADR 0200) Fit one recording, one at a time: `None` when another is
    /// being fitted. The recording is `body`, borrowed for the fit and
    /// neither kept nor written anywhere.
    fn room_fit(
        &self,
        query: &crate::roomfit::Query,
        body: &[u8],
    ) -> Option<crate::roomfit::Outcome> {
        if self.fitting.swap(true, Ordering::AcqRel) {
            return None;
        }
        // The flag comes back however the fit ends, a panic included.
        struct Fitting<'a>(&'a AtomicBool);
        impl Drop for Fitting<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let _fitting = Fitting(&self.fitting);
        Some(crate::roomfit::fit(query, body))
    }

    /// (ADR 0195) The room model's half of starting a measurement sweep
    /// (`Zones::measure_begin`), committed like a command: persisted (the
    /// room's volume may have moved), fanned out and counted as applied.
    /// The schedule runtime is NOT told, as it is of a person's command: a
    /// sweep is temporary and puts back what it changed. Returns what the
    /// end puts back and the state, read under the same lock, which is the
    /// command's answer.
    pub fn measure_begin(
        &self,
        zone: &str,
        volume: Option<chorus_control::Volume>,
        lengths_ms: (u64, u64, u64),
    ) -> Result<(chorus_control::zones::Measured, String), Refusal> {
        let (measured, state) = {
            let mut held = self.locked();
            let mut measured = None;
            Self::commit(&mut held, |zones| {
                measured = Some(zones.measure_begin(zone, volume, lengths_ms)?);
                Ok(())
            })?;
            self.persist(&held.zones);
            self.applied.fetch_add(1, Ordering::Relaxed);
            (measured, self.publish(&held))
        };
        measured
            .map(|measured| (measured, String::clone(&state)))
            .ok_or_else(|| Refusal::rejected("t", "the sweep did not start".to_string()))
    }

    /// (ADR 0195) The end of measurement sweep `id` (`Zones::measure_end`):
    /// the state says how it ended and the room's volume goes back to
    /// `before` when it is still `set`. Never refused for want of a slot
    /// ([`ControlState::runtime`]). Whether anything changed.
    pub fn measure_end(
        &self,
        id: u64,
        how: chorus_control::zones::MeasurementState,
        reason: Option<String>,
        before: chorus_control::Volume,
        set: chorus_control::Volume,
    ) -> bool {
        let mut changed = false;
        self.runtime(|zones| {
            changed = zones.measure_end(id, how, reason, before, set);
            vec![Effect::Persist]
        });
        changed
    }

    /// (ADR 0195) The alarm ringing in room `zone`, if any
    /// (`Zones::measure_watch`).
    pub fn measure_watch(&self, zone: &str) -> Option<String> {
        self.locked().zones.measure_watch(zone)
    }

    /// (goal 17) This server runs Soloist receivers, reached through `link`:
    /// the state lists them from now on (every one `absent` until its
    /// supervisor connects), and `soloist_restart` and `playback` have
    /// somewhere to go. Called once, at start, before any command is served.
    pub fn soloist_through(&self, link: Arc<crate::soloist::Link>) {
        self.set_soloist(Some(link.initial_state()));
        let _ = self.soloist.set(link);
    }

    /// (goal 17) Say what the receivers are doing (`Zones::set_soloist`):
    /// the receiver manager's hook. Fanned out only when something changed;
    /// nothing is persisted.
    pub fn set_soloist(&self, soloist: Option<chorus_control::rooms::SoloistState>) -> bool {
        let mut held = self.locked();
        if !held.zones.set_soloist(soloist) {
            return false;
        }
        self.publish(&held);
        true
    }

    /// (goal 17) The server half of `soloist_restart` and `playback`, after
    /// the room model agreed: hand the command to the receiver manager.
    fn soloist_effects(&self, zones: &Zones, command: &Command) -> Result<(), Refusal> {
        let Some(link) = self.soloist.get() else {
            return Ok(());
        };
        match command {
            Command::SoloistRestart => link.restart(),
            Command::Playback { target, action } => {
                let group = zones.playback_group(target)?;
                if let Source::Soloist(id) = zones.source(&group) {
                    if let Some(receiver) = chorus_soloist::receiver_index(&id) {
                        link.playback(receiver, *action);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// (goal 16) Say how many network media players this server runs
    /// (`--players`): `p0` to `p<players-1>`. Called once, before any
    /// command is served.
    pub fn set_players(&self, players: usize) {
        self.players.store(players, Ordering::SeqCst);
    }

    /// (goal 16) How many players this server runs.
    pub fn players(&self) -> usize {
        self.players.load(Ordering::SeqCst)
    }

    /// Fetch now-playing artwork through `artwork` (`crate::artwork`): the
    /// server's fetch policy and the route's bounds. Called once, before any
    /// request is served.
    pub fn artwork_through(&self, artwork: crate::artwork::Artwork) {
        let _ = self.artwork.set(artwork);
    }

    /// (goal 16) The formed group playing `player:<id>` now, if one is: where
    /// the player's driver puts what it is playing, and how it learns that
    /// nobody plays it any more.
    pub fn player_group(&self, id: &str) -> Option<String> {
        self.locked().zones.player_group(id)
    }

    /// (goal 16) What `group`'s player source is playing now, as the room
    /// model holds it.
    pub fn now_playing(&self, group: &str) -> Option<NowPlaying> {
        self.locked().zones.now_playing(group).cloned()
    }

    /// (goal 16) Say what `group`'s player source is playing now, or (`None`)
    /// that nothing is known: the runtime hook a player's driver calls
    /// (`Zones::set_now_playing`). The state is fanned out, and the conductor
    /// woken (a controller is shown whether its room is paused), only when
    /// something changed; nothing is persisted, because nothing persisted
    /// moved. Refused by name for a group that is not formed or does not play
    /// a player source.
    pub fn set_now_playing(
        &self,
        group: &str,
        playing: Option<NowPlaying>,
    ) -> Result<bool, Refusal> {
        let mut held = self.locked();
        if !held.zones.set_now_playing(group, playing)? {
            return Ok(false);
        }
        self.publish(&held);
        Ok(true)
    }

    /// (goal 16) A `take` that names a player this server does not run is
    /// refused by name; which players exist is the runtime's to know, as the
    /// catalog says.
    fn player_exists(&self, command: &Command) -> Result<(), Refusal> {
        let Command::Take {
            source: Some(Source::Player(id)),
            ..
        } = command
        else {
            return Ok(());
        };
        let players = self.players();
        if crate::player::player_index(id, players).is_some() {
            return Ok(());
        }
        Err(Refusal::rejected(
            "source",
            format!(
                "there is no player '{}' on this server; its players are {}",
                id,
                crate::player::player_list(players)
            ),
        ))
    }

    /// (goal 15) Leave every accepted controller command at `tap` for the
    /// MQTT publisher (`crate::mqtt`). Called once, before any session
    /// exists.
    pub fn publish_events_through(&self, tap: crate::mqtt::EventTap) {
        let _ = self.mqtt_events.set(tap);
    }

    /// The fanout, for a caller that wants to report on it.
    pub fn fanout(&self) -> &Arc<ControlFanout> {
        &self.fanout
    }

    /// The state message as it stands, at the build's own catalog version.
    pub fn encoded_state(&self) -> String {
        self.locked().zones.encode_state()
    }

    /// The event streams the event writer holds (`crate::events`).
    pub fn events(&self) -> &EventStreams {
        &self.events
    }

    /// Hold at most `ceiling` event streams (`--event-streams`). Called once,
    /// before the event writer exists.
    pub fn set_event_streams(&mut self, ceiling: usize) {
        self.events = EventStreams::new(ceiling);
    }

    /// The visualizer stream's tap, stamped on `timeline`: from now on a
    /// `GET /api/visualizer` stream subscribes to it, and a new frame wakes
    /// the event writer. Called once, after [`ControlState::set_event_streams`]
    /// and before any thread runs.
    pub fn set_lights(
        &self,
        lights: Arc<crate::lights::LightTap>,
        timeline: chorus_audio::MonotonicTimeline,
    ) {
        lights.connect(timeline, self.events.waker());
        let _ = self.lights.set(lights);
    }

    /// The conductor's half of the wake, taken once by the conductor thread.
    pub fn take_conductor_wake(&self) -> Option<Receiver<()>> {
        lock(&self.conductor_woken).take()
    }

    /// Tell the conductor something may have changed. Never blocks: a poke
    /// already waiting covers this one.
    pub fn wake_conductor(&self) {
        let _ = self.conductor_wake.try_send(());
    }

    /// Fan a new state out: to every subscriber, to the event writer that
    /// writes their streams, and to the conductor that carries it to the
    /// audio sessions. Returns the state that was sent.
    ///
    /// It is called with the room model still held, which `held` is the proof
    /// of: states are then sent in the order of the changes that made them,
    /// and the last one a subscriber receives is the last one there was.
    /// Nothing here blocks or takes that lock again: the fanout's own lock is
    /// a leaf, and every send is a `try_send`.
    fn publish(&self, held: &Held) -> Arc<String> {
        let state = Arc::new(held.zones.encode_state());
        #[cfg(test)]
        self.run_before_broadcast();
        self.fanout.broadcast(Arc::clone(&state));
        self.events.wake();
        self.wake_conductor();
        state
    }

    #[cfg(test)]
    fn run_before_broadcast(&self) {
        let step = lock(&self.before_broadcast).take();
        if let Some(step) = step {
            step(self);
        }
    }

    /// Serve the room model on `slots` stream slots (`--slots S`, S > 0).
    ///
    /// Every group that needs a slot gets one, in the order its first room was
    /// configured; a group past the ceiling starts with its source set to
    /// `none` (no slot, its rooms hear silence) rather than the server
    /// refusing to start, and the groups that did are returned so the caller
    /// can say so. A person can give one a source again once a slot is free.
    pub fn serve_on_slots(&self, slots: usize) -> Vec<String> {
        let mut held = self.locked();
        let silenced: Vec<String> = SlotTable::needing(&held.zones)
            .into_iter()
            .skip(slots)
            .collect();
        for group in &silenced {
            let _ = held.zones.set_group_source(group, Source::None);
        }
        // At most `slots` groups need one now, so the plan fits.
        let table = SlotTable::new(slots)
            .plan(&held.zones)
            .unwrap_or_else(|_| SlotTable::new(slots));
        held.slots = Some(table);
        silenced
    }

    /// Every person's command applied since the last call, in order.
    pub fn take_applied(&self) -> Vec<Command> {
        std::mem::take(&mut *lock(&self.applied_commands))
    }

    /// Let the schedule runtime change the room model (`change` is one of
    /// its entry points over the zones), then plan the stream slots, persist
    /// when an effect asks to and fan the state out when anything changed.
    ///
    /// Unlike a person's command, a change the runtime makes is never refused
    /// for want of a slot (an alarm must not be lost to a full table): a
    /// group it would give a source with no slot free plays nothing instead
    /// (its source `none`), reported as a `Log` effect, the rule
    /// [`ControlState::serve_on_slots`] applies at start.
    pub fn runtime(&self, change: impl FnOnce(&mut Zones) -> Vec<Effect>) -> Vec<Effect> {
        let mut effects = {
            let mut held = self.locked();
            let before = held.zones.serial();
            let mut next = held.zones.clone();
            let mut effects = change(&mut next);
            if let Some(table) = &held.slots {
                let mut planned = table.plan(&next);
                // At most one group is silenced per pass, and there are
                // only so many groups.
                let mut guard = next.zones().len() + 1;
                while planned.is_err() && guard > 0 {
                    guard -= 1;
                    let Some(group) = SlotTable::needing(&next)
                        .into_iter()
                        .rev()
                        .find(|g| table.slot_of(g).is_none())
                    else {
                        break;
                    };
                    let _ = next.set_group_source(&group, Source::None);
                    effects.push(Effect::Log(format!(
                        "schedule group={} source=none outcome=no-free-slot slots={}",
                        group,
                        table.len()
                    )));
                    planned = table.plan(&next);
                }
                match planned {
                    Ok(t) => held.slots = Some(t),
                    // Nothing fits even so: leave the model as it was.
                    Err(_) => return effects,
                }
            }
            held.zones = next;
            if effects.contains(&Effect::Persist) {
                self.persist(&held.zones);
            }
            if held.zones.serial() != before {
                self.publish(&held);
            }
            effects
        };
        effects.retain(|e| *e != Effect::Persist);
        effects
    }

    /// The slot table, `slot=group` for every slot, for a status line; `None`
    /// in the one-stream shape.
    pub fn slots_report(&self) -> Option<String> {
        self.locked().slots.as_ref().map(SlotTable::report)
    }

    /// Say what civil time it is, which decides which quiet-hours windows are
    /// active (`Zones::set_civil_time`), and fan the result out when anything
    /// changed. The time is the caller's: this reads no clock. Returns whether
    /// anything changed.
    pub fn set_civil_time(&self, now: Option<CivilTime>) -> bool {
        let mut held = self.locked();
        if !held.zones.set_civil_time(now) {
            return false;
        }
        self.persist(&held.zones);
        self.publish(&held);
        true
    }

    /// Everything the conductor and a starting session need to know about the
    /// room model, read in one go under the lock.
    pub fn snapshot(&self) -> Snapshot {
        let held = self.locked();
        let zones = &held.zones;
        let rooms = zones
            .zones()
            .iter()
            .map(|z| RoomView {
                id: z.id.clone(),
                present: z.present.clone(),
                endpoints: z.endpoints.clone(),
                room_volume: room_volume_of(z),
                sounds: z
                    .endpoints
                    .iter()
                    .map(|e| (e.clone(), sound_of(z, e)))
                    .collect(),
                controller_state: controller_state_of(z, zones.now_playing(&z.group)),
                route: match &held.slots {
                    None => Some(0),
                    Some(table) => table.slot_of(&z.group),
                },
                av_trim_ms: z.av_trim_ms,
                voice_enabled: z.voice_enabled,
            })
            .collect();
        let slots = match &held.slots {
            None => Vec::new(),
            Some(table) => table
                .held()
                .iter()
                .map(|g| {
                    g.as_ref().map(|group| SlotGroup {
                        group: group.clone(),
                        source: zones.source(group),
                        rooms: zones
                            .zones()
                            .iter()
                            .filter(|z| &z.group == group)
                            .map(|z| z.id.clone())
                            .collect(),
                        low_latency: match zones.source(group) {
                            Source::LineIn(input) => zones
                                .autoplay_rules()
                                .iter()
                                .find(|r| r.input == input)
                                .is_none_or(|r| r.low_latency),
                            _ => false,
                        },
                    })
                })
                .collect(),
        };
        Snapshot { rooms, slots }
    }

    /// Where a session that just came up starts, and what its greeting says
    /// (docs/decisions/0074-*: `room_volume` before the first audio).
    pub fn session_start(&self, endpoint: &str, roles: u16, idle: usize) -> SessionStart {
        self.snapshot().start(endpoint, roles, idle)
    }

    fn persist(&self, zones: &Zones) {
        if let Some(path) = &self.state_file {
            if let Err(e) = persist::write_file(path, zones) {
                eprintln!(
                    "chorus-server: the zone state could not be persisted: {}. The change is in \
                     force in this process and will NOT survive a restart",
                    e
                );
            }
        }
    }

    /// The state message as it stands, at catalog version `version`: the v1
    /// shape for `?v=1` peers (docs/control-plane.md, "How the messages
    /// travel"), the v2 shape otherwise.
    pub fn encoded_state_at(&self, version: i64) -> String {
        self.locked().zones.encode_state_at(version)
    }

    /// The state as it stands at `version`, and every state message sent after
    /// it. Both are taken under the room model's lock, which every state is
    /// sent under, so none is missed and none in the inbox is older than the
    /// state it follows.
    pub(crate) fn follow(&self, version: i64) -> (String, Receiver<Arc<String>>) {
        let held = self.locked();
        (held.zones.encode_state_at(version), self.fanout.subscribe())
    }

    /// The line a run prints about what the control plane did.
    pub fn report(&self) -> String {
        format!(
            "control applied={} refused={} turned_away={} {} {} controller-events \
             press_subscribers={} press_dropped_subscribers={} press_dropped_events={} \
             visualizer light_subscribers={} light_frames={} light_superseded={}",
            self.applied.load(Ordering::Relaxed),
            self.refused.load(Ordering::Relaxed),
            self.turned_away.load(Ordering::Relaxed),
            self.fanout.report(),
            self.events.report(),
            // Its own keys: a reader of the state fanout's counters
            // (`tools/house-soak/report.py`) keeps reading those.
            self.presses.subscribers(),
            self.presses.dropped_subscribers(),
            self.presses.dropped_messages(),
            // The visualizer streams: nothing is dropped there, a frame not
            // sent was superseded by a later one.
            self.lights.get().map_or(0, |l| l.subscribers()),
            self.lights.get().map_or(0, |l| l.sent()),
            self.lights.get().map_or(0, |l| l.superseded())
        )
    }

    fn locked(&self) -> std::sync::MutexGuard<'_, Held> {
        lock(&self.held)
    }

    /// Apply `change` to a copy of the room model, plan the stream slots over
    /// the copy, and install both only when the plan fits: a change that
    /// would need a slot more than the server has is refused by name and
    /// leaves everything as it was (docs: the stream slots' ADR).
    fn commit(
        held: &mut Held,
        change: impl FnOnce(&mut Zones) -> Result<(), Refusal>,
    ) -> Result<(), Refusal> {
        let mut next = held.zones.clone();
        change(&mut next)?;
        if let Some(table) = &held.slots {
            held.slots = Some(table.plan(&next)?);
        }
        held.zones = next;
        Ok(())
    }

    /// Apply one control message, persist the result and fan it out.
    ///
    /// The state is persisted BEFORE it is fanned out, so that a subscriber
    /// which has been told a change happened cannot be told something the disk
    /// would contradict after a restart.
    ///
    /// A refusal is answered at the catalog version the message was written
    /// at (a v1 peer's refusal says `"v":1`); a change is answered with the
    /// state every subscriber is sent, which is the build's own (v2): one
    /// state, the same bytes for everybody. A v2 state's `zones` carry every
    /// field a v1 state's do, under the same names.
    pub fn apply(&self, text: &str) -> Result<String, Refusal> {
        let (version, command) = decode_message(text)?;
        self.apply_decoded(version, command)
    }

    /// (goal 17) Apply a command the server built itself, with everything
    /// [`ControlState::apply`] does after decoding. This is how the Soloist
    /// receiver manager gives a group its receiver as a source: the decoder
    /// refuses `soloist:` in a client's `take` by name, because a receiver's
    /// audio follows the Spotify app and not a command.
    pub fn apply_command(&self, command: Command) -> Result<String, Refusal> {
        self.apply_decoded(chorus_control::catalog::CATALOG_VERSION, command)
    }

    fn apply_decoded(&self, version: i64, command: Command) -> Result<String, Refusal> {
        // (goal 18) An announcement is carried out by the announcer, which
        // needs a player before the room model changes: it commits through
        // `announce_begin` once it has one.
        if let Command::Announce {
            target,
            url,
            volume,
        } = &command
        {
            let Some(announcer) = self.announcer.get() else {
                self.announce_check(target, url)
                    .map_err(|r| r.at(version))?;
                return Err(Refusal::rejected(
                    "t",
                    "no-players: this server has nothing to play an announcement with".to_string(),
                )
                .at(version));
            };
            return announcer
                .announce(self, target, url, *volume)
                .map_err(|r| r.at(version));
        }
        // (ADR 0195) A measurement sweep is carried out by the measurer,
        // which checks that somebody can play it before the room model
        // changes: it commits through `measure_begin`.
        if let Command::MeasureSweep { zone, volume } = &command {
            let Some(measurer) = self.measurer.get() else {
                self.measure_check(zone).map_err(|r| r.at(version))?;
                return Err(Refusal::rejected(
                    "t",
                    "no-sweep-stream: this server was started without --slots, so it serves \
                     one stream to every room and cannot play a sweep in one room alone"
                        .to_string(),
                )
                .at(version));
            };
            return measurer
                .measure(self, zone, *volume)
                .map_err(|r| r.at(version));
        }
        // (voice, P8) A run is the voice path's, not the room model's: the
        // model agrees or refuses, and nothing of the run is a state.
        match &command {
            Command::VoiceStart { zone } => {
                return self.voice_start(zone).map_err(|r| r.at(version));
            }
            Command::VoiceStop { zone } => {
                let state = {
                    let held = self.locked();
                    // A room that is muted or switched off has no run and
                    // is not an error to stop; a room that does not exist
                    // is, in the words every command naming it is refused.
                    if held.zones.zone(zone).is_none() {
                        held.zones
                            .voice_start_check(zone)
                            .map_err(|r| r.at(version))?;
                    }
                    held.zones.encode_state()
                };
                if let Some(voice) = self.voice.get() {
                    voice.stop(zone);
                }
                self.applied.fetch_add(1, Ordering::Relaxed);
                return Ok(state);
            }
            _ => {}
        }
        let state = {
            let mut held = self.locked();
            Self::commit(&mut held, |zones| {
                self.player_exists(&command)?;
                let now = zones.clone();
                zones.apply(&command)?;
                // Asked before anything outside the room model is touched:
                // what is put in force is a state the file can give back.
                persist::can_follow(&now, zones).map_err(|e| {
                    Refusal::rejected(
                        "t",
                        format!("this could not be saved, so it was not done: {}", e),
                    )
                })?;
                // (goal 14) Forgetting a speaker forgets its pin too, after
                // the room model has agreed and before anything is installed:
                // a pin file that could not be rewritten refuses the command
                // whole, so the record and the pin never disagree.
                if let Command::SpeakerForget { speaker } = &command {
                    self.forget_pin(speaker)?;
                }
                // (goal 14) The firmware commands' server half, inside the
                // same commit: a transfer that cannot start (the guard, the
                // file changed since it was verified) refuses the command
                // whole and nothing is installed or marked.
                self.firmware_effects(zones, &command)?;
                self.soloist_effects(zones, &command)?;
                Ok(())
            })
            .map_err(|r| r.at(version))?;
            lock(&self.applied_commands).push(command.clone());
            // A failure to persist is reported and not swallowed, and not a
            // reason to refuse the command either: the change IS in force in
            // this process, and saying it was refused would be a lie in the
            // other direction.
            self.persist(&held.zones);
            self.applied.fetch_add(1, Ordering::Relaxed);
            self.publish(&held)
        };
        Ok(String::clone(&state))
    }

    /// Apply what an endpoint's button asked for (its `controller_command`)
    /// to the zone that endpoint is attached to, through the same checks,
    /// persistence and fanout as `POST /api/command` (the controller role is
    /// not a second control plane: docs/protocol.md, K65, K81, I10).
    ///
    /// The zone is the one whose present endpoints (else whose membership)
    /// names `endpoint`, the session's authenticated id; an endpoint attached
    /// to no zone is refused by name. What comes back carries the
    /// `controller_state` to answer the endpoint with.
    pub fn controller(
        &self,
        endpoint: &str,
        command: &ControllerCommand,
    ) -> Result<ControllerApplied, Refusal> {
        let result = {
            let mut held = self.locked();
            let zone = held
                .zones
                .zones()
                .iter()
                .find(|z| z.present.iter().any(|e| e == endpoint))
                .or_else(|| {
                    held.zones
                        .zones()
                        .iter()
                        .find(|z| z.endpoints.iter().any(|e| e == endpoint))
                })
                .map(|z| z.id.clone())
                .ok_or_else(|| {
                    Refusal::rejected(
                        "endpoint",
                        format!(
                            "endpoint '{}' sent a controller command and is attached to no zone",
                            endpoint
                        ),
                    )
                });
            zone.and_then(|zone| {
                let action = translate(&held.zones, &zone, command)?;
                if let ControllerAction::Apply(change) = &action {
                    Self::commit(&mut held, |zones| zones.apply(change))?;
                    lock(&self.applied_commands).push(change.clone());
                    self.persist(&held.zones);
                }
                let z = held.zones.zone(&zone).expect("translate found the zone");
                let state = controller_state_of(z, held.zones.now_playing(&z.group));
                let applied = ControllerApplied {
                    zone,
                    action,
                    state,
                };
                self.pressed(endpoint, command, &applied);
                if matches!(applied.action, ControllerAction::Apply(_)) {
                    self.applied.fetch_add(1, Ordering::Relaxed);
                    self.publish(&held);
                }
                Ok(applied)
            })
        };
        if result.is_err() {
            self.refused.fetch_add(1, Ordering::Relaxed);
        }
        result
    }

    /// Tell everyone who follows button presses of one that was accepted.
    /// Called with the room model held, before the state the press may have
    /// changed is published, so nothing here may block or take that lock.
    fn pressed(&self, endpoint: &str, command: &ControllerCommand, applied: &ControllerApplied) {
        let outcome = match &applied.action {
            ControllerAction::Apply(_) => "applied",
            ControllerAction::Transport(_) => "waits-for-an-input",
        };
        // (goal 15) The MQTT publisher's event, left before the state is
        // fanned out so the publisher is woken with it already waiting.
        // Never blocks: this runs on a client reader thread.
        if let Some(tap) = self.mqtt_events.get() {
            tap.offer(
                endpoint,
                &applied.zone,
                command.command.name(),
                command.value,
                &command.target,
                outcome,
            );
        }
        // The same press to every `GET /api/controller-events` stream, as its
        // own message and before the state it may have changed: an event is
        // not a state change and rides in no state message. Never blocks (a
        // bounded `try_send` per subscriber), and with nobody attached the
        // message is built and dropped, kept for no one.
        self.presses.broadcast(Arc::new(
            ControllerEvent {
                endpoint: endpoint.to_string(),
                zone: applied.zone.clone(),
                command: command.command.name().to_string(),
                value: i64::from(command.value),
                target: command.target.clone(),
                outcome: outcome.to_string(),
            }
            .encode(),
        ));
        self.events.wake();
    }

    /// (voice, P8) The voice path, and the one address a run's audio is
    /// served to (`--voice-integration`; `None`: every `voice_start` is
    /// refused by name). From now on the event writer makes the path's pass
    /// and a run opening or ending wakes the conductor. Called once, at
    /// start, after [`ControlState::set_event_streams`] and before any
    /// thread runs.
    pub fn voice_through(&self, voice: Arc<crate::voice::Voice>, integration: Option<IpAddr>) {
        voice.connect(self.events.waker(), self.conductor_wake.clone());
        let _ = self.voice.set(voice);
        if let Some(address) = integration {
            let _ = self.voice_integration.set(address.to_canonical());
        }
    }

    /// (voice, P8) Open a run in `zone` and answer with it: the `voice_run`
    /// message, which is the only place the run's identifier is ever
    /// written. Refused by name when the room has voice switched off
    /// (`voice-disabled`), when no microphone of it is live (`mic-muted`),
    /// and when this server could serve the run to nobody
    /// (`no-voice-integration`).
    fn voice_start(&self, zone: &str) -> Result<String, Refusal> {
        let endpoints = {
            let held = self.locked();
            held.zones.voice_start_check(zone)?;
            held.zones
                .zone(zone)
                .map(|z| z.present.clone())
                .unwrap_or_default()
        };
        let (Some(voice), Some(_)) = (self.voice.get(), self.voice_integration.get()) else {
            return Err(Refusal::rejected(
                "t",
                "no-voice-integration: this server was started without --voice-integration, \
                 so no address may read a voice run's audio and none is opened"
                    .to_string(),
            ));
        };
        let random = crate::session::random_32().map_err(|e| {
            Refusal::rejected(
                "t",
                format!("no-voice-run: a run identifier could not be made ({})", e),
            )
        })?;
        let run: String = random[..16].iter().map(|b| format!("{:02x}", b)).collect();
        let Some(limit) = voice.start(zone, &endpoints, run.clone(), Instant::now()) else {
            // The gate closed between the room model's answer and here.
            return Err(Refusal::rejected(
                "zone",
                format!(
                    "mic-muted: no microphone in room '{}' reports its gate live (the mute \
                     switch is the speaker's own, and no command opens it)",
                    zone
                ),
            ));
        };
        self.applied.fetch_add(1, Ordering::Relaxed);
        // The event writer prints the run's line and watches its limit.
        self.events.wake();
        Ok(VoiceRun {
            zone: zone.to_string(),
            run,
            limit_ms: i64::try_from(limit.as_millis()).unwrap_or(i64::MAX),
        }
        .encode())
    }

    /// (voice, P8) The voice path's pass, made by the event writer on every
    /// one of its own (`crate::events`): the wake word is heard, each one is
    /// fanned out as a `voice_wake` to the `GET /api/voice-events` streams,
    /// runs past their limit end, and the path's status lines are printed.
    /// Returns when the next open run reaches its limit.
    pub fn voice_pass(&self, now: Instant) -> Option<Instant> {
        let voice = self.voice.get()?;
        // (voice) What the rooms that chose their wake words do not listen
        // for, read before the pass so that it takes no lock of this state
        // while it holds its own. Empty in a house where no room chose.
        let deaf: Vec<(String, String)> = {
            let held = self.locked();
            let words = held.zones.wake_words();
            held.zones
                .zones()
                .iter()
                .filter(|z| z.wake_words.is_some())
                .flat_map(|z| {
                    words
                        .iter()
                        .filter(|w| !held.zones.listens_for(&z.id, &w.phrase))
                        .map(|w| (z.id.clone(), w.phrase.clone()))
                })
                .collect()
        };
        let pass = voice.pass_where(now, |room, phrase| {
            !deaf.iter().any(|(r, p)| r == room && p == phrase)
        });
        for line in &pass.lines {
            println!("chorus-server: {}", line);
        }
        for wake in pass.wakes {
            // Built and dropped when nobody is attached: kept for no one.
            self.voice_events.broadcast(Arc::new(
                VoiceWake {
                    zone: wake.room,
                    phrase: wake.phrase,
                }
                .encode(),
            ));
        }
        pass.due
    }

    /// Mark an endpoint as gone and fan out the result.
    fn endpoint_left(&self, endpoint: &str) {
        let mut held = self.locked();
        if !held.zones.endpoint_left(endpoint) {
            return;
        }
        if let Some(path) = &self.state_file {
            let _ = persist::write_file(path, &held.zones);
        }
        self.publish(&held);
    }
}

/// The speaker registry's server half (goal 14): what the session layer says
/// about adoption, presence and refused key changes, each fanned out like any
/// other change. `chorus_control::speakers` holds the records; the pins stay
/// the session layer's ([`Adoptions`]).
impl ControlState {
    /// Adopt through `adoptions` from now on, and make a speaker record for
    /// every id it already has pinned and this state does not list (a server
    /// upgraded from before goal 14, or a state file that was removed).
    /// Called once, at start, before any session. Returns a line for each id
    /// that could not be listed.
    pub fn adopt_through(&self, adoptions: Arc<Adoptions>) -> Vec<String> {
        let mut unlisted = Vec::new();
        let mut held = self.locked();
        let before = held.zones.serial();
        let mut created = false;
        for (id, key) in adoptions.pins() {
            match held.zones.speaker_adopted(&id, &key) {
                Ok(made) => created |= made,
                Err(why) => unlisted.push(not_listed_line(&id, &why)),
            }
        }
        if created {
            self.persist(&held.zones);
        }
        let _ = self.adoptions.set(adoptions);
        if held.zones.serial() != before {
            self.publish(&held);
        }
        unlisted
    }

    /// Remove `speaker`'s pin, so its next session is adopted afresh.
    fn forget_pin(&self, speaker: &str) -> Result<(), Refusal> {
        let Some(adoptions) = self.adoptions.get() else {
            return Ok(());
        };
        adoptions.forget(speaker).map(|_| ()).map_err(|e| {
            Refusal::rejected(
                "speaker",
                format!(
                    "speaker '{}' was not forgotten: {}. Nothing changed",
                    speaker, e
                ),
            )
        })
    }

    /// A session of `id` is up: its record is made if this is the first the
    /// server has seen of it (auto-adoption: the handshake pinned its key,
    /// and this lists it, unnamed and in no room), it is marked present, and
    /// what its `hello` said is kept. Returns the lines to log: one when a
    /// record was created, or one naming why the id is not listed.
    pub fn speaker_session_up(
        &self,
        id: &str,
        key: &str,
        software: &str,
        session_roles: u16,
    ) -> Vec<String> {
        let names: Vec<String> = roles::NAMES
            .iter()
            .filter(|(bit, _)| session_roles & bit != 0)
            .map(|(_, name)| name.to_string())
            .collect();
        let mut lines = Vec::new();
        let mut held = self.locked();
        let before = held.zones.serial();
        match held.zones.speaker_adopted(id, key) {
            Ok(true) => {
                self.persist(&held.zones);
                let name = held
                    .zones
                    .speakers()
                    .get(id)
                    .map(|s| s.name.clone())
                    .unwrap_or_default();
                lines.push(format!(
                    "speaker listed id={} name=\"{}\" named=0",
                    id, name
                ));
            }
            Ok(false) => {}
            Err(why) => lines.push(not_listed_line(id, &why)),
        }
        held.zones.speaker_session_up(id, software, &names);
        if held.zones.serial() != before {
            self.publish(&held);
        }
        lines
    }

    /// A session of `id` has ended.
    pub fn speaker_session_down(&self, id: &str) {
        let mut held = self.locked();
        let changed = held.zones.speaker_session_down(id);
        let present = held
            .zones
            .speakers()
            .get(id)
            .is_some_and(|s| s.now.present());
        // Its last session took its telemetry with it (`GET /metrics`
        // exposes a report only "this session").
        if !present {
            self.telemetry.forget(id);
        }
        if changed {
            self.publish(&held);
        }
    }

    /// A handshake under an adopted id offered another key and was refused:
    /// surfaced in the state message's `key_changes`, where the app and Home
    /// Assistant read it, and not only in the log.
    pub fn speaker_key_changed(&self, id: &str, pinned: &str, offered: &str) {
        let mut held = self.locked();
        let change = KeyChange {
            id: id.to_string(),
            pinned: pinned.to_string(),
            offered: offered.to_string(),
        };
        if !held.zones.speaker_key_changed(change) {
            return;
        }
        self.publish(&held);
    }

    /// (voice, P8) Speaker `id` said what its mic gate is (`mic_state`): the
    /// room's `mic_muted` follows, and the state is fanned out when it
    /// changed. Never persisted; no command reaches this.
    pub fn speaker_mic_gate(&self, id: &str, live: bool) {
        let mut held = self.locked();
        if !held.zones.speaker_mic_gate(id, live) {
            return;
        }
        self.publish(&held);
    }

    /// (voice, P8) The room `endpoint` is in right now (the rule
    /// [`Snapshot::room_of`] uses) and whether that room has voice switched
    /// on; `None` for an endpoint in no room. Read for every `mic_audio`
    /// frame, so a room switched off drops its very next frame.
    pub fn voice_room(&self, endpoint: &str) -> Option<(String, bool)> {
        let held = self.locked();
        let zones = held.zones.zones();
        zones
            .iter()
            .find(|z| z.present.iter().any(|e| e == endpoint))
            .or_else(|| {
                zones
                    .iter()
                    .find(|z| z.endpoints.iter().any(|e| e == endpoint))
            })
            .map(|z| (z.id.clone(), z.voice_enabled))
    }

    /// Change what is known about speaker `id` right now (a per-speaker
    /// runtime fact, [`SpeakerNow`]) and fan the state out when it changed.
    /// Never persisted. Returns whether anything changed.
    pub fn speaker_now(&self, id: &str, change: impl FnOnce(&mut SpeakerNow)) -> bool {
        let mut held = self.locked();
        if !held.zones.speaker_now(id, change) {
            return false;
        }
        self.publish(&held);
        true
    }
}

/// The exporter (goal 15): what a speaker's `telemetry` leaves behind and
/// the scrape made of it. Neither changes the room model nor publishes a
/// state: a scrape reads, and a report is kept beside the model.
impl ControlState {
    /// Speaker `id` sent a `telemetry`: keep it as its latest, stamped with
    /// the server's monotonic clock. A report from an id that is not a
    /// listed speaker is not kept, so the store is bounded as the list is.
    pub fn telemetry_reported(&self, id: &str, report: &chorus_protocol::v2::Telemetry) {
        let listed = self.locked().zones.speakers().get(id).is_some();
        if listed {
            self.telemetry.keep(id, *report, Instant::now());
        }
    }

    /// The text `GET /metrics` answers with (`crate::metrics::render`).
    pub fn metrics(&self) -> String {
        let speakers: Vec<crate::metrics::SpeakerRow> = self
            .locked()
            .zones
            .speakers()
            .all()
            .iter()
            .map(|s| crate::metrics::SpeakerRow {
                id: s.id.clone(),
                name: s.name.clone(),
                room: s.room.clone().unwrap_or_default(),
                connected: s.now.present(),
                // What its `firmware_status` says it runs, else its
                // `hello`'s software string; empty until it has said either.
                version: s
                    .now
                    .firmware
                    .as_ref()
                    .map(|f| f.version.clone())
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| s.now.software.clone()),
            })
            .collect();
        let mut text = crate::metrics::render(
            env!("CARGO_PKG_VERSION"),
            &speakers,
            &self.telemetry.snapshot(),
            Instant::now(),
        );
        // (goal 17) The Soloist receivers, on a server that runs them.
        if let Some(link) = self.soloist.get() {
            text.push_str(&link.metrics());
        }
        text
    }
}

/// Firmware (goal 14): the server half of `firmware_install`,
/// `firmware_cancel` and `firmware_rescan`, and what a session's
/// `firmware_status` says, each fanned out like any other change. The facts
/// are `chorus_control::firmware`'s; the files and the transfers are
/// [`Firmware`]'s.
impl ControlState {
    /// Keep the firmware images and installs in `firmware` from now on, and
    /// list what its directory holds. Called once, at start, before any
    /// session. Nothing is offered to anybody by this.
    pub fn firmware_through(&self, firmware: Arc<Firmware>) {
        let images = firmware.scan();
        let mut held = self.locked();
        let _ = self.firmware.set(firmware);
        if held.zones.set_firmware_images(images) {
            self.publish(&held);
        }
    }

    /// The firmware command's effect beyond the room model, on the copy the
    /// commit is building. `zones` has already applied the command.
    fn firmware_effects(&self, zones: &mut Zones, command: &Command) -> Result<(), Refusal> {
        let Some(firmware) = self.firmware.get() else {
            return Ok(());
        };
        match command {
            Command::FirmwareInstall { speaker, image, .. } => {
                // The model marked exactly these `requested`: the speakers
                // whose install now holds this image and no transfer yet.
                let targets: Vec<String> = zones
                    .speakers()
                    .all()
                    .iter()
                    .filter(|s| speaker.as_deref().is_none_or(|id| id == s.id))
                    .filter(|s| {
                        s.now.firmware.as_ref().is_some_and(|f| {
                            f.state == chorus_control::firmware::REQUESTED
                                && f.install
                                    .as_ref()
                                    .is_some_and(|i| i.image == *image && i.transfer == 0)
                        })
                    })
                    .map(|s| s.id.clone())
                    .collect();
                let staged = zones
                    .firmware_images()
                    .and_then(|images| images.iter().find(|i| i.name == *image))
                    .cloned()
                    .expect("the model accepted the install, so the image is staged");
                let field = if speaker.is_some() { "speaker" } else { "all" };
                for (id, transfer) in firmware.start(&targets, &staged, field)? {
                    zones.speaker_now(&id, |now| {
                        if let Some(install) =
                            now.firmware.as_mut().and_then(|f| f.install.as_mut())
                        {
                            install.transfer = transfer;
                        }
                    });
                }
            }
            Command::FirmwareCancel { speaker } => {
                firmware.cancel(speaker);
            }
            Command::FirmwareRescan => {
                zones.set_firmware_images(firmware.scan());
            }
            _ => {}
        }
        Ok(())
    }

    /// A speaker said what it runs and where its install stands (its
    /// `firmware_status`, translated by [`Firmware::status`]).
    pub fn firmware_reported(&self, id: &str, report: &chorus_control::firmware::Report) {
        self.speaker_now(id, |now| {
            chorus_control::firmware::SpeakerFirmware::absorb(&mut now.firmware, report)
        });
    }

    /// The session a speaker's install travelled in ended before the image
    /// was verified: the install is `interrupted`, and is not resumed.
    pub fn firmware_interrupted(&self, id: &str) {
        self.speaker_now(id, |now| {
            if let Some(fw) = &mut now.firmware {
                fw.ended(chorus_control::firmware::INTERRUPTED, "session_ended");
            }
        });
    }
}

fn not_listed_line(id: &str, why: &NotListed) -> String {
    format!(
        "speaker not listed id={} reason={} detail=\"{}\"",
        id,
        why.name(),
        match why {
            NotListed::NotAnIdentifier =>
                "its key is pinned and it plays, but no control command can name this id"
                    .to_string(),
            NotListed::Full => format!(
                "this server lists at most {} speakers; forget one (speaker_forget)",
                chorus_control::speakers::MAX_SPEAKERS
            ),
        }
    )
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// What one controller command did, from [`ControlState::controller`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerApplied {
    /// The zone the endpoint is attached to.
    pub zone: String,
    /// What the command became: a change applied, or a transport request
    /// for the room's input.
    pub action: ControllerAction,
    /// The `controller_state` for the endpoint, after the change.
    pub state: ControllerState,
}

/// Build the zone state a run starts from: the persisted file where there is
/// one, and the configured zones otherwise.
///
/// The two are not merged. A state file is the whole answer or it is not
/// consulted, because merging would mean deciding whether a zone in the file
/// and not on the command line had been deleted or had never been configured,
/// and there is no way to tell those apart.
/// `docs/decisions/0018-the-persisted-zone-state.md` records that.
pub fn initial_state(
    state_file: Option<&str>,
    configured: &[String],
    group_audio: &[(String, String)],
    default_audio: &str,
) -> Result<(Zones, PathBuf, bool), ControlRefused> {
    let path = PathBuf::from(state_file.unwrap_or("chorus-zones.state"));
    let mut loaded = None;
    if state_file.is_some() {
        match persist::read_file(&path, default_audio) {
            Ok(zones) => loaded = zones,
            Err(e) => {
                return Err(ControlRefused::State {
                    path: path.display().to_string(),
                    detail: e.to_string(),
                })
            }
        }
    }
    let from_file = loaded.is_some();
    let mut zones = match loaded {
        Some(zones) => zones,
        None => {
            let mut zones = Zones::new(default_audio);
            for id in configured {
                zones
                    .add(chorus_control::zones::Zone::new(id))
                    .map_err(|e| ControlRefused::Zones {
                        detail: format!("the zone '{}' was refused: {}", id, e),
                    })?;
            }
            zones
        }
    };
    for (group, address) in group_audio {
        zones.set_group_audio(group, address);
    }
    Ok((zones, path, from_file))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chorus_control::zones::Zone;

    #[test]
    fn a_command_that_is_applied_reaches_every_subscriber() {
        let mut zones = Zones::new("127.0.0.1:4010");
        zones.add(Zone::new("kitchen")).unwrap();
        let state = Arc::new(ControlState::new(zones, None));
        let a = state.fanout.subscribe();
        let b = state.fanout.subscribe();
        let applied = state
            .apply(r#"{"v":1,"t":"volume","zone":"kitchen","volume":0.250}"#)
            .expect("it applies");
        assert!(applied.contains(r#""volume":0.250"#), "{}", applied);
        assert_eq!(a.recv().unwrap().as_str(), applied);
        assert_eq!(
            b.recv().unwrap().as_str(),
            applied,
            "including the subscriber that did not send the command"
        );
    }

    /// Two changes at once: the second is tried at the worst moment, when the
    /// first one's state is encoded and not yet sent, by whoever finds the
    /// room model free. A subscriber must be left with the state as it is.
    #[test]
    fn the_last_state_a_subscriber_is_sent_is_the_state_as_it_stands() {
        type Change = fn(&ControlState);
        let changes: [(&str, Change); 4] = [
            ("a command", |s| {
                s.apply(r#"{"v":1,"t":"volume","zone":"kitchen","volume":0.250}"#)
                    .unwrap();
            }),
            ("the runtime", |s| {
                s.runtime(|zones| {
                    zones
                        .runtime_volume("kitchen", chorus_control::Volume::SILENT)
                        .unwrap();
                    Vec::new()
                });
            }),
            ("a session up", |s| {
                s.speaker_session_up("den", "aaaa:bbbb:cccc:dddd", "sw 1", roles::PLAYER);
            }),
            ("a refused key", |s| {
                s.speaker_key_changed("den", "1111:2222:3333:4444", "5555:6666:7777:8888");
            }),
        ];
        for (name, change) in changes {
            let mut zones = Zones::new("127.0.0.1:4010");
            zones.add(Zone::new("kitchen")).unwrap();
            let state = ControlState::new(zones, None);
            let subscriber = state.fanout.subscribe();
            *lock(&state.before_broadcast) = Some(Box::new(|state: &ControlState| {
                if state.held.try_lock().is_ok() {
                    state
                        .apply(r#"{"v":1,"t":"mute","zone":"kitchen","muted":true}"#)
                        .unwrap();
                }
            }));
            change(&state);
            assert!(lock(&state.before_broadcast).is_none(), "{name}: published");
            let last = subscriber.try_iter().last().expect("a state was sent");
            assert_eq!(*last, state.encoded_state(), "{name}");
        }
    }

    /// Followed while another thread changes the house: the first message a
    /// subscriber is sent is newer than the state its stream opened with.
    #[test]
    fn a_stream_is_never_sent_a_state_older_than_the_one_it_opened_with() {
        let serial = |state: &str| {
            let (_, rest) = state.split_once(r#""serial":"#).expect("a serial");
            let digits = rest.split(|c: char| !c.is_ascii_digit()).next();
            digits.unwrap().parse::<u64>().unwrap()
        };
        let mut zones = Zones::new("127.0.0.1:4010");
        zones.add(Zone::new("kitchen")).unwrap();
        let state = ControlState::new(zones, None);
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::SeqCst) {
                    for volume in ["0.100", "0.200"] {
                        state
                            .apply(&format!(
                                r#"{{"v":1,"t":"volume","zone":"kitchen","volume":{volume}}}"#
                            ))
                            .unwrap();
                    }
                }
            });
            // Judged only once the other thread was told to stop: a panic
            // before that would wait for it for ever.
            let seen: Vec<_> = (0..500)
                .map(|_| {
                    let (opening, inbox) = state.follow(chorus_control::CATALOG_VERSION);
                    (
                        opening,
                        inbox.recv_timeout(std::time::Duration::from_secs(30)),
                    )
                })
                .take_while(|(_, first)| first.is_ok())
                .collect();
            done.store(true, Ordering::SeqCst);
            assert_eq!(seen.len(), 500, "the house kept changing");
            for (opening, first) in seen {
                assert!(serial(&first.unwrap()) > serial(&opening));
            }
        });
    }

    /// Goal 14: the speakers a server lists are the ones its pins hold, a
    /// session lists a new one, and `speaker_forget` removes the pin with the
    /// record, or refuses whole when the pin file cannot be rewritten.
    #[test]
    fn a_speaker_is_listed_from_its_pin_and_forgotten_with_it_or_not_at_all() {
        use crate::session::{Adoptions, ADOPTED_FILE};
        let dir = std::env::temp_dir().join(format!("chorus-speakers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(ADOPTED_FILE);
        let adoptions = Arc::new(Adoptions::load(&path).unwrap());
        // Pinned before the control plane knew of it (an upgraded server).
        assert!(adoptions.check("den", &[1; 32]).unwrap().admits());
        assert!(adoptions.check("Not An Id", &[2; 32]).unwrap().admits());

        let mut zones = Zones::new("127.0.0.1:4010");
        zones.add(Zone::new("kitchen")).unwrap();
        let state = Arc::new(ControlState::new(zones, None));
        let unlisted = state.adopt_through(Arc::clone(&adoptions));
        assert_eq!(unlisted.len(), 1, "{:?}", unlisted);
        assert!(
            unlisted[0].starts_with("speaker not listed id=Not An Id reason=id-not-an-identifier"),
            "{}",
            unlisted[0]
        );
        let listed = state.encoded_state();
        assert!(
            listed.contains(r#""speakers":[{"id":"den","name":"Speaker den","named":false,"room":null,"present":false"#),
            "{}",
            listed
        );

        // A new id's first session lists it, says so once, and marks it
        // present; its end marks it absent.
        assert!(adoptions.check("hall", &[3; 32]).unwrap().admits());
        let lines = state.speaker_session_up("hall", "aaaa:bbbb:cccc:dddd", "sw 1", roles::PLAYER);
        assert_eq!(
            lines,
            vec![r#"speaker listed id=hall name="Speaker hall" named=0"#.to_string()]
        );
        assert!(state
            .speaker_session_up("hall", "aaaa:bbbb:cccc:dddd", "sw 1", roles::PLAYER)
            .is_empty());
        assert!(state.encoded_state().contains(
            r#"{"id":"hall","name":"Speaker hall","named":false,"room":null,"present":true,"software":"sw 1","link":"unknown","key":"aaaa:bbbb:cccc:dddd","roles":["player"]}"#
        ));
        state.speaker_session_down("hall");
        state.speaker_session_down("hall");
        assert!(state.encoded_state().contains(
            r#""id":"hall","name":"Speaker hall","named":false,"room":null,"present":false"#
        ));

        // A refused key change is in the state.
        state.speaker_key_changed("den", "1111:2222:3333:4444", "5555:6666:7777:8888");
        assert!(state.encoded_state().contains(
            r#""key_changes":[{"id":"den","pinned":"1111:2222:3333:4444","offered":"5555:6666:7777:8888"}]"#
        ));

        // The pin file cannot be rewritten: the command is refused whole.
        std::fs::remove_dir_all(&dir).unwrap();
        let before = state.encoded_state();
        let refusal = state
            .apply(r#"{"v":2,"t":"speaker_forget","speaker":"den"}"#)
            .unwrap_err();
        assert_eq!(refusal.field, "speaker");
        assert!(refusal.detail.contains("was not forgotten"), "{}", refusal);
        assert_eq!(state.encoded_state(), before, "nothing moved");
        assert!(
            adoptions.pins().iter().any(|(id, _)| id == "den"),
            "and the pin is still held"
        );

        // With the directory back, the record, the key change and the pin go
        // together, and the next handshake under the id is an adoption.
        std::fs::create_dir_all(&dir).unwrap();
        let after = state
            .apply(r#"{"v":2,"t":"speaker_forget","speaker":"den"}"#)
            .unwrap();
        assert!(!after.contains(r#""id":"den""#), "{}", after);
        assert!(!after.contains("key_changes"), "{}", after);
        assert!(!adoptions.pins().iter().any(|(id, _)| id == "den"));
        assert!(!std::fs::read_to_string(&path).unwrap().contains(" den\n"));
        assert_eq!(
            adoptions.check("den", &[9; 32]).unwrap(),
            chorus_protocol::v2::adoption::Verdict::Adopted
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A change the state file could not give back is refused, and the one
    /// after it is saved.
    #[test]
    fn a_change_that_cannot_be_saved_is_refused_and_the_next_one_is_saved() {
        let dir = std::env::temp_dir().join(format!("chorus-unsaveable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("zones.state");
        let mut zones = Zones::new("127.0.0.1:4010");
        zones.add(Zone::new("kitchen")).unwrap();
        let state = ControlState::new(zones, Some(path.clone()));
        let before = state.encoded_state();
        // No decoder lets this name through; a command the server builds
        // itself does not go through one.
        let refusal = state
            .apply_command(Command::Name {
                zone: "kitchen".to_string(),
                name: "Kitchen\nStudy".to_string(),
            })
            .expect_err("it could not be saved");
        assert!(refusal.detail.contains("could not be saved"), "{}", refusal);
        assert_eq!(state.encoded_state(), before, "nothing moved");
        state
            .apply(r#"{"v":1,"t":"name","zone":"kitchen","name":"Kitchen"}"#)
            .unwrap();
        let saved = std::fs::read_to_string(&path).expect("the next change is saved");
        assert!(saved.contains("name = Kitchen\n"), "{}", saved);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_command_that_is_refused_reaches_nobody() {
        let mut zones = Zones::new("127.0.0.1:4010");
        zones.add(Zone::new("kitchen")).unwrap();
        let state = Arc::new(ControlState::new(zones, None));
        let subscriber = state.fanout.subscribe();
        let before = state.encoded_state();
        assert!(state
            .apply(r#"{"v":1,"t":"volume","zone":"kitchen","volume":9.000}"#)
            .is_err());
        assert_eq!(state.encoded_state(), before);
        assert!(
            subscriber.try_recv().is_err(),
            "a refused command must fan nothing out"
        );
    }

    #[test]
    fn a_state_file_that_cannot_be_read_stops_the_run_rather_than_starting_from_defaults() {
        let mut path = std::env::temp_dir();
        path.push(format!("chorus-bad-state-{}.conf", std::process::id()));
        std::fs::write(&path, "format = 99\n").unwrap();
        let err = initial_state(
            Some(&path.display().to_string()),
            &[],
            &[],
            "127.0.0.1:4010",
        )
        .expect_err("a state file this build does not understand is refused");
        assert!(err.to_string().contains("could not be read"), "{}", err);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_state_file_that_is_not_there_yet_is_not_an_error() {
        let mut path = std::env::temp_dir();
        path.push(format!("chorus-absent-state-{}.conf", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let (zones, _, from_file) = initial_state(
            Some(&path.display().to_string()),
            &["kitchen".to_string()],
            &[],
            "127.0.0.1:4010",
        )
        .expect("a first run has no state file");
        assert!(!from_file);
        assert!(zones.zone("kitchen").is_some());
    }
}
