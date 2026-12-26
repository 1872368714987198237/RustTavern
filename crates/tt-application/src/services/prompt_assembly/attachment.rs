//! Per-message attachments: inline images and pasted text that travel with a
//! chat message into prompt assembly and the outgoing gateway request.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::errors::ApplicationError;

/// At most this many attachments are accepted on one message.
pub const MAX_ATTACHMENTS_PER_MESSAGE: usize = 8;
/// Maximum byte length of an image data URL, `data:` prefix included.
pub const MAX_IMAGE_DATA_URL_BYTES: usize = 10 * 1024 * 1024;
/// Maximum byte length of a text attachment.
pub const MAX_TEXT_ATTACHMENT_BYTES: usize = 256 * 1024;
/// Tokens charged for one image attachment when no tokenizer sees the image.
pub const IMAGE_TOKEN_ESTIMATE: usize = 512;

/// What a [`ChatAttachment`] carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum AttachmentKind {
    Image,
    Text,
}

/// One attachment of a chat message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(optional_fields = nullable)]
pub struct ChatAttachment {
    pub id: String,
    pub kind: AttachmentKind,
    pub name: String,
    pub mime_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_content: Option<String>,
}

/// Whether `url` is an inline image data URL the gateway can accept.
pub fn is_valid_image_data_url(url: &str) -> bool {
    url.len() <= MAX_IMAGE_DATA_URL_BYTES && url.starts_with("data:image/") && url.contains(";base64,")
}

/// Validates the attachments of one message.
pub fn validate_attachments(attachments: &[ChatAttachment]) -> Result<(), ApplicationError> {
    if attachments.len() > MAX_ATTACHMENTS_PER_MESSAGE {
        return Err(ApplicationError::ValidationError(format!(
            "At most {MAX_ATTACHMENTS_PER_MESSAGE} attachments are allowed per message"
        )));
    }
    for attachment in attachments {
        match attachment.kind {
            AttachmentKind::Image => {
                let Some(url) = attachment.data_url.as_deref() else {
                    return Err(ApplicationError::ValidationError(format!(
                        "Image attachment `{}` is missing data_url",
                        attachment.name
                    )));
                };
                if !is_valid_image_data_url(url) {
                    return Err(ApplicationError::ValidationError(format!(
                        "Image attachment `{}` must be a data:image/*;base64,... URL of at most {MAX_IMAGE_DATA_URL_BYTES} bytes",
                        attachment.name
                    )));
                }
            }
            AttachmentKind::Text => {
                let Some(text) = attachment.text_content.as_deref() else {
                    return Err(ApplicationError::ValidationError(format!(
                        "Text attachment `{}` is missing text_content",
                        attachment.name
                    )));
                };
                if text.len() > MAX_TEXT_ATTACHMENT_BYTES {
                    return Err(ApplicationError::ValidationError(format!(
                        "Text attachment `{}` exceeds {MAX_TEXT_ATTACHMENT_BYTES} bytes",
                        attachment.name
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Formats a text attachment for inclusion in a message's prompt text.
pub fn format_text_attachment(attachment: &ChatAttachment) -> Option<String> {
    let text = attachment.text_content.as_deref()?;
    Some(format!("\n\n[附件: {}]\n```\n{}\n```", attachment.name, text))
}

/// Token estimate charged for the image attachments of a message.
pub fn image_token_estimate(attachments: &[ChatAttachment]) -> usize {
    attachments
        .iter()
        .filter(|attachment| attachment.kind == AttachmentKind::Image)
        .count()
        * IMAGE_TOKEN_ESTIMATE
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn image(url: Option<&str>) -> ChatAttachment {
        ChatAttachment {
            id: "img-1".to_string(),
            kind: AttachmentKind::Image,
            name: "screen.png".to_string(),
            mime_type: "image/png".to_string(),
            data_url: url.map(str::to_string),
            text_content: None,
        }
    }

    fn text(content: Option<&str>) -> ChatAttachment {
        ChatAttachment {
            id: "txt-1".to_string(),
            kind: AttachmentKind::Text,
            name: "notes.md".to_string(),
            mime_type: "text/markdown".to_string(),
            data_url: None,
            text_content: content.map(str::to_string),
        }
    }

    #[test]
    fn accepts_valid_images_and_text_and_empty_lists() {
        assert!(validate_attachments(&[]).is_ok());
        assert!(validate_attachments(&[image(Some("data:image/png;base64,AAAA")), text(Some("hello"))]).is_ok());
    }

    #[test]
    fn rejects_more_than_eight_attachments() {
        let attachments: Vec<ChatAttachment> = (0..9).map(|index| text(Some(&format!("note {index}")))).collect();
        let error = validate_attachments(&attachments).expect_err("too many attachments");
        assert!(error.to_string().contains("At most 8"));
    }

    #[test]
    fn rejects_bad_image_data_urls_and_oversize_images() {
        assert!(validate_attachments(&[image(None)]).is_err());
        assert!(validate_attachments(&[image(Some("https://example.com/a.png"))]).is_err());
        assert!(validate_attachments(&[image(Some("data:text/plain;base64,AAAA"))]).is_err());
        assert!(validate_attachments(&[image(Some("data:image/png,AAAA"))]).is_err());

        let prefix = "data:image/png;base64,";
        let oversized = format!("{prefix}{}", "a".repeat(MAX_IMAGE_DATA_URL_BYTES + 1 - prefix.len()));
        let error = validate_attachments(&[image(Some(&oversized))]).expect_err("oversized image");
        assert!(error.to_string().contains("data:image/*;base64"));
    }

    #[test]
    fn rejects_missing_and_oversize_text() {
        assert!(validate_attachments(&[text(None)]).is_err());
        let oversized = "a".repeat(MAX_TEXT_ATTACHMENT_BYTES + 1);
        let error = validate_attachments(&[text(Some(&oversized))]).expect_err("oversized text");
        assert!(error.to_string().contains("exceeds"));
    }

    #[test]
    fn attachments_serialize_with_snake_case_kinds_and_skip_absent_fields() {
        let value = serde_json::to_value(image(Some("data:image/png;base64,AAAA"))).expect("json");
        assert_eq!(value["kind"], json!("image"));
        assert!(value.get("text_content").is_none());

        let value = serde_json::to_value(text(Some("hello"))).expect("json");
        assert_eq!(value["kind"], json!("text"));
        assert!(value.get("data_url").is_none());

        let parsed: ChatAttachment = serde_json::from_value(value).expect("roundtrip");
        assert_eq!(parsed.kind, AttachmentKind::Text);
        assert_eq!(parsed.text_content.as_deref(), Some("hello"));
    }

    #[test]
    fn text_attachments_format_and_images_book_their_estimate() {
        let formatted = format_text_attachment(&text(Some("line one"))).expect("formatted");
        assert_eq!(formatted, "\n\n[附件: notes.md]\n```\nline one\n```");
        assert!(format_text_attachment(&text(None)).is_none());

        let attachments = [image(Some("data:image/png;base64,AAAA")), text(Some("x")), image(Some("data:image/png;base64,BBBB"))];
        assert_eq!(image_token_estimate(&attachments), 2 * IMAGE_TOKEN_ESTIMATE);
    }
}
