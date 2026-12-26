import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PromptInspectDrawer } from './PromptInspectDrawer';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

function renderDrawer(open = true) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <PromptInspectDrawer
        open={open}
        onClose={vi.fn()}
        character="Alice"
        chat="Story.jsonl"
        userName="Bob"
        preset="Default"
      />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => vi.unstubAllGlobals());

describe('PromptInspectDrawer', () => {
  it('shows assembled prompt messages and token summary', async () => {
    fetchMock.mockImplementation(async () =>
      jsonResponse({
        messages: [
          { role: 'system', content: 'You are Alice.', source: 'main' },
          { role: 'user', content: 'Hello there', name: 'Bob', source: 'chat' },
        ],
        total_tokens: 42,
        budget_left: 7,
        history_sent: 1,
        history_dropped: 2,
        counting: 'tokenizer',
        preset: 'Default',
        generation_type: 'normal',
      }),
    );

    renderDrawer();

    expect(await screen.findByRole('heading', { name: '提示词检查' })).toBeInTheDocument();
    expect(await screen.findByText('42 tokens')).toBeInTheDocument();
    expect(screen.getByText('预算剩余 7')).toBeInTheDocument();
    expect(screen.getByText('计数：tokenizer')).toBeInTheDocument();
    expect(screen.getByText(/发送 1 条/)).toBeInTheDocument();
    expect(screen.getByText(/丢弃 2 条/)).toBeInTheDocument();
    expect(screen.getByText('You are Alice.')).toBeInTheDocument();
    expect(screen.getByText('Hello there')).toBeInTheDocument();
    expect(screen.getByText('system')).toBeInTheDocument();

    const body = JSON.parse(String(fetchMock.mock.calls[0]?.[1]?.body));
    expect(body).toEqual({
      character: 'Alice',
      chat: 'Story.jsonl',
      user_name: 'Bob',
      preset: 'Default',
      generation_type: 'normal',
    });
  });

  it('shows an error state and retries', async () => {
    fetchMock
      .mockImplementationOnce(async () =>
        jsonResponse({ error: { code: 'upstream_failure', message: 'assemble failed' } }, 502),
      )
      .mockImplementationOnce(async () =>
        jsonResponse({ messages: [], total_tokens: 5, budget_left: 100 }),
      );

    renderDrawer();

    expect(await screen.findByText('提示词组装失败')).toBeInTheDocument();
    expect(screen.getByText('assemble failed')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '重试' }));
    await waitFor(() => expect(screen.getByText('5 tokens')).toBeInTheDocument());
  });

  it('does not fetch while closed', () => {
    fetchMock.mockImplementation(async () => jsonResponse({ messages: [], total_tokens: 0, budget_left: 0 }));
    renderDrawer(false);
    expect(fetchMock).not.toHaveBeenCalled();
  });
});
