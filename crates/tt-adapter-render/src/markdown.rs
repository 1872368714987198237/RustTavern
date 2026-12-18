//! Markdown through comrak, with the conventions the legacy converter had.

use comrak::{Arena, ComrakOptions, format_html, parse_document};

/// Renders Markdown to HTML. Raw HTML in the source passes through; the
/// sanitiser runs afterwards. Empty only if formatting itself fails, which
/// writing into a string does not do.
pub fn to_html(markdown: &str) -> String {
    let arena = Arena::new();
    let mut options = ComrakOptions::default();
    // Tables, strikethrough and bare links, as the legacy converter had them.
    options.extension.table = true;
    options.extension.strikethrough = true;
    options.extension.autolink = true;
    // A newline ends the line (`simpleLineBreaks`); a fenced block's language
    // goes on the `<pre>` as `lang`, which is where the code-block marker
    // reads it; raw HTML is left for the sanitiser.
    options.render.hardbreaks = true;
    options.render.github_pre_lang = true;
    options.render.unsafe_ = true;

    let root = parse_document(&arena, markdown, &options);
    // comrak writes bytes; the output is HTML, which is UTF-8 by construction.
    let mut html = Vec::with_capacity(markdown.len() * 2);
    if format_html(root, &options, &mut html).is_err() {
        return String::new();
    }
    String::from_utf8(html).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_legacy_options_are_in_effect() {
        let html = to_html("a\nb");
        assert!(html.contains("<br />"), "{html}");

        let html = to_html("| a | b |\n| - | - |\n| 1 | 2 |");
        assert!(html.contains("<table>") && html.contains("<th>a</th>") && html.contains("<td>2</td>"), "{html}");

        assert!(to_html("gone ~~word~~ here").contains("<del>word</del>"));

        let html = to_html("see https://example.com now");
        assert!(html.contains("<a href=\"https://example.com\""), "{html}");
    }

    #[test]
    fn fenced_blocks_name_their_language_on_the_pre() {
        let html = to_html("```html\n<b>x</b>\n```");
        assert!(html.contains("<pre lang=\"html\"><code>&lt;b&gt;x&lt;/b&gt;"), "{html}");
        assert!(html.contains("</code></pre>"), "{html}");
        let html = to_html("```\nplain\n```");
        assert!(html.contains("<pre><code>plain"), "{html}");
    }

    #[test]
    fn raw_html_passes_through_for_the_sanitiser() {
        assert!(to_html("<div class=\"x\">hi</div>").contains("<div class=\"x\">hi</div>"));
    }
}
