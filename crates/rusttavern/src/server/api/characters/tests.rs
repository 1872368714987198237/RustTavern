use serde_json::{Value, json};

use super::*;

#[test]
fn json_cards_import_without_base64() {
    let request = ImportCharacterRequest {
        format: Some("json".to_string()),
        file_name: Some("黑杰克.json".to_string()),
        data_base64: None,
        card: Some(json!({ "spec": "chara_card_v2", "data": { "name": "黑杰克" } })),
    };
    let (extension, bytes) = resolve_import_payload(&request).expect("json card payload");
    assert_eq!(extension, "json");
    let value: Value = serde_json::from_slice(&bytes).expect("serialized card");
    assert_eq!(value.pointer("/data/name"), Some(&json!("黑杰克")));
}

#[test]
fn base64_png_infers_png_and_strips_data_url_prefix() {
    let mut png = PNG_SIGNATURE.to_vec();
    png.extend_from_slice(b"rest");
    let encoded = base64::engine::general_purpose::STANDARD.encode(&png);
    let request = ImportCharacterRequest {
        format: None,
        file_name: Some("card.bin".to_string()),
        data_base64: Some(format!("data:image/png;base64,{encoded}")),
        card: None,
    };
    let (extension, bytes) = resolve_import_payload(&request).expect("png payload");
    assert_eq!(extension, "png");
    assert_eq!(bytes, png);
}

#[test]
fn import_rejects_unknown_formats_and_missing_payloads() {
    let bad_format = ImportCharacterRequest {
        format: Some("yaml".to_string()),
        ..Default::default()
    };
    assert_eq!(
        resolve_import_payload(&bad_format).unwrap_err().status,
        axum::http::StatusCode::BAD_REQUEST
    );
    assert_eq!(
        resolve_import_payload(&ImportCharacterRequest::default())
            .unwrap_err()
            .code,
        "bad_request"
    );
}

#[test]
fn import_stem_uses_sanitized_file_stem_or_fallback() {
    assert_eq!(import_file_stem(Some("黑杰克.json")), "黑杰克");
    assert_eq!(import_file_stem(Some("a/b?.png")), "ab");
    assert_eq!(import_file_stem(None), "character");
}

#[test]
fn create_request_defaults_empty_fields_and_keeps_provided_ones() {
    let from_minimal = create_character_dto(CharacterCreateRequest {
        name: "New".to_string(),
        ..Default::default()
    });
    assert_eq!(from_minimal.name, "New");
    assert_eq!(from_minimal.description, "");
    assert_eq!(from_minimal.first_mes, "");
    assert!(from_minimal.tags.is_none());

    let full = create_character_dto(CharacterCreateRequest {
        name: "Full".to_string(),
        description: Some("desc".to_string()),
        system_prompt: Some("sys".to_string()),
        tags: Some(vec!["tag".to_string()]),
        alternate_greetings: Some(vec!["hi".to_string()]),
        ..Default::default()
    });
    assert_eq!(full.description, "desc");
    assert_eq!(full.system_prompt.as_deref(), Some("sys"));
    assert_eq!(full.tags.as_deref(), Some(&["tag".to_string()][..]));
    assert_eq!(
        full.alternate_greetings.as_deref(),
        Some(&["hi".to_string()][..])
    );
}

#[test]
fn export_format_defaults_to_json_and_rejects_unknown_formats() {
    assert_eq!(
        export_format(&ExportCharacterQuery { format: None }).expect("default"),
        "json"
    );
    assert_eq!(
        export_format(&ExportCharacterQuery {
            format: Some(" PNG ".to_string())
        })
        .expect("png"),
        "png"
    );
    let error = export_format(&ExportCharacterQuery {
        format: Some("yaml".to_string()),
    })
    .expect_err("unknown format");
    assert_eq!(error.status, axum::http::StatusCode::BAD_REQUEST);
}

#[test]
fn export_filenames_percent_encode_non_ascii_names() {
    assert_eq!(
        percent_encode_filename("黑杰克.png"),
        "%E9%BB%91%E6%9D%B0%E5%85%8B.png"
    );
}

#[test]
fn character_names_with_path_separators_or_traversal_are_rejected() {
    for bad in ["", "   ", "alice/bob", "alice\\bob", "alice\0bob", "..", "a..b"] {
        let error = validate_character_name(bad).expect_err(bad);
        assert_eq!(error.status, axum::http::StatusCode::BAD_REQUEST, "{bad:?}");
        assert_eq!(error.code, "bad_request", "{bad:?}");
    }
    for good in ["Alice", "黑杰克", "A B", "a.b"] {
        assert!(validate_character_name(good).is_ok(), "{good}");
    }
}
