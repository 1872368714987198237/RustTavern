//! What the legacy `cleanUpMessage` did to a finished reply before it was
//! stored, minus the parts the new pipeline moved elsewhere.
//!
//! Kept, because the stored text depends on them: the stopping strings, the
//! wrong-name trims (`allow_name1_display` / `allow_name2_display`), the
//! `<|endoftext|>` cut, `collapse_newlines`, `trim_sentences` and
//! `trim_spaces`. Left out on purpose: the display rules the legacy ran
//! over the text before saving it (here the archive is never rewritten by a
//! rule; the rules run when a message is rendered), instruct-mode
//! sequences, the prompt bias and Markdown repair.

/// The user's stopping strings (`power_user.custom_stopping_strings`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StoppingStrings {
    strings: Vec<String>,
}

impl StoppingStrings {
    pub fn new<'a>(strings: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            strings: strings.into_iter().filter(|s| !s.is_empty()).map(str::to_string).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }

    pub fn strings(&self) -> &[String] {
        &self.strings
    }

    /// The text up to the first stopping string.
    pub fn cut<'a>(&self, text: &'a str) -> &'a str {
        self.strings
            .iter()
            .filter_map(|stop| text.find(stop.as_str()))
            .min()
            .map_or(text, |at| &text[..at])
    }

    /// Whether the text contains a stopping string, so the upstream has
    /// nothing more worth reading.
    pub fn complete(&self, text: &str) -> bool {
        self.strings.iter().any(|stop| text.contains(stop.as_str()))
    }
}

/// The text without a trailing fragment of a stopping string — what the
/// legacy frontend showed while the fragment was still arriving.
pub fn strip_trailing_partial<'a>(text: &'a str, stops: &StoppingStrings) -> &'a str {
    let mut cut = text.len();
    for stop in &stops.strings {
        // The longest prefix of `stop` that the text ends with.
        for length in (1..=stop.len()).rev() {
            if !stop.is_char_boundary(length) {
                continue;
            }
            if text.ends_with(&stop[..length]) {
                cut = cut.min(text.len() - length);
                break;
            }
        }
    }
    &text[..cut]
}

/// The `power_user` switches `cleanUpMessage` read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReplyCleanup {
    pub collapse_newlines: bool,
    /// `allow_name1_display`: keep a leading `User:` in the reply.
    pub allow_user_name: bool,
    /// `allow_name2_display`: keep a leading `Char:` in the reply.
    pub allow_character_name: bool,
    pub trim_sentences: bool,
    pub trim_spaces: bool,
    /// `name1` of the chat.
    pub user_name: String,
    /// `name2` of the chat.
    pub character_name: String,
}

impl ReplyCleanup {
    /// The reply as it is stored: `is_impersonate` is the user's message.
    pub fn clean(&self, text: &str, is_impersonate: bool) -> String {
        let mut text = text.to_string();
        if self.collapse_newlines {
            text = collapse_newlines(&text);
        }
        text = trim_trailing_spaces_per_line(&text);

        // The wrong name deletes the whole reply when it leads, and the
        // trailing text when it follows a newline — only when its display
        // is not allowed.
        let wrong_name = match (is_impersonate, self.allow_character_name, self.allow_user_name) {
            (true, false, _) => Some(&self.character_name),
            (false, _, false) => Some(&self.user_name),
            _ => None,
        };
        if let Some(name) = wrong_name
            && !name.is_empty()
        {
            let prefix = format!("{name}:");
            if text.starts_with(prefix.as_str()) {
                text.clear();
            }
            if let Some(at) = text.find(&format!("\n{prefix}")) {
                text.truncate(at);
            }
        }

        if let Some(at) = text.find("<|endoftext|>") {
            text.truncate(at);
        }

        // The character's own name is trimmed from the start of a reply
        // when the display of that name is not allowed.
        if !is_impersonate && !self.allow_character_name && !self.character_name.is_empty() {
            let prefix = format!("{}:", self.character_name);
            if let Some(rest) = text.strip_prefix(prefix.as_str()) {
                text = rest.trim_start().to_string();
            }
        }
        if is_impersonate {
            text = text.trim().to_string();
        }
        if self.trim_sentences {
            text = trim_to_end_sentence(&text);
        }
        if self.trim_spaces {
            text = text.trim().to_string();
        }
        text
    }
}

/// `collapseNewlines`: runs of newlines become one. A `\r\n` is one newline.
pub fn collapse_newlines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_run = false;
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '\r' && characters.peek() == Some(&'\n') {
            characters.next();
            if !in_run {
                out.push('\n');
            }
            in_run = true;
            continue;
        }
        if character == '\n' || character == '\r' {
            if !in_run {
                out.push(character);
            }
            in_run = true;
        } else {
            in_run = false;
            out.push(character);
        }
    }
    out
}

/// `text.replace(/[^\S\r\n]+$/gm, '')`: the spaces and tabs before a line
/// end go, the line ends stay.
fn trim_trailing_spaces_per_line(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (body, end) = match line.strip_suffix('\n') {
            Some(body) => (body.strip_suffix('\r').unwrap_or(body), &line[line.len() - if line.ends_with("\r\n") { 2 } else { 1 }..]),
            None => (line, ""),
        };
        result.push_str(body.trim_end_matches([' ', '\t']));
        result.push_str(end);
    }
    result
}

/// `trimToEndSentence`: the text up to the last sentence end, where a
/// sentence ends after a punctuation mark that is not preceded by space.
/// Emoji are not treated as sentence ends here.
pub fn trim_to_end_sentence(text: &str) -> String {
    const PUNCTUATION: [char; 19] = ['.', '!', '?', '*', '"', ')', '}', '`', ']', '$', '。', '！', '？', '”', '）', '】', '’', '」', '_'];
    let characters: Vec<char> = text.chars().collect();
    for index in (0..characters.len()).rev() {
        if PUNCTUATION.contains(&characters[index]) {
            let last = if index > 0 && characters[index - 1].is_whitespace() { index - 1 } else { index };
            return characters[..=last].iter().collect::<String>().trim_end().to_string();
        }
    }
    text.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stops() -> StoppingStrings {
        StoppingStrings::new(["<END>", "STOP"])
    }

    #[test]
    fn stopping_strings_cut_at_the_first_occurrence_and_hide_a_trailing_fragment() {
        let stops = stops();
        assert_eq!(stops.cut("a<END>b"), "a");
        assert_eq!(stops.cut("x STOPy"), "x ");
        assert_eq!(stops.cut("nothing here"), "nothing here");
        assert!(stops.complete("a<END>b"));
        assert!(!stops.complete("a<EN"));
        assert_eq!(strip_trailing_partial("a<EN", &stops), "a");
        assert_eq!(strip_trailing_partial("a<END>", &stops), "a");
        assert_eq!(strip_trailing_partial("a ST", &stops), "a ");
        assert_eq!(strip_trailing_partial("a.", &stops), "a.");
        assert_eq!(StoppingStrings::new(["", "x"]).strings.len(), 1);
        assert!(StoppingStrings::default().is_empty());
    }

    #[test]
    fn the_reply_is_cleaned_by_the_switches_that_are_on() {
        let cleanup = ReplyCleanup {
            collapse_newlines: true,
            allow_user_name: false,
            allow_character_name: false,
            trim_sentences: true,
            trim_spaces: true,
            user_name: "Bob".to_string(),
            character_name: "Alice".to_string(),
        };
        assert_eq!(cleanup.clean("Alice: Hello there.  And a half", false), "Hello there.");
        assert_eq!(cleanup.clean("Hi.\n\n\nBye!\n   \nnext", false), "Hi.\nBye!");
        assert_eq!(cleanup.clean("Bob: not this\nAlice: ok", false), "", "a reply that starts with the user's name is deleted");
        assert_eq!(cleanup.clean("Good.\nBob: trailing", false), "Good.");
        assert_eq!(cleanup.clean("Text<|endoftext|>rest", false), "Text");
        assert_eq!(cleanup.clean("  Bob: my line.  ", true), "Bob: my line.");
    }

    #[test]
    fn names_are_kept_when_their_display_is_allowed() {
        let cleanup = ReplyCleanup {
            allow_user_name: true,
            allow_character_name: true,
            user_name: "Bob".to_string(),
            character_name: "Alice".to_string(),
            ..Default::default()
        };
        assert_eq!(cleanup.clean("Alice: Hi.", false), "Alice: Hi.");
        assert_eq!(cleanup.clean("Hi.\nBob: you", false), "Hi.\nBob: you");
        assert_eq!(cleanup.clean("  spaced  ", false), "  spaced", "trailing spaces go per line even without trim_spaces");
    }

    #[test]
    fn the_helpers_follow_the_legacy_functions() {
        assert_eq!(collapse_newlines("a\n\n\nb"), "a\nb");
        assert_eq!(collapse_newlines("a\r\n\r\nb\n\rc"), "a\nb\nc");
        assert_eq!(trim_trailing_spaces_per_line("a  \nb\t \nc  "), "a\nb\nc");
        assert_eq!(trim_trailing_spaces_per_line("a b"), "a b");
        assert_eq!(trim_trailing_spaces_per_line("a \r\nb"), "a\r\nb");
        assert_eq!(trim_to_end_sentence("Well... maybe. Then som"), "Well... maybe.");
        assert_eq!(trim_to_end_sentence("No end here  "), "No end here");
        assert_eq!(trim_to_end_sentence("Quote\" trailing"), "Quote\"");
        assert_eq!(trim_to_end_sentence("你好。再见"), "你好。");
        assert_eq!(trim_to_end_sentence("Stop . here"), "Stop", "a punctuation mark after a space ends the sentence before the space");
    }
}
