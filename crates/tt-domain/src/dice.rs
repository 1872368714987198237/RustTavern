//! Full tabletop dice engine for TRPG / D&D / Call of Cthulhu rolls.
//!
//! Supports standard `NdS` notation, multi-term `+`/`-` expressions, keep/drop
//! modifiers (`kh`, `kl`, `dl`, `dh`), `adv`/`dis` shorthands, exploding dice
//! (`!`), DC checks and COC roll-under checks.
//!
//! `roll_dice_with_rng` takes an explicit random source so tests are fully
//! deterministic. The closure receives the die's side count as a hint and
//! returns a raw `u64` that is reduced with `value % sides + 1`.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use ts_rs::TS;

/// Maximum dice rolled by a single formula (across all terms).
pub const MAX_DICE_PER_ROLL: usize = 200;
/// Maximum number of sides a single die may have.
pub const MAX_DICE_SIDES: usize = 10_000;
/// Maximum extra explosion rolls allowed per dice term.
pub const MAX_EXPLOSIONS_PER_TERM: usize = 50;

const MAX_SUMMARY_VALUES: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DiceError {
    #[error("dice formula cannot be empty")]
    Empty,
    #[error("invalid dice formula at position {position}: {message}")]
    InvalidSyntax { position: usize, message: String },
    #[error("dice count must be between 1 and {max}")]
    InvalidDiceCount { max: usize },
    #[error("die sides must be between 1 and {max}")]
    InvalidSides { max: usize },
    #[error("formula requests {count} dice, maximum is {max}")]
    TooManyDice { count: usize, max: usize },
    #[error("single-sided dice cannot explode")]
    SingleSidedExplosion,
    #[error("invalid keep/drop modifier: {0}")]
    InvalidModifier(String),
    #[error("numeric overflow in dice formula")]
    Overflow,
}

/// Options controlling check resolution and presentation of a dice roll.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default)]
#[ts(optional_fields = nullable)]
pub struct DiceRollOptions {
    pub label: Option<String>,
    pub dc: Option<i64>,
    /// COC-style roll-under target. When set, `1d100` critical/failure and
    /// success tiers follow Call of Cthulhu rules.
    pub target_under: Option<i64>,
    pub secret: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DiceTermResult {
    /// `"dice"` or `"constant"`.
    pub kind: String,
    pub expression: String,
    pub negative: bool,
    pub rolls: Vec<i64>,
    pub kept_indices: Vec<usize>,
    /// Signed contribution of this term to the roll total.
    pub subtotal: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct DiceRollResult {
    pub formula: String,
    pub normalized: String,
    pub label: Option<String>,
    pub secret: bool,
    pub total: i64,
    pub terms: Vec<DiceTermResult>,
    pub is_critical_success: bool,
    pub is_critical_failure: bool,
    pub dc: Option<i64>,
    pub target_under: Option<i64>,
    pub success: Option<bool>,
    pub tier: Option<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeepDrop {
    KeepHighest(usize),
    KeepLowest(usize),
    DropLowest(usize),
    DropHighest(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParsedTermKind {
    Constant(i64),
    Dice {
        count: usize,
        sides: usize,
        modifier: Option<KeepDrop>,
        exploding: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedTerm {
    negative: bool,
    kind: ParsedTermKind,
}

impl ParsedTerm {
    fn expression(&self) -> String {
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

struct ParsedFormula {
    terms: Vec<ParsedTerm>,
}

impl ParsedFormula {
    fn normalized(&self) -> String {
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

fn parse_formula(formula: &str) -> Result<ParsedFormula, DiceError> {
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

fn roll_die(sides: usize, rng: &mut impl FnMut(u64) -> u64) -> i64 {
    let sides_u64 = sides as u64;
    let raw = rng(sides_u64);
    (raw % sides_u64 + 1) as i64
}

fn select_kept_dice(chain_totals: &[i64], modifier: Option<KeepDrop>) -> Vec<usize> {
    let mut dice: Vec<usize> = (0..chain_totals.len()).collect();
    let Some(modifier) = modifier else {
        return dice;
    };
    match modifier {
        KeepDrop::KeepHighest(amount) => {
            dice.sort_by(|a, b| {
                chain_totals[*b]
                    .cmp(&chain_totals[*a])
                    .then_with(|| a.cmp(b))
            });
            dice.truncate(amount);
            dice.sort_unstable();
            dice
        }
        KeepDrop::KeepLowest(amount) => {
            dice.sort_by(|a, b| {
                chain_totals[*a]
                    .cmp(&chain_totals[*b])
                    .then_with(|| a.cmp(b))
            });
            dice.truncate(amount);
            dice.sort_unstable();
            dice
        }
        KeepDrop::DropLowest(amount) => {
            dice.sort_by(|a, b| {
                chain_totals[*a]
                    .cmp(&chain_totals[*b])
                    .then_with(|| a.cmp(b))
            });
            dice = dice.split_off(amount);
            dice.sort_unstable();
            dice
        }
        KeepDrop::DropHighest(amount) => {
            dice.sort_by(|a, b| {
                chain_totals[*b]
                    .cmp(&chain_totals[*a])
                    .then_with(|| a.cmp(b))
            });
            dice = dice.split_off(amount);
            dice.sort_unstable();
            dice
        }
    }
}

/// Roll a dice expression with the thread-local random source.
pub fn roll_dice(
    formula: &str,
    options: &DiceRollOptions,
) -> Result<DiceRollResult, DiceError> {
    roll_dice_with_rng(formula, options, &mut |_| rand::random::<u64>())
}

/// Roll a dice expression with a caller-supplied deterministic random source.
///
/// The closure is called with the die's side count; its return value is
/// reduced as `value % sides + 1`.
pub fn roll_dice_with_rng(
    formula: &str,
    options: &DiceRollOptions,
    rng: &mut impl FnMut(u64) -> u64,
) -> Result<DiceRollResult, DiceError> {
    // A COC roll-under check without a formula rolls the standard d100;
    // explicit formulas (including bare numbers, which mean `1dN`) stay as typed.
    let effective_formula = if formula.trim().is_empty() && options.target_under.is_some() {
        "1d100"
    } else {
        formula
    };
    let parsed = parse_formula(effective_formula)?;
    let normalized = parsed.normalized();
    let mut term_results = Vec::with_capacity(parsed.terms.len());
    let mut total = 0i64;
    let mut primary_d20 = None;
    let mut primary_d100 = None;

    for term in parsed.terms {
        let expression = term.expression();
        let mut d20_value = None;
        let mut d100_value = None;
        let result = match term.kind {
            ParsedTermKind::Constant(value) => {
                let subtotal = if term.negative {
                    value.checked_neg().ok_or(DiceError::Overflow)?
                } else {
                    value
                };
                DiceTermResult {
                    kind: "constant".to_string(),
                    expression,
                    negative: term.negative,
                    rolls: Vec::new(),
                    kept_indices: Vec::new(),
                    subtotal,
                }
            }
            ParsedTermKind::Dice {
                count,
                sides,
                modifier,
                exploding,
            } => {
                let mut rolls = Vec::new();
                let mut chain_totals = Vec::with_capacity(count);
                let mut chain_ranges = Vec::with_capacity(count);
                let mut explosions = 0usize;
                for _ in 0..count {
                    let start = rolls.len();
                    let mut chain_total = 0i64;
                    loop {
                        let value = roll_die(sides, rng);
                        rolls.push(value);
                        chain_total = chain_total
                            .checked_add(value)
                            .ok_or(DiceError::Overflow)?;
                        if exploding && value == sides as i64 {
                            if explosions >= MAX_EXPLOSIONS_PER_TERM {
                                break;
                            }
                            explosions += 1;
                            continue;
                        }
                        break;
                    }
                    chain_totals.push(chain_total);
                    chain_ranges.push((start, rolls.len()));
                }
                let kept_dice = select_kept_dice(&chain_totals, modifier);
                let mut kept_indices = Vec::new();
                let mut kept_total = 0i64;
                for die_index in &kept_dice {
                    let (start, end) = chain_ranges[*die_index];
                    kept_indices.extend(start..end);
                    kept_total = kept_total
                        .checked_add(chain_totals[*die_index])
                        .ok_or(DiceError::Overflow)?;
                }
                let subtotal = if term.negative {
                    kept_total.checked_neg().ok_or(DiceError::Overflow)?
                } else {
                    kept_total
                };
                if sides == 20 {
                    d20_value = kept_indices
                        .first()
                        .and_then(|index| rolls.get(*index).copied());
                }
                if sides == 100 {
                    d100_value = kept_indices
                        .first()
                        .and_then(|index| rolls.get(*index).copied());
                }
                DiceTermResult {
                    kind: "dice".to_string(),
                    expression,
                    negative: term.negative,
                    rolls,
                    kept_indices,
                    subtotal,
                }
            }
        };

        if primary_d20.is_none() && d20_value.is_some() {
            primary_d20 = d20_value;
        }
        if primary_d100.is_none() && d100_value.is_some() {
            primary_d100 = d100_value;
        }
        total = total
            .checked_add(result.subtotal)
            .ok_or(DiceError::Overflow)?;
        term_results.push(result);
    }

    let mut is_critical_success = primary_d20 == Some(20);
    let mut is_critical_failure = primary_d20 == Some(1);
    if let Some(target_under) = options.target_under
        && let Some(roll) = primary_d100
    {
        // COC 7e: 01 is always a critical success; 100 is always a fumble,
        // and skills below 50 also fumble on 96-99.
        is_critical_success = roll == 1;
        is_critical_failure = roll == 100 || (target_under < 50 && roll >= 96);
    }

    let (success, tier) = if let Some(target_under) = options.target_under {
        let roll = primary_d100.unwrap_or(total);
        if is_critical_success {
            (Some(true), Some("大成功".to_string()))
        } else if is_critical_failure {
            (Some(false), Some("大失败".to_string()))
        } else if roll <= target_under / 5 {
            (Some(true), Some("极难成功".to_string()))
        } else if roll <= target_under / 2 {
            (Some(true), Some("困难成功".to_string()))
        } else if roll <= target_under {
            (Some(true), Some("成功".to_string()))
        } else {
            (Some(false), Some("失败".to_string()))
        }
    } else if let Some(dc) = options.dc {
        let tier = if is_critical_success {
            "大成功"
        } else if is_critical_failure {
            "大失败"
        } else if total >= dc {
            "成功"
        } else {
            "失败"
        };
        (
            Some(matches!(tier, "大成功" | "成功")),
            Some(tier.to_string()),
        )
    } else {
        (None, None)
    };

    let summary = build_summary(options, &normalized, &term_results, total, tier.as_deref());

    Ok(DiceRollResult {
        formula: effective_formula.to_string(),
        normalized,
        label: options.label.clone(),
        secret: options.secret,
        total,
        terms: term_results,
        is_critical_success,
        is_critical_failure,
        dc: options.dc,
        target_under: options.target_under,
        success,
        tier,
        summary,
    })
}

fn build_summary(
    options: &DiceRollOptions,
    normalized: &str,
    terms: &[DiceTermResult],
    total: i64,
    tier: Option<&str>,
) -> String {
    let mut summary = String::new();
    if let Some(label) = options.label.as_deref() {
        let trimmed = label.trim();
        if !trimmed.is_empty() {
            summary.push_str(trimmed);
            summary.push(' ');
        }
    }
    summary.push_str(normalized);
    summary.push_str(" → ");
    for (index, term) in terms.iter().enumerate() {
        if index == 0 {
            if term.negative {
                summary.push('-');
            }
        } else if term.negative {
            summary.push_str(" - ");
        } else {
            summary.push_str(" + ");
        }
        if term.kind == "dice" {
            summary.push('[');
            summary.push_str(&format_roll_list(&term.rolls));
            summary.push(']');
            if term.kept_indices.len() < term.rolls.len() {
                let kept: Vec<i64> = term
                    .kept_indices
                    .iter()
                    .filter_map(|index| term.rolls.get(*index).copied())
                    .collect();
                summary.push_str(" 取 ");
                summary.push_str(&format_kept_list(&kept));
            }
        } else {
            summary.push_str(&term.expression);
        }
    }
    summary.push_str(" = ");
    summary.push_str(&total.to_string());
    if let Some(target_under) = options.target_under {
        if let Some(tier) = tier {
            summary.push_str(&format!("（目标 {target_under} {tier}）"));
        }
    } else if let Some(dc) = options.dc
        && let Some(tier) = tier
    {
        summary.push_str(&format!("（DC {dc} {tier}）"));
    }
    summary
}

fn format_roll_list(rolls: &[i64]) -> String {
    let mut parts: Vec<String> = rolls
        .iter()
        .take(MAX_SUMMARY_VALUES)
        .map(i64::to_string)
        .collect();
    if rolls.len() > MAX_SUMMARY_VALUES {
        parts.push("…".to_string());
    }
    parts.join(", ")
}

fn format_kept_list(kept: &[i64]) -> String {
    let mut parts: Vec<String> = kept
        .iter()
        .take(MAX_SUMMARY_VALUES)
        .map(i64::to_string)
        .collect();
    if kept.len() > MAX_SUMMARY_VALUES {
        parts.push("…".to_string());
    }
    parts.join(" + ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roll_sequence(
        formula: &str,
        options: &DiceRollOptions,
        values: &[u64],
    ) -> Result<DiceRollResult, DiceError> {
        let mut iter = values.iter().copied();
        roll_dice_with_rng(formula, options, &mut |_| iter.next().unwrap_or(0))
    }

    fn default_options() -> DiceRollOptions {
        DiceRollOptions::default()
    }

    #[test]
    fn bare_number_expands_to_single_d20() {
        let result = roll_sequence("20", &default_options(), &[17]).expect("roll");
        assert_eq!(result.normalized, "1d20");
        assert_eq!(result.total, 18);
        assert_eq!(result.terms.len(), 1);
        assert_eq!(result.terms[0].kind, "dice");
        assert_eq!(result.terms[0].rolls, vec![18]);
        assert_eq!(result.terms[0].kept_indices, vec![0]);
    }

    #[test]
    fn multi_term_expression_parses_spaces_and_case() {
        let result = roll_sequence(" 2D8 + 1d6 + 4 ", &default_options(), &[2, 4, 1])
            .expect("roll");
        assert_eq!(result.normalized, "2d8+1d6+4");
        assert_eq!(result.total, 3 + 5 + 2 + 4);
        assert_eq!(result.terms.len(), 3);
        assert_eq!(result.terms[2].kind, "constant");
        assert_eq!(result.terms[2].expression, "4");
        assert!(result.terms[2].rolls.is_empty());
        assert!(result.terms[2].kept_indices.is_empty());
        assert_eq!(result.terms[2].subtotal, 4);
    }

    #[test]
    fn keep_highest_and_lowest_modifiers() {
        let highest = roll_sequence("2d20kh1", &default_options(), &[17, 6]).expect("roll");
        assert_eq!(highest.normalized, "2d20kh1");
        assert_eq!(highest.terms[0].rolls, vec![18, 7]);
        assert_eq!(highest.terms[0].kept_indices, vec![0]);
        assert_eq!(highest.total, 18);

        let lowest = roll_sequence("2d20kl1", &default_options(), &[17, 6]).expect("roll");
        assert_eq!(lowest.terms[0].kept_indices, vec![1]);
        assert_eq!(lowest.total, 7);
    }

    #[test]
    fn drop_lowest_and_highest_modifiers() {
        let dropped_low = roll_sequence("4d6dl1", &default_options(), &[5, 2, 4, 1]).expect("roll");
        assert_eq!(dropped_low.terms[0].rolls, vec![6, 3, 5, 2]);
        assert_eq!(dropped_low.terms[0].kept_indices, vec![0, 1, 2]);
        assert_eq!(dropped_low.total, 14);

        let dropped_high = roll_sequence("4d6dh1", &default_options(), &[5, 2, 4, 1]).expect("roll");
        assert_eq!(dropped_high.terms[0].kept_indices, vec![1, 2, 3]);
        assert_eq!(dropped_high.total, 10);
    }

    #[test]
    fn advantage_and_disadvantage_shorthands() {
        let adv = roll_sequence("adv+5", &default_options(), &[11, 17]).expect("roll");
        assert_eq!(adv.normalized, "2d20kh1+5");
        assert_eq!(adv.terms[0].rolls, vec![12, 18]);
        assert_eq!(adv.terms[0].kept_indices, vec![1]);
        assert_eq!(adv.total, 23);

        let dis = roll_sequence("dis-2", &default_options(), &[11, 17]).expect("roll");
        assert_eq!(dis.normalized, "2d20kl1-2");
        assert_eq!(dis.terms[0].kept_indices, vec![0]);
        assert_eq!(dis.terms[1].subtotal, -2);
        assert_eq!(dis.total, 10);
    }

    #[test]
    fn exploding_dice_roll_extra_on_max_and_stop() {
        // d6 results: 6 (explodes), 1, 2, 3.
        let result = roll_sequence("3d6!", &default_options(), &[5, 0, 1, 2]).expect("roll");
        assert_eq!(result.normalized, "3d6!");
        assert_eq!(result.terms[0].rolls, vec![6, 1, 2, 3]);
        assert_eq!(result.terms[0].kept_indices, vec![0, 1, 2, 3]);
        assert_eq!(result.total, 12);
    }

    #[test]
    fn exploding_dice_caps_at_fifty_explosions_per_term() {
        let mut options = default_options();
        options.secret = true;
        let result = roll_dice_with_rng("1d6!", &options, &mut |sides| sides - 1).expect("roll");
        assert_eq!(result.terms[0].rolls.len(), MAX_EXPLOSIONS_PER_TERM + 1);
        assert!(result.terms[0].rolls.iter().all(|value| *value == 6));
        assert!(result.secret);
    }

    #[test]
    fn invalid_formulas_are_rejected() {
        let options = default_options();
        assert!(matches!(
            roll_sequence("", &options, &[]),
            Err(DiceError::Empty)
        ));
        assert!(matches!(
            roll_sequence("1d1!", &options, &[]),
            Err(DiceError::SingleSidedExplosion)
        ));
        assert!(matches!(
            roll_sequence("201d6", &options, &[]),
            Err(DiceError::InvalidDiceCount { .. })
        ));
        assert!(matches!(
            roll_sequence("1d10001", &options, &[]),
            Err(DiceError::InvalidSides { .. })
        ));
        assert!(matches!(
            roll_sequence("100d6+101d6", &options, &[]),
            Err(DiceError::TooManyDice { .. })
        ));
        assert!(roll_sequence("1d20+", &options, &[]).is_err());
        assert!(roll_sequence("0d6", &options, &[]).is_err());
        assert!(roll_sequence("1d0", &options, &[]).is_err());
        assert!(roll_sequence("2d20kh0", &options, &[]).is_err());
        assert!(roll_sequence("2d20kh3", &options, &[]).is_err());
        assert!(roll_sequence("2d20kl3", &options, &[]).is_err());
        assert!(roll_sequence("4d6dl4", &options, &[]).is_err());
        assert!(roll_sequence("4d6dh4", &options, &[]).is_err());
        assert!(roll_sequence("bogus", &options, &[]).is_err());
        assert!(roll_sequence("1d20 $", &options, &[]).is_err());
    }

    #[test]
    fn dc_check_resolves_success_and_critical_tiers() {
        let options = DiceRollOptions {
            label: Some("感知检定".to_string()),
            dc: Some(15),
            ..Default::default()
        };
        let result = roll_sequence("2d20kh1+5", &options, &[17, 6]).expect("roll");
        assert_eq!(result.total, 23);
        assert_eq!(result.success, Some(true));
        assert_eq!(result.tier.as_deref(), Some("成功"));
        assert!(!result.is_critical_success);
        assert_eq!(
            result.summary,
            "感知检定 2d20kh1+5 → [18, 7] 取 18 + 5 = 23（DC 15 成功）"
        );

        let crit = roll_sequence("1d20", &DiceRollOptions { dc: Some(25), ..Default::default() }, &[19])
            .expect("roll");
        assert!(crit.is_critical_success);
        assert_eq!(crit.tier.as_deref(), Some("大成功"));
        assert_eq!(crit.success, Some(true));

        let fumble = roll_sequence(
            "1d20+10",
            &DiceRollOptions {
                dc: Some(5),
                ..Default::default()
            },
            &[0],
        )
        .expect("roll");
        assert_eq!(fumble.total, 11);
        assert!(fumble.is_critical_failure);
        assert_eq!(fumble.tier.as_deref(), Some("大失败"));
        assert_eq!(fumble.success, Some(false));

        let plain = roll_sequence("1d20", &default_options(), &[19]).expect("roll");
        assert!(plain.is_critical_success);
        assert!(plain.dc.is_none());
        assert!(plain.success.is_none());
        assert!(plain.tier.is_none());
    }

    #[test]
    fn coc_roll_under_tiers_and_criticals() {
        let check = |roll_raw: u64, target: i64| {
            roll_sequence(
                "1d100",
                &DiceRollOptions {
                    target_under: Some(target),
                    ..Default::default()
                },
                &[roll_raw],
            )
            .expect("roll")
        };

        let critical = check(0, 50); // d100 = 01
        assert!(critical.is_critical_success);
        assert_eq!(critical.success, Some(true));
        assert_eq!(critical.tier.as_deref(), Some("大成功"));

        let extreme = check(4, 50); // d100 = 5 <= 50/5, not a critical
        assert!(!extreme.is_critical_success);
        assert_eq!(extreme.tier.as_deref(), Some("极难成功"));
        assert_eq!(extreme.success, Some(true));

        let high_skill_96 = check(95, 50); // d100 = 96: not a fumble at skill >= 50
        assert!(!high_skill_96.is_critical_failure);
        assert_eq!(high_skill_96.tier.as_deref(), Some("失败"));
        assert_eq!(high_skill_96.success, Some(false));

        let fumble = check(99, 50); // d100 = 100 is always a fumble
        assert!(fumble.is_critical_failure);
        assert_eq!(fumble.success, Some(false));
        assert_eq!(fumble.tier.as_deref(), Some("大失败"));

        let low_skill_fumble = check(95, 49); // d100 = 96: fumble when target < 50
        assert!(low_skill_fumble.is_critical_failure);
        assert_eq!(low_skill_fumble.tier.as_deref(), Some("大失败"));

        let low_skill_95 = check(94, 49); // d100 = 95: ordinary failure
        assert!(!low_skill_95.is_critical_failure);
        assert_eq!(low_skill_95.tier.as_deref(), Some("失败"));

        let tiny_target_low = check(4, 1); // d100 = 5 with target 1 is not a critical
        assert!(!tiny_target_low.is_critical_success);
        assert_eq!(tiny_target_low.success, Some(false));
        assert_eq!(tiny_target_low.tier.as_deref(), Some("失败"));

        let tiny_target_crit = check(0, 1); // d100 = 01 is still a critical success
        assert!(tiny_target_crit.is_critical_success);
        assert_eq!(tiny_target_crit.tier.as_deref(), Some("大成功"));

        let hard = check(24, 50); // d100 = 25 <= 50/2
        assert_eq!(hard.tier.as_deref(), Some("困难成功"));
        assert_eq!(hard.success, Some(true));

        let regular = check(39, 50); // d100 = 40 <= 50
        assert_eq!(regular.tier.as_deref(), Some("成功"));
        assert_eq!(regular.success, Some(true));

        let failure = check(50, 50); // d100 = 51
        assert_eq!(failure.tier.as_deref(), Some("失败"));
        assert_eq!(failure.success, Some(false));
        assert!(!failure.is_critical_success);
        assert!(!failure.is_critical_failure);
    }

    #[test]
    fn coc_empty_formula_defaults_to_d100_and_bare_numbers_keep_their_sides() {
        let options = DiceRollOptions {
            target_under: Some(50),
            ..Default::default()
        };
        let defaulted = roll_sequence("", &options, &[69]).expect("empty COC formula rolls d100");
        assert_eq!(defaulted.formula, "1d100");
        assert_eq!(defaulted.normalized, "1d100");
        assert_eq!(defaulted.total, 70);
        assert_eq!(defaulted.tier.as_deref(), Some("失败"));

        let bare = roll_sequence("50", &default_options(), &[24]).expect("roll");
        assert_eq!(bare.normalized, "1d50", "a bare number keeps its sides instead of becoming 1d20");
        assert_eq!(bare.total, 25);

        let hundred = roll_sequence("100", &options, &[99]).expect("roll");
        assert_eq!(hundred.normalized, "1d100");
        assert!(hundred.is_critical_failure);
        assert_eq!(hundred.tier.as_deref(), Some("大失败"));

        assert!(matches!(
            roll_sequence("", &default_options(), &[]),
            Err(DiceError::Empty)
        ));
    }

    #[test]
    fn negative_terms_subtract_from_total_and_summary() {
        let result = roll_sequence("1d20-1d4+2", &default_options(), &[9, 3]).expect("roll");
        assert_eq!(result.normalized, "1d20-1d4+2");
        assert_eq!(result.terms[0].subtotal, 10);
        assert!(result.terms[1].negative);
        assert_eq!(result.terms[1].subtotal, -4);
        assert_eq!(result.terms[2].subtotal, 2);
        assert_eq!(result.total, 8);
        assert_eq!(result.summary, "1d20-1d4+2 → [10] - [4] + 2 = 8");
    }

    #[test]
    fn roll_dice_with_thread_rng_stays_in_range() {
        for _ in 0..64 {
            let result = roll_dice("2d6+1", &default_options()).expect("roll");
            assert!((3..=13).contains(&result.total));
            assert_eq!(result.terms[0].rolls.len(), 2);
            assert!(result.terms[0].rolls.iter().all(|value| (1..=6).contains(value)));
        }
    }
}
