use std::path::Path;

use serde_json::Value;
use tokio::fs::File;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tt_domain::errors::DomainError;
use tt_domain::models::chat::{parse_message_timestamp_value, strip_jsonl_extension};
use tt_ports::repositories::chat_repository::ChatSearchResult;

use super::super::FileChatRepository;
use super::super::backup_codec::{BackupFormat, open_decoded_backup};
use super::cache::{FileSignature, SearchFingerprint, SummaryCacheEntry};

pub(super) const SUMMARY_SCAN_BUFFER_BYTES: usize = 64 * 1024;

struct SummaryFileScan {
    line_count: usize,
    first_non_empty: Option<String>,
    last_non_empty: Option<String>,
    fingerprint: Option<SearchFingerprint>,
}

#[derive(Default)]
struct SummaryLineByteScan {
    line_count: usize,
    first_non_empty: Option<Vec<u8>>,
    last_non_empty: Option<Vec<u8>>,
}

impl FileChatRepository {
    pub(super) async fn scan_chat_summary_file(
        &self,
        path: &Path,
        fallback_character_name: &str,
        fallback_file_name: &str,
        signature: FileSignature,
        include_fingerprint: bool,
    ) -> Result<SummaryCacheEntry, DomainError> {
        let scan = if include_fingerprint {
            Self::scan_chat_summary_lines_with_fingerprint(path, fallback_file_name).await?
        } else {
            Self::scan_chat_summary_lines_without_fingerprint(path).await?
        };

        let header = scan
            .first_non_empty
            .as_deref()
            .and_then(|line| serde_json::from_str::<Value>(line).ok())
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
        let last_message = scan
            .last_non_empty
            .as_deref()
            .and_then(|line| serde_json::from_str::<Value>(line).ok())
            .unwrap_or_else(|| Value::Object(serde_json::Map::new()));

        let character_name = header
            .get("character_name")
            .and_then(Value::as_str)
            .filter(|name| {
                let trimmed = name.trim();
                !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("unused")
            })
            .unwrap_or(fallback_character_name)
            .to_string();

        let chat_id = header
            .get("chat_metadata")
            .and_then(Value::as_object)
            .and_then(|meta| meta.get("chat_id_hash"))
            .and_then(|value| {
                value
                    .as_u64()
                    .map(|number| number.to_string())
                    .or_else(|| value.as_i64().map(|number| number.to_string()))
                    .or_else(|| value.as_str().map(ToString::to_string))
            });

        let metadata = header.get("chat_metadata").cloned();
        let message_count = scan.line_count.saturating_sub(1);
        let preview = last_message
            .get("mes")
            .and_then(Value::as_str)
            .map(Self::preview_message_text)
            .unwrap_or_default();
        let parsed_date = parse_message_timestamp_value(last_message.get("send_date"));
        let date = if parsed_date > 0 {
            parsed_date
        } else {
            signature.modified_millis
        };

        Ok(SummaryCacheEntry {
            signature,
            summary: ChatSearchResult {
                character_name,
                file_name: Self::normalize_jsonl_file_name(fallback_file_name)?,
                file_size: signature.size,
                message_count,
                preview,
                date,
                chat_id,
                chat_metadata: metadata,
            },
            fingerprint: scan.fingerprint,
        })
    }

    async fn scan_chat_summary_lines_with_fingerprint(
        path: &Path,
        fallback_file_name: &str,
    ) -> Result<SummaryFileScan, DomainError> {
        let file = File::open(path).await.map_err(|error| {
            DomainError::InternalError(format!("Failed to open chat file {:?}: {}", path, error))
        })?;
        let mut reader = BufReader::new(file);

        let mut line_count: usize = 0;
        let mut first_non_empty: Option<String> = None;
        let mut last_non_empty = String::new();
        let mut has_last_non_empty = false;
        let mut fingerprint = SearchFingerprint::new();
        fingerprint.add_text(strip_jsonl_extension(fallback_file_name));

        let mut line = String::new();
        loop {
            line.clear();
            let bytes_read = reader.read_line(&mut line).await.map_err(|error| {
                DomainError::InternalError(format!(
                    "Failed to read chat file {:?}: {}",
                    path, error
                ))
            })?;
            if bytes_read == 0 {
                break;
            }

            let line_text = line.trim_end_matches(['\r', '\n']);
            if line_text.trim().is_empty() {
                continue;
            }

            line_count += 1;
            if first_non_empty.is_none() {
                first_non_empty = Some(line_text.to_string());
            }
            fingerprint.add_text(line_text);
            last_non_empty.clear();
            last_non_empty.push_str(line_text);
            has_last_non_empty = true;
        }

        Ok(SummaryFileScan {
            line_count,
            first_non_empty,
            last_non_empty: has_last_non_empty.then_some(last_non_empty),
            fingerprint: Some(fingerprint),
        })
    }

    async fn scan_chat_summary_lines_without_fingerprint(
        path: &Path,
    ) -> Result<SummaryFileScan, DomainError> {
        let bytes = Self::scan_summary_line_bytes(path).await?;

        Ok(SummaryFileScan {
            line_count: bytes.line_count,
            first_non_empty: Self::decode_summary_line(
                path,
                "first non-empty chat line",
                bytes.first_non_empty.as_deref(),
            )?,
            last_non_empty: Self::decode_summary_line(
                path,
                "last non-empty chat line",
                bytes.last_non_empty.as_deref(),
            )?,
            fingerprint: None,
        })
    }

    async fn scan_summary_line_bytes(path: &Path) -> Result<SummaryLineByteScan, DomainError> {
        let file_name = path
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| {
                DomainError::InvalidData(format!("Invalid chat backup path: {}", path.display()))
            })?;
        let (format, _) = BackupFormat::parse_physical_file_name(file_name).ok_or_else(|| {
            DomainError::InvalidData(format!("Unsupported chat backup file name: {file_name}"))
        })?;
        let mut reader = open_decoded_backup(path, format).await?;

        let mut buffer = vec![0u8; SUMMARY_SCAN_BUFFER_BYTES];
        let mut current_line = Vec::new();
        let mut scan = SummaryLineByteScan::default();

        loop {
            let bytes_read = reader.read(&mut buffer).await.map_err(|error| {
                DomainError::InternalError(format!(
                    "Failed to read chat file {:?}: {}",
                    path, error
                ))
            })?;
            if bytes_read == 0 {
                break;
            }

            for &byte in &buffer[..bytes_read] {
                if byte == b'\n' {
                    Self::finish_summary_line(path, &mut scan, &mut current_line)?;
                    continue;
                }

                current_line.push(byte);
            }
        }

        if !current_line.is_empty() {
            Self::finish_summary_line(path, &mut scan, &mut current_line)?;
        }

        Ok(scan)
    }

    fn finish_summary_line(
        path: &Path,
        scan: &mut SummaryLineByteScan,
        current_line: &mut Vec<u8>,
    ) -> Result<(), DomainError> {
        let mut line = std::mem::take(current_line);
        Self::trim_trailing_carriage_returns(&mut line);
        let is_empty = std::str::from_utf8(&line)
            .map_err(|error| {
                DomainError::InternalError(format!(
                    "Failed to decode chat line in chat file {:?}: {}",
                    path, error
                ))
            })?
            .trim()
            .is_empty();

        if is_empty {
            line.clear();
            *current_line = line;
            return Ok(());
        }

        scan.line_count += 1;
        if scan.first_non_empty.is_none() {
            scan.first_non_empty = Some(line.clone());
        }
        if let Some(mut reusable) = scan.last_non_empty.replace(line) {
            reusable.clear();
            *current_line = reusable;
        }
        Ok(())
    }

    pub(super) fn trim_trailing_carriage_returns(line: &mut Vec<u8>) {
        while line.last() == Some(&b'\r') {
            line.pop();
        }
    }

    fn decode_summary_line(
        path: &Path,
        line_name: &str,
        line: Option<&[u8]>,
    ) -> Result<Option<String>, DomainError> {
        line.map(|bytes| {
            std::str::from_utf8(bytes)
                .map(ToString::to_string)
                .map_err(|error| {
                    DomainError::InternalError(format!(
                        "Failed to decode {} in chat file {:?}: {}",
                        line_name, path, error
                    ))
                })
        })
        .transpose()
    }

    fn preview_message_text(message: &str) -> String {
        const MAX_PREVIEW_CHARS: usize = 400;

        let total_chars = message.chars().count();
        if total_chars <= MAX_PREVIEW_CHARS {
            return message.to_string();
        }

        let tail: String = message
            .chars()
            .rev()
            .take(MAX_PREVIEW_CHARS)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        format!("...{}", tail)
    }
}
