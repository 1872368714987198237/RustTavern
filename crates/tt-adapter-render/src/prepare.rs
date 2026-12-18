//! Tidying the text before Markdown.

/// Applies the pre-Markdown tweaks: scene breaks, LaTeX delimiters, quoted
/// speech (see the module table in the crate root).
pub fn prepare(markdown: &str) -> String {
    let with_breaks = keep_scene_breaks(markdown);
    let with_math = with_breaks
        .replace("\\begin{align*}", "$$")
        .replace("\\end{align*}", "$$");
    super::quotes::style_quotes(&with_math)
}

/// CommonMark reads a `---` under a paragraph as a heading underline. The
/// legacy renderer made it a horizontal rule, and role-play uses it to mark a
/// scene break, so a blank line is put between the two.
fn keep_scene_breaks(markdown: &str) -> String {
    let lines: Vec<&str> = markdown.split('\n').collect();
    let mut out = String::with_capacity(markdown.len() + 16);
    for (index, line) in lines.iter().enumerate() {
        if index > 0 && is_scene_break(line) && !lines[index - 1].trim().is_empty() && !out.ends_with("\n\n") {
            // Every line but the last is written with its `\n`; one more makes the gap.
            out.push('\n');
        }
        out.push_str(line);
        if index + 1 < lines.len() {
            out.push('\n');
        }
    }
    out
}

/// `---`, `***` or `___`, three or more, with optional spaces, indented at
/// most three spaces — and not a table separator (those contain `|`).
fn is_scene_break(line: &str) -> bool {
    let indent = line.len() - line.trim_start().len();
    if indent > 3 {
        return false;
    }
    let trimmed = line.trim_start();
    let mark = match trimmed.as_bytes().first() {
        Some(b'-') => '-',
        Some(b'*') => '*',
        Some(b'_') => '_',
        _ => return false,
    };
    let mut count = 0;
    for ch in trimmed.chars() {
        match ch {
            same if same == mark => count += 1,
            ' ' | '\t' | '\r' => {}
            _ => return false,
        }
    }
    count >= 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_break_under_text_gets_a_blank_line_before_it() {
        assert_eq!(keep_scene_breaks("The end.\n---\nLater"), "The end.\n\n---\nLater");
        assert_eq!(keep_scene_breaks("a\n\n***\nb"), "a\n\n***\nb", "already separated");
        assert_eq!(keep_scene_breaks("a\n * * * \nb"), "a\n\n * * * \nb");
    }

    #[test]
    fn other_dashes_are_left_alone() {
        assert_eq!(keep_scene_breaks("a\n--\nb"), "a\n--\nb", "two is not a break");
        assert_eq!(keep_scene_breaks("a\n---\n| b |"), "a\n\n---\n| b |", "a break before a table is still a break");
        assert_eq!(keep_scene_breaks("a\n    ---\nb"), "a\n    ---\nb", "four spaces of indent is code");
    }

    #[test]
    fn scene_break_detection() {
        assert!(is_scene_break("---"));
        assert!(is_scene_break(" *** "));
        assert!(is_scene_break("___"));
        assert!(is_scene_break(" - - - "));
        assert!(!is_scene_break("--"));
        assert!(!is_scene_break("---x"));
        assert!(!is_scene_break("    ---"));
        assert!(!is_scene_break("- * _"));
    }

    #[test]
    fn latex_align_becomes_a_math_fence() {
        assert_eq!(prepare("x \\begin{align*} y \\end{align*} z"), "x $$ y $$ z");
    }
}
