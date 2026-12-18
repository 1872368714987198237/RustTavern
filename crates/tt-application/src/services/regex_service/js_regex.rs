//! JavaScript regex literals as SillyTavern stores them (`/pattern/flags`),
//! read the way the legacy `regexFromString` reads them.
//!
//! The legacy parser is `input.match(/(\/?)(.+)\1([a-z]*)/i)`. Because nothing
//! anchors the match to the end and `.+` is greedy, that means: a string that
//! starts with `/` is cut at its **last** `/`, and the flags are the run of
//! lower-case letters right after it; any other string is a bare pattern. When
//! the flags are not a legal JavaScript set, the whole input is used as a
//! pattern without flags — a quirk, kept so scripts behave the same here.

/// A pattern and the flags it was written with (`g` included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsRegex {
    pub pattern: String,
    pub flags: String,
}

/// Flags a JavaScript `RegExp` accepts.
const JS_FLAGS: [char; 8] = ['d', 'g', 'i', 'm', 's', 'u', 'v', 'y'];

/// The flag that cannot be honoured, when there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnsupportedFlag {
    /// `y`: matches only at `lastIndex`, which a stateless engine has no
    /// notion of.
    Sticky,
}

/// Parses a stored `findRegex` into pattern and flags.
///
/// `None` for the one input the legacy parser rejects outright: a leading
/// slash that no later slash closes.
pub fn parse(input: &str) -> Option<JsRegex> {
    let (pattern, flags) = match input.strip_prefix('/') {
        Some(rest) => {
            let (pattern, tail) = rest.rsplit_once('/')?;
            let flags: String = tail
                .chars()
                .take_while(|ch| ch.is_ascii_lowercase())
                .collect();
            (pattern, flags)
        }
        None => (input, ""),
    };
    // `.+` needs at least one character of pattern.
    if pattern.is_empty() {
        return None;
    }

    if flags_valid(&flags) {
        Some(JsRegex {
            pattern: pattern.to_string(),
            flags,
        })
    } else {
        Some(JsRegex {
            pattern: input.to_string(),
            flags: String::new(),
        })
    }
}

fn flags_valid(flags: &str) -> bool {
    let mut seen = Vec::with_capacity(flags.len());
    for flag in flags.chars() {
        if !JS_FLAGS.contains(&flag) || seen.contains(&flag) {
            return false;
        }
        seen.push(flag);
    }
    true
}

/// The flags `regress` understands: everything except `g` (the caller loops)
/// and `d` (only adds match indices, which changes no match).
pub fn regress_flags(flags: &str) -> Result<String, UnsupportedFlag> {
    let mut mapped = String::with_capacity(flags.len());
    for flag in flags.chars() {
        match flag {
            'g' | 'd' => {}
            'y' => return Err(UnsupportedFlag::Sticky),
            other => mapped.push(other),
        }
    }
    Ok(mapped)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(input: &str) -> JsRegex {
        parse(input).expect("parses")
    }

    #[test]
    fn a_literal_is_cut_at_its_last_slash() {
        assert_eq!(parsed("/abc/gi"), JsRegex { pattern: "abc".into(), flags: "gi".into() });
        assert_eq!(parsed("/a/b/"), JsRegex { pattern: "a/b".into(), flags: String::new() });
        // Flags are the lower-case letters after the slash; the rest is ignored.
        assert_eq!(parsed("/a.b/v2!"), JsRegex { pattern: "a.b".into(), flags: "v".into() });
    }

    #[test]
    fn a_bare_pattern_keeps_its_slashes() {
        assert_eq!(parsed("a/b"), JsRegex { pattern: "a/b".into(), flags: String::new() });
        assert_eq!(parsed("(?<word>\\w+)"), JsRegex { pattern: "(?<word>\\w+)".into(), flags: String::new() });
    }

    #[test]
    fn illegal_flags_fall_back_to_the_whole_input() {
        assert_eq!(
            parsed("/foo/bar"),
            JsRegex { pattern: "/foo/bar".into(), flags: String::new() },
            "'b' is not a JavaScript flag"
        );
        assert_eq!(parsed("/a/gg").pattern, "/a/gg", "a repeated flag is illegal too");
    }

    #[test]
    fn the_one_rejected_shape_is_an_unclosed_literal() {
        assert_eq!(parse("/abc"), None);
        assert_eq!(parse("/"), None);
        assert_eq!(parse("//g"), None, "an empty pattern cannot come from `.+`");
    }

    #[test]
    fn regress_gets_every_flag_but_g_and_d() {
        assert_eq!(regress_flags("gimsuvd").unwrap(), "imsuv");
        assert_eq!(regress_flags("").unwrap(), "");
        assert_eq!(regress_flags("y"), Err(UnsupportedFlag::Sticky));
    }
}
