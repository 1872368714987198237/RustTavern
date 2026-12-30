use serde_json::json;

use super::{
    InputPart, MediaPart, MediaSource, parse_openai_chat_content,
    reject_media_for_text_only_provider, to_lossy_text,
};

#[test]
fn parses_plain_text() {
    let parts = parse_openai_chat_content(Some(&json!("hello"))).expect("text should parse");

    assert_eq!(parts, vec![InputPart::Text("hello".to_string())]);
    assert!(!parts.iter().any(is_media_part));
    assert_eq!(to_lossy_text(&parts), "hello");
}

#[test]
fn parses_legacy_image_audio_video_parts() {
    let parts = parse_openai_chat_content(Some(&json!([
        { "type": "text", "text": "describe" },
        {
            "type": "image_url",
            "image_url": {
                "url": "data:image/png;base64,AAAA",
                "detail": "high"
            }
        },
        {
            "type": "audio_url",
            "audio_url": { "url": "data:audio/wav;base64,BBBB" }
        },
        {
            "type": "video_url",
            "video_url": {
                "url": "https://example.test/video.mp4",
                "detail": "low"
            }
        }
    ])))
    .expect("media should parse");

    assert_eq!(parts[0], InputPart::Text("describe".to_string()));
    assert_eq!(
        parts[1],
        InputPart::Image(MediaPart {
            source: MediaSource::DataUrl {
                mime_type: "image/png".to_string(),
                data: "AAAA".to_string(),
            },
            detail: Some("high".to_string()),
        })
    );
    assert_eq!(
        parts[2],
        InputPart::Audio(MediaPart {
            source: MediaSource::DataUrl {
                mime_type: "audio/wav".to_string(),
                data: "BBBB".to_string(),
            },
            detail: None,
        })
    );
    assert_eq!(
        parts[3],
        InputPart::Video(MediaPart {
            source: MediaSource::Url("https://example.test/video.mp4".to_string()),
            detail: Some("low".to_string()),
        })
    );
    assert!(parts.iter().any(is_media_part));
    assert!(parts.iter().any(is_non_text_part));
    assert_eq!(to_lossy_text(&parts), "describe");
}

#[test]
fn parses_native_input_image_file_id() {
    let parts = parse_openai_chat_content(Some(&json!([{
        "type": "input_image",
        "file_id": "file_123",
        "detail": "low"
    }])))
    .expect("input_image should parse");

    assert_eq!(
        parts,
        vec![InputPart::Image(MediaPart {
            source: MediaSource::FileId("file_123".to_string()),
            detail: Some("low".to_string()),
        })]
    );
}

#[test]
fn rejects_media_part_missing_url() {
    let error = parse_openai_chat_content(Some(&json!([{
        "type": "image_url",
        "image_url": { "detail": "high" }
    }])))
    .expect_err("missing url should fail");

    assert!(error.to_string().contains("missing url"));
}

#[test]
fn rejects_invalid_data_url() {
    let error = parse_openai_chat_content(Some(&json!([{
        "type": "audio_url",
        "audio_url": { "url": "data:audio/wav;base64," }
    }])))
    .expect_err("empty data URL should fail");

    assert!(error.to_string().contains("invalid data URL"));

    // Not base64: the payload is percent-encoded text, so forwarding it as base64 would
    // corrupt the attachment.
    let error = parse_openai_chat_content(Some(&json!([{
        "type": "audio_url",
        "audio_url": { "url": "data:audio/wav,hello" }
    }])))
    .expect_err("non-base64 data URL should fail");
    assert!(error.to_string().contains("invalid data URL"));
}

#[test]
fn accepts_data_url_with_extra_parameters() {
    // Browsers and third-party extensions emit parameters before the encoding marker; the
    // attachment must not be refused because of them.
    let parts = parse_openai_chat_content(Some(&json!([{
        "type": "image_url",
        "image_url": { "url": "data:image/png;charset=utf-8;base64,AAAA" }
    }])))
    .expect("data URL with parameters should parse");

    assert_eq!(
        parts,
        vec![InputPart::Image(MediaPart {
            source: MediaSource::DataUrl {
                mime_type: "image/png".to_string(),
                data: "AAAA".to_string(),
            },
            detail: None,
        })]
    );
}

#[test]
fn preserves_unknown_parts() {
    let value = json!({
        "type": "provider_magic",
        "payload": { "x": true }
    });
    let parts =
        parse_openai_chat_content(Some(&json!([value.clone()]))).expect("unknown should parse");

    assert_eq!(
        parts,
        vec![InputPart::Unknown {
            ty: Some("provider_magic".to_string()),
            value,
        }]
    );
    assert!(!parts.iter().any(is_media_part));
    assert!(parts.iter().any(is_non_text_part));
}

#[test]
fn preserves_provider_native_parts_before_text_fallback() {
    for value in [
        json!({ "inlineData": "bad", "text": "fallback" }),
        json!({ "file_data": "bad", "content": "fallback" }),
        json!({ "function_call": "bad", "text": "fallback" }),
        json!({ "functionResponse": "bad", "content": "fallback" }),
    ] {
        let parts = parse_openai_chat_content(Some(&json!([value.clone()])))
            .expect("native marker should parse");

        assert_eq!(parts, vec![InputPart::Unknown { ty: None, value }]);
        assert_eq!(to_lossy_text(&parts), "fallback");
    }
}

#[test]
fn text_only_provider_rejects_media_parts() {
    let messages = json!([
        {
            "role": "user",
            "content": [
                { "type": "text", "text": "describe" },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }
            ]
        }
    ]);

    let error = reject_media_for_text_only_provider(
        "OpenAI-compatible text completions",
        Some(&messages),
    )
    .expect_err("text-only provider should reject media");

    assert!(error.to_string().contains("cannot preserve image input"));
}

#[test]
fn text_only_provider_rejects_single_object_media_content() {
    let messages = json!([{
        "role": "user",
        "content": {
            "type": "video_url",
            "video_url": { "url": "data:video/mp4;base64,AAAA" }
        }
    }]);

    let error = reject_media_for_text_only_provider("text-only provider", Some(&messages))
        .expect_err("single object media should fail fast");

    assert!(error.to_string().contains("cannot preserve video input"));
}

#[test]
fn text_only_provider_rejects_native_media_part_types() {
    for (part, kind) in [
        (json!({ "type": "image", "source": {} }), "image"),
        (json!({ "type": "audio", "source": {} }), "audio"),
        (json!({ "type": "video", "source": {} }), "video"),
        (json!({ "type": "input_audio", "input_audio": {} }), "audio"),
        (json!({ "type": "input_video", "input_video": {} }), "video"),
        (
            json!({ "type": "input_file", "file_id": "file_123" }),
            "file",
        ),
        (
            json!({ "inlineData": { "mimeType": "image/png", "data": "AAAA" } }),
            "image",
        ),
        (
            json!({ "inline_data": { "mime_type": "audio/wav", "data": "AAAA" } }),
            "audio",
        ),
        (
            json!({ "inlineData": { "mimeType": "Video/MP4", "data": "AAAA" } }),
            "video",
        ),
        (
            json!({ "fileData": { "mimeType": "image/png", "fileUri": "gs://bucket/cat.png" } }),
            "file",
        ),
    ] {
        let messages = json!([{ "role": "user", "content": [part] }]);
        let error = reject_media_for_text_only_provider("text-only provider", Some(&messages))
            .expect_err("native media should fail fast");

        assert!(
            error
                .to_string()
                .contains(&format!("cannot preserve {kind} input"))
        );
    }
}

#[test]
fn lossy_text_keeps_unknown_text_fields() {
    let parts = parse_openai_chat_content(Some(&json!([
        "a",
        { "type": "unknown_text", "text": "b" },
        { "content": "c" },
        { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }
    ])))
    .expect("parts should parse");

    assert_eq!(to_lossy_text(&parts), "abc");
}

fn is_media_part(part: &InputPart) -> bool {
    matches!(
        part,
        InputPart::Image(_) | InputPart::Audio(_) | InputPart::Video(_)
    )
}

fn is_non_text_part(part: &InputPart) -> bool {
    !matches!(part, InputPart::Text(_))
}
