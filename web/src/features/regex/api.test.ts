import { afterEach, describe, expect, it, vi } from 'vitest';
import { applyRegex, getSettings, patchSettings } from './api';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

afterEach(() => vi.unstubAllGlobals());

describe('regex feature api', () => {
  it('posts the apply request to /api/v1/regex/apply with CSRF header', async () => {
    fetchMock.mockResolvedValue(
      jsonResponse({
        text: 'Hi world',
        changed: true,
        runs: [{ name: 'Greeting', state: 'applied', detail: { replacements: 1 } }],
        sources: { global: 1, preset: 0, character: 0 },
        malformed: 0,
      }),
    );
    vi.stubGlobal('fetch', fetchMock);

    const request = {
      text: 'Hello world',
      placement: 'ai_output' as const,
      target: 'display' as const,
      depth: 0,
      streaming: false,
    };
    await expect(applyRegex(request)).resolves.toMatchObject({ text: 'Hi world', changed: true });

    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe('/api/v1/regex/apply');
    expect(init?.method).toBe('POST');
    expect(new Headers(init?.headers).get('x-tt-invoke')).toBe('1');
    expect(JSON.parse(String(init?.body))).toEqual(request);
  });

  it('wraps settings patches in the API patch envelope', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ rusttavern: {}, sillytavern: {}, revision: {} }));
    vi.stubGlobal('fetch', fetchMock);

    await patchSettings({ extension_settings: { regex: [] } });
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe('/api/v1/settings');
    expect(init?.method).toBe('PATCH');
    expect(JSON.parse(String(init?.body))).toEqual({ patch: { extension_settings: { regex: [] } } });
  });

  it('reads settings with GET and no write header', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ rusttavern: {}, sillytavern: {}, revision: {} }));
    vi.stubGlobal('fetch', fetchMock);

    await getSettings();
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe('/api/v1/settings');
    expect(init?.method).toBe('GET');
    expect(new Headers(init?.headers).has('x-tt-invoke')).toBe(false);
  });
});
