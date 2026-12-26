//! Local BM25 recall over chat history (pure Rust, zero extra dependencies).
//!
//! The tokenizer emits CJK unigrams and overlapping bigrams so Chinese RPG
//! names and places match cleanly alongside lowercase Latin/numeric tokens.

use std::cmp::Ordering;
use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use tt_domain::models::chat::ChatMessage;

const DEFAULT_LIMIT: usize = 5;
const MAX_LIMIT: usize = 20;
const DEFAULT_EXCLUDE_LAST: usize = 6;
const MAX_EXCERPT_CHARS: usize = 240;
const BM25_K1: f64 = 1.2;
const BM25_B: f64 = 0.75;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(optional_fields = nullable)]
pub struct RecallQuery {
    pub query: String,
    pub limit: Option<usize>,
    /// Number of newest messages excluded from recall (default 6, which are
    /// normally already in the immediate generation context).
    pub exclude_last: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct RecallHit {
    pub index: usize,
    pub author: String,
    pub is_user: bool,
    pub score: f64,
    pub excerpt: String,
}

struct DocCandidate {
    index: usize,
    token_count: usize,
    term_frequencies: Vec<u32>,
    first_match: Option<(usize, usize)>,
}

/// Search `messages` with BM25 and return the best matching older messages.
pub fn search_messages(messages: &[ChatMessage], query: &RecallQuery) -> Vec<RecallHit> {
    let mut query_tokens: Vec<String> = Vec::new();
    for (token, _, _) in tokenize_with_positions(&query.query) {
        if !query_tokens.contains(&token) {
            query_tokens.push(token);
        }
    }
    if query_tokens.is_empty() {
        return Vec::new();
    }

    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT);
    if limit == 0 {
        return Vec::new();
    }
    let exclude_last = query.exclude_last.unwrap_or(DEFAULT_EXCLUDE_LAST);
    let searchable_end = messages.len().saturating_sub(exclude_last);
    if searchable_end == 0 {
        return Vec::new();
    }

    let token_index: HashMap<&str, usize> = query_tokens
        .iter()
        .enumerate()
        .map(|(index, token)| (token.as_str(), index))
        .collect();

    let mut docs = Vec::new();
    let mut total_length = 0usize;
    for (index, message) in messages.iter().enumerate().take(searchable_end) {
        if message.is_system {
            continue;
        }
        let tokens = tokenize_with_positions(&message.mes);
        let mut term_frequencies = vec![0u32; query_tokens.len()];
        let mut first_match: Option<(usize, usize)> = None;
        for (token, start, end) in &tokens {
            if let Some(&query_index) = token_index.get(token.as_str()) {
                term_frequencies[query_index] = term_frequencies[query_index].saturating_add(1);
                match first_match {
                    Some((current_start, _)) if current_start <= *start => {}
                    _ => first_match = Some((*start, *end)),
                }
            }
        }
        total_length += tokens.len();
        docs.push(DocCandidate {
            index,
            token_count: tokens.len(),
            term_frequencies,
            first_match,
        });
    }

    if docs.is_empty() || total_length == 0 {
        return Vec::new();
    }

    let doc_count = docs.len();
    let average_length = total_length as f64 / doc_count as f64;
    let mut document_frequencies = vec![0usize; query_tokens.len()];
    for doc in &docs {
        for (query_index, frequency) in doc.term_frequencies.iter().enumerate() {
            if *frequency > 0 {
                document_frequencies[query_index] += 1;
            }
        }
    }

    let mut hits = Vec::new();
    for doc in &docs {
        let Some((match_start, match_end)) = doc.first_match else {
            continue;
        };
        let mut score = 0.0f64;
        for (query_index, frequency) in doc.term_frequencies.iter().enumerate() {
            if *frequency == 0 {
                continue;
            }
            let df = document_frequencies[query_index] as f64;
            let tf = *frequency as f64;
            let idf = (((doc_count as f64 - df + 0.5) / (df + 0.5)) + 1.0).ln();
            let denominator = tf
                + BM25_K1
                    * (1.0 - BM25_B + BM25_B * (doc.token_count as f64 / average_length));
            score += idf * (tf * (BM25_K1 + 1.0)) / denominator;
        }
        if !score.is_finite() || score <= 0.0 {
            continue;
        }
        let message = &messages[doc.index];
        hits.push(RecallHit {
            index: doc.index,
            author: message.name.clone(),
            is_user: message.is_user,
            score,
            excerpt: build_excerpt(&message.mes, (match_start, match_end)),
        });
    }

    hits.sort_by(|left, right| {
        right
            .score
            .partial_cmp(&left.score)
            .unwrap_or(Ordering::Equal)
            .then_with(|| right.index.cmp(&left.index))
    });
    hits.truncate(limit);
    hits
}

fn is_cjk(ch: char) -> bool {
    let code = ch as u32;
    (0x3400..=0x4DBF).contains(&code)
        || (0x4E00..=0x9FFF).contains(&code)
        || (0xF900..=0xFAFF).contains(&code)
        || (0x3040..=0x30FF).contains(&code)
        || (0xAC00..=0xD7AF).contains(&code)
        || (0x20000..=0x2A6DF).contains(&code)
}

/// Tokenize into lowercase Latin/numeric tokens and CJK unigrams + bigrams,
/// tracking each token's character span in the original text.
fn tokenize_with_positions(text: &str) -> Vec<(String, usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0usize;
    while at < chars.len() {
        let ch = chars[at];
        if is_cjk(ch) {
            let run_start = at;
            while at < chars.len() && is_cjk(chars[at]) {
                at += 1;
            }
            for (offset, ch) in chars[run_start..at].iter().enumerate() {
                let index = run_start + offset;
                tokens.push((ch.to_string(), index, index + 1));
            }
            for (offset, pair) in chars[run_start..at].windows(2).enumerate() {
                let index = run_start + offset;
                let mut bigram = String::with_capacity(pair[0].len_utf8() + pair[1].len_utf8());
                bigram.push(pair[0]);
                bigram.push(pair[1]);
                tokens.push((bigram, index, index + 2));
            }
        } else if ch.is_alphanumeric() {
            let run_start = at;
            let mut token = String::new();
            while at < chars.len() && chars[at].is_alphanumeric() && !is_cjk(chars[at]) {
                for lowered in chars[at].to_lowercase() {
                    token.push(lowered);
                }
                at += 1;
            }
            tokens.push((token, run_start, at));
        } else {
            at += 1;
        }
    }
    tokens
}

fn build_excerpt(text: &str, match_span: (usize, usize)) -> String {
    let chars: Vec<char> = text.chars().collect();
    let total = chars.len();
    if total <= MAX_EXCERPT_CHARS {
        return text.to_string();
    }
    // Reserve one character for a leading and trailing ellipsis so the result
    // is always at most MAX_EXCERPT_CHARS characters.
    let content_budget = MAX_EXCERPT_CHARS - 2;
    let (match_start, match_end) = match_span;
    let center = (match_start.min(total - 1) + match_end.min(total)) / 2;
    let max_start = total.saturating_sub(content_budget);
    let start = center.saturating_sub(content_budget / 2).min(max_start);
    let end = (start + content_budget).min(total);
    let mut excerpt = String::new();
    if start > 0 {
        excerpt.push('…');
    }
    excerpt.extend(chars[start..end].iter());
    if end < total {
        excerpt.push('…');
    }
    excerpt
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(name: &str, is_user: bool, content: &str) -> ChatMessage {
        let mut message = if is_user {
            ChatMessage::user(name, content)
        } else {
            ChatMessage::character(name, content)
        };
        message.is_system = false;
        message
    }

    fn query(text: &str, limit: Option<usize>, exclude_last: Option<usize>) -> RecallQuery {
        RecallQuery {
            query: text.to_string(),
            limit,
            exclude_last,
        }
    }

    #[test]
    fn cjk_bigrams_match_names_and_places() {
        let messages = vec![
            msg("玩家", true, "我们在黑森林遇到了一位名叫阿尔萨斯的圣骑士。"),
            msg("守墓人", false, "阿尔萨斯拿出银色长剑，指向远处的钟楼。"),
            msg("酒馆老板", false, "他端来了两杯麦酒，并提到了黑森林的传说。"),
            msg("玩家", true, "今天天气不错。"),
        ];

        let hits = search_messages(&messages, &query("阿尔萨斯", None, Some(0)));
        let indices: Vec<usize> = hits.iter().map(|hit| hit.index).collect();
        assert_eq!(indices.len(), 2);
        assert!(indices.contains(&0));
        assert!(indices.contains(&1));
        assert!(hits.iter().all(|hit| hit.score > 0.0 && hit.excerpt.contains("阿尔萨斯")));

        let hits = search_messages(&messages, &query("酒馆", None, Some(0)));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].index, 2);
        assert_eq!(hits[0].author, "酒馆老板");
    }

    #[test]
    fn english_tokens_are_lowercased_and_ranked_by_frequency() {
        let messages = vec![
            msg("DM", false, "The Silver Sword glints in the dark."),
            msg("Player", true, "I test the silver sword, silver sword raised high."),
            msg("DM", false, "A goblin laughs."),
        ];

        let hits = search_messages(&messages, &query("Silver Sword", None, Some(0)));
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].index, 1);
        assert_eq!(hits[1].index, 0);
        assert!(hits[0].score > hits[1].score);
        assert_eq!(hits[0].author, "Player");
        assert!(hits[0].is_user);
    }

    #[test]
    fn skips_system_messages_and_last_exclude_count() {
        let mut system = msg("System", false, "dragon appears in the system prompt");
        system.is_system = true;
        let mut messages = vec![system, msg("DM", false, "ancient dragon sleeps here")];
        for index in 0..6 {
            messages.push(msg("DM", false, &format!("recent dragon mention {index}")));
        }

        let hits = search_messages(&messages, &query("dragon", None, None));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].index, 1);

        let recent_hits = search_messages(&messages, &query("dragon", Some(20), Some(0)));
        assert_eq!(recent_hits.len(), 7);
        assert!(recent_hits.iter().all(|hit| hit.index != 0));
    }

    #[test]
    fn limits_default_and_maximum_result_count() {
        let mut messages: Vec<ChatMessage> = (0..30)
            .map(|index| msg("DM", false, &format!("kraken sighting number {index}")))
            .collect();

        let default_hits = search_messages(&messages, &query("kraken", None, Some(0)));
        assert_eq!(default_hits.len(), DEFAULT_LIMIT);

        let limited = search_messages(&messages, &query("kraken", Some(2), Some(0)));
        assert_eq!(limited.len(), 2);

        let capped = search_messages(&messages, &query("kraken", Some(100), Some(0)));
        assert_eq!(capped.len(), MAX_LIMIT);

        let zero = search_messages(&messages, &query("kraken", Some(0), Some(0)));
        assert!(zero.is_empty());

        messages.push(msg("DM", false, "nothing here"));
        let excluded = search_messages(&messages, &query("nothing", None, Some(0)));
        assert_eq!(excluded.len(), 1);
    }

    #[test]
    fn excerpt_is_bounded_and_centered_on_first_match() {
        let content = format!("{}秘密宝藏{}", "甲".repeat(300), "乙".repeat(300));
        let messages = vec![msg("DM", false, &content)];
        let hits = search_messages(&messages, &query("秘密宝藏", None, Some(0)));
        assert_eq!(hits.len(), 1);
        let excerpt = &hits[0].excerpt;
        assert!(excerpt.contains("秘密宝藏"));
        assert!(excerpt.chars().count() <= MAX_EXCERPT_CHARS);
        assert!(excerpt.starts_with('…'));
        assert!(excerpt.ends_with('…'));
    }

    #[test]
    fn empty_or_unmatched_queries_return_no_hits() {
        let messages = vec![
            msg("DM", false, "the party enters the cave"),
            msg("Player", true, "we light a torch"),
        ];
        assert!(search_messages(&messages, &query("", None, Some(0))).is_empty());
        assert!(search_messages(&messages, &query("   !!!   ", None, Some(0))).is_empty());
        assert!(search_messages(&messages, &query("dragon", None, Some(0))).is_empty());
        assert!(search_messages(&[], &query("cave", None, Some(0))).is_empty());
        // Everything excluded by default count.
        assert!(search_messages(&messages[..2], &query("cave", None, None)).is_empty());
    }

    #[test]
    fn hit_index_is_absolute_slice_index() {
        let messages = vec![
            msg("DM", false, "rumor of a dragon"),
            msg("Player", true, "let us rest"),
            msg("DM", false, "you hear claws"),
            msg("Player", true, "we run"),
        ];
        let hits = search_messages(&messages, &query("dragon", None, Some(1)));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].index, 0);
    }

    #[test]
    fn tokenizer_emits_cjk_unigrams_and_bigrams_plus_latin_tokens() {
        let tokens: Vec<String> = tokenize_with_positions("酒馆 d20+5")
            .into_iter()
            .map(|(token, _, _)| token)
            .collect();
        assert!(tokens.contains(&"酒".to_string()));
        assert!(tokens.contains(&"酒馆".to_string()));
        assert!(tokens.contains(&"d20".to_string()));
        assert!(tokens.contains(&"5".to_string()));
        assert!(!tokens.contains(&"d20+5".to_string()));
    }
}
