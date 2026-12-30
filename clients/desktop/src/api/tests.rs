use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;

use serde_json::{json, Value};

use crate::sse::SseMessage;

use super::*;

    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;

    use serde_json::json;

    use super::*;

    #[test]
    fn connection_normalizes_the_base_and_builds_basic_auth() {
        let anonymous = Connection {
            base_url: "http://127.0.0.1:8000//".to_string(),
            ..Connection::default()
        };
        assert_eq!(anonymous.base(), "http://127.0.0.1:8000");
        assert_eq!(anonymous.authorization(), None);

        let named = Connection {
            base_url: "http://h:1".to_string(),
            username: "u".to_string(),
            password: "p:w".to_string(),
            ..Connection::default()
        };
        assert_eq!(named.authorization().as_deref(), Some("Basic dTpwOnc="));
    }

    #[test]
    fn the_port_of_the_base_url_is_read_when_it_names_one() {
        let with = |base_url: &str| Connection {
            base_url: base_url.to_string(),
            ..Connection::default()
        };
        assert_eq!(with("http://127.0.0.1:8000").port(), Some(8000));
        assert_eq!(with("https://[::1]:8443/").port(), Some(8443));
        assert_eq!(with("http://localhost").port(), None);
        assert_eq!(with("http://host").port(), None);
        assert_eq!(with("").port(), None);
        assert_eq!(Connection::local().port(), Some(8000));
    }
    #[test]
    fn path_segments_are_percent_encoded() {
        assert_eq!(enc("Alice (v2).jsonl"), "Alice%20%28v2%29.jsonl");
        assert_eq!(enc("角色"), "%E8%A7%92%E8%89%B2");
    }

    #[test]
    fn the_error_contract_is_kept_and_other_bodies_stay_text() {
        let error = ApiError::from_body(
            409,
            r#"{"error":{"code":"conflict","message":"A generation is already running"}}"#,
        );
        assert_eq!(
            error,
            ApiError {
                status: Some(409),
                code: "conflict".to_string(),
                message: "A generation is already running".to_string(),
                details: None,
            }
        );
        assert_eq!(ApiError::from_body(502, "<html>").code, "http");
    }

    #[test]
    fn frames_read_their_fields_and_end_the_stream() {
        let delta = StreamFrame::parse(r#"{"type":"delta","reasoning":"嗯"}"#).unwrap();
        assert_eq!(
            delta,
            StreamFrame::Delta {
                text: String::new(),
                reasoning: "嗯".to_string()
            }
        );
        let done = StreamFrame::parse(
            r#"{"type":"done","status":"finished","text":"hi","message_index":4,"persisted":true}"#,
        )
        .unwrap();
        assert_eq!(
            done,
            StreamFrame::Done {
                text: "hi".to_string(),
                message_index: Some(4)
            }
        );
        assert!(done.is_terminal());
        assert!(StreamFrame::parse(r#"{"type":"usage"}"#).is_none());
        assert!(StreamFrame::parse("not json").is_none());
    }

    #[test]
    fn tool_frames_read_their_fields_and_are_not_terminal() {
        let request = StreamFrame::parse(
            r#"{"type":"tool_call_request","call_id":"call_1","name":"roll_dice","arguments":"{\"formula\":\"1d20\"}","delegated":true}"#,
        )
        .unwrap();
        assert_eq!(
            request,
            StreamFrame::ToolCallRequest {
                call_id: "call_1".to_string(),
                name: "roll_dice".to_string(),
                arguments: r#"{"formula":"1d20"}"#.to_string(),
                delegated: true,
            }
        );
        let result = StreamFrame::parse(
            r#"{"type":"tool_result","call_id":"call_1","name":"roll_dice","ok":true,"content":"15","data":{"total":15},"card_kind":"dice"}"#,
        )
        .unwrap();
        assert_eq!(
            result,
            StreamFrame::ToolResult {
                call_id: "call_1".to_string(),
                name: "roll_dice".to_string(),
                ok: true,
                content: "15".to_string(),
                data: serde_json::json!({ "total": 15 }),
                card_kind: Some("dice".to_string()),
            }
        );
        assert!(!request.is_terminal() && !result.is_terminal());
        // `data` and `card_kind` are optional on the wire.
        let bare = StreamFrame::parse(
            r#"{"type":"tool_result","call_id":"c","name":"n","ok":false,"content":"x"}"#,
        )
        .unwrap();
        assert!(matches!(
            bare,
            StreamFrame::ToolResult {
                data: Value::Null,
                card_kind: None,
                ..
            }
        ));
    }

    #[test]
    fn the_stream_delivers_tool_frames_between_the_text() {
        let (address, _) = serve(
            "data: {\"type\":\"delta\",\"text\":\"let me\"}\n\n\
             data: {\"type\":\"tool_call_request\",\"call_id\":\"c1\",\"name\":\"roll_dice\",\"arguments\":\"{}\",\"delegated\":false}\n\n\
             data: {\"type\":\"tool_result\",\"call_id\":\"c1\",\"name\":\"roll_dice\",\"ok\":true,\"content\":\"17\",\"data\":{\"total\":17},\"card_kind\":\"dice\"}\n\n\
             data: {\"type\":\"delta\",\"text\":\"done\"}\n\n\
             data: {\"type\":\"done\",\"text\":\"let me done\",\"message_index\":2}\n\n",
        );
        let connection = Connection {
            base_url: format!("http://{address}"),
            ..Connection::default()
        };
        let mut frames = Vec::new();
        Client::new(&connection)
            .stream("g", &AtomicBool::new(false), |frame| frames.push(frame))
            .unwrap();
        assert_eq!(
            frames,
            vec![
                StreamFrame::Delta {
                    text: "let me".to_string(),
                    reasoning: String::new()
                },
                StreamFrame::ToolCallRequest {
                    call_id: "c1".to_string(),
                    name: "roll_dice".to_string(),
                    arguments: "{}".to_string(),
                    delegated: false
                },
                StreamFrame::ToolResult {
                    call_id: "c1".to_string(),
                    name: "roll_dice".to_string(),
                    ok: true,
                    content: "17".to_string(),
                    data: serde_json::json!({ "total": 17 }),
                    card_kind: Some("dice".to_string())
                },
                StreamFrame::Delta {
                    text: "done".to_string(),
                    reasoning: String::new()
                },
                StreamFrame::Done {
                    text: "let me done".to_string(),
                    message_index: Some(2)
                },
            ]
        );
    }

    #[test]
    fn switch_and_dice_bodies_leave_unset_fields_out() {
        let switch = serde_json::to_value(QuickSwitch {
            model: Some("gpt-5".to_string()),
            reasoning_effort: Some(String::new()),
            show_thoughts: Some(true),
            ..QuickSwitch::default()
        })
        .unwrap();
        assert_eq!(
            switch,
            serde_json::json!({ "model": "gpt-5", "reasoning_effort": "", "show_thoughts": true })
        );
        let roll = serde_json::to_value(DiceRoll {
            formula: "2d20kh1".to_string(),
            ..DiceRoll::default()
        })
        .unwrap();
        assert_eq!(roll, serde_json::json!({ "formula": "2d20kh1" }));
    }

    #[test]
    fn connections_find_the_active_profile_and_dice_results_read_their_terms() {
        let connections: Connections = serde_json::from_value(serde_json::json!({
            "active_profile_id": "p2",
            "active": { "source": "custom", "format": "openai_compat", "url": "https://x", "reverse_proxy": "",
                        "model": "m", "secret_id": null, "preset": "default", "reasoning_effort": null, "show_thoughts": true },
            "secrets": [],
            "profiles": [
                { "id": "p1", "name": "A", "format": "openai_compat", "url": "u", "model": "a", "models_cache": [] },
                { "id": "p2", "name": "B", "format": "claude_messages", "url": "u", "model": "m", "models_cache": ["m", "n"] }
            ]
        }))
        .unwrap();
        assert_eq!(
            connections
                .active_profile()
                .map(|profile| profile.models_cache.as_slice()),
            Some(&["m".to_string(), "n".to_string()][..])
        );
        assert!(Connections::default().active_profile().is_none());

        let rolled: Rolled = serde_json::from_value(serde_json::json!({
            "result": {
                "formula": "2d20kh1", "normalized": "2d20kh1", "label": "感知", "secret": false, "total": 18,
                "terms": [{ "kind": "dice", "expression": "2d20kh1", "negative": false, "rolls": [18, 4], "kept_indices": [0], "subtotal": 18 }],
                "is_critical_success": false, "is_critical_failure": false, "dc": 15, "target_under": null,
                "success": true, "tier": null, "summary": "感知 18"
            },
            "widget_event": { "id": "evt-1", "source": "dice", "event": "dice_rolled", "summary": "感知 18", "consumed": false }
        }))
        .unwrap();
        assert_eq!(rolled.result.total, 18);
        assert_eq!(rolled.result.terms[0].kept_indices, [0]);
        assert_eq!(rolled.result.success, Some(true));
        assert_eq!(
            rolled
                .widget_event
                .as_ref()
                .map(|event| event.event.as_str()),
            Some("dice_rolled")
        );
    }

    #[test]
    fn interactive_state_reads_its_history_queue_and_reaction_mode() {
        let state: InteractiveState = serde_json::from_value(serde_json::json!({
            "state": { "hp": 10, "gold": 30 },
            "version": 3,
            "reaction_mode": "auto",
            "history": [
                { "version": 3, "reason": "dice", "source": "pi_tool", "timestamp": "t", "state": { "hp": 12 } },
                { "version": 2, "reason": "start", "source": "api", "timestamp": "t", "state": { "hp": 12, "gold": 0 } }
            ],
            "widget_events": [
                { "id": "e1", "source": "dice", "event": "dice_rolled", "summary": "18", "consumed": true },
                { "id": "e2", "source": "dice", "event": "dice_rolled", "summary": "4", "consumed": false }
            ]
        }))
        .unwrap();
        assert_eq!(state.version, 3);
        assert_eq!(state.reaction_mode, ReactionMode::Auto);
        assert_eq!(
            state
                .pending()
                .map(|event| event.id.as_str())
                .collect::<Vec<_>>(),
            ["e2"]
        );
        assert_eq!(state.history[0].state["hp"], 12);
        let empty: InteractiveState = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(empty.reaction_mode, ReactionMode::Queue);
        assert_eq!(
            serde_json::to_value(ReactionMode::Silent).unwrap(),
            serde_json::json!("silent")
        );
        // Stored tool runs live in `extra.tool_runs` in the stream's shape.
        let extra: MessageExtra = serde_json::from_value(serde_json::json!({
            "tool_runs": [{ "call_id": "c", "name": "update_state", "arguments": "{}", "ok": true, "content": "", "data": null, "card_kind": "state" }]
        }))
        .unwrap();
        assert_eq!(extra.tool_runs[0].card_kind.as_deref(), Some("state"));
        assert_eq!(ToolRun::default().ok, None);
    }

    /// What the test server answers `/dice/roll`, `/assistant/ensure` and
    /// `/generation/start` with; everything else gets the caller's `reply`.
    const DICE: &str = r#"{"result":{"formula":"1d20","normalized":"1d20","label":null,"secret":false,"total":20,"terms":[],"is_critical_success":true,"is_critical_failure":false,"dc":null,"target_under":null,"success":null,"tier":null,"summary":"20"}}"#;
    const ASSISTANT: &str = r#"{"character":{"name":"助手","avatar":"__assistant__.png","description":"","system_prompt":"p","tags":[]},"chat":"topic.jsonl","system_prompt":"p"}"#;
    const STARTED: &str = r#"{"generation_id":"g-1","estimated_prompt_tokens":0}"#;

    /// One-shot HTTP server answering every request with `reply`, except the
    /// paths above; each request's head and body are recorded.
    fn answer(reply: &'static str) -> (String, mpsc::Receiver<(String, String)>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok((mut socket, _)) = listener.accept() {
                let mut request = Vec::new();
                let mut chunk = [0u8; 4096];
                // Head first, then exactly as many body bytes as it announces.
                let (head, body) = loop {
                    if let Some(at) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                        let len = String::from_utf8_lossy(&request[..at])
                            .lines()
                            .find_map(|line| line.trim().strip_prefix("content-length:"))
                            .and_then(|len| len.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if request.len() >= at + 4 + len {
                            break (
                                String::from_utf8_lossy(&request[..at]).to_lowercase(),
                                String::from_utf8_lossy(&request[at + 4..]).to_string(),
                            );
                        }
                    }
                    let Ok(read) = socket.read(&mut chunk) else {
                        break (String::new(), String::new());
                    };
                    assert!(read > 0);
                    request.extend_from_slice(&chunk[..read]);
                };
                let _ = tx.send((head.clone(), body));
                let reply = if head.contains("/dice/roll") {
                    DICE
                } else if head.contains("/assistant/ensure") {
                    ASSISTANT
                } else if head.contains("/generation/start") {
                    STARTED
                } else {
                    reply
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                let _ = socket.write_all(response.as_bytes());
            }
        });
        (address, rx)
    }

    fn client(address: &str) -> Client {
        Client::new(&Connection {
            base_url: format!("http://{address}"),
            ..Connection::default()
        })
    }

    #[test]
    fn wave_requests_carry_their_method_path_and_body() {
        let (address, requests) = answer(r#"{"consumed":[],"remaining_pending":0}"#);
        let client = client(&address);
        let state = serde_json::json!({ "hp": 10 });
        client
            .quick_switch(&QuickSwitch {
                profile_id: Some("p1".to_string()),
                ..Default::default()
            })
            .unwrap();
        client.ensure_assistant(true).unwrap();
        client
            .roll_dice(&DiceRoll {
                formula: "1d20".to_string(),
                dc: Some(15),
                character: Some("Alice".to_string()),
                chat: Some("c.jsonl".to_string()),
                record_event: Some(true),
                ..Default::default()
            })
            .unwrap();
        client
            .patch_interactive_state("Alice", "c.jsonl", Some(&state), Some(ReactionMode::Auto))
            .unwrap();
        client
            .rollback_interactive_state("Alice", "c.jsonl", 2)
            .unwrap();
        client
            .consume_widget_events("Alice", "c.jsonl", None)
            .unwrap();
        client.interactive_state("Alice", "c.jsonl").unwrap();
        client
            .start("Alice", "c.jsonl", "normal", None, Some(true))
            .unwrap();
        drop(client);
        let mut seen: Vec<(String, Value)> = Vec::new();
        while let Ok((head, body)) = requests.try_recv() {
            // `METHOD /path HTTP/1.1` (the head is recorded lower-cased), and
            // the body parsed, so key order does not matter.
            let mut words = head.split_whitespace();
            let request = format!(
                "{} {}",
                words.next().unwrap_or_default().to_uppercase(),
                words.next().unwrap_or_default()
            );
            let body = serde_json::from_str::<Value>(&body).unwrap_or(Value::Null);
            seen.push((request, body));
        }
        let expected = |request: &str, body: Value| (request.to_string(), body);
        assert_eq!(
            seen,
            vec![
                expected(
                    "POST /api/v1/connections/quick-switch",
                    json!({ "profile_id": "p1" })
                ),
                expected(
                    "POST /api/v1/assistant/ensure",
                    json!({ "create_chat": true })
                ),
                expected(
                    "POST /api/v1/dice/roll",
                    json!({ "formula": "1d20", "dc": 15, "character": "Alice", "chat": "c.jsonl", "record_event": true })
                ),
                expected(
                    "PATCH /api/v1/interactive/state",
                    json!({ "character": "Alice", "chat": "c.jsonl", "patch": { "hp": 10 }, "reaction_mode": "auto", "source": "desktop" })
                ),
                expected(
                    "POST /api/v1/interactive/state/rollback",
                    json!({ "character": "Alice", "chat": "c.jsonl", "target_version": 2 })
                ),
                expected(
                    "POST /api/v1/interactive/events/consume",
                    json!({ "character": "Alice", "chat": "c.jsonl", "event_ids": null })
                ),
                expected(
                    "GET /api/v1/interactive/state?character=alice&chat=c.jsonl",
                    Value::Null
                ),
                expected(
                    "POST /api/v1/generation/start",
                    json!({ "character": "Alice", "chat": "c.jsonl", "operation": "normal", "text": null, "enable_tools": true })
                ),
            ]
        );
    }

    #[test]
    fn dice_and_assistant_answers_are_read_from_the_wire() {
        let (address, _) = answer(
            r#"{"result":{"formula":"1d20","normalized":"1d20","label":null,"secret":false,"total":20,"terms":[],"is_critical_success":true,"is_critical_failure":false,"dc":null,"target_under":null,"success":null,"tier":null,"summary":"20"}}"#,
        );
        let rolled = client(&address)
            .roll_dice(&DiceRoll {
                formula: "1d20".to_string(),
                ..DiceRoll::default()
            })
            .unwrap();
        assert!(rolled.result.is_critical_success);
        assert_eq!(rolled.widget_event, None);
        let (address, _) = answer(
            r#"{"character":{"name":"助手","avatar":"__assistant__.png","description":"","system_prompt":"p","tags":[]},"chat":"topic.jsonl","system_prompt":"p"}"#,
        );
        let assistant = client(&address).ensure_assistant(true).unwrap();
        assert_eq!(
            (assistant.character.name.as_str(), assistant.chat.as_deref()),
            ("助手", Some("topic.jsonl"))
        );
    }
    #[test]
    fn quick_switch_reads_the_new_overview() {
        let (address, _) = answer(
            r#"{"active_profile_id":"p1","active":{"source":"custom","format":"openai_compat","url":"","reverse_proxy":"","model":"m","secret_id":null,"preset":"default","reasoning_effort":"low","show_thoughts":true},"profiles":[],"secrets":[]}"#,
        );
        let switched = client(&address)
            .quick_switch(&QuickSwitch::default())
            .unwrap();
        assert_eq!(switched.active.reasoning_effort.as_deref(), Some("low"));
        assert_eq!(switched.active.show_thoughts, Some(true));
    }

    /// Answers one request with the recorded headers and a canned SSE body.
    fn serve(body: &'static str) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let read = socket.read(&mut chunk).unwrap();
                assert!(read > 0);
                request.extend_from_slice(&chunk[..read]);
            }
            let _ = tx.send(String::from_utf8(request).unwrap());
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).unwrap();
        });
        (address, rx)
    }

    #[test]
    fn the_stream_sends_the_csrf_header_and_delivers_frames_in_order() {
        let (address, request) = serve(
            "data: {\"type\":\"started\"}\n\n\
             data: {\"type\":\"delta\",\"text\":\"a\"}\n\n\
             data: {\"type\":\"delta\",\"text\":\"b\"}\n\n\
             data: {\"type\":\"done\",\"text\":\"ab\",\"message_index\":1}\n\n",
        );
        let connection = Connection {
            base_url: format!("http://{address}"),
            username: "u".to_string(),
            password: "p".to_string(),
            ..Connection::default()
        };
        let mut frames = Vec::new();
        Client::new(&connection)
            .stream("gen-1", &AtomicBool::new(false), |frame| frames.push(frame))
            .unwrap();
        assert_eq!(
            frames,
            vec![
                StreamFrame::Started,
                StreamFrame::Delta {
                    text: "a".to_string(),
                    reasoning: String::new()
                },
                StreamFrame::Delta {
                    text: "b".to_string(),
                    reasoning: String::new()
                },
                StreamFrame::Done {
                    text: "ab".to_string(),
                    message_index: Some(1)
                },
            ]
        );
        let request = request.recv().unwrap().to_lowercase();
        assert!(request.starts_with("get /api/v1/stream/gen-1 "));
        assert!(request.contains("x-tt-invoke: 1"));
        assert!(
            request.contains("authorization: basic dtpw"),
            "request headers: {request}"
        );
    }

    #[test]
    fn a_cancelled_stream_stops_before_the_first_frame() {
        let (address, _request) = serve("data: {\"type\":\"delta\",\"text\":\"late\"}\n\n");
        let connection = Connection {
            base_url: format!("http://{address}"),
            ..Connection::default()
        };
        let mut frames = 0;
        Client::new(&connection)
            .stream("x", &AtomicBool::new(true), |_| frames += 1)
            .unwrap();
        assert_eq!(frames, 0);
    }

    #[test]
    fn retry_scheduled_frames_are_parsed_and_are_not_terminal() {
        let frame = StreamFrame::parse(
            r#"{"type":"retry_scheduled","attempt":2,"max_retries":3,"delay_ms":1500,"reason":"输出为空","observed_tokens":0}"#,
        )
        .unwrap();
        assert_eq!(
            frame,
            StreamFrame::RetryScheduled {
                attempt: 2,
                max_retries: 3,
                delay_ms: 1500,
                reason: "输出为空".to_string(),
                observed_tokens: Some(0),
            }
        );
        assert!(!frame.is_terminal());
        // Optional observed_tokens may be omitted.
        let bare = StreamFrame::parse(
            r#"{"type":"retry_scheduled","attempt":1,"max_retries":2,"delay_ms":500,"reason":"API 错误"}"#,
        )
        .unwrap();
        assert!(matches!(
            bare,
            StreamFrame::RetryScheduled {
                observed_tokens: None,
                ..
            }
        ));
    }

    #[test]
    fn write_requests_tag_the_client_id_and_get_requests_do_not() {
        let (address, requests) = answer("{}");
        let client = client(&address);
        client.settings().unwrap();
        client.patch_settings(json!({ "x": 1 })).unwrap();
        drop(client);
        let mut seen = Vec::new();
        while let Ok((head, _body)) = requests.try_recv() {
            let line = head.lines().next().unwrap_or_default().to_string();
            seen.push((line, head.contains("x-rt-client-id:")));
        }
        assert_eq!(seen.len(), 2);
        assert!(seen[0].0.starts_with("get /api/v1/settings"));
        assert!(!seen[0].1, "GET must not carry a client id header");
        assert!(seen[1].0.starts_with("patch /api/v1/settings"));
        assert!(seen[1].1, "write request must carry x-rt-client-id");
        assert!(client_id().starts_with("desktop-"));
        assert_eq!(client_id(), client_id());
    }

    #[test]
    fn backups_and_cherry_import_requests_carry_their_method_path_and_body() {
        let (address, requests) = answer(r#"{"backups":[]}"#);
        let client = client(&address);
        let listed = client.backups(Some("Alice"), Some("c.jsonl")).unwrap();
        assert!(listed.backups.is_empty());
        client.create_backup("Alice", "c.jsonl").unwrap();
        client.restore_backup("Alice-c.jsonl.bak", "Alice", "c.jsonl").unwrap();
        client
            .import_cherry_studio(&json!({ "messages": [] }), true)
            .unwrap();
        drop(client);
        let mut seen: Vec<(String, Value)> = Vec::new();
        while let Ok((head, body)) = requests.try_recv() {
            let mut words = head.split_whitespace();
            let request = format!(
                "{} {}",
                words.next().unwrap_or_default().to_uppercase(),
                words.next().unwrap_or_default()
            );
            let body = serde_json::from_str::<Value>(&body).unwrap_or(Value::Null);
            seen.push((request, body));
        }
        assert_eq!(
            seen,
            vec![
                (
                    "GET /api/v1/backups?character=alice&chat=c.jsonl".to_string(),
                    Value::Null
                ),
                (
                    "POST /api/v1/backups/create".to_string(),
                    json!({ "character": "Alice", "chat": "c.jsonl" })
                ),
                (
                    "POST /api/v1/backups/restore".to_string(),
                    json!({ "file_name": "Alice-c.jsonl.bak", "character": "Alice", "chat": "c.jsonl" })
                ),
                (
                    "POST /api/v1/import/cherry-studio".to_string(),
                    json!({ "data": { "messages": [] }, "dry_run": true })
                ),
            ]
        );
    }

    #[test]
    fn global_resource_changed_events_parse_with_aliases() {
        let message = SseMessage {
            event: Some("resource_changed".to_string()),
            data: r#"{"resource":"chat","action":"updated","target":"c.jsonl","origin_client_id":"pc-1","timestamp":"t","revision":4}"#.to_string(),
        };
        let event = GlobalEvent::parse(&message).unwrap();
        assert_eq!(
            event,
            GlobalEvent::ResourceChanged(ResourceChanged {
                resource: "chat".to_string(),
                action: "updated".to_string(),
                target: Some("c.jsonl".to_string()),
                origin_client_id: Some("pc-1".to_string()),
                generation_id: None,
                timestamp: "t".to_string(),
                revision: Some(4),
            })
        );
        // Sibling backend spelling (`client_id`, `id`, `secondary_id`) also reads.
        let aliased = GlobalEvent::parse(&SseMessage {
            event: Some("resource_changed".to_string()),
            data: r#"{"resource":"settings","action":"updated","id":"user","client_id":"phone-2"}"#.to_string(),
        })
        .unwrap();
        assert!(matches!(
            &aliased,
            GlobalEvent::ResourceChanged(ResourceChanged {
                origin_client_id: Some(id),
                target: Some(target),
                ..
            }) if id == "phone-2" && target == "user"
        ));
        assert!(GlobalEvent::parse(&SseMessage { event: None, data: "{}".into() }).is_none());
    }

    #[test]
    fn conflict_details_parse_current_hash_and_latest_messages() {
        let error = ApiError::from_body(
            409,
            r#"{"error":{"code":"conflict","message":"Chat was modified on another device","details":{"current_hash":"h2","latest_metadata":{"chat_id":9},"latest_messages":[{"name":"Alice","mes":"new","is_user":false,"message_id":"m-2"}]}}}"#,
        );
        assert_eq!(error.status, Some(409));
        let conflict = error.conflict().expect("409 details parse");
        assert_eq!(conflict.current_hash, "h2");
        assert_eq!(conflict.latest_metadata["chat_id"], 9);
        assert_eq!(conflict.latest_messages.len(), 1);
        assert_eq!(conflict.latest_messages[0].mes, "new");
        assert_eq!(conflict.latest_messages[0].message_id(), "m-2");
        assert!(
            ApiError::from_body(
                400,
                r#"{"error":{"code":"bad_request","message":"nope"}}"#
            )
            .conflict()
            .is_none()
        );
    }

    #[test]
    fn widget_cards_parse_badges_rows_and_actions() {
        let cards: WidgetCardsResponse = serde_json::from_value(json!({
            "version": 5,
            "pending_event_count": 2,
            "cards": [{
                "id": "stats",
                "kind": "stats",
                "title": "冒险者",
                "subtitle": "第 2 层",
                "version": 5,
                "badges": [{ "label": "HP", "value": "12/15", "tone": "warning" }],
                "rows": [{ "key": "金币", "value": "30", "tone": "accent" }],
                "actions": [{
                    "id": "attack",
                    "label": "攻击",
                    "event_type": "interactive_event",
                    "summary": "挥剑",
                    "payload": { "source": "native_cards", "event": "attack", "summary": "挥剑" },
                    "tone": "danger"
                }]
            }]
        }))
        .unwrap();
        assert_eq!(cards.version, 5);
        assert_eq!(cards.pending_event_count, 2);
        let card = &cards.cards[0];
        assert_eq!(card.subtitle.as_deref(), Some("第 2 层"));
        assert_eq!(card.badges[0].tone, "warning");
        assert_eq!(card.rows[0].tone.as_deref(), Some("accent"));
        assert_eq!(card.actions[0].event_type, "interactive_event");
        assert_eq!(card.actions[0].payload["event"], "attack");
        assert_eq!(card.actions[0].tone.as_deref(), Some("danger"));
    }

    #[test]
    fn checkpoint_request_and_response_round_trip() {
        let request = CheckpointRequest {
            character: "Alice".to_string(),
            chat_file: "story.jsonl".to_string(),
            keep_until_index: 4,
            save_branch: true,
            branch_label: Some("before-boss".to_string()),
        };
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({
                "character": "Alice",
                "chat_file": "story.jsonl",
                "keep_until_index": 4,
                "save_branch": true,
                "branch_label": "before-boss"
            })
        );
        let response: CheckpointResponse = serde_json::from_value(json!({
            "restored": true,
            "character": "Alice",
            "chat_file": "story.jsonl",
            "remaining_messages": 5,
            "chat_hash": "abc",
            "branch_file": "story-branch.jsonl"
        }))
        .unwrap();
        assert!(response.restored);
        assert_eq!(response.remaining_messages, 5);
        assert_eq!(response.branch_file.as_deref(), Some("story-branch.jsonl"));
    }

    #[test]
    fn save_chat_body_carries_base_hash_and_message_ids() {
        let messages = vec![Message {
            name: "Alice".to_string(),
            mes: "hi".to_string(),
            message_id: "m-1".to_string(),
            ..Message::default()
        }];
        let body = save_chat_body(
            &messages,
            Some("hash-1"),
            Some("Bob"),
            Some(&json!({ "chat_id": 3 })),
        );
        assert_eq!(body["base_hash"], "hash-1");
        assert_eq!(body["user_name"], "Bob");
        assert_eq!(body["chat_metadata"]["chat_id"], 3);
        assert_eq!(body["messages"][0]["mes"], "hi");
        assert_eq!(body["messages"][0]["additional"]["message_id"], "m-1");
        let bare = save_chat_body(&messages, None, None, None);
        assert!(bare.get("base_hash").is_none());
    }

    #[test]
    fn prompt_assemble_normalizes_breakdown_max_context() {
        let prompt: PromptAssemble = serde_json::from_value::<PromptAssemble>(json!({
            "messages": [{ "role": "system", "content": "hello" }],
            "total_tokens": 12,
            "breakdown": { "system": 12, "max_context": 4096, "total": 12 },
            "preset_entries": [{
                "identifier": "main", "name": "Main", "role": "system",
                "enabled": true, "activated": true, "skip_reason": null,
                "injection_position": 0, "injection_depth": 0,
                "token_count": 12, "content_preview": "hello"
            }],
            "world_info_entries": [],
            "macro_effects": [],
            "regex_effects": [],
            "wire_payload_preview": { "model": "m" }
        }))
        .unwrap()
        .normalized();
        assert_eq!(prompt.max_context, 4096);
        assert_eq!(prompt.total_tokens, 12);
        assert_eq!(prompt.messages[0].role, "system");
        assert_eq!(prompt.preset_entries[0].identifier, "main");
        assert_eq!(prompt.wire_payload_preview["model"], "m");
    }

    #[test]
    fn save_chat_sends_put_with_base_hash() {
        let (address, requests) =
            answer(r#"{"saved":true,"file_name":"c.jsonl","chat_hash":"h2"}"#);
        let client = client(&address);
        let saved = client
            .save_chat(
                "Alice",
                "c.jsonl",
                &[Message {
                    name: "Alice".to_string(),
                    mes: "hi".to_string(),
                    ..Message::default()
                }],
                Some("h1"),
                Some("Bob"),
                None,
            )
            .unwrap();
        assert!(saved.saved);
        assert_eq!(saved.chat_hash, "h2");
        drop(client);
        let (head, body) = requests.try_recv().unwrap();
        assert!(head.starts_with("put /api/v1/chats/alice/c.jsonl "));
        let body: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(body["base_hash"], "h1");
        assert_eq!(body["messages"][0]["mes"], "hi");
    }

    #[test]
    fn events_stream_sends_since_revision_and_last_event_id_and_parses_resync() {
        let (address, request) = serve(
            "event: resync\ndata: {\"reason\":\"history_gap\",\"current_revision\":12}\n\n",
        );
        let client = client(&address);
        let mut events = Vec::new();
        client
            .stream_events(
                Some(7),
                &AtomicBool::new(false),
                |event| events.push(event),
                || {},
            )
            .unwrap();
        assert_eq!(
            events,
            vec![GlobalEvent::Resync {
                current_revision: Some(12)
            }]
        );
        let request = request.recv().unwrap().to_lowercase();
        assert!(
            request.starts_with("get /api/v1/events?since_revision=7 "),
            "request line: {request}"
        );
        assert!(
            request.contains("last-event-id: 7"),
            "request headers: {request}"
        );
    }
