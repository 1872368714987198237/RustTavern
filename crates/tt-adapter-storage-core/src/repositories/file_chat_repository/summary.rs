use std::path::Path;

use super::FileChatRepository;

mod cache;
mod metadata;
mod parse;
#[cfg(test)]
mod tests;

pub(super) use cache::{FileSignature, SearchFingerprint, SummaryCache, SummaryCacheEntry};
pub(super) use metadata::ChatFileDescriptor;

impl FileChatRepository {
    fn summary_cache_key(path: &Path) -> String {
        path.to_string_lossy().to_string()
    }

    pub(super) fn file_signature_from_metadata(metadata: &std::fs::Metadata) -> FileSignature {
        let modified_millis = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0);
        FileSignature {
            size: metadata.len(),
            modified_millis,
        }
    }
}

