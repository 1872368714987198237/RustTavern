import { afterEach, describe, expect, it, vi } from 'vitest';
import { getHealth, getVariables, patchSettings, putGlobalVariables } from './api';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

afterEach(() => vi.unstubAllGlobals());

describe('settings feature api', () => {
  it('reads health as plain text and maps failures to offline', async () => {
    vi.stubGlobal('fetch', fetchMock);
    fetchMock.mockResolvedValueOnce(new Response('ok', { status: 200 }));
    await expect(getHealth()).resolves.toBe(true);
    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/health');

    fetchMock.mockResolvedValueOnce(new Response('no', { status: 200 }));
    await expect(getHealth()).resolves.toBe(false);

    fetchMock.mockResolvedValueOnce(new Response('down', { status: 503 }));
    await expect(getHealth()).resolves.toBe(false);

    fetchMock.mockRejectedValueOnce(new TypeError('Failed to fetch'));
    await expect(getHealth()).resolves.toBe(false);
  });

  it('patches settings inside the patch envelope', async () => {
    fetchMock.mockResolvedValue(jsonResponse({ rusttavern: {}, sillytavern: {}, revision: {} }));
    vi.stubGlobal('fetch', fetchMock);

    await patchSettings({ name1: 'Bob' });
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe('/api/v1/settings');
    expect(init?.method).toBe('PATCH');
    expect(new Headers(init?.headers).get('x-tt-invoke')).toBe('1');
    expect(JSON.parse(String(init?.body))).toEqual({ patch: { name1: 'Bob' } });
  });

  it('reads and replaces global variables through /api/v1/variables', async () => {
    vi.stubGlobal('fetch', fetchMock);
    fetchMock.mockResolvedValueOnce(jsonResponse({ local: {}, global: { gold: 3 } }));
    await expect(getVariables()).resolves.toEqual({ local: {}, global: { gold: 3 } });
    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/variables');

    fetchMock.mockResolvedValueOnce(jsonResponse({ local: {}, global: { gold: 4 } }));
    await expect(putGlobalVariables({ gold: 4 })).resolves.toEqual({ local: {}, global: { gold: 4 } });
    const [url, init] = fetchMock.mock.calls[1]!;
    expect(url).toBe('/api/v1/variables');
    expect(init?.method).toBe('PUT');
    expect(new Headers(init?.headers).get('x-tt-invoke')).toBe('1');
    expect(JSON.parse(String(init?.body))).toEqual({ global: { gold: 4 } });
  });
});
