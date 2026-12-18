//! The macros themselves: one match over the name, in the order the legacy
//! definition files grouped them. Names arrive lower-cased; aliases share an
//! arm. A name that is missing here is not a macro and stays as written.

use std::hash::{DefaultHasher, Hash, Hasher};

use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};

use crate::macros::env::{MacroEnv, Scope, VariableValue};
use crate::macros::roll;
use crate::macros::time_format;

/// Whether `{{name}}` makes sense on its own, which is what `{{if name}}`
/// needs to know.
pub fn takes_no_argument(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    const STANDALONE: &[&str] = &[
        "user",
        "char",
        "group",
        "groupnotmuted",
        "notchar",
        "charprompt",
        "charinstruction",
        "chardescription",
        "description",
        "charpersonality",
        "personality",
        "charscenario",
        "scenario",
        "persona",
        "mesexamplesraw",
        "mesexamples",
        "chardepthprompt",
        "charcreatornotes",
        "creatornotes",
        "charversion",
        "version",
        "char_version",
        "model",
        "ismobile",
        "lastgenerationtype",
        "hasextension",
        "original",
        "input",
        "maxprompt",
        "maxprompttokens",
        "maxcontext",
        "maxcontexttokens",
        "maxresponse",
        "maxresponsetokens",
        "noop",
        "time",
        "date",
        "weekday",
        "isotime",
        "isodate",
        "idleduration",
        "idle_duration",
        "lastmessage",
        "lastmessageid",
        "lastusermessage",
        "lastcharmessage",
        "firstincludedmessageid",
        "firstdisplayedmessageid",
        "lastswipeid",
        "currentswipeid",
        "allchatrange",
        "charfirstmessage",
        "greeting",
    ];
    STANDALONE.contains(&name.as_str())
}

/// Runs one macro. `None` when the name is not a macro of this engine.
pub fn run(name: &str, args: &[String], env: &mut MacroEnv, offset: usize) -> Option<String> {
    // Names match without regard to letter case, as the legacy registry resolved them.
    let name = name.to_ascii_lowercase();
    let name = name.as_str();
    // The first argument, or nothing.
    let arg = |index: usize| args.get(index).map(String::as_str).unwrap_or("");
    let text = |value: &str| VariableValue::Text(value.to_string());

    let result = match name {
        // Who is here (env-macros).
        "user" => env.names.user.clone(),
        "char" => env.names.character.clone(),
        "group" => env.names.group.clone().unwrap_or_default(),
        "groupnotmuted" => env.names.group_not_muted.clone().unwrap_or_default(),
        "notchar" => env.names.not_character.clone().unwrap_or_default(),

        // The character card (env-macros).
        "charprompt" => env.character.char_prompt.clone(),
        "charinstruction" => env.character.char_instruction.clone(),
        "chardescription" | "description" => env.character.description.clone(),
        "charpersonality" | "personality" => env.character.personality.clone(),
        "charscenario" | "scenario" => env.character.scenario.clone(),
        "persona" => env.persona.description.clone(),
        "mesexamplesraw" => env.character.mes_examples_raw.clone(),
        "mesexamples" => format_examples(&env.character.mes_examples_raw),
        "chardepthprompt" => env.character.char_depth_prompt.clone(),
        "charcreatornotes" | "creatornotes" => env.character.creator_notes.clone(),
        "charfirstmessage" | "greeting" => {
            let index = js_integer(arg(0));
            if index == 0 {
                env.character.first_message.clone()
            } else {
                env.character.alternate_greetings.get(index.saturating_sub(1)).cloned().unwrap_or_default()
            }
        }
        "charversion" | "version" | "char_version" => env.character.version.clone(),

        // The setup (env-macros, core-macros, state-macros).
        "model" => env.system.model.clone(),
        "ismobile" => env.system.is_mobile.to_string(),
        "lastgenerationtype" => env.system.last_generation_type.clone(),
        // No third-party extensions exist any more.
        "hasextension" => "false".to_string(),
        // One-shot: empty from the second call on.
        "original" => env.system.original.take().unwrap_or_default(),
        "input" => env.system.input.clone(),
        "maxprompt" | "maxprompttokens" => limit(env.system.max_prompt),
        "maxcontext" | "maxcontexttokens" => limit(env.system.max_context),
        "maxresponse" | "maxresponsetokens" => limit(env.system.max_response),

        // Utility (core-macros).
        "noop" | "banned" => String::new(),
        "space" => repeat(' ', args.first().map(String::as_str)),
        "newline" => repeat('\n', args.first().map(String::as_str)),
        "reverse" => arg(0).chars().rev().collect(),
        "roll" => roll::roll(arg(0)).map(|total| total.to_string()).unwrap_or_default(),
        "random" => {
            let items = list(arg(0), args);
            if items.is_empty() {
                String::new()
            } else {
                items[(rand::random::<u64>() as usize) % items.len()].clone()
            }
        }
        "pick" => {
            let items = list(arg(0), args);
            if items.is_empty() {
                String::new()
            } else {
                items[stable_index(&items, env.chat.pick_seed, offset)].clone()
            }
        }

        // Variables (variable-macros).
        "setvar" => {
            let value = text(arg(1));
            env.variables.set(Scope::Local, arg(0), value);
            String::new()
        }
        "setglobalvar" => {
            let value = text(arg(1));
            env.variables.set(Scope::Global, arg(0), value);
            String::new()
        }
        "addvar" => env.variables.add(Scope::Local, arg(0), &text(arg(1))).to_display(),
        "addglobalvar" => env.variables.add(Scope::Global, arg(0), &text(arg(1))).to_display(),
        "incvar" => env.variables.add(Scope::Local, arg(0), &VariableValue::Number(1.0)).to_display(),
        "incglobalvar" => env.variables.add(Scope::Global, arg(0), &VariableValue::Number(1.0)).to_display(),
        "decvar" => env.variables.add(Scope::Local, arg(0), &VariableValue::Number(-1.0)).to_display(),
        "decglobalvar" => env.variables.add(Scope::Global, arg(0), &VariableValue::Number(-1.0)).to_display(),
        "getvar" => env.variables.get(Scope::Local, arg(0)).to_display(),
        "getglobalvar" => env.variables.get(Scope::Global, arg(0)).to_display(),
        "hasvar" | "varexists" => env.variables.has(Scope::Local, arg(0)).to_string(),
        "hasglobalvar" | "globalvarexists" => env.variables.has(Scope::Global, arg(0)).to_string(),
        "deletevar" | "flushvar" => {
            env.variables.delete(Scope::Local, arg(0));
            String::new()
        }
        "deleteglobalvar" | "flushglobalvar" => {
            env.variables.delete(Scope::Global, arg(0));
            String::new()
        }

        // The chat (chat-macros).
        "lastmessage" => env.chat.last_message_text(),
        "lastmessageid" => env.chat.last_message_id().map(|index| index.to_string()).unwrap_or_default(),
        "lastusermessage" => env.chat.last_user_message_text(),
        "lastcharmessage" => env.chat.last_character_message_text(),
        "firstincludedmessageid" => env.chat.first_included_message_id.map(|index| index.to_string()).unwrap_or_default(),
        "firstdisplayedmessageid" => env.chat.first_displayed_message_id.map(|index| index.to_string()).unwrap_or_default(),
        "lastswipeid" => match last_with_swipes(env) {
            Some(index) => env.chat.messages[index].swipe_count.to_string(),
            None => String::new(),
        },
        "currentswipeid" => match last_with_swipes(env) {
            Some(index) => (env.chat.messages[index].swipe_id + 1).to_string(),
            None => String::new(),
        },
        "allchatrange" => {
            let last = env.chat.messages.len();
            if last == 0 {
                String::new()
            } else {
                format!("0-{}", last - 1)
            }
        }

        // Time (time-macros). Empty without a clock.
        "time" => match env.now {
            Some(now) => match utc_offset_minutes(arg(0)) {
                // The wall clock at that offset is the UTC time shifted by it.
                Some(minutes) => time_format::format_moment(
                    &(now.with_timezone(&Utc) + chrono::Duration::minutes(minutes)).naive_utc(),
                    "HH:mm",
                ),
                None => time_format::format_moment(&now.naive_local(), "LT"),
            },
            None => String::new(),
        },
        "date" => with_clock(env, "LL"),
        "weekday" => with_clock(env, "dddd"),
        "isotime" => with_clock(env, "HH:mm"),
        "isodate" => with_clock(env, "YYYY-MM-DD"),
        "datetimeformat" => with_clock(env, arg(0)),
        "idleduration" | "idle_duration" => idle_duration(env),
        "timediff" => {
            let left = parse_moment(arg(0));
            let right = parse_moment(arg(1));
            match (left, right) {
                (Some(left), Some(right)) => time_format::humanize_duration((left - right).num_seconds() as f64),
                _ => String::new(),
            }
        }

        // Not one of ours.
        _ => return None,
    };
    Some(result)
}

/// The last message, when it has swipes at all.
fn last_with_swipes(env: &MacroEnv) -> Option<usize> {
    env.chat
        .last_message()
        .filter(|&index| env.chat.messages[index].swipe_count > 0)
}

fn with_clock(env: &MacroEnv, pattern: &str) -> String {
    match env.now {
        Some(now) => time_format::format_moment(&now.naive_local(), pattern),
        None => String::new(),
    }
}

/// `{{space::n}}`: a missing argument means one; a blank or non-numeric one
/// means none, as `Number('')` is `0`.
fn repeat(character: char, count: Option<&str>) -> String {
    let count = match count {
        None => 1,
        Some(text) => crate::macros::env::js_number(text).unwrap_or(0.0).clamp(0.0, 10_000.0) as usize,
    };
    std::iter::repeat_n(character, count).collect()
}

/// `{{random::a::b}}` is a list; the legacy `{{random a,b}}` is one argument
/// to split.
fn list(first: &str, args: &[String]) -> Vec<String> {
    if args.len() == 1 {
        first
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect()
    } else {
        args.to_vec()
    }
}

/// `{{pick}}` chooses by a hash of the chat, the position and the items, so
/// the same spot in the same chat always gets the same item.
fn stable_index(items: &[String], seed: u64, offset: usize) -> usize {
    let mut hasher = DefaultHasher::new();
    seed.hash(&mut hasher);
    offset.hash(&mut hasher);
    for item in items {
        item.hash(&mut hasher);
    }
    (hasher.finish() as usize) % items.len()
}

fn limit(value: Option<u32>) -> String {
    value.map(|number| number.to_string()).unwrap_or_default()
}

fn js_integer(text: &str) -> usize {
    crate::macros::env::js_number(text.trim()).map(|number| number.max(0.0) as usize).unwrap_or(0)
}

/// `parseMesExamples` for chat completion: blocks between `<START>` tags,
/// each printed with a `<START>` heading.
fn format_examples(raw: &str) -> String {
    if raw.is_empty() || raw == "<START>" {
        return String::new();
    }
    let raw = if raw.starts_with("<START>") {
        raw.to_string()
    } else {
        format!("<START>\n{}", raw.trim())
    };
    let mut blocks = Vec::new();
    let mut rest = raw.as_str();
    while let Some(at) = find_ci(rest, "<START>") {
        rest = &rest[at + "<START>".len()..];
        // Everything up to the next tag.
        let end = find_ci(rest, "<START>").unwrap_or(rest.len());
        let block = rest[..end].trim();
        if !block.is_empty() {
            blocks.push(format!("<START>\n{block}\n"));
        }
    }
    blocks.concat()
}

fn find_ci(text: &str, needle: &str) -> Option<usize> {
    let lowered = text.to_ascii_lowercase();
    lowered.find(&needle.to_ascii_lowercase())
}

/// `UTC+5`, `UTC-2.5`: the offset in minutes.
fn utc_offset_minutes(spec: &str) -> Option<i64> {
    let spec = spec.trim();
    if spec.len() < 5 || !spec[..3].eq_ignore_ascii_case("utc") {
        return None;
    }
    let sign = match spec.as_bytes()[3] {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let hours: f64 = spec[4..].parse().ok()?;
    Some(sign * (hours * 60.0).round() as i64)
}

/// `{{idleDuration}}`: how long ago the user said their last thing that got
/// an answer; "just now" when there is no such message or no clock.
fn idle_duration(env: &MacroEnv) -> String {
    let Some(now) = env.now else {
        return "just now".to_string();
    };
    let mut seen_reply = false;
    for message in env.chat.messages.iter().rev() {
        if message.is_system {
            continue;
        }
        if message.is_user && seen_reply {
            return match message.sent_at {
                Some(sent) => time_format::humanize_duration((now - sent).num_seconds() as f64),
                None => "just now".to_string(),
            };
        }
        seen_reply = true;
    }
    "just now".to_string()
}

/// What `moment(...)` reads for `{{timeDiff}}`: a timestamp in
/// milliseconds, an ISO date-time, or `YYYY-MM-DD[ HH:mm[:ss]]`.
fn parse_moment(text: &str) -> Option<DateTime<Local>> {
    let text = text.trim();
    if let Ok(milliseconds) = text.parse::<i64>() {
        return Utc.timestamp_millis_opt(milliseconds).single().map(|utc| utc.with_timezone(&Local));
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(text) {
        return Some(parsed.with_timezone(&Local));
    }
    for pattern in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M", "%Y-%m-%d"] {
        if let Ok(naive) = NaiveDateTime::parse_from_str(text, pattern)
            && let Some(local) = Local.from_local_datetime(&naive).single()
        {
            return Some(local);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use chrono::Duration;

    use super::*;

    fn env() -> MacroEnv {
        let mut env = MacroEnv::default();
        env.names.user = "Bob".to_string();
        env.names.character = "Alice".to_string();
        env.character.description = "a doctor".to_string();
        env.character.first_message = "Hello.".to_string();
        env.character.alternate_greetings = vec!["Second.".to_string(), "Third.".to_string()];
        env.system.max_context = Some(100_000);
        env.now = Some(Local.timestamp_millis_opt(1_757_300_000_000).unwrap());
        env.chat.pick_seed = 7;
        env
    }

    fn run_name(name: &str, args: &[&str], env: &mut MacroEnv) -> String {
        let args: Vec<String> = args.iter().map(|value| value.to_string()).collect();
        run(name, &args, env, 0).unwrap_or_else(|| panic!("{name} is a macro"))
    }

    #[test]
    fn names_card_and_setup() {
        let mut env = env();
        assert_eq!(run_name("user", &[], &mut env), "Bob");
        assert_eq!(run_name("char", &[], &mut env), "Alice");
        assert_eq!(run_name("chardescription", &[], &mut env), "a doctor");
        assert_eq!(run_name("description", &[], &mut env), "a doctor");
        assert_eq!(run_name("greeting", &[], &mut env), "Hello.");
        assert_eq!(run_name("greeting", &["2"], &mut env), "Third.");
        assert_eq!(run_name("greeting", &["9"], &mut env), "");
        assert_eq!(run_name("maxcontext", &[], &mut env), "100000");
        assert_eq!(run_name("maxresponse", &[], &mut env), "");
        assert_eq!(run_name("hasextension", &[], &mut env), "false");
    }

    #[test]
    fn original_is_a_one_shot() {
        let mut env = env();
        env.system.original = Some("the message".to_string());
        assert_eq!(run_name("original", &[], &mut env), "the message");
        assert_eq!(run_name("original", &[], &mut env), "");
    }

    #[test]
    fn utility_macros() {
        let mut env = env();
        assert_eq!(run_name("space", &[], &mut env), " ");
        assert_eq!(run_name("space", &["3"], &mut env), "   ");
        assert_eq!(run_name("space", &[""], &mut env), "");
        assert_eq!(run_name("newline", &["2"], &mut env), "\n\n");
        assert_eq!(run_name("reverse", &["abc"], &mut env), "cba");
        assert_eq!(run_name("noop", &[], &mut env), "");
        let items = ["a", "b", "c"];
        let random = run_name("random", &["a,b, c"], &mut env);
        assert!(items.contains(&random.as_str()), "{random}");
        let picks: Vec<String> = (0..8).map(|_| run_name("pick", &items, &mut env)).collect();
        assert!(picks.iter().all(|pick| *pick == picks[0]), "stable for the same spot: {picks:?}");
        assert_eq!(list("a,b", &["a,b".to_string()]), ["a", "b"]);
        assert_eq!(list("a", &["a".to_string(), "b".to_string()]), ["a", "b"]);
    }

    #[test]
    fn variable_macros() {
        let mut env = env();
        assert_eq!(run_name("setvar", &["hp", "10"], &mut env), "");
        assert_eq!(run_name("getvar", &["hp"], &mut env), "10");
        assert_eq!(run_name("addvar", &["hp", "5"], &mut env), "15");
        assert_eq!(run_name("incvar", &["hp"], &mut env), "16");
        assert_eq!(run_name("decvar", &["hp"], &mut env), "15");
        assert_eq!(run_name("hasvar", &["hp"], &mut env), "true");
        assert_eq!(run_name("hasvar", &["mana"], &mut env), "false");
        assert_eq!(run_name("setglobalvar", &["gold", "3"], &mut env), "");
        assert_eq!(run_name("getglobalvar", &["gold"], &mut env), "3");
        assert_eq!(run_name("getvar", &["gold"], &mut env), "", "the stores are separate");
        assert_eq!(run_name("deletevar", &["hp"], &mut env), "");
        assert_eq!(run_name("hasvar", &["hp"], &mut env), "false");
    }

    #[test]
    fn chat_macros() {
        let mut env = env();
        assert_eq!(run_name("allchatrange", &[], &mut env), "");
        env.chat.messages = vec![
            crate::macros::env::ChatMessageFacts { is_user: true, text: "hi".into(), swipe_count: 1, ..Default::default() },
            crate::macros::env::ChatMessageFacts { is_user: false, text: "hello".into(), swipe_count: 3, swipe_id: 1, ..Default::default() },
        ];
        env.chat.first_included_message_id = Some(0);
        assert_eq!(run_name("lastmessage", &[], &mut env), "hello");
        assert_eq!(run_name("lastmessageid", &[], &mut env), "1");
        assert_eq!(run_name("lastusermessage", &[], &mut env), "hi");
        assert_eq!(run_name("lastcharmessage", &[], &mut env), "hello");
        assert_eq!(run_name("firstincludedmessageid", &[], &mut env), "0");
        assert_eq!(run_name("lastswipeid", &[], &mut env), "3");
        assert_eq!(run_name("currentswipeid", &[], &mut env), "2");
        assert_eq!(run_name("allchatrange", &[], &mut env), "0-1");
    }

    #[test]
    fn time_macros() {
        let mut env = env();
        // The local zone decides what the wall clock says.
        let now = env.now.unwrap();
        let utc = now.with_timezone(&Utc);
        assert_eq!(run_name("isotime", &[], &mut env), now.format("%H:%M").to_string());
        assert_eq!(run_name("isodate", &[], &mut env), now.format("%Y-%m-%d").to_string());
        assert_eq!(run_name("datetimeformat", &["YYYY"], &mut env), now.format("%Y").to_string());
        assert_eq!(run_name("time", &["UTC+0"], &mut env), utc.format("%H:%M").to_string());
        assert_eq!(run_name("time", &["UTC-2"], &mut env), (utc - Duration::hours(2)).format("%H:%M").to_string());
        assert_eq!(utc_offset_minutes("UTC+5.5"), Some(330));
        assert_eq!(utc_offset_minutes("UTCx5"), None);

        env.now = None;
        assert_eq!(run_name("date", &[], &mut env), "");
        assert_eq!(run_name("idleDuration", &[], &mut env), "just now");
    }

    #[test]
    fn idle_time_counts_from_the_last_answered_user_message() {
        let mut env = env();
        let now = env.now.unwrap();
        env.chat.messages = vec![
            crate::macros::env::ChatMessageFacts {
                is_user: true,
                text: "earlier".into(),
                sent_at: Some(now - Duration::hours(5)),
                ..Default::default()
            },
            crate::macros::env::ChatMessageFacts { is_user: false, text: "reply".into(), ..Default::default() },
            crate::macros::env::ChatMessageFacts {
                is_user: true,
                text: "latest".into(),
                sent_at: Some(now - Duration::minutes(3)),
                ..Default::default()
            },
        ];
        // The newest message is the user's and has no answer yet: the one
        // before it counts.
        assert_eq!(run_name("idleDuration", &[], &mut env), "5 hours");
    }

    #[test]
    fn time_diff_and_examples() {
        let mut env = env();
        assert_eq!(run_name("timeDiff", &["2023-01-01 12:00:00", "2023-01-01 15:00:00"], &mut env), "3 hours");
        assert_eq!(run_name("timeDiff", &["2023-01-01", "nonsense"], &mut env), "");
        assert_eq!(format_examples(""), "");
        assert_eq!(format_examples("<START>"), "");
        assert_eq!(format_examples("Alice: hi\n<START>\nAlice: bye"), "<START>\nAlice: hi\n<START>\nAlice: bye\n");
        assert_eq!(format_examples("<START>\nA: x\n<START>B: y"), "<START>\nA: x\n<START>\nB: y\n");
    }

    #[test]
    fn the_standalone_list_covers_the_argumentless_macros() {
        assert!(takes_no_argument("user") && takes_no_argument("lastmessage"));
        assert!(!takes_no_argument("setvar") && !takes_no_argument("nope"));
        assert_eq!(run("nope", &[], &mut env(), 0), None);
    }
}
