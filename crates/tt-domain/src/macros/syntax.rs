//! Finding `{{…}}` calls in text and reading their parts.
//!
//! A call opens with `{{` (not preceded by a backslash) and closes with the
//! `}}` that balances it, so a call can hold other calls. Inside:
//!
//! - `!?~#` are flags (`#` keeps a scoped block's whitespace);
//! - `{{//}}` opens a comment, `{{///}}` closes one;
//! - `{{/name}}` closes the scoped block `{{name …}}` opened earlier;
//! - then the name — a letter, then letters, digits, `_` and `-` — and what
//!   follows: nothing, `::`-separated arguments, or (legacy) one argument
//!   written with spaces, as in `{{roll 1d20}}`.

/// One call as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MacroCall<'a> {
    /// From `{{` to `}}`.
    pub raw: &'a str,
    /// Between the braces.
    pub inner: &'a str,
    /// Flags in front of the name.
    pub keep_whitespace: bool,
    /// Trimmed; `if` in `{{if x}}`, empty for `{{ }}`.
    pub name: &'a str,
    /// `true` for `{{/name}}`.
    pub is_closer: bool,
    /// What follows the name, untrimmed: `::a::b`, ` 1d20` or nothing.
    pub rest: &'a str,
    /// Byte offset of `{{` in the scanned text.
    pub offset: usize,
    /// Byte offset just past `}}`.
    pub end: usize,
}

impl MacroCall<'_> {
    /// The call's arguments, unparsed.
    pub fn arguments(&self) -> Vec<&str> {
        split_arguments(self.rest)
    }
}

/// The next call at or after `from`. A `{{` that nothing closes is text.
pub fn next_call(text: &str, from: usize) -> Option<MacroCall<'_>> {
    let mut at = from;
    while let Some(relative) = text[at..].find("{{") {
        let start = at + relative;
        // `\{\{` is how a literal `{{` is written.
        if start > 0 && text.as_bytes()[start - 1] == b'\\' {
            at = start + 2;
            continue;
        }
        match closing_braces(text, start) {
            Some(end) => return Some(parse(text, start, end)),
            None => at = start + 2,
        }
    }
    None
}

/// Offset just past the `}}` that closes the `{{` at `start`.
fn closing_braces(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 1usize;
    let mut index = start + 2;
    while index + 1 < bytes.len() {
        if bytes[index] == b'{' && bytes[index + 1] == b'{' {
            depth += 1;
            index += 2;
        } else if bytes[index] == b'}' && bytes[index + 1] == b'}' {
            // `}}}`: the legacy lexer's text token is greedy, so a `}` that
            // closes a single brace just before belongs to the content.
            if depth == 1 && bytes.get(index + 2) == Some(&b'}') {
                index += 1;
                continue;
            }
            depth -= 1;
            if depth == 0 {
                return Some(index + 2);
            }
            index += 2;
        } else {
            index += 1;
        }
    }
    None
}

fn parse(text: &str, start: usize, end: usize) -> MacroCall<'_> {
    let inner = &text[start + 2..end - 2];
    let mut at = 0;
    let mut keep_whitespace = false;
    for ch in inner.chars() {
        match ch {
            '#' => keep_whitespace = true,
            '!' | '?' | '~' => {}
            _ => break,
        }
        at += 1;
    }
    while inner[at..].starts_with(' ') || inner[at..].starts_with('\t') {
        at += 1;
    }
    let after_flags = &inner[at..];

    // `{{///}}` closes the comment block `{{//}}` opened earlier.
    let (name, is_closer, rest): (&str, bool, &str) = if after_flags.starts_with("///") {
        ("//", true, "")
    } else if let Some(after_two) = after_flags.strip_prefix("//") {
        ("//", false, strip_separator(after_two))
    } else if let Some(after_slash) = after_flags.strip_prefix('/') {
        let (name, rest) = split_name(after_slash);
        (name, true, rest)
    } else {
        let (name, rest) = split_name(after_flags);
        (name, false, rest)
    };

    MacroCall {
        raw: &text[start..end],
        inner,
        keep_whitespace,
        name,
        is_closer,
        rest,
        offset: start,
        end,
    }
}

/// Splits an identifier off the front; the rest is what follows the name.
fn split_name(text: &str) -> (&str, &str) {
    let bytes = text.as_bytes();
    let mut length = 0;
    for (index, &byte) in bytes.iter().enumerate() {
        let is_name_byte = byte.is_ascii_alphanumeric()
            || byte == b'_'
            || byte == b'-';
        let starts_name = byte.is_ascii_alphabetic();
        if (index == 0 && starts_name) || (index > 0 && is_name_byte) {
            length = index + 1;
        } else {
            break;
        }
    }
    // A name may not end in a hyphen; it belongs to what follows.
    while length > 0 && bytes[length - 1] == b'-' {
        length -= 1;
    }
    (&text[..length], &text[length..])
}

fn strip_separator(text: &str) -> &str {
    text.strip_prefix(':').unwrap_or(text)
}

/// `::a::b` becomes `[a, b]`; `::` inside a nested call does not split.
/// A single argument written with spaces (` 1d20`) is trimmed. A lone `:`
/// counts as `::`, for the legacy `{{time:UTC-2}}` spelling.
pub fn split_arguments(rest: &str) -> Vec<&str> {
    let trimmed = rest.trim_start_matches([' ', '\t']);
    if trimmed.is_empty() {
        return Vec::new();
    }
    if !trimmed.starts_with(':') {
        return vec![rest.trim()];
    }
    let body = trimmed.strip_prefix("::").unwrap_or_else(|| trimmed.strip_prefix(':').unwrap_or(trimmed));

    let mut arguments = Vec::new();
    let mut depth = 0usize;
    let mut start = 0;
    let bytes = body.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'{' && bytes.get(index + 1) == Some(&b'{') {
            depth += 1;
            index += 2;
        } else if bytes[index] == b'}' && bytes.get(index + 1) == Some(&b'}') {
            depth = depth.saturating_sub(1);
            index += 2;
        } else if depth == 0 && bytes[index] == b':' && bytes.get(index + 1) == Some(&b':') {
            arguments.push(&body[start..index]);
            index += 2;
            start = index;
        } else {
            index += 1;
        }
    }
    arguments.push(&body[start..]);
    arguments
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(text: &str) -> MacroCall<'_> {
        next_call(text, 0).expect("a call")
    }

    #[test]
    fn reads_name_flags_and_arguments() {
        let call = first("x {{setvar::hp::{{roll::1d6}}}} y");
        assert_eq!(call.name, "setvar");
        assert_eq!(call.offset, 2);
        assert_eq!(call.end, 31);
        assert_eq!(call.arguments(), ["hp", "{{roll::1d6}}"]);
        assert!(!call.keep_whitespace);

        assert!(first("{{#if::x}}").keep_whitespace);
        assert!(first("{{/if}}").is_closer);
        assert_eq!(first("{{/if}}").name, "if");
        assert_eq!(first("{{  user }}").name, "user");
        assert_eq!(first("{{ roll 1d20 }}").arguments(), ["1d20"]);
        assert_eq!(first("{{time:UTC-2}}").arguments(), ["UTC-2"]);
        assert_eq!(first("{{//}}note{{///}}").name, "//");
        assert!(first("{{///}}").is_closer);
        assert_eq!(first("{{///}}").name, "//");
        assert_eq!(first("{{ char_version }}").name, "char_version");
        assert_eq!(first("{{}}").name, "");
    }

    #[test]
    fn a_call_holds_other_calls_and_single_braces_are_text() {
        // The call ends at the `}}` that balances it; what follows is text.
        let call = first("{{if::{{getvar::x}}::yes {not a call}}}");
        assert_eq!(call.raw, "{{if::{{getvar::x}}::yes {not a call}}}");
        assert_eq!(call.arguments(), ["{{getvar::x}}", "yes {not a call}"]);
        assert_eq!(next_call("{{if::{{getvar::x}}::yes {not a call}}}", call.end), None);
    }

    #[test]
    fn escaped_and_unclosed_openers_are_text() {
        assert_eq!(next_call("a \\{{user}} b", 0), None);
        assert_eq!(first("a {{ unclosed {{user}}").name, "user");
        assert_eq!(next_call("{{ never closed", 0), None);
        assert_eq!(next_call("plain {text}", 0), None);
    }

    #[test]
    fn arguments_split_only_outside_nested_calls() {
        assert_eq!(split_arguments("::{{pick::a::b}}::c"), ["{{pick::a::b}}", "c"]);
        assert_eq!(split_arguments("::"), [""]);
        assert_eq!(split_arguments(""), Vec::<&str>::new());
    }
}
