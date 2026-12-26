import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ChatMetadata } from '@/entities/chat';
import { ChatPromptOverridesSection } from './ChatPromptOverridesSection';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown) =>
  new Response(JSON.stringify(body), {
    status: 200,
    headers: { 'Content-Type': 'application/json' },
  });

beforeEach(() => {
  fetchMock.mockReset();
  fetchMock.mockImplementation(async () =>
    jsonResponse({
      counting: 'estimate',
      preset: 'Default',
      generation_type: 'normal',
      calibration: { ratio: 1, samples: 0 },
      breakdown: {},
      preset_entries: [
        {
          identifier: 'entry-1',
          name: '主提示',
          role: 'system',
          enabled: true,
          activated: true,
          skip_reason: null,
          injection_position: 0,
          injection_depth: 4,
          token_count: 10,
          content_preview: 'hi',
        },
      ],
      world_info_entries: [],
      macro_effects: [],
      regex_effects: [],
      wire_payload_preview: [],
      messages: [],
      token_counts: {},
      total_tokens: 10,
      budget_left: 90,
      parts: [],
      history_sent: 0,
      history_dropped: 0,
      examples_sent: 0,
    }),
  );
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => vi.unstubAllGlobals());

describe('ChatPromptOverridesSection', () => {
  it('writes and clears per-chat prompt overrides without touching the preset', async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const onSaveMetadata = vi.fn(async (_metadata: ChatMetadata) => true);
    const view = render(
      <QueryClientProvider client={client}>
        <ChatPromptOverridesSection
          character="Alice"
          chat="Story.jsonl"
          metadata={{}}
          onSaveMetadata={onSaveMetadata}
        />
      </QueryClientProvider>,
    );

    const toggle = await screen.findByRole('switch', { name: '主提示 本对话启用' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(toggle);

    await waitFor(() => expect(onSaveMetadata).toHaveBeenCalledTimes(1));
    expect(onSaveMetadata.mock.calls[0]?.[0]).toEqual({
      extensions: { rusttavern: { prompt_overrides: [{ identifier: 'entry-1', enabled: false }] } },
    });
    const nextMetadata = onSaveMetadata.mock.calls[0]![0];

    view.rerender(
      <QueryClientProvider client={client}>
        <ChatPromptOverridesSection
          character="Alice"
          chat="Story.jsonl"
          metadata={nextMetadata}
          onSaveMetadata={onSaveMetadata}
        />
      </QueryClientProvider>,
    );
    expect(await screen.findByText('本对话')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '恢复 主提示 全局值' }));

    await waitFor(() => expect(onSaveMetadata).toHaveBeenCalledTimes(2));
    expect(onSaveMetadata.mock.calls[1]?.[0]).toEqual({
      extensions: { rusttavern: { prompt_overrides: [] } },
    });
  });
});
