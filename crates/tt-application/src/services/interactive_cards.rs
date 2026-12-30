//! Deterministic native widget state card builder.
//!
//! Turns the live interactive state into native cards that the GPUI and
//! Android shells can render without a WebView.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use ts_rs::TS;

use crate::services::chat_state_service::ChatInteractiveState;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct WidgetCardBadge {
    pub label: String,
    pub value: String,
    /// `neutral`, `accent`, `success`, `warning`, or `danger`.
    pub tone: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct WidgetCardRow {
    pub key: String,
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct WidgetCardAction {
    pub id: String,
    pub label: String,
    /// `interactive_event` for `POST /api/v1/interactive/events`, or
    /// `dice_roll` for `POST /api/v1/dice/roll`.
    pub event_type: String,
    pub summary: String,
    /// Request body for the endpoint named by `event_type`, without the
    /// character/chat locator the client already knows.
    pub payload: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub tone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct WidgetStateCard {
    pub id: String,
    /// `cards`, `stats`, or `status`.
    pub kind: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub subtitle: Option<String>,
    pub version: u64,
    pub badges: Vec<WidgetCardBadge>,
    pub rows: Vec<WidgetCardRow>,
    pub actions: Vec<WidgetCardAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct WidgetCardsResponse {
    pub version: u64,
    pub cards: Vec<WidgetStateCard>,
    pub pending_event_count: usize,
}

const CARD_GAME_KEYS: [&str; 7] = ["chips", "bet", "player_hand", "dealer_hand", "hand", "pot", "score"];
const TRPG_KEYS: [&str; 8] = ["hp", "mp", "gold", "level", "location", "turn", "san", "inventory"];
const INTERACTIVE_EVENT_TYPE: &str = "interactive_event";
const DICE_EVENT_TYPE: &str = "dice_roll";

/// Deterministically turns the live interactive state into native cards the
/// GPUI and Android shells can render without a WebView.
pub fn build_cards_response(interactive: &ChatInteractiveState) -> WidgetCardsResponse {
    let entries = sorted_state_entries(&interactive.state);
    let card = if has_state_key(&entries, &CARD_GAME_KEYS) {
        build_cards_card(&entries, interactive.version)
    } else if has_state_key(&entries, &TRPG_KEYS) {
        build_stats_card(&entries, interactive.version)
    } else {
        build_status_card(&entries, interactive.version)
    };
    WidgetCardsResponse {
        version: interactive.version,
        cards: vec![card],
        pending_event_count: interactive
            .widget_events
            .iter()
            .filter(|event| !event.consumed)
            .count(),
    }
}

fn sorted_state_entries(state: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut entries: Vec<(&String, &Value)> = state.iter().collect();
    entries.sort_by(|left, right| left.0.cmp(right.0));
    entries
}

fn find_state_value<'a>(entries: &[(&'a String, &'a Value)], names: &[&str]) -> Option<(&'a str, &'a Value)> {
    entries
        .iter()
        .find(|(key, _)| names.iter().any(|name| key.eq_ignore_ascii_case(name)))
        .map(|(key, value)| (key.as_str(), *value))
}

fn has_state_key(entries: &[(&String, &Value)], names: &[&str]) -> bool {
    entries
        .iter()
        .any(|(key, _)| names.iter().any(|name| key.eq_ignore_ascii_case(name)))
}

fn state_text(entries: &[(&String, &Value)], names: &[&str]) -> Option<String> {
    find_state_value(entries, names)
        .and_then(|(_, value)| value.as_str())
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(ToOwned::to_owned)
}

fn display_state_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "—".to_string(),
        Value::Array(items) if items.iter().all(Value::is_string) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        other => other.to_string(),
    }
}

fn status_tone(value: &str) -> &'static str {
    match value.trim().to_ascii_lowercase().as_str() {
        "won" | "win" | "victory" | "active" | "alive" | "healthy" | "complete" | "completed" | "success" => "success",
        "lost" | "lose" | "dead" | "defeat" | "failed" | "error" => "danger",
        "warning" | "paused" | "pending" | "low" => "warning",
        "playing" | "in_progress" | "running" | "exploring" | "player_turn" => "accent",
        _ => "neutral",
    }
}

fn badge(label: &str, value: &str, tone: &str) -> WidgetCardBadge {
    WidgetCardBadge {
        label: label.to_string(),
        value: value.to_string(),
        tone: tone.to_string(),
    }
}

fn row(key: &str, value: String) -> WidgetCardRow {
    WidgetCardRow {
        key: key.to_string(),
        value,
        tone: None,
    }
}

fn card_event_action(id: &str, label: &str, summary: &str, tone: &str) -> WidgetCardAction {
    WidgetCardAction {
        id: id.to_string(),
        label: label.to_string(),
        event_type: INTERACTIVE_EVENT_TYPE.to_string(),
        summary: summary.to_string(),
        payload: json!({
            "source": "native_cards",
            "event": id,
            "summary": summary,
        }),
        tone: Some(tone.to_string()),
    }
}

fn dice_action(
    id: &str,
    label: &str,
    summary: &str,
    formula: &str,
    roll_label: Option<&str>,
    tone: &str,
) -> WidgetCardAction {
    let mut payload = json!({ "formula": formula });
    if let Some(roll_label) = roll_label {
        payload["label"] = json!(roll_label);
    }
    WidgetCardAction {
        id: id.to_string(),
        label: label.to_string(),
        event_type: DICE_EVENT_TYPE.to_string(),
        summary: summary.to_string(),
        payload,
        tone: Some(tone.to_string()),
    }
}

fn build_cards_card(entries: &[(&String, &Value)], version: u64) -> WidgetStateCard {
    let mut badges = Vec::new();
    for (label, names, tone) in [
        ("Chips", &["chips"][..], "accent"),
        ("Bet", &["bet"][..], "warning"),
        ("Pot", &["pot"][..], "accent"),
        ("Score", &["score"][..], "neutral"),
    ] {
        if let Some((_, value)) = find_state_value(entries, names) {
            badges.push(badge(label, &display_state_value(value), tone));
        }
    }
    if let Some((_, value)) = find_state_value(entries, &["status"]) {
        let text = display_state_value(value);
        badges.push(badge("Status", &text, status_tone(&text)));
    }

    let mut rows = Vec::new();
    let mut shown: Vec<&str> = Vec::new();
    for names in [&["player_hand"][..], &["dealer_hand"][..], &["hand"][..]] {
        if let Some((key, value)) = find_state_value(entries, names) {
            shown.push(key);
            rows.push(row(key, display_state_value(value)));
        }
    }
    let badge_keys = ["chips", "bet", "pot", "score", "status"];
    for (key, value) in entries {
        if badge_keys.iter().any(|name| key.eq_ignore_ascii_case(name))
            || shown.iter().any(|seen| seen.eq_ignore_ascii_case(key))
            || key.eq_ignore_ascii_case("title")
            || key.eq_ignore_ascii_case("game")
            || key.eq_ignore_ascii_case("table")
            || key.eq_ignore_ascii_case("variant")
        {
            continue;
        }
        rows.push(row(key, display_state_value(value)));
    }

    WidgetStateCard {
        id: "cards".to_string(),
        kind: "cards".to_string(),
        title: state_text(entries, &["title"]).unwrap_or_else(|| "Card Table".to_string()),
        subtitle: state_text(entries, &["game", "table", "variant"]),
        version,
        badges,
        rows,
        actions: vec![
            card_event_action("hit", "Hit", "Hit", "accent"),
            card_event_action("stand", "Stand", "Stand", "neutral"),
            card_event_action("new_round", "New Round", "New Round", "success"),
        ],
    }
}

fn build_stats_card(entries: &[(&String, &Value)], version: u64) -> WidgetStateCard {
    let badge_specs: [(&str, &[&str], &str); 7] = [
        ("HP", &["hp"], "danger"),
        ("MP", &["mp"], "accent"),
        ("Gold", &["gold"], "warning"),
        ("Level", &["level"], "success"),
        ("Turn", &["turn"], "neutral"),
        ("SAN", &["san"], "warning"),
        ("Location", &["location"], "accent"),
    ];
    let mut badges = Vec::new();
    let mut badge_keys: Vec<&str> = Vec::new();
    for (label, names, tone) in badge_specs {
        if let Some((key, value)) = find_state_value(entries, names) {
            badge_keys.push(key);
            badges.push(badge(label, &display_state_value(value), tone));
        }
    }
    let mut rows = Vec::new();
    for (key, value) in entries {
        if badge_keys.iter().any(|seen| seen.eq_ignore_ascii_case(key)) || key.eq_ignore_ascii_case("title") {
            continue;
        }
        rows.push(row(key, display_state_value(value)));
    }

    WidgetStateCard {
        id: "stats".to_string(),
        kind: "stats".to_string(),
        title: state_text(entries, &["title"]).unwrap_or_else(|| "Character Status".to_string()),
        subtitle: state_text(entries, &["location"]),
        version,
        badges,
        rows,
        actions: vec![
            dice_action("roll_d20", "Roll d20", "Roll a d20", "1d20", None, "accent"),
            dice_action(
                "ability_check",
                "Ability Check",
                "Roll an ability check",
                "1d20",
                Some("Ability Check"),
                "neutral",
            ),
            dice_action(
                "perception_check",
                "Perception Check",
                "Roll a Perception check",
                "1d20",
                Some("Perception"),
                "neutral",
            ),
        ],
    }
}

fn build_status_card(entries: &[(&String, &Value)], version: u64) -> WidgetStateCard {
    let mut badges = Vec::new();
    if let Some((_, value)) = find_state_value(entries, &["status"]) {
        let text = display_state_value(value);
        badges.push(badge("Status", &text, status_tone(&text)));
    }
    let mut rows = Vec::new();
    for (key, value) in entries {
        if key.eq_ignore_ascii_case("title")
            || key.eq_ignore_ascii_case("status")
            || key.eq_ignore_ascii_case("subtitle")
            || key.eq_ignore_ascii_case("description")
        {
            continue;
        }
        rows.push(row(key, display_state_value(value)));
    }

    WidgetStateCard {
        id: "status".to_string(),
        kind: "status".to_string(),
        title: state_text(entries, &["title"]).unwrap_or_else(|| "Live State".to_string()),
        subtitle: state_text(entries, &["subtitle", "description"]),
        version,
        badges,
        rows,
        actions: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::services::chat_state_service::{ChatInteractiveState, WidgetEvent};

    fn interactive_with_state(state: Value, version: u64) -> ChatInteractiveState {
        ChatInteractiveState {
            state: state.as_object().cloned().unwrap_or_default(),
            version,
            ..Default::default()
        }
    }

    fn widget_event(id: &str, consumed: bool) -> WidgetEvent {
        WidgetEvent {
            id: id.to_string(),
            source: "test".to_string(),
            event: "click".to_string(),
            summary: String::new(),
            state_patch: None,
            reaction: None,
            created_at: String::new(),
            consumed,
        }
    }

    #[test]
    fn cards_synthesizes_blackjack_table_card_with_badges_rows_and_actions() {
        let mut interactive = interactive_with_state(
            json!({
                "chips": 250,
                "bet": 25,
                "pot": 50,
                "player_hand": ["A♠", "K♦"],
                "dealer_hand": ["Q♣"],
                "status": "player_turn",
                "round": 3
            }),
            4,
        );
        interactive.widget_events = vec![
            widget_event("evt-1", false),
            widget_event("evt-2", false),
            widget_event("evt-3", true),
        ];

        let response = build_cards_response(&interactive);
        assert_eq!(response.version, 4);
        assert_eq!(response.pending_event_count, 2);
        assert_eq!(response.cards.len(), 1);
        let card = &response.cards[0];
        assert_eq!(card.id, "cards");
        assert_eq!(card.kind, "cards");
        assert_eq!(card.title, "Card Table");
        assert_eq!(card.version, 4);

        let badge = |label: &str| card.badges.iter().find(|badge| badge.label == label).expect("badge");
        assert_eq!(badge("Chips").value, "250");
        assert_eq!(badge("Chips").tone, "accent");
        assert_eq!(badge("Bet").value, "25");
        assert_eq!(badge("Pot").value, "50");
        assert_eq!(badge("Status").value, "player_turn");
        assert_eq!(badge("Status").tone, "accent");

        let row = |key: &str| card.rows.iter().find(|row| row.key == key).expect("row");
        assert_eq!(row("player_hand").value, "A♠, K♦");
        assert_eq!(row("dealer_hand").value, "Q♣");
        assert_eq!(row("round").value, "3");

        let actions: Vec<&str> = card.actions.iter().map(|action| action.id.as_str()).collect();
        assert_eq!(actions, ["hit", "stand", "new_round"]);
        assert!(card.actions.iter().all(|action| action.event_type == "interactive_event"));
        assert_eq!(card.actions[0].payload["event"], json!("hit"));
        assert_eq!(card.actions[0].payload["source"], json!("native_cards"));
    }

    #[test]
    fn cards_synthesizes_trpg_status_card_with_badges_rows_and_dice_actions() {
        let interactive = interactive_with_state(
            json!({
                "hp": 18,
                "mp": 6,
                "gold": 120,
                "level": 3,
                "location": "黑森林",
                "turn": 5,
                "san": 12,
                "inventory": ["短剑", "治疗药水"],
                "status": "exploring"
            }),
            7,
        );

        let response = build_cards_response(&interactive);
        let card = &response.cards[0];
        assert_eq!(card.id, "stats");
        assert_eq!(card.kind, "stats");
        assert_eq!(card.title, "Character Status");
        assert_eq!(card.subtitle.as_deref(), Some("黑森林"));
        assert_eq!(card.version, 7);

        let badge = |label: &str| card.badges.iter().find(|badge| badge.label == label).expect("badge");
        assert_eq!(badge("HP").value, "18");
        assert_eq!(badge("HP").tone, "danger");
        assert_eq!(badge("MP").value, "6");
        assert_eq!(badge("Gold").value, "120");
        assert_eq!(badge("Level").value, "3");
        assert_eq!(badge("Turn").value, "5");
        assert_eq!(badge("SAN").value, "12");
        assert_eq!(badge("Location").value, "黑森林");

        let row = |key: &str| card.rows.iter().find(|row| row.key == key).expect("row");
        assert_eq!(row("inventory").value, "短剑, 治疗药水");
        assert_eq!(row("status").value, "exploring");
        assert!(!card.rows.iter().any(|row| row.key == "hp"), "headline stats stay in badges");

        let actions: Vec<&str> = card.actions.iter().map(|action| action.id.as_str()).collect();
        assert_eq!(actions, ["roll_d20", "ability_check", "perception_check"]);
        assert!(card.actions.iter().all(|action| action.event_type == "dice_roll"));
        assert_eq!(card.actions[0].payload["formula"], json!("1d20"));
        assert_eq!(card.actions[1].payload["label"], json!("Ability Check"));
    }

    #[test]
    fn cards_falls_back_to_generic_live_state_card_for_other_keys() {
        let interactive = interactive_with_state(
            json!({
                "mood": "curious",
                "weather": "rain",
                "status": "idle"
            }),
            2,
        );
        let response = build_cards_response(&interactive);
        let card = &response.cards[0];
        assert_eq!(card.id, "status");
        assert_eq!(card.kind, "status");
        assert_eq!(card.title, "Live State");
        assert_eq!(card.badges.len(), 1);
        assert_eq!(card.badges[0].label, "Status");
        assert_eq!(card.badges[0].value, "idle");
        assert_eq!(card.badges[0].tone, "neutral");
        let keys: Vec<&str> = card.rows.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["mood", "weather"]);
        assert!(card.actions.is_empty());

        let serialized = serde_json::to_value(&response).expect("serialized");
        assert!(serialized["cards"][0].get("subtitle").is_none());
        assert!(serialized["cards"][0]["rows"][0].get("tone").is_none());

        // Every interactive chat gets a card, even before any state exists.
        let empty = build_cards_response(&ChatInteractiveState::default());
        assert_eq!(empty.cards.len(), 1);
        assert_eq!(empty.cards[0].kind, "status");
        assert!(empty.cards[0].rows.is_empty());
        assert_eq!(empty.pending_event_count, 0);

        // Card-game keys win over TRPG keys when both are present.
        let both = build_cards_response(&interactive_with_state(json!({ "hp": 10, "chips": 5 }), 1));
        assert_eq!(both.cards[0].kind, "cards");
    }
}
