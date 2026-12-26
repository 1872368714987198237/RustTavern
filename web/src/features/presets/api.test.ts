import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { deletePreset, getPreset, listPresets, previewWorldInfoActivation, savePreset, savePresetKeepalive } from './api';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => vi.unstubAllGlobals());

describe('presets api', () => {
  it('lists preset names for a kind', async () => {
    fetchMock.mockResolvedValue(jsonResponse(['Default', '角色扮演']));

    await expect(listPresets('chat_completion')).resolves.toEqual(['Default', '角色扮演']);
    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/presets/chat_completion');
    expect(fetchMock.mock.calls[0]?.[1]?.method).toBe('GET');
  });

  it('gets a preset document and preserves its raw data object', async () => {
    fetchMock.mockResolvedValue(
      jsonResponse({
        name: 'Default',
        preset_type: 'openai',
        data: { temperature: 0.8, prompts: [] },
      }),
    );

    const preset = await getPreset('chat_completion', 'My Preset');
    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/presets/chat_completion/My%20Preset');
    expect(preset).toEqual({
      name: 'Default',
      presetType: 'chat_completion',
      data: { temperature: 0.8, prompts: [] },
    });
  });

  it('puts the preset data object directly as the body', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ saved: true, name: 'My Preset' }));
    const data = { temperature: 0.5, prompts: [{ identifier: 'main', content: 'Hi' }] };

    await expect(savePreset('chat_completion', 'My Preset', data)).resolves.toEqual({
      saved: true,
      name: 'My Preset',
    });

    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe('/api/v1/presets/chat_completion/My%20Preset');
    expect(init?.method).toBe('PUT');
    expect(new Headers(init?.headers).get('x-tt-invoke')).toBe('1');
    expect(JSON.parse(String(init?.body))).toEqual(data);
  });

  it('deletes a preset by kind and encoded name', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ deleted: true }));

    await expect(deletePreset('reasoning', 'Think XML')).resolves.toEqual({ deleted: true });

    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe('/api/v1/presets/reasoning/Think%20XML');
    expect(init?.method).toBe('DELETE');
  });

  it('rejects a preset response without a data object', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ name: 'Broken', data: [] }));
    await expect(getPreset('sysprompt', 'Broken')).rejects.toThrow();
  });

  it('sends an unload flush as a keepalive request', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ saved: true, name: 'My Preset' }));
    const data = { prompts: [{ identifier: 'main', content: 'Hi' }] };

    await expect(savePresetKeepalive('chat_completion', 'My Preset', data)).resolves.toEqual({
      saved: true,
      name: 'My Preset',
    });

    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe('/api/v1/presets/chat_completion/My%20Preset');
    expect(init?.method).toBe('PUT');
    expect(init?.keepalive).toBe(true);
    expect(new Headers(init?.headers).get('x-tt-invoke')).toBe('1');
    expect(new Headers(init?.headers).get('X-RT-Client-Id')).toBeTruthy();
    expect(JSON.parse(String(init?.body))).toEqual(data);
  });

  it('surfaces the server reason when a keepalive save is refused', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ error: { code: 'io_error', message: '磁盘已满' } }, 500));
    await expect(savePresetKeepalive('chat_completion', 'My Preset', {})).rejects.toMatchObject({
      status: 500,
      code: 'io_error',
      message: '磁盘已满',
    });
  });

  it('scans the sample text for world info and lists the reports with their tokens', async () => {
    // A fresh `Response` per call: a body can be read only once.
    fetchMock.mockImplementation(async () =>
      jsonResponse({
        settings: {},
        entries_in_scope: 2,
        budget_overflowed: false,
        activated: [{ world: '设定', uid: 0, comment: '战斗规则', content: '战斗时先判定先攻。', order: 10, position: 'at_depth' }],
        entry_reports: [
          { world: '设定', uid: 0, comment: '战斗规则', keys: ['战斗'], constant: false, activated: true, skip_reason: null, matched_keys: ['战斗'], position: 'at_depth', depth: 4, content: '战斗时先判定先攻。' },
          { world: '角色', uid: 0, comment: '', keys: ['王都'], constant: false, activated: false, skip_reason: 'no keys matched', matched_keys: [], position: 'after', depth: 0, content: '王都的城墙' },
        ],
      }),
    );

    const preview = await previewWorldInfoActivation('今晚战斗开始', 8192);

    const [url, init] = fetchMock.mock.calls[0] ?? [];
    expect(url).toBe('/api/v1/worldinfo/activate');
    expect(init?.method).toBe('POST');
    expect(new Headers(init?.headers).get('x-tt-invoke')).toBe('1');
    expect(JSON.parse(String(init?.body))).toEqual({ messages: ['今晚战斗开始'], max_context: 8192 });
    expect(preview).toMatchObject({ entriesInScope: 2, budgetOverflowed: false, activatedTokens: 7 });
    expect(preview.reports.map((report) => [report.activated, report.matchedKeys, report.skipReason, report.tokens])).toEqual([
      [true, ['战斗'], null, 7],
      [false, [], 'no keys matched', 4],
    ]);

    // Without a limit the scan budgets against the model's context on the server.
    await previewWorldInfoActivation('没有上限');
    expect(JSON.parse(String(fetchMock.mock.calls[1]?.[1]?.body))).toEqual({ messages: ['没有上限'] });
  });
});
