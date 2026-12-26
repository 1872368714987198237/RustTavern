import { describe, expect, it } from 'vitest';
import {
  DEFAULT_CONTINUE_NUDGE_PROMPT,
  parseServerSettings,
  parseVariablesJson,
  patchContinueNudgePrompt,
  patchMessageTokenCount,
  patchShowThoughts,
  patchUserName,
} from './types';

describe('server settings snapshot', () => {
  it('uses SillyTavern defaults for an empty document', () => {
    expect(parseServerSettings({})).toEqual({
      userName: '',
      showThoughts: true,
      messageTokenCountEnabled: false,
      continueNudgePrompt: DEFAULT_CONTINUE_NUDGE_PROMPT,
    });
  });

  it('reads name1, show_thoughts, message_token_count and continue_nudge_prompt', () => {
    expect(
      parseServerSettings({
        name1: 'Bob',
        username: 'Legacy',
        oai_settings: { show_thoughts: false, continue_nudge_prompt: 'Keep writing.' },
        power_user: { message_token_count_enabled: true },
      }),
    ).toEqual({
      userName: 'Bob',
      showThoughts: false,
      messageTokenCountEnabled: true,
      continueNudgePrompt: 'Keep writing.',
    });
  });

  it('falls back to username and keeps an intentionally empty nudge prompt', () => {
    const snapshot = parseServerSettings({
      username: 'Legacy',
      oai_settings: { continue_nudge_prompt: '', show_thoughts: '0' },
      power_user: { message_token_count_enabled: '1' },
    });
    expect(snapshot.userName).toBe('Legacy');
    expect(snapshot.showThoughts).toBe(false);
    expect(snapshot.messageTokenCountEnabled).toBe(true);
    expect(snapshot.continueNudgePrompt).toBe('');
  });
});

describe('settings patch builders', () => {
  it('targets the exact legacy keys', () => {
    expect(patchShowThoughts(false)).toEqual({ oai_settings: { show_thoughts: false } });
    expect(patchMessageTokenCount(true)).toEqual({
      power_user: { message_token_count_enabled: true },
    });
    expect(patchContinueNudgePrompt('next')).toEqual({
      oai_settings: { continue_nudge_prompt: 'next' },
    });
    expect(patchUserName('Bob')).toEqual({ name1: 'Bob', username: 'Bob' });
  });
});

describe('variables JSON parsing', () => {
  it('accepts a JSON object with nested values', () => {
    expect(parseVariablesJson('{"gold": 3, "items": ["a"], "nested": {"ok": true}}')).toEqual({
      ok: true,
      value: { gold: 3, items: ['a'], nested: { ok: true } },
    });
  });

  it('rejects invalid JSON and non-object roots', () => {
    expect(parseVariablesJson('')).toEqual({ ok: false, error: '请输入 JSON 对象，例如 {}。' });
    expect(parseVariablesJson('{bad')).toMatchObject({ ok: false });
    expect(parseVariablesJson('[]')).toMatchObject({ ok: false });
    expect(parseVariablesJson('null')).toEqual({
      ok: false,
      error: '全局变量必须是一个 JSON 对象（不能是数组、字符串或 null）。',
    });
    expect(parseVariablesJson('"text"')).toMatchObject({ ok: false });
  });
});
