//! What the control plane's tests share: a command that must apply, one that must be refused, and
//! one room read back out of the state.

#![allow(dead_code)]

use chorus_control::catalog::decode_command;
use chorus_control::json::{self, Value};
use chorus_control::zones::Zones;

/// Decode `text` and apply it; both must work.
pub fn apply(zones: &mut Zones, text: &str) {
    let command = decode_command(text).unwrap_or_else(|e| panic!("{}: {}", text, e));
    zones
        .apply(&command)
        .unwrap_or_else(|e| panic!("{}: {}", text, e));
}

/// Offer `text`, require a refusal naming `field`, and the state unchanged; give back what the
/// refusal says.
pub fn refused(zones: &mut Zones, text: &str, field: &str) -> String {
    let before = zones.encode_state();
    let refusal = match decode_command(text) {
        Err(r) => r,
        Ok(command) => zones
            .apply(&command)
            .expect_err(&format!("'{}' has to be refused", text)),
    };
    assert_eq!(refusal.field, field, "{}: {}", text, refusal);
    assert_eq!(zones.encode_state(), before, "'{}' moved the state", text);
    refusal.detail
}

/// The room `id`, as the encoded state has it.
pub fn zone_state(zones: &Zones, id: &str) -> Value {
    let state = json::parse(&zones.encode_state()).unwrap();
    match state.get("zones") {
        Some(Value::Arr(items)) => items
            .iter()
            .find(|z| z.get("id").and_then(Value::as_str) == Some(id))
            .cloned()
            .expect("the room is in the state"),
        _ => panic!("no zones"),
    }
}
