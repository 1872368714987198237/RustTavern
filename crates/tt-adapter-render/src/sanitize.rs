//! The last line of defence before message HTML reaches a page.
//!
//! Everything the Markdown stage produced goes through ammonia: scripts,
//! event handlers and unknown elements disappear. What cards and status
//! blocks are written with stays — `style` attributes, inline SVG, media
//! tags — and `<style>` blocks are carried around the sanitiser intact
//! (ammonia would have to escape their content), the same trick the legacy
//! frontend played with its `custom-style` element.

use ammonia::Builder;

/// Elements beyond ammonia's HTML set that the legacy sanitiser allowed:
/// inline SVG, `picture` and its sources, audio and video.
const EXTRA_TAGS: &[&str] = &[
    "svg",
    "g",
    "defs",
    "symbol",
    "use",
    "path",
    "circle",
    "ellipse",
    "line",
    "polyline",
    "polygon",
    "rect",
    "text",
    "tspan",
    "linearGradient",
    "radialGradient",
    "stop",
    "clipPath",
    "mask",
    "pattern",
    "filter",
    "feGaussianBlur",
    "feOffset",
    "feBlend",
    "feColorMatrix",
    "feComposite",
    "feDropShadow",
    "feFlood",
    "feMerge",
    "feMergeNode",
    "picture",
    "source",
    "audio",
    "video",
    "track",
    // Placeholder that stands in for a `<style>` block while sanitising.
    "custom-style",
];

/// Attributes allowed on any element. The SVG ones appear twice — an HTML
/// parser may hand them over in either letter case — and pages accept both.
const GENERIC_ATTRIBUTES: &[&str] = &[
    "class",
    "style",
    "id",
    "align",
    "valign",
    "border",
    "cellpadding",
    "cellspacing",
    "colspan",
    "rowspan",
    "width",
    "height",
    "bgcolor",
    "color",
    "dir",
    "hidden",
    "role",
    "tabindex",
    "viewbox",
    "viewBox",
    "d",
    "fill",
    "fill-opacity",
    "fill-rule",
    "stroke",
    "stroke-width",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-dasharray",
    "stroke-opacity",
    "cx",
    "cy",
    "r",
    "rx",
    "ry",
    "x",
    "y",
    "x1",
    "x2",
    "y1",
    "y2",
    "points",
    "transform",
    "transform-origin",
    "opacity",
    "offset",
    "stop-color",
    "stop-opacity",
    "gradientunits",
    "gradientUnits",
    "gradienttransform",
    "gradientTransform",
    "preserveaspectratio",
    "preserveAspectRatio",
    "pathlength",
    "pathLength",
    "text-anchor",
    "dominant-baseline",
    "font-size",
    "font-family",
    "font-weight",
    "marker-start",
    "marker-mid",
    "marker-end",
    "xmlns",
];

/// Every `data-*` and `aria-*` attribute is kept; ammonia takes these as
/// prefixes, not as wildcards in the list above.
const ATTRIBUTE_PREFIXES: &[&str] = &["data-", "aria-"];

/// Attributes for elements whose own list misses what the legacy sanitiser kept.
const TAG_ATTRIBUTES: &[(&str, &[&str])] = &[
    ("a", &["target", "download"]),
    ("img", &["loading", "decoding"]),
    ("audio", &["src", "controls", "loop", "autoplay", "muted", "preload"]),
    (
        "video",
        &["src", "controls", "loop", "autoplay", "muted", "preload", "poster", "playsinline"],
    ),
    ("source", &["src", "type"]),
    ("track", &["src", "kind", "srclang", "label"]),
];

fn builder() -> Builder<'static> {
    let mut builder = Builder::default();
    builder.add_tags(EXTRA_TAGS.iter().copied());
    for (tag, attributes) in TAG_ATTRIBUTES.iter().copied() {
        builder.add_tag_attributes(tag, attributes.iter().copied());
    }
    builder.add_generic_attributes(GENERIC_ATTRIBUTES.iter().copied());
    for prefix in ATTRIBUTE_PREFIXES {
        builder.add_generic_attribute_prefix(prefix);
    }
    builder.link_rel(Some("noopener noreferrer"));
    builder.strip_comments(true);
    builder.id_prefix(None);
    builder
}

/// Sanitises one rendered message.
pub fn sanitize(html: &str) -> String {
    let (without_styles, styles) = lift_styles(html);
    let cleaned = builder()
        .clean(&without_styles)
        .to_string();
    restore_styles(&cleaned, &styles)
}

/// Replaces every `<style>…</style>` with a placeholder the sanitiser keeps.
fn lift_styles(html: &str) -> (String, Vec<String>) {
    let mut out = String::with_capacity(html.len());
    let mut styles = Vec::new();
    let mut rest = html;
    while let Some(start) = find_insensitive(rest, "<style") {
        let (before, from) = rest.split_at(start);
        let Some(open_end) = from.find('>') else {
            break;
        };
        let body_start = open_end + 1;
        let Some(body_len) = find_insensitive(&from[body_start..], "</style") else {
            break;
        };
        let after = &from[body_start + body_len..];
        // The closing `>` — and anything else in the closing tag.
        let close_len = after.find('>').map_or(0, |at| at + 1);

        out.push_str(before);
        out.push_str(&format!("<custom-style data-index=\"{}\"></custom-style>", styles.len()));
        styles.push(from[body_start..body_start + body_len].to_string());
        rest = &after[close_len..];
    }
    out.push_str(rest);
    (out, styles)
}

/// Puts the `<style>` blocks back where their placeholders are.
fn restore_styles(cleaned: &str, styles: &[String]) -> String {
    let mut out = cleaned.to_string();
    for (index, css) in styles.iter().enumerate() {
        let placeholder = format!("<custom-style data-index=\"{index}\"></custom-style>");
        let replacement = format!("<style>{css}</style>");
        out = out.replace(&placeholder, &replacement);
    }
    out
}

/// Position of `needle` in `haystack`, comparing ASCII letter case blindly.
///
/// Lower-casing ASCII only keeps every byte where it was, so an index into
/// the lowered copy is an index into the original.
fn find_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.to_ascii_lowercase().find(&needle.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_and_handlers_are_removed_formatting_is_kept() {
        let html = sanitize("<div style=\"color:red\" class=\"card\" onclick=\"evil()\">Hi</div><script>evil()</script>");
        assert!(html.contains("style=\"color:red\""), "{html}");
        assert!(html.contains("class=\"card\""), "{html}");
        assert!(!html.contains("onclick"), "{html}");
        assert!(!html.contains("<script"), "{html}");
    }

    #[test]
    fn style_blocks_survive_in_place_and_in_order() {
        let html = sanitize("<style>a { color: red }</style><p>x</p><STYLE>b{}</STYLE>");
        assert_eq!(html, "<style>a { color: red }</style><p>x</p><style>b{}</style>");
    }

    #[test]
    fn inline_svg_and_the_mark_attribute_survive() {
        let html = sanitize("<pre lang=\"html\" data-render=\"html\"><code>x</code></pre><svg viewBox=\"0 0 10 10\"><circle cx=\"5\" cy=\"5\" r=\"4\" /></svg>");
        assert!(html.contains("data-render=\"html\""), "{html}");
        assert!(html.contains("<svg"), "{html}");
        assert!(html.contains("<circle"), "{html}");
        assert!(html.contains("r=\"4\""), "{html}");
    }

    #[test]
    fn links_get_a_rel_and_a_target_is_allowed() {
        let html = sanitize("<a href=\"https://example.com\" target=\"_blank\">x</a>");
        assert!(html.contains("rel=\"noopener noreferrer\""), "{html}");
        assert!(html.contains("target=\"_blank\""), "{html}");
    }

    #[test]
    fn an_unterminated_style_block_is_left_as_it_was() {
        let html = "<p>a</p><style>b { }";
        assert_eq!(lift_styles(html), (html.to_string(), Vec::new()));
    }
}
