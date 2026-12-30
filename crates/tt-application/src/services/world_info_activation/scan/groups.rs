//! Group filtering: entries that share a group compete for activation.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use tt_domain::models::world_info_entry::{WorldInfoEntry, WorldInfoSettings};

use crate::services::native_regex_service::RegexCache;

use super::buffer::Buffer;
use super::ScanState;

/// What the group filter needs to see.
pub(super) struct GroupContext<'a> {
    pub(super) entries: &'a [WorldInfoEntry],
    pub(super) settings: &'a WorldInfoSettings,
    pub(super) sticky: &'a std::collections::BTreeSet<usize>,
    pub(super) cooldown: &'a std::collections::BTreeSet<usize>,
    pub(super) delay: &'a std::collections::BTreeSet<usize>,
    pub(super) buffer: &'a Buffer<'a>,
    pub(super) state: ScanState,
    pub(super) cache: &'a mut RegexCache,
}

impl GroupContext<'_> {
    /// Entries that share a group compete: a sticky one wins outright, then
    /// scoring, then priority or weight pick one of the rest.
    pub(super) fn filter(&mut self, fired: &mut Vec<usize>, all_activated: &[usize], random: &mut dyn FnMut() -> f64) {
        let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for &index in fired.iter() {
            for group in self.entries[index].groups() {
                grouped.entry(group.to_string()).or_default().push(index);
            }
        }
        if grouped.is_empty() {
            return;
        }

        let mut has_sticky: BTreeMap<&str, bool> = BTreeMap::new();
        for (name, group) in &grouped {
            let stickies: Vec<usize> = group.iter().copied().filter(|index| self.sticky.contains(index)).collect();
            has_sticky.insert(name.as_str(), !stickies.is_empty());
            for &index in group {
                let losing = (!stickies.is_empty() && !stickies.contains(&index))
                    || self.cooldown.contains(&index)
                    || self.delay.contains(&index);
                if losing {
                    remove(fired, index);
                }
            }
        }

        for (name, group) in &grouped {
            if !self.settings.use_group_scoring && !group.iter().any(|index| self.entries[*index].use_group_scoring == Some(true)) {
                continue;
            }
            if has_sticky.get(name.as_str()) == Some(&true) {
                continue;
            }
            let (buffer, entries, settings, state) = (self.buffer, self.entries, self.settings, self.state);
            let scores: Vec<usize> = group
                .iter()
                .map(|index| buffer.score(&entries[*index], settings, state, self.cache))
                .collect();
            let best = scores.iter().copied().max().unwrap_or(0);
            for (index, score) in group.iter().zip(&scores) {
                let scored = self.entries[*index].use_group_scoring.unwrap_or(self.settings.use_group_scoring);
                if scored && *score < best {
                    remove(fired, *index);
                }
            }
        }

        for (name, group) in &grouped {
            if has_sticky.get(name.as_str()) == Some(&true) {
                continue;
            }
            // Something of this group already fired in an earlier loop.
            if all_activated.iter().any(|index| self.entries[*index].group == *name) {
                for &index in group {
                    remove(fired, index);
                }
                continue;
            }
            if group.len() <= 1 {
                continue;
            }
            let by_order = |left: usize, right: usize| {
                self.entries[right]
                    .order
                    .partial_cmp(&self.entries[left].order)
                    .unwrap_or(Ordering::Equal)
            };
            let mut priorities: Vec<usize> = group.iter().copied().filter(|index| self.entries[*index].group_override).collect();
            if !priorities.is_empty() {
                priorities.sort_by(|left, right| by_order(*left, *right));
                for &index in group {
                    if index != priorities[0] {
                        remove(fired, index);
                    }
                }
                continue;
            }
            let total: f64 = group.iter().map(|index| self.entries[*index].group_weight).sum();
            let roll = random() * total;
            let mut current = 0.0;
            let mut winner = None;
            for index in group {
                current += self.entries[*index].group_weight;
                if roll <= current {
                    winner = Some(*index);
                    break;
                }
            }
            if let Some(winner) = winner {
                for &index in group {
                    if index != winner {
                        remove(fired, index);
                    }
                }
            }
        }
    }
}

fn remove(fired: &mut Vec<usize>, index: usize) {
    if let Some(at) = fired.iter().position(|held| *held == index) {
        fired.remove(at);
    }
}
