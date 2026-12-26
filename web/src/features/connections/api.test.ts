import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  activateConnectionProfile,
  createSecret,
  deleteConnectionProfile,
  deleteSecret,
  fetchConnectionModels,
  getConnectionsOverview,
  listSecrets,
  quickSwitchConnection,
  updateConnectionProfile,
  upsertConnectionProfile,
} from './api';

const fetchMock = vi.fn<typeof fetch>();

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

function lastCall(): { url: string; init: RequestInit | undefined } {
  const call = fetchMock.mock.calls.at(-1);
  if (!call) throw new Error('fetch was not called');
  const [input, init] = call;
  const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
  return { url, init };
}

beforeEach(() => {
  fetchMock.mockReset();
  fetchMock.mockImplementation(async () => json({}));
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('connections api endpoints', () => {
  it('maps profile list, upsert, update, delete and activate routes', async () => {
    await getConnectionsOverview();
    expect(lastCall().url).toBe('/api/v1/connections');
    expect(lastCall().init?.method).toBe('GET');

    await upsertConnectionProfile({ name: 'A', format: 'openai_compat', url: 'u', model: 'm' });
    expect(lastCall().url).toBe('/api/v1/connections/profiles');
    expect(lastCall().init?.method).toBe('POST');
    expect(JSON.parse(String(lastCall().init?.body))).toEqual({
      name: 'A',
      format: 'openai_compat',
      url: 'u',
      model: 'm',
    });

    await updateConnectionProfile('p 1', { name: 'B', format: 'claude_messages', url: 'u', model: 'm' });
    expect(lastCall().url).toBe('/api/v1/connections/profiles/p%201');
    expect(lastCall().init?.method).toBe('PUT');

    await deleteConnectionProfile('p1');
    expect(lastCall().url).toBe('/api/v1/connections/profiles/p1');
    expect(lastCall().init?.method).toBe('DELETE');

    await activateConnectionProfile('p1');
    expect(lastCall().url).toBe('/api/v1/connections/profiles/p1/activate');
    expect(lastCall().init?.method).toBe('POST');
  });

  it('maps quick-switch and model discovery routes', async () => {
    await quickSwitchConnection({ profile_id: 'p1', model: 'm2' });
    expect(lastCall().url).toBe('/api/v1/connections/quick-switch');
    expect(lastCall().init?.method).toBe('POST');
    expect(JSON.parse(String(lastCall().init?.body))).toEqual({ profile_id: 'p1', model: 'm2' });

    await fetchConnectionModels({ profile_id: 'p1', format: 'claude_messages' });
    expect(lastCall().url).toBe('/api/v1/connections/models');
    expect(lastCall().init?.method).toBe('POST');
    expect(JSON.parse(String(lastCall().init?.body))).toEqual({
      profile_id: 'p1',
      format: 'claude_messages',
    });
  });

  it('maps secret list, create and delete routes', async () => {
    await listSecrets();
    expect(lastCall().url).toBe('/api/v1/secrets?key=api_key_custom');
    expect(lastCall().init?.method).toBe('GET');

    await listSecrets('custom_key');
    expect(lastCall().url).toBe('/api/v1/secrets?key=custom_key');

    await createSecret({ value: 'sk-test', label: '主力' });
    expect(lastCall().url).toBe('/api/v1/secrets');
    expect(lastCall().init?.method).toBe('POST');
    expect(JSON.parse(String(lastCall().init?.body))).toEqual({ value: 'sk-test', label: '主力' });

    await deleteSecret('api_key_custom', 's1');
    expect(lastCall().url).toBe('/api/v1/secrets/api_key_custom/s1');
    expect(lastCall().init?.method).toBe('DELETE');
  });
});
