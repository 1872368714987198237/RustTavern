/** Pure dice roller exposed as `pi.rollDice(formula, opts)`. */

import type { PiDiceOptions, PiDiceResult } from './piTypes';

const DICE_PATTERN = /^\s*(?:(\d+)\s*)?[dD]\s*(\d+)\s*(?:([+-])\s*(\d+))?\s*$/;
const CONSTANT_PATTERN = /^\s*([+-]?\d+)\s*$/;
const MAX_DICE = 1000;
const MAX_SIDES = 1_000_000;

export function rollDiceFormula(formula: string, options: PiDiceOptions = {}): PiDiceResult {
  const text = formula.trim();
  const constant = CONSTANT_PATTERN.exec(text);
  if (constant) {
    const value = Number(constant[1]);
    return { formula: text, rolls: [], modifier: value, total: value };
  }
  const match = DICE_PATTERN.exec(text);
  if (!match) throw new Error(`骰子公式无效：${formula}`);
  const count = match[1] === undefined ? 1 : Number(match[1]);
  const sides = Number(match[2]);
  if (!Number.isInteger(count) || count < 1 || count > MAX_DICE) {
    throw new Error(`骰子数量必须在 1..${MAX_DICE} 之间：${formula}`);
  }
  if (!Number.isInteger(sides) || sides < 2 || sides > MAX_SIDES) {
    throw new Error(`骰子面数必须在 2..${MAX_SIDES} 之间：${formula}`);
  }
  const sign = match[3] === '-' ? -1 : 1;
  const rawModifier = match[4] === undefined ? 0 : Number(match[4]);
  const modifier = sign * rawModifier;
  const rng = options.rng ?? Math.random;
  const rolls: number[] = [];
  for (let index = 0; index < count; index += 1) {
    const sample = rng();
    if (!Number.isFinite(sample) || sample < 0 || sample >= 1) {
      throw new Error('随机数生成器必须返回 [0, 1) 区间内的数值');
    }
    rolls.push(Math.floor(sample * sides) + 1);
  }
  return {
    formula: text,
    rolls,
    modifier,
    total: rolls.reduce((sum, roll) => sum + roll, 0) + modifier,
  };
}
