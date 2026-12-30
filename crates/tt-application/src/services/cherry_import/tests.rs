use serde_json::json;

use super::*;

#[test]
fn format_a_backup_uses_indexed_db_blocks_and_local_storage_assistants() {
    let persist = json!({
        "assistants": json!({
            "assistants": [{
                "id": "ast-1",
                "name": "Rust 导师",
                "prompt": "你是 Rust 导师。",
                "topics": [{ "id": "topic-1", "name": "所有权入门" }]
            }]
        })
    });
    let root = json!({
        "indexedDB": {
            "topics": [{
                "id": "topic-1",
                "assistantId": "ast-1",
                "messages": [
                    { "id": "m1", "role": "user", "blocks": ["b1"], "createdAt": "2025-07-22T12:00:00.000Z" },
                    { "id": "m2", "role": "assistant", "blocks": ["b2", "b3", "b4"], "createdAt": 1753185600000_i64, "model": { "id": "claude-3", "name": "Claude 3" } }
                ]
            }],
            "message_blocks": [
                { "id": "b1", "messageId": "m1", "type": "main_text", "content": "什么是所有权？" },
                { "id": "b2", "messageId": "m2", "type": "thinking", "content": "先讲借用规则" },
                { "id": "b3", "messageId": "m2", "type": "main_text", "content": "所有权是 Rust 的内存管理模型。" },
                { "id": "b4", "messageId": "m2", "type": "code", "content": "let s = String::from(\"hi\");" },
                { "id": "b5", "messageId": "m2", "type": "image", "url": "data:image/png;base64,AAAA" }
            ]
        },
        "localStorage": {
            "persist:cherry-studio": persist.to_string()
        }
    });

    let parsed = parse_export(&root).expect("parse v1.x backup");
    assert_eq!(parsed.topics.len(), 1);
    let topic = &parsed.topics[0];
    assert_eq!(topic.topic_id, "topic-1");
    assert_eq!(topic.title, "所有权入门");
    assert_eq!(topic.assistant_name, "Rust 导师");
    assert_eq!(topic.assistant_prompt.as_deref(), Some("你是 Rust 导师。"));
    assert_eq!(topic.messages.len(), 2);
    assert_eq!(topic.messages[0].role, Role::User);
    assert_eq!(topic.messages[0].content, "什么是所有权？");
    assert_eq!(
        topic.messages[0].send_date,
        "2025-07-22T12:00:00.000Z"
    );
    let assistant = &topic.messages[1];
    assert_eq!(assistant.role, Role::Assistant);
    assert_eq!(assistant.reasoning.as_deref(), Some("先讲借用规则"));
    assert_eq!(
        assistant.content,
        "所有权是 Rust 的内存管理模型。\n\nlet s = String::from(\"hi\");"
    );
    assert_eq!(assistant.model.as_deref(), Some("Claude 3"));
    assert_eq!(assistant.attachments.len(), 1);
    assert_eq!(
        assistant.attachments[0].data_url.as_deref(),
        Some("data:image/png;base64,AAAA")
    );
}

#[test]
fn format_b_and_single_exports_parse() {
    let root = json!({
        "topics": [{
            "id": "t1",
            "name": "旧版话题",
            "assistantName": "助手小美",
            "messages": [
                { "role": "system", "content": "系统提示" },
                { "role": "user", "content": "你好", "createdAt": "2024-01-02T03:04:05Z" },
                { "role": "assistant", "content": "您好", "reasoning_content": "思考", "model": "gpt-4o" },
                { "role": "assistant", "content": "   " }
            ]
        }]
    });
    let parsed = parse_export(&root).expect("parse v0.x");
    let topic = &parsed.topics[0];
    assert_eq!(topic.title, "旧版话题");
    assert_eq!(topic.assistant_name, "助手小美");
    assert_eq!(topic.system_prompt.as_deref(), Some("系统提示"));
    assert_eq!(topic.messages.len(), 2);
    assert_eq!(topic.messages[1].reasoning.as_deref(), Some("思考"));
    assert_eq!(topic.messages[1].model.as_deref(), Some("gpt-4o"));

    let single = json!({
        "title": "单聊导出",
        "system_prompt": "单聊系统",
        "messages": [
            { "role": "user", "content": "ping" },
            { "role": "assistant", "content": "pong" }
        ]
    });
    let parsed = parse_export(&single).expect("parse single conversation");
    assert_eq!(parsed.topics[0].title, "单聊导出");
    assert_eq!(parsed.topics[0].messages.len(), 2);
    assert_eq!(parsed.topics[0].system_prompt.as_deref(), Some("单聊系统"));
}

#[test]
fn markdown_wrapper_extracts_turns_and_reasoning() {
    let root = json!({
        "format": "markdown",
        "title": "Markdown 对话",
        "content": "# 导出\n## 🧑‍💻 User\n你好\n## 🤖 Assistant\n<think>先想一想</think>\n你好呀！\n"
    });
    let parsed = parse_export(&root).expect("parse markdown");
    let topic = &parsed.topics[0];
    assert_eq!(topic.title, "Markdown 对话");
    assert_eq!(topic.messages.len(), 2);
    assert_eq!(topic.messages[0].content, "你好");
    assert_eq!(topic.messages[1].content, "你好呀！");
    assert_eq!(topic.messages[1].reasoning.as_deref(), Some("先想一想"));
}

#[test]
fn invalid_shapes_are_rejected() {
    assert!(parse_export(&json!("not an object")).is_err());
    assert!(parse_export(&json!({ "hello": "world" })).is_err());
    assert!(parse_export(&json!({ "indexedDB": 12 })).is_err());
}
