import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useChatStore } from '@/features/chat';
import { usePrefsStore, useToastStore } from '@/shared/model/uiStore';
import { CommandPalette, OPEN_COMMAND_PALETTE_EVENT, type CommandPaletteProps } from './CommandPalette';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

const CHARACTERS = [
  {
    name: 'Alice',
    avatar: 'alice.png',
    tags: ['向导'],
    creator_notes: '荷官',
  },
  {
    name: 'Bob',
    avatar: '',
    tags: [],
    description: '牌桌对面的人',
  },
];

function setupFetch(): void {
  fetchMock.mockImplementation(async (input, init) => {
    const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
    const method = init?.method ?? 'GET';
    if (method === 'GET' && url === '/api/v1/characters') return jsonResponse(CHARACTERS);
    if (method === 'GET' && url.startsWith('/api/v1/chats')) return jsonResponse([]);
    if (method === 'POST' && url.startsWith('/api/v1/chats/')) {
      return jsonResponse({
        file_name: 'New.jsonl',
        chat: { user_name: 'Player', character_name: 'Alice', create_date: 'today', chat_metadata: {}, messages: [] },
      });
    }
    return jsonResponse({ error: { code: 'not_found', message: `unhandled ${method} ${url}` } }, 404);
  });
  vi.stubGlobal('fetch', fetchMock);
}

function renderPalette(props: CommandPaletteProps = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return render(
    <QueryClientProvider client={client}>
      <CommandPalette {...props} />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  document.documentElement.removeAttribute('data-theme');
  document.documentElement.removeAttribute('style');
  localStorage.clear();
  useChatStore.setState({ activeCharacter: null, activeChatFile: null, activeChat: null, streaming: null });
  usePrefsStore.setState({ allowStatusBarScripts: true, theme: 'dark' });
  useToastStore.setState({ toasts: [] });
  fetchMock.mockReset();
  setupFetch();
});

afterEach(() => {
  window.history.replaceState(null, '', '/');
  vi.unstubAllGlobals();
});

describe('CommandPalette', () => {
  it('opens on Ctrl+K, Meta+K and the custom event, focuses search, and closes on Escape', async () => {
    renderPalette();
    expect(screen.queryByRole('dialog', { name: '命令面板' })).not.toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalled();

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    let dialog = await screen.findByRole('dialog', { name: '命令面板' });
    expect(within(dialog).getByRole('combobox', { name: '搜索命令和操作' })).toHaveFocus();
    expect(within(dialog).getAllByRole('option').length).toBeGreaterThanOrEqual(5);
    expect(within(dialog).getByRole('option', { name: /切换状态栏脚本/ })).toBeInTheDocument();
    expect(within(dialog).queryByRole('option', { name: /打开旧版界面/ })).not.toBeInTheDocument();
    fireEvent.keyDown(dialog, { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: '命令面板' })).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'K', metaKey: true });
    dialog = await screen.findByRole('dialog', { name: '命令面板' });
    fireEvent.keyDown(dialog, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();

    fireEvent(window, new Event(OPEN_COMMAND_PALETTE_EVENT));
    expect(await screen.findByRole('dialog', { name: '命令面板' })).toBeInTheDocument();
  });

  it('filters with the search box and runs the active action on Enter', async () => {
    renderPalette();
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const dialog = await screen.findByRole('dialog', { name: '命令面板' });
    const search = within(dialog).getByRole('combobox', { name: '搜索命令和操作' });
    await within(dialog).findByRole('option', { name: /Alice/ });

    fireEvent.change(search, { target: { value: '设置' } });
    const options = within(dialog).getAllByRole('option');
    expect(options).toHaveLength(1);
    expect(options[0]).toHaveTextContent('系统设置');

    fireEvent.keyDown(search, { key: 'Enter' });
    expect(window.location.hash).toBe('#/settings');
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('wraps ArrowDown/ArrowUp across options', async () => {
    renderPalette();
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const dialog = await screen.findByRole('dialog', { name: '命令面板' });
    const search = within(dialog).getByRole('combobox');
    await within(dialog).findByRole('option', { name: /Alice/ });
    const options = within(dialog).getAllByRole('option');

    expect(options[0]).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(search, { key: 'ArrowDown' });
    expect(options[1]).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(search, { key: 'ArrowUp' });
    expect(options[0]).toHaveAttribute('aria-selected', 'true');
    fireEvent.keyDown(search, { key: 'ArrowUp' });
    expect(options.at(-1)).toHaveAttribute('aria-selected', 'true');
  });

  it('switches characters directly into chat', async () => {
    renderPalette();
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const dialog = await screen.findByRole('dialog', { name: '命令面板' });
    const search = within(dialog).getByRole('combobox');
    await within(dialog).findByRole('option', { name: /Alice/ });

    fireEvent.change(search, { target: { value: '荷官' } });
    expect(within(dialog).getAllByRole('option')).toHaveLength(1);
    fireEvent.keyDown(search, { key: 'Enter' });

    expect(useChatStore.getState().activeCharacter).toBe('Alice');
    expect(useChatStore.getState().activeChatFile).toBeNull();
    expect(window.location.hash).toBe('#/chat');
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('runs theme, statusbar-script and new-chat quick actions', async () => {
    renderPalette();
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    let dialog = await screen.findByRole('dialog', { name: '命令面板' });
    let search = within(dialog).getByRole('combobox');

    fireEvent.change(search, { target: { value: '主题' } });
    fireEvent.keyDown(search, { key: 'Enter' });
    await waitFor(() => expect(usePrefsStore.getState().theme).toBe('light'));
    await waitFor(() => expect(document.documentElement.dataset.theme).toBe('light'));

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    dialog = await screen.findByRole('dialog', { name: '命令面板' });
    search = within(dialog).getByRole('combobox');
    fireEvent.change(search, { target: { value: '状态栏脚本' } });
    expect(within(dialog).getAllByRole('option')).toHaveLength(1);
    fireEvent.keyDown(search, { key: 'Enter' });
    expect(usePrefsStore.getState().allowStatusBarScripts).toBe(false);

    useChatStore.setState({ activeCharacter: 'Alice', activeChatFile: 'Old.jsonl' });
    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    dialog = await screen.findByRole('dialog', { name: '命令面板' });
    search = within(dialog).getByRole('combobox');
    fireEvent.change(search, { target: { value: '新建对话' } });
    fireEvent.keyDown(search, { key: 'Enter' });
    await waitFor(() => expect(useChatStore.getState().activeChatFile).toBe('New.jsonl'));
    expect(window.location.hash).toBe('#/chat');
  });

  it('supports controlled open/onClose props', async () => {
    const onClose = vi.fn();
    renderPalette({ open: true, onClose });
    const dialog = await screen.findByRole('dialog', { name: '命令面板' });
    fireEvent.keyDown(dialog, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
