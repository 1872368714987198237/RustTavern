use serde_json::{Value, json};

use super::{build, strip_internal_fields};

#[test]
fn strip_internal_fields_removes_internal_selectors() {
    let mut payload = json!({
        "secret_id": "profile-secret",
        "moonshot_endpoint": "cn",
        "model": "gpt-4.1-mini"
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    strip_internal_fields(&mut payload);

    assert!(payload.get("secret_id").is_none());
    assert!(payload.get("moonshot_endpoint").is_none());
    assert_eq!(
        payload.get("model").and_then(Value::as_str),
        Some("gpt-4.1-mini")
    );
}

#[test]
fn custom_payload_does_not_forward_reasoning_effort_for_non_openai_models() {
    let payload = json!({
        "chat_completion_source": "custom",
        "model": "claude-opus-4-5",
        "messages": [{"role": "user", "content": "hello"}],
        "reasoning_effort": "high",
        "verbosity": "high"
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (endpoint, upstream) = build(payload).expect("build should succeed");
    assert_eq!(endpoint, "/chat/completions");

    let body = upstream.as_object().expect("payload must be object");
    assert!(body.get("reasoning_effort").is_none());
    assert!(body.get("verbosity").is_none());
}

#[test]
fn custom_payload_forwards_reasoning_effort_for_supported_openai_models() {
    let payload = json!({
        "chat_completion_source": "custom",
        "model": "gpt-5-2025-08-07",
        "messages": [{"role": "user", "content": "hello"}],
        "reasoning_effort": "min"
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");
    let body = upstream.as_object().expect("payload must be object");
    assert_eq!(
        body.get("reasoning_effort")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        "none"
    );
}

#[test]
fn custom_payload_orders_openai_extremes() {
    for (requested, expected) in [("xhigh", "high"), ("max", "xhigh")] {
        let payload = json!({
            "chat_completion_source": "custom",
            "model": "gpt-5.2",
            "messages": [{"role": "user", "content": "hello"}],
            "reasoning_effort": requested
        })
        .as_object()
        .cloned()
        .expect("payload must be object");

        let (_endpoint, upstream) = build(payload).expect("build should succeed");
        let body = upstream.as_object().expect("payload must be object");
        assert_eq!(
            body.get("reasoning_effort").and_then(Value::as_str),
            Some(expected)
        );
    }
}

#[test]
fn custom_payload_omits_auto_reasoning_effort_for_supported_openai_models() {
    let payload = json!({
        "chat_completion_source": "custom",
        "model": "gpt-5-2025-08-07",
        "messages": [{"role": "user", "content": "hello"}],
        "reasoning_effort": "auto"
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");
    let body = upstream.as_object().expect("payload must be object");
    assert!(body.get("reasoning_effort").is_none());
}

#[test]
fn custom_payload_forwards_verbosity_only_for_gpt5_models() {
    let payload = json!({
        "chat_completion_source": "custom",
        "model": "gpt-5-mini",
        "messages": [{"role": "user", "content": "hello"}],
        "verbosity": "low"
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");
    let body = upstream.as_object().expect("payload must be object");
    assert_eq!(
        body.get("verbosity")
            .and_then(Value::as_str)
            .unwrap_or_default(),
        "low"
    );
}

#[test]
fn non_custom_sources_do_not_forward_reasoning_effort_or_verbosity() {
    let payload = json!({
        "chat_completion_source": "openrouter",
        "model": "gpt-5",
        "messages": [{"role": "user", "content": "hello"}],
        "reasoning_effort": "high",
        "verbosity": "high"
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");
    let body = upstream.as_object().expect("payload must be object");
    assert!(body.get("reasoning_effort").is_none());
    assert!(body.get("verbosity").is_none());
}

#[test]
fn text_completion_rejects_media_parts() {
    let payload = json!({
        "chat_completion_source": "openai",
        "model": "gpt-3.5-turbo-instruct",
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": "describe" },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }
            ]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let error = build(payload).expect_err("text completions should reject media");
    assert!(error.to_string().contains("cannot preserve image input"));
}

#[test]
fn openai_chat_rewrites_audio_url_data_url_to_input_audio() {
    let payload = json!({
        "chat_completion_source": "openai",
        "model": "gpt-4o-audio-preview",
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": "transcribe" },
                { "type": "audio_url", "audio_url": { "url": "data:audio/wave;base64,AAAA" } }
            ]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");

    assert_eq!(
        upstream.pointer("/messages/0/content/1/type"),
        Some(&json!("input_audio"))
    );
    assert_eq!(
        upstream.pointer("/messages/0/content/1/input_audio/format"),
        Some(&json!("wav"))
    );
    assert_eq!(
        upstream.pointer("/messages/0/content/1/input_audio/data"),
        Some(&json!("AAAA"))
    );
    assert!(
        upstream
            .pointer("/messages/0/content/1/audio_url")
            .is_none()
    );
}

#[test]
fn openai_chat_rejects_single_object_audio_url() {
    let payload = json!({
        "chat_completion_source": "openai",
        "model": "gpt-4o-audio-preview",
        "messages": [{
            "role": "user",
            "content": { "type": "audio_url", "audio_url": { "url": "data:audio/mpeg;base64,BBBB" } }
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let error = build(payload).expect_err("single object audio should fail fast");

    assert!(error.to_string().contains("content array"));
}

#[test]
fn openai_chat_preserves_preformatted_input_audio() {
    let payload = json!({
        "chat_completion_source": "openai",
        "model": "gpt-4o-audio-preview",
        "messages": [{
            "role": "user",
            "content": [
                { "type": "input_audio", "input_audio": { "format": "wav", "data": "AAAA" } }
            ]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");

    assert_eq!(
        upstream.pointer("/messages/0/content/0/type"),
        Some(&json!("input_audio"))
    );
    assert_eq!(
        upstream.pointer("/messages/0/content/0/input_audio/data"),
        Some(&json!("AAAA"))
    );
}

#[test]
fn openai_chat_preserves_image_url_parts() {
    let payload = json!({
        "chat_completion_source": "openai",
        "model": "gpt-4.1-mini",
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": "describe" },
                {
                    "type": "image_url",
                    "image_url": {
                        "url": "https://example.test/cat.png",
                        "detail": "high"
                    }
                }
            ]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let (_endpoint, upstream) = build(payload).expect("build should succeed");

    assert_eq!(
        upstream.pointer("/messages/0/content/1/image_url/url"),
        Some(&json!("https://example.test/cat.png"))
    );
    assert_eq!(
        upstream.pointer("/messages/0/content/1/image_url/detail"),
        Some(&json!("high"))
    );
}

#[test]
fn openai_chat_rejects_remote_audio_url() {
    let payload = json!({
        "chat_completion_source": "openai",
        "model": "gpt-4o-audio-preview",
        "messages": [{
            "role": "user",
            "content": [
                { "type": "audio_url", "audio_url": { "url": "https://example.test/audio.wav" } },
                { "type": "audio_url", "audio_url": { "url": "data:audio/wav;base64,AAAA" } }
            ]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let error = build(payload).expect_err("remote audio should fail fast");

    assert!(
        error
            .to_string()
            .contains("remote audio URLs are not supported")
    );
}

#[test]
fn openai_chat_rejects_unsupported_audio_data_url_mime() {
    let payload = json!({
        "chat_completion_source": "openai",
        "model": "gpt-4o-audio-preview",
        "messages": [{
            "role": "user",
            "content": [
                { "type": "audio_url", "audio_url": { "url": "data:audio/webm;base64,AAAA" } }
            ]
        }]
    })
    .as_object()
    .cloned()
    .expect("payload must be object");

    let error = build(payload).expect_err("unsupported MIME should fail fast");

    assert!(
        error
            .to_string()
            .contains("unsupported audio data URL MIME type")
    );
}

#[test]
fn openai_chat_rejects_video_parts() {
    for content in [
        json!([
            { "type": "video_url", "video_url": { "url": "data:video/mp4;base64,AAAA" } }
        ]),
        json!([
            { "type": "video_url", "video_url": { "url": "https://example.test/video.mp4" } }
        ]),
        json!([
            { "inlineData": { "mimeType": "video/mp4", "data": "AAAA" } }
        ]),
        json!({ "type": "video_url", "video_url": { "url": "data:video/mp4;base64,AAAA" } }),
    ] {
        let payload = json!({
            "chat_completion_source": "openai",
            "model": "gpt-4.1-mini",
            "messages": [{
                "role": "user",
                "content": content
            }]
        })
        .as_object()
        .cloned()
        .expect("payload must be object");

        let error = build(payload).expect_err("video should fail fast");

        assert!(error.to_string().contains("cannot preserve video input"));
    }
}

#[test]
fn openai_compatible_sources_preserve_media_parts() {
    for source in ["custom", "groq", "siliconflow"] {
        let payload = json!({
            "chat_completion_source": source,
            "model": "provider-model",
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "audio_url", "audio_url": { "url": "https://example.test/audio.wav" } },
                    { "type": "audio_url", "audio_url": { "url": "data:audio/wav;base64,AAAA" } },
                    { "type": "video_url", "video_url": { "url": "data:video/mp4;base64,BBBB" } },
                    {
                        "type": "image_url",
                        "image_url": {
                            "url": "https://example.test/cat.png",
                            "detail": "high"
                        }
                    }
                ]
            }]
        })
        .as_object()
        .cloned()
        .expect("payload must be object");

        let (_endpoint, upstream) = build(payload).expect("payload should pass through");

        assert_eq!(
            upstream.pointer("/messages/0/content/0/type"),
            Some(&json!("audio_url"))
        );
        assert_eq!(
            upstream.pointer("/messages/0/content/1/type"),
            Some(&json!("audio_url"))
        );
        assert_eq!(
            upstream.pointer("/messages/0/content/1/audio_url/url"),
            Some(&json!("data:audio/wav;base64,AAAA"))
        );
        assert_eq!(
            upstream.pointer("/messages/0/content/2/type"),
            Some(&json!("video_url"))
        );
        assert_eq!(
            upstream.pointer("/messages/0/content/3/image_url/detail"),
            Some(&json!("high"))
        );
    }
}
