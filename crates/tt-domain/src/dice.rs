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

mod eval;
mod parser;
#[cfg(test)]
mod tests;

pub use self::eval::{roll_dice, roll_dice_with_rng};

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
