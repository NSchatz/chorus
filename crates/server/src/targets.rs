//! The targets of a control state: one per room, per saved group and per
//! live group, each with the key the UPnP renderers and the Soloist
//! receivers both name it by (`room:<id>`, `group:<id>`,
//! `live:<member ids, sorted, joined by +>`; `chorus_upnp::uuid::Target`).
//!
//! Read out of the state message the control plane fans out, so anything
//! that follows the fanout sees what a subscriber sees. Shared since goal
//! 17: the UPnP renderers (`crate::upnp`) and the Soloist receiver manager
//! (`crate::soloist`) both follow targets, and the second must work on a
//! server started without `--upnp`.
//!
//! Control code: strings and arithmetic, no PCM, no clock;
//! `audio-path.conf` records it as excluded.

use std::collections::BTreeMap;

use chorus_control::json::{self, Value};
use chorus_upnp::uuid::Target;

/// What a target is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Room,
    Saved,
    Live,
}

/// One target as the control state has it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Spec {
    /// `room:<id>`, `group:<id>` or `live:<members>`: the name the UDN is
    /// made of, and the owner name in the player pool.
    pub(crate) key: String,
    pub(crate) kind: Kind,
    /// The friendlyName.
    pub(crate) name: String,
    /// The member rooms: a saved group's are the saved ones.
    pub(crate) rooms: Vec<String>,
    /// The rooms `volume`, `mute` and `limit` are of: those in the group now
    /// when it is formed, which a room may have left or joined since it was
    /// saved, else `rooms`.
    pub(crate) rooms_now: Vec<String>,
    /// What a `take` names to make this target's rooms play together.
    pub(crate) take: String,
    /// The formed group to set the group volume of, when the target's rooms
    /// are one formed group now (a saved group that is not formed has none).
    pub(crate) group: Option<String>,
    /// Volume in thousandths and mute, as the control state holds them.
    pub(crate) volume: u16,
    pub(crate) mute: bool,
    /// The ceiling of `volume` now, in thousandths: a room's effective limit
    /// (its limit, or a quiet hour's when one is active); for a group the
    /// average of its rooms' effective limits, which is the most the control
    /// plane's group volume (an average of rooms each clamped to its own
    /// limit) can reach.
    pub(crate) limit: u16,
    /// What the target's rooms play now, as the control state spells it
    /// (`stream`, `none`, `line-in:<endpoint>/<input>`, `player:<id>`, ...),
    /// when they are one formed group; empty for a saved group that is not
    /// formed.
    pub(crate) source: String,
    /// The label of the input `source` names, when it names a labelled one:
    /// it may be another room's, so not in `inputs`.
    pub(crate) source_label: Option<String>,
    /// That group's now-playing record, when it has one.
    pub(crate) playing: Option<Playing>,
    /// The inputs the endpoints of the target's rooms offer, as
    /// `<endpoint>/<input>` with a label when the state gives one.
    pub(crate) inputs: Vec<(String, Option<String>)>,
}

/// A group's now-playing record, as far as Info and Time tell it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Playing {
    pub(crate) title: Option<String>,
    pub(crate) artist: Option<String>,
    pub(crate) album: Option<String>,
    pub(crate) art_url: Option<String>,
    pub(crate) duration_ms: Option<u64>,
}

pub(crate) fn thousandths(v: Option<&Value>) -> u16 {
    v.and_then(Value::as_num)
        .and_then(|n| n.parse::<f64>().ok())
        .map_or(0, |f| (f * 1000.0).round().clamp(0.0, 1000.0) as u16)
}

pub(crate) fn strings(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Arr(items)) => items
            .iter()
            .filter_map(|i| i.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn items<'a>(state: &'a Value, key: &str) -> &'a [Value] {
    match state.get(key) {
        Some(Value::Arr(items)) => items,
        _ => &[],
    }
}

pub(crate) fn playing_of(group: &Value) -> Option<Playing> {
    let record = group.get("now_playing")?;
    let text = |key: &str| record.get(key).and_then(Value::as_str).map(str::to_string);
    Some(Playing {
        title: text("title"),
        artist: text("artist"),
        album: text("album"),
        art_url: text("art_url"),
        duration_ms: record
            .get("duration_ms")
            .and_then(Value::as_num)
            .and_then(|n| n.parse().ok()),
    })
}

/// The inputs the state lists, each `<endpoint>/<input>` with its label when
/// the state's `input_labels` has one. A label is kept while its input is not
/// offered, so one with no input in the list is nobody's.
pub(crate) fn inputs_of(state: &Value) -> Vec<(String, Option<String>)> {
    items(state, "inputs")
        .iter()
        .filter_map(Value::as_str)
        .map(|id| (id.to_string(), label_of(state, id)))
        .collect()
}

/// The label the state's `input_labels` gives `input`.
fn label_of(state: &Value, input: &str) -> Option<String> {
    items(state, "input_labels")
        .iter()
        .find(|l| l.get("input").and_then(Value::as_str) == Some(input))
        .and_then(|l| l.get("name").and_then(Value::as_str))
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

/// One room of the state, as the targets need it.
pub(crate) struct RoomFacts {
    name: String,
    volume: u16,
    mute: bool,
    limit: u16,
    group: String,
    endpoints: Vec<String>,
}

/// One formed group of the state.
pub(crate) struct GroupFacts {
    kind: String,
    members: Vec<String>,
    volume: u16,
    source: String,
    playing: Option<Playing>,
}

/// The state's serial and its targets: one per room, per saved group and per
/// live group.
pub(crate) fn specs_of(state: &str) -> Option<(i64, Vec<Spec>)> {
    let state = json::parse(state).ok()?;
    let serial = state
        .get("serial")
        .and_then(Value::as_num)
        .and_then(|n| n.parse().ok())?;
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    let offered = inputs_of(&state);
    let mut rooms: BTreeMap<String, RoomFacts> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for zone in items(&state, "zones") {
        let id = text(zone, "id")?;
        let limit = zone
            .get("effective_limit")
            .or_else(|| zone.get("limit"))
            .map_or(1000, |v| thousandths(Some(v)));
        order.push(id.clone());
        rooms.insert(
            id.clone(),
            RoomFacts {
                name: text(zone, "name").unwrap_or_else(|| id.clone()),
                volume: thousandths(zone.get("volume")),
                mute: zone.get("muted").and_then(Value::as_bool).unwrap_or(false),
                limit,
                group: text(zone, "group").unwrap_or_else(|| id.clone()),
                endpoints: strings(zone.get("endpoints")),
            },
        );
    }
    let mut formed: BTreeMap<String, GroupFacts> = BTreeMap::new();
    for group in items(&state, "groups") {
        let id = text(group, "id")?;
        formed.insert(
            id,
            GroupFacts {
                kind: text(group, "kind").unwrap_or_default(),
                members: strings(group.get("zones")),
                volume: thousandths(group.get("volume")),
                source: text(group, "source").unwrap_or_default(),
                playing: playing_of(group),
            },
        );
    }
    let all_muted = |members: &[String]| {
        !members.is_empty() && members.iter().all(|m| rooms.get(m).is_some_and(|r| r.mute))
    };
    // The average of the members' values, rounded half up: the control
    // plane's group volume, and so the group's ceiling too.
    let average = |members: &[String], of: &dyn Fn(&RoomFacts) -> u16| {
        let sum: u32 = members
            .iter()
            .filter_map(|m| rooms.get(m).map(|r| u32::from(of(r))))
            .sum();
        let n = members.len().max(1) as u32;
        ((2 * sum + n) / (2 * n)) as u16
    };
    // The inputs the endpoints of these rooms offer, in the state's order.
    let inputs_for = |members: &[String]| -> Vec<(String, Option<String>)> {
        offered
            .iter()
            .filter(|(id, _)| {
                id.split_once('/').is_some_and(|(endpoint, _)| {
                    members.iter().any(|m| {
                        rooms
                            .get(m)
                            .is_some_and(|r| r.endpoints.iter().any(|e| e == endpoint))
                    })
                })
            })
            .cloned()
            .collect()
    };
    let playing_in = |group: &str| {
        formed
            .get(group)
            .map(|g| (g.source.clone(), g.playing.clone()))
    };
    let source_label = |source: &str| {
        source
            .strip_prefix("line-in:")
            .and_then(|input| label_of(&state, input))
    };
    let mut specs = Vec::new();
    for id in &order {
        let room = &rooms[id];
        let (source, playing) = playing_in(&room.group).unwrap_or_default();
        let members = vec![id.clone()];
        specs.push(Spec {
            key: Target::Room(id).name(),
            kind: Kind::Room,
            name: room.name.clone(),
            inputs: inputs_for(&members),
            rooms_now: members.clone(),
            rooms: members,
            take: id.clone(),
            group: None,
            volume: room.volume,
            mute: room.mute,
            limit: room.limit,
            source_label: source_label(&source),
            source,
            playing,
        });
    }
    for saved in items(&state, "saved_groups") {
        let id = text(saved, "id")?;
        let members = strings(saved.get("zones"));
        let (group, volume, playing_now) = match formed.get(&id) {
            Some(g) => (Some(id.clone()), g.volume, &g.members),
            // Not formed: the average of its rooms, as the group volume
            // would be.
            None => (None, average(&members, &|r| r.volume), &members),
        };
        let mute = all_muted(playing_now);
        let limit = average(playing_now, &|r| r.limit);
        let (source, playing) = playing_in(&id).unwrap_or_default();
        specs.push(Spec {
            key: Target::Group(&id).name(),
            kind: Kind::Saved,
            name: text(saved, "name").unwrap_or_else(|| id.clone()),
            limit,
            inputs: inputs_for(&members),
            rooms_now: playing_now.clone(),
            rooms: members,
            take: id,
            group,
            volume,
            mute,
            source_label: source_label(&source),
            source,
            playing,
        });
    }
    for (id, g) in &formed {
        if g.kind != "live" {
            continue;
        }
        let mut sorted: Vec<&str> = g.members.iter().map(String::as_str).collect();
        sorted.sort_unstable();
        sorted.dedup();
        // A live group is called by its rooms: their display names in the
        // order of their ids, joined by " + ".
        let name = sorted
            .iter()
            .map(|m| rooms.get(*m).map_or(*m, |r| r.name.as_str()))
            .collect::<Vec<_>>()
            .join(" + ");
        specs.push(Spec {
            key: Target::Live(&sorted).name(),
            kind: Kind::Live,
            name,
            limit: average(&g.members, &|r| r.limit),
            inputs: inputs_for(&g.members),
            rooms: g.members.clone(),
            rooms_now: g.members.clone(),
            take: id.clone(),
            group: Some(id.clone()),
            volume: g.volume,
            mute: all_muted(&g.members),
            source_label: source_label(&g.source),
            source: g.source.clone(),
            playing: g.playing.clone(),
        });
    }
    Some((serial, specs))
}

#[cfg(test)]
mod tests {
    use super::*;

    use chorus_control::zones::{Zone, Zones};

    use crate::control::ControlState;

    /// The labels are read as the control plane writes them: its own
    /// committed state vector.
    #[test]
    fn an_input_carries_the_label_the_state_gives_it() {
        let state = json::parse(include_str!(
            "../../../fixtures/control/v2/state-inputs.json"
        ))
        .unwrap();
        let labels = items(&state, "input_labels");
        assert!(!labels.is_empty(), "the vector has a label");
        let inputs = inputs_of(&state);
        assert_eq!(inputs.len(), items(&state, "inputs").len());
        for (id, name) in &inputs {
            let given = labels
                .iter()
                .find(|l| l.get("input").and_then(Value::as_str) == Some(id))
                .and_then(|l| l.get("name").and_then(Value::as_str));
            assert_eq!(name.as_deref(), given, "{}", id);
        }
        assert!(inputs.contains(&(
            "endpoint-c/line-1".to_string(),
            Some("Kitchen streamer".to_string())
        )));
    }

    #[test]
    fn a_label_of_an_input_not_offered_now_adds_nothing() {
        let state = json::parse(
            r#"{"inputs":["amp/line-1"],"input_labels":[{"input":"hub/tv","name":"TV","role":"line-in"}]}"#,
        )
        .unwrap();
        assert_eq!(inputs_of(&state), [("amp/line-1".to_string(), None)]);
    }

    /// The study has left the group and the kitchen has joined it: the
    /// group's volume is at its ceiling, and the limit says so.
    #[test]
    fn a_formed_saved_groups_limit_is_that_of_the_rooms_in_it_now() {
        let state = concat!(
            r#"{"serial":1,"zones":["#,
            r#"{"id":"den","volume":0.400,"effective_limit":0.400,"group":"up"},"#,
            r#"{"id":"kitchen","volume":0.600,"effective_limit":0.600,"group":"up"},"#,
            r#"{"id":"study","volume":0.100,"effective_limit":1.000,"group":"study"}],"#,
            r#""groups":[{"id":"up","kind":"saved","zones":["den","kitchen"],"volume":0.500}],"#,
            r#""saved_groups":[{"id":"up","name":"Upstairs","zones":["den","study"]}]}"#
        );
        let (_, specs) = specs_of(state).unwrap();
        let saved = specs.iter().find(|s| s.kind == Kind::Saved).unwrap();
        assert_eq!((saved.volume, saved.limit), (500, 500));
        assert_eq!(saved.rooms_now, ["den", "kitchen"], "what a mute reaches");
        assert_eq!(saved.rooms, ["den", "study"]);
    }

    #[test]
    fn thousandths_are_rounded_and_held_to_a_volumes_range() {
        let of = |text: &str| thousandths(Some(&json::parse(text).unwrap()));
        assert_eq!((of("0.343"), of("1.000"), of("0")), (343, 1000, 0));
        assert_eq!((of("1.5"), of("-0.2")), (1000, 0));
        assert_eq!((of("\"0.5\""), thousandths(None)), (0, 0));
    }

    #[test]
    fn a_state_without_a_serial_or_that_is_not_json_has_no_targets() {
        assert!(specs_of(r#"{"zones":[]}"#).is_none());
        assert!(specs_of("{").is_none());
        assert_eq!(specs_of(r#"{"serial":3}"#), Some((3, Vec::new())));
    }

    /// A house of three rooms, asked through its own commands: the states
    /// read here are the ones the control plane writes.
    fn house() -> ControlState {
        let mut zones = Zones::new("127.0.0.1:4010");
        for room in ["den", "kitchen", "study"] {
            zones.add(Zone::new(room)).unwrap();
        }
        let state = ControlState::new(zones, None);
        state.set_players(1);
        state
    }

    fn after(house: &ControlState, commands: &[&str]) -> Vec<Spec> {
        for command in commands {
            house.apply(command).unwrap();
        }
        specs_of(&house.encoded_state()).unwrap().1
    }

    fn by<'a>(specs: &'a [Spec], key: &str) -> &'a Spec {
        specs.iter().find(|s| s.key == key).unwrap()
    }

    fn groups(specs: &[Spec]) -> Vec<&str> {
        specs
            .iter()
            .filter(|s| s.kind != Kind::Room)
            .map(|s| s.key.as_str())
            .collect()
    }

    const DEN_JOINS_KITCHEN: &str = r#"{"v":2,"t":"join","zone":"den","target":"kitchen"}"#;
    const SAVE_UPSTAIRS: &str = concat!(
        r#"{"v":2,"t":"group_save","group":"upstairs","name":"Upstairs","#,
        r#""zones":["den","study"]}"#
    );

    #[test]
    fn a_renamed_room_is_the_same_target_under_a_new_name_alone_and_in_its_group() {
        let house = house();
        after(&house, &[DEN_JOINS_KITCHEN]);
        let specs = after(
            &house,
            &[r#"{"v":2,"t":"name","zone":"kitchen","name":"Galley"}"#],
        );
        let room = by(&specs, "room:kitchen");
        assert_eq!(
            (room.name.as_str(), room.take.as_str()),
            ("Galley", "kitchen")
        );
        let live = by(&specs, "live:den+kitchen");
        assert!(live.name.ends_with(" + Galley"), "{}", live.name);
    }

    #[test]
    fn a_room_taken_out_of_a_group_of_two_ends_that_target_and_the_other_plays_on() {
        let house = house();
        let together = after(
            &house,
            &[
                r#"{"v":2,"t":"take","target":"kitchen","source":"player:p0"}"#,
                DEN_JOINS_KITCHEN,
            ],
        );
        assert_eq!(groups(&together), ["live:den+kitchen"]);
        let apart = after(&house, &[r#"{"v":2,"t":"take","target":"den"}"#]);
        assert!(groups(&apart).is_empty());
        assert_eq!(by(&apart, "room:kitchen").source, "player:p0");
    }

    #[test]
    fn a_saved_group_is_one_target_whether_its_rooms_play_together_or_not() {
        let house = house();
        let apart = after(&house, &[SAVE_UPSTAIRS]);
        assert_eq!(groups(&apart), ["group:upstairs"]);
        let saved = by(&apart, "group:upstairs");
        // Nothing is formed: no group volume to set, nothing playing.
        assert_eq!((saved.group.as_deref(), saved.source.as_str()), (None, ""));

        let take = format!(
            r#"{{"v":2,"t":"take","target":"{}","source":"stream"}}"#,
            saved.take
        );
        let formed = after(&house, &[&take]);
        assert_eq!(groups(&formed), ["group:upstairs"]);
        let saved = by(&formed, "group:upstairs");
        assert_eq!(
            (saved.group.as_deref(), saved.source.as_str()),
            (Some("upstairs"), "stream")
        );
    }

    #[test]
    fn a_saved_group_deleted_while_it_plays_is_still_a_target_by_its_rooms() {
        let house = house();
        let specs = after(
            &house,
            &[
                SAVE_UPSTAIRS,
                r#"{"v":2,"t":"take","target":"upstairs","source":"stream"}"#,
                r#"{"v":2,"t":"group_delete","group":"upstairs"}"#,
            ],
        );
        assert_eq!(groups(&specs), ["live:den+study"]);
        let live = by(&specs, "live:den+study");
        assert_eq!(live.source, "stream");
        // What it is taken by is what the control plane still calls it.
        let take = format!(r#"{{"v":2,"t":"take","target":"{}"}}"#, live.take);
        house.apply(&take).unwrap();
    }
}
