//! Token-usage calibration (rewrite.md §11.7).
//!
//! The estimate that decides how much history a request carries is the
//! Claude tokenizer's count; what the model actually charged is the usage
//! the API reports. The ratio of the two, per connection (source + model +
//! URL), is kept in the settings document and multiplies the next estimate
//! on that connection. Consecutive requests on one chat have nearly the
//! same prompt, so the ratio settles within a few requests.
//!
//! The number kept is the mean of the ratios observed so far; a single odd
//! first request (a tiny prompt, where the per-message overhead dominates)
//! cannot pin it. The mean starts at the first sample, not at 1.

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;

use crate::dto::settings_dto::UserSettingsPatchOpDto;

use super::setting;

/// Where the calibrations live in the settings document:
/// `xTauritavern.tokenCalibration[<connection key>]`.
pub const SETTINGS_ROOT: &str = "xTauritavern";
pub const SETTINGS_FIELD: &str = "tokenCalibration";
/// The ratio is kept within these bounds, so a bad sample cannot starve or
/// flood the context.
pub const MIN_RATIO: f64 = 0.25;
pub const MAX_RATIO: f64 = 4.0;

/// The calibration of one connection.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct Calibration {
    /// Mean of `reported prompt tokens ÷ estimate`.
    pub ratio: f64,
    /// How many usages were observed.
    pub samples: u32,
}

impl Calibration {
    /// No usage seen: the estimate goes out unscaled.
    pub const NEUTRAL: Calibration = Calibration { ratio: 1.0, samples: 0 };

    /// Records what the API reported for a request whose prompt we
    /// estimated at `estimated` tokens.
    pub fn observe(self, reported: u32, estimated: usize) -> Calibration {
        if reported == 0 || estimated == 0 {
            return self;
        }
        let sample = reported as f64 / estimated as f64;
        let samples = self.samples.saturating_add(1);
        let mean = (self.ratio * (samples - 1) as f64 + sample) / samples as f64;
        Calibration { ratio: mean.clamp(MIN_RATIO, MAX_RATIO), samples }
    }

    /// What the next estimate on this connection is multiplied by.
    pub fn multiplier(self) -> f64 {
        if self.samples == 0 { 1.0 } else { self.ratio }
    }

    /// The stored entry under [`SETTINGS_ROOT`].
    pub fn to_json(self) -> Value {
        json!({ "ratio": self.ratio, "samples": self.samples })
    }

    /// The entry as stored; a damaged one reads as neutral.
    pub fn from_json(value: &Value) -> Calibration {
        let ratio = value.get("ratio").and_then(Value::as_f64).filter(|ratio| ratio.is_finite() && *ratio > 0.0);
        let samples = value.get("samples").and_then(Value::as_u64).unwrap_or(0) as u32;
        match ratio {
            Some(ratio) if samples > 0 => Calibration { ratio: ratio.clamp(MIN_RATIO, MAX_RATIO), samples },
            _ => Calibration::NEUTRAL,
        }
    }
}

/// `source|model|url` of the Custom connection the document selects.
pub fn connection_key(document: &Value) -> String {
    let model = setting(document, "custom_model").and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let url = ["custom_url", "reverse_proxy"]
        .iter()
        .filter_map(|key| setting(document, key).and_then(Value::as_str))
        .map(|url| url.trim().to_string())
        .find(|url| !url.is_empty())
        .unwrap_or_default();
    format!("custom|{model}|{url}")
}

/// The calibration stored for a connection.
pub fn from_document(document: &Value, key: &str) -> Calibration {
    document
        .get(SETTINGS_ROOT)
        .and_then(|root| root.get(SETTINGS_FIELD))
        .and_then(|table| table.get(key))
        .map(Calibration::from_json)
        .unwrap_or(Calibration::NEUTRAL)
}

/// One `set` that writes `path` → `value` without touching anything else.
///
/// The patch op requires every parent of the key to exist; this finds the
/// deepest prefix of `path` the document already has and sets the whole
/// object under it, nested as needed. `value` should be the complete merged
/// object for the leaf.
pub fn set_nested(document: &Value, path: &[&str], value: Value) -> Vec<UserSettingsPatchOpDto> {
    if path.is_empty() {
        return Vec::new();
    }
    let mut cursor = document;
    let mut depth = 0;
    for segment in &path[..path.len() - 1] {
        match cursor.get(*segment).filter(|found| found.is_object()) {
            Some(found) => {
                cursor = found;
                depth += 1;
            }
            None => break,
        }
    }
    // `path[depth]` is set to `value`, wrapped by the segments after it.
    let mut built = value;
    for segment in path[depth + 1..].iter().rev() {
        built = json!({ *segment: built });
    }
    // At the document root the set is the first key alone; deeper, the
    // parent object with the key replaced.
    let (set_path, set_value) = if depth == 0 {
        (path[..1].to_vec(), built)
    } else {
        let Value::Object(mut object) = cursor.clone() else {
            return Vec::new();
        };
        object.insert(path[depth].to_string(), built);
        (path[..depth].to_vec(), Value::Object(object))
    };
    vec![UserSettingsPatchOpDto::Set {
        path: set_path.iter().map(|segment| segment.to_string()).collect(),
        value: set_value,
    }]
}

/// The patch that stores the calibration for `key`, keeping the other
/// connections' entries.
pub fn patch_ops(document: &Value, key: &str, calibration: Calibration) -> Vec<UserSettingsPatchOpDto> {
    let mut table = document
        .get(SETTINGS_ROOT)
        .and_then(|root| root.get(SETTINGS_FIELD))
        .filter(|value| value.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    table.as_object_mut().expect("table is an object").insert(key.to_string(), calibration.to_json());
    set_nested(document, &[SETTINGS_ROOT, SETTINGS_FIELD], table)
}

/// Scales an estimate by a multiplier, as the token counter does.
pub fn scale(estimate: usize, multiplier: f64) -> usize {
    if !(multiplier.is_finite() && multiplier > 0.0) {
        return estimate;
    }
    ((estimate as f64) * multiplier).round() as usize
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_first_sample_replaces_the_neutral_ratio_and_later_ones_average() {
        let neutral = Calibration::NEUTRAL;
        assert_eq!(neutral.multiplier(), 1.0);
        let first = neutral.observe(120, 100);
        assert_eq!(first, Calibration { ratio: 1.2, samples: 1 });
        assert_eq!(first.multiplier(), 1.2);
        let second = first.observe(80, 100);
        assert!((second.ratio - 1.0).abs() < 1e-9, "{}", second.ratio);
        assert_eq!(second.samples, 2);
        let third = second.observe(110, 100);
        assert!((third.ratio - 31.0 / 30.0).abs() < 1e-9, "the mean of 1.2, 0.8 and 1.1");
    }

    #[test]
    fn zero_usage_changes_nothing_and_the_ratio_stays_within_bounds() {
        let calibration = Calibration { ratio: 1.5, samples: 3 };
        assert_eq!(calibration.observe(0, 100), calibration);
        assert_eq!(calibration.observe(100, 0), calibration);
        let flooded = Calibration::NEUTRAL.observe(1000, 10);
        assert_eq!(flooded.ratio, MAX_RATIO);
        let starved = Calibration::NEUTRAL.observe(1, 1000);
        assert_eq!(starved.ratio, MIN_RATIO);
    }

    #[test]
    fn observing_usage_against_the_raw_estimate_keeps_a_matching_ratio() {
        let calibration = Calibration { ratio: 1.5, samples: 3 };
        let updated = calibration.observe(150, 100);
        assert_eq!(updated.samples, 4);
        assert!((updated.ratio - 1.5).abs() < 1e-9, "scaled-to-raw input keeps the ratio: {}", updated.ratio);
    }

    #[test]
    fn the_round_trip_through_the_settings_document() {
        let key = "custom|gpt|http://x";
        assert_eq!(from_document(&json!({}), key), Calibration::NEUTRAL);
        let document = json!({ "xTauritavern": { "tokenCalibration": { key: { "ratio": 1.3, "samples": 4 } }, "other": 1 } });
        let stored = from_document(&document, key);
        assert_eq!(stored, Calibration { ratio: 1.3, samples: 4 });
        assert_eq!(Calibration::from_json(&json!({ "samples": 2 })), Calibration::NEUTRAL, "no ratio");
        assert_eq!(Calibration::from_json(&json!({ "ratio": 1.5 })), Calibration::NEUTRAL, "no samples");
        assert_eq!(Calibration::from_json(&json!(9)), Calibration::NEUTRAL);
        assert_eq!(Calibration::from_json(&json!({ "ratio": 99.0, "samples": 1 })).ratio, MAX_RATIO);

        let ops = patch_ops(&document, key, Calibration { ratio: 1.1, samples: 5 });
        assert_eq!(ops.len(), 1);
        let UserSettingsPatchOpDto::Set { path, value } = &ops[0] else { panic!("a set on the root") };
        assert_eq!(path, &vec![SETTINGS_ROOT.to_string()]);
        assert_eq!(value["tokenCalibration"][key], json!({ "ratio": 1.1, "samples": 5 }));
        assert_eq!(value["other"], 1, "the rest of the namespace is kept");

        let ops = patch_ops(&json!({ "xTauritavern": "damaged" }), key, Calibration { ratio: 1.1, samples: 5 });
        let UserSettingsPatchOpDto::Set { path, value } = &ops[0] else { panic!("a set") };
        assert_eq!(path, &vec![SETTINGS_ROOT.to_string()]);
        assert_eq!(value[SETTINGS_FIELD][key]["ratio"], 1.1, "a damaged root is replaced");
    }

    #[test]
    fn set_nested_stops_at_the_deepest_existing_prefix() {
        let document = json!({ "a": { "b": { "keep": 1 } }, "x": "y" });
        // Everything exists: the leaf object is replaced inside its parent.
        let ops = set_nested(&document, &["a", "b", "c"], json!({ "n": 1 }));
        let UserSettingsPatchOpDto::Set { path, value } = &ops[0] else { panic!("a set") };
        assert_eq!(path, &vec!["a".to_string(), "b".to_string()]);
        assert_eq!(*value, json!({ "keep": 1, "c": { "n": 1 } }));
        // `a` exists, nothing below it.
        let ops = set_nested(&document, &["a", "new", "deeper", "leaf"], json!(7));
        let UserSettingsPatchOpDto::Set { path, value } = &ops[0] else { panic!("a set") };
        assert_eq!(path, &vec!["a".to_string()]);
        assert_eq!(*value, json!({ "b": { "keep": 1 }, "new": { "deeper": { "leaf": 7 } } }));
        // Nothing exists: the root object with the one key.
        let ops = set_nested(&document, &["p", "q"], json!(1));
        let UserSettingsPatchOpDto::Set { path, value } = &ops[0] else { panic!("a set") };
        assert_eq!(path, &vec!["p".to_string()]);
        assert_eq!(*value, json!({ "q": 1 }));
        // A non-object in the way counts as missing.
        let ops = set_nested(&document, &["x", "q"], json!(1));
        let UserSettingsPatchOpDto::Set { path, value } = &ops[0] else { panic!("a set") };
        assert_eq!(path, &vec!["x".to_string()]);
        assert_eq!(*value, json!({ "q": 1 }));
    }

    #[test]
    fn a_connection_key_with_a_url_round_trips_through_patch_ops_and_from_document() {
        let key = "custom|gpt-4o|https://api.example.com/v1";
        let original = json!({ "xTauritavern": { "other": 1 } });
        let stored = Calibration { ratio: 1.35, samples: 3 };
        let ops = patch_ops(&original, key, stored);
        let UserSettingsPatchOpDto::Set { path, value } = &ops[0] else { panic!("a set") };
        let mut patched = original.clone();
        let target = path
            .iter()
            .try_fold(&mut patched, |cursor, segment| cursor.as_object_mut().and_then(|object| object.get_mut(segment)))
            .expect("the patch path exists");
        *target = value.clone();
        assert_eq!(from_document(&patched, key), stored);
        assert_eq!(patched.pointer("/xTauritavern/other"), Some(&json!(1)));
        assert_eq!(from_document(&patched, "custom|other|https://api.example.com/v1"), Calibration::NEUTRAL);
    }

    #[test]
    fn the_connection_key_follows_the_selected_model_and_url() {
        assert_eq!(connection_key(&json!({ "custom_model": " gpt ", "custom_url": "http://a" })), "custom|gpt|http://a");
        assert_eq!(connection_key(&json!({ "oai_settings": { "custom_model": "m", "custom_url": "", "reverse_proxy": "http://p" } })), "custom|m|http://p");
        assert_eq!(connection_key(&json!({})), "custom||");
        assert_eq!(scale(100, 1.2), 120);
        assert_eq!(scale(100, f64::NAN), 100);
        assert_eq!(scale(100, 0.0), 100);
        assert_eq!(scale(101, 0.5), 51, "rounds to the nearest");
    }
}
