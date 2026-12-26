import { describe, expect, it } from 'vitest';
import type { ActiveConnectionSummary, ConnectionProfile } from '@/generated';
import {
  buildModelsRequest,
  buildUpsertRequest,
  draftFromProfile,
  formatLatency,
  parseReasoningEffort,
  snapshotFromActive,
  type ConnectionProfileDraft,
} from './profileModel';

const profile: ConnectionProfile = {
  id: 'p1',
  name: ' Claude 主力 ',
  format: 'claude_messages',
  url: ' https://api.example.com/v1 ',
  model: ' claude-example ',
  reverse_proxy: ' https://proxy.example.com/v1 ',
  secret_id: 's1',
  reasoning_effort: 'high',
  show_thoughts: false,
  models_cache: ['claude-example', 'claude-opus'],
};

describe('connection profile draft helpers', () => {
  it('parses reasoning effort with an auto fallback', () => {
    expect(parseReasoningEffort('HIGH')).toBe('high');
    expect(parseReasoningEffort(null)).toBe('auto');
    expect(parseReasoningEffort('turbo')).toBe('auto');
  });

  it('drafts a profile with an empty write-only API key', () => {
    const draft = draftFromProfile(profile);
    expect(draft).toEqual({
      name: ' Claude 主力 ',
      format: 'claude_messages',
      url: ' https://api.example.com/v1 ',
      reverse_proxy: ' https://proxy.example.com/v1 ',
      model: ' claude-example ',
      api_key: '',
      secret_id: 's1',
      reasoning_effort: 'high',
      show_thoughts: false,
      models_cache: ['claude-example', 'claude-opus'],
    });
    expect(draftFromProfile(null).reasoning_effort).toBe('auto');
    expect(draftFromProfile(null).show_thoughts).toBe(true);
  });

  it('builds upsert bodies with trimmed fields and an optional API key', () => {
    const draft = draftFromProfile(profile);
    const withoutKey = buildUpsertRequest(draft, profile, false);
    expect(withoutKey).toEqual({
      id: 'p1',
      name: 'Claude 主力',
      format: 'claude_messages',
      url: 'https://api.example.com/v1',
      model: 'claude-example',
      reverse_proxy: 'https://proxy.example.com/v1',
      secret_id: 's1',
      reasoning_effort: 'high',
      show_thoughts: false,
      models_cache: ['claude-example', 'claude-opus'],
      activate: false,
    });
    expect('api_key' in withoutKey).toBe(false);

    const withKey = buildUpsertRequest({ ...draft, api_key: '  sk-new  ' }, null, true);
    expect(withKey.api_key).toBe('sk-new');
    expect(withKey.id).toBeUndefined();
    expect(withKey.activate).toBe(true);
  });

  it('builds model discovery requests; inline keys override bound secrets', () => {
    const draft: ConnectionProfileDraft = {
      ...draftFromProfile(profile),
      api_key: '  sk-inline ',
    };
    expect(buildModelsRequest(draft, 'p1')).toEqual({
      profile_id: 'p1',
      format: 'claude_messages',
      url: 'https://api.example.com/v1',
      reverse_proxy: 'https://proxy.example.com/v1',
      secret_id: '',
      api_key: 'sk-inline',
    });

    const bound = buildModelsRequest(draftFromProfile(profile), 'p1');
    expect(bound.secret_id).toBe('s1');
    expect(bound.api_key).toBeNull();
  });

  it('adapts the active summary and formats latency', () => {
    const active: ActiveConnectionSummary = {
      source: 'custom',
      format: 'gemini_interactions',
      url: 'https://generative.example',
      reverse_proxy: '',
      model: 'gemini-example',
      secret_id: 's1',
      preset: 'Default',
      reasoning_effort: 'low',
      show_thoughts: null,
    };
    expect(snapshotFromActive(active)).toEqual({
      source: 'custom',
      format: 'gemini_interactions',
      customUrl: 'https://generative.example',
      customModel: 'gemini-example',
      showThoughts: true,
      claudePromptCaching: false,
      reverseProxy: '',
    });
    expect(formatLatency(120)).toBe('120 ms');
  });
});
