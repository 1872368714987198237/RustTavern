import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactElement } from 'react';
import { PresetStudio } from './PresetStudio';

// The real `api.ts` against a stubbed `fetch`: these tests are about the request itself.
const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown) =>
  new Response(JSON.stringify(body), { status: 200, headers: { 'Content-Type': 'application/json' } });

const DOCUMENT = {
  name: 'Default',
  preset_type: 'openai',
  data: {
    openai_max_context: 8192,
    openai_max_tokens: 512,
    prompts: [{ identifier: 'main', name: 'Main', role: 'system', content: 'Hello' }],
    prompt_order: [{ character_id: 100001, order: [{ identifier: 'main', enabled: true }] }],
  },
};

const puts = () => fetchMock.mock.calls.filter(([, init]) => init?.method === 'PUT');
const lastPutBody = () => JSON.parse(String(puts().at(-1)?.[1]?.body)) as { prompts: { content: string }[] };

function renderStudio(ui: ReactElement) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}

const STUDIO = (
  <PresetStudio
    name="Default"
    presets={['Default']}
    onSelect={vi.fn()}
    onClose={vi.fn()}
    onNew={vi.fn()}
    onCopy={vi.fn()}
    onExport={vi.fn()}
    onImport={vi.fn()}
    onDelete={vi.fn()}
  />
);

beforeEach(() => {
  fetchMock.mockReset();
  fetchMock.mockImplementation(async (_input, init) =>
    jsonResponse(init?.method === 'PUT' ? { saved: true, name: 'Default' } : DOCUMENT),
  );
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('PresetStudio unload flush', () => {
  it('flushes pending edits with a keepalive request when the page is hidden or unloaded', async () => {
    renderStudio(STUDIO);
    const content = await screen.findByLabelText('提示词内容');

    // Nothing is dirty: leaving does not write.
    act(() => {
      window.dispatchEvent(new Event('pagehide'));
    });
    expect(puts()).toHaveLength(0);

    fireEvent.change(content, { target: { value: 'Last keystroke' } });
    const hidden = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    act(() => {
      document.dispatchEvent(new Event('visibilitychange'));
    });
    expect(puts()).toHaveLength(1);
    expect(puts()[0]?.[1]?.keepalive).toBe(true);
    expect(lastPutBody()).toMatchObject({ prompts: [{ content: 'Last keystroke' }] });

    // The same pending edit is not written a second time when the tab then closes.
    act(() => {
      window.dispatchEvent(new Event('pagehide'));
    });
    expect(puts()).toHaveLength(1);

    fireEvent.change(content, { target: { value: 'Another keystroke' } });
    act(() => {
      window.dispatchEvent(new Event('pagehide'));
    });
    expect(puts()).toHaveLength(2);
    expect(puts()[1]?.[1]?.keepalive).toBe(true);
    expect(lastPutBody()).toMatchObject({ prompts: [{ content: 'Another keystroke' }] });

    // Ordinary debounce saves stay plain requests, with their error handling and retry.
    hidden.mockReturnValue('visible');
    fireEvent.change(content, { target: { value: 'Debounced' } });
    await waitFor(() => expect(puts()).toHaveLength(3));
    expect(puts()[2]?.[1]?.keepalive).toBeUndefined();
  });

  it('still writes an edit made while an earlier save is in flight', async () => {
    const firstPut = Promise.withResolvers<void>();
    let putCount = 0;
    fetchMock.mockImplementation(async (_input, init) => {
      if (init?.method === 'PUT' && (putCount += 1) === 1) await firstPut.promise;
      return jsonResponse(init?.method === 'PUT' ? { saved: true, name: 'Default' } : DOCUMENT);
    });

    renderStudio(STUDIO);
    const content = await screen.findByLabelText('提示词内容');
    fireEvent.change(content, { target: { value: 'First' } });
    await waitFor(() => expect(puts()).toHaveLength(1));

    fireEvent.change(content, { target: { value: 'Second' } });
    firstPut.resolve();
    await waitFor(() => expect(puts()).toHaveLength(2));
    expect(lastPutBody()).toMatchObject({ prompts: [{ content: 'Second' }] });
  });
});
