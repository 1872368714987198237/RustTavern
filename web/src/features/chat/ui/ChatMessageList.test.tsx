import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ChatMessage } from '@/entities/chat';
import { useChatStore } from '../model/chatStore';
import { ChatMessageList, type ChatMessageListProps } from './ChatMessageList';

const fetchMock = vi.fn<typeof fetch>();

const messages: ChatMessage[] = [
  { name: 'Alice', is_user: false, is_system: false, send_date: 't1', mes: 'first message' },
  { name: 'Bob', is_user: true, is_system: false, send_date: 't2', mes: 'second message' },
  { name: 'Alice', is_user: false, is_system: false, send_date: 't3', mes: 'third message' },
];

function renderList(overrides: Partial<ChatMessageListProps> = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const props: ChatMessageListProps = {
    character: 'Alice',
    chatFileName: 'Story.jsonl',
    messages,
    ...overrides,
  };
  return render(
    <QueryClientProvider client={client}>
      <ChatMessageList {...props} />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  fetchMock.mockReset();
  fetchMock.mockImplementation(async (_input, init) => {
    const body = init?.body ? (JSON.parse(String(init.body)) as { text: string }) : { text: '' };
    return new Response(
      JSON.stringify({
        html: `<p>rendered ${body.text}</p>`,
        text: body.text,
        changed: false,
        runs: [],
        malformed: 0,
        rules_applied: true,
      }),
      { status: 200, headers: { 'Content-Type': 'application/json' } },
    );
  });
  vi.stubGlobal('fetch', fetchMock);
  useChatStore.setState({
    activeCharacter: null,
    activeChatFile: null,
    activeChat: null,
    streaming: null,
  });
});

afterEach(() => vi.unstubAllGlobals());

describe('ChatMessageList', () => {
  it('virtualizes and renders messages as backend HTML', async () => {
    renderList();

    expect(screen.getByRole('log', { name: '消息列表' })).toBeInTheDocument();
    expect(await screen.findByText('rendered first message')).toBeInTheDocument();
    expect(await screen.findByText('rendered second message')).toBeInTheDocument();
    expect(await screen.findByText('rendered third message')).toBeInTheDocument();
  });

  it('shows an empty state when there are no messages', () => {
    renderList({ messages: [] });
    expect(screen.getByText('还没有消息')).toBeInTheDocument();
  });

  it('renders a streaming row subscribed to store updates', async () => {
    const renderHtmlBlock = vi.fn(({ html, messageId, blockIndex }) => (
      <div data-testid="stream-statusbar" data-message={messageId} data-block={blockIndex}>
        {html}
      </div>
    ));
    renderList({ renderHtmlBlock });

    act(() => {
      useChatStore.getState().startStreaming({
        generationId: 'gen-1',
        streamId: 'gen-1',
        operation: 'normal',
        character: 'Alice',
        chat: 'Story.jsonl',
        targetIndex: 3,
        replaceExisting: false,
      });
      useChatStore.getState().applyDelta('streaming text');
    });

    expect(await screen.findByText('streaming text')).toBeInTheDocument();

    act(() => {
      useChatStore.getState().applyHtml(
        '<p>streamed html</p><pre data-render="html"><code>&lt;b&gt;live&lt;/b&gt;</code></pre>',
        'streamed html',
        false,
      );
    });

    expect(await screen.findByText('streamed html')).toBeInTheDocument();
    await waitFor(() =>
      expect(renderHtmlBlock).toHaveBeenCalledWith({
        html: '<b>live</b>',
        messageId: 3,
        blockIndex: 0,
      }),
    );
    expect(screen.getByTestId('stream-statusbar')).toHaveTextContent('<b>live</b>');
  });

  it('replaces the targeted last assistant row while regenerating', async () => {
    renderList();

    act(() => {
      useChatStore.getState().startStreaming({
        generationId: 'gen-2',
        streamId: 'gen-2',
        operation: 'regenerate',
        character: 'Alice',
        chat: 'Story.jsonl',
        targetIndex: 2,
        replaceExisting: true,
      });
      useChatStore.getState().applyDelta('regenerated text');
    });

    expect(await screen.findByText('regenerated text')).toBeInTheDocument();
    expect(screen.queryByText('rendered third message')).not.toBeInTheDocument();
    expect(await screen.findByText('rendered first message')).toBeInTheDocument();
  });

  it('keeps the same DOM node when earlier messages are prepended (stable message_id key)', async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const first: ChatMessage = { ...messages[0]!, message_id: 'msg-1' };
    const older: ChatMessage = { ...messages[1]!, mes: 'older message', message_id: 'msg-0' };
    const view = render(
      <QueryClientProvider client={client}>
        <ChatMessageList character="Alice" chatFileName="Story.jsonl" messages={[first]} />
      </QueryClientProvider>,
    );

    const initialNode = (await screen.findByText('rendered first message')).closest('article');
    expect(initialNode).not.toBeNull();

    view.rerender(
      <QueryClientProvider client={client}>
        <ChatMessageList character="Alice" chatFileName="Story.jsonl" messages={[older, first]} />
      </QueryClientProvider>,
    );

    expect(await screen.findByText('rendered older message')).toBeInTheDocument();
    expect(screen.getByText('rendered first message').closest('article')).toBe(initialNode);
  });

  it('renders a load-earlier button when has_more is true', async () => {
    const onLoadEarlier = vi.fn();
    renderList({ hasMore: true, remainingCount: 12, onLoadEarlier });

    const button = await screen.findByRole('button', { name: '加载更早消息（还有 12 条）' });
    fireEvent.click(button);
    expect(onLoadEarlier).toHaveBeenCalledTimes(1);
  });

  it('shows a loading label while fetching earlier messages', async () => {
    renderList({ hasMore: true, remainingCount: 3, loadingEarlier: true, onLoadEarlier: vi.fn() });
    expect(await screen.findByRole('button', { name: '正在加载更早消息…' })).toBeDisabled();
  });
});
