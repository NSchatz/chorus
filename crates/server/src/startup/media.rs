//! The third phase of a start: what the slots play and what carries it. The
//! router with its fanouts, the rings the line-ins, the players and the Soloist
//! receivers are written into, and the chimes and the measurement sweep,
//! rendered, all before the audio thread exists, so that it allocates nothing
//! for them.
//!
//! `main` runs this phase after it has taken the memory lock, which covers
//! what is allocated before it and after it: a start that the lock refuses
//! makes none of this. Nothing here can refuse.

use std::sync::Arc;

use chorus_audio::{MonotonicTimeline, StreamFormat};

use crate::config::ServerConfig;
use crate::control::ControlState;
use crate::linein::LineIns;
use crate::mixer::MixPort;
use crate::player::player_list;
use crate::playerport::{PlayerPort, PLAYER_RING_MS};
use crate::router::Router;
use crate::slots::SlotMedia;
use crate::soloist::Link;
use crate::soloistport::{self, SoloistPort};
use crate::soloistreader::ReaderStats;
use crate::stream::Fanout;
use crate::sweep::{SweepPort, SweepProgram};

/// What this phase made. No thread reads or writes any of it yet.
pub struct Media {
    /// What attaches each session to a stream.
    pub router: Arc<Router>,
    /// The router's first fanout: the one stream's, without `--slots`.
    pub fanout: Arc<Fanout>,
    /// What the audio thread takes; empty without `--slots`.
    pub slot_media: SlotMedia,
    /// The line-ins, with `--slots` and a control plane.
    pub line_ins: Option<Arc<LineIns>>,
    /// The player ports again, for the threads that write into them.
    pub player_ports: Vec<Arc<PlayerPort>>,
    /// The announcement mixes' ports again, for the announcer.
    pub mix_ports: Vec<Arc<MixPort>>,
    /// The measurement sweep again, for the measurer.
    pub sweep_media: Option<(SweepProgram, Arc<SweepPort>)>,
    /// What each Soloist receiver's reader thread counts.
    pub soloist_readers: Vec<Arc<ReaderStats>>,
    /// What the Soloist receivers' threads share with the conductor and the
    /// control plane, with `--soloist-receivers`.
    pub soloist_link: Option<Arc<Link>>,
}

impl Media {
    /// Allocate and render what `config` asks for at `format`, and tell the
    /// control state, if there is one, what it can hand out. `timeline` is the
    /// process's one timeline. Prints what it made; starts no thread.
    pub fn prepare(
        config: &ServerConfig,
        format: &StreamFormat,
        control: Option<&Arc<ControlState>>,
        timeline: MonotonicTimeline,
    ) -> Media {
        let (router, fanout) = open_router(config, control, timeline);
        let (slot_media, line_ins) = fill_slots(config, format, control, &router);
        // The audio thread takes the media; the player threads, which `main`
        // creates with the rest, each take the producer's side of one port.
        let player_ports = slot_media.players.clone();
        let mix_ports = slot_media.mixes.clone();
        let sweep_media = slot_media.sweep.clone();
        if let Some(state) = control {
            state.set_players(player_ports.len());
        }
        let (soloist_readers, soloist_link) = link_soloists(config, control, &slot_media);
        Media {
            router,
            fanout,
            slot_media,
            line_ins,
            player_ports,
            mix_ports,
            sweep_media,
            soloist_readers,
            soloist_link,
        }
    }
}

/// The router, its first fanout, and its light tap handed to the control
/// state.
fn open_router(
    config: &ServerConfig,
    control: Option<&Arc<ControlState>>,
    timeline: MonotonicTimeline,
) -> (Arc<Router>, Arc<Fanout>) {
    // One stream and its one fanout, or `--slots S` of them and the silent
    // one; either way the router is what attaches each session to one.
    let router = Arc::new(if config.slots > 0 {
        // (ADR 0175) Two announcement mixes a player: one for the clip a
        // player plays and one for the mix whose music is still coming back
        // when that player's next clip starts.
        // (ADR 0195) And, last, the measurement sweep's stream.
        Router::slotted_with_mixes_and_sweep(config.slots, 2 * config.players)
    } else {
        Router::single(Arc::new(Fanout::new()))
    });
    let fanout = Arc::clone(&router.fanouts()[0]);
    // The visualizer stream's tap for HTTP subscribers (`GET /api/visualizer`,
    // `crate::lights`): the router owns it, the control plane hands a
    // subscriber to it, and its frames are stamped on this timeline.
    if let Some(state) = control {
        state.set_lights(Arc::clone(router.lights()), timeline);
    }
    (router, fanout)
}

/// What the slots play that is not the configured stream, and the line-ins.
/// Both are empty without `--slots`.
fn fill_slots(
    config: &ServerConfig,
    format: &StreamFormat,
    control: Option<&Arc<ControlState>>,
    router: &Router,
) -> (SlotMedia, Option<Arc<LineIns>>) {
    // What the slots' own inputs are made of, before the audio thread
    // exists: every chime rendered at this server's format, and one line-in
    // port per slot. (goal 17) An input may play in any number of groups,
    // and every group that plays one holds a slot, so at most S inputs play
    // at once and S ports are enough; a port is one input's, however many
    // slots cut it.
    let mut media = SlotMedia::default();
    let mut line_ins = None;
    if config.slots > 0 {
        if let Some(pcm) = chorus_schedule::PcmFormat::from_name(&config.sample_format) {
            for chime in chorus_schedule::chime::CHIMES {
                if let Ok(bytes) =
                    chorus_schedule::render(chime, format.sample_rate_hz, format.channels, pcm)
                {
                    media.chimes.push(Arc::from(bytes));
                }
            }
        }
        if let Some(state) = control {
            let state = Arc::clone(state);
            let l = Arc::new(LineIns::new(
                *format,
                config.slots,
                Box::new(move || state.wake_conductor()),
            ));
            media.ports = l.ports().to_vec();
            line_ins = Some(l);
        }
        // (goal 16) The player ports, `--players` of them, each a ring at
        // this server's format, allocated here before the audio thread
        // exists. None without the flag, and then nothing after this
        // mentions them.
        media.players = (0..config.players)
            .map(|_| Arc::new(PlayerPort::for_format(format)))
            .collect();
        // (ADR 0175) What the audio thread says about each announcement
        // mix; the mixers themselves are allocated by the audio thread
        // before its first tick.
        media.mixes = (0..router.mixes())
            .map(|_| Arc::new(MixPort::new()))
            .collect();
        // (ADR 0195) The measurement sweep's program (the silence before
        // it, `Sweep::recommended` at this server's rate on every channel,
        // the silence after it), rendered here so the audio thread
        // allocates nothing for it, and what that thread says about it.
        media.sweep = Some((
            SweepProgram::render(format.sample_rate_hz, format.channels, format.sample_format),
            Arc::new(SweepPort::new()),
        ));
        // (goal 17) The Soloist receivers' ports, `--soloist-receivers` of
        // them, allocated here like the player ports. None without the
        // flag.
        media.soloists = (0..config.soloist.receivers)
            .map(|_| Arc::new(SoloistPort::for_format(format)))
            .collect();
        println!(
            "chorus-server: slot-media chimes={} rendered_bytes={} line_in_ports={}",
            media.chimes.len(),
            media.chimes.iter().map(|c| c.len()).sum::<usize>(),
            media.ports.len()
        );
        if !media.players.is_empty() {
            println!(
                "chorus-server: players count={} ids={} ring_ms={} ring_frames={}",
                media.players.len(),
                player_list(media.players.len()),
                PLAYER_RING_MS,
                media.players[0].capacity()
            );
        }
    }
    (media, line_ins)
}

/// The Soloist receivers' counters and the link over the ports in `media`,
/// handed to the control state.
fn link_soloists(
    config: &ServerConfig,
    control: Option<&Arc<ControlState>>,
    media: &SlotMedia,
) -> (Vec<Arc<ReaderStats>>, Option<Arc<Link>>) {
    // (goal 17) The Soloist receivers: what the conductor, the control plane
    // and the manager thread share. `None` without `--soloist-receivers`,
    // and then no Soloist code runs.
    let soloist_readers: Vec<Arc<ReaderStats>> = media
        .soloists
        .iter()
        .map(|_| Arc::new(ReaderStats::default()))
        .collect();
    let soloist_link = (!media.soloists.is_empty())
        .then(|| Arc::new(Link::new(media.soloists.clone(), soloist_readers.clone())));
    if let (Some(state), Some(link)) = (control, &soloist_link) {
        state.soloist_through(Arc::clone(link));
        println!(
            "chorus-server: soloist receivers={} dir={} grace_s={} volume={} alarms={} \
             ring_ms={} fill_target_ms={}",
            link.receivers(),
            config.soloist.dir.as_deref().unwrap_or(""),
            config.soloist.grace_s,
            config.soloist.volume.name(),
            if config.soloist.alarms { "on" } else { "off" },
            soloistport::RING_MS,
            soloistport::FILL_TARGET_MS
        );
    }
    (soloist_readers, soloist_link)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_slots_nothing_is_allocated_for_them() {
        let mut config = ServerConfig {
            slots: 0,
            players: 2,
            ..ServerConfig::default()
        };
        config.soloist.receivers = 2;
        let format = StreamFormat::new(48_000, 2, "pcm_s16le").unwrap();
        let made = Media::prepare(&config, &format, None, MonotonicTimeline::new());
        assert_eq!(made.router.fanouts().len(), 1);
        assert!(made.slot_media.chimes.is_empty());
        assert!(made.slot_media.players.is_empty());
        assert!(made.slot_media.mixes.is_empty());
        assert!(made.slot_media.sweep.is_none());
        assert!(made.soloist_link.is_none());
    }
}
