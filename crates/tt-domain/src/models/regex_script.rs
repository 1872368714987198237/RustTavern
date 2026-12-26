//! A regex script in its SillyTavern shape, and the rule that decides when it
//! runs.
//!
//! Scripts live in three places and are never rewritten by the engine:
//! `settings.json` → `extension_settings.regex` (global), a character card's
//! `data.extensions.regex_scripts`, and a preset's `extensions.regex_scripts`.
//! Field names here are the stored ones; the engine treats every script as a
//! view over stored data.
//!
//! When a script runs is the legacy rule, kept exactly because a preset that
//! behaves differently here would silently change a user's chats:
//!
//! | request        | scripts that may run                                                   |
//! | -------------- | ----------------------------------------------------------------------- |
//! | display        | `markdownOnly`                                                          |
//! | prompt         | `promptOnly`                                                            |
//! | edit (rewrite) | neither flag, and `runOnEdit`                                            |
//!
//! then the depth window, then the placement. A script with neither flag never
//! touches display or prompt; the legacy frontend used it to rewrite the saved
//! message on edit, which this backend does not do.

use std::fmt;

// `Deserialize` names both the derive and the trait.
use serde::de::{Error as DeError, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;

/// Where a piece of text comes from. The numbers are the stored codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegexPlacement {
    /// Code 0. Deprecated upstream; display rules are selected by target.
    Display,
    /// Code 1. Text written by the user.
    UserInput,
    /// Code 2. Text written by the character.
    AiOutput,
    /// Code 3. Text produced by a slash command (narrator messages).
    SlashCommand,
    /// Code 5. An activated world info entry.
    WorldInfo,
    /// Code 6. The model's reasoning.
    Reasoning,
}

impl RegexPlacement {
    pub const ALL: [RegexPlacement; 6] = [
        RegexPlacement::Display,
        RegexPlacement::UserInput,
        RegexPlacement::AiOutput,
        RegexPlacement::SlashCommand,
        RegexPlacement::WorldInfo,
        RegexPlacement::Reasoning,
    ];

    pub fn code(self) -> i64 {
        match self {
            RegexPlacement::Display => 0,
            RegexPlacement::UserInput => 1,
            RegexPlacement::AiOutput => 2,
            RegexPlacement::SlashCommand => 3,
            RegexPlacement::WorldInfo => 5,
            RegexPlacement::Reasoning => 6,
        }
    }

    pub fn from_code(code: i64) -> Option<Self> {
        Self::ALL.into_iter().find(|placement| placement.code() == code)
    }

    /// Lower-case name used in API responses and logs.
    pub fn as_str(self) -> &'static str {
        match self {
            RegexPlacement::Display => "display",
            RegexPlacement::UserInput => "user_input",
            RegexPlacement::AiOutput => "ai_output",
            RegexPlacement::SlashCommand => "slash_command",
            RegexPlacement::WorldInfo => "world_info",
            RegexPlacement::Reasoning => "reasoning",
        }
    }
}

impl fmt::Display for RegexPlacement {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl Serialize for RegexPlacement {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.code())
    }
}

impl<'de> Deserialize<'de> for RegexPlacement {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let code = i64::deserialize(deserializer)?;
        RegexPlacement::from_code(code)
            .ok_or_else(|| DeError::custom(format!("unknown regex placement {code}")))
    }
}

/// What a request wants done with the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegexTarget {
    /// Text about to be shown to the user.
    Display,
    /// Text about to be sent to the model.
    Prompt,
    /// The legacy rewrite-on-edit path. Kept so an API caller can ask for it.
    Edit,
}

/// Display rules run either on the message text before Markdown or on the
/// rendered HTML. Legacy scripts are text-stage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RegexStage {
    #[default]
    Text,
    Html,
}

/// Switches this backend adds. They sit in a namespaced object on the stored
/// script so SillyTavern and the legacy frontend ignore them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegexExtension {
    /// `false`: only apply once a reply is complete, not while it streams.
    #[serde(default = "default_true")]
    pub stream: bool,
    #[serde(default)]
    pub stage: RegexStage,
}

fn default_true() -> bool {
    true
}

impl Default for RegexExtension {
    fn default() -> Self {
        Self {
            stream: true,
            stage: RegexStage::Text,
        }
    }
}

/// How macros in `findRegex` are handled before it is compiled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FindSubstitution {
    /// 0: the pattern is used as written.
    #[default]
    None,
    /// 1: macros are expanded in the pattern as written.
    Raw,
    /// 2: macros are expanded and every expanded value is regex-escaped.
    Escaped,
}

impl Serialize for FindSubstitution {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(match self {
            FindSubstitution::None => 0,
            FindSubstitution::Raw => 1,
            FindSubstitution::Escaped => 2,
        })
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SubstituteRepr {
    Code(i64),
    Text(String),
}

impl<'de> Deserialize<'de> for FindSubstitution {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let representation = Option::<SubstituteRepr>::deserialize(deserializer)?;
        let code = match representation {
            None => 0,
            Some(SubstituteRepr::Code(code)) => code,
            Some(SubstituteRepr::Text(text)) => text.trim().parse().unwrap_or(0),
        };
        Ok(match code {
            1 => FindSubstitution::Raw,
            2 => FindSubstitution::Escaped,
            _ => FindSubstitution::None,
        })
    }
}

/// The placements a script is attached to. Stored as a number, as several
/// numbers, or — by some frontends — as one comma-separated string.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PlacementList(pub Vec<i64>);

#[derive(Deserialize)]
#[serde(untagged)]
enum PlacementItem {
    Code(i64),
    Text(String),
}

fn parse_codes(text: &str) -> Result<Vec<i64>, String> {
    text.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.parse::<i64>()
                .map_err(|_| format!("invalid placement `{part}`"))
        })
        .collect()
}

struct PlacementVisitor;

impl<'de> Visitor<'de> for PlacementVisitor {
    type Value = PlacementList;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a placement code, a comma-separated list of codes, or an array of them")
    }

    fn visit_i64<E: DeError>(self, value: i64) -> Result<PlacementList, E> {
        Ok(PlacementList(vec![value]))
    }

    fn visit_u64<E: DeError>(self, value: u64) -> Result<PlacementList, E> {
        i64::try_from(value)
            .map(|code| PlacementList(vec![code]))
            .map_err(DeError::custom)
    }

    fn visit_f64<E: DeError>(self, value: f64) -> Result<PlacementList, E> {
        if value.fract() == 0.0 && value.abs() < i64::MAX as f64 {
            Ok(PlacementList(vec![value as i64]))
        } else {
            Err(DeError::custom(format!("{value} is not a placement code")))
        }
    }

    fn visit_str<E: DeError>(self, value: &str) -> Result<PlacementList, E> {
        parse_codes(value).map(PlacementList).map_err(DeError::custom)
    }

    fn visit_unit<E: DeError>(self) -> Result<PlacementList, E> {
        Ok(PlacementList::default())
    }

    fn visit_none<E: DeError>(self) -> Result<PlacementList, E> {
        Ok(PlacementList::default())
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<PlacementList, A::Error> {
        let mut codes = Vec::new();
        while let Some(item) = sequence.next_element::<PlacementItem>()? {
            match item {
                PlacementItem::Code(code) => codes.push(code),
                PlacementItem::Text(text) => codes.extend(parse_codes(&text).map_err(DeError::custom)?),
            }
        }
        Ok(PlacementList(codes))
    }
}

impl<'de> Deserialize<'de> for PlacementList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(PlacementVisitor)
    }
}

fn deserialize_depth<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match value {
        None | Some(serde_json::Value::Null) => None,
        Some(serde_json::Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().filter(|float| float.fract() == 0.0).map(|float| float as i64)),
        Some(serde_json::Value::String(text)) => text.trim().parse().ok(),
        _ => None,
    })
}

/// One stored regex script.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegexScript {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default)]
    pub script_name: String,
    #[serde(default)]
    pub find_regex: String,
    #[serde(default)]
    pub replace_string: String,
    #[serde(default)]
    pub trim_strings: Vec<String>,
    #[serde(default)]
    pub placement: PlacementList,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub markdown_only: bool,
    #[serde(default)]
    pub prompt_only: bool,
    #[serde(default)]
    pub run_on_edit: bool,
    #[serde(default)]
    pub substitute_regex: FindSubstitution,
    #[serde(default, with = "optional_depth")]
    pub min_depth: Option<i64>,
    #[serde(default, with = "optional_depth")]
    pub max_depth: Option<i64>,
    #[serde(default, skip_serializing_if = "RegexExtension::is_default")]
    pub x_tauritavern: RegexExtension,
}

/// `Option<i64>` that also reads `null`, `""` and numeric strings.
mod optional_depth {
    use super::*;

    pub fn serialize<S: Serializer>(value: &Option<i64>, serializer: S) -> Result<S::Ok, S::Error> {
        match value {
            Some(depth) => serializer.serialize_some(depth),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i64>, D::Error> {
        super::deserialize_depth(deserializer)
    }
}

impl RegexExtension {
    fn is_default(&self) -> bool {
        *self == RegexExtension::default()
    }
}

impl RegexScript {
    /// A disabled script or one without a pattern never runs.
    pub fn is_runnable(&self) -> bool {
        !self.disabled && !self.find_regex.is_empty()
    }

    /// The legacy depth window, resolved: `-1` and `null` mean "no limit".
    pub fn depth_window(&self) -> (Option<i64>, Option<i64>) {
        let min = self.min_depth.filter(|depth| *depth >= 0);
        let max = self.max_depth.filter(|depth| *depth >= 0);
        (min, max)
    }

    /// Whether this script takes part in a request. Pure: the same script and
    /// context always give the same answer.
    pub fn is_active(&self, context: &RegexContext<'_>) -> bool {
        self.inactive_reason(context).is_none()
    }

    /// `None` when the script runs, otherwise why it does not.
    pub fn inactive_reason(&self, context: &RegexContext<'_>) -> Option<InactiveReason> {
        if self.disabled {
            return Some(InactiveReason::Disabled);
        }
        if self.find_regex.is_empty() {
            return Some(InactiveReason::NoPattern);
        }

        let by_target = match context.target {
            RegexTarget::Display => self.markdown_only,
            RegexTarget::Prompt => self.prompt_only,
            RegexTarget::Edit => !self.markdown_only && !self.prompt_only,
        };
        if !by_target {
            return Some(InactiveReason::OtherTarget);
        }
        if context.target == RegexTarget::Edit && !self.run_on_edit {
            return Some(InactiveReason::NotOnEdit);
        }
        if context.target == RegexTarget::Display {
            if self.x_tauritavern.stage != context.stage {
                return Some(InactiveReason::OtherStage);
            }
            if context.streaming && !self.x_tauritavern.stream {
                return Some(InactiveReason::NotWhileStreaming);
            }
        }

        if let Some(depth) = context.depth {
            let (min, max) = self.depth_window();
            let depth = depth as i64;
            if min.is_some_and(|min| depth < min) || max.is_some_and(|max| depth > max) {
                return Some(InactiveReason::OutsideDepth);
            }
        }

        if !self.placement.0.contains(&context.placement.code()) {
            return Some(InactiveReason::OtherPlacement);
        }
        None
    }
}

/// Why a script stayed out of a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum InactiveReason {
    Disabled,
    NoPattern,
    OtherTarget,
    NotOnEdit,
    OtherStage,
    NotWhileStreaming,
    OutsideDepth,
    OtherPlacement,
}

/// What is being transformed, and where it sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegexContext<'a> {
    pub placement: RegexPlacement,
    pub target: RegexTarget,
    pub stage: RegexStage,
    /// Distance from the newest message that takes part (`0` = the newest).
    /// `None` applies no depth window (system messages in the legacy frontend).
    pub depth: Option<usize>,
    /// `true` while a reply is streaming into its final place.
    pub streaming: bool,
    /// Whose text this is, for scripts that name the character.
    pub character_name: Option<&'a str>,
}

impl<'a> RegexContext<'a> {
    /// The display rule the legacy frontend applies to a stored message.
    pub fn display(placement: RegexPlacement, depth: Option<usize>, character_name: Option<&'a str>) -> Self {
        Self {
            placement,
            target: RegexTarget::Display,
            stage: RegexStage::Text,
            depth,
            streaming: false,
            character_name,
        }
    }

    /// The prompt rule the legacy frontend applies to a message on its way to
    /// the model.
    pub fn prompt(placement: RegexPlacement, depth: usize) -> Self {
        Self {
            placement,
            target: RegexTarget::Prompt,
            stage: RegexStage::Text,
            depth: Some(depth),
            streaming: false,
            character_name: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn script(json_value: serde_json::Value) -> RegexScript {
        serde_json::from_value(json_value).expect("script parses")
    }

    fn basic() -> RegexScript {
        script(json!({
            "id": "abc",
            "scriptName": "example",
            "findRegex": "/old/g",
            "replaceString": "new",
            "trimStrings": [],
            "placement": 2,
            "disabled": false,
            "markdownOnly": true,
            "promptOnly": true,
            "runOnEdit": false,
            "substituteRegex": 0,
            "minDepth": null,
            "maxDepth": null
        }))
    }

    #[test]
    fn reads_the_stored_camel_case_shape() {
        let script = basic();
        assert_eq!(script.id.as_deref(), Some("abc"));
        assert_eq!(script.script_name, "example");
        assert_eq!(script.find_regex, "/old/g");
        assert_eq!(script.replace_string, "new");
        assert_eq!(script.placement, PlacementList(vec![2]));
        assert!(script.markdown_only && script.prompt_only);
        assert_eq!(script.substitute_regex, FindSubstitution::None);
        assert_eq!(script.depth_window(), (None, None));
        assert_eq!(script.x_tauritavern, RegexExtension::default());
    }

    #[test]
    fn placement_accepts_every_stored_form() {
        let placement = |value: serde_json::Value| script(json!({ "placement": value })).placement;
        assert_eq!(placement(json!(2)), PlacementList(vec![2]));
        assert_eq!(placement(json!("2")), PlacementList(vec![2]));
        assert_eq!(placement(json!("1,2")), PlacementList(vec![1, 2]));
        assert_eq!(placement(json!(["1", 6])), PlacementList(vec![1, 6]));
        assert_eq!(placement(json!([1, 2, 5])), PlacementList(vec![1, 2, 5]));
        assert_eq!(placement(json!(null)), PlacementList(vec![]));
        assert_eq!(placement(json!(2.0)), PlacementList(vec![2]));
    }

    #[test]
    fn a_broken_placement_fails_loudly_instead_of_vanishing() {
        let error = serde_json::from_value::<RegexScript>(json!({ "placement": "nope" }))
            .expect_err("a non-numeric placement is a data error");
        assert!(error.to_string().contains("invalid placement"));
    }

    #[test]
    fn missing_fields_take_their_defaults() {
        let script = script(json!({}));
        assert!(script.id.is_none());
        assert!(script.script_name.is_empty());
        assert!(script.find_regex.is_empty());
        assert!(!script.is_runnable());
        assert_eq!(script.substitute_regex, FindSubstitution::None);
    }

    #[test]
    fn depth_reads_numbers_strings_and_blanks() {
        let depth = |value: serde_json::Value| script(json!({ "minDepth": value, "maxDepth": value }));
        assert_eq!(depth(json!(null)).min_depth, None);
        assert_eq!(depth(json!("")).min_depth, None);
        assert_eq!(depth(json!(3)).min_depth, Some(3));
        assert_eq!(depth(json!("4")).max_depth, Some(4));
        assert_eq!(depth(json!(5.0)).max_depth, Some(5));
        assert_eq!(depth(json!(-1)).depth_window(), (None, None), "-1 means no limit");
    }

    #[test]
    fn substitute_regex_accepts_codes_and_numeric_text() {
        let substitute = |value: serde_json::Value| script(json!({ "substituteRegex": value })).substitute_regex;
        assert_eq!(substitute(json!(0)), FindSubstitution::None);
        assert_eq!(substitute(json!(1)), FindSubstitution::Raw);
        assert_eq!(substitute(json!("2")), FindSubstitution::Escaped);
        assert_eq!(substitute(json!(7)), FindSubstitution::None);
        assert_eq!(substitute(json!(null)), FindSubstitution::None);
    }

    #[test]
    fn round_trips_through_json_without_losing_the_extension() {
        let mut script = basic();
        script.x_tauritavern = RegexExtension {
            stream: false,
            stage: RegexStage::Html,
        };
        let text = serde_json::to_string(&script).unwrap();
        assert!(text.contains("\"xTauritavern\":{\"stream\":false,\"stage\":\"html\"}"), "{text}");
        let back: RegexScript = serde_json::from_str(&text).unwrap();
        assert_eq!(back, script);
    }

    #[test]
    fn the_default_extension_is_not_written() {
        let text = serde_json::to_string(&basic()).unwrap();
        assert!(!text.contains("xTauritavern"), "{text}");
    }

    #[test]
    fn both_flags_run_for_display_and_prompt() {
        let script = basic();
        assert!(script.is_active(&RegexContext::display(RegexPlacement::AiOutput, Some(0), None)));
        assert!(script.is_active(&RegexContext::prompt(RegexPlacement::AiOutput, 0)));
        assert_eq!(
            script.inactive_reason(&RegexContext {
                target: RegexTarget::Edit,
                ..RegexContext::prompt(RegexPlacement::AiOutput, 0)
            }),
            Some(InactiveReason::OtherTarget)
        );
    }

    #[test]
    fn display_only_and_prompt_only_stay_on_their_side() {
        let mut display = basic();
        display.prompt_only = false;
        assert!(display.is_active(&RegexContext::display(RegexPlacement::AiOutput, None, None)));
        assert_eq!(
            display.inactive_reason(&RegexContext::prompt(RegexPlacement::AiOutput, 0)),
            Some(InactiveReason::OtherTarget)
        );

        let mut prompt = basic();
        prompt.markdown_only = false;
        assert!(prompt.is_active(&RegexContext::prompt(RegexPlacement::AiOutput, 0)));
        assert_eq!(
            prompt.inactive_reason(&RegexContext::display(RegexPlacement::AiOutput, None, None)),
            Some(InactiveReason::OtherTarget)
        );
    }

    #[test]
    fn neither_flag_is_the_edit_path_and_needs_run_on_edit() {
        let mut script = basic();
        script.markdown_only = false;
        script.prompt_only = false;
        let edit = RegexContext {
            target: RegexTarget::Edit,
            ..RegexContext::prompt(RegexPlacement::AiOutput, 0)
        };
        assert_eq!(script.inactive_reason(&edit), Some(InactiveReason::NotOnEdit));
        script.run_on_edit = true;
        assert!(script.is_active(&edit));
        assert_eq!(
            script.inactive_reason(&RegexContext::prompt(RegexPlacement::AiOutput, 0)),
            Some(InactiveReason::OtherTarget)
        );
    }

    #[test]
    fn depth_window_is_inclusive() {
        let mut script = basic();
        script.min_depth = Some(2);
        script.max_depth = Some(4);
        for (depth, expected) in [(1, false), (2, true), (3, true), (4, true), (5, false)] {
            assert_eq!(
                script.is_active(&RegexContext::prompt(RegexPlacement::AiOutput, depth)),
                expected,
                "depth {depth}"
            );
        }
        // No depth in the context means no window at all.
        assert!(script.is_active(&RegexContext::display(RegexPlacement::AiOutput, None, None)));
    }

    #[test]
    fn placement_selects_the_text_origin() {
        let script = basic();
        assert!(script.is_active(&RegexContext::prompt(RegexPlacement::AiOutput, 0)));
        assert_eq!(
            script.inactive_reason(&RegexContext::prompt(RegexPlacement::UserInput, 0)),
            Some(InactiveReason::OtherPlacement)
        );
    }

    #[test]
    fn disabled_and_empty_scripts_never_run() {
        let mut script = basic();
        script.disabled = true;
        assert_eq!(
            script.inactive_reason(&RegexContext::prompt(RegexPlacement::AiOutput, 0)),
            Some(InactiveReason::Disabled)
        );
        script.disabled = false;
        script.find_regex.clear();
        assert_eq!(
            script.inactive_reason(&RegexContext::prompt(RegexPlacement::AiOutput, 0)),
            Some(InactiveReason::NoPattern)
        );
    }

    #[test]
    fn the_extension_holds_scripts_back_while_streaming_and_off_the_wrong_stage() {
        let mut script = basic();
        script.x_tauritavern.stream = false;
        let mut streaming = RegexContext::display(RegexPlacement::AiOutput, Some(0), None);
        streaming.streaming = true;
        assert_eq!(
            script.inactive_reason(&streaming),
            Some(InactiveReason::NotWhileStreaming)
        );
        assert!(script.is_active(&RegexContext::display(RegexPlacement::AiOutput, Some(0), None)));

        script.x_tauritavern.stream = true;
        script.x_tauritavern.stage = RegexStage::Html;
        assert_eq!(
            script.inactive_reason(&RegexContext::display(RegexPlacement::AiOutput, None, None)),
            Some(InactiveReason::OtherStage)
        );
        let html = RegexContext {
            stage: RegexStage::Html,
            ..RegexContext::display(RegexPlacement::AiOutput, None, None)
        };
        assert!(script.is_active(&html));
    }

    #[test]
    fn placement_codes_round_trip() {
        for placement in RegexPlacement::ALL {
            assert_eq!(RegexPlacement::from_code(placement.code()), Some(placement));
            assert_eq!(serde_json::to_value(placement).unwrap(), json!(placement.code()));
        }
        assert_eq!(RegexPlacement::from_code(4), None);
    }
}
