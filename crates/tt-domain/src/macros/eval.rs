//! Walking text and running the macros found in it.
//!
//! The order is the legacy engine's: pre-process (old spellings rewritten),
//! evaluate — inner calls before the call that holds them, a scoped block
//! only on the branch that is chosen — then post-process (escaped braces
//! unescaped, a lone `{{trim}}` removed with the newlines around it).
//!
//! A macro that is not known, or that fails, stays as written; the calls
//! nested in its arguments are still evaluated, as in the legacy engine.

use crate::macros::builtin;
use crate::macros::env::{MacroEnv, Scope};
use crate::macros::syntax::{self, MacroCall};

/// Nesting beyond this is returned as it is: a macro that keeps calling
/// itself must not hang a request.
const MAX_DEPTH: u32 = 48;
const TRIM_MARKER: &str = "{{trim}}";

/// Expands every macro in `text`.
pub fn expand(text: &str, env: &mut MacroEnv) -> String {
    expand_with(text, env, None)
}

/// Like [`expand`], with every value a macro produced passed through
/// `sanitize` first. Used for regex patterns, where a value that happens to
/// contain pattern syntax must not change the pattern.
pub fn expand_with(
    text: &str,
    env: &mut MacroEnv,
    sanitize: Option<&dyn Fn(&str) -> String>,
) -> String {
    let prepared = preprocess(text);
    let evaluated = evaluate(&prepared, env, 0, 0, sanitize);
    postprocess(&evaluated)
}

fn evaluate(
    text: &str,
    env: &mut MacroEnv,
    offset: usize,
    depth: u32,
    sanitize: Option<&dyn Fn(&str) -> String>,
) -> String {
    if depth > MAX_DEPTH {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(call) = syntax::next_call(text, at) {
        out.push_str(&text[at..call.offset]);
        at = call.end;

        // A closer with nothing to close is text.
        if call.is_closer {
            out.push_str(call.raw);
            continue;
        }

        if let Some(closer) = scoped_block(text, &call) {
            let content = &text[call.end..closer.offset];
            out.push_str(&evaluate_scoped(&call, content, env, offset + call.offset, depth, sanitize));
            at = closer.end;
            continue;
        }

        out.push_str(&evaluate_call(&call, env, offset + call.offset, depth, sanitize));
    }
    out.push_str(&text[at..]);
    out
}

/// Whether `call` opens a block that has to be closed: `{{if condition}}` (a
/// condition and nothing else), a bare `{{trim}}`, a bare `{{//}}`.
fn opens_block(call: &MacroCall<'_>) -> bool {
    match call.name.to_ascii_lowercase().as_str() {
        "if" => call.arguments().len() == 1,
        "trim" | "//" => call.rest.is_empty(),
        _ => false,
    }
}

/// The `{{/name}}` that closes the block `call` opens, if there is one before
/// the text ends.
fn scoped_block<'a>(text: &'a str, call: &MacroCall<'a>) -> Option<MacroCall<'a>> {
    if !opens_block(call) {
        return None;
    }
    let mut nesting = 0usize;
    let mut at = call.end;
    while let Some(next) = syntax::next_call(text, at) {
        if next.name.eq_ignore_ascii_case(call.name) {
            if next.is_closer {
                if nesting == 0 {
                    return Some(next);
                }
                nesting -= 1;
            } else if opens_block(&next) {
                nesting += 1;
            }
        }
        at = next.end;
    }
    None
}

fn evaluate_scoped(
    call: &MacroCall<'_>,
    content: &str,
    env: &mut MacroEnv,
    offset: usize,
    depth: u32,
    sanitize: Option<&dyn Fn(&str) -> String>,
) -> String {
    if depth > MAX_DEPTH {
        return format!("{}{}{{/{}}}", call.raw, content, call.name);
    }
    let name = call.name.to_ascii_lowercase();
    if name == "//" {
        return String::new();
    }
    if name == "trim" {
        return trim_dedent(&evaluate(content, env, offset, depth + 1, sanitize));
    }
    let condition = call.arguments().first().copied().unwrap_or_default();
    eval_if(condition, content, call.keep_whitespace, env, offset, depth, sanitize)
}

fn evaluate_call(
    call: &MacroCall<'_>,
    env: &mut MacroEnv,
    offset: usize,
    depth: u32,
    sanitize: Option<&dyn Fn(&str) -> String>,
) -> String {
    if depth > MAX_DEPTH {
        return call.raw.to_string();
    }
    let name = call.name.to_ascii_lowercase();
    let arguments = call.arguments();

    match name.as_str() {
        // Only meaningful inside a scoped `{{if}}`.
        "else" => return String::new(),
        "//" | "comment" => return String::new(),
        // Removed with the newlines around it, once everything else ran.
        "trim" => return TRIM_MARKER.to_string(),
        // `{{if::condition::content}}`: the content is everything after the condition.
        "if" if arguments.len() >= 2 => {
            let content = arguments[1..].join("::");
            return eval_if(arguments[0], &content, call.keep_whitespace, env, offset, depth, sanitize);
        }
        _ => {}
    }

    let resolved: Vec<String> = arguments
        .iter()
        .map(|argument| evaluate(argument, env, offset, depth + 1, sanitize))
        .collect();

    match builtin::run(&name, &resolved, env, offset) {
        Some(value) => match sanitize {
            Some(sanitize) => sanitize(&value),
            None => value,
        },
        None => {
            // Not a macro we know: keep it, with its nested calls resolved.
            let head = &call.inner[..call.inner.len() - call.rest.len()];
            let tail = evaluate(call.rest, env, offset, depth + 1, sanitize);
            format!("{{{{{head}{tail}}}}}")
        }
    }
}

/// `{{if}}`: the condition is resolved first, then only the chosen branch is.
fn eval_if(
    condition: &str,
    content: &str,
    keep_whitespace: bool,
    env: &mut MacroEnv,
    offset: usize,
    depth: u32,
    sanitize: Option<&dyn Fn(&str) -> String>,
) -> String {
    let (inverted, condition) = match condition.trim_start().strip_prefix('!') {
        Some(rest) => (true, rest.trim_start()),
        None => (false, condition),
    };
    let mut resolved = evaluate(condition, env, offset, depth + 1, sanitize);

    // `.name` / `$name` stand for a variable; a bare macro name for its value.
    let naked = resolved.trim();
    if let Some(variable) = naked.strip_prefix(['.', '$'])
        && is_variable_name(variable)
    {
        let scope = if naked.starts_with('.') { Scope::Local } else { Scope::Global };
        resolved = env.variables.get(scope, variable).to_display();
    } else if builtin::takes_no_argument(naked) {
        resolved = evaluate(&format!("{{{{{naked}}}}}"), env, offset, depth + 1, sanitize);
    }

    let falsy = resolved.is_empty() || is_false_boolean(&resolved);
    let truthy = falsy == inverted;

    let (then_branch, else_branch) = split_on_else(content);
    let chosen = if truthy {
        then_branch
    } else if let Some(branch) = else_branch {
        branch
    } else {
        return String::new();
    };
    let mut result = evaluate(chosen, env, offset, depth + 1, sanitize);
    if !keep_whitespace {
        result = trim_dedent(&result);
    }
    result
}

fn is_false_boolean(text: &str) -> bool {
    matches!(text.trim().to_ascii_lowercase().as_str(), "off" | "false" | "0")
}

fn is_variable_name(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic())
        && text.chars().last().is_some_and(|last| last.is_alphanumeric() || last == '_')
        && chars.all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '-')
}

/// Splits block content at the `{{else}}` that belongs to this block; an
/// `{{if}}` block nested in the content is stepped over whole.
fn split_on_else(content: &str) -> (&str, Option<&str>) {
    let mut at = 0;
    while let Some(next) = syntax::next_call(content, at) {
        if let Some(inner) = scoped_block(content, &next) {
            at = inner.end;
            continue;
        }
        if next.name.eq_ignore_ascii_case("else") {
            return (&content[..next.offset], Some(&content[next.end..]));
        }
        at = next.end;
    }
    (content, None)
}

/// The legacy `trimScopedContent`: the first non-empty line's indentation is
/// removed from every line, then the whole is trimmed.
pub fn trim_dedent(content: &str) -> String {
    let lines: Vec<&str> = content.split('\n').collect();
    let indent_of = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let base_indent = lines
        .iter()
        .find(|line| !line.trim().is_empty())
        .map(|line| indent_of(line))
        .unwrap_or(0);
    if base_indent == 0 {
        return content.trim().to_string();
    }
    let dedented: Vec<String> = lines
        .iter()
        .map(|line| {
            let trimmed = line.trim_start_matches([' ', '\t']);
            let removed = line.len() - trimmed.len();
            if removed >= base_indent {
                &line[base_indent..]
            } else {
                trimmed
            }
        })
        .map(str::to_string)
        .collect();
    dedented.join("\n").trim().to_string()
}

/// Old spellings, rewritten so they go through the same engine.
fn preprocess(text: &str) -> String {
    let text = rewrite_legacy_time(text);
    let text = replace_ci(&text, "<USER>", "{{user}}");
    let text = replace_ci(&text, "<BOT>", "{{char}}");
    let text = replace_ci(&text, "<CHAR>", "{{char}}");
    let text = replace_ci(&text, "<GROUP>", "{{group}}");
    replace_ci(&text, "<CHARIFNOTGROUP>", "{{charIfNotGroup}}")
}

/// `{{time_UTC-2}}` → `{{time::UTC-2}}`.
fn rewrite_legacy_time(text: &str) -> String {
    let lowered = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut search = 0;
    while let Some(relative) = lowered[search..].find("{{time_") {
        let start = search + relative;
        let spec_at = start + "{{time_".len();
        if let Some(end) = lowered[spec_at..].find("}}") {
            let spec = &text[spec_at..spec_at + end];
            if is_utc_offset(spec) {
                out.push_str(&text[at..start]);
                out.push_str(&format!("{{{{time::{spec}}}}}"));
                at = spec_at + end + 2;
            }
        }
        search = spec_at;
    }
    out.push_str(&text[at..]);
    out
}

fn is_utc_offset(spec: &str) -> bool {
    spec.len() >= 5
        && spec[..3].eq_ignore_ascii_case("utc")
        && matches!(spec.as_bytes()[3], b'+' | b'-')
        && spec[4..].bytes().all(|byte| byte.is_ascii_digit())
}

/// A lone `{{trim}}` goes together with the newlines around it; `\{` and `\}`
/// become braces.
fn postprocess(text: &str) -> String {
    let lowered = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut search = 0;
    while let Some(relative) = lowered[search..].find(TRIM_MARKER) {
        let start = search + relative;
        let end = start + TRIM_MARKER.len();
        out.push_str(&text[at..start]);
        out.truncate(out.len() - trailing_newlines(&out));
        at = end + leading_newlines(&text[end..]);
        search = end;
    }
    out.push_str(&text[at..]);
    out.replace("\\{", "{").replace("\\}", "}")
}

fn trailing_newlines(text: &str) -> usize {
    text.bytes().rev().take_while(|byte| *byte == b'\n' || *byte == b'\r').count()
}

fn leading_newlines(text: &str) -> usize {
    text.bytes().take_while(|byte| *byte == b'\n' || *byte == b'\r').count()
}

/// Replaces every case-insensitive occurrence of `needle`.
fn replace_ci(text: &str, needle: &str, replacement: &str) -> String {
    let lowered = text.to_ascii_lowercase();
    let needle = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(relative) = lowered[at..].find(&needle) {
        let start = at + relative;
        out.push_str(&text[at..start]);
        out.push_str(replacement);
        at = start + needle.len();
    }
    out.push_str(&text[at..]);
    out
}

#[cfg(test)]
mod tests {
    use crate::macros::env::VariableValue;

    use super::*;

    fn env() -> MacroEnv {
        MacroEnv {
            names: crate::macros::env::MacroNames {
                user: "Bob".to_string(),
                character: "Alice".to_string(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn unknown_macros_stay_as_written_with_their_nested_calls_resolved() {
        let mut env = env();
        assert_eq!(expand("{{charIfNotGroup}}", &mut env), "{{charIfNotGroup}}");
        assert_eq!(expand("{{whatever::{{user}}::x}}", &mut env), "{{whatever::Bob::x}}");
        assert_eq!(expand("{{}} {{ nope }}", &mut env), "{{}} {{ nope }}");
    }

    #[test]
    fn braces_can_be_escaped_and_lone_closers_are_text() {
        let mut env = env();
        assert_eq!(expand("\\{{user}}", &mut env), "{{user}}");
        assert_eq!(expand("{{/if}}", &mut env), "{{/if}}");
    }

    #[test]
    fn old_spellings_are_understood() {
        let mut env = env();
        assert_eq!(expand("<USER> and <BOT>", &mut env), "Bob and Alice");
        // Rewritten to `{{time::UTC-2}}`; with no clock the time macros are empty.
        assert_eq!(expand("{{time_UTC-2}}", &mut env), "");
    }

    #[test]
    fn a_lone_trim_takes_the_newlines_around_it() {
        let mut env = env();
        assert_eq!(expand("a\n{{trim}}\nb", &mut env), "ab");
        assert_eq!(expand("a\r\n{{TRIM}}\r\n\r\nb", &mut env), "ab");
        assert_eq!(expand("a {{trim}} b", &mut env), "a  b");
    }

    #[test]
    fn a_scoped_if_runs_only_the_chosen_branch() {
        let mut env = env();
        env.variables.set(Scope::Local, "hp", VariableValue::Number(5.0));
        let text = "{{if .hp}}hurt: {{incvar::hp}}{{else}}fine{{/if}}";
        assert_eq!(expand(text, &mut env), "hurt: 6");
        assert_eq!(expand("{{if .mana}}yes{{else}}none{{/if}}", &mut env), "none");
        assert_eq!(expand("{{if !.mana}}yes{{/if}}", &mut env), "yes");
        assert_eq!(expand("{{if .hp}}A{{/if}}", &mut env), "A");
        assert_eq!(expand("{{if::false::A{{else}}B}}", &mut env), "B");
        assert_eq!(expand("{{if::on::A{{else}}B}}", &mut env), "A");
        assert_eq!(expand("{{if off}}A{{/if}}", &mut env), "");
    }

    #[test]
    fn an_if_inside_an_if_keeps_its_own_else() {
        let mut env = env();
        assert_eq!(
            expand("{{if .a}}x{{if .a}}1{{else}}2{{/if}}y{{else}}z{{/if}}", &mut env),
            "z"
        );
    }

    #[test]
    fn scoped_trim_and_comments() {
        let mut env = env();
        assert_eq!(expand("a {{trim}}\n  kept {{user}} \n{{/trim}} b", &mut env), "a kept Bob b");
        assert_eq!(expand("x{{//}} hidden {{user}}\nmore{{///}}y", &mut env), "xy");
        assert_eq!(expand("x{{// one line}}y", &mut env), "xy");
        assert_eq!(expand("x{{//}} a {{// b}} c {{///}}y", &mut env), "xy");
    }

    #[test]
    fn the_hash_flag_keeps_a_blocks_whitespace() {
        let mut env = env();
        env.variables.set(Scope::Local, "a", crate::macros::env::VariableValue::Number(1.0));
        assert_eq!(expand("a{{#if .a}}  x  {{/if}}b", &mut env), "a  x  b");
        assert_eq!(expand("a{{if .a}}  x  {{/if}}b", &mut env), "axb", "without the flag the block is trimmed");
    }

    #[test]
    fn trim_dedents_to_the_first_indented_line() {
        assert_eq!(trim_dedent("\n    a\n      b\n  c\n"), "a\n  b\nc");
        assert_eq!(trim_dedent("  flat  "), "flat");
        assert_eq!(trim_dedent(""), "");
    }

    #[test]
    fn nesting_is_bounded_and_terminates() {
        let mut env = env();
        let mut text = String::from("x");
        for _ in 0..80 {
            text = format!("{{reverse::{text}}}");
        }
        let result = expand(&text, &mut env);
        assert!(!result.is_empty());
    }

    #[test]
    fn macro_values_can_be_sanitized() {
        let mut env = env();
        let sanitize = |value: &str| value.replace('.', "\\.");
        env.names.character = "A.B".to_string();
        let out = expand_with("{{char}} and {{user}}", &mut env, Some(&sanitize));
        assert_eq!(out, "A\\.B and Bob");
    }
}
