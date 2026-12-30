//! Parsing of dice formulas into normalized terms.

use super::{DiceError, MAX_DICE_PER_ROLL, MAX_DICE_SIDES};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeepDrop {
    KeepHighest(usize),
    KeepLowest(usize),
    DropLowest(usize),
    DropHighest(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ParsedTermKind {
    Constant(i64),
    Dice {
        count: usize,
        sides: usize,
        modifier: Option<KeepDrop>,
        exploding: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParsedTerm {
    pub(super) negative: bool,
    pub(super) kind: ParsedTermKind,
}

impl ParsedTerm {
    pub(super) fn expression(&self) -> String {
        match &self.kind {
            ParsedTermKind::Constant(value) => value.to_string(),
            ParsedTermKind::Dice {
                count,
                sides,
                modifier,
                exploding,
            } => {
                let mut out = format!("{count}d{sides}");
                match modifier {
                    Some(KeepDrop::KeepHighest(amount)) => out.push_str(&format!("kh{amount}")),
                    Some(KeepDrop::KeepLowest(amount)) => out.push_str(&format!("kl{amount}")),
                    Some(KeepDrop::DropLowest(amount)) => out.push_str(&format!("dl{amount}")),
                    Some(KeepDrop::DropHighest(amount)) => out.push_str(&format!("dh{amount}")),
                    None => {}
                }
                if *exploding {
                    out.push('!');
                }
                out
            }
        }
    }
}

pub(super) struct ParsedFormula {
    pub(super) terms: Vec<ParsedTerm>,
}

impl ParsedFormula {
    pub(super) fn normalized(&self) -> String {
        let mut out = String::new();
        for (index, term) in self.terms.iter().enumerate() {
            if index == 0 {
                if term.negative {
                    out.push('-');
                }
            } else if term.negative {
                out.push('-');
            } else {
                out.push('+');
            }
            out.push_str(&term.expression());
        }
        out
    }
}

struct FormulaParser<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> FormulaParser<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn syntax<T>(&self, message: impl Into<String>) -> Result<T, DiceError> {
        Err(DiceError::InvalidSyntax {
            position: self.at,
            message: message.into(),
        })
    }

    fn parse_usize(&mut self, what: &str) -> Result<usize, DiceError> {
        let start = self.at;
        while matches!(self.peek(), Some(byte) if byte.is_ascii_digit()) {
            self.at += 1;
        }
        if self.at == start {
            return self.syntax(format!("expected {what}"));
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at]).map_err(|_| {
            DiceError::InvalidSyntax {
                position: start,
                message: "invalid digits".to_string(),
            }
        })?;
        text.parse::<usize>().map_err(|_| DiceError::InvalidSyntax {
            position: start,
            message: format!("{what} out of range"),
        })
    }

    fn parse_modifier(&mut self, count: usize) -> Result<Option<KeepDrop>, DiceError> {
        let Some(first) = self.peek() else {
            return Ok(None);
        };
        if !matches!(first, b'k' | b'd') {
            return Ok(None);
        }
        let second = self.bytes.get(self.at + 1).copied();
        enum ModifierKind {
            KeepHighest,
            KeepLowest,
            DropLowest,
            DropHighest,
        }
        let kind = match (first, second) {
            (b'k', Some(b'h')) => ModifierKind::KeepHighest,
            (b'k', Some(b'l')) => ModifierKind::KeepLowest,
            (b'd', Some(b'l')) => ModifierKind::DropLowest,
            (b'd', Some(b'h')) => ModifierKind::DropHighest,
            _ => return self.syntax("unknown keep/drop modifier"),
        };
        self.at += 2;
        let amount = self.parse_usize("keep/drop count")?;
        if amount == 0 || amount > count {
            return Err(DiceError::InvalidModifier(format!(
                "keep/drop count {amount} must be between 1 and {count}"
            )));
        }
        match kind {
            ModifierKind::KeepHighest => Ok(Some(KeepDrop::KeepHighest(amount))),
            ModifierKind::KeepLowest => Ok(Some(KeepDrop::KeepLowest(amount))),
            ModifierKind::DropLowest => {
                if amount >= count {
                    return Err(DiceError::InvalidModifier(format!(
                        "cannot drop all {count} dice"
                    )));
                }
                Ok(Some(KeepDrop::DropLowest(amount)))
            }
            ModifierKind::DropHighest => {
                if amount >= count {
                    return Err(DiceError::InvalidModifier(format!(
                        "cannot drop all {count} dice"
                    )));
                }
                Ok(Some(KeepDrop::DropHighest(amount)))
            }
        }
    }

    fn parse_term(&mut self) -> Result<ParsedTermKind, DiceError> {
        let remaining = &self.bytes[self.at..];
        if remaining.starts_with(b"adv") || remaining.starts_with(b"dis") {
            let is_adv = remaining.starts_with(b"adv");
            self.at += 3;
            match self.peek() {
                None | Some(b'+') | Some(b'-') => {}
                Some(_) => return self.syntax("shorthand must be followed by + or -"),
            }
            return Ok(ParsedTermKind::Dice {
                count: 2,
                sides: 20,
                modifier: Some(if is_adv {
                    KeepDrop::KeepHighest(1)
                } else {
                    KeepDrop::KeepLowest(1)
                }),
                exploding: false,
            });
        }

        let number = self.parse_usize("number")?;
        if self.peek() != Some(b'd') {
            let value = i64::try_from(number).map_err(|_| DiceError::Overflow)?;
            return Ok(ParsedTermKind::Constant(value));
        }

        self.at += 1;
        let count = number;
        if count == 0 || count > MAX_DICE_PER_ROLL {
            return Err(DiceError::InvalidDiceCount {
                max: MAX_DICE_PER_ROLL,
            });
        }
        let sides = self.parse_usize("die sides")?;
        if sides == 0 || sides > MAX_DICE_SIDES {
            return Err(DiceError::InvalidSides {
                max: MAX_DICE_SIDES,
            });
        }
        let modifier = self.parse_modifier(count)?;
        let exploding = if self.peek() == Some(b'!') {
            self.at += 1;
            if sides == 1 {
                return Err(DiceError::SingleSidedExplosion);
            }
            true
        } else {
            false
        };
        Ok(ParsedTermKind::Dice {
            count,
            sides,
            modifier,
            exploding,
        })
    }
}

pub(super) fn parse_formula(formula: &str) -> Result<ParsedFormula, DiceError> {
    let cleaned: String = formula
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    if cleaned.is_empty() {
        return Err(DiceError::Empty);
    }
    if !cleaned.is_ascii() {
        let position = cleaned
            .char_indices()
            .find(|(_, ch)| !ch.is_ascii())
            .map_or(0, |(index, _)| index);
        return Err(DiceError::InvalidSyntax {
            position,
            message: "unsupported non-ASCII character".to_string(),
        });
    }

    // A formula consisting solely of a number is `1dN`, matching the legacy
    // macro convention (`20` -> `1d20`); numbers inside a larger expression
    // stay constant modifiers (`1d20+5`).
    let expanded = if cleaned.bytes().all(|byte| byte.is_ascii_digit()) {
        format!("1d{cleaned}")
    } else {
        cleaned
    };

    let mut parser = FormulaParser {
        bytes: expanded.as_bytes(),
        at: 0,
    };
    let mut negative = match parser.peek() {
        Some(b'-') => {
            parser.at += 1;
            true
        }
        Some(b'+') => {
            parser.at += 1;
            false
        }
        _ => false,
    };

    let mut terms = Vec::new();
    let mut total_dice = 0usize;
    loop {
        if parser.at >= parser.bytes.len() {
            return parser.syntax("expected term");
        }
        let kind = parser.parse_term()?;
        if let ParsedTermKind::Dice { count, .. } = &kind {
            total_dice = total_dice.saturating_add(*count);
            if total_dice > MAX_DICE_PER_ROLL {
                return Err(DiceError::TooManyDice {
                    count: total_dice,
                    max: MAX_DICE_PER_ROLL,
                });
            }
        }
        terms.push(ParsedTerm { negative, kind });
        match parser.peek() {
            None => break,
            Some(b'+') => {
                parser.at += 1;
                negative = false;
            }
            Some(b'-') => {
                parser.at += 1;
                negative = true;
            }
            Some(other) => {
                return parser.syntax(format!("unexpected character '{}'", other as char));
            }
        }
    }

    Ok(ParsedFormula { terms })
}
