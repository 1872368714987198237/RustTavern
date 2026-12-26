import { describe, expect, it } from 'vitest';
import {
  rawGlobalRegex,
  summarizeGlobalRules,
  summarizeRun,
  toggleGlobalRule,
  type ScriptRun,
} from './types';

const sillytavern = {
  extension_settings: {
    regex: [
      {
        id: 'r1',
        scriptName: 'Greeting',
        findRegex: '/hello/gi',
        replaceString: 'hi',
        placement: [2, 1],
        disabled: false,
        markdownOnly: true,
        minDepth: 0,
        maxDepth: 2,
        xTauritavern: { stage: 'text' },
      },
      {
        scriptName: '   ',
        placement: '2,6',
        disabled: true,
        promptOnly: true,
        runOnEdit: true,
        xTauritavern: { stage: 'html' },
      },
      'broken-entry',
    ],
  },
};

describe('global regex rule metadata', () => {
  it('summarises stored rules without exposing patterns or replacements', () => {
    const rules = summarizeGlobalRules(sillytavern);
    expect(rules).toHaveLength(3);
    expect(rules[0]).toMatchObject({
      name: 'Greeting',
      id: 'r1',
      disabled: false,
      display: true,
      prompt: false,
      runOnEdit: false,
      stage: 'text',
      placements: ['AI 输出', '用户输入'],
      depth: '0–2',
      readable: true,
    });
    expect(rules[0]).not.toHaveProperty('findRegex');
    expect(rules[0]).not.toHaveProperty('replaceString');
    expect(rules[1]).toMatchObject({
      name: '规则 #2',
      disabled: true,
      prompt: true,
      runOnEdit: true,
      stage: 'html',
      placements: ['AI 输出', '思维链'],
      depth: '不限',
      readable: true,
    });
    expect(rules[2]).toMatchObject({ readable: false, disabled: true });
  });

  it('treats missing or malformed settings as no rules', () => {
    expect(rawGlobalRegex(undefined)).toEqual([]);
    expect(rawGlobalRegex({ extension_settings: { regex: 'nope' } })).toEqual([]);
    expect(summarizeGlobalRules({})).toEqual([]);
  });

  it('toggles only the target rule and preserves every stored field', () => {
    const original = structuredClone(sillytavern);
    const next = toggleGlobalRule(sillytavern, 0, true);
    expect(next[0]).toMatchObject({
      id: 'r1',
      findRegex: '/hello/gi',
      replaceString: 'hi',
      placement: [2, 1],
      disabled: true,
    });
    expect(sillytavern).toEqual(original);
    expect(next[2]).toBe('broken-entry');
  });

  it('formats depth ranges and open bounds', () => {
    const rules = summarizeGlobalRules({
      extension_settings: {
        regex: [
          { scriptName: 'max', placement: [], maxDepth: 3 },
          { scriptName: 'min', placement: [], minDepth: '2' },
          { scriptName: 'none', placement: [], minDepth: -1, maxDepth: -1 },
        ],
      },
    });
    expect(rules.map((rule) => rule.depth)).toEqual(['≤ 3', '≥ 2', '不限']);
  });
});

describe('run summaries', () => {
  const runs: ScriptRun[] = [
    { id: '1', name: 'a', state: 'applied', detail: { replacements: 2 } },
    { name: 'b', state: 'unmatched' },
    { name: 'c', state: 'not_active', detail: { reason: 'outside_depth' } },
    { name: 'd', state: 'not_active', detail: { reason: 'custom_reason' } },
    { name: 'e', state: 'failed', detail: { message: 'does not compile' } },
  ];

  it('maps every run state to a badge and detail', () => {
    expect(summarizeRun(runs[0]!)).toEqual({ label: '命中 2 处', tone: 'success', detail: '' });
    expect(summarizeRun(runs[1]!)).toEqual({ label: '未匹配', tone: 'neutral', detail: '' });
    expect(summarizeRun(runs[2]!)).toEqual({
      label: '未生效',
      tone: 'warning',
      detail: '超出深度范围',
    });
    expect(summarizeRun(runs[3]!).detail).toBe('custom_reason');
    expect(summarizeRun(runs[4]!)).toEqual({
      label: '失败',
      tone: 'danger',
      detail: 'does not compile',
    });
  });
});
