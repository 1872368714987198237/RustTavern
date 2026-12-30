//! Timed world-info effects (sticky, cooldown) stored with the chat.

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;

/// A stored sticky or cooldown interval. The clock is the chat's length.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct TimedEffect {
    /// What the legacy frontend stored to recognise the entry; kept, not read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<serde_json::Value>,
    pub start: f64,
    pub end: f64,
    /// An interval the engine set itself (a cooldown after a sticky) stays
    /// when the chat did not advance.
    #[serde(default)]
    pub protected: bool,
}

/// `chat_metadata.timedWorldInfo`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
pub struct TimedEffectsState {
    #[serde(default)]
    pub sticky: BTreeMap<String, TimedEffect>,
    #[serde(default)]
    pub cooldown: BTreeMap<String, TimedEffect>,
}

impl TimedEffectsState {
    /// Reads the stored object. Entries that are not objects are dropped,
    /// as the legacy engine did when it loaded them.
    pub fn from_metadata(value: &serde_json::Value) -> Self {
        let read = |name: &str| {
            value
                .get(name)
                .and_then(serde_json::Value::as_object)
                .map(|map| {
                    map.iter()
                        .filter(|(_, effect)| effect.is_object())
                        .map(|(key, effect)| (key.clone(), effect_from(effect)))
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            sticky: read("sticky"),
            cooldown: read("cooldown"),
        }
    }
}

fn effect_from(effect: &serde_json::Value) -> TimedEffect {
    TimedEffect {
        hash: effect.get("hash").cloned(),
        start: number(effect, "start"),
        end: number(effect, "end"),
        protected: effect.get("protected").and_then(serde_json::Value::as_bool).unwrap_or(false),
    }
}

fn number(effect: &serde_json::Value, key: &str) -> f64 {
    match effect.get(key) {
        Some(serde_json::Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        Some(serde_json::Value::String(text)) => text.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    }
}
