//! The regex engine: runs a list of scripts over one piece of text, in order,
//! with SillyTavern's replacement syntax and the same safety limits as the
//! legacy native backend.
//!
//! For each script, in this order:
//!
//! 1. `findRegex` gets its macros expanded when `substituteRegex` says so.
//! 2. The pattern is parsed as a JavaScript regex literal and compiled
//!    through an LRU cache.
//! 3. Every match (or only the first one, without `g`) is replaced by
//!    `replaceString`, in which `{{match}}` means the whole match, `$1…` and
//!    `$<name>` mean capture groups, each capture has its `trimStrings`
//!    removed, and the result is finally run through the macros.
//!
//! Anything else that looks like a `$` pattern stays literal — that is what
//! the legacy frontend does by using a function as the replacer.
//!
//! A script that cannot run is reported and skipped; it never stops the
//! others. Patterns and texts have size limits and a match cap, because the
//! patterns come from imported cards and presets.

use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use tt_domain::models::regex_script::{FindSubstitution, InactiveReason, RegexContext, RegexScript};

use crate::services::native_regex_service::{
    CACHE_LIMIT, MAX_MATCHES_PER_SCRIPT, MAX_PATTERN_CHARS, MAX_TEXT_BYTES, RegexCache,
};
use crate::services::regex_service::js_regex;

/// What a script run ended as. Serialized as `{"state": "...", "detail": …}`
/// so an API client can show a per-script explanation.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "state", content = "detail")]
pub enum RunState {
    Applied { replacements: usize },
    /// Eligible for the request, but matched nothing.
    Unmatched,
    NotActive { reason: InactiveReason },
    Failed { message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScriptRun {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    #[serde(flatten)]
    pub state: RunState,
}

/// The text after every script ran, and what each of them did.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RegexOutcome {
    pub text: String,
    pub runs: Vec<ScriptRun>,
}

/// Who is talking; the only thing scripts can name with macros.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MacroContext<'a> {
    pub character_name: Option<&'a str>,
    pub user_name: Option<&'a str>,
}

/// Macro substitution for scripts. The full SillyTavern macro set arrives
/// with prompt assembly; the engine only needs this surface.
pub trait MacroExpander: Send + Sync {
    /// Expands every macro in `text`. A macro without a value stays as it is.
    fn expand(&self, text: &str, context: &MacroContext<'_>) -> String;

    /// Like [`MacroExpander::expand`], but each value a macro produced goes
    /// through `sanitize` before it is spliced in. Used for patterns, where a
    /// value that happens to contain regex syntax must not change the pattern.
    fn expand_sanitized(
        &self,
        text: &str,
        context: &MacroContext<'_>,
        sanitize: &dyn Fn(&str) -> String,
    ) -> String;
}
/// Requests carrying a macro expander derive `Debug` and `PartialEq`;
/// two expanders are the same expander when they are the same object.
impl std::fmt::Debug for dyn MacroExpander {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MacroExpander")
    }
}

impl PartialEq for dyn MacroExpander {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::addr_eq(self as *const Self, other as *const Self)
    }
}


/// The two names every script may use: `{{user}}` / `<USER>` and `{{char}}` /
/// `<BOT>` / `<CHAR>`, in any letter case.
pub struct BasicMacroExpander;

impl MacroExpander for BasicMacroExpander {
    fn expand(&self, text: &str, context: &MacroContext<'_>) -> String {
        expand_names(text, context, None)
    }

    fn expand_sanitized(
        &self,
        text: &str,
        context: &MacroContext<'_>,
        sanitize: &dyn Fn(&str) -> String,
    ) -> String {
        expand_names(text, context, Some(sanitize))
    }
}

/// Walks `text`, replacing each leading macro at a `{` or `<` and copying
/// everything else through. Macro values go through `sanitize` when given.
fn expand_names(
    text: &str,
    context: &MacroContext<'_>,
    sanitize: Option<&dyn Fn(&str) -> String>,
) -> String {
    let mut output = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(['{', '<']) {
        let (before, from) = rest.split_at(at);
        output.push_str(before);
        match replace_one(from, context) {
            Some((value, consumed)) => {
                match sanitize {
                    Some(sanitize) => output.push_str(&sanitize(&value)),
                    None => output.push_str(&value),
                }
                rest = &from[consumed..];
            }
            None => {
                output.push_str(&from[..1]);
                rest = &from[1..];
            }
        }
    }
    output.push_str(rest);
    output
}

/// If `text` starts with a known macro, its value and the macro's length.
fn replace_one(text: &str, context: &MacroContext<'_>) -> Option<(String, usize)> {
    let lower: String = text.chars().take(8).collect::<String>().to_ascii_lowercase();
    let (value, length) = if lower.starts_with("{{user}}") {
        (context.user_name, 8)
    } else if lower.starts_with("{{char}}") {
        (context.character_name, 8)
    } else if lower.starts_with("<user>") {
        (context.user_name, 6)
    } else if lower.starts_with("<bot>") {
        (context.character_name, 5)
    } else if lower.starts_with("<char>") {
        (context.character_name, 6)
    } else {
        return None;
    };
    // A name that is missing leaves the macro untouched.
    value.map(|name| (name.to_string(), length))
}

/// The legacy `sanitizeRegexMacro`: escape everything that could mean
/// something in a pattern. Applied to macro values only.
pub fn escape_macro_value(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\u{0b}' => output.push_str("\\v"),
            '\u{0c}' => output.push_str("\\f"),
            '\0' => output.push_str("\\0"),
            '.' | '^' | '$' | '*' | '+' | '?' | '{' | '}' | '[' | ']' | '\\' | '/' | '|' | '(' | ')' => {
                output.push('\\');
                output.push(ch);
            }
            other => output.push(other),
        }
    }
    output
}

enum ScriptResult {
    Replaced { text: String, replacements: usize },
    State(RunState),
}

/// Runs scripts over text. Cheap to share; hold one per macro expander.
pub struct RegexEngine {
    cache: Mutex<RegexCache>,
    macros: Arc<dyn MacroExpander>,
}

impl RegexEngine {
    pub fn new(macros: Arc<dyn MacroExpander>) -> Self {
        Self {
            cache: Mutex::new(RegexCache::new(CACHE_LIMIT)),
            macros,
        }
    }

    /// The expander this engine was built with: the two names and nothing else.
    pub fn default_macros(&self) -> &dyn MacroExpander {
        self.macros.as_ref()
    }

    /// Runs `scripts` over `text` in the given context and reports each one.
    pub fn apply(
        &self,
        scripts: &[RegexScript],
        text: &str,
        context: &RegexContext<'_>,
        names: MacroContext<'_>,
    ) -> RegexOutcome {
        self.apply_with(scripts, text, context, names, self.macros.as_ref())
    }

    /// Like [`RegexEngine::apply`], with the macros of one operation — the
    /// full engine with its variables — instead of the default names.
    pub fn apply_with(
        &self,
        scripts: &[RegexScript],
        text: &str,
        context: &RegexContext<'_>,
        names: MacroContext<'_>,
        macros: &dyn MacroExpander,
    ) -> RegexOutcome {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        let mut current = text.to_string();
        let mut runs = Vec::with_capacity(scripts.len());
        for script in scripts {
            let result = self.run_script(&mut cache, script, &current, context, names, macros);
            runs.push(ScriptRun {
                id: script.id.clone(),
                name: script.script_name.clone(),
                state: match &result {
                    ScriptResult::Replaced { replacements, .. } => RunState::Applied {
                        replacements: *replacements,
                    },
                    ScriptResult::State(state) => state.clone(),
                },
            });
            if let ScriptResult::Replaced { text, .. } = result {
                current = text;
            }
        }
        RegexOutcome { text: current, runs }
    }

    fn run_script(
        &self,
        cache: &mut RegexCache,
        script: &RegexScript,
        text: &str,
        context: &RegexContext<'_>,
        names: MacroContext<'_>,
        macros: &dyn MacroExpander,
    ) -> ScriptResult {
        if let Some(reason) = script.inactive_reason(context) {
            return ScriptResult::State(RunState::NotActive { reason });
        }
        // The current character fills macros in patterns and replacements;
        // whose text this is (the legacy `name2Override`) only reaches trim strings.
        let current = MacroContext {
            character_name: names.character_name,
            user_name: names.user_name,
        };
        let with_override = MacroContext {
            character_name: context.character_name.or(names.character_name),
            user_name: names.user_name,
        };

        let pattern_source = match script.substitute_regex {
            FindSubstitution::None => script.find_regex.clone(),
            FindSubstitution::Raw => macros.expand(&script.find_regex, &current),
            FindSubstitution::Escaped => {
                macros.expand_sanitized(&script.find_regex, &current, &escape_macro_value)
            }
        };
        let Some(parsed) = js_regex::parse(&pattern_source) else {
            return ScriptResult::State(RunState::Failed {
                message: "findRegex is not a regex: a leading `/` is never closed".to_string(),
            });
        };
        if parsed.pattern.chars().count() > MAX_PATTERN_CHARS {
            return ScriptResult::State(RunState::Failed {
                message: format!("pattern exceeds {MAX_PATTERN_CHARS} characters"),
            });
        }
        if text.len() > MAX_TEXT_BYTES {
            return ScriptResult::State(RunState::Failed {
                message: format!("input text exceeds {MAX_TEXT_BYTES} bytes"),
            });
        }
        let flags = match js_regex::regress_flags(&parsed.flags) {
            Ok(flags) => flags,
            Err(js_regex::UnsupportedFlag::Sticky) => {
                return ScriptResult::State(RunState::Failed {
                    message: "the `y` (sticky) flag is not supported".to_string(),
                });
            }
        };
        let compiled = match cache.get_or_compile(&parsed.pattern, &flags) {
            Ok(regex) => regex,
            Err(error) => {
                return ScriptResult::State(RunState::Failed {
                    message: format!("pattern does not compile: {error}"),
                });
            }
        };

        // `{{match}}` is the whole match, whatever its letter case.
        let template = replace_match_alias(&script.replace_string);
        let global = parsed.flags.contains('g');
        let mut output = String::with_capacity(text.len());
        let mut last_end = 0;
        let mut replacements = 0usize;

        for found in compiled.find_iter(text) {
            output.push_str(&text[last_end..found.start()]);
            let replacement = expand_template(
                &template,
                text,
                &found,
                &script.trim_strings,
                &|value| macros.expand(value, &with_override),
                &|value| macros.expand(value, &current),
            );
            output.push_str(&replacement);
            last_end = found.end();
            replacements += 1;

            if replacements > MAX_MATCHES_PER_SCRIPT {
                return ScriptResult::State(RunState::Failed {
                    message: format!("produced more than {MAX_MATCHES_PER_SCRIPT} matches"),
                });
            }
            if !global {
                break;
            }
        }

        if replacements == 0 {
            return ScriptResult::State(RunState::Unmatched);
        }
        output.push_str(&text[last_end..]);
        ScriptResult::Replaced {
            text: output,
            replacements,
        }
    }
}

fn replace_match_alias(replace_string: &str) -> String {
    let mut template = String::with_capacity(replace_string.len());
    let mut rest = replace_string;
    while let Some(at) = rest.find('{') {
        let (before, from) = rest.split_at(at);
        template.push_str(before);
        if from.get(..9).is_some_and(|head| head.eq_ignore_ascii_case("{{match}}")) {
            template.push_str("$0");
            rest = &from[9..];
        } else {
            template.push('{');
            rest = &from[1..];
        }
    }
    template.push_str(rest);
    template
}

/// Builds the replacement for one match out of the template. Each captured
/// value has its trim strings removed (`expand_trim` expands those), and the
/// finished replacement is expanded once more (`expand_result`).
fn expand_template(
    template: &str,
    text: &str,
    found: &regress::Match,
    trim_strings: &[String],
    expand_trim: &dyn Fn(&str) -> String,
    expand_result: &dyn Fn(&str) -> String,
) -> String {
    let mut with_groups = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch != '$' {
            with_groups.push(ch);
            continue;
        }

        match chars.peek().copied() {
            Some(digit) if digit.is_ascii_digit() => {
                let mut index = 0usize;
                while let Some(next) = chars.peek().copied() {
                    if !next.is_ascii_digit() {
                        break;
                    }
                    chars.next();
                    index = index.saturating_mul(10).saturating_add(next as usize - '0' as usize);
                }
                if let Some(range) = found.group(index) {
                    with_groups.push_str(&trim_capture(&text[range], trim_strings, expand_trim));
                }
            }
            Some('<') => {
                chars.next();
                let mut name = String::new();
                let mut closed = false;
                for next in chars.by_ref() {
                    if next == '>' {
                        closed = true;
                        break;
                    }
                    name.push(next);
                }
                if closed && !name.is_empty() {
                    if let Some(range) = named_group_range(found, &name) {
                        with_groups.push_str(&trim_capture(&text[range], trim_strings, expand_trim));
                    }
                } else {
                    // An unclosed `$<` is not a group reference; keep it.
                    with_groups.push_str("$<");
                    with_groups.push_str(&name);
                }
            }
            _ => with_groups.push('$'),
        }
    }

    expand_result(&with_groups)
}

fn named_group_range(found: &regress::Match, name: &str) -> Option<std::ops::Range<usize>> {
    found
        .named_groups()
        .find_map(|(group_name, range)| (group_name == name).then_some(range).flatten())
}

/// Removes every trim string (itself macro-expanded) from a captured value.
fn trim_capture(value: &str, trim_strings: &[String], expand_trim: &dyn Fn(&str) -> String) -> String {
    let mut trimmed = value.to_string();
    for trim_string in trim_strings {
        let needle = expand_trim(trim_string);
        if needle.is_empty() {
            continue;
        }
        trimmed = trimmed.replace(&needle, "");
    }
    trimmed
}

#[cfg(test)]
mod tests {
    use tt_domain::models::regex_script::{RegexPlacement, RegexStage, RegexTarget};

    use super::*;

    fn engine() -> RegexEngine {
        RegexEngine::new(Arc::new(BasicMacroExpander))
    }

    fn names<'a>() -> MacroContext<'a> {
        MacroContext {
            character_name: Some("Alice"),
            user_name: Some("Bob"),
        }
    }

    fn script(json: serde_json::Value) -> RegexScript {
        let mut value = json;
        value["markdownOnly"] = serde_json::Value::Bool(true);
        value["promptOnly"] = serde_json::Value::Bool(true);
        if value.get("placement").is_none() {
            value["placement"] = serde_json::json!(2);
        }
        serde_json::from_value(value).expect("script parses")
    }

    fn display(depth: Option<usize>) -> RegexContext<'static> {
        RegexContext {
            character_name: Some("Alice"),
            ..RegexContext::display(RegexPlacement::AiOutput, depth, None)
        }
    }

    fn run(scripts: &[RegexScript], text: &str) -> RegexOutcome {
        engine().apply(scripts, text, &display(Some(0)), names())
    }

    fn states(outcome: &RegexOutcome) -> Vec<RunState> {
        outcome.runs.iter().map(|run| run.state.clone()).collect()
    }

    #[test]
    fn replaces_every_match_with_the_global_flag_and_only_the_first_without() {
        let global = script(serde_json::json!({ "findRegex": "/o/g", "replaceString": "0" }));
        assert_eq!(run(&[global], "foo").text, "f00");

        let single = script(serde_json::json!({ "findRegex": "/o/", "replaceString": "0" }));
        assert_eq!(run(&[single], "foo").text, "f0o");
    }

    #[test]
    fn groups_match_alias_and_trim_strings_follow_the_legacy_syntax() {
        let groups = script(serde_json::json!({
            "findRegex": "<x>([\\s\\S]*?)</x>",
            "replaceString": "[$1|{{MATCH}}]",
            "trimStrings": ["remove"],
        }));
        assert_eq!(run(&[groups], "a <x>keep remove</x> z").text, "a [keep |<x>keep </x>] z", "trim strings reach the whole match too");

        let named = script(serde_json::json!({ "findRegex": "(?<first>\\w+)\\s+(?<second>\\w+)", "replaceString": "$<second> $<first>" }));
        assert_eq!(run(&[named], "hello world").text, "world hello");

        // Any other dollar sequence is literal text, as with a function replacer.
        let literal = script(serde_json::json!({ "findRegex": "/b/", "replaceString": "$$ $& $<unclosed" }));
        let compiled = regress::Regex::new("b").unwrap();
        let found = compiled.find("abc").expect("b is in abc");
        assert_eq!((found.start(), found.end()), (1, 2), "the match is the b alone");
        let expanded = expand_template("$$ $& $<unclosed", "abc", &found, &[], &|value| value.to_string(), &|value| value.to_string());
        assert_eq!(expanded, "$$ $& $<unclosed", "the template on its own");
        let with_flags = regress::Regex::with_flags("b", "").unwrap();
        let found = with_flags.find("abc").expect("b is in abc");
        assert_eq!((found.start(), found.end()), (1, 2), "the match is the b alone, with flags");
        let names = MacroContext { character_name: Some("Alice"), user_name: Some("Bob") };
        let expander = BasicMacroExpander;
        let expanded = expand_template("$$ $& $<unclosed", "abc", &found, &[], &|value| expander.expand(value, &names), &|value| expander.expand(value, &names));
        assert_eq!(expanded, "$$ $& $<unclosed", "the template through the basic expander");
        let script = script(serde_json::json!({ "findRegex": "/b/", "replaceString": "$$ $& $<unclosed" }));
        assert_eq!(replace_match_alias(&script.replace_string), "$$ $& $<unclosed", "the alias pass leaves it alone");
        let parsed = js_regex::parse(&script.find_regex).expect("/b/ parses");
        assert_eq!((parsed.pattern.as_str(), parsed.flags.as_str()), ("b", ""), "the literal parses to b");
        let flags = match js_regex::regress_flags(&parsed.flags) { Ok(flags) => flags, Err(_) => panic!("no flags") };
        let mut cache = RegexCache::new(4);
        let compiled = cache.get_or_compile(&parsed.pattern, &flags).expect("compiles");
        let ranges: Vec<(usize, usize)> = compiled.find_iter("abc").map(|m| (m.start(), m.end())).collect();
        assert_eq!(ranges, [(1, 2)], "the cached regex finds the b alone");
        let found = compiled.find_iter("abc").next().expect("one match");
        let expanded = expand_template("$$ $& $<unclosed", "abc", &found, &script.trim_strings, &|value| expander.expand(value, &names), &|value| expander.expand(value, &names));
        assert_eq!(expanded, "$$ $& $<unclosed", "the template with the script's trim strings");
        assert_eq!(run(&[literal], "abc").text, "a$$ $& $<unclosed c");
    }

    #[test]
    fn a_missing_group_becomes_empty_and_an_unclosed_reference_stays() {
        let optional = script(serde_json::json!({ "findRegex": "/a(x)?/", "replaceString": "<$1|$2|$<nope>" }));
        assert_eq!(run(&[optional], "a").text, "<||");

        let unclosed = script(serde_json::json!({ "findRegex": "/a/", "replaceString": "$<x" }));
        assert_eq!(run(&[unclosed], "a").text, "$<x");
    }

    #[test]
    fn macros_expand_in_the_replacement_in_trim_strings_and_in_the_pattern() {
        let replacement = script(serde_json::json!({ "findRegex": "/hi/", "replaceString": "hi {{user}}, from <BOT>" }));
        assert_eq!(run(&[replacement], "hi").text, "hi Bob, from Alice");

        let trimmed = script(serde_json::json!({
            "findRegex": "/name is ([A-Za-z]+)/",
            "replaceString": "$1",
            "trimStrings": ["{{char}}"],
        }));
        assert_eq!(run(&[trimmed], "name is Alice").text, "");

        let raw = script(serde_json::json!({ "findRegex": "/{{user}}/", "replaceString": "you", "substituteRegex": 1 }));
        assert_eq!(run(&[raw], "Bob").text, "you");

        // An escaped substitution only differs once a name carries pattern syntax.
        let dotted = MacroContext {
            character_name: Some("A.B"),
            user_name: None,
        };
        let raw = script(serde_json::json!({ "findRegex": "/{{char}}/", "replaceString": "x", "substituteRegex": 1 }));
        let escaped = script(serde_json::json!({ "findRegex": "/{{char}}/", "replaceString": "x", "substituteRegex": 2 }));
        let engine = engine();
        assert_eq!(engine.apply(&[raw], "AxB", &display(Some(0)), dotted).text, "x");
        assert_eq!(engine.apply(std::slice::from_ref(&escaped), "AxB", &display(Some(0)), dotted).text, "AxB");
        assert_eq!(engine.apply(&[escaped], "A.B", &display(Some(0)), dotted).text, "x");

        // Without substitution the braces are just characters to match.
        let untouched = script(serde_json::json!({ "findRegex": "/\\{\\{user\\}\\}/", "replaceString": "you" }));
        assert_eq!(run(&[untouched], "{{user}}").text, "you");
    }

    #[test]
    fn scripts_run_in_the_order_they_are_listed() {
        let first = script(serde_json::json!({ "scriptName": "first", "findRegex": "/a/g", "replaceString": "b" }));
        let second = script(serde_json::json!({ "scriptName": "second", "findRegex": "/b/g", "replaceString": "c" }));
        let outcome = run(&[first, second], "ab");
        assert_eq!(outcome.text, "cc");
        assert_eq!(outcome.runs.iter().map(|run| run.name.as_str()).collect::<Vec<_>>(), ["first", "second"]);
    }

    #[test]
    fn every_script_is_reported_with_what_happened_to_it() {
        let applies = script(serde_json::json!({ "id": "1", "scriptName": "applies", "findRegex": "/a/g", "replaceString": "b" }));
        let unmatched = script(serde_json::json!({ "id": "2", "scriptName": "unmatched", "findRegex": "/zzz/", "replaceString": "b" }));
        let mut inactive = script(serde_json::json!({ "scriptName": "inactive", "findRegex": "/b/", "replaceString": "c" }));
        inactive.disabled = true;
        let broken = script(serde_json::json!({ "scriptName": "broken", "findRegex": "/(/", "replaceString": "c" }));

        let outcome = run(&[applies, unmatched, inactive, broken], "a");
        assert_eq!(outcome.text, "b");
        let states = states(&outcome);
        assert_eq!(states[0], RunState::Applied { replacements: 1 });
        assert_eq!(states[1], RunState::Unmatched);
        assert_eq!(states[2], RunState::NotActive { reason: InactiveReason::Disabled });
        assert!(matches!(&states[3], RunState::Failed { message } if message.contains("does not compile")), "{}", format!("{states:?}"));
        assert_eq!(outcome.runs[0].id.as_deref(), Some("1"));
        assert_eq!(outcome.runs[2].id, None);
    }

    #[test]
    fn an_unmatched_script_is_reported_as_such_and_leaves_the_text_alone() {
        let nothing = script(serde_json::json!({ "scriptName": "nothing", "findRegex": "/q/", "replaceString": "x" }));
        let outcome = run(&[nothing], "abc");
        assert_eq!(outcome.text, "abc");
        assert_eq!(states(&outcome), [RunState::Unmatched]);
    }

    #[test]
    fn the_sticky_flag_and_an_unclosed_literal_are_failures() {
        let sticky = script(serde_json::json!({ "findRegex": "/a/y", "replaceString": "b" }));
        let unclosed = script(serde_json::json!({ "findRegex": "/a", "replaceString": "b" }));
        let outcome = run(&[sticky, unclosed], "a");
        assert_eq!(outcome.text, "a");
        assert!(matches!(&states(&outcome)[0], RunState::Failed { message } if message.contains("sticky")));
        assert!(matches!(&states(&outcome)[1], RunState::Failed { message } if message.contains("never closed")));
    }

    #[test]
    fn a_script_held_back_while_streaming_runs_once_the_reply_is_complete() {
        let mut script = script(serde_json::json!({ "findRegex": "/a/", "replaceString": "b", "xTauritavern": { "stream": false } }));
        script.x_tauritavern.stream = false;
        let engine = engine();
        let mut streaming = display(Some(0));
        streaming.streaming = true;
        assert_eq!(engine.apply(&[script.clone()], "a", &streaming, names()).text, "a");
        assert_eq!(engine.apply(&[script], "a", &display(Some(0)), names()).text, "b");
    }

    #[test]
    fn an_html_stage_script_waits_for_the_html_request() {
        let mut script = script(serde_json::json!({ "findRegex": "/<b>/", "replaceString": "<i>", "xTauritavern": { "stage": "html" } }));
        script.x_tauritavern.stage = RegexStage::Html;
        let engine = engine();
        assert_eq!(engine.apply(&[script.clone()], "<b>", &display(None), names()).text, "<b>");
        let html = RegexContext {
            stage: RegexStage::Html,
            target: RegexTarget::Display,
            ..display(None)
        };
        assert_eq!(engine.apply(&[script], "<b>", &html, names()).text, "<i>");
    }

    #[test]
    fn context_names_flow_into_the_macros() {
        let names = script(serde_json::json!({ "findRegex": "/x/", "replaceString": "{{char}} {{user}}" }));
        let engine = engine();
        let anonymous = RegexContext::display(RegexPlacement::AiOutput, Some(0), None);
        let outcome = engine.apply(std::slice::from_ref(&names), "x", &anonymous, MacroContext::default());
        // Nothing to fill in: the macros stay visible instead of vanishing.
        assert_eq!(outcome.text, "{{char}} {{user}}");
        let named = engine.apply(
            std::slice::from_ref(&names),
            "x",
            &anonymous,
            MacroContext {
                character_name: Some("Carol"),
                user_name: Some("Dan"),
            },
        );
        assert_eq!(named.text, "Carol Dan");
    }

    #[test]
    fn matches_are_capped() {
        let looping = script(serde_json::json!({ "findRegex": "/a/g", "replaceString": "b" }));
        let text = "a".repeat(MAX_MATCHES_PER_SCRIPT + 1);
        let outcome = run(&[looping], &text);
        assert_eq!(outcome.text, text, "a script that overruns is dropped, not half applied");
        assert!(matches!(&states(&outcome)[0], RunState::Failed { message } if message.contains("matches")));
    }

    #[test]
    fn macro_values_are_escaped_for_patterns() {
        assert_eq!(escape_macro_value("a.b(c)"), "a\\.b\\(c\\)");
        assert_eq!(escape_macro_value("x/y"), "x\\/y");
        assert_eq!(escape_macro_value("tab\there"), "tab\\there");
        assert_eq!(escape_macro_value("plain - text"), "plain - text", "a hyphen is not special to the legacy sanitizer");
    }

    #[test]
    fn match_alias_is_replaced_in_any_letter_case_and_only_as_a_whole_word() {
        assert_eq!(replace_match_alias("{{match}} {{Match}} {{matcher}}"), "$0 $0 {{matcher}}");
    }

    #[test]
    fn the_explanation_serializes_to_the_documented_shape() {
        let json = serde_json::to_value(RunState::Applied { replacements: 2 }).unwrap();
        assert_eq!(json, serde_json::json!({ "state": "applied", "detail": { "replacements": 2 } }));
        let json = serde_json::to_value(RunState::Unmatched).unwrap();
        assert_eq!(json, serde_json::json!({ "state": "unmatched" }));
        let json = serde_json::to_value(RunState::NotActive { reason: InactiveReason::Disabled }).unwrap();
        assert_eq!(json, serde_json::json!({ "state": "not_active", "detail": { "reason": "disabled" } }));
    }
}
