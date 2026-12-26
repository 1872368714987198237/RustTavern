//! The STscript parser: how a command line is split.
//!
//! A port of the legacy `SlashCommandParser.js` as far as the first command
//! batch needs it: commands (`/name`), named arguments (`key=value`), the
//! unnamed argument (taken whole, or split on whitespace), quoted values,
//! list values (`[a, b]`), closures (`{: … :}`), pipes (`|`, and `||` for
//! "no pipe"), comments (`//`, `/#`, `/* … *|`), `/break`, and the backslash
//! escape of the default (non-strict) mode. Not ported: `/parser-flag`,
//! `/breakpoint`, the `/:` run shorthand, closure parameters (only `/run`
//! passes them) and the autocomplete index.
//!
//! Positions are char offsets into the text.

use std::fmt;

use serde::Serialize;
use ts_rs::TS;

/// What an argument holds: text, or a closure that runs where it is used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Argument {
    Text { text: String },
    Closure { closure: Box<Closure> },
}

impl Argument {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }

    /// The text, or the closure's raw text.
    pub fn as_text(&self) -> &str {
        match self {
            Self::Text { text } => text,
            Self::Closure { closure } => &closure.raw_text,
        }
    }

    pub fn is_closure(&self) -> bool {
        matches!(self, Self::Closure { .. })
    }
}

/// A `key=value` in a command.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct Assignment {
    pub name: String,
    pub value: Argument,
    pub start: usize,
    pub end: usize,
}

/// One `/command` with its arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct Executor {
    pub name: String,
    pub start: usize,
    pub end: usize,
    pub named: Vec<Assignment>,
    pub unnamed: Vec<Argument>,
    /// Whether the previous command's pipe becomes this command's unnamed
    /// argument when it has none; `false` after `||`.
    pub inject_pipe: bool,
}

/// A whole script, or a `{: … :}` inside one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
pub struct Closure {
    pub start: usize,
    pub end: usize,
    /// The text between the braces, as written.
    pub raw_text: String,
    /// Written with a trailing `()`: runs at parse... where it is assigned.
    pub execute_now: bool,
    pub executors: Vec<Executor>,
}

/// What the parser needs to know about a command to split its arguments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CommandShape {
    /// The unnamed argument is split on whitespace into a list of values.
    pub split_unnamed: bool,
    /// With `split_unnamed`: after this many values, the rest is one value.
    pub split_count: Option<usize>,
    /// Quotes around the unnamed argument stay in the text.
    pub raw_quotes: bool,
}

impl CommandShape {
    /// The default shape, usable in `const` command tables.
    pub const fn empty() -> Self {
        Self {
            split_unnamed: false,
            split_count: None,
            raw_quotes: false,
        }
    }
}

/// A script that could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: String,
    /// Char offset the error is at.
    pub position: usize,
    /// 0-based, like the legacy error.
    pub line: usize,
    pub column: usize,
}

impl ParseError {
    fn at(message: impl Into<String>, text: &[char], position: usize) -> Self {
        let position = position.min(text.len());
        let line = text[..position].iter().filter(|&&c| c == '\n').count();
        let column = text[..position].iter().rposition(|&c| c == '\n').map_or(position, |at| position - at - 1);
        Self { message: message.into(), position, line, column }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} (line {}, column {})", self.message, self.line + 1, self.column + 1)
    }
}

/// Parses a script. `lookup` says whether a command exists and how its
/// arguments are split; `None` is an unknown command.
pub fn parse(text: &str, lookup: &dyn Fn(&str) -> Option<CommandShape>) -> Result<Closure, ParseError> {
    let chars: Vec<char> = text.chars().collect();
    let mut scanner = Scanner { text: &chars, index: 0, jumped_escape: false, in_root: true, lookup };
    scanner.parse_closure(true)
}

/// The legacy scanner: a cursor over the text with the escape rule — a
/// backslash before a symbol makes the symbol plain text.
struct Scanner<'a> {
    text: &'a [char],
    index: usize,
    /// The cursor just stepped over a backslash to reach the symbol it escapes.
    jumped_escape: bool,
    in_root: bool,
    lookup: &'a dyn Fn(&str) -> Option<CommandShape>,
}

fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// JavaScript's `\w`: ASCII letters, digits and the underscore.
fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn starts_with(chars: &[char], seq: &str) -> bool {
    seq.chars().enumerate().all(|(offset, c)| chars.get(offset) == Some(&c))
}

impl<'a> Scanner<'a> {
    fn current(&self) -> Option<char> {
        self.text.get(self.index).copied()
    }

    /// The legacy `endOfText`: the end, or nothing but whitespace left.
    fn end_of_text(&self) -> bool {
        match self.current() {
            None => true,
            Some(c) => c.is_whitespace() && self.text[self.index + 1..].iter().all(|c| c.is_whitespace()),
        }
    }

    fn take(&mut self) -> char {
        let c = self.current().unwrap_or('\0');
        self.index += 1;
        self.jumped_escape = false;
        c
    }

    fn take_n(&mut self, count: usize) {
        for _ in 0..count {
            self.take();
        }
    }

    fn discard_whitespace(&mut self) {
        while self.current().is_some_and(is_space) {
            self.take();
        }
    }

    /// The legacy `testSymbol` in its default mode: is the symbol here? A
    /// backslash right before it escapes it — the cursor steps over the
    /// backslash and the answer is "no", so the caller takes the symbol as
    /// text.
    fn test_symbol_when(&mut self, matches: impl FnOnce(&[char]) -> bool) -> bool {
        let escape_offset = -i64::from(self.jumped_escape);
        let base = self.index as i64 + escape_offset;
        let escaped = base >= 0 && self.text.get(base as usize) == Some(&'\\');
        let probe = base + i64::from(escaped);
        let found = probe >= 0 && self.text.get(probe as usize..).is_some_and(matches);
        if !found {
            return false;
        }
        if !escaped {
            return true;
        }
        if !self.jumped_escape {
            self.index += 1;
            self.jumped_escape = true;
        }
        false
    }

    fn test_symbol(&mut self, seq: &str) -> bool {
        self.test_symbol_when(|rest| starts_with(rest, seq))
    }

    fn test_whitespace(&mut self) -> bool {
        self.test_symbol_when(|rest| rest.first().is_some_and(|c| c.is_whitespace()))
    }

    /// Whether an unclosed `{{` lies before the cursor: a `|` in there is text.
    fn inside_macro_braces(&self) -> bool {
        let mut depth = 0usize;
        let mut i = 0;
        while i < self.index {
            if self.text[i] == '{' && self.text.get(i + 1) == Some(&'{') {
                depth += 1;
                i += 1;
            } else if self.text[i] == '}' && self.text.get(i + 1) == Some(&'}') {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            i += 1;
        }
        depth > 0
    }

    fn test_closure(&mut self) -> bool {
        self.test_symbol("{:")
    }

    fn test_closure_end(&mut self) -> Result<bool, ParseError> {
        if self.in_root {
            return Ok(self.index >= self.text.len());
        }
        if self.index >= self.text.len() {
            return Err(ParseError::at(format!("Unclosed closure at position {}", self.index), self.text, self.index));
        }
        Ok(self.test_symbol(":}"))
    }

    fn test_command_end(&mut self) -> Result<bool, ParseError> {
        if self.test_closure_end()? {
            return Ok(true);
        }
        Ok(self.test_symbol("|") && !self.inside_macro_braces())
    }

    fn test_named_argument(&self) -> bool {
        let mut i = self.index;
        while let Some(c) = self.text.get(i)
            && is_word(*c)
        {
            i += 1;
        }
        i > self.index && self.text.get(i) == Some(&'=')
    }

    fn test_quoted_value(&mut self) -> bool {
        self.test_symbol("\"")
    }

    fn test_list_value(&mut self) -> bool {
        self.test_symbol("[")
    }

    fn test_value(&mut self) -> bool {
        !self.test_whitespace()
    }

    fn test_value_end(&mut self) -> Result<bool, ParseError> {
        if self.test_whitespace() {
            return Ok(true);
        }
        self.test_command_end()
    }

    /// The first char of a value when the cursor already stepped over the
    /// backslash escaping it.
    fn start_value(&mut self) -> String {
        if self.jumped_escape {
            self.take().to_string()
        } else {
            String::new()
        }
    }

    fn parse_closure(&mut self, is_root: bool) -> Result<Closure, ParseError> {
        let start = if is_root { 0 } else { self.index };
        if !is_root {
            self.take_n(2);
        }
        let text_start = self.index;
        let outer_root = self.in_root;
        self.in_root = is_root;
        let mut closure = Closure { start, end: start, raw_text: String::new(), execute_now: false, executors: Vec::new() };
        let mut inject_pipe = true;

        self.discard_whitespace();
        // Closure parameters (`{: x=1 :}`) are read past; only `/run` passes them.
        while self.test_named_argument() {
            self.parse_named_argument()?;
            self.discard_whitespace();
        }

        while !self.test_closure_end()? {
            if self.test_symbol("/*") {
                self.parse_block_comment()?;
            } else if self.test_symbol("//") || self.test_symbol("/#") {
                self.parse_comment()?;
            } else if self.test_break() {
                let mut brk = self.parse_break()?;
                brk.inject_pipe = inject_pipe;
                closure.executors.push(brk);
                inject_pipe = true;
            } else if self.test_symbol("/") {
                let mut command = self.parse_command()?;
                command.inject_pipe = inject_pipe;
                closure.executors.push(command);
                inject_pipe = true;
            } else {
                while !self.test_command_end()? {
                    self.take();
                }
            }
            self.discard_whitespace();
            // The first pipe ends the command; a second one means "no pipe for the next".
            if self.test_symbol("|") {
                self.take();
                if self.test_symbol("|") {
                    inject_pipe = false;
                    self.take();
                }
            }
            self.discard_whitespace();
        }

        closure.raw_text = self.text[text_start..self.index].iter().collect();
        if !is_root {
            self.take_n(2);
        }
        if self.test_symbol("()") {
            self.take_n(2);
            closure.execute_now = true;
        }
        closure.end = self.index;
        self.in_root = outer_root;
        Ok(closure)
    }

    fn parse_block_comment(&mut self) -> Result<(), ParseError> {
        self.take();
        self.take();
        loop {
            if self.end_of_text() {
                return Err(ParseError::at(format!("Unclosed block comment at position {}", self.index), self.text, self.index));
            }
            if self.test_symbol("*|") {
                break;
            }
            if self.test_symbol("/*") {
                self.parse_block_comment()?;
                continue;
            }
            self.take();
        }
        self.take_n(2);
        Ok(())
    }

    fn parse_comment(&mut self) -> Result<(), ParseError> {
        self.take_n(2);
        loop {
            if self.end_of_text() {
                return Err(ParseError::at(format!("Unclosed comment at position {}", self.index), self.text, self.index));
            }
            if self.test_symbol("|") {
                break;
            }
            self.take();
        }
        Ok(())
    }

    fn test_break(&mut self) -> bool {
        self.test_symbol_when(|rest| {
            starts_with(rest, "/break") && rest.get(6).is_none_or(|c| c.is_whitespace() || *c == '|')
        })
    }

    fn parse_break(&mut self) -> Result<Executor, ParseError> {
        let start = self.index + 1;
        self.take_n(6);
        self.discard_whitespace();
        let unnamed = if self.test_command_end()? { Vec::new() } else { self.parse_unnamed(false, None, false)? };
        Ok(Executor { name: "break".to_string(), start, end: self.index, named: Vec::new(), unnamed, inject_pipe: true })
    }

    fn parse_command(&mut self) -> Result<Executor, ParseError> {
        let start = self.index + 1;
        self.take();
        let mut name = String::new();
        while !self.current().is_some_and(is_space) && !self.test_command_end()? {
            name.push(self.take());
        }
        self.discard_whitespace();
        let Some(shape) = (self.lookup)(&name) else {
            return Err(ParseError::at(
                format!("Unknown command at position {}: \"/{name}\"", self.index - name.chars().count()),
                self.text,
                self.index - name.chars().count(),
            ));
        };

        let mut named = Vec::new();
        while self.test_named_argument() {
            named.push(self.parse_named_argument()?);
            self.discard_whitespace();
        }
        let unnamed = if self.test_command_end()? { Vec::new() } else { self.parse_unnamed(shape.split_unnamed, shape.split_count, shape.raw_quotes)? };
        if !self.test_command_end()? {
            return Err(ParseError::at(format!("Unexpected end of command at position {}: \"/{name}\"", self.index), self.text, self.index));
        }
        Ok(Executor { name, start, end: self.index, named, unnamed, inject_pipe: true })
    }

    fn parse_named_argument(&mut self) -> Result<Assignment, ParseError> {
        let start = self.index;
        let mut key = String::new();
        while self.current().is_some_and(is_word) {
            key.push(self.take());
        }
        self.take();
        let value = if self.test_closure() {
            Argument::Closure { closure: Box::new(self.parse_closure(false)?) }
        } else if self.test_quoted_value() {
            Argument::text(self.parse_quoted_value()?)
        } else if self.test_list_value() {
            Argument::text(self.parse_list_value()?)
        } else if self.test_value() {
            Argument::text(self.parse_value()?)
        } else {
            Argument::text(String::new())
        };
        Ok(Assignment { name: key, value, start, end: self.index })
    }

    /// The unnamed argument. Whole (`split` off): one text, quotes around a
    /// leading quoted value taken off unless `raw_quotes`. Split: one value
    /// per token, quoted tokens whole.
    fn parse_unnamed(&mut self, split: bool, split_count: Option<usize>, raw_quotes: bool) -> Result<Vec<Argument>, ParseError> {
        let was_split = split;
        let mut split = split;
        let mut value = self.start_value();
        let mut is_list = split;
        let mut list: Vec<Argument> = Vec::new();
        let mut quoted: Vec<bool> = Vec::new();

        if !split && !raw_quotes && self.test_quoted_value() {
            list.push(Argument::text(self.parse_quoted_value()?));
            quoted.push(true);
            is_list = true;
        }

        while !self.test_command_end()? {
            if split
                && let Some(count) = split_count
                && list.len() >= count
            {
                // Enough values: the rest is one.
                split = false;
                if self.test_quoted_value() {
                    list.push(Argument::text(self.parse_quoted_value()?));
                    quoted.push(true);
                }
            }
            if self.test_closure() {
                is_list = true;
                if !value.is_empty() {
                    list.push(Argument::text(std::mem::take(&mut value)));
                    quoted.push(false);
                    if !split && self.test_quoted_value() {
                        list.push(Argument::text(self.parse_quoted_value()?));
                        quoted.push(true);
                    }
                }
                list.push(Argument::Closure { closure: Box::new(self.parse_closure(false)?) });
                if split {
                    self.discard_whitespace();
                }
            } else if split {
                if self.test_quoted_value() {
                    list.push(Argument::text(self.parse_quoted_value()?));
                    quoted.push(true);
                } else if self.test_list_value() {
                    list.push(Argument::text(self.parse_list_value()?));
                    quoted.push(false);
                } else if self.test_value() {
                    list.push(Argument::text(self.parse_value()?));
                    quoted.push(false);
                } else {
                    return Err(ParseError::at(format!("Unexpected end of unnamed argument at index {}.", self.index), self.text, self.index));
                }
                self.discard_whitespace();
            } else {
                value.push(self.take());
            }
        }
        if is_list && !value.is_empty() {
            list.push(Argument::text(std::mem::take(&mut value)));
            quoted.push(false);
        }

        if !is_list {
            return Ok(vec![Argument::text(value.trim())]);
        }

        // Trim the edges of the first and the last value, unless quoted, and drop them when empty.
        if let Some(Argument::Text { text }) = list.first_mut() {
            if !quoted.first().copied().unwrap_or(false) {
                *text = text.trim_start().to_string();
            }
            if text.is_empty() {
                list.remove(0);
                quoted.remove(0);
            }
        }
        if let Some(Argument::Text { text }) = list.last_mut() {
            if !quoted.last().copied().unwrap_or(false) {
                *text = text.trim_end().to_string();
            }
            if text.is_empty() {
                list.pop();
                quoted.pop();
            }
        }
        // More values than expected after quoting: the tail is one value again, quotes restored.
        if was_split
            && let Some(count) = split_count
            && count + 1 < list.len()
        {
            let tail: String = list[count..]
                .iter()
                .zip(&quoted[count..])
                .map(|(argument, was_quoted)| match argument {
                    Argument::Closure { .. } => argument.as_text().to_string(),
                    Argument::Text { text } if *was_quoted => format!("\"{text}\""),
                    Argument::Text { text } => text.clone(),
                })
                .collect();
            list.truncate(count);
            list.push(Argument::text(tail));
        }
        Ok(list)
    }

    fn parse_quoted_value(&mut self) -> Result<String, ParseError> {
        self.take();
        let mut value = String::new();
        loop {
            if self.end_of_text() || self.test_command_end()? {
                return Err(ParseError::at(format!("Unexpected end of quoted value at position {}", self.index), self.text, self.index));
            }
            if self.test_quoted_value() {
                break;
            }
            value.push(self.take());
        }
        self.take();
        Ok(value)
    }

    fn parse_list_value(&mut self) -> Result<String, ParseError> {
        let mut value = String::new();
        value.push(self.take());
        loop {
            if self.end_of_text() {
                return Err(ParseError::at(format!("Unexpected end of list value at position {}", self.index), self.text, self.index));
            }
            if self.test_list_value_end() {
                break;
            }
            value.push(self.take());
        }
        value.push(self.take());
        Ok(value)
    }

    fn test_list_value_end(&mut self) -> bool {
        self.test_symbol("]")
    }

    fn parse_value(&mut self) -> Result<String, ParseError> {
        let mut value = self.start_value();
        while !self.test_value_end()? {
            value.push(self.take());
        }
        Ok(value)
    }
}
