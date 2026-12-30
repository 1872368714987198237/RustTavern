//! `@@activate` / `@@dont_activate` decorators at the top of an entry's
//! content.

pub(super) const ACTIVATE: &str = "@@activate";
pub(super) const DONT_ACTIVATE: &str = "@@dont_activate";

/// The decorators of an entry's content, and the content without them.
pub(crate) fn prepare(content: &str) -> (Vec<String>, String) {
    if !content.starts_with("@@") {
        return (Vec::new(), content.to_string());
    }
    let known = |line: &str| line.starts_with(ACTIVATE) || line.starts_with(DONT_ACTIVATE);
    let lines: Vec<&str> = content.split('\n').collect();
    let mut decorators = Vec::new();
    // A `@@@` line is skipped; an unknown `@@` line is kept and ends the
    // run of decorators from there on.
    let mut fallback = false;
    for (index, line) in lines.iter().enumerate() {
        if !line.starts_with("@@") {
            return (decorators, lines[index..].join("\n"));
        }
        if line.starts_with("@@@") && !fallback {
            continue;
        }
        if known(line) {
            decorators.push(line.to_string());
            fallback = false;
        } else {
            fallback = true;
        }
    }
    // Nothing but decorator lines: the content is left as it was.
    (decorators, content.to_string())
}
