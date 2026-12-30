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
