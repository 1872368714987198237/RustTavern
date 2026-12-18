//! Quoted speech gets a `<q>` element around it, so the page can style what a
//! character says apart from narration — a SillyTavern convention cards rely
//! on.
//!
//! Unlike the legacy regex, this skips raw HTML tags (quotes inside
//! attributes are not speech) as well as code spans, fenced code blocks and
//! `<style>` blocks.

/// The quote pairs that count as speech: opener, closer.
const PAIRS: [(char, char); 6] = [
    ('"', '"'),
    ('\u{201c}', '\u{201d}'), // “ ”
    ('\u{ab}', '\u{bb}'), // « »
    ('\u{300c}', '\u{300d}'), // 「 」
    ('\u{300e}', '\u{300f}'), // 『 』
    ('\u{ff02}', '\u{ff02}'), // ＂ ＂
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Text,
    /// Inside `` `…` ``; holds the length of the opening backtick run.
    Code(usize),
    /// Inside a raw HTML tag.
    Tag,
    /// Inside a `<style>` block.
    Style,
}

pub fn style_quotes(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    let mut mode = Mode::Text;
    let mut in_fence = false;

    while index < chars.len() {
        let ch = chars[index];

        match mode {
            Mode::Tag => {
                out.push(ch);
                if ch == '>' {
                    mode = Mode::Text;
                }
                index += 1;
                continue;
            }
            Mode::Style => {
                if starts_with_insensitive(&chars, index, "</style") {
                    // Copied as written, so the letter case of the tag survives.
                    for &copied in &chars[index..index + "</style".len()] {
                        out.push(copied);
                    }
                    index += "</style".len();
                    mode = Mode::Text;
                    continue;
                }
                out.push(ch);
                index += 1;
                continue;
            }
            Mode::Code(length) => {
                out.push(ch);
                if ch == '`' {
                    let run = backtick_run(&chars, index);
                    if run == length {
                        out.push_str(&"`".repeat(run - 1));
                        index += run;
                        mode = Mode::Text;
                        continue;
                    }
                    out.push_str(&"`".repeat(run - 1));
                    index += run;
                    continue;
                }
                index += 1;
                continue;
            }
            Mode::Text => {}
        }

        // Fenced code blocks toggle on a line that starts with ``` or ~~~.
        if at_line_start(&chars, index) && (ch == '`' || ch == '~') {
            let run = fence_run(&chars, index, ch);
            if run >= 3 {
                out.push_str(&ch.to_string().repeat(run));
                index += run;
                in_fence = !in_fence;
                continue;
            }
        }
        if in_fence {
            out.push(ch);
            index += 1;
            continue;
        }
        if ch == '`' {
            let run = backtick_run(&chars, index);
            // Only a run with a partner opens a code span.
            if find_closing_run(&chars, index + run, run).is_some() {
                out.push_str(&"`".repeat(run));
                index += run;
                mode = Mode::Code(run);
                continue;
            }
            out.push_str(&"`".repeat(run));
            index += run;
            continue;
        }
        if ch == '<' {
            if starts_with_insensitive(&chars, index, "<style") {
                for &copied in &chars[index..index + "<style".len()] {
                    out.push(copied);
                }
                index += "<style".len();
                mode = Mode::Style;
                continue;
            }
            mode = Mode::Tag;
            out.push(ch);
            index += 1;
            continue;
        }

        match pair_for(ch) {
            Some((_, closer)) => {
                match find_closer(&chars, index + 1, closer) {
                    Some(end) => {
                        out.push_str("<q>");
                        for &copied in &chars[index..=end] {
                            out.push(copied);
                        }
                        out.push_str("</q>");
                        index = end + 1;
                        continue;
                    }
                    None => out.push(ch),
                }
            }
            None => out.push(ch),
        }
        index += 1;
    }

    out
}

fn pair_for(ch: char) -> Option<(char, char)> {
    PAIRS.iter().copied().find(|(opener, _)| *opener == ch)
}

/// The next `closer` on the same line, as in the legacy regex (`.` stopped at newlines).
fn find_closer(chars: &[char], from: usize, closer: char) -> Option<usize> {
    (from..chars.len()).find(|&index| chars[index] == closer).filter(|&index| !chars[from..index].contains(&'\n'))
}

fn backtick_run(chars: &[char], at: usize) -> usize {
    chars[at..].iter().take_while(|&&ch| ch == '`').count()
}

fn fence_run(chars: &[char], at: usize, fence: char) -> usize {
    chars[at..].iter().take_while(|&&ch| ch == fence).count()
}

/// Index of the next backtick run of exactly `length`, if any.
fn find_closing_run(chars: &[char], from: usize, length: usize) -> Option<usize> {
    let mut index = from;
    while index < chars.len() {
        if chars[index] == '`' {
            let run = backtick_run(chars, index);
            if run == length {
                return Some(index);
            }
            index += run;
        } else {
            index += 1;
        }
    }
    None
}

fn at_line_start(chars: &[char], at: usize) -> bool {
    let mut index = at;
    while index > 0 {
        index -= 1;
        match chars[index] {
            ' ' | '\t' => {}
            '\n' | '\r' => return true,
            _ => return false,
        }
    }
    true
}

fn starts_with_insensitive(chars: &[char], at: usize, needle: &str) -> bool {
    let needle: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    chars[at..]
        .iter()
        .flat_map(|ch| ch.to_lowercase())
        .take(needle.len())
        .eq(needle.iter().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_quote_pair_is_wrapped() {
        assert_eq!(style_quotes("a \"b\" c"), "a <q>\"b\"</q> c");
        assert_eq!(style_quotes("“b”"), "<q>“b”</q>");
        assert_eq!(style_quotes("«b»"), "<q>«b»</q>");
        assert_eq!(style_quotes("「b」"), "<q>「b」</q>");
        assert_eq!(style_quotes("『b』"), "<q>『b』</q>");
        assert_eq!(style_quotes("＂b＂"), "<q>＂b＂</q>");
    }

    #[test]
    fn an_unterminated_quote_stays() {
        assert_eq!(style_quotes("a \"b"), "a \"b");
        assert_eq!(style_quotes("a \"b\nc\" d"), "a \"b\nc\" d", "quotes do not reach across lines");
    }

    #[test]
    fn code_spans_fences_tags_and_styles_are_skipped() {
        assert_eq!(style_quotes("`\"a\"` \"b\""), "`\"a\"` <q>\"b\"</q>");
        assert_eq!(style_quotes("`` `x` `` \"b\""), "`` `x` `` <q>\"b\"</q>");
        assert_eq!(style_quotes("```\n\"a\"\n```\n\"b\""), "```\n\"a\"\n```\n<q>\"b\"</q>");
        assert_eq!(style_quotes("<img src=\"a.png\"> \"b\""), "<img src=\"a.png\"> <q>\"b\"</q>");
        assert_eq!(style_quotes("<STYLE>a\"b\"</STYLE> \"c\""), "<STYLE>a\"b\"</STYLE> <q>\"c\"</q>");
    }

    #[test]
    fn a_lone_backtick_is_just_a_character() {
        assert_eq!(style_quotes("it`s \"fine\""), "it`s <q>\"fine\"</q>");
    }
}
