import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useChatStore } from '@/features/chat';
import type { Group } from '@/generated';
import { useUiStore, useToastStore } from '@/shared/model/uiStore';
import CharactersPage from './CharactersPage';

const fetchMock = vi.fn<typeof fetch>();
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

const CHARACTERS = [
  { name: '爱丽丝', avatar: 'alice.png', tags: [] },
  { name: '鲍勃', avatar: 'bob.png', tags: [] },
];

const GROUP: Group = {
  id: 'g1',
  name: '茶话会',
  members: ['alice.png', 'bob.png'],
  avatar_url: null,
  allow_self_responses: false,
  activation_strategy: 0,
  generation_mode: 0,
  disabled_members: [],
  chat_metadata: {},
  fav: false,
  chat_id: 'chat-1',
  chats: [],
  auto_mode_delay: 5,
  generation_mode_join_prefix: '',
  generation_mode_join_suffix: '',
  hideMutedSprites: false,
  past_metadata: {},
};

function renderPage() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return render(
    <QueryClientProvider client={client}>
      <CharactersPage />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  window.history.replaceState(null, '', '#/characters');
  useUiStore.setState({ route: '/characters' });
  useChatStore.setState({
    activeCharacter: null,
    activeChatFile: null,
    activeChat: null,
    streaming: null,
  });
  useToastStore.setState({ toasts: [] });
  fetchMock.mockReset();
  fetchMock.mockImplementation(async (input) => {
    const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
    if (url === '/api/v1/characters') return json(CHARACTERS);
    if (url === '/api/v1/groups') return json([GROUP]);
    return json({ error: { code: 'not_found', message: url } }, 404);
  });
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
  window.history.replaceState(null, '', '/');
});

describe('CharactersPage', () => {
  it('switches between 角色卡 and 群聊 tabs and enters a group by selecting its first member', async () => {
    renderPage();

    const cardsLink = screen.getByRole('link', { name: '角色卡' });
    const groupsLink = screen.getByRole('link', { name: '群聊' });
    expect(cardsLink).toHaveAttribute('aria-current', 'page');
    expect(await screen.findByRole('button', { name: '查看 爱丽丝' })).toBeInTheDocument();

    fireEvent.click(groupsLink);
    window.location.hash = '#/characters/groups';
    useUiStore.setState({ route: '/characters/groups' });
    await waitFor(() => expect(groupsLink).toHaveAttribute('aria-current', 'page'));
    expect(cardsLink).not.toHaveAttribute('aria-current', 'page');
    expect(await screen.findByText('茶话会')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '查看 爱丽丝' })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '进入群聊 茶话会' }));

    expect(useChatStore.getState().activeCharacter).toBe('爱丽丝');
    expect(useChatStore.getState().activeChatFile).toBeNull();
    expect(window.location.hash).toBe('#/chat');
    await waitFor(() => expect(useUiStore.getState().route).toBe('/chat'));
    expect(useToastStore.getState().toasts).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ kind: 'info', title: '已进入群聊', description: '茶话会' }),
      ]),
    );
  });
});
