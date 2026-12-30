use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tt_domain::errors::DomainError;
use tt_ports::repositories::chat_repository::ChatSearchResult;

// Bumped to 2 when `SearchFingerprint::hash_trigram` stopped using SipHash: the
// persisted bits are only comparable within one hash function, so an index written
// by the old build must be discarded rather than mixed with new entries.
const INDEX_SCHEMA_VERSION: u32 = 2;
const FINGERPRINT_WORDS: usize = 64; // 4096 bits
const MAX_SEARCH_CACHE_ENTRIES: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct FileSignature {
    pub size: u64,
    pub modified_millis: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct SearchFingerprint {
    bits: Vec<u64>,
}

impl SearchFingerprint {
    pub(crate) fn new() -> Self {
        Self {
            bits: vec![0; FINGERPRINT_WORDS],
        }
    }

    fn normalize_len(&mut self) {
        if self.bits.len() != FINGERPRINT_WORDS {
            self.bits.resize(FINGERPRINT_WORDS, 0);
        }
    }

    fn set_hashed(&mut self, hash: u64) {
        let bit_count = (FINGERPRINT_WORDS as u64) * 64;
        let bit_index = (hash % bit_count) as usize;
        let word_index = bit_index / 64;
        let offset = bit_index % 64;
        self.bits[word_index] |= 1u64 << offset;
    }

    fn has_hashed(&self, hash: u64) -> bool {
        let bit_count = (FINGERPRINT_WORDS as u64) * 64;
        let bit_index = (hash % bit_count) as usize;
        let word_index = bit_index / 64;
        let offset = bit_index % 64;
        self.bits
            .get(word_index)
            .map(|word| (word & (1u64 << offset)) != 0)
            .unwrap_or(false)
    }

    /// Mix a trigram into a 64-bit hash.
    ///
    /// The signature is a 4096-bit set, so the hash only has to spread trigrams
    /// evenly across it. Spinning up a `DefaultHasher` (SipHash) and three
    /// `Hash::hash` calls per trigram costs an order of magnitude more than the
    /// multiply-xor below, and this runs once per character of every scanned chat.
    ///
    /// Changing this function changes the persisted bits, so `INDEX_SCHEMA_VERSION`
    /// must be bumped with it.
    fn hash_trigram(chars: [char; 3]) -> u64 {
        let mut hash = 0x9E37_79B9_7F4A_7C15u64;
        for ch in chars {
            hash ^= ch as u64;
            hash = hash.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            hash ^= hash >> 29;
        }
        // Final avalanche: the low bits pick the bit index and would otherwise
        // stay biased towards the last character.
        hash ^= hash >> 32;
        hash = hash.wrapping_mul(0xD6E8_FEB8_6659_FD93);
        hash ^ (hash >> 32)
    }

    fn visit_trigram_hashes(value: &str, mut visit: impl FnMut(u64)) -> bool {
        let mut chars = value.chars().flat_map(|ch| ch.to_lowercase());

        let Some(mut first) = chars.next() else {
            return false;
        };
        let Some(mut second) = chars.next() else {
            return false;
        };
        let Some(mut third) = chars.next() else {
            return false;
        };

        loop {
            visit(Self::hash_trigram([first, second, third]));
            let Some(next) = chars.next() else {
                return true;
            };
            first = second;
            second = third;
            third = next;
        }
    }

    pub(crate) fn add_text(&mut self, value: &str) {
        self.normalize_len();
        Self::visit_trigram_hashes(value, |hash| self.set_hashed(hash));
    }

    fn might_match_fragment(&self, fragment: &str) -> bool {
        if fragment.chars().count() < 3 {
            return true;
        }

        let mut matches = true;
        let saw_trigram = Self::visit_trigram_hashes(fragment, |hash| {
            if !self.has_hashed(hash) {
                matches = false;
            }
        });

        !saw_trigram || matches
    }

    pub(crate) fn might_match_fragments(&self, fragments: &[String]) -> bool {
        fragments
            .iter()
            .all(|fragment| self.might_match_fragment(fragment))
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SummaryCacheEntry {
    pub signature: FileSignature,
    pub summary: ChatSearchResult,
    pub fingerprint: Option<SearchFingerprint>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct ChatStatsCacheEntry {
    pub(crate) signature: FileSignature,
    pub(crate) date: i64,
}

#[derive(Clone)]
struct SearchCacheEntry {
    version: u64,
    results: Vec<ChatSearchResult>,
}

pub(crate) struct SummaryCache {
    entries: HashMap<String, SummaryCacheEntry>,
    stats_entries: HashMap<String, ChatStatsCacheEntry>,
    search_cache: HashMap<String, SearchCacheEntry>,
    version: u64,
    index_path: PathBuf,
    loaded: bool,
    dirty: bool,
}

#[derive(Serialize, Deserialize)]
struct SummaryIndexSnapshot {
    schema_version: u32,
    version: u64,
    entries: Vec<SummaryIndexSnapshotEntry>,
    #[serde(default)]
    stats_entries: Vec<SummaryStatsSnapshotEntry>,
}

#[derive(Serialize, Deserialize)]
struct SummaryIndexSnapshotEntry {
    key: String,
    signature: FileSignature,
    summary: ChatSearchResult,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fingerprint: Option<SearchFingerprint>,
}

#[derive(Serialize, Deserialize)]
struct SummaryStatsSnapshotEntry {
    key: String,
    signature: FileSignature,
    date: i64,
}

impl SummaryCache {
    pub(crate) fn new(index_path: PathBuf) -> Self {
        Self {
            entries: HashMap::new(),
            stats_entries: HashMap::new(),
            search_cache: HashMap::new(),
            version: 0,
            index_path,
            loaded: false,
            dirty: false,
        }
    }

    pub(crate) fn index_path(&self) -> &Path {
        &self.index_path
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub(crate) fn mark_clean(&mut self) {
        self.dirty = false;
    }

    fn bump_version(&mut self) {
        self.version = self.version.wrapping_add(1);
        self.search_cache.clear();
    }

    pub(crate) fn ensure_loaded(&mut self) -> Result<(), DomainError> {
        if self.loaded {
            return Ok(());
        }

        self.loaded = true;
        if !self.index_path.exists() {
            return Ok(());
        }

        let bytes = match std::fs::read(&self.index_path) {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::warn!(
                    "Failed to read chat summary index {:?}: {}",
                    self.index_path,
                    error
                );
                return Ok(());
            }
        };

        let snapshot: SummaryIndexSnapshot = match serde_json::from_slice(&bytes) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                tracing::warn!(
                    "Failed to parse chat summary index {:?}: {}",
                    self.index_path,
                    error
                );
                return Ok(());
            }
        };

        if snapshot.schema_version != INDEX_SCHEMA_VERSION {
            tracing::warn!(
                "Skipping incompatible chat summary index schema {} (expected {})",
                snapshot.schema_version,
                INDEX_SCHEMA_VERSION
            );
            return Ok(());
        }

        self.version = snapshot.version;
        for entry in snapshot.entries {
            let mut fingerprint = entry.fingerprint;
            if let Some(value) = fingerprint.as_mut() {
                value.normalize_len();
            }
            self.entries.insert(
                entry.key,
                SummaryCacheEntry {
                    signature: entry.signature,
                    summary: entry.summary,
                    fingerprint,
                },
            );
        }
        for entry in snapshot.stats_entries {
            self.stats_entries.insert(
                entry.key,
                ChatStatsCacheEntry {
                    signature: entry.signature,
                    date: entry.date,
                },
            );
        }

        Ok(())
    }

    pub(crate) fn serialize_snapshot(&self) -> Result<Vec<u8>, DomainError> {
        let snapshot = SummaryIndexSnapshot {
            schema_version: INDEX_SCHEMA_VERSION,
            version: self.version,
            entries: self
                .entries
                .iter()
                .map(|(key, entry)| SummaryIndexSnapshotEntry {
                    key: key.clone(),
                    signature: entry.signature,
                    summary: entry.summary.clone(),
                    fingerprint: entry.fingerprint.clone(),
                })
                .collect(),
            stats_entries: self
                .stats_entries
                .iter()
                .map(|(key, entry)| SummaryStatsSnapshotEntry {
                    key: key.clone(),
                    signature: entry.signature,
                    date: entry.date,
                })
                .collect(),
        };

        serde_json::to_vec(&snapshot).map_err(|error| {
            DomainError::InternalError(format!("Failed to serialize chat summary index: {}", error))
        })
    }

    pub(crate) fn get(&self, key: &str) -> Option<&SummaryCacheEntry> {
        self.entries.get(key)
    }

    pub(crate) fn set(&mut self, key: String, entry: SummaryCacheEntry) {
        self.stats_entries.remove(&key);
        self.entries.insert(key, entry);
        self.bump_version();
        self.dirty = true;
    }

    pub(crate) fn get_stats(
        &self,
        key: &str,
        signature: FileSignature,
    ) -> Option<ChatStatsCacheEntry> {
        if let Some(entry) = self.entries.get(key)
            && entry.signature == signature
        {
            return Some(ChatStatsCacheEntry {
                signature,
                date: entry.summary.date,
            });
        }

        self.stats_entries
            .get(key)
            .filter(|entry| entry.signature == signature)
            .cloned()
    }

    pub(crate) fn set_stats(&mut self, key: String, entry: ChatStatsCacheEntry) {
        if let Some(summary) = self.entries.get(&key)
            && summary.signature == entry.signature
        {
            return;
        }

        self.stats_entries.insert(key, entry);
        self.bump_version();
        self.dirty = true;
    }

    pub(crate) fn remove(&mut self, key: &str) {
        let removed_summary = self.entries.remove(key).is_some();
        let removed_stats = self.stats_entries.remove(key).is_some();
        if removed_summary || removed_stats {
            self.dirty = true;
        }
        self.bump_version();
    }

    pub(crate) fn clear(&mut self) {
        if !self.entries.is_empty() || !self.stats_entries.is_empty() {
            self.entries.clear();
            self.stats_entries.clear();
            self.dirty = true;
        }
        self.bump_version();
    }

    pub(crate) fn get_search_results(&self, key: &str) -> Option<Vec<ChatSearchResult>> {
        self.search_cache.get(key).and_then(|entry| {
            if entry.version == self.version {
                Some(entry.results.clone())
            } else {
                None
            }
        })
    }

    pub(crate) fn set_search_results(&mut self, key: String, results: Vec<ChatSearchResult>) {
        if self.search_cache.len() >= MAX_SEARCH_CACHE_ENTRIES {
            self.search_cache.clear();
        }
        self.search_cache.insert(
            key,
            SearchCacheEntry {
                version: self.version,
                results,
            },
        );
    }
}
