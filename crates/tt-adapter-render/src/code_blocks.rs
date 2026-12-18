//! Marks the fenced blocks that hold an HTML document, so the frontend can
//! offer to run them (a status bar, a small game) instead of showing source.
//!
//! The mark is `data-render="html"` on the `<pre>`. A block qualifies when its
//! language is `html`, or — when it has no language — when its content looks
//! like a document: `<html`, `<!doctype` or `<script`. That is the rule the
//! legacy frontend's code preview used.

/// Adds the mark to every qualifying block.
pub fn mark_html_blocks(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + 32);
    let mut rest = html;

    while let Some(start) = rest.find("<pre") {
        let (before, from) = rest.split_at(start);
        let after_name = &from["<pre".len()..];
        // `<pre` has to be the tag, not the start of another element's name.
        if !after_name.starts_with([' ', '>']) {
            out.push_str(before);
            out.push_str("<pre");
            rest = after_name;
            continue;
        }
        // An unterminated tag or block is left as it is, with everything after.
        let Some(tag_end) = from.find('>') else {
            break;
        };
        let Some(close) = from[tag_end + 1..].find("</pre>") else {
            break;
        };
        let block_end = tag_end + 1 + close + "</pre>".len();
        let block = &from[..block_end];

        out.push_str(before);
        out.push_str(&marked(&from[..=tag_end], block));
        rest = &from[block_end..];
    }

    out.push_str(rest);
    out
}

fn marked(tag: &str, block: &str) -> String {
    if !holds_html(tag, block) {
        return block.to_string();
    }
    let mut out = String::with_capacity(block.len() + 20);
    // The tag without its closing `>`, the attribute, then the rest.
    out.push_str(&tag[..tag.len() - 1]);
    out.push_str(" data-render=\"html\">");
    out.push_str(&block[tag.len()..]);
    out
}

fn holds_html<'a>(tag: &'a str, block: &'a str) -> bool {
    match attribute(tag, "lang").or_else(|| code_class_language(block)) {
        Some(language) => language.eq_ignore_ascii_case("html"),
        None => {
            // Code content is HTML-escaped at this point.
            let lower = block[tag.len()..].to_ascii_lowercase();
            lower.contains("&lt;html") || lower.contains("&lt;!doctype") || lower.contains("&lt;script")
        }
    }
}

/// `name="value"` inside one tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let value = &tag[start..];
    let end = value.find('"').unwrap_or(value.len());
    Some(&value[..end])
}

/// `class="language-x"` on the `<code>` of a block, for renderers that put
/// the language there.
fn code_class_language(block: &str) -> Option<&str> {
    let pre_end = block.find('>')? + 1;
    let code_end = pre_end + block[pre_end..].find('>')?;
    let code = &block[pre_end..=code_end];
    attribute(code, "class").and_then(|class| class.strip_prefix("language-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_html_block_by_language_is_marked_and_its_content_untouched() {
        let html = "<pre lang=\"html\"><code>&lt;p&gt;hi&lt;/p&gt;</code></pre>";
        assert_eq!(
            mark_html_blocks(html),
            "<pre lang=\"html\" data-render=\"html\"><code>&lt;p&gt;hi&lt;/p&gt;</code></pre>"
        );
        assert!(mark_html_blocks("<pre lang=\"HTML\"><code>x</code></pre>").contains("data-render=\"html\""), "any letter case");
    }

    #[test]
    fn a_block_by_code_class_counts_too() {
        let html = "<pre><code class=\"language-html\">x</code></pre>";
        assert!(mark_html_blocks(html).starts_with("<pre data-render=\"html\"><code class=\"language-html\">"));
    }

    #[test]
    fn an_untagged_block_is_judged_by_its_content() {
        assert!(mark_html_blocks("<pre><code>&lt;html&gt;&lt;body&gt;x&lt;/body&gt;&lt;/html&gt;</code></pre>").contains("data-render"));
        assert!(mark_html_blocks("<pre><code>&lt;!DOCTYPE html&gt;x</code></pre>").contains("data-render"));
        assert!(mark_html_blocks("<pre><code>&lt;script&gt;x&lt;/script&gt;</code></pre>").contains("data-render"));
        assert!(!mark_html_blocks("<pre><code>&lt;div&gt;just a fragment&lt;/div&gt;</code></pre>").contains("data-render"));
    }

    #[test]
    fn other_languages_and_other_elements_are_left_alone() {
        assert_eq!(mark_html_blocks("<pre lang=\"rust\"><code>fn</code></pre>"), "<pre lang=\"rust\"><code>fn</code></pre>");
        assert_eq!(mark_html_blocks("<prefix>x</prefix>"), "<prefix>x</prefix>");
        assert_eq!(mark_html_blocks("<pre><code>x</code></pre><pre lang=\"html\"><code>y</code></pre>"), "<pre><code>x</code></pre><pre lang=\"html\" data-render=\"html\"><code>y</code></pre>");
    }

    #[test]
    fn an_unterminated_block_is_passed_through() {
        assert_eq!(mark_html_blocks("<pre lang=\"html\"><code>x"), "<pre lang=\"html\"><code>x");
        assert_eq!(mark_html_blocks("<pre lang=\"html\""), "<pre lang=\"html\"");
    }
}
