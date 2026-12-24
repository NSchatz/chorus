//! Printing a part of the state message.
//!
//! With `--json` the output is the server's own JSON: the part asked for, cut
//! out of the state message and written back with the catalog's canonical
//! writer, which keeps every member's order and every number's digits. So a
//! `--json` output is a substring of the state the server sent wherever the
//! part is one value of it, and nothing here ever reformats a number.
//!
//! Without it the output is a table or `key: value` lines for a person. That
//! form is not a contract; scripts use `--json`.

use chorus_control::catalog::one_line;
use chorus_control::json::{self, Value};

use crate::parse::{Target, View};

/// The array under `key`, or nothing where the state has no such member (the
/// server leaves `speakers`, `key_changes` and `firmware` out when empty).
fn items<'a>(state: &'a Value, key: &str) -> &'a [Value] {
    match state.get(key) {
        Some(Value::Arr(items)) => items,
        _ => &[],
    }
}

/// A value as a person reads it.
fn plain(value: &Value) -> String {
    match value {
        Value::Null => "-".to_string(),
        Value::Bool(true) => "yes".to_string(),
        Value::Bool(false) => "no".to_string(),
        Value::Num(digits) => digits.clone(),
        Value::Str(text) if text.is_empty() => "-".to_string(),
        Value::Str(text) => one_line(text).into_owned(),
        Value::Arr(items) if items.is_empty() => "-".to_string(),
        Value::Arr(items)
            if items
                .iter()
                .all(|i| !matches!(i, Value::Arr(_) | Value::Obj(_))) =>
        {
            items.iter().map(plain).collect::<Vec<_>>().join(",")
        }
        nested => json::write(nested),
    }
}

/// The member `key` of `value`, as a person reads it.
fn cell(value: &Value, key: &str) -> String {
    value.get(key).map(plain).unwrap_or_else(|| "-".to_string())
}

fn has_id(value: &Value, id: &str) -> bool {
    value.get("id").and_then(Value::as_str) == Some(id)
}

fn ids(values: &[Value]) -> String {
    let ids: Vec<&str> = values
        .iter()
        .filter_map(|v| v.get("id").and_then(Value::as_str))
        .collect();
    if ids.is_empty() {
        "none".to_string()
    } else {
        ids.join(", ")
    }
}

/// Left-aligned columns, two spaces apart, no trailing spaces.
fn table(head: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = head.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let mut out = String::new();
    let mut line = |cells: Vec<&str>| {
        let mut text = String::new();
        for (cell, width) in cells.iter().zip(&widths) {
            text.push_str(cell);
            text.extend(std::iter::repeat_n(' ', width - cell.chars().count() + 2));
        }
        out.push_str(text.trim_end());
        out.push('\n');
    };
    line(head.to_vec());
    for row in rows {
        line(row.iter().map(String::as_str).collect());
    }
    out
}

/// Every member of an object as a `key: value` line.
fn lines(object: &Value) -> String {
    let mut out = String::new();
    if let Value::Obj(members) = object {
        for (key, value) in members {
            out.push_str(&format!("{}: {}\n", key, plain(value)));
        }
    }
    out
}

fn json_line(value: &Value) -> String {
    format!("{}\n", json::write(value))
}

fn object(members: Vec<(&str, Value)>) -> Value {
    Value::Obj(
        members
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
    )
}

fn array(items: &[Value]) -> Value {
    Value::Arr(items.to_vec())
}

fn room<'a>(state: &'a Value, id: &str) -> Result<&'a Value, String> {
    let zones = items(state, "zones");
    zones
        .iter()
        .find(|z| has_id(z, id))
        .ok_or_else(|| format!("there is no room '{}'; the rooms are {}", id, ids(zones)))
}

fn rooms(state: &Value) -> String {
    let zones = items(state, "zones");
    if zones.is_empty() {
        return "no rooms\n".to_string();
    }
    let count = |zone: &Value, key: &str| match zone.get(key) {
        Some(Value::Arr(items)) => items.len(),
        _ => 0,
    };
    // (goal 16) What each room is playing, a column that exists only when
    // some room says: a house with no player prints the table it always did.
    let any_playing = zones.iter().any(|z| z.get("now_playing").is_some());
    let rows: Vec<Vec<String>> = zones
        .iter()
        .map(|z| {
            let mut row = vec![
                cell(z, "id"),
                cell(z, "name"),
                cell(z, "group"),
                cell(z, "volume"),
                cell(z, "muted"),
                // A v1 state has no limit; the cell says so rather than guess.
                cell(z, "effective_limit"),
                format!("{}/{}", count(z, "present"), count(z, "endpoints")),
            ];
            if any_playing {
                row.push(
                    z.get("now_playing")
                        .map_or_else(|| "-".to_string(), playing),
                );
            }
            row
        })
        .collect();
    let mut head = vec![
        "ROOM", "NAME", "GROUP", "VOLUME", "MUTED", "LIMIT", "PRESENT",
    ];
    if any_playing {
        head.push("PLAYING");
    }
    table(&head, &rows)
}

/// A now-playing record as one cell: the title and the artist where they are
/// known, and the state when it is not `playing`.
fn playing(record: &Value) -> String {
    let text = |key: &str| record.get(key).and_then(Value::as_str);
    let what = match (text("title"), text("artist")) {
        (Some(title), Some(artist)) => format!("{} - {}", title, artist),
        (Some(one), None) | (None, Some(one)) => one.to_string(),
        (None, None) => "-".to_string(),
    };
    match text("state") {
        Some("playing") | None => what,
        Some(state) => format!("{} ({})", what, state),
    }
}

fn groups(state: &Value) -> String {
    let live = items(state, "groups");
    let saved = items(state, "saved_groups");
    let mut out = if live.is_empty() {
        "no groups\n".to_string()
    } else {
        let rows: Vec<Vec<String>> = live
            .iter()
            .map(|g| {
                vec![
                    cell(g, "id"),
                    cell(g, "kind"),
                    cell(g, "volume"),
                    cell(g, "source"),
                    cell(g, "zones"),
                ]
            })
            .collect();
        table(&["GROUP", "KIND", "VOLUME", "SOURCE", "ROOMS"], &rows)
    };
    if !saved.is_empty() {
        let rows: Vec<Vec<String>> = saved
            .iter()
            .map(|g| {
                vec![
                    cell(g, "id"),
                    cell(g, "name"),
                    cell(g, "active"),
                    cell(g, "zones"),
                ]
            })
            .collect();
        out.push('\n');
        out.push_str(&table(&["SAVED", "NAME", "ACTIVE", "ROOMS"], &rows));
    }
    out
}

fn volume<'a>(state: &'a Value, target: &Target) -> Result<(&'a Value, String), String> {
    match target {
        Target::Room(id) => {
            let zone = room(state, id)?;
            let mut line = format!(
                "{} volume={} muted={}",
                id,
                cell(zone, "volume"),
                cell(zone, "muted")
            );
            if zone.get("limit").is_some() {
                line.push_str(&format!(
                    " limit={} effective_limit={}",
                    cell(zone, "limit"),
                    cell(zone, "effective_limit")
                ));
            }
            line.push('\n');
            Ok((zone, line))
        }
        Target::Group(id) => {
            let groups = items(state, "groups");
            let group = groups.iter().find(|g| has_id(g, id)).ok_or_else(|| {
                format!(
                    "there is no group '{}' now; the groups are {}",
                    id,
                    ids(groups)
                )
            })?;
            let line = format!(
                "{} volume={} rooms={}\n",
                id,
                cell(group, "volume"),
                cell(group, "zones")
            );
            Ok((group, line))
        }
    }
}

/// `on`, `off`, or `-` where the state has no such member.
fn switch(value: &Value, key: &str) -> &'static str {
    match value.get(key).and_then(Value::as_bool) {
        Some(true) => "on",
        Some(false) => "off",
        None => "-",
    }
}

/// How a room sounds, each setting under the word `sound set` takes.
fn sound(zone: &Value) -> String {
    let none = Value::Null;
    let tone = zone.get("sound").unwrap_or(&none);
    let sub = zone.get("bass_management").unwrap_or(&none);
    let used = match sub.get("active").and_then(Value::as_bool) {
        Some(false) => " (no sub in the room's bonded set)",
        _ => "",
    };
    format!(
        "bass: {} dB\ntreble: {} dB\nloudness: {}\nnight: {}\nspeech: {}\ntv-upmix: {}\n\
         sub: crossover {} Hz, level {} dB, polarity {}{}\nav-trim: {} ms\n",
        cell(tone, "bass"),
        cell(tone, "treble"),
        switch(tone, "loudness"),
        switch(tone, "night"),
        switch(tone, "speech"),
        cell(tone, "tv_upmix"),
        cell(sub, "crossover_hz"),
        cell(sub, "sub_level_db"),
        cell(sub, "sub_polarity"),
        used,
        cell(zone, "av_trim_ms"),
    )
}

/// Every room's object cut down to `keys`.
fn zones_with(state: &Value, keys: &[&str]) -> Value {
    let cut = |zone: &Value| {
        object(
            keys.iter()
                .filter_map(|key| zone.get(key).map(|value| (*key, value.clone())))
                .collect(),
        )
    };
    Value::Arr(items(state, "zones").iter().map(cut).collect())
}

/// The bonded sets, each member as `bonds set` takes it.
fn bonds(state: &Value) -> String {
    let rows: Vec<Vec<String>> = items(state, "zones")
        .iter()
        .filter(|z| !items(z, "bond").is_empty())
        .map(|z| {
            let members: Vec<String> = items(z, "bond")
                .iter()
                .map(|m| format!("{}:{}", cell(m, "endpoint"), cell(m, "role")))
                .collect();
            vec![cell(z, "id"), members.join(" ")]
        })
        .collect();
    if rows.is_empty() {
        return "no bonded sets\n".to_string();
    }
    table(&["ROOM", "MEMBERS"], &rows)
}

fn inputs(state: &Value) -> String {
    let inputs = items(state, "inputs");
    if inputs.is_empty() {
        return "no inputs\n".to_string();
    }
    let rows: Vec<Vec<String>> = inputs
        .iter()
        .map(|input| {
            let name = plain(input);
            let source = format!("line-in:{}", name);
            let playing: Vec<Value> = items(state, "groups")
                .iter()
                .filter(|g| g.get("source").and_then(Value::as_str) == Some(source.as_str()))
                .filter_map(|g| g.get("id").cloned())
                .collect();
            vec![name, plain(&Value::Arr(playing))]
        })
        .collect();
    table(&["INPUT", "PLAYING IN"], &rows)
}

fn input_labels(state: &Value) -> String {
    let labels = items(state, "input_labels");
    if labels.is_empty() {
        return "no labelled inputs\n".to_string();
    }
    let rows: Vec<Vec<String>> = labels
        .iter()
        .map(|l| vec![cell(l, "input"), cell(l, "role"), cell(l, "name")])
        .collect();
    table(&["INPUT", "ROLE", "NAME"], &rows)
}

/// The Soloist receivers: the warning first (it is what the owner must act
/// on), then the build, the receivers and the targets left without one.
fn soloist(state: &Value) -> String {
    let Some(soloist) = state.get("soloist") else {
        return "this server runs no Soloist receiver (--soloist-receivers)\n".to_string();
    };
    let mut text = String::new();
    if let Some(warning) = soloist.get("warning").and_then(Value::as_str) {
        text.push_str(&format!("warning: {}\n", warning));
    }
    match soloist.get("build") {
        Some(build) => {
            let days = build
                .get("expires_in_days")
                .and_then(Value::as_num)
                .map_or("expiry unknown".to_string(), |d| {
                    format!("expires in {} days", d)
                });
            text.push_str(&format!("build: {} ({})\n", cell(build, "version"), days));
        }
        None => text.push_str("build: not reported yet\n"),
    }
    let rows: Vec<Vec<String>> = items(soloist, "receivers")
        .iter()
        .map(|r| {
            vec![
                cell(r, "id"),
                cell(r, "state"),
                cell(r, "target"),
                cell(r, "name"),
            ]
        })
        .collect();
    text.push_str(&table(&["RECEIVER", "STATE", "TARGET", "NAME"], &rows));
    let exhausted = items(soloist, "exhausted");
    if !exhausted.is_empty() {
        let names: Vec<&str> = exhausted.iter().filter_map(Value::as_str).collect();
        text.push_str(&format!("no receiver left for: {}\n", names.join(", ")));
    }
    text
}

/// The `days` of an alarm or a quiet-hours window.
fn days(value: &Value) -> String {
    match value.get("days") {
        Some(Value::Arr(days)) if days.is_empty() => "once".to_string(),
        Some(Value::Arr(days)) if days.len() == 7 => "daily".to_string(),
        _ => cell(value, "days"),
    }
}

/// Seconds under `key` as whole minutes, rounded up.
fn minutes_up(value: &Value, key: &str) -> Option<u64> {
    let seconds = value.get(key).and_then(Value::as_num)?;
    Some(seconds.parse::<u64>().ok()?.div_ceil(60))
}

fn alarms(state: &Value) -> String {
    let alarms = items(state, "alarms");
    if alarms.is_empty() {
        return "no alarms\n".to_string();
    }
    let rows: Vec<Vec<String>> = alarms
        .iter()
        .map(|a| {
            let yes = |key: &str| a.get(key).and_then(Value::as_bool) == Some(true);
            // A snoozed alarm is not ringing; a one-shot one that rang is off
            // while its snooze still counts down, so the snooze comes first.
            let now = match minutes_up(a, "snoozed_s") {
                _ if yes("ringing") => "ringing".to_string(),
                Some(minutes) => format!("snoozed {} min", minutes),
                None if yes("enabled") => "on".to_string(),
                None => "off".to_string(),
            };
            vec![
                cell(a, "alarm"),
                now,
                cell(a, "time"),
                days(a),
                cell(a, "target"),
                cell(a, "source"),
                cell(a, "volume"),
            ]
        })
        .collect();
    table(
        &["ALARM", "NOW", "TIME", "DAYS", "TARGET", "SOURCE", "VOLUME"],
        &rows,
    )
}

fn sleep(state: &Value) -> String {
    let timers = items(state, "sleep");
    if timers.is_empty() {
        return "no sleep timers\n".to_string();
    }
    let rows: Vec<Vec<String>> = timers
        .iter()
        .map(|t| {
            let left = minutes_up(t, "remaining_s");
            vec![
                cell(t, "target"),
                cell(t, "minutes"),
                left.map_or("-".to_string(), |minutes| format!("{} min", minutes)),
            ]
        })
        .collect();
    table(&["TARGET", "MINUTES", "LEFT"], &rows)
}

/// One row per window. A room switched off with no window has a row too: a
/// window set there would cap nothing until `quiet on`.
fn quiet(state: &Value) -> String {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for zone in items(state, "zones") {
        let off = switch(zone, "quiet_enabled") == "off";
        let windows = items(zone, "quiet");
        for w in windows {
            let now = match w.get("active").and_then(Value::as_bool) {
                _ if off => "off",
                Some(true) => "active",
                _ => "on",
            };
            rows.push(vec![
                cell(zone, "id"),
                now.to_string(),
                days(w),
                format!("{}-{}", cell(w, "start"), cell(w, "end")),
                cell(w, "limit"),
            ]);
        }
        if off && windows.is_empty() {
            let mut row = vec![cell(zone, "id"), "off".to_string()];
            row.resize(5, "-".to_string());
            rows.push(row);
        }
    }
    if rows.is_empty() {
        return "no quiet hours\n".to_string();
    }
    table(&["ROOM", "NOW", "DAYS", "HOURS", "LIMIT"], &rows)
}

fn announcements(state: &Value) -> String {
    let announcements = items(state, "announcements");
    if announcements.is_empty() {
        return "no announcements\n".to_string();
    }
    let keys = ["id", "target", "rooms", "state", "reason"];
    let rows: Vec<Vec<String>> = announcements
        .iter()
        .map(|a| keys.iter().map(|key| cell(a, key)).collect())
        .collect();
    table(&["ID", "TARGET", "ROOMS", "STATE", "REASON"], &rows)
}

fn sources(state: &Value) -> String {
    let stored = items(state, "stored_sources");
    if stored.is_empty() {
        return "no stored sources\n".to_string();
    }
    let rows: Vec<Vec<String>> = stored
        .iter()
        .map(|s| {
            vec![
                cell(s, "id"),
                cell(s, "kind"),
                cell(s, "name"),
                cell(s, "value"),
            ]
        })
        .collect();
    table(&["ID", "KIND", "NAME", "VALUE"], &rows)
}

/// The rooms that list `id` among their endpoints.
fn rooms_of(state: &Value, id: &str) -> Value {
    Value::Arr(
        items(state, "zones")
            .iter()
            .filter(|z| {
                matches!(z.get("endpoints"), Some(Value::Arr(e))
                    if e.iter().any(|e| e.as_str() == Some(id)))
            })
            .filter_map(|z| z.get("id").cloned())
            .collect(),
    )
}

fn endpoints(state: &Value) -> String {
    let speakers = items(state, "speakers");
    let attached = items(state, "endpoints");
    let changes = items(state, "key_changes");
    let mut parts = Vec::new();
    if !speakers.is_empty() {
        let rows: Vec<Vec<String>> = speakers
            .iter()
            .map(|s| {
                vec![
                    cell(s, "id"),
                    cell(s, "name"),
                    cell(s, "room"),
                    cell(s, "present"),
                    cell(s, "link"),
                    cell(s, "software"),
                    cell(s, "roles"),
                ]
            })
            .collect();
        parts.push(table(
            &[
                "SPEAKER", "NAME", "ROOM", "PRESENT", "LINK", "SOFTWARE", "ROLES",
            ],
            &rows,
        ));
    }
    if !attached.is_empty() {
        let rows: Vec<Vec<String>> = attached
            .iter()
            .map(|e| {
                let id = cell(e, "id");
                let rooms = plain(&rooms_of(state, &id));
                vec![id, cell(e, "link"), rooms]
            })
            .collect();
        parts.push(table(&["ENDPOINT", "LINK", "ROOMS"], &rows));
    }
    if !changes.is_empty() {
        let rows: Vec<Vec<String>> = changes
            .iter()
            .map(|c| vec![cell(c, "id"), cell(c, "pinned"), cell(c, "offered")])
            .collect();
        parts.push(table(&["KEY CHANGED", "PINNED", "OFFERED"], &rows));
    }
    if parts.is_empty() {
        return "no speakers or endpoints\n".to_string();
    }
    parts.join("\n")
}

fn images(state: &Value) -> &[Value] {
    match state.get("firmware").and_then(|f| f.get("images")) {
        Some(Value::Arr(images)) => images,
        _ => &[],
    }
}

fn image_table(images: &[Value]) -> String {
    if images.is_empty() {
        return "no staged images\n".to_string();
    }
    let rows: Vec<Vec<String>> = images
        .iter()
        .map(|i| {
            vec![
                cell(i, "name"),
                cell(i, "version"),
                cell(i, "board"),
                cell(i, "size"),
                cell(i, "verdict"),
                cell(i, "reason"),
            ]
        })
        .collect();
    table(
        &["IMAGE", "VERSION", "BOARD", "SIZE", "VERDICT", "REASON"],
        &rows,
    )
}

fn update_table(reporting: &[Value]) -> String {
    if reporting.is_empty() {
        return "no speaker reports its firmware\n".to_string();
    }
    let rows: Vec<Vec<String>> = reporting
        .iter()
        .filter_map(|s| s.get("firmware").map(|f| (s, f)))
        .map(|(s, f)| {
            let available = f.get("update_available").and_then(Value::as_bool) == Some(true);
            vec![
                cell(s, "id"),
                cell(s, "name"),
                cell(f, "version"),
                cell(f, "board"),
                cell(f, "slot"),
                cell(f, "state"),
                cell(f, "reason"),
                if available {
                    cell(f, "image_version")
                } else {
                    "-".to_string()
                },
                cell(f, "image"),
                format!("{}/{}", cell(f, "received"), cell(f, "size")),
            ]
        })
        .collect();
    table(
        &[
            "SPEAKER",
            "NAME",
            "RUNS",
            "BOARD",
            "SLOT",
            "STATE",
            "REASON",
            "UPDATE",
            "INSTALLING",
            "RECEIVED",
        ],
        &rows,
    )
}

/// Print `view` of `state`: the text for stdout, or what was not found.
pub fn render(state: &Value, view: &View, as_json: bool) -> Result<String, String> {
    let either = |value: Value, text: String| {
        if as_json {
            json_line(&value)
        } else {
            text
        }
    };
    Ok(match view {
        View::Rooms => either(array(items(state, "zones")), rooms(state)),
        View::Room(id) => {
            let zone = room(state, id)?;
            either(zone.clone(), lines(zone))
        }
        View::Groups => either(
            object(vec![
                ("groups", array(items(state, "groups"))),
                ("saved_groups", array(items(state, "saved_groups"))),
            ]),
            groups(state),
        ),
        View::Volume(target) => {
            let (value, line) = volume(state, target)?;
            either(value.clone(), line)
        }
        View::Sound(id) => {
            let zone = room(state, id)?;
            either(zone.clone(), sound(zone))
        }
        View::Bonds => either(zones_with(state, &["id", "bond"]), bonds(state)),
        View::Inputs => either(array(items(state, "inputs")), inputs(state)),
        View::InputLabels => either(array(items(state, "input_labels")), input_labels(state)),
        View::Alarms => either(array(items(state, "alarms")), alarms(state)),
        View::Snooze(alarm) => either(
            array(items(state, "alarms")),
            format!(
                "{}: snoozed if it was ringing; 'chorusctl alarms list' shows the time left\n",
                alarm
            ),
        ),
        View::Sleep => either(array(items(state, "sleep")), sleep(state)),
        View::Quiet => either(
            zones_with(state, &["id", "quiet", "quiet_enabled"]),
            quiet(state),
        ),
        View::Announcements => either(array(items(state, "announcements")), announcements(state)),
        View::Sources => either(array(items(state, "stored_sources")), sources(state)),
        View::Endpoints => either(
            object(vec![
                ("endpoints", array(items(state, "endpoints"))),
                ("speakers", array(items(state, "speakers"))),
                ("key_changes", array(items(state, "key_changes"))),
            ]),
            endpoints(state),
        ),
        View::Endpoint(id) => {
            let speaker = items(state, "speakers").iter().find(|s| has_id(s, id));
            let endpoint = items(state, "endpoints").iter().find(|e| has_id(e, id));
            if speaker.is_none() && endpoint.is_none() {
                return Err(format!(
                    "there is no speaker or endpoint '{}'; the speakers are {} and the \
                     endpoints are {}",
                    id,
                    ids(items(state, "speakers")),
                    ids(items(state, "endpoints"))
                ));
            }
            let mut text = speaker.or(endpoint).map(lines).unwrap_or_default();
            if speaker.is_none() {
                text.push_str(&format!("rooms: {}\n", plain(&rooms_of(state, id))));
            }
            either(
                object(vec![
                    ("endpoint", endpoint.cloned().unwrap_or(Value::Null)),
                    ("speaker", speaker.cloned().unwrap_or(Value::Null)),
                ]),
                text,
            )
        }
        View::Soloist => either(
            state.get("soloist").cloned().unwrap_or(Value::Null),
            soloist(state),
        ),
        View::Images => either(array(images(state)), image_table(images(state))),
        View::Updates => {
            let reporting: Vec<Value> = items(state, "speakers")
                .iter()
                .filter(|s| s.get("firmware").is_some())
                .cloned()
                .collect();
            either(array(&reporting), update_table(&reporting))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_aligned_with_no_trailing_spaces() {
        let text = table(
            &["A", "LONGER"],
            &[
                vec!["one".to_string(), "x".to_string()],
                vec!["a-longer-cell".to_string(), "-".to_string()],
            ],
        );
        assert_eq!(
            text,
            "A              LONGER\none            x\na-longer-cell  -\n"
        );
    }

    #[test]
    fn what_a_speaker_says_of_itself_stays_in_its_row() {
        let state = json::parse(r#"{"speakers":[{"id":"den","software":"1.0\nx"}]}"#).unwrap();
        assert_eq!(
            endpoints(&state),
            r"SPEAKER  NAME  ROOM  PRESENT  LINK  SOFTWARE  ROLES
den      -     -     -        -     1.0\nx    -
"
        );
    }

    #[test]
    fn an_alarm_says_whether_it_rings_snoozes_is_on_or_is_off() {
        let state = json::parse(
            r#"{"alarms":[
{"alarm":"a","target":"bedroom","time":"06:45","days":[],"source":"chime:bell","volume":0.300,"enabled":false,"ringing":false,"snoozed_s":241},
{"alarm":"b","target":"bedroom","time":"07:00","days":["mon","tue","wed","thu","fri","sat","sun"],"source":"stream","volume":0.300,"enabled":true,"ringing":false},
{"alarm":"c","target":"kitchen","time":"07:30","days":["sat","sun"],"source":"stream","volume":0.200,"enabled":false,"ringing":false},
{"alarm":"d","target":"kitchen","time":"08:00","days":["sat"],"source":"stream","volume":0.200,"enabled":true,"ringing":true}]}"#,
        )
        .unwrap();
        assert_eq!(
            alarms(&state),
            "\
ALARM  NOW            TIME   DAYS     TARGET   SOURCE      VOLUME
a      snoozed 5 min  06:45  once     bedroom  chime:bell  0.300
b      on             07:00  daily    bedroom  stream      0.300
c      off            07:30  sat,sun  kitchen  stream      0.200
d      ringing        08:00  sat      kitchen  stream      0.200
"
        );
    }

    #[test]
    fn a_quiet_window_says_whether_it_caps_its_room_now() {
        let state = json::parse(
            r#"{"zones":[
{"id":"a","quiet":[{"days":["fri"],"start":"22:00","end":"07:00","limit":0.200,"active":true},{"days":["mon","tue","wed","thu","fri","sat","sun"],"start":"13:00","end":"15:00","limit":0.400,"active":false}],"quiet_enabled":true},
{"id":"b","quiet":[],"quiet_enabled":true},
{"id":"c","quiet":[],"quiet_enabled":false}]}"#,
        )
        .unwrap();
        assert_eq!(
            quiet(&state),
            "\
ROOM  NOW     DAYS   HOURS        LIMIT
a     active  fri    22:00-07:00  0.200
a     on      daily  13:00-15:00  0.400
c     off     -      -            -
"
        );
    }

    #[test]
    fn a_value_reads_as_a_person_would_write_it() {
        let value = json::parse(
            r#"{"a":null,"b":true,"c":0.500,"d":"","e":[],"f":["x","y"],"g":[{"k":1}]}"#,
        )
        .unwrap();
        assert_eq!(
            lines(&value),
            "a: -\nb: yes\nc: 0.500\nd: -\ne: -\nf: x,y\ng: [{\"k\":1}]\n"
        );
    }
}
