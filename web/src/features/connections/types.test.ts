import { describe, expect, it } from 'vitest';
import {
  activeConnectionKey,
  buildConnectionPatch,
  connectionStatus,
  endpointHint,
  endpointPreview,
  formatRatio,
  isActiveFormat,
  parseApiFormat,
  parseCalibrations,
  parseConnectionSnapshot,
  type ConnectionSnapshot,
} from './types';

const fullSillytavern = {
  oai_settings: {
    chat_completion_source: 'custom',
    custom_api_format: 'claude_messages',
    custom_url: 'https://api.example.com/v1',
    custom_model: 'claude-example',
    show_thoughts: false,
    custom_claude_prompt_caching: true,
    reverse_proxy: 'https://proxy.example.com/v1',
  },
};

describe('connection snapshot parsing', () => {
  it('reads the Custom connection fields with legacy defaults', () => {
    expect(parseConnectionSnapshot(fullSillytavern)).toEqual({
      source: 'custom',
      format: 'claude_messages',
      customUrl: 'https://api.example.com/v1',
      customModel: 'claude-example',
      showThoughts: false,
      claudePromptCaching: true,
      reverseProxy: 'https://proxy.example.com/v1',
    });
    expect(parseConnectionSnapshot({})).toEqual({
      source: '',
      format: 'openai_compat',
      customUrl: '',
      customModel: '',
      showThoughts: true,
      claudePromptCaching: false,
      reverseProxy: '',
    });
  });

  it('falls back to openai_compat for unknown formats and reads string flags', () => {
    expect(parseApiFormat('nope')).toBe('openai_compat');
    expect(parseApiFormat('gemini_interactions')).toBe('gemini_interactions');
    const snapshot = parseConnectionSnapshot({
      oai_settings: {
        custom_api_format: 'openai_responses',
        show_thoughts: 'false',
        custom_claude_prompt_caching: '1',
      },
    });
    expect(snapshot.format).toBe('openai_responses');
    expect(snapshot.showThoughts).toBe(false);
    expect(snapshot.claudePromptCaching).toBe(true);
  });
});

describe('connection status and patches', () => {
  const snapshot = parseConnectionSnapshot(fullSillytavern);

  it('marks only the active custom format ready when endpoint and model are set', () => {
    expect(isActiveFormat(snapshot, 'claude_messages')).toBe(true);
    expect(isActiveFormat(snapshot, 'openai_compat')).toBe(false);
    expect(connectionStatus(snapshot, 'claude_messages')).toBe('ready');
    expect(connectionStatus(snapshot, 'openai_compat')).toBe('inactive');

    const incomplete = parseConnectionSnapshot({ oai_settings: { chat_completion_source: 'custom' } });
    expect(connectionStatus(incomplete, 'openai_compat')).toBe('incomplete');

    const otherSource = parseConnectionSnapshot({
      oai_settings: { ...fullSillytavern.oai_settings, chat_completion_source: 'openai' },
    });
    expect(connectionStatus(otherSource, 'claude_messages')).toBe('inactive');
  });

  it('builds a Custom patch and forces Claude caching off for other formats', () => {
    const claudePatch = buildConnectionPatch({
      custom_url: '  https://api.example.com/v1  ',
      custom_model: ' claude-example ',
      custom_api_format: 'claude_messages',
      show_thoughts: false,
      custom_claude_prompt_caching: true,
    });
    expect(claudePatch).toEqual({
      oai_settings: {
        chat_completion_source: 'custom',
        custom_url: 'https://api.example.com/v1',
        custom_model: 'claude-example',
        custom_api_format: 'claude_messages',
        show_thoughts: false,
        custom_claude_prompt_caching: true,
      },
    });

    const responsesPatch = buildConnectionPatch({
      custom_url: 'https://api.example.com/v1',
      custom_model: 'gpt-example',
      custom_api_format: 'openai_responses',
      show_thoughts: true,
      custom_claude_prompt_caching: true,
    });
    expect(responsesPatch.oai_settings.custom_claude_prompt_caching).toBe(false);
    expect(responsesPatch.oai_settings.chat_completion_source).toBe('custom');
    expect(Object.keys(responsesPatch.oai_settings)).not.toContain('api_key');
  });
});

describe('endpoint preview', () => {
  it('appends the suffix for each locked format', () => {
    expect(endpointPreview('https://api.example.com/v1/', 'openai_compat')).toBe(
      'https://api.example.com/v1/chat/completions',
    );
    expect(endpointPreview('https://api.example.com/v1', 'openai_responses')).toBe(
      'https://api.example.com/v1/responses',
    );
    expect(endpointPreview('https://api.example.com/v1', 'claude_messages')).toBe(
      'https://api.example.com/v1/messages',
    );
    expect(endpointPreview('', 'openai_compat')).toBe('未配置端点');
  });

  it('adds /v1beta for Gemini when the base has no version segment', () => {
    expect(endpointPreview('https://generative.example', 'gemini_interactions')).toBe(
      'https://generative.example/v1beta/interactions',
    );
    expect(endpointPreview('https://generative.example/v1beta/', 'gemini_interactions')).toBe(
      'https://generative.example/v1beta/interactions',
    );
    expect(endpointHint('https://generative.example', 'gemini_interactions')).toContain('/v1beta');
    expect(endpointHint('https://api.example.com/v1', 'openai_compat')).toBeNull();
    expect(endpointHint('https://api.example.com', 'openai_compat')).toContain('/v1');
  });
});

describe('token calibration', () => {
  const snapshot: ConnectionSnapshot = parseConnectionSnapshot(fullSillytavern);

  it('derives the backend connection key with reverse proxy fallback', () => {
    expect(activeConnectionKey(snapshot)).toBe('custom|claude-example|https://api.example.com/v1');
    const proxied = parseConnectionSnapshot({
      oai_settings: { custom_url: '', reverse_proxy: ' https://proxy.example.com/v1 ', custom_model: 'm' },
    });
    expect(activeConnectionKey(proxied)).toBe('custom|m|https://proxy.example.com/v1');
  });

  it('parses stored ratios, clamps them, marks the active entry and skips damaged rows', () => {
    const activeKey = activeConnectionKey(snapshot);
    const entries = parseCalibrations(
      {
        xTauritavern: {
          tokenCalibration: {
            'custom|other|https://other.example/v1': { ratio: 9, samples: 2 },
            [activeKey]: { ratio: 1.25, samples: 3 },
            'custom|zero|': { ratio: 1, samples: 0 },
            'custom|bad|': { ratio: 0, samples: 2 },
            'custom|junk|': 'nope',
          },
        },
      },
      snapshot,
    );
    expect(entries).toEqual([
      { key: activeKey, ratio: 1.25, samples: 3, active: true },
      { key: 'custom|other|https://other.example/v1', ratio: 4, samples: 2, active: false },
    ]);
    expect(formatRatio(1.25)).toBe('1.25×');
    expect(parseCalibrations({}, snapshot)).toEqual([]);
  });
});
