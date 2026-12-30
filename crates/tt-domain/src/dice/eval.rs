//! Evaluation of a parsed dice formula: rolls, keep/drop, checks and summary.

use super::parser::{KeepDrop, ParsedTermKind, parse_formula};
use super::{
    DiceError, DiceRollOptions, DiceRollResult, DiceTermResult, MAX_EXPLOSIONS_PER_TERM,
    MAX_SUMMARY_VALUES,
};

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
