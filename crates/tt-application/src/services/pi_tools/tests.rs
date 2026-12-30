use super::*;
use serde_json::json;

fn messages_with_history() -> Vec<ChatMessage> {
    let mut messages = vec![
        ChatMessage::user("玩家", "我们在古堡地下发现了一条青铜龙。"),
        ChatMessage::character("DM", "青铜龙在沉睡，空气中弥漫着硫磺味。"),
    ];
    for index in 0..6 {
        messages.push(ChatMessage::character(
            "DM",
            &format!("当前场景描述 {index}：走廊安静无声。"),
        ));
    }
    messages
}

#[test]
fn builtin_definitions_cover_all_tool_names() {
    let definitions = list_builtin_definitions();
    let names: Vec<&str> = definitions.iter().map(|def| def.name.as_str()).collect();
    assert_eq!(names, BUILTIN_TOOL_NAMES.to_vec());
    assert!(definitions.iter().all(|def| def.source == "builtin"));
    assert!(
        definitions
            .iter()
            .all(|def| def.parameters.get("type") == Some(&json!("object")))
    );
}

#[test]
fn openai_schemas_filter_enabled_tools() {
    let enabled = vec!["roll_dice".to_string(), "calc".to_string(), "unknown".to_string()];
    let schemas = openai_tool_schemas(&enabled);
    assert_eq!(schemas.len(), 2);
    let names: Vec<&str> = schemas
        .iter()
        .filter_map(|schema| schema["function"]["name"].as_str())
        .collect();
    assert_eq!(names, vec!["roll_dice", "calc"]);
    assert!(schemas.iter().all(|schema| schema["type"] == json!("function")));
    assert!(openai_tool_schemas(&[]).is_empty());
}

#[test]
fn roll_dice_tool_returns_dice_card_and_full_result() {
    let mut interactive = ChatInteractiveState::default();
    let messages = Vec::new();
    let mut ctx = PiToolContext::new(&mut interactive, &messages);
    let output = execute_builtin(
        "roll_dice",
        &json!({
            "formula": "2d6+3",
            "label": "力量检定",
            "dc": 10
        }),
        &mut ctx,
    );
    assert!(output.ok, "{}", output.content);
    assert_eq!(output.card_kind.as_deref(), Some("dice"));
    assert_eq!(output.data["formula"], json!("2d6+3"));
    assert_eq!(output.data["normalized"], json!("2d6+3"));
    assert_eq!(output.data["label"], json!("力量检定"));
    assert_eq!(output.data["dc"], json!(10));
    assert!(output.data["total"].is_i64());
    assert!(output.data["summary"].as_str().is_some_and(|s| s.contains("DC 10")));
    assert!(output.data["terms"].is_array());

    let invalid = execute_builtin("roll_dice", &json!({ "formula": "1d20+" }), &mut ctx);
    assert!(!invalid.ok);
    assert!(invalid.card_kind.is_none());
    assert!(invalid.data.is_null());
}

#[test]
fn roll_dice_tool_validates_arguments() {
    let mut interactive = ChatInteractiveState::default();
    let messages = Vec::new();
    let mut ctx = PiToolContext::new(&mut interactive, &messages);
    for args in [
        json!({}),
        json!({ "formula": "" }),
        json!({ "formula": 123 }),
        json!({ "formula": "1d20", "dc": "high" }),
        json!({ "formula": "1d20", "secret": "yes" }),
        json!("not-an-object"),
    ] {
        let output = execute_builtin("roll_dice", &args, &mut ctx);
        assert!(!output.ok, "expected failure for {args}");
        assert!(output.card_kind.is_none());
    }
    let unknown = execute_builtin("nope", &json!({}), &mut ctx);
    assert!(!unknown.ok);
    assert!(unknown.content.contains("unknown builtin tool"));
}

#[test]
fn get_and_update_state_tools_round_trip() {
    let mut interactive = ChatInteractiveState::default();
    interactive.state.insert("hp".to_string(), json!(10));
    interactive.state.insert("gold".to_string(), json!(3));
    interactive.version = 4;
    let messages = Vec::new();
    let mut ctx = PiToolContext::new(&mut interactive, &messages);

    let read = execute_builtin("get_state", &json!({}), &mut ctx);
    assert!(read.ok);
    assert_eq!(read.card_kind.as_deref(), Some("state"));
    assert_eq!(read.data["version"], json!(4));
    assert_eq!(read.data["state"]["hp"], json!(10));
    let parsed: Value = serde_json::from_str(&read.content).expect("content json");
    assert_eq!(parsed, read.data);

    let updated = execute_builtin(
        "update_state",
        &json!({
            "patch": { "hp": 7, "inventory": { "potion": 1 } },
            "reason": "受到伤害"
        }),
        &mut ctx,
    );
    assert!(updated.ok);
    assert_eq!(updated.card_kind.as_deref(), Some("state"));
    assert!(ctx.state_changed);
    assert_eq!(ctx.interactive.version, 5);
    assert_eq!(ctx.interactive.state["hp"], json!(7));
    assert_eq!(ctx.interactive.state["gold"], json!(3));
    assert_eq!(ctx.interactive.state["inventory"], json!({ "potion": 1 }));
    assert_eq!(ctx.interactive.history.len(), 1);
    assert_eq!(ctx.interactive.history[0].reason, "受到伤害");
    assert_eq!(ctx.interactive.history[0].source, "pi_tool");
    assert_eq!(updated.data["state"]["hp"], json!(7));

    let before = ctx.interactive.clone();
    let bad_patch = execute_builtin("update_state", &json!({ "patch": [1, 2] }), &mut ctx);
    assert!(!bad_patch.ok);
    assert_eq!(&*ctx.interactive, &before);
}

#[test]
fn recall_chat_tool_returns_formatted_excerpts() {
    let messages = messages_with_history();
    let mut interactive = ChatInteractiveState::default();
    let mut ctx = PiToolContext::new(&mut interactive, &messages);

    let output = execute_builtin("recall_chat", &json!({ "query": "青铜龙" }), &mut ctx);
    assert!(output.ok);
    assert_eq!(output.card_kind.as_deref(), Some("recall"));
    let hits = output.data.as_array().expect("hits array");
    assert_eq!(hits.len(), 2);
    let indices: Vec<i64> = hits
        .iter()
        .filter_map(|hit| hit["index"].as_i64())
        .collect();
    assert!(indices.contains(&0));
    assert!(indices.contains(&1));
    assert!(output.content.contains("青铜龙"));
    assert!(output.content.contains("玩家"));
    assert!(output.content.contains("DM"));

    let limited = execute_builtin(
        "recall_chat",
        &json!({ "query": "青铜龙", "limit": 1 }),
        &mut ctx,
    );
    assert_eq!(limited.data.as_array().map(Vec::len), Some(1));

    let none = execute_builtin("recall_chat", &json!({ "query": "银河战舰" }), &mut ctx);
    assert!(none.ok);
    assert_eq!(none.data, json!([]));
    assert!(none.content.contains("未找到"));

    let missing = execute_builtin("recall_chat", &json!({}), &mut ctx);
    assert!(!missing.ok);
    let negative = execute_builtin(
        "recall_chat",
        &json!({ "query": "青铜龙", "limit": -1 }),
        &mut ctx,
    );
    assert!(!negative.ok);
}

fn run_calc(expression: &str) -> PiToolOutput {
    let mut interactive = ChatInteractiveState::default();
    let messages = Vec::new();
    let mut ctx = PiToolContext::new(&mut interactive, &messages);
    execute_builtin("calc", &json!({ "expression": expression }), &mut ctx)
}

fn calc_value(expression: &str) -> f64 {
    let output = run_calc(expression);
    assert!(output.ok, "calc failed for {expression}: {}", output.content);
    output.data["value"].as_f64().expect("numeric value")
}

#[test]
fn calc_respects_precedence_and_associativity() {
    assert_eq!(calc_value("2+3*4"), 14.0);
    assert_eq!(calc_value("(2+3)*4"), 20.0);
    assert_eq!(calc_value("2^3^2"), 512.0);
    assert_eq!(calc_value("-2^2"), -4.0);
    assert_eq!(calc_value("(-2)^2"), 4.0);
    assert_eq!(calc_value("2^-3"), 0.125);
    assert_eq!(calc_value("10%3"), 1.0);
    assert_eq!(calc_value("1/4"), 0.25);
    assert_eq!(calc_value(" 1 + 2 * 3 "), 7.0);
    assert_eq!(calc_value("+5"), 5.0);
    assert_eq!(calc_value("--5"), 5.0);
    assert_eq!(calc_value("1e3+2"), 1002.0);
    assert_eq!(calc_value(".5+.25"), 0.75);
}

#[test]
fn calc_supports_listed_functions() {
    assert_eq!(calc_value("floor(3.7)+ceil(1.2)"), 5.0);
    assert_eq!(calc_value("round(2.5)"), 3.0);
    assert_eq!(calc_value("round(-2.5)"), -3.0);
    assert_eq!(calc_value("abs(-4.5)"), 4.5);
    assert_eq!(calc_value("min(2,5,1)"), 1.0);
    assert_eq!(calc_value("max(2,5)"), 5.0);
    assert_eq!(calc_value("max(min(10, 3), 2^3)"), 8.0);
    assert_eq!(calc_value("FLOOR(2.9)"), 2.0);

    let output = run_calc("2+3*4");
    assert!(output.ok);
    assert_eq!(output.card_kind.as_deref(), Some("calc"));
    assert_eq!(output.content, "14");
    assert_eq!(output.data["expression"], json!("2+3*4"));
    assert_eq!(output.data["value"], json!(14.0));

    let decimal = run_calc("1/4");
    assert_eq!(decimal.content, "0.25");
}

#[test]
fn calc_reports_errors_safely() {
    for (expression, needle) in [
        ("1/0", "division by zero"),
        ("5%0", "modulo by zero"),
        ("1+", "unexpected end"),
        ("(1+2", "missing closing parenthesis"),
        ("sqrt(4)", "unknown function"),
        ("foo", "unknown identifier"),
        ("1.2.3", "unexpected character"),
        ("floor(1, 2)", "exactly 1 argument"),
        ("min()", "at least 1 argument"),
        ("", "cannot be empty"),
        ("1 $ 2", "unexpected character"),
    ] {
        let output = run_calc(expression);
        assert!(!output.ok, "expected error for {expression:?}");
        assert!(
            output.content.contains(needle),
            "expected {needle:?} in {:?}",
            output.content
        );
        assert!(output.card_kind.is_none());
    }

    let deep = format!("{}1{}", "(".repeat(300), ")".repeat(300));
    let deep_output = run_calc(&deep);
    assert!(!deep_output.ok);
    assert!(deep_output.content.contains("deeply"));

    let missing = {
        let mut interactive = ChatInteractiveState::default();
        let messages = Vec::new();
        let mut ctx = PiToolContext::new(&mut interactive, &messages);
        execute_builtin("calc", &json!({}), &mut ctx)
    };
    assert!(!missing.ok);
}
