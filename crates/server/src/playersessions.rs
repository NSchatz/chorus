//! Player sessions: a player, the group that plays it, and what the state
//! says is playing (goal 16).
//!
//! The engine (`crate::mediaplayer`) knows URLs and frames; the room model
//! knows groups and sources. A session ties one to the other for whoever
//! plays a URL in a room: it takes a player from the pool, issues the `take`
//! that makes the target's group play it (K78), loads and starts the URL,
//! keeps the group's now-playing record in step with the player's reports,
//! and gives the player back when the track ends, fails, or the group's
//! source stops being this player, whoever changed it.
//!
//! It is in-process only, on purpose. Brief section 4.8 allows no arbitrary
//! URL fetch but the input paths the decisions name (UPnP renders, the home
//! automation's media and TTS URLs from its own address, stored alarm stream
//! URLs), so there is no command on the control API that plays an ARBITRARY
//! URL: the callers of [`PlayerSessions::play`] are those named paths, the
//! first of them the UPnP renderer, (goal 17) the second an alarm whose
//! source is a stored stream URL ([`PlayerSessions::play_held`], called by
//! the conductor for the schedule runtime), and (goal 18) the third the
//! `announce` command, which plays a URL only from an origin the server was
//! started with (`--announce-origin`, the home automation's own address) and
//! holds the fetch to that origin (`crate::announce`, a held session too).
//!
//! One instance serves every caller (goal 17): the players have one report
//! stream, so the sessions it feeds are one table. It runs no thread. With
//! `--upnp` the renderers' manager thread takes the reports and calls
//! [`PlayerSessions::on_report`] and [`PlayerSessions::reconcile`]; without
//! it the conductor does, from the thread it already has.
//!
//! # Held sessions (goal 17)
//!
//! A session started with [`PlayerSessions::play`] sets its group's source
//! itself, with `take` commands, as a person would: that is what a cast is.
//! A HELD session ([`PlayerSessions::play_held`]) belongs to a caller that
//! owns what its group plays (the schedule runtime, for a ringing alarm;
//! goal 18: the announcer, for a clip):
//! the caller makes the group play the player, and when the track ends or
//! fails the session touches no group; it gives the player back, leaves the
//! end in [`PlayerSessions::take_ended`] and wakes the conductor, and the
//! caller decides what the group plays next (an alarm: the fallback chime).
//!
//! Control code, off the audio path: `audio-path.conf` records it as
//! excluded.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use chorus_control::rooms::{NowPlaying, PlayState};

use crate::control::ControlState;
use crate::mediaplayer::{Action, Event, MediaInfo, PlayerReport, Players};
use crate::player::player_id;

/// What the caller knows about the media before it is opened (a renderer:
/// the DIDL-Lite metadata). Each field that is present wins over the file's
/// own tags; a title the stream names later (ICY, a new link of a chained Ogg
/// stream) replaces the tags' title.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    /// The title.
    pub title: Option<String>,
    /// The artist.
    pub artist: Option<String>,
    /// The album.
    pub album: Option<String>,
    /// Where the artwork is.
    pub art_url: Option<String>,
    /// The duration the caller was told, used until the decoder knows one.
    pub duration_ms: Option<u64>,
}

/// One request to play a URL in a room or group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayRequest {
    /// Who asks, an identifier of the caller's own (a renderer:
    /// `room:<id>`). One owner holds at most one player.
    pub owner: String,
    /// The room or group that should play it: the `take` command's target.
    pub target: String,
    /// The `http` or `https` URL.
    pub uri: String,
    /// The media type the caller was told.
    pub mime: Option<String>,
    /// What drives the player, for the now-playing record: `upnp`.
    pub via: String,
    /// The caller's epoch, which the player's reports carry back.
    pub epoch: u64,
    /// What the caller knows about the media.
    pub metadata: Metadata,
    /// (goal 18) The origins the fetch is held to (an announcement's), or
    /// empty for the players' fetch policy alone.
    pub origins: Vec<chorus_fetch::Origin>,
}

#[derive(Debug, Clone)]
struct Session {
    via: String,
    /// Reports older than this are another play's.
    since: u64,
    hints: Metadata,
    /// What the engine found: the tags and duration of the audible track,
    /// and the stream's latest title.
    found: Option<MediaInfo>,
    stream_title: Option<String>,
    state: PlayState,
    /// (goal 17) A held session: what its group plays is its caller's.
    held: bool,
    /// (announcements, ADR 0175) A held session no group plays: its audio
    /// is mixed over what its caller's rooms play, so it has no group to
    /// show a record in and none whose source could give it away.
    over: bool,
}

/// Why a play did not start (goal 17: the callers that fall back need to
/// tell these apart).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayRefused {
    /// The server runs no player (`--players`).
    NoPlayers,
    /// Every player is in use; how many there are.
    NoFreePlayer(usize),
    /// The target cannot be written into a command.
    Target,
    /// The group was not made to play the player: the room model's refusal,
    /// or the caller's own.
    Take(String),
}

impl std::fmt::Display for PlayRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlayRefused::NoPlayers => {
                write!(f, "players: this server was started without --players")
            }
            PlayRefused::NoFreePlayer(count) => {
                write!(f, "players: no free player: all {} are in use", count)
            }
            PlayRefused::Target => write!(f, "target: not an identifier"),
            PlayRefused::Take(refused) => write!(f, "{}", refused),
        }
    }
}

/// How a held session's caller makes its group play the player: it is handed
/// the player's source (`player:p<i>`) and says why not, if not.
pub type TakeBy<'a> = &'a mut dyn FnMut(&str) -> Result<(), String>;

/// A held session that ended by itself (goal 17).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    /// Who held it.
    pub owner: String,
    /// Why it failed (the fetcher's or the decoder's words), or `None` when
    /// the media simply ended.
    pub failure: Option<String>,
}

/// The sessions of a server's players. Plain data behind a mutex.
pub struct PlayerSessions {
    state: Arc<ControlState>,
    players: Arc<Players>,
    held: Mutex<Vec<Option<Session>>>,
    failures: Mutex<Vec<Option<String>>>,
    /// (goal 17) Held sessions that ended by themselves, until their caller
    /// takes them.
    ended: Mutex<Vec<Ended>>,
    /// (goal 18) Held plays started, for their epochs.
    held_plays: AtomicU64,
    log: Box<dyn Fn(&str) + Send + Sync>,
}

/// The epochs of held plays (an alarm's stored stream, an announcement):
/// above every renderer's (a renderer's epoch is its base, counted from 1,
/// in the high half), so a report left over from a renderer's play of the
/// same player is older than a held session and ignored, and never one a
/// renderer takes for its own. One counter for every held play (goal 18),
/// so a report left over from one held play is older than the next,
/// whoever started either.
const HELD_EPOCH_BASE: u64 = 0xffff_ffff_0000_0000;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    match m.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Whether `target` can be written into a command as it is.
fn is_plain(target: &str) -> bool {
    !target.is_empty()
        && target
            .chars()
            .all(|c| !c.is_control() && c != '"' && c != '\\')
}

impl PlayerSessions {
    /// Sessions over `players`, acting on `state`. `log` gets one line per
    /// start, end and failure.
    pub fn new(
        state: Arc<ControlState>,
        players: Arc<Players>,
        log: Box<dyn Fn(&str) + Send + Sync>,
    ) -> PlayerSessions {
        let count = players.len();
        PlayerSessions {
            state,
            players,
            held: Mutex::new(vec![None; count]),
            failures: Mutex::new(vec![None; count]),
            ended: Mutex::new(Vec::new()),
            held_plays: AtomicU64::new(0),
            log,
        }
    }

    /// (goal 18) The epoch for the next held play: larger than every one
    /// handed out before, and above every renderer's.
    pub fn held_epoch(&self) -> u64 {
        let play = self.held_plays.fetch_add(1, Ordering::SeqCst) + 1;
        HELD_EPOCH_BASE | (play & 0xffff_ffff)
    }

    /// The players these sessions run on.
    pub fn players(&self) -> &Arc<Players> {
        &self.players
    }

    fn take(&self, target: &str, source: &str) -> Result<(), String> {
        self.state
            .apply(&format!(
                r#"{{"v":2,"t":"take","target":"{}","source":"{}"}}"#,
                target, source
            ))
            .map(|_| ())
            .map_err(|refusal| format!("{}: {}", refusal.field, refusal.detail))
    }

    /// Play `request.uri` on `request.target`: acquire a player (the one the
    /// owner already holds, else an idle one), make the target's group play
    /// it, load and start the URL, and show the group as buffering. Returns
    /// the player's index. Refused, by name, when no player is free, when
    /// the server runs none, or when the `take` is refused (an unknown
    /// target, a player that plays elsewhere); a refusal changes nothing.
    pub fn play(&self, request: &PlayRequest) -> Result<usize, String> {
        self.begin(request, true, None, false)
            .map_err(|refused| refused.to_string())
    }

    /// (goal 17) [`PlayerSessions::play`] for a caller that owns what its
    /// group plays (the schedule runtime, for an alarm whose source is a
    /// stored stream URL): the same, except that no `take` is issued. `take`
    /// is handed the player's source (`player:p<i>`) and makes
    /// `request.target`'s group play it, or says why not; and when the track
    /// ends or fails the session leaves the group alone, gives the player
    /// back and reports the end through [`PlayerSessions::take_ended`].
    pub fn play_held(&self, request: &PlayRequest, take: TakeBy<'_>) -> Result<usize, PlayRefused> {
        self.begin(request, true, Some(take), false)
    }

    /// (announcements, ADR 0175) [`PlayerSessions::play_held`] for a clip
    /// that is mixed OVER what its caller's rooms play (`crate::mixer`): the
    /// same, except that no group is made to play the player. `take` is the
    /// caller's own half of the start (it may still refuse), the session
    /// writes no now-playing record, and [`PlayerSessions::reconcile`]
    /// leaves it alone: it ends when its track does, or when its caller
    /// releases it.
    pub fn play_over(&self, request: &PlayRequest, take: TakeBy<'_>) -> Result<usize, PlayRefused> {
        self.begin(request, true, Some(take), true)
    }

    /// [`PlayerSessions::play`] for an owner whose player already has
    /// `request.uri` loaded (a renderer loads at SetAVTransportURI and starts
    /// at Play): the same, without the load, so what is open, and a next URI
    /// queued behind it, are kept.
    pub fn start_loaded(&self, request: &PlayRequest) -> Result<usize, String> {
        self.begin(request, false, None, false)
            .map_err(|refused| refused.to_string())
    }

    fn begin(
        &self,
        request: &PlayRequest,
        load: bool,
        held: Option<TakeBy<'_>>,
        over: bool,
    ) -> Result<usize, PlayRefused> {
        if self.players.is_empty() {
            return Err(PlayRefused::NoPlayers);
        }
        if !is_plain(&request.target) {
            return Err(PlayRefused::Target);
        }
        let had = self.players.held_by(&request.owner);
        let Some(index) = self.players.acquire(&request.owner) else {
            return Err(PlayRefused::NoFreePlayer(self.players.len()));
        };
        let id = player_id(index);
        let source = format!("player:{id}");
        let is_held = held.is_some();
        let taken = match held {
            Some(take) => take(&source),
            None => self.take(&request.target, &source),
        };
        if let Err(refused) = taken {
            if had.is_none() {
                self.players.release(index);
            }
            return Err(PlayRefused::Take(refused));
        }
        lock(&self.held)[index] = Some(Session {
            via: request.via.clone(),
            since: request.epoch,
            hints: request.metadata.clone(),
            found: None,
            stream_title: None,
            state: PlayState::Buffering,
            held: is_held,
            over,
        });
        lock(&self.failures)[index] = None;
        if let Some(handle) = self.players.handle(index) {
            if load {
                handle.send(
                    request.epoch,
                    if request.origins.is_empty() {
                        Action::Load {
                            uri: request.uri.clone(),
                            mime: request.mime.clone(),
                        }
                    } else {
                        Action::LoadWithin {
                            uri: request.uri.clone(),
                            mime: request.mime.clone(),
                            origins: request.origins.clone(),
                        }
                    },
                );
            }
            handle.send(request.epoch, Action::Start);
        }
        self.show(index);
        (self.log)(&format!(
            "player {} plays for {} on {} via {}",
            id, request.owner, request.target, request.via
        ));
        Ok(index)
    }

    /// End the owner's session and keep its player: the group that plays the
    /// player gets the source `none` (which clears its now-playing record)
    /// and the player stays the owner's, loaded, for the owner to stop and
    /// start again. For a renderer's Stop, which is often followed by a Play
    /// at once: a player given back would have to be unloaded first, and one
    /// that is still unloading cannot be taken. Returns whether the owner had
    /// a session.
    pub fn suspend(&self, owner: &str) -> bool {
        let Some(index) = self.players.held_by(owner) else {
            return false;
        };
        if lock(&self.held)[index].take().is_none() {
            return false;
        }
        let id = player_id(index);
        if let Some(group) = self.state.player_group(&id) {
            if let Err(refused) = self.take(&group, "none") {
                (self.log)(&format!(
                    "player {id}: group {group} not stopped: {refused}"
                ));
            }
        }
        (self.log)(&format!("player {id} stopped for {owner}"));
        true
    }

    /// Whether the owner's player is in a session (its group plays it and
    /// its now-playing record is kept).
    pub fn in_session(&self, owner: &str) -> bool {
        self.players
            .held_by(owner)
            .is_some_and(|index| lock(&self.held)[index].is_some())
    }

    /// Replace what the caller knows about the audible track (a renderer at
    /// a gapless boundary: the next URI's metadata).
    pub fn set_metadata(&self, owner: &str, metadata: Metadata) {
        let Some(index) = self.players.held_by(owner) else {
            return;
        };
        if let Some(session) = lock(&self.held)[index].as_mut() {
            session.hints = metadata;
        }
        self.show(index);
    }

    /// Hold (`true`) or carry on (`false`) the owner's player, and show it.
    pub fn set_paused(&self, owner: &str, epoch: u64, paused: bool) -> bool {
        let Some(index) = self.players.held_by(owner) else {
            return false;
        };
        let Some(handle) = self.players.handle(index) else {
            return false;
        };
        handle.send(
            epoch,
            if paused {
                Action::Pause
            } else {
                Action::Resume
            },
        );
        if let Some(session) = lock(&self.held)[index].as_mut() {
            session.state = if paused {
                PlayState::Paused
            } else {
                PlayState::Playing
            };
        }
        self.show(index);
        true
    }

    /// Stop the owner's player, set its group's source to `none` and give the
    /// player back. Returns whether the owner held one.
    pub fn stop(&self, owner: &str) -> bool {
        let Some(index) = self.players.held_by(owner) else {
            return false;
        };
        self.finish(index, None);
        true
    }

    /// (goal 17) End a held session its caller no longer wants (an alarm
    /// that ended): the player is unloaded and given back, and no group is
    /// touched (what the group plays is the caller's). Returns whether the
    /// owner had a session.
    pub fn release_held(&self, owner: &str) -> bool {
        let Some(index) = self.players.held_by(owner) else {
            return false;
        };
        if lock(&self.held)[index].take().is_none() {
            return false;
        }
        self.unload(index);
        (self.log)(&format!("player {} released for {owner}", player_id(index)));
        true
    }

    /// (goal 17) Every held session that ended by itself since the last
    /// call, in order.
    pub fn take_ended(&self) -> Vec<Ended> {
        std::mem::take(&mut *lock(&self.ended))
    }

    /// (goal 17) Whether any held session is live: its caller pumps a little
    /// faster while one is.
    pub fn any_held(&self) -> bool {
        lock(&self.held)
            .iter()
            .any(|s| s.as_ref().is_some_and(|s| s.held))
    }

    /// The player `owner` holds.
    pub fn player_of(&self, owner: &str) -> Option<usize> {
        self.players.held_by(owner)
    }

    /// Why player `index`'s last play failed, until its next play.
    pub fn last_failure(&self, index: usize) -> Option<String> {
        lock(&self.failures).get(index).cloned().flatten()
    }

    /// Take one report: the group's now-playing record follows the player,
    /// and an end or a failure sets the group's source to `none`, clears the
    /// record and gives the player back. A report from before the session's
    /// play is ignored.
    pub fn on_report(&self, report: &PlayerReport) {
        let index = report.player;
        {
            let mut held = lock(&self.held);
            let Some(Some(session)) = held.get_mut(index) else {
                return;
            };
            // A held play's epoch is above every renderer's, so a report left
            // over from one is not older than the renderer's session that
            // took the player after it: it is known by its range.
            let of_a_held_play = report.epoch >= HELD_EPOCH_BASE;
            if report.epoch < session.since || (of_a_held_play && session.since < HELD_EPOCH_BASE) {
                return;
            }
            match &report.event {
                Event::Opened(info) => session.found = Some(info.clone()),
                Event::Boundary(info) => {
                    session.found = Some(info.clone());
                    session.stream_title = None;
                    // What the caller said was about the track before.
                    session.hints = Metadata::default();
                    if session.state == PlayState::Buffering {
                        session.state = PlayState::Playing;
                    }
                }
                Event::Started => {
                    if session.state == PlayState::Buffering {
                        session.state = PlayState::Playing;
                    }
                }
                Event::Title(title) => session.stream_title = Some(title.clone()),
                Event::Ended { .. } | Event::Failed { .. } => {}
                Event::NextOpened(_)
                | Event::NextFailed { .. }
                | Event::SeekDone { .. }
                | Event::SeekRefused { .. } => return,
            }
        }
        match &report.event {
            Event::Ended { .. } => self.finish(index, None),
            Event::Failed { reason } => self.finish(index, Some(reason.clone())),
            _ => self.show(index),
        }
    }

    /// Give back every player whose group no longer plays it: somebody set
    /// the group's source to something else (a `take`, a line-in, an alarm).
    /// The player is unloaded; the group is left as that somebody made it.
    pub fn reconcile(&self) {
        for index in 0..self.players.len() {
            // (announcements) A session mixed over its rooms has no group.
            if lock(&self.held)[index].as_ref().is_none_or(|s| s.over) {
                continue;
            }
            if self.state.player_group(&player_id(index)).is_some() {
                continue;
            }
            // (goal 17) Two threads may reconcile (the renderers' manager and
            // the conductor): the one that takes the session unloads.
            if lock(&self.held)[index].take().is_none() {
                continue;
            }
            self.unload(index);
            (self.log)(&format!(
                "player {} released: its group plays something else",
                player_id(index)
            ));
        }
    }

    /// Wait up to `wait` for one report, apply it, then [`reconcile`]. The
    /// report is handed back for the caller's own use (a renderer feeds it to
    /// its AVTransport).
    ///
    /// [`reconcile`]: PlayerSessions::reconcile
    pub fn pump(&self, reports: &Receiver<PlayerReport>, wait: Duration) -> Option<PlayerReport> {
        let report = reports.recv_timeout(wait).ok();
        if let Some(report) = &report {
            self.on_report(report);
        }
        self.reconcile();
        report
    }

    fn unload(&self, index: usize) {
        if let Some(handle) = self.players.handle(index) {
            handle.send(u64::MAX, Action::Unload);
        }
        self.players.release(index);
    }

    /// End player `index`'s session: its group's source becomes `none`
    /// (which clears the now-playing record), the player is unloaded and
    /// given back.
    fn finish(&self, index: usize, failure: Option<String>) {
        let Some(session) = lock(&self.held)[index].take() else {
            return;
        };
        let id = player_id(index);
        if session.held {
            // (goal 17) What the group plays next is the caller's to say.
            if let Some(owner) = self.players.owner_of(index) {
                lock(&self.ended).push(Ended {
                    owner,
                    failure: failure.clone(),
                });
            }
        } else if let Some(group) = self.state.player_group(&id) {
            if let Err(refused) = self.take(&group, "none") {
                (self.log)(&format!(
                    "player {id}: group {group} not stopped: {refused}"
                ));
            }
        }
        self.unload(index);
        if session.held {
            self.state.wake_conductor();
        }
        match failure {
            Some(reason) => {
                (self.log)(&format!("player {id} failed: {reason}"));
                lock(&self.failures)[index] = Some(reason);
            }
            None => (self.log)(&format!("player {id} released")),
        }
    }

    /// Write player `index`'s now-playing record into its group.
    fn show(&self, index: usize) {
        let Some(session) = lock(&self.held)[index].clone() else {
            return;
        };
        if session.over {
            return;
        }
        let Some(group) = self.state.player_group(&player_id(index)) else {
            return;
        };
        let found = session.found.as_ref();
        let tags = found.map(|info| &info.tags);
        let record = NowPlaying {
            title: session
                .hints
                .title
                .clone()
                .or_else(|| session.stream_title.clone())
                .or_else(|| tags.and_then(|t| t.title.clone()))
                .or_else(|| found.and_then(|info| info.station.clone())),
            artist: session
                .hints
                .artist
                .clone()
                .or_else(|| tags.and_then(|t| t.artist.clone())),
            album: session
                .hints
                .album
                .clone()
                .or_else(|| tags.and_then(|t| t.album.clone())),
            art_url: session.hints.art_url.clone(),
            duration_ms: found
                .and_then(|info| info.duration_ms)
                .or(session.hints.duration_ms),
            state: session.state,
            via: session.via.clone(),
        };
        // Refused only when the group stopped playing the player between the
        // two looks; `reconcile` then gives the player back.
        let _ = self.state.set_now_playing(&group, Some(record));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use chorus_control::zones::{Zone, Zones};
    use chorus_decode::{Codec, Format, Tags};

    use crate::targets::specs_of;

    /// Three rooms and two players whose threads never run: what a player
    /// says happened is a report the test makes.
    struct Rig {
        state: Arc<ControlState>,
        sessions: PlayerSessions,
    }

    impl Rig {
        fn new() -> Rig {
            let mut zones = Zones::new("127.0.0.1:4010");
            for room in ["kitchen", "study", "den"] {
                zones.add(Zone::new(room)).unwrap();
            }
            let state = Arc::new(ControlState::new(zones, None));
            state.set_players(2);
            let (players, _) = Players::new(2, chorus_fetch::Policy::default());
            let sessions =
                PlayerSessions::new(Arc::clone(&state), Arc::new(players), Box::new(|_| {}));
            Rig { state, sessions }
        }

        fn apply(&self, command: &str) {
            self.state.apply(command).unwrap();
        }

        /// What `room` plays now, as the state every subscriber is sent
        /// says it.
        fn plays(&self, room: &str) -> String {
            let (_, specs) = specs_of(&self.state.encoded_state()).unwrap();
            let key = format!("room:{room}");
            specs.into_iter().find(|s| s.key == key).unwrap().source
        }

        /// The title `group`'s now-playing record shows.
        fn title(&self, group: &str) -> Option<String> {
            self.state.now_playing(group).and_then(|n| n.title)
        }

        fn report(&self, epoch: u64, event: Event) {
            self.sessions.on_report(&PlayerReport {
                player: 0,
                epoch,
                event,
            });
        }

        /// A held play of `request`, whose caller makes the target's group
        /// play the player as the schedule runtime does.
        fn hold(&self, request: &PlayRequest) -> usize {
            self.sessions
                .play_held(request, &mut |source| {
                    self.apply(&format!(
                        r#"{{"v":2,"t":"take","target":"{}","source":"{}"}}"#,
                        request.target, source
                    ));
                    Ok(())
                })
                .unwrap()
        }
    }

    fn request(owner: &str, target: &str, epoch: u64) -> PlayRequest {
        PlayRequest {
            owner: owner.to_string(),
            target: target.to_string(),
            uri: "http://media.invalid/track".to_string(),
            mime: None,
            via: "upnp".to_string(),
            epoch,
            metadata: Metadata::default(),
            origins: Vec::new(),
        }
    }

    fn media(title: &str) -> MediaInfo {
        MediaInfo {
            uri: "http://media.invalid/track".to_string(),
            duration_ms: Some(1_000),
            seekable: true,
            format: Format {
                codec: Codec::Flac,
                rate: 48_000,
                channels: 2,
                bits: Some(16),
                frames: Some(48_000),
            },
            tags: Tags {
                title: Some(title.to_string()),
                ..Tags::default()
            },
            station: None,
        }
    }

    const ENDED: Event = Event::Ended { played_ms: 1_000 };

    #[test]
    fn a_refused_play_leaves_what_its_owner_already_plays_alone() {
        let rig = Rig::new();
        rig.sessions.play(&request("cast", "kitchen", 1)).unwrap();
        rig.sessions
            .play(&request("cast", "attic", 2))
            .expect_err("there is no attic");
        assert!(rig.sessions.in_session("cast"));
        assert_eq!(rig.plays("kitchen"), "player:p0");
    }

    #[test]
    fn a_late_end_of_an_owners_last_play_does_not_end_its_next() {
        let rig = Rig::new();
        assert_eq!(rig.sessions.play(&request("cast", "kitchen", 1)), Ok(0));
        assert_eq!(rig.sessions.play(&request("cast", "kitchen", 2)), Ok(0));
        rig.report(1, ENDED);
        assert!(rig.sessions.in_session("cast"));
        assert_eq!(rig.plays("kitchen"), "player:p0");
        rig.report(2, ENDED);
        assert_eq!(rig.plays("kitchen"), "none");
    }

    #[test]
    fn ending_a_session_leaves_a_room_that_has_moved_on_playing() {
        type End = fn(&PlayerSessions) -> bool;
        let ends: [(&str, End); 2] = [
            ("stop", |s| s.stop("cast")),
            ("suspend", |s| s.suspend("cast")),
        ];
        for (name, end) in ends {
            let rig = Rig::new();
            rig.sessions.play(&request("cast", "kitchen", 1)).unwrap();
            rig.apply(r#"{"v":2,"t":"take","target":"kitchen","source":"stream"}"#);
            assert!(end(&rig.sessions), "{name}");
            assert_eq!(rig.plays("kitchen"), "stream", "{name}");
        }
    }

    #[test]
    fn a_session_follows_its_player_when_another_room_joins() {
        let rig = Rig::new();
        rig.sessions.play(&request("cast", "kitchen", 1)).unwrap();
        rig.apply(r#"{"v":2,"t":"join","zone":"study","target":"kitchen"}"#);
        rig.sessions.reconcile();
        assert!(rig.sessions.in_session("cast"), "the group still plays it");
        rig.report(1, Event::Opened(media("Duet")));
        let group = rig.state.player_group("p0").unwrap();
        assert_ne!(group, "kitchen", "the two rooms are a group of their own");
        assert_eq!(rig.title(&group).as_deref(), Some("Duet"));
        rig.report(1, ENDED);
        assert_eq!(
            (rig.plays("kitchen"), rig.plays("study")),
            ("none".to_string(), "none".to_string())
        );
    }

    #[test]
    fn a_held_session_that_fails_says_so_once_and_leaves_the_group_to_its_caller() {
        let rig = Rig::new();
        let woken = rig.state.take_conductor_wake().unwrap();
        assert_eq!(rig.hold(&request("alarm:a", "kitchen", 1)), 0);
        while woken.try_recv().is_ok() {}
        rig.report(
            1,
            Event::Failed {
                reason: "http status 404".to_string(),
            },
        );
        assert_eq!(rig.plays("kitchen"), "player:p0", "the caller's to change");
        assert_eq!(rig.sessions.player_of("alarm:a"), None);
        assert!(woken.try_recv().is_ok(), "the caller is woken to act on it");
        assert_eq!(
            rig.sessions.take_ended(),
            [Ended {
                owner: "alarm:a".to_string(),
                failure: Some("http status 404".to_string()),
            }]
        );
        assert!(rig.sessions.take_ended().is_empty());
    }

    /// An end reported here would ring the alarm's fallback chime over what
    /// the person chose.
    #[test]
    fn a_held_session_whose_room_was_given_something_else_is_released_and_not_reported_ended() {
        let rig = Rig::new();
        rig.hold(&request("alarm:a", "kitchen", 1));
        rig.apply(r#"{"v":2,"t":"take","target":"kitchen","source":"stream"}"#);
        rig.sessions.reconcile();
        assert_eq!(rig.sessions.player_of("alarm:a"), None);
        assert!(!rig.sessions.any_held());
        assert!(rig.sessions.take_ended().is_empty());
        assert_eq!(rig.plays("kitchen"), "stream");
    }

    /// The alarm's end must not leave the room on the cast's player: nobody
    /// feeds it any more, and every play in another room would be refused
    /// for it.
    #[test]
    fn after_an_alarm_took_a_casts_room_another_room_can_play_on_that_player() {
        let rig = Rig::new();
        rig.apply(
            r#"{"v":2,"t":"alarm_set","alarm":"wake","target":"kitchen","time":"07:00","days":[],"source":"chime:bell","volume":0.300,"ramp_s":0,"duration_min":1,"enabled":true}"#,
        );
        let mut schedule = chorus_schedule_runtime::Runtime::new(chorus_schedule::Zone::utc());
        // `s` seconds after 06:59:59 on some day.
        let mut tick = |s: u64| {
            let utc = 7 * 3_600 - 1 + s as i64;
            rig.state
                .runtime(|zones| schedule.tick(s * 1_000_000_000, utc, zones));
        };
        tick(0);
        rig.sessions.play(&request("cast", "kitchen", 1)).unwrap();
        tick(1);
        assert_eq!(rig.plays("kitchen"), "chime:bell");
        rig.sessions.reconcile();
        assert!(!rig.sessions.in_session("cast"), "the cast is over");
        // The alarm's minute ends, then its 2 s fade.
        tick(61);
        tick(63);
        assert_eq!(rig.plays("kitchen"), "none");
        // What a play in the study asks of the room model.
        rig.apply(r#"{"v":2,"t":"take","target":"study","source":"player:p0"}"#);
        assert_eq!(rig.plays("study"), "player:p0");
    }

    #[test]
    fn a_clip_mixed_over_a_room_lives_until_its_end_though_no_group_plays_it() {
        let rig = Rig::new();
        let before = rig.state.encoded_state();
        rig.sessions
            .play_over(&request("announce:1", "kitchen", 1), &mut |_| Ok(()))
            .unwrap();
        rig.report(1, Event::Started);
        rig.sessions.reconcile();
        assert!(rig.sessions.in_session("announce:1"));
        assert_eq!(rig.state.encoded_state(), before, "no room shows it");
        rig.report(1, ENDED);
        assert_eq!(
            rig.sessions.take_ended(),
            [Ended {
                owner: "announce:1".to_string(),
                failure: None,
            }]
        );
        assert_eq!(rig.sessions.player_of("announce:1"), None);
    }

    #[test]
    fn a_renderers_late_report_does_not_end_the_held_play_that_followed_it() {
        let rig = Rig::new();
        let first = rig.sessions.held_epoch();
        rig.hold(&request("alarm:a", "kitchen", first));
        // The largest epoch a renderer tags its actions with
        // (`crate::upnp`: a 31-bit base above a 32-bit count).
        rig.report((0x7fff_ffff << 32) | 0xffff_ffff, ENDED);
        assert!(rig.sessions.in_session("alarm:a"));
        assert!(
            rig.sessions.held_epoch() > first,
            "nor one held play's the next"
        );
    }

    #[test]
    fn a_track_that_follows_gaplessly_is_not_shown_under_the_last_ones_name() {
        let rig = Rig::new();
        let mut first = request("cast", "kitchen", 1);
        first.metadata.title = Some("First, as the caller names it".to_string());
        rig.sessions.play(&first).unwrap();
        rig.report(1, Event::Title("First, as the stream names it".to_string()));
        rig.report(1, Event::Boundary(media("Second")));
        assert_eq!(rig.title("kitchen").as_deref(), Some("Second"));
    }

    #[test]
    fn a_next_track_that_fails_or_a_refused_seek_does_not_end_what_plays() {
        let rig = Rig::new();
        rig.sessions.play(&request("cast", "kitchen", 1)).unwrap();
        let reason = "http status 404".to_string();
        rig.report(
            1,
            Event::NextFailed {
                reason: reason.clone(),
            },
        );
        rig.report(1, Event::SeekRefused { reason });
        assert!(rig.sessions.in_session("cast"));
        assert_eq!(rig.plays("kitchen"), "player:p0");
        assert_eq!(rig.sessions.last_failure(0), None);
    }
}
