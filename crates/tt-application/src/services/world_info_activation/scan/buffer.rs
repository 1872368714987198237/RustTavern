//! The text entries are matched against: scanned messages, card fields,
//! injected prompts and recursion output.

use tt_domain::models::world_info_entry::{SelectiveLogic, WorldInfoEntry, WorldInfoSettings};

use crate::services::native_regex_service::RegexCache;

use super::matcher::key_matches;
use super::{GlobalScanData, MAX_SCAN_DEPTH, MATCHER, ScanState};

/// The text entries are matched against.
pub(super) struct Buffer<'a> {
    pub(super) messages: &'a [String],
    pub(super) injects: &'a [String],
    pub(super) recurse: Vec<String>,
    pub(super) scan: &'a GlobalScanData,
    /// How much deeper than the setting the minimum-activations pass looks.
    pub(super) skew: f64,
}

impl Buffer<'_> {
    pub(super) fn depth(&self, settings: &WorldInfoSettings) -> f64 {
        settings.depth + self.skew
    }

    pub(super) fn has_recurse(&self) -> bool {
        !self.recurse.is_empty()
    }

    pub(super) fn text_for(&self, entry: &WorldInfoEntry, settings: &WorldInfoSettings, state: ScanState) -> String {
        let depth = entry.scan_depth.unwrap_or(self.depth(settings));
        if depth <= 0.0 {
            return String::new();
        }
        let depth = (depth as usize).min(MAX_SCAN_DEPTH).min(self.messages.len());
        let mut pieces: Vec<String> = self.messages[..depth]
            .iter()
            .map(|message| format!("{MATCHER}{}", message.trim()))
            .collect();
        let extras = [
            (entry.match_persona_description, &self.scan.persona_description),
            (entry.match_character_description, &self.scan.character_description),
            (entry.match_character_personality, &self.scan.character_personality),
            (entry.match_character_depth_prompt, &self.scan.character_depth_prompt),
            (entry.match_scenario, &self.scan.scenario),
            (entry.match_creator_notes, &self.scan.creator_notes),
        ];
        for (wanted, text) in extras {
            if wanted && !text.is_empty() {
                pieces.push(format!("{MATCHER}{text}"));
            }
        }
        for inject in self.injects {
            pieces.push(format!("{MATCHER}{inject}"));
        }
        if state != ScanState::MinActivations {
            for text in &self.recurse {
                pieces.push(format!("{MATCHER}{text}"));
            }
        }
        pieces.join(&format!("\n{MATCHER}"))
    }

    /// How well an entry's keys match: the number of primary keys that
    /// occur, plus the secondary ones when the logic rewards them.
    pub(super) fn score(&self, entry: &WorldInfoEntry, settings: &WorldInfoSettings, state: ScanState, cache: &mut RegexCache) -> usize {
        let text = self.text_for(entry, settings, state);
        let mut count = |keys: &[String]| {
            keys.iter().filter(|key| key_matches(cache, &text, key.trim(), entry, settings)).count()
        };
        let primary = count(&entry.key);
        if primary == 0 {
            return 0;
        }
        let secondary = count(&entry.keysecondary);
        if !entry.keysecondary.is_empty() {
            match entry.selective_logic {
                SelectiveLogic::AndAny => return primary + secondary,
                SelectiveLogic::AndAll if secondary == entry.keysecondary.len() => return primary + secondary,
                _ => {}
            }
        }
        primary
    }
}
