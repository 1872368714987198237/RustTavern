use std::time::Instant;

use serde_json::json;

use super::*;

fn started() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339("2026-01-01T00:00:00.000Z").unwrap().into()
}

fn streaming(id: &str, operation: Operation, options: MachineOptions) -> GenerationMachine {
    let mut machine = GenerationMachine::new(id, operation, options, started());
    machine.begin();
    machine
}

fn text(delta: &str) -> StreamItem {
    StreamItem::Text(delta.to_string())
}

fn done_of(events: &[GenerationEvent]) -> &GenerationEvent {
    assert_eq!(events.len(), 1, "one event: {events:?}");
    &events[0]
}

#[test]
fn begin_emits_started_once_and_streams() {
    let mut machine = GenerationMachine::new("g1", Operation::Normal, MachineOptions::default(), started());
    assert_eq!(machine.phase(), Phase::Starting);
    let events = machine.begin();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind(), "started");
    assert_eq!(machine.phase(), Phase::Streaming);
    assert!(machine.begin().is_empty(), "a second begin does nothing");
}

#[test]
fn chunks_accumulate_and_each_emits_its_delta() {
    let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
    let events = machine.apply(text("Hello"));
    assert_eq!(events, vec![GenerationEvent::Delta { text: "Hello".into(), reasoning: String::new() }]);
    machine.apply(text(" there"));
    machine.apply(text("!"));
    assert_eq!(machine.text(), "Hello there!");
    assert_eq!(machine.display_text(), "Hello there!");
    assert!(machine.result().is_none(), "no result until finished");
}

#[test]
fn finish_emits_the_tool_calls_then_done_after_the_shell_recorded_the_rest() {
    let mut machine = GenerationMachine::new(
        "g1",
        Operation::Normal,
        MachineOptions { api: "custom".into(), model: "gpt".into(), ..Default::default() },
        started(),
    );
    machine.begin();
    machine.apply(text("Hi"));
    machine.apply(StreamItem::Finish("stop".into()));
    machine.apply(StreamItem::End);
    assert!(machine.finish(started()).is_empty(), "no tool calls, no frames");
    assert_eq!(machine.phase(), Phase::Finished);
    assert!(machine.is_terminal());
    let events = [machine.done_event().expect("done")];
    let done = done_of(&events);
    let GenerationEvent::Done { status, text, persisted, message_index, swipe_id, calibration, .. } = done else {
        panic!("expected done, got {done:?}");
    };
    assert_eq!(*status, Phase::Finished);
    assert_eq!(text, "Hi");
    assert!(!persisted);
    assert_eq!((*message_index, *swipe_id), (None, None));
    assert!(calibration.is_none());
    let result = machine.result().expect("result after finish");
    assert_eq!(result.finish_reason.as_deref(), Some("stop"));
    assert_eq!((result.api.as_str(), result.model.as_str()), ("custom", "gpt"));
    machine.record_persistence(Some(PersistedMessage { index: 3, swipe_id: 0, text: "Hi".into() }));
    machine.record_calibration(CalibrationReport { applied: 1.0, updated: 1.2, samples: 1 });
    let GenerationEvent::Done { message_index, swipe_id, persisted, message_text, calibration, .. } = machine.done_event().unwrap() else {
        panic!("done");
    };
    assert_eq!((message_index, swipe_id, persisted), (Some(3), Some(0), true));
    assert_eq!(message_text.as_deref(), Some("Hi"));
    assert_eq!(calibration.unwrap(), CalibrationReport { applied: 1.0, updated: 1.2, samples: 1 });
    assert!(machine.finish(started()).is_empty(), "terminal phases emit nothing more");
}

#[test]
fn an_error_mid_stream_fails_and_keeps_no_done() {
    let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
    machine.apply(text("part"));
    let events = machine.fail("upstream_failure", "connection reset");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind(), "error");
    assert_eq!(machine.phase(), Phase::Failed);
    assert_eq!(machine.error(), Some(&GenerationError { code: "upstream_failure".into(), message: "connection reset".into() }));
    assert!(machine.apply(text("more")).is_empty(), "nothing after a failure");
    assert!(machine.finish(started()).is_empty(), "a failed generation has no done");
    assert!(machine.done_event().is_none());
    assert!(machine.result().is_none(), "a failed generation has no result to persist");
    assert_eq!(machine.text(), "part", "the partial text stays readable for the status");
    assert_eq!(machine.snapshot().phase, Phase::Failed);
}

#[test]
fn abort_keeps_the_text_and_finishes_as_aborted() {
    let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
    machine.apply(text("kept"));
    assert!(machine.abort());
    assert_eq!(machine.phase(), Phase::Aborted);
    assert!(machine.is_aborted());
    assert!(machine.apply(text("late")).is_empty(), "chunks after the stop are ignored");
    assert!(machine.finish(started()).is_empty());
    let events = [machine.done_event().unwrap()];
    let GenerationEvent::Done { status, text, .. } = done_of(&events) else {
        panic!("done");
    };
    assert_eq!(*status, Phase::Aborted);
    assert_eq!(text, "kept");
    assert_eq!(machine.result().expect("aborted keeps the result").text, "kept");
    assert!(!machine.abort(), "a terminal machine cannot be aborted again");
}

#[test]
fn a_stopping_string_cuts_the_text_and_ends_the_collection() {
    let mut machine = streaming(
        "g1",
        Operation::Normal,
        MachineOptions { stop_strings: StoppingStrings::new(["<END>"]), collect_reasoning: false, ..Default::default() },
    );
    machine.apply(text("One two"));
    machine.apply(text(" three<END> four"));
    assert_eq!(machine.text(), "One two three");
    assert!(machine.is_stopped());
    machine.apply(text(" five"));
    assert_eq!(machine.text(), "One two three", "nothing after the stop");
    assert_eq!(machine.display_text(), "One two three");
}

#[test]
fn a_trailing_fragment_of_a_stopping_string_is_hidden_until_it_completes() {
    let mut machine = streaming(
        "g1",
        Operation::Normal,
        MachineOptions { stop_strings: StoppingStrings::new(["<END>"]), collect_reasoning: false, ..Default::default() },
    );
    machine.apply(text("Hi <EN"));
    assert_eq!(machine.text(), "Hi <EN");
    assert_eq!(machine.display_text(), "Hi ");
    machine.apply(text("D>"));
    assert_eq!(machine.text(), "Hi ");
}

#[test]
fn reasoning_is_collected_only_when_asked() {
    let mut machine = streaming("g1", Operation::Normal, MachineOptions { collect_reasoning: true, ..Default::default() });
    let events = machine.apply(StreamItem::Reasoning("thinking".into()));
    assert_eq!(events[0].kind(), "delta");
    let GenerationEvent::Delta { text, reasoning } = &events[0] else { panic!("delta") };
    assert!(text.is_empty());
    assert_eq!(reasoning, "thinking");
    assert_eq!(machine.reasoning(), "thinking");

    let mut quiet = streaming("g2", Operation::Normal, MachineOptions::default());
    assert!(quiet.apply(StreamItem::Reasoning("thinking".into())).is_empty());
    assert_eq!(quiet.reasoning(), "");
}

#[test]
fn tool_calls_accumulate_by_index_and_come_out_complete() {
    let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
    machine.apply(StreamItem::ToolCallStart { index: 0, id: Some("call_1".into()), name: Some("roll".into()) });
    machine.apply(StreamItem::ToolCallArguments { index: 0, fragment: "{\"sides\":".into() });
    machine.apply(text("I roll."));
    machine.apply(StreamItem::ToolCallArguments { index: 0, fragment: "20}".into() });
    machine.apply(StreamItem::ToolCallStart { index: 1, id: Some("call_2".into()), name: Some("flip".into()) });
    let events = machine.finish(started());
    assert_eq!(events.len(), 2, "one tool_call per call");
    assert!(matches!(&events[0], GenerationEvent::ToolCall { call } if call.arguments == "{\"sides\":20}" && call.id.as_deref() == Some("call_1")));
    assert!(matches!(&events[1], GenerationEvent::ToolCall { call } if call.index == 1 && call.arguments.is_empty()));
    let GenerationEvent::Done { tool_calls, .. } = machine.done_event().unwrap() else { panic!("done") };
    assert_eq!(tool_calls.len(), 2);
}

#[test]
fn usage_merges_the_parts_the_api_reports_in_pieces() {
    let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
    let events = machine.apply(StreamItem::Usage(TokenUsage { prompt_tokens: 120, ..Default::default() }));
    assert_eq!(events.len(), 1, "the first report is an event");
    let events = machine.apply(StreamItem::Usage(TokenUsage { prompt_tokens: 120, completion_tokens: 30, cached_tokens: Some(64) }));
    assert_eq!(events.len(), 1, "the completion count arriving is an event");
    assert_eq!(machine.usage(), Some(TokenUsage { prompt_tokens: 120, completion_tokens: 30, cached_tokens: Some(64) }));
    assert!(machine.apply(StreamItem::Usage(TokenUsage { prompt_tokens: 120, completion_tokens: 30, cached_tokens: Some(64) })).is_empty(), "a repeat is not");
    assert_eq!(TokenUsage { prompt_tokens: 2, completion_tokens: 3, cached_tokens: None }.total(), 5);
}

#[test]
fn items_before_begin_are_ignored_and_a_recorded_error_keeps_the_phase() {
    let mut machine = GenerationMachine::new("g1", Operation::Normal, MachineOptions::default(), started());
    assert!(machine.apply(text("early")).is_empty());
    machine.begin();
    machine.apply(text("x"));
    machine.finish(started());
    machine.record_error("internal", "could not save");
    assert_eq!(machine.phase(), Phase::Finished, "the generation itself did end");
    assert_eq!(machine.snapshot().error.unwrap().code, "internal");
}

#[test]
fn starting_the_next_round_accumulates_usage_and_clears_the_round() {
    let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
    machine.apply(text("first"));
    machine.apply(StreamItem::ToolCallStart { index: 0, id: Some("call_1".into()), name: Some("roll".into()) });
    machine.apply(StreamItem::Usage(TokenUsage { prompt_tokens: 100, completion_tokens: 10, cached_tokens: None }));
    machine.start_next_round();
    assert_eq!(machine.usage(), Some(TokenUsage { prompt_tokens: 100, completion_tokens: 10, cached_tokens: None }));
    assert_eq!(machine.text(), "");
    assert!(machine.tool_calls().is_empty());

    machine.apply(text("second"));
    machine.apply(StreamItem::Usage(TokenUsage { prompt_tokens: 150, completion_tokens: 5, cached_tokens: Some(20) }));
    assert_eq!(machine.text(), "second");
    assert_eq!(
        machine.usage(),
        Some(TokenUsage { prompt_tokens: 250, completion_tokens: 15, cached_tokens: Some(20) })
    );
    machine.finish(started());
    assert_eq!(
        machine.result().expect("result").usage,
        Some(TokenUsage { prompt_tokens: 250, completion_tokens: 15, cached_tokens: Some(20) })
    );
}

#[test]
fn tool_loop_events_carry_their_wire_names_and_card_kind() {
    let request = GenerationEvent::ToolCallRequest {
        call_id: "call_1".into(),
        name: "roll_dice".into(),
        arguments: "{\"sides\":20}".into(),
        delegated: true,
    };
    assert_eq!(request.event_name(), "tool_call_request");
    assert_eq!(request.kind(), "tool_call_request");
    assert_eq!(
        serde_json::to_value(&request).unwrap(),
        json!({
            "type": "tool_call_request",
            "call_id": "call_1",
            "name": "roll_dice",
            "arguments": "{\"sides\":20}",
            "delegated": true
        })
    );

    let without_card = GenerationEvent::ToolResult {
        call_id: "call_1".into(),
        name: "roll_dice".into(),
        ok: false,
        content: "timed out".into(),
        data: Value::Null,
        card_kind: None,
    };
    assert_eq!(without_card.event_name(), "tool_result");
    assert_eq!(
        serde_json::to_value(&without_card).unwrap(),
        json!({
            "type": "tool_result",
            "call_id": "call_1",
            "name": "roll_dice",
            "ok": false,
            "content": "timed out",
            "data": null
        })
    );
    let with_card = GenerationEvent::ToolResult {
        call_id: "call_1".into(),
        name: "roll_dice".into(),
        ok: true,
        content: "15".into(),
        data: json!({ "total": 15 }),
        card_kind: Some("dice".into()),
    };
    assert_eq!(serde_json::to_value(&with_card).unwrap()["card_kind"], "dice");
}

#[test]
fn the_wire_shapes_are_snake_case_with_a_type_tag() {
    let events = [
        GenerationEvent::Started { generation_id: "g".into(), operation: Operation::Swipe },
        GenerationEvent::Delta { text: "a".into(), reasoning: String::new() },
        GenerationEvent::Html { html: "<p>a</p>".into(), text: "a".into(), is_final: false },
        GenerationEvent::ToolCall { call: ToolCall { index: 0, id: Some("c".into()), name: None, arguments: "{}".into() } },
        GenerationEvent::Usage { usage: TokenUsage { prompt_tokens: 1, completion_tokens: 2, cached_tokens: None } },
        GenerationEvent::Error { code: "internal".into(), message: "x".into() },
    ];
    let values: Vec<serde_json::Value> = events.iter().map(serde_json::to_value).map(Result::unwrap).collect();
    assert_eq!(values[0], json!({ "type": "started", "generation_id": "g", "operation": "swipe" }));
    assert_eq!(values[1], json!({ "type": "delta", "text": "a" }));
    assert_eq!(values[2], json!({ "type": "html", "html": "<p>a</p>", "text": "a", "is_final": false }));
    assert_eq!(values[3], json!({ "type": "tool_call", "index": 0, "id": "c", "arguments": "{}" }));
    assert_eq!(values[4], json!({ "type": "usage", "prompt_tokens": 1, "completion_tokens": 2 }));
    assert_eq!(values[5], json!({ "type": "error", "code": "internal", "message": "x" }));
    assert_eq!(Phase::Aborted.as_str(), "aborted");
    assert_eq!(Operation::parse("SWIPE"), Some(Operation::Swipe));
    assert_eq!(Operation::parse(""), Some(Operation::Normal));
    assert_eq!(Operation::parse("nope"), None);
    assert_eq!(Operation::parse("quiet"), Some(Operation::Quiet));
    assert!(!Operation::Impersonate.persists() && Operation::Regenerate.persists());
    assert!(!Operation::Quiet.persists(), "quiet generations never write to the chat");
    assert_eq!(Operation::Regenerate.generation_type(), GenerationType::Normal);
    assert_eq!(Operation::Quiet.generation_type(), GenerationType::Normal);
}

#[test]
fn the_throttle_renders_once_per_interval_and_the_cache_reuses_unchanged_text() {
    let mut throttle = HtmlThrottle::new(std::time::Duration::from_millis(200));
    let t0 = Instant::now();
    assert!(throttle.due(t0), "the first render is always due");
    throttle.rendered(t0);
    assert!(!throttle.due(t0 + std::time::Duration::from_millis(100)));
    assert!(throttle.due(t0 + std::time::Duration::from_millis(200)));

    let mut cache = RenderCache::default();
    assert_eq!(cache.get("a"), None);
    cache.put("a", "<p>a</p>".into());
    assert_eq!(cache.get("a"), Some("<p>a</p>"));
    assert_eq!(cache.get("ab"), None, "streamed text grows, so a prefix is not a hit");
    cache.put("ab", "<p>ab</p>".into());
    assert_eq!(cache.get("ab"), Some("<p>ab</p>"));
}

#[test]
fn the_result_carries_the_legacy_timestamps() {
    let mut machine = streaming("g1", Operation::Normal, MachineOptions::default());
    machine.apply(text("x"));
    machine.finish(started());
    let result = machine.result().expect("result after finish");
    assert_eq!(result.gen_started(), "2026-01-01T00:00:00.000Z");
    assert_eq!(result.gen_finished(), "2026-01-01T00:00:00.000Z");
    assert!(result.send_date().contains("2026"), "{}", result.send_date());
}
