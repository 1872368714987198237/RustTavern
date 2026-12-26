import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ChatSidebarList } from './ChatSidebarList';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

function renderList(onSelect = vi.fn(), onNewChat = vi.fn()) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <ChatSidebarList
        character="Alice"
        activeFileName="Story.jsonl"
        onSelect={onSelect}
        onNewChat={onNewChat}
      />
    </QueryClientProvider>,
  );
  return { onSelect, onNewChat };
}

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => vi.unstubAllGlobals());

describe('ChatSidebarList', () => {
  it('lists chats and selects a row', async () => {
    fetchMock.mockImplementation(async () =>
      jsonResponse([
        {
          character_name: 'Alice',
          file_name: 'Story.jsonl',
          message_count: 4,
          preview: 'The story so far',
          date: 1700000000000,
        },
      ]),
    );

    const { onSelect, onNewChat } = renderList();

    expect(await screen.findByText('Story')).toBeInTheDocument();
    expect(screen.getByText('The story so far')).toBeInTheDocument();
    expect(screen.getByText('4 条')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: /Story/ }));
    expect(onSelect).toHaveBeenCalledWith('Story.jsonl');

    fireEvent.click(screen.getByRole('button', { name: '新建对话' }));
    expect(onNewChat).toHaveBeenCalledTimes(1);
    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/v1/chats?character=Alice');
  });

  it('shows an empty state and offers to create a chat', async () => {
    fetchMock.mockImplementation(async () => jsonResponse([]));
    const { onNewChat } = renderList();

    expect(await screen.findByText('还没有聊天')).toBeInTheDocument();
    fireEvent.click(screen.getAllByRole('button', { name: /新建对话/ })[0]!);
    expect(onNewChat).toHaveBeenCalledTimes(1);
  });

  it('recovers from a failed list request with retry', async () => {
    fetchMock
      .mockImplementationOnce(async () =>
        jsonResponse({ error: { code: 'internal', message: 'list failed' } }, 500),
      )
      .mockImplementationOnce(async () =>
        jsonResponse([
          { character_name: 'Alice', file_name: 'Recovered.jsonl', message_count: 1, preview: 'ok' },
        ]),
      );

    renderList();

    expect(await screen.findByText('聊天列表加载失败')).toBeInTheDocument();
    expect(screen.getByText('list failed')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '重试' }));
    await waitFor(() => expect(screen.getByText('Recovered')).toBeInTheDocument());
  });
});
