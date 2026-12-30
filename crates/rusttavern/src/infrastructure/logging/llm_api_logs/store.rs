use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use super::files::{
    delete_entry_files, index_path, persist_index_file, persist_meta_file, persist_raw_files,
};
use super::types::{LlmApiLogIndexEntry, LlmApiLogMeta};

const DEFAULT_KEEP: usize = 5;

pub struct LlmApiLogStore {
    log_root: PathBuf,
    next_id: AtomicU64,
    keep: AtomicU64,
    index: Mutex<VecDeque<LlmApiLogIndexEntry>>,
}

impl LlmApiLogStore {
    pub fn new(log_root: PathBuf) -> Self {
        let mut index = VecDeque::new();
        let mut next_id = 1_u64;

        if let Ok(content) = std::fs::read_to_string(index_path(&log_root))
            && let Ok(entries) = serde_json::from_str::<Vec<LlmApiLogIndexEntry>>(&content)
        {
            for entry in entries {
                next_id = next_id.max(entry.id.saturating_add(1));
                index.push_back(entry);
            }
        }

        Self {
            log_root,
            next_id: AtomicU64::new(next_id),
            keep: AtomicU64::new(DEFAULT_KEEP as u64),
            index: Mutex::new(index),
        }
    }

    pub(super) fn log_root(&self) -> &Path {
        &self.log_root
    }

    pub fn apply_settings(&self, keep: u32) {
        let keep = keep as usize;
        self.keep.store(keep as u64, Ordering::Relaxed);
        self.enforce_keep_limit();

        let index_snapshot = {
            let index = self.index.lock().unwrap_or_else(|e| e.into_inner());
            index.iter().cloned().collect::<Vec<_>>()
        };
        let log_root = self.log_root.clone();
        tokio::spawn(async move {
            if let Err(error) = persist_index_file(&log_root, &index_snapshot).await {
                tracing::error!("Failed to persist LLM API log index: {}", error);
            }
        });
    }

    pub(super) fn allocate_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    pub(super) async fn record_entry(
        &self,
        meta: LlmApiLogMeta,
        request_raw_inline: Option<String>,
        response_raw_inline: Option<String>,
    ) {
        if let Err(error) = persist_meta_file(&self.log_root, &meta).await {
            tracing::error!(
                "Failed to persist LLM API meta entry {}: {}",
                meta.id,
                error
            );
            return;
        }

        let index_entry = LlmApiLogIndexEntry::from(&meta);
        let keep = self.keep.load(Ordering::Relaxed) as usize;

        let (removed_ids, index_snapshot) = {
            let mut index = self.index.lock().unwrap_or_else(|e| e.into_inner());
            index.push_back(index_entry);
            let mut removed = Vec::new();
            while index.len() > keep {
                if let Some(entry) = index.pop_front() {
                    removed.push(entry.id);
                }
            }
            (removed, index.iter().cloned().collect::<Vec<_>>())
        };

        let log_root = self.log_root.clone();
        tokio::spawn(async move {
            if let Err(error) = persist_raw_files(
                &log_root,
                meta.id,
                request_raw_inline.as_deref(),
                meta.response_raw_kind,
                response_raw_inline.as_deref(),
            )
            .await
            {
                tracing::error!(
                    "Failed to persist LLM API log raw entry {}: {}",
                    meta.id,
                    error
                );
            }

            for removed_id in removed_ids {
                if let Err(error) = delete_entry_files(&log_root, removed_id).await {
                    tracing::warn!(
                        "Failed to delete old LLM API log entry {}: {}",
                        removed_id,
                        error
                    );
                }
            }

            if let Err(error) = persist_index_file(&log_root, &index_snapshot).await {
                tracing::error!("Failed to persist LLM API log index: {}", error);
            }
        });
    }

    fn enforce_keep_limit(&self) {
        let keep = self.keep.load(Ordering::Relaxed) as usize;
        let removed_ids = {
            let mut index = self.index.lock().unwrap_or_else(|e| e.into_inner());
            let mut removed = Vec::new();
            while index.len() > keep {
                if let Some(entry) = index.pop_front() {
                    removed.push(entry.id);
                }
            }
            removed
        };

        if removed_ids.is_empty() {
            return;
        }

        let log_root = self.log_root.clone();
        tokio::spawn(async move {
            for removed_id in removed_ids {
                let _ = delete_entry_files(&log_root, removed_id).await;
            }
        });
    }
}
