//! The room model as the conductor plans over it, and what a room's players
//! and controllers are told of it: pure functions of the model.

use chorus_control::rooms::{NowPlaying, PlayState, Role, Source};
use chorus_control::sound::Polarity;
use chorus_control::zones::Zone;
use chorus_protocol::v2::{
    roles, sound_flags, sound_fold, ControllerState, Playback, RoomVolume, Sound, SoundFilter,
};

use crate::controller::THOUSANDTHS_PER_POINT;
use crate::router::SessionStart;

/// What a room's players are told on the audio wire: the gain to play at
/// (the volume, 0 when muted), never above the room's effective limit even
/// though the model already clamps it (the server's clamp is the first line,
/// ADR 0074), and that limit; at once (`ramp_ms` 0, ASSUMED: a person's
/// change is applied as it is made, with no de-click ramp).
pub fn room_volume_of(zone: &Zone) -> RoomVolume {
    let limit = zone.effective_limit().thousandths().min(1_000);
    RoomVolume {
        gain: zone.gain().thousandths().min(limit) as u16,
        limit: limit as u16,
        ramp_ms: 0,
    }
}

/// What one player of a room is told on the audio wire about the room's
/// sound (docs/protocol.md, "0x39 sound"; goal 12): the room's tone, flags,
/// bass management and correction filters, all the catalog's values in the
/// wire's own units (no conversion: both are whole dB, Hz, hundredths of a dB
/// and thousandths), plus `endpoint`'s channel position in the room's bonded
/// set (0 when it is in none) and whether the set has a sub. Every member of
/// a set gets the room's whole stream and does its own bass management from
/// these two.
///
/// Goal 13 adds the theater block: the room's `tv_upmix`, and `fold`, what
/// the room's bonded set lacks (no centre member, no surround pair), so a
/// front member folds those channels of a 5.1 stream into its own (ITU-R
/// BS.775-4 Table 2, `docs/dsp.md` "The theater maps"). Only the FL and FR
/// members are told a fold (no other role folds); a room with no set folds
/// nothing: its endpoint plays the stream as it is.
pub fn sound_of(zone: &Zone, endpoint: &str) -> Sound {
    let s = &zone.sound;
    let mut flags = 0u8;
    for (on, bit) in [
        (s.loudness, sound_flags::LOUDNESS),
        (s.night, sound_flags::NIGHT),
        (s.speech, sound_flags::SPEECH),
        (zone.room_eq.enabled, sound_flags::ROOM_EQ),
        (
            zone.bass.sub_polarity == Polarity::Inverted,
            sound_flags::SUB_INVERTED,
        ),
    ] {
        if on {
            flags |= bit;
        }
    }
    Sound {
        bass_db: s.bass,
        treble_db: s.treble,
        flags,
        role: zone.role_of(endpoint).map_or(0, |r| r.position()),
        sub_present: zone.has_sub(),
        crossover_hz: zone.bass.crossover_hz,
        sub_level_cdb: zone.bass.sub_level_cdb,
        filters: zone
            .room_eq
            .filters
            .iter()
            .map(|f| SoundFilter {
                freq_hz: f.freq_hz,
                gain_cdb: f.gain_cdb,
                q_milli: f.q_milli,
            })
            .collect(),
        tv_upmix: s.tv_upmix.wire(),
        // Only a front member folds; every other member is told 0, so what
        // it is sent is what goal 12 sent it.
        fold: match zone.role_of(endpoint) {
            Some(Role::Fl | Role::Fr) => {
                fold_of(&zone.bond.iter().map(|m| m.role).collect::<Vec<_>>())
            }
            _ => 0,
        },
    }
}

/// `sound`'s `fold` bits for a bonded set of `roles`: what it lacks. No set,
/// no fold.
pub fn fold_of(roles: &[Role]) -> u8 {
    if roles.is_empty() {
        return 0;
    }
    let mut fold = 0;
    if !roles.contains(&Role::Fc) {
        fold |= sound_fold::CENTRE;
    }
    if !roles
        .iter()
        .any(|r| matches!(r, Role::Bl | Role::Br | Role::Sl | Role::Sr))
    {
        fold |= sound_fold::SURROUND;
    }
    fold
}

/// What a room's controllers are shown (docs/protocol.md, "0x33 controller
/// state"): its volume in points, its mute and its group.
///
/// `playing` is what the room's group's player source is playing, when the
/// runtime has said (goal 16): a room whose group is paused shows paused.
/// Every other room is playing, because the server streams to every attached
/// endpoint; a player that is buffering is shown as playing, the wire having
/// no third word (`docs/protocol.md`).
pub fn controller_state_of(zone: &Zone, playing: Option<&NowPlaying>) -> ControllerState {
    let points =
        (i64::from(zone.volume.thousandths()) + THOUSANDTHS_PER_POINT / 2) / THOUSANDTHS_PER_POINT;
    ControllerState {
        volume: points.clamp(0, 100) as u8,
        muted: zone.muted,
        playback: match playing.map(|p| p.state) {
            Some(PlayState::Paused) => Playback::Paused,
            _ => Playback::Playing,
        },
        group: zone.group.clone(),
    }
}

/// The group a stream slot serves, as the conductor routes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotGroup {
    /// The group.
    pub group: String,
    /// What it plays.
    pub source: Source,
    /// Its rooms, in configured order.
    pub rooms: Vec<String>,
    /// (goal 13) For a line-in source: whether it may play in low-latency
    /// mode. An input with an autoplay rule follows the rule's `low_latency`;
    /// one without a rule may (the rule's default, ASSUMED for a command).
    pub low_latency: bool,
}

/// One room as the conductor routes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomView {
    /// The room's id.
    pub id: String,
    /// Its endpoints attached now.
    pub present: Vec<String>,
    /// Every endpoint it has had.
    pub endpoints: Vec<String>,
    /// What its players are told.
    pub room_volume: RoomVolume,
    /// What each of its endpoints is told about the room's sound, by
    /// endpoint: the same room values, each with its own role.
    pub sounds: Vec<(String, Sound)>,
    /// What its controllers are shown.
    pub controller_state: ControllerState,
    /// The fanout its group is served on: the one stream (0) in the
    /// one-stream shape, its group's slot in the slot shape, `None` when its
    /// group has no slot (source `none`).
    pub route: Option<usize>,
    /// (goal 13) Its A/V trim, ms: positive delays the audio; the TV relay
    /// moves its stamps by it (`crate::tvrelay`).
    pub av_trim_ms: i16,
    /// (voice, P8) Whether the room has voice switched on: what its voice
    /// endpoints are told as `voice_control.uplink`.
    pub voice_enabled: bool,
}

/// The room model, read once, as the conductor plans over it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Snapshot {
    /// Every room.
    pub rooms: Vec<RoomView>,
    /// The group each stream slot serves (`None`: a free slot); empty in
    /// the one-stream shape.
    pub slots: Vec<Option<SlotGroup>>,
}

impl RoomView {
    /// The `sound` for one of this room's endpoints (role 0 for one the
    /// membership does not name, which a present endpoint always is in).
    pub fn sound_for(&self, endpoint: &str) -> Option<&Sound> {
        self.sounds
            .iter()
            .find(|(e, _)| e == endpoint)
            .map(|(_, s)| s)
    }
}

impl Snapshot {
    /// The room an endpoint plays in: the one it is attached to now, else the
    /// one whose membership names it (the rule `ControlState::controller`
    /// uses, so a button and the audio agree on the room).
    pub fn room_of(&self, endpoint: &str) -> Option<&RoomView> {
        self.rooms
            .iter()
            .find(|r| r.present.iter().any(|e| e == endpoint))
            .or_else(|| {
                self.rooms
                    .iter()
                    .find(|r| r.endpoints.iter().any(|e| e == endpoint))
            })
    }

    /// Where a session of `endpoint` with `roles` belongs, and what it is
    /// told. A session in no room is routed to `idle` and told nothing: there
    /// is no room limit to send it, and in the slot shape it hears silence.
    pub fn start(&self, endpoint: &str, session_roles: u16, idle: usize) -> SessionStart {
        let Some(room) = self.room_of(endpoint) else {
            return SessionStart {
                route: idle,
                ..SessionStart::default()
            };
        };
        SessionStart {
            route: room.route.unwrap_or(idle),
            room_volume: (session_roles & roles::PLAYER != 0).then_some(room.room_volume),
            sound: if session_roles & roles::PLAYER != 0 {
                room.sound_for(endpoint).cloned()
            } else {
                None
            },
            controller_state: (session_roles & roles::CONTROLLER != 0)
                .then(|| room.controller_state.clone()),
            ..SessionStart::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_front_member_is_told_what_its_set_lacks_and_the_rooms_tv_upmix() {
        use chorus_control::rooms::{BondMember, Role};
        use chorus_control::theater::TvUpmix;
        // Every layout validate_layout allows, and what a front member folds.
        assert_eq!(fold_of(&[]), 0, "no set, no fold");
        assert_eq!(
            fold_of(&[Role::Fl, Role::Fr]),
            sound_fold::CENTRE | sound_fold::SURROUND
        );
        assert_eq!(
            fold_of(&[Role::Fl, Role::Fr, Role::Lfe]),
            sound_fold::CENTRE | sound_fold::SURROUND
        );
        assert_eq!(
            fold_of(&[Role::Fl, Role::Fr, Role::Fc]),
            sound_fold::SURROUND
        );
        assert_eq!(
            fold_of(&[Role::Fl, Role::Fr, Role::Fc, Role::Lfe, Role::Sl, Role::Sr]),
            0
        );
        assert_eq!(
            fold_of(&[Role::Fl, Role::Fr, Role::Fc, Role::Bl, Role::Br]),
            0
        );
        let mut z = Zone::new("lounge");
        z.sound.tv_upmix = TvUpmix::Ambient;
        z.bond = [("a", Role::Fl), ("b", Role::Fr), ("c", Role::Lfe)]
            .into_iter()
            .map(|(e, role)| BondMember {
                endpoint: e.to_string(),
                role,
            })
            .collect();
        let fl = sound_of(&z, "a");
        assert_eq!((fl.role, fl.fold, fl.tv_upmix), (1, 3, 1));
        let sub = sound_of(&z, "c");
        assert_eq!((sub.role, sub.fold, sub.tv_upmix), (4, 0, 1));
    }
}
