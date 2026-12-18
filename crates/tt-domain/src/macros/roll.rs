//! Dice for `{{roll::1d20}}`, in droll's notation: `3d6`, `1d20+5`,
//! `2d6-1d4+3`. A bare number means `1dN`. Rolls are summed; the result is
//! the total.

/// The most dice one formula may roll, so a pasted formula cannot spin.
const MAX_DICE: i64 = 10_000;
/// The most sides a die may have.
const MAX_SIDES: i64 = 1_000_000;

/// The total, or `None` for a formula droll would reject.
pub fn roll(formula: &str) -> Option<i64> {
    let terms = parse(formula)?;
    let mut total = 0i64;
    for term in terms {
        let value = match term.sides {
            Some(sides) => {
                let mut sum = 0i64;
                for _ in 0..term.count {
                    sum += 1 + (rand::random::<u64>() % sides as u64) as i64;
                }
                sum
            }
            None => term.count,
        };
        total += if term.negative { -value } else { value };
    }
    Some(total)
}

/// Whether `formula` is a dice expression at all.
#[cfg(test)]
fn is_valid(formula: &str) -> bool {
    parse(formula).is_some()
}

struct Term {
    negative: bool,
    count: i64,
    /// Number of sides when the term is dice; `None` for a plain number.
    sides: Option<i64>,
}

fn parse(formula: &str) -> Option<Vec<Term>> {
    let text = formula.trim();
    // A bare number is `1dN`, as in the legacy macro.
    let owned;
    let text = if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) {
        owned = format!("1d{text}");
        owned.as_str()
    } else {
        text
    };
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return None;
    }

    let mut terms = Vec::new();
    let mut negative = false;
    let mut at = 0;
    if bytes[0] == b'-' {
        negative = true;
        at = 1;
    } else if bytes[0] == b'+' {
        at = 1;
    }
    let mut dice = 0i64;

    loop {
        let start = at;
        while at < bytes.len() && bytes[at].is_ascii_digit() {
            at += 1;
        }
        let count_text = &text[start..at];

        if at < bytes.len() && (bytes[at] == b'd' || bytes[at] == b'D') {
            at += 1;
            let sides_start = at;
            while at < bytes.len() && bytes[at].is_ascii_digit() {
                at += 1;
            }
            let sides = text[sides_start..at].parse::<i64>().ok().filter(|sides| (1..=MAX_SIDES).contains(sides))?;
            let count = if count_text.is_empty() {
                1
            } else {
                count_text.parse::<i64>().ok()?
            };
            dice += count;
            if !(1..=MAX_DICE).contains(&count) || dice > MAX_DICE {
                return None;
            }
            terms.push(Term {
                negative,
                count,
                sides: Some(sides),
            });
        } else {
            terms.push(Term {
                negative,
                count: count_text.parse().ok()?,
                sides: None,
            });
        }

        if at == bytes.len() {
            return Some(terms);
        }
        negative = match bytes[at] {
            b'+' => false,
            b'-' => true,
            _ => return None,
        };
        at += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn within(formula: &str, low: i64, high: i64) -> bool {
        let results: Vec<i64> = (0..64).map(|_| roll(formula).unwrap()).collect();
        results.iter().all(|total| (low..=high).contains(total))
            && results.iter().any(|total| *total > low)
            && results.iter().any(|total| *total < high)
    }

    #[test]
    fn a_bare_number_is_one_die() {
        assert!(within("20", 1, 20));
        assert!(within("1d20", 1, 20));
    }

    #[test]
    fn several_terms_add_and_subtract() {
        assert!(within("3d6", 3, 18));
        assert!(within("3d6+4", 7, 22));
        assert!(within("2d6-1d4+3", 1, 14));
        assert_eq!(roll("+5"), Some(5), "a signed number is itself");
        assert_eq!(roll("2+3"), Some(5));
    }

    #[test]
    fn what_droll_rejects_is_rejected() {
        for formula in ["", "d", "0d6", "d0", "abc", "1d6*", "1d6+", "99999d6", "1d9999999", "1d", "d6+"] {
            assert_eq!(roll(formula), None, "{formula}");
            assert!(!is_valid(formula), "{formula}");
        }
        assert!(is_valid("d20"));
    }
}
