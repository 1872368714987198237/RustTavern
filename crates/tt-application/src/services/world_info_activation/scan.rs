//! The activation scan: which entries of a book fire for a chat, and where
//! their content goes.
//!
//! This is the legacy `checkWorldInfo` — its buffer, timed effects,
//! recursion, groups, probability and budget — as a pure function over what
//! the caller collects. Three things are injected: how macros expand, how
//! tokens are counted, and what the prompt-side regex rules do to content.
//!
//! The scan works in loops. Each loop looks for entries whose keys occur in
//! the scanned text: the newest messages, plus the card fields an entry asks
//! for, plus what earlier loops activated (recursion). What fires in a loop
//! is filtered by its groups, then by probability, then by the budget. A
//! loop with nothing new ends the scan; a minimum number of activations
//! makes it look one message deeper instead.
//!
//! Timed effects (sticky, cooldown) are stored under `world.uid` of the
//! entry; the legacy frontend found the entry again through a hash of its
//! JSON, which cannot be reproduced here — the key carries the meaning.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;
use ts_rs::TS;
use tt_domain::models::world_info_entry::{EntryPosition, EntryRole, SelectiveLogic, WorldInfoEntry, WorldInfoSettings};

use crate::services::native_regex_service::RegexCache;

mod buffer;
mod decorators;
mod groups;
mod matcher;
mod timed;

use self::buffer::Buffer;
use self::decorators::{ACTIVATE, DONT_ACTIVATE};
use self::groups::GroupContext;
use self::matcher::{character_filter_allows, key_matches, triggers_allow};
pub(super) use self::decorators::prepare;
pub use self::timed::{TimedEffect, TimedEffectsState};

/// No entry scans further back than this, whatever its `scanDepth` says.
pub(super) const MAX_SCAN_DEPTH: usize = 1000;
/// Separates the scanned messages, so a key cannot match across two of them.
pub(super) const MATCHER: char = '\u{1}';

/// What the card and the persona say, for entries that ask to be matched
/// against them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GlobalScanData {
    pub persona_description: String,
    pub character_description: String,
    pub character_personality: String,
    pub character_depth_prompt: String,
    pub scenario: String,
    pub creator_notes: String,
    /// One of the generation types; `normal` for an ordinary reply.
    pub trigger: String,
}

/// What the scan may read.
#[derive(Debug, Clone)]
pub struct ScanRequest<'a> {
    /// The messages to scan, newest first, already `Name: message` when the
    /// settings say so.
    pub messages: &'a [String],
    /// Every entry of every book in scope, in the insertion order.
    pub entries: &'a [WorldInfoEntry],
    pub settings: &'a WorldInfoSettings,
    pub timed_effects: &'a TimedEffectsState,
    /// How many messages the chat has — the clock of the timed effects.
    pub chat_length: usize,
    pub scan: GlobalScanData,
    /// The open character's file name, for `characterFilter.names`.
    pub character_file_name: Option<&'a str>,
    pub character_tags: &'a [String],
    /// Prompts other features injected with "scan" set.
    pub injects: &'a [String],
    /// The context size the budget is a share of.
    pub max_context: f64,
    /// Only find out what would fire: timed effects are read, not written.
    pub dry_run: bool,
}

/// The callbacks the scan needs from outside.
pub struct Hooks<'a> {
    /// `substituteParams`, for keys and content.
    pub expand_macros: &'a dyn Fn(&str) -> String,
    /// A token count for a text.
    pub count_tokens: &'a dyn Fn(&str) -> f64,
    /// The prompt-side rules for world info content: the text, and the depth
    /// for an entry at a depth.
    pub prompt_rules: &'a dyn Fn(&str, Option<usize>) -> String,
    /// Uniform in `[0, 1)`.
    pub random: &'a mut dyn FnMut() -> f64,
}

/// An entry that fired.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ActivatedEntry {
    pub world: String,
    pub uid: u64,
    pub comment: String,
    /// After macros; before the prompt rules.
    pub content: String,
    pub order: f64,
    pub position: EntryPosition,
}

/// Entries placed at a depth in the chat.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct DepthEntries {
    pub depth: f64,
    pub role: EntryRole,
    /// In the order the prompt shows them.
    pub entries: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
pub struct Activation {
    /// Goes before the character definitions.
    pub before: Vec<String>,
    /// Goes after them.
    pub after: Vec<String>,
    /// `(true, text)` before the example messages, `(false, text)` after.
    pub examples: Vec<(bool, String)>,
    pub depth_entries: Vec<DepthEntries>,
    pub author_note_before: Vec<String>,
    pub author_note_after: Vec<String>,
    pub outlets: BTreeMap<String, Vec<String>>,
    /// Every entry that fired, in the order it did.
    pub activated: Vec<ActivatedEntry>,
    /// Every entry in scope, with whether and why it fired.
    #[serde(default)]
    pub entry_reports: Vec<EntryReport>,
    /// The timed effects to store with the chat afterwards.
    pub timed_effects: TimedEffectsState,
    /// How many loops the scan took.
    pub loops: usize,
    pub budget_overflowed: bool,
}

/// One world-info entry in scope, for the prompt inspector.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct EntryReport {
    pub world: String,
    pub uid: u64,
    pub comment: String,
    pub keys: Vec<String>,
    pub constant: bool,
    pub activated: bool,
    pub skip_reason: Option<String>,
    pub matched_keys: Vec<String>,
    pub position: EntryPosition,
    pub depth: u32,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScanState {
    Initial,
    MinActivations,
    Recursion,
    Done,
}

/// Runs the scan.
pub fn activate(request: &ScanRequest<'_>, hooks: &mut Hooks<'_>) -> Activation {
    let settings = request.settings;
    let entries = request.entries;
    let chat_length = request.chat_length as f64;
    let prepared: Vec<(Vec<String>, String)> = entries.iter().map(|entry| prepare(&entry.content)).collect();

    // Timed effects: which entries are sticky, cooling down or delayed.
    let mut timed = request.timed_effects.clone();
    let by_key: HashMap<String, usize> = entries.iter().enumerate().map(|(index, entry)| (entry.key(), index)).collect();
    let mut sticky: BTreeSet<usize> = BTreeSet::new();
    let mut cooldown: BTreeSet<usize> = BTreeSet::new();
    let mut delay: BTreeSet<usize> = BTreeSet::new();
    if !request.dry_run {
        for (key, effect) in request.timed_effects.sticky.clone() {
            let index = by_key.get(&key).copied();
            if chat_length <= effect.start && !effect.protected {
                timed.sticky.remove(&key);
                continue;
            }
            let Some(index) = index else {
                if chat_length >= effect.end {
                    timed.sticky.remove(&key);
                }
                continue;
            };
            if entries[index].sticky.is_none() {
                timed.sticky.remove(&key);
                continue;
            }
            if chat_length >= effect.end {
                // A sticky that ended starts the entry's cooldown.
                timed.sticky.remove(&key);
                if let Some(length) = entries[index].cooldown {
                    timed.cooldown.insert(
                        key,
                        TimedEffect {
                            hash: None,
                            start: chat_length,
                            end: chat_length + length,
                            protected: true,
                        },
                    );
                }
                continue;
            }
            sticky.insert(index);
        }
        for (key, effect) in timed.cooldown.clone() {
            let index = by_key.get(&key).copied();
            if chat_length <= effect.start && !effect.protected {
                timed.cooldown.remove(&key);
                continue;
            }
            let Some(index) = index else {
                if chat_length >= effect.end {
                    timed.cooldown.remove(&key);
                }
                continue;
            };
            if entries[index].cooldown.is_none() {
                timed.cooldown.remove(&key);
                continue;
            }
            if chat_length >= effect.end {
                timed.cooldown.remove(&key);
                continue;
            }
            cooldown.insert(index);
        }
    }
    for (index, entry) in entries.iter().enumerate() {
        if let Some(until) = entry.delay
            && chat_length < until
        {
            delay.insert(index);
        }
    }

    let mut buffer = Buffer {
        messages: request.messages,
        injects: request.injects,
        recurse: Vec::new(),
        scan: &request.scan,
        skew: 0.0,
    };
    let mut cache = RegexCache::new(256);
    let expand = hooks.expand_macros;

    let mut budget = (settings.budget_percent * request.max_context / 100.0).round();
    if budget == 0.0 {
        budget = 1.0;
    }
    if settings.budget_cap > 0.0 && budget > settings.budget_cap {
        budget = settings.budget_cap;
    }

    // Recursion levels entries may wait for, lowest first.
    let mut recursion_levels: Vec<f64> = entries
        .iter()
        .filter(|entry| entry.delay_until_recursion != 0.0)
        .map(|entry| entry.delay_until_recursion)
        .collect();
    recursion_levels.sort_by(f64::total_cmp);
    recursion_levels.dedup();
    let mut current_level = recursion_levels.first().copied().unwrap_or(0.0);
    if !recursion_levels.is_empty() {
        recursion_levels.remove(0);
    }

    let mut state = ScanState::Initial;
    let mut loops = 0;
    let mut all_activated: Vec<usize> = Vec::new();
    let mut failed_probability: BTreeSet<usize> = BTreeSet::new();
    let mut matched_by_entry: HashMap<usize, Vec<String>> = HashMap::new();
    let mut failed_selective: BTreeSet<usize> = BTreeSet::new();
    let mut activated_content: HashMap<usize, String> = HashMap::new();
    let mut all_activated_text = String::new();
    let mut budget_overflowed = false;

    while state != ScanState::Done {
        if settings.max_recursion_steps > 0.0 && loops >= settings.max_recursion_steps as usize {
            break;
        }
        loops += 1;
        let mut next = ScanState::Done;

        // What fires in this loop.
        let mut fired: Vec<usize> = Vec::new();
        'entry: for (index, entry) in entries.iter().enumerate() {
            if failed_probability.contains(&index) || all_activated.contains(&index) {
                continue;
            }
            if entry.disable || !triggers_allow(entry, &request.scan.trigger) || !character_filter_allows(entry, request) {
                continue;
            }
            let is_sticky = sticky.contains(&index);
            if delay.contains(&index) || (cooldown.contains(&index) && !is_sticky) {
                continue;
            }
            if state != ScanState::Recursion && entry.delay_until_recursion != 0.0 && !is_sticky {
                continue;
            }
            if state == ScanState::Recursion && entry.delay_until_recursion != 0.0 && entry.delay_until_recursion > current_level && !is_sticky {
                continue;
            }
            if state == ScanState::Recursion && settings.recursive && entry.exclude_recursion && !is_sticky {
                continue;
            }
            let decorators = &prepared[index].0;
            if decorators.iter().any(|decorator| decorator.starts_with(ACTIVATE)) {
                fired.push(index);
                continue;
            }
            if decorators.iter().any(|decorator| decorator.starts_with(DONT_ACTIVATE)) {
                continue;
            }
            if entry.constant || is_sticky {
                fired.push(index);
                continue;
            }
            if entry.key.is_empty() {
                continue;
            }
            let text = buffer.text_for(entry, settings, state);
            let mut matched_keys: Vec<String> = Vec::new();
            let mut primary_any = false;
            for key in &entry.key {
                let expanded = expand(key);
                if !expanded.trim().is_empty() && key_matches(&mut cache, &text, expanded.trim(), entry, settings) {
                    primary_any = true;
                    matched_keys.push(key.clone());
                }
            }
            if !primary_any {
                continue;
            }
            if entry.selective && !entry.keysecondary.is_empty() {
                let mut any = false;
                let mut all = true;
                let mut matched_secondary: Vec<String> = Vec::new();
                for key in &entry.keysecondary {
                    let expanded = expand(key);
                    let matched = !expanded.trim().is_empty() && key_matches(&mut cache, &text, expanded.trim(), entry, settings);
                    if matched {
                        any = true;
                        matched_secondary.push(key.clone());
                    } else {
                        all = false;
                    }
                }
                let satisfied = match entry.selective_logic {
                    SelectiveLogic::AndAny => any,
                    SelectiveLogic::NotAll => !all,
                    SelectiveLogic::NotAny => !any,
                    SelectiveLogic::AndAll => all,
                };
                if !satisfied {
                    matched_by_entry.insert(index, matched_keys);
                    failed_selective.insert(index);
                    continue 'entry;
                }
                matched_keys.extend(matched_secondary);
            }
            matched_by_entry.insert(index, matched_keys);
            fired.push(index);
        }

        // Sticky entries first, then in insertion order.
        fired.sort_by_key(|index| (!sticky.contains(index), *index));

        GroupContext {
            entries,
            settings,
            sticky: &sticky,
            cooldown: &cooldown,
            delay: &delay,
            buffer: &buffer,
            state,
            cache: &mut cache,
        }
        .filter(&mut fired, &all_activated, hooks.random);

        // Probability, then budget.
        let text_tokens = (hooks.count_tokens)(&all_activated_text);
        let mut new_content = String::new();
        let mut ignoring_budget = fired.iter().filter(|index| entries[**index].ignore_budget).count();
        for index in &fired {
            let entry = &entries[*index];
            ignoring_budget = ignoring_budget.saturating_sub(usize::from(entry.ignore_budget));
            if budget_overflowed && !entry.ignore_budget {
                if ignoring_budget > 0 {
                    continue;
                }
                break;
            }
            if entry.use_probability && entry.probability != 100.0 && !sticky.contains(index) {
                let roll = (hooks.random)() * 100.0;
                if roll > entry.probability {
                    failed_probability.insert(*index);
                    continue;
                }
            }
            let content = expand(&prepared[*index].1);
            new_content.push_str(&content);
            new_content.push('\n');
            let content_tokens = if entry.ignore_budget {
                0.0
            } else {
                (hooks.count_tokens)(&new_content)
            };
            if !entry.ignore_budget && text_tokens + content_tokens >= budget {
                budget_overflowed = true;
                continue;
            }
            all_activated.push(*index);
            activated_content.insert(*index, content);
        }

        let successful: Vec<usize> = fired.iter().copied().filter(|index| !failed_probability.contains(index)).collect();
        let for_recursion: Vec<usize> = successful.iter().copied().filter(|index| !entries[*index].prevent_recursion).collect();

        if settings.recursive && !budget_overflowed && !for_recursion.is_empty() {
            next = ScanState::Recursion;
        }
        if next == ScanState::Done && settings.recursive && !budget_overflowed && state == ScanState::MinActivations && buffer.has_recurse() {
            next = ScanState::Recursion;
        }
        let depth_now = buffer.depth(settings);
        let minimum_not_reached = settings.min_activations > 0.0 && (all_activated.len() as f64) < settings.min_activations;
        if next == ScanState::Done && !budget_overflowed && minimum_not_reached {
            let over_max = (settings.min_activations_depth_max > 0.0 && depth_now > settings.min_activations_depth_max)
                || depth_now > request.messages.len() as f64;
            if !over_max {
                buffer.skew += 1.0;
                next = ScanState::MinActivations;
            }
        }
        if next == ScanState::Done && !recursion_levels.is_empty() {
            current_level = recursion_levels.remove(0);
            next = ScanState::Recursion;
        }

        state = next;
        if state != ScanState::Done {
            let text = for_recursion
                .iter()
                .filter_map(|index| activated_content.get(index))
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            if !text.is_empty() {
                buffer.recurse.push(text.clone());
                all_activated_text = format!("{text}\n{all_activated_text}");
            }
        }
    }

    // Where what fired goes: by descending order, each bucket ending in
    // ascending order, as the legacy `unshift` left them.
    let mut ordered = all_activated.clone();
    ordered.sort_by(|left, right| entries[*right].order.partial_cmp(&entries[*left].order).unwrap_or(Ordering::Equal));
    let mut activation = Activation {
        loops,
        budget_overflowed,
        ..Default::default()
    };
    for index in &ordered {
        let entry = &entries[*index];
        let regex_depth = (entry.position == EntryPosition::AtDepth).then_some(entry.depth as usize);
        let content = (hooks.prompt_rules)(&activated_content[index], regex_depth);
        if content.is_empty() {
            continue;
        }
        match entry.position {
            EntryPosition::Before => activation.before.push(content),
            EntryPosition::After => activation.after.push(content),
            EntryPosition::ExampleMessagesTop => activation.examples.push((true, content)),
            EntryPosition::ExampleMessagesBottom => activation.examples.push((false, content)),
            EntryPosition::AuthorNoteTop => activation.author_note_before.push(content),
            EntryPosition::AuthorNoteBottom => activation.author_note_after.push(content),
            EntryPosition::AtDepth => {
                let depth = entry.depth;
                let role = entry.role;
                match activation.depth_entries.iter_mut().find(|group| group.depth == depth && group.role == role) {
                    Some(group) => group.entries.push(content),
                    None => activation.depth_entries.push(DepthEntries { depth, role, entries: vec![content] }),
                }
            }
            EntryPosition::Outlet => {
                if !entry.outlet_name.is_empty() {
                    activation.outlets.entry(entry.outlet_name.clone()).or_default().push(content);
                }
            }
        }
        activation.activated.push(ActivatedEntry {
            world: entry.world.clone(),
            uid: entry.uid,
            comment: entry.comment.clone(),
            content: activated_content[index].clone(),
            order: entry.order,
            position: entry.position,
        });
    }
    for bucket in [&mut activation.before, &mut activation.after, &mut activation.author_note_before, &mut activation.author_note_after] {
        bucket.reverse();
    }
    activation.examples.reverse();
    for group in &mut activation.depth_entries {
        group.entries.reverse();
    }

    // Sticky and cooldown intervals start for what fired.
    if !request.dry_run {
        for index in &all_activated {
            for (length, store) in [(entries[*index].sticky, &mut timed.sticky), (entries[*index].cooldown, &mut timed.cooldown)] {
                if let Some(length) = length {
                    let key = entries[*index].key();
                    store.entry(key).or_insert_with(|| TimedEffect {
                        hash: None,
                        start: chat_length,
                        end: chat_length + length,
                        protected: false,
                    });
                }
            }
        }
    }
    activation.timed_effects = timed;
    let mut entry_reports = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let activated = all_activated.contains(&index);
        let decorators = &prepared[index].0;
        let skip_reason = if activated {
            None
        } else if entry.disable {
            Some("disabled".to_string())
        } else if !triggers_allow(entry, &request.scan.trigger) {
            Some("generation type filtered".to_string())
        } else if !character_filter_allows(entry, request) {
            Some("character filter".to_string())
        } else if delay.contains(&index) {
            Some("delay not reached".to_string())
        } else if cooldown.contains(&index) && !sticky.contains(&index) {
            Some("cooldown".to_string())
        } else if failed_probability.contains(&index) {
            Some("probability missed".to_string())
        } else if budget_overflowed {
            Some("world info budget exceeded".to_string())
        } else if decorators.iter().any(|decorator| decorator.starts_with(DONT_ACTIVATE)) {
            Some("@@dont_activate".to_string())
        } else if failed_selective.contains(&index) {
            Some("secondary keys not satisfied".to_string())
        } else if entry.delay_until_recursion != 0.0 {
            Some("awaiting recursion".to_string())
        } else if entry.key.is_empty() && !entry.constant {
            Some("no keys".to_string())
        } else if matched_by_entry.contains_key(&index) {
            Some("budget or group filter".to_string())
        } else {
            Some("keys not matched".to_string())
        };
        let content = activated_content
            .get(&index)
            .cloned()
            .unwrap_or_else(|| prepared[index].1.clone());
        entry_reports.push(EntryReport {
            world: entry.world.clone(),
            uid: entry.uid,
            comment: entry.comment.clone(),
            keys: entry.key.clone(),
            constant: entry.constant,
            activated,
            skip_reason,
            matched_keys: matched_by_entry.get(&index).cloned().unwrap_or_default(),
            position: entry.position,
            depth: entry.depth.max(0.0).round() as u32,
            content,
        });
    }
    activation.entry_reports = entry_reports;
    activation
}
