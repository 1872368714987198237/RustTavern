//! Key and regex matching for world-info entries, plus the entry-level
//! trigger and character filters.

use tt_domain::models::world_info_entry::{WorldInfoEntry, WorldInfoSettings};

use crate::services::native_regex_service::RegexCache;
use crate::services::regex_service::js_regex;

use super::ScanRequest;

/// A key in `/pattern/flags` form (flags `g i m s u y`), with no unescaped
/// slash inside the pattern — the legacy `parseRegexFromString`.
fn regex_key(needle: &str) -> Option<(String, String)> {
    let rest = needle.strip_prefix('/')?;
    let close = rest.rfind('/')?;
    let pattern = &rest[..close];
    let flags = &rest[close + 1..];
    if pattern.is_empty() || !flags.chars().all(|flag| "gimsuy".contains(flag)) {
        return None;
    }
    // `\/` stands for a slash; a bare one cannot occur in the pattern.
    let mut out = String::with_capacity(pattern.len());
    let mut chars = pattern.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if chars.peek() == Some(&'/') {
                out.push('/');
                chars.next();
            } else {
                out.push('\\');
            }
        } else if ch == '/' {
            return None;
        } else {
            out.push(ch);
        }
    }
    Some((out, flags.to_string()))
}

/// Whether `needle` occurs in `haystack`: as a regex when written as one,
/// else as text, honouring the entry's case and whole-word settings.
pub(super) fn key_matches(cache: &mut RegexCache, haystack: &str, needle: &str, entry: &WorldInfoEntry, settings: &WorldInfoSettings) -> bool {
    if let Some((pattern, flags)) = regex_key(needle) {
        let Ok(flags) = js_regex::regress_flags(&flags) else {
            return false;
        };
        return cache
            .get_or_compile(&pattern, &flags)
            .map(|regex| regex.find(haystack).is_some())
            .unwrap_or(false);
    }
    let case_sensitive = entry.case_sensitive.unwrap_or(settings.case_sensitive);
    let whole_words = entry.match_whole_words.unwrap_or(settings.match_whole_words);
    let lower_haystack;
    let lower_needle;
    let (haystack, needle) = if case_sensitive {
        (haystack, needle)
    } else {
        lower_haystack = haystack.to_lowercase();
        lower_needle = needle.to_lowercase();
        (lower_haystack.as_str(), lower_needle.as_str())
    };
    if whole_words && needle.split_whitespace().count() == 1 {
        return contains_whole_word(haystack, needle);
    }
    haystack.contains(needle)
}

/// The needle with no word character touching it on either side.
fn contains_whole_word(haystack: &str, needle: &str) -> bool {
    let is_word = |ch: char| ch.is_ascii_alphanumeric() || ch == '_';
    haystack.match_indices(needle).any(|(start, _)| {
        let end = start + needle.len();
        let before = haystack[..start].chars().next_back().is_some_and(is_word);
        let after = haystack[end..].chars().next().is_some_and(is_word);
        !before && !after
    })
}

pub(super) fn triggers_allow(entry: &WorldInfoEntry, trigger: &str) -> bool {
    entry.triggers.is_empty() || entry.triggers.iter().any(|allowed| allowed == trigger)
}

pub(super) fn character_filter_allows(entry: &WorldInfoEntry, request: &ScanRequest<'_>) -> bool {
    let Some(filter) = &entry.character_filter else {
        return true;
    };
    if !filter.names.is_empty() {
        let included = request.character_file_name.is_some_and(|name| filter.names.iter().any(|allowed| allowed == name));
        if if filter.is_exclude { included } else { !included } {
            return false;
        }
    }
    if !filter.tags.is_empty() {
        let included = request.character_tags.iter().any(|tag| filter.tags.contains(tag));
        if if filter.is_exclude { included } else { !included } {
            return false;
        }
    }
    true
}
