//! Keyword / string / comment / number colouring for code blocks: a small
//! line-wise scanner, enough to make Rust, TS / JS, Python, JSON and shell
//! readable. It is not a parser: it never fails and always tiles the whole
//! text with adjacent spans on character boundaries.

use gpui_kit::{Font, FontStyle, FontWeight, Hsla, StyledText, TextRun};

use crate::theme::Palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    Plain,
    Keyword,
    String,
    Comment,
    Number,
}

/// The languages this knows, by the fence's info string.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    Rust,
    TsJs,
    Python,
    Json,
    Shell,
}

impl Lang {
    /// `rust`, `ts`, `js`, `py`, `json`, `bash` and their usual aliases.
    pub fn parse(fence: &str) -> Option<Self> {
        let name = fence
            .split(|c: char| c.is_whitespace() || c == ':' || c == '=' || c == '{')
            .next()?
            .to_ascii_lowercase();
        Some(match name.as_str() {
            "rs" | "rust" => Self::Rust,
            "ts" | "tsx" | "javascript" | "js" | "jsx" | "typescript" | "mjs" | "cjs" => Self::TsJs,
            "py" | "python" | "python3" => Self::Python,
            "json" | "jsonc" | "json5" => Self::Json,
            "bash" | "sh" | "shell" | "zsh" | "console" => Self::Shell,
            _ => return None,
        })
    }

    /// `#` starts a comment here.
    fn hash_comments(self) -> bool {
        matches!(self, Self::Python | Self::Shell)
    }

    /// `/* … */` is a comment here.
    fn block_comments(self) -> bool {
        matches!(self, Self::Rust | Self::TsJs | Self::Json)
    }

    fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Rust => &[
                "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
                "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match",
                "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct",
                "super", "trait", "true", "type", "unsafe", "use", "where", "while",
            ],
            Self::TsJs => &[
                "async",
                "await",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "debugger",
                "default",
                "delete",
                "do",
                "else",
                "export",
                "extends",
                "false",
                "finally",
                "for",
                "from",
                "function",
                "if",
                "import",
                "in",
                "instanceof",
                "interface",
                "let",
                "new",
                "null",
                "of",
                "return",
                "static",
                "super",
                "switch",
                "this",
                "throw",
                "true",
                "try",
                "type",
                "typeof",
                "undefined",
                "var",
                "void",
                "while",
                "yield",
            ],
            Self::Python => &[
                "and", "as", "assert", "async", "await", "break", "class", "continue", "def",
                "del", "elif", "else", "except", "False", "finally", "for", "from", "global", "if",
                "import", "in", "is", "lambda", "None", "nonlocal", "not", "or", "pass", "raise",
                "return", "True", "try", "while", "with", "yield",
            ],
            Self::Json => &["false", "null", "true"],
            Self::Shell => &[
                "case", "do", "done", "elif", "else", "esac", "fi", "for", "function", "if", "in",
                "then", "until", "while",
            ],
        }
    }
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// A comment opening at `start`: to the end of the line, or to `*/`.
fn comment(lang: Lang, line: &str, start: usize) -> Option<usize> {
    let bytes = line.as_bytes();
    let rest = &bytes[start..];
    if rest.starts_with(b"//") && !lang.hash_comments() {
        return Some(bytes.len());
    }
    if lang.block_comments() && rest.starts_with(b"/*") {
        return Some(
            line[start + 2..]
                .find("*/")
                .map_or(bytes.len(), |at| start + 2 + at + 2),
        );
    }
    // `$#` and `${#x}` are shell parameters, not comments.
    let parameter = start > 0 && matches!(bytes[start - 1], b'$' | b'{');
    (bytes[start] == b'#' && lang.hash_comments() && !parameter).then_some(bytes.len())
}

/// Where the quote opened at `start` closes; `\` escapes the next byte
/// (outside a shell `'…'`), Python `'''…'''` is one string.
fn string_end(lang: Lang, line: &str, start: usize) -> usize {
    let bytes = line.as_bytes();
    let quote = bytes[start];
    let triple = lang == Lang::Python && bytes[start..].starts_with(&[quote; 3]);
    let escaped = !(lang == Lang::Shell && quote == b'\'');
    let mut i = start + if triple { 3 } else { 1 };
    while i < bytes.len() {
        if bytes[i] == b'\\' && escaped {
            i += 2;
        } else if !triple && bytes[i] == quote {
            return i + 1;
        } else if triple && bytes[i..].starts_with(&[quote; 3]) {
            return i + 3;
        } else {
            i += 1;
        }
    }
    bytes.len()
}

fn runs_to(bytes: &[u8], also: &[u8]) -> usize {
    bytes
        .iter()
        .position(|b| !is_word(*b) && !also.contains(b))
        .unwrap_or(bytes.len())
}

/// Emits the plain text held back since `*plain_from`.
fn flush(spans: &mut Vec<(usize, usize, Token)>, plain_from: &mut usize, to: usize) {
    if *plain_from < to {
        spans.push((*plain_from, to, Token::Plain));
    }
}

/// Splits one line (no `\n` inside) into token spans; offsets are bytes
/// into `line`. The spans tile it: concatenated they are the line again.
pub fn scan(lang: Lang, line: &str) -> Vec<(usize, usize, Token)> {
    let bytes = line.as_bytes();
    let keywords = lang.keywords();
    let mut spans = Vec::new();
    let mut plain_from = 0;
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        let after_word = i > 0 && is_word(bytes[i - 1]);
        let quoted = matches!(byte, b'"' | b'\'') || (byte == b'`' && lang == Lang::TsJs);
        // `(end, token)` of the token opening here, if any.
        let found = if let Some(end) = comment(lang, line, i) {
            Some((end, Token::Comment))
        } else if quoted {
            Some((string_end(lang, line, i), Token::String))
        } else if byte.is_ascii_digit() && !after_word {
            Some((i + runs_to(&bytes[i..], b"."), Token::Number))
        } else if is_word(byte) && !after_word {
            let end = i + runs_to(&bytes[i..], b"");
            let word = &line[i..end];
            let token = if keywords.contains(&word) {
                Token::Keyword
            } else {
                Token::Plain
            };
            Some((end, token))
        } else {
            None
        };
        match found {
            // A plain word needs no span of its own.
            Some((_, Token::Plain)) => {}
            Some((end, token)) => {
                flush(&mut spans, &mut plain_from, i);
                spans.push((i, end, token));
                plain_from = end;
                i = end;
                continue;
            }
            None => {}
        }
        i += 1;
    }
    flush(&mut spans, &mut plain_from, bytes.len());
    spans
}

/// The whole snippet as spans, line by line; the newlines are plain.
pub fn spans(lang: Lang, code: &str) -> Vec<(usize, usize, Token)> {
    let mut out = Vec::new();
    let mut offset = 0;
    for line in code.split_inclusive('\n') {
        let (body, newline) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        out.extend(
            scan(lang, body)
                .into_iter()
                .map(|(from, to, token)| (offset + from, offset + to, token)),
        );
        if !newline.is_empty() {
            out.push((offset + body.len(), offset + line.len(), Token::Plain));
        }
        offset += line.len();
    }
    out
}

pub fn color(token: Token, theme: &Palette) -> Hsla {
    match token {
        Token::Plain => theme.code_text,
        Token::Keyword => theme.keyword,
        Token::String => theme.string,
        Token::Comment => theme.comment,
        Token::Number => theme.number,
    }
}

fn mono_font(family: &str, italic: bool) -> Font {
    Font {
        family: family.to_string().into(),
        weight: FontWeight::NORMAL,
        style: if italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
        ..Default::default()
    }
}

/// Coloured runs for `code` in a known language.
pub fn text_runs(lang: Lang, code: &str, mono_family: &str, theme: &Palette) -> Vec<TextRun> {
    spans(lang, code)
        .into_iter()
        .map(|(from, to, token)| TextRun {
            len: to - from,
            font: mono_font(mono_family, token == Token::Comment),
            color: color(token, theme),
            background_color: None,
            underline: None,
            strikethrough: None,
        })
        .collect()
}

/// A syntax-coloured `StyledText` for a fence language this scanner knows;
/// `None` for an unknown language, so the caller keeps its plain text.
pub fn styled(
    fence: &str,
    code: &str,
    mono_family: &str,
    theme: &Palette,
) -> Option<StyledText> {
    let lang = Lang::parse(fence)?;
    Some(StyledText::new(code.to_string()).with_runs(text_runs(lang, code, mono_family, theme)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The coloured pieces of `code`, in order.
    fn coloured<'a>(fence: &str, code: &'a str) -> Vec<(&'a str, Token)> {
        let lang = Lang::parse(fence).expect("a known language");
        spans(lang, code)
            .into_iter()
            .map(|(from, to, token)| (&code[from..to], token))
            .collect()
    }

    #[test]
    fn rust_keywords_numbers_strings_and_both_comments() {
        assert_eq!(
            coloured(
                "rust",
                "let x = 0xFF; // hi\n/* block */ fn s() { \"a\\\"b\" }"
            ),
            vec![
                ("let", Token::Keyword),
                (" x = ", Token::Plain),
                ("0xFF", Token::Number),
                ("; ", Token::Plain),
                ("// hi", Token::Comment),
                ("\n", Token::Plain),
                ("/* block */", Token::Comment),
                (" ", Token::Plain),
                ("fn", Token::Keyword),
                (" s() { ", Token::Plain),
                ("\"a\\\"b\"", Token::String),
                (" }", Token::Plain),
            ]
        );
        // In Rust `#` is an attribute, and `test` is no keyword.
        assert_eq!(
            coloured("rust", "#[cfg(test)]\nfn inner()"),
            vec![
                ("#[cfg(test)]", Token::Plain),
                ("\n", Token::Plain),
                ("fn", Token::Keyword),
                (" inner()", Token::Plain),
            ]
        );
    }

    #[test]
    fn hashes_are_comments_only_in_python_and_shell() {
        assert_eq!(
            coloured("python", "def f(x):\n    return None  # note"),
            vec![
                ("def", Token::Keyword),
                (" f(x):", Token::Plain),
                ("\n", Token::Plain),
                ("    ", Token::Plain),
                ("return", Token::Keyword),
                (" ", Token::Plain),
                ("None", Token::Keyword),
                ("  ", Token::Plain),
                ("# note", Token::Comment),
            ]
        );
        assert_eq!(
            coloured("bash", "echo $# ${#x} $1 # yes"),
            vec![
                ("echo $# ${#x} $", Token::Plain),
                ("1", Token::Number),
                (" ", Token::Plain),
                ("# yes", Token::Comment),
            ]
        );
    }

    #[test]
    fn typescript_has_backticks_and_python_triple_quotes() {
        assert_eq!(
            coloured("ts", "const s = `a ${x} b`; // t\nif (q' it's) {}"),
            vec![
                ("const", Token::Keyword),
                (" s = ", Token::Plain),
                ("`a ${x} b`", Token::String),
                ("; ", Token::Plain),
                ("// t", Token::Comment),
                ("\n", Token::Plain),
                ("if", Token::Keyword),
                (" (q", Token::Plain),
                ("' it'", Token::String),
                ("s) {}", Token::Plain),
            ]
        );
        assert_eq!(
            coloured("py", "s = '''it's''' + \"q\\\"\""),
            vec![
                ("s = ", Token::Plain),
                ("'''it's'''", Token::String),
                (" + ", Token::Plain),
                ("\"q\\\"\"", Token::String),
            ]
        );
    }

    #[test]
    fn json_literals_keys_numbers_and_the_fence_aliases() {
        assert_eq!(
            coloured("JSON", "{\"k\": true, \"n\": [1.5e3]}"),
            vec![
                ("{", Token::Plain),
                ("\"k\"", Token::String),
                (": ", Token::Plain),
                ("true", Token::Keyword),
                (", ", Token::Plain),
                ("\"n\"", Token::String),
                (": [", Token::Plain),
                ("1.5e3", Token::Number),
                ("]}", Token::Plain),
            ]
        );
        for (fence, lang) in [
            ("rs", Lang::Rust),
            ("rust", Lang::Rust),
            ("tsx", Lang::TsJs),
            ("javascript", Lang::TsJs),
            ("py", Lang::Python),
            ("jsonc", Lang::Json),
            ("zsh", Lang::Shell),
            ("sh", Lang::Shell),
            ("python title=x.py", Lang::Python),
        ] {
            assert_eq!(Lang::parse(fence), Some(lang), "{fence}");
        }
        assert_eq!(Lang::parse("toml"), None);
        assert_eq!(Lang::parse(""), None);
    }

    #[test]
    fn spans_tile_the_text_on_character_boundaries_even_with_cjk() {
        let code = "// 注释\nlet 中 = \"文\"x; 🎲1\n";
        let all = spans(Lang::Rust, code);
        let mut rebuilt = String::new();
        let mut end = 0;
        for (from, to, _) in &all {
            assert_eq!(*from, end, "spans must be adjacent");
            assert!(code.is_char_boundary(*from) && code.is_char_boundary(*to));
            rebuilt.push_str(&code[*from..*to]);
            end = *to;
        }
        assert_eq!(rebuilt, code);
        assert_eq!(
            coloured("rust", "🎲1"),
            [("🎲", Token::Plain), ("1", Token::Number)]
        );
        // A digit after a word is part of it; a word after a digit is not.
        assert_eq!(
            coloured("rust", "x1 1x"),
            [("x1 ", Token::Plain), ("1x", Token::Number)]
        );
        assert!(coloured("rust", "").is_empty());
        let theme = crate::theme::palette();
        assert!(styled("toml", "a", "monospace", theme).is_none());
        let styled = styled("rust", "fn x", "monospace", theme).unwrap();
        assert_eq!(text_runs(Lang::Rust, "fn x", "monospace", theme)[0].color, theme.keyword);
        let _ = styled;
    }
}
