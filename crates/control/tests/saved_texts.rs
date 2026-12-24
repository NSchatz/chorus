//! What a person can set, the state file gives back.
//!
//! Every command of the catalog is offered with each of its texts swapped for
//! odd ones. The catalog may refuse them. A command it takes has to leave a
//! state that renders, loads and renders again to the same bytes.
//!
//! The commands are the committed vectors, so a command added to the catalog
//! is held to this by the vector it needs anyway. The alarms are in this file
//! too (`[alarm]`); no other file holds a text a command can set.

mod common;
mod vectors;

use std::collections::BTreeSet;
use std::sync::LazyLock;

use chorus_control::catalog::{decode_command, Command};
use chorus_control::json::{self, Value};
use chorus_control::persist::{can_follow, keeps, load, render};
use chorus_control::zones::{Zone, Zones};

use common::apply;
use vectors::{fixture_dir, read_json_in, v2_dir, vector_names_in};

/// Every character that is white space anywhere, the state file's own
/// punctuation, and characters nobody sees.
static ODD: LazyLock<Vec<char>> = LazyLock::new(|| {
    ('\0'..=char::MAX)
        .filter(|c| c.is_whitespace())
        .chain("#\\=[];,:\"".chars())
        .chain("\0\u{1b}\u{7f}\u{200b}\u{200e}\u{2060}\u{feff}\u{1f50a}".chars())
        .collect()
});

/// `text` with each of [`ODD`] alone, before it, after it and inside it.
fn odd(text: &str) -> Vec<String> {
    let middle = text
        .char_indices()
        .nth(text.chars().count() / 2)
        .map_or(0, |(at, _)| at);
    let (head, tail) = text.split_at(middle);
    ODD.iter()
        .flat_map(|c| {
            [
                c.to_string(),
                format!("{c}{text}"),
                format!("{text}{c}"),
                format!("{head}{c}{tail}"),
            ]
        })
        .collect()
}

/// `message` once for every odd text in place of each of its strings, with
/// the member the string is under.
fn swapped(member: &str, message: &Value) -> Vec<(String, Value)> {
    match message {
        Value::Str(text) => odd(text)
            .into_iter()
            .map(|text| (member.to_string(), Value::Str(text)))
            .collect(),
        Value::Arr(items) => (0..items.len())
            .flat_map(|at| {
                swapped(member, &items[at]).into_iter().map(move |(m, v)| {
                    let mut items = items.clone();
                    items[at] = v;
                    (m, Value::Arr(items))
                })
            })
            .collect(),
        Value::Obj(members) => (0..members.len())
            .filter(|at| members[*at].0 != "t")
            .flat_map(|at| {
                let (name, value) = &members[at];
                swapped(name, value).into_iter().map(move |(m, v)| {
                    let mut members = members.clone();
                    members[at].1 = v;
                    (m, Value::Obj(members))
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// A house that has what the vectors name.
fn house() -> Zones {
    let mut zones = Zones::new("127.0.0.1:4010");
    for id in ["living", "kitchen", "bedroom", "study"] {
        zones.add(Zone::new(id)).unwrap();
    }
    zones
        .speaker_adopted("chorus-0123456789ab", "aaaa:bbbb:cccc:dddd")
        .unwrap();
    for name in ["source_store", "alarm_set", "input_label"] {
        apply(&mut zones, &read_json_in(&v2_dir(), name));
    }
    zones
}

#[test]
fn every_text_a_command_takes_is_saved_and_read_back() {
    let house = house();
    let mut taken = BTreeSet::new();
    for dir in [fixture_dir(), v2_dir()] {
        for name in vector_names_in(&dir) {
            let text = read_json_in(&dir, &name);
            if decode_command(&text).is_err() {
                // A state, a refusal or an event: nobody sends one.
                continue;
            }
            for (member, message) in swapped("", &json::parse(&text).unwrap()) {
                let text = json::write(&message);
                let mut zones = house.clone();
                let took = decode_command(&text).and_then(|command| zones.apply(&command));
                if took.is_err() {
                    continue;
                }
                let saved = render(&zones);
                let back = load(&saved, "127.0.0.1:4010")
                    .unwrap_or_else(|e| panic!("{} is taken and cannot be read back: {}", text, e));
                assert_eq!(render(&back), saved, "{}", text);
                taken.insert(format!("{}.{}", name, member));
            }
        }
    }
    // Every free text the catalog has was among them.
    for text in [
        "name.name",
        "group_save.name",
        "speaker_name.name",
        "source_store.name",
        "source_store.value",
        "input_label.name",
    ] {
        assert!(
            taken.contains(text),
            "no odd {} was taken: {:?}",
            text,
            taken
        );
    }
}

#[test]
fn a_copied_address_with_white_space_around_it_is_refused_by_name() {
    let mut zones = house();
    for value in [
        "https://radio.example/live\u{a0}",
        "https://radio.example/live\u{2009}",
        "https://radio.example/live\u{3000}",
    ] {
        let detail = common::refused(
            &mut zones,
            &format!(
                r#"{{"v":2,"t":"source_store","id":"radio","kind":"url","value":"{}","name":"Radio"}}"#,
                value
            ),
            "value",
        );
        assert_eq!(detail, "the URL begins or ends with white space");
    }
}

#[test]
fn a_change_is_only_to_blame_for_what_it_did() {
    let muted = |zones: &Zones| {
        let mut next = zones.clone();
        apply(
            &mut next,
            r#"{"v":1,"t":"mute","zone":"study","muted":true}"#,
        );
        next
    };
    let good = house();
    assert!(can_follow(&good, &muted(&good)).is_ok());
    // No decoder lets this name through.
    let mut broken = good.clone();
    broken
        .apply(&Command::Name {
            zone: "study".to_string(),
            name: "Study\nKitchen".to_string(),
        })
        .unwrap();
    assert!(can_follow(&good, &broken).is_err());
    // A house that already could not be saved can still be muted.
    assert!(can_follow(&broken, &muted(&broken)).is_ok());
}

#[test]
fn a_value_is_one_line_without_the_white_space_around_it() {
    for text in [
        "",
        "a",
        "a b",
        "#",
        "\\",
        "a = b",
        "[zone a]",
        "a\u{a0}b",
        "\u{200b}a",
    ] {
        assert!(keeps(text), "{:?}", text);
    }
    for text in [
        " ",
        " a",
        "a ",
        "a\u{a0}",
        "\u{3000}a",
        "a\nb",
        "a\n",
        "a\r",
        "\u{85}a",
    ] {
        assert!(!keeps(text), "{:?}", text);
    }
}
