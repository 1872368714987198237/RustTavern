import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { deletePreset, getPreset, listPresets, savePreset } from './api';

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
});
