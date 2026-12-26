//! World info activation: which books are in scope, and running the scan.
//!
//! [`collect_entries`] mirrors the legacy `getSortedEntries`: the chat's
//! book and the persona's book come first, each sorted by descending order,
//! then the global and the character's books in the order the insertion
//! strategy picks. [`scan::activate`] is the scan itself.
//!
//! Token counting is injected; [`estimate_tokens`] is the fallback used
//! until prompt assembly counts with the real tokenizer.

pub mod scan;

use tt_domain::models::world_info::WorldInfo;
use tt_domain::models::world_info_entry::WorldInfoEntry;

pub use scan::{Activation, ActivatedEntry, DepthEntries, EntryReport, GlobalScanData, Hooks, ScanRequest, TimedEffect, TimedEffectsState, activate};

/// The books in scope, by where they were selected.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoreBooks {
    /// `world_info`: the globally selected books.
    pub global: Vec<(String, WorldInfo)>,
    /// The open character's books: its `data.extensions.world` and extra books.
    pub character: Vec<(String, WorldInfo)>,
    /// `chat_metadata.world_info`.
    pub chat: Option<(String, WorldInfo)>,
    /// `power_user.persona_description_lorebook`.
    pub persona: Option<(String, WorldInfo)>,
}

/// Every entry in scope, in the order the legacy frontend listed them.
pub fn collect_entries(books: &LoreBooks, strategy: u8) -> Vec<WorldInfoEntry> {
    let of = |book: &(String, WorldInfo)| WorldInfoEntry::from_book(&book.0, &book.1);
    let by_order = |left: &WorldInfoEntry, right: &WorldInfoEntry| {
        right.order.partial_cmp(&left.order).unwrap_or(std::cmp::Ordering::Equal)
    };
    let selected: Vec<String> = books.global.iter().map(|(name, _)| name.clone()).collect();
    let chat_name = books.chat.as_ref().map(|(name, _)| name.clone());
    let persona_name = books.persona.as_ref().map(|(name, _)| name.clone());

    let mut chat: Vec<WorldInfoEntry> = books.chat.iter().flat_map(of).collect();
    chat.sort_by(by_order);
    let mut persona: Vec<WorldInfoEntry> = books.persona.iter().flat_map(of).collect();
    persona.sort_by(by_order);

    // A character book that is already selected, bound to the chat or the
    // persona's, is not listed twice.
    let character: Vec<WorldInfoEntry> = books
        .character
        .iter()
        .filter(|(name, _)| !selected.contains(name) && chat_name.as_deref() != Some(name.as_str()) && persona_name.as_deref() != Some(name.as_str()))
        .flat_map(of)
        .collect();
    let global: Vec<WorldInfoEntry> = books.global.iter().flat_map(of).collect();

    let mut rest = match strategy {
        1 => {
            // Character first.
            let mut character = character;
            character.sort_by(by_order);
            let mut global = global;
            global.sort_by(by_order);
            character.extend(global);
            character
        }
        2 => {
            // Global first.
            let mut global = global;
            global.sort_by(by_order);
            let mut character = character;
            character.sort_by(by_order);
            global.extend(character);
            global
        }
        _ => {
            // Evenly: both together.
            let mut all = global;
            all.extend(character);
            all.sort_by(by_order);
            all
        }
    };
    let mut entries = chat;
    entries.extend(persona);
    entries.append(&mut rest);
    entries
}

/// The messages the scan reads, newest first.
pub fn scan_messages(messages: &[ChatLine<'_>], include_names: bool) -> Vec<String> {
    messages
        .iter()
        .rev()
        .filter(|line| !line.is_system)
        .map(|line| {
            if include_names {
                format!("{}: {}", line.name, line.mes)
            } else {
                line.mes.to_string()
            }
        })
        .collect()
}

/// One message of the chat, reduced to what the scan reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChatLine<'a> {
    pub name: &'a str,
    pub mes: &'a str,
    pub is_system: bool,
}

/// A token count good enough for a budget: a token per CJK character, one
/// per four other characters.
pub fn estimate_tokens(text: &str) -> f64 {
    let mut cjk = 0.0_f64;
    let mut other = 0.0_f64;
    for ch in text.chars() {
        if ('\u{3000}'..='\u{9fff}').contains(&ch) || ('\u{ac00}'..='\u{d7af}').contains(&ch) || ('\u{ff00}'..='\u{ffef}').contains(&ch) {
            cjk += 1.0;
        } else if !ch.is_whitespace() {
            other += 1.0;
        }
    }
    cjk + (other / 4.0).ceil()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::json;
    use tt_domain::models::world_info_entry::{EntryPosition, SelectiveLogic, WorldInfoSettings};

    use super::*;
    use super::scan::prepare;

    fn book(name: &str, entries: &[(u64, i64, &str)]) -> (String, WorldInfo) {
        let entries: serde_json::Map<String, serde_json::Value> = entries
            .iter()
            .map(|(uid, order, key)| {
                (
                    uid.to_string(),
                    json!({ "key": [key], "content": format!("{name}-{uid}"), "order": *order }),
                )
            })
            .collect();
        (
            name.to_string(),
            WorldInfo {
                name: name.to_string(),
                data: json!({ "entries": entries }),
            },
        )
    }

    fn settings(recursive: bool) -> WorldInfoSettings {
        WorldInfoSettings {
            recursive,
            depth: 10.0,
            ..Default::default()
        }
    }

    fn request<'a>(entries: &'a [WorldInfoEntry], messages: &'a [String], settings: &'a WorldInfoSettings, timed: &'a TimedEffectsState, chat_length: usize) -> ScanRequest<'a> {
        ScanRequest {
            messages,
            entries,
            settings,
            timed_effects: timed,
            chat_length,
            scan: GlobalScanData {
                trigger: "normal".to_string(),
                ..Default::default()
            },
            character_file_name: None,
            character_tags: &[],
            injects: &[],
            max_context: 100_000.0,
            dry_run: false,
        }
    }

    /// A scan with nothing random in it. `messages` is oldest first.
    fn run(entries: &[WorldInfoEntry], messages: &[&str]) -> Activation {
        run_with(entries, messages, settings(false), TimedEffectsState::default(), messages.len(), &|text, _depth| text.to_string())
    }

    fn run_with(
        entries: &[WorldInfoEntry],
        messages: &[&str],
        settings: WorldInfoSettings,
        timed: TimedEffectsState,
        chat_length: usize,
        prompt_rules: &dyn Fn(&str, Option<usize>) -> String,
    ) -> Activation {
        let messages: Vec<String> = messages.iter().rev().map(|message| message.to_string()).collect();
        let request = request(entries, &messages, &settings, &timed, chat_length);
        let mut zero = || 0.0;
        let mut hooks = Hooks {
            expand_macros: &|text| text.to_string(),
            count_tokens: &|text| text.chars().count() as f64,
            prompt_rules,
            random: &mut zero,
        };
        activate(&request, &mut hooks)
    }

    #[test]
    fn a_key_in_the_recent_messages_fires_its_entry() {
        let (name, lore) = book("lore", &[(0, 100, "sword"), (1, 100, "shield")]);
        let entries = WorldInfoEntry::from_book(&name, &lore);
        let activation = run(&entries, &["I take the sword.", "We walk on."]);
        assert_eq!(activation.before, ["lore-0"]);
        assert_eq!(activation.activated.len(), 1);
        assert_eq!(activation.loops, 1);

        // Only the newest `depth` messages are scanned.
        let mut shallow = settings(false);
        shallow.depth = 1.0;
        let activation = run_with(&entries, &["I take the sword.", "We walk on."], shallow, TimedEffectsState::default(), 2, &|text, _depth| text.to_string());
        assert!(activation.activated.is_empty());
    }

    #[test]
    fn constant_entries_always_fire_and_disabled_ones_never() {
        let (name, lore) = book("lore", &[(0, 100, "never"), (1, 100, "never"), (2, 100, "sword")]);
        let mut entries = WorldInfoEntry::from_book(&name, &lore);
        entries[0].constant = true;
        entries[1].disable = true;
        let activation = run(&entries, &["Nothing here."]);
        assert_eq!(activation.before, ["lore-0"]);
    }

    #[test]
    fn secondary_keys_follow_the_four_logics() {
        let (name, lore) = book("lore", &[(0, 100, "sword"), (1, 100, "sword"), (2, 100, "sword"), (3, 100, "sword")]);
        let mut entries = WorldInfoEntry::from_book(&name, &lore);
        for entry in &mut entries {
            entry.keysecondary = vec!["iron".to_string(), "steel".to_string()];
        }
        entries[0].selective_logic = SelectiveLogic::AndAny;
        entries[1].selective_logic = SelectiveLogic::NotAll;
        entries[2].selective_logic = SelectiveLogic::NotAny;
        entries[3].selective_logic = SelectiveLogic::AndAll;

        // One secondary key occurs: AND_ANY and NOT_ALL pass.
        let activation = run(&entries, &["An iron sword."]);
        assert_eq!(activation.before, ["lore-1", "lore-0"], "equal orders leave in reverse activation order");
        // Both occur: AND_ANY and AND_ALL pass.
        let activation = run(&entries, &["A sword of iron and steel."]);
        assert_eq!(activation.before, ["lore-3", "lore-0"]);
        // Neither occurs: NOT_ALL and NOT_ANY pass.
        let activation = run(&entries, &["A sword."]);
        assert_eq!(activation.before, ["lore-2", "lore-1"]);
    }

    #[test]
    fn whole_words_case_and_regex_keys() {
        let (name, lore) = book("lore", &[(0, 100, "cat"), (1, 100, "/dr(agon|ake)/i"), (2, 100, "Dragon")]);
        let mut entries = WorldInfoEntry::from_book(&name, &lore);
        entries[0].match_whole_words = Some(true);
        entries[2].case_sensitive = Some(true);

        let fired = |activation: &Activation| activation.activated.iter().map(|entry| entry.uid).collect::<Vec<_>>();
        let activation = run(&entries, &["A cat and a DrAkE, but no Dragon."]);
        assert_eq!(fired(&activation), [0, 1, 2]);
        let activation = run(&entries, &["The catapult and the dragon."]);
        assert_eq!(fired(&activation), [1], "cat inside another word and dragon in another case do not count");
    }

    #[test]
    fn recursion_brings_in_what_fired() {
        let (name, lore) = book("lore", &[(0, 100, "sword"), (1, 100, "blade")]);
        let mut entries = WorldInfoEntry::from_book(&name, &lore);
        entries[0].content = "A fine blade.".to_string();

        let activation = run(&entries, &["A sword!"]);
        assert_eq!(activation.activated.iter().map(|entry| entry.uid).collect::<Vec<_>>(), [0]);
        assert_eq!(activation.loops, 1);

        let activation = run_with(&entries, &["A sword!"], settings(true), TimedEffectsState::default(), 1, &|text, _depth| text.to_string());
        assert_eq!(activation.activated.iter().map(|entry| entry.uid).collect::<Vec<_>>(), [0, 1], "the fired content is scanned again");
        // Three loops, as the legacy frontend counted them: the first finds the sword, the second the blade it mentions, the third nothing new.
        assert_eq!(activation.loops, 3);

        // An entry that keeps its content out of recursion stops it there.
        entries[0].prevent_recursion = true;
        let activation = run_with(&entries, &["A sword!"], settings(true), TimedEffectsState::default(), 1, &|text, _depth| text.to_string());
        assert_eq!(activation.activated.iter().map(|entry| entry.uid).collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn the_budget_stops_entries_and_ignoring_it_continues() {
        let (name, lore) = book("lore", &[(0, 100, "a"), (1, 100, "a"), (2, 100, "a")]);
        let mut entries = WorldInfoEntry::from_book(&name, &lore);
        entries[2].ignore_budget = true;
        // 0.0012 % of a million is 12 tokens: two entries fit, the third would not.
        let settings = WorldInfoSettings { depth: 10.0, budget_percent: 0.0012, ..Default::default() };
        let timed = TimedEffectsState::default();
        let messages = vec!["a a a".to_string()];
        let request = ScanRequest { max_context: 1_000_000.0, ..request(&entries, &messages, &settings, &timed, 1) };
        let mut zero = || 0.0;
        let mut hooks = Hooks {
            expand_macros: &|text| text.to_string(),
            count_tokens: &|text| text.chars().count() as f64,
            prompt_rules: &|text, _depth| text.to_string(),
            random: &mut zero,
        };
        let activation = activate(&request, &mut hooks);
        assert!(activation.budget_overflowed);
        assert_eq!(activation.activated.iter().map(|entry| entry.uid).collect::<Vec<_>>(), [0, 2]);
    }

    #[test]
    fn probability_decides_once() {
        let (name, lore) = book("lore", &[(0, 100, "a"), (1, 100, "a")]);
        let mut entries = WorldInfoEntry::from_book(&name, &lore);
        entries[1].probability = 50.0;
        let settings = settings(false);
        let timed = TimedEffectsState::default();
        let messages = vec!["a".to_string()];
        let request = request(&entries, &messages, &settings, &timed, 1);
        // Always 0.9: above 50 %, below 100 %.
        let mut nine = || 0.9;
        let mut hooks = Hooks {
            expand_macros: &|text| text.to_string(),
            count_tokens: &|text| text.chars().count() as f64,
            prompt_rules: &|text, _depth| text.to_string(),
            random: &mut nine,
        };
        let activation = activate(&request, &mut hooks);
        assert_eq!(activation.activated.iter().map(|entry| entry.uid).collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn groups_keep_one_entry() {
        let (name, lore) = book("lore", &[(0, 100, "sword"), (1, 100, "sword"), (2, 100, "sword")]);
        let mut entries = WorldInfoEntry::from_book(&name, &lore);
        entries[0].group = "weapons".to_string();
        entries[1].group = "weapons".to_string();
        entries[2].group = "weapons".to_string();
        entries[2].group_override = true;
        let activation = run(&entries, &["A sword!"]);
        assert_eq!(activation.before, ["lore-2"], "the override wins the group");
    }

    #[test]
    fn decorators_and_positions() {
        let (name, lore) = book(
            "lore",
            &[(0, 100, "never"), (1, 100, "sword"), (2, 100, "sword"), (3, 100, "sword"), (4, 100, "sword")],
        );
        let mut entries = WorldInfoEntry::from_book(&name, &lore);
        entries[0].content = "@@activate\nAlways.".to_string();
        entries[1].content = "@@dont_activate\nbad".to_string();
        entries[2].position = EntryPosition::After;
        entries[3].position = EntryPosition::AtDepth;
        entries[3].depth = 2.0;
        entries[4].content = "@@ unknown\nKept.".to_string();
        let activation = run(&entries, &["A sword."]);
        assert_eq!(activation.before, ["Kept.", "Always."], "an unknown @@ line is kept as content");
        assert_eq!(activation.after, ["lore-2"]);
        assert_eq!(activation.depth_entries.len(), 1);
        assert_eq!(activation.depth_entries[0].depth, 2.0);
        assert_eq!(activation.depth_entries[0].entries, ["lore-3"]);
        assert!(!activation.before.iter().any(|text| text.starts_with("lore-1")));
        assert_eq!(prepare("@@activate\n@@dont_activate\ntext"), (vec!["@@activate".to_string(), "@@dont_activate".to_string()], "text".to_string()));
        assert_eq!(prepare("plain"), (Vec::new(), "plain".to_string()));
    }

    #[test]
    fn sticky_and_cooldown_follow_the_chat_length() {
        let (name, lore) = book("lore", &[(0, 100, "sword")]);
        let mut entries = WorldInfoEntry::from_book(&name, &lore);
        entries[0].sticky = Some(2.0);
        entries[0].cooldown = Some(3.0);
        let settings = settings(false);
        // It fired at message 3 and stays for two.
        let timed = TimedEffectsState {
            sticky: BTreeMap::from([("lore.0".to_string(), TimedEffect { hash: None, start: 3.0, end: 5.0, protected: false })]),
            cooldown: BTreeMap::new(),
        };
        let activation = run_with(&entries, &["Nothing."], settings.clone(), timed.clone(), 4, &|text, _depth| text.to_string());
        assert_eq!(activation.before, ["lore-0"], "sticky keeps it firing without its key");
        assert_eq!(activation.timed_effects.sticky["lore.0"].start, 3.0);

        // At message 6 the sticky has ended: its cooldown starts, and it stays out.
        let activation = run_with(&entries, &["A sword."], settings, timed, 6, &|text, _depth| text.to_string());
        assert!(activation.activated.is_empty(), "{activation:?}");
        let cooldown = &activation.timed_effects.cooldown["lore.0"];
        assert_eq!((cooldown.start, cooldown.end, cooldown.protected), (6.0, 9.0, true));
        assert!(!activation.timed_effects.sticky.contains_key("lore.0"));
    }

    #[test]
    fn books_are_ordered_by_scope_and_strategy() {
        let books = LoreBooks {
            global: vec![book("g", &[(0, 10, "k"), (1, 50, "k")])],
            character: vec![book("c", &[(0, 20, "k"), (1, 60, "k")])],
            chat: Some(book("chat", &[(0, 5, "k")])),
            persona: Some(book("persona", &[(0, 7, "k")])),
        };
        let names = |strategy: u8| {
            collect_entries(&books, strategy)
                .iter()
                .map(|entry| format!("{}:{}", entry.world, entry.order as u32))
                .collect::<Vec<_>>()
        };
        assert_eq!(names(0), ["chat:5", "persona:7", "c:60", "g:50", "c:20", "g:10"], "evenly");
        assert_eq!(names(1), ["chat:5", "persona:7", "c:60", "c:20", "g:50", "g:10"], "character first");
        assert_eq!(names(2), ["chat:5", "persona:7", "g:50", "g:10", "c:60", "c:20"], "global first");
    }

    #[test]
    fn a_character_book_selected_elsewhere_is_not_listed_twice() {
        let selected = vec![book("shared", &[(0, 1, "k")])];
        let books = LoreBooks {
            global: selected.clone(),
            character: selected,
            chat: None,
            persona: None,
        };
        assert_eq!(collect_entries(&books, 0).len(), 1);
    }

    #[test]
    fn scan_messages_and_the_estimator() {
        let lines = [
            ChatLine { name: "Alice", mes: "Hello there.", is_system: false },
            ChatLine { name: "System", mes: "note", is_system: true },
            ChatLine { name: "Bob", mes: "Hi 你好", is_system: false },
        ];
        assert_eq!(scan_messages(&lines, true), ["Bob: Hi 你好", "Alice: Hello there."]);
        assert_eq!(scan_messages(&lines, false), ["Hi 你好", "Hello there."]);
        assert_eq!(estimate_tokens("abcd"), 1.0);
        assert_eq!(estimate_tokens("你好"), 2.0);
        assert_eq!(estimate_tokens(""), 0.0);
    }
}
