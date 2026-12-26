import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { App } from '@/app/App';
import { useChatStore } from '@/features/chat';
import { resetEventBusForTests, resetHostContext } from '@/features/statusbar';
import { PREFS_STORAGE_KEY, readRouteFromLocation, usePrefsStore, useUiStore } from '@/shared/model/uiStore';

const fetchMock = vi.fn<typeof fetch>();
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

function mockApi(): void {
  fetchMock.mockImplementation(async (input) => {
    const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
    if (url === '/api/v1/events') {
      return new Response(new ReadableStream({ start() {} }), {
        status: 200,
        headers: { 'Content-Type': 'text/event-stream' },
      });
    }
    if (url === '/api/v1/health') {
      return new Response('ok', { status: 200 });
    }
    if (url === '/api/v1/settings') {
      return json({
        rusttavern: {},
        sillytavern: {
          name1: '玩家',
          oai_settings: {
            custom_model: 'claude-example',
            preset_settings_openai: 'Default',
            show_thoughts: true,
          },
        },
        revision: { hash_algorithm: 'sha256', settings_hash: 'hash' },
      });
    }
    if (url === '/api/v1/connections') {
      return json({
        active_profile_id: null,
        active: {
          source: 'custom',
          format: 'openai_compat',
          url: '',
          reverse_proxy: '',
          model: '',
          secret_id: null,
          preset: null,
          reasoning_effort: null,
          show_thoughts: null,
        },
        profiles: [],
        secrets: [],
      });
    }
    if (url === '/api/v1/variables') return json({ local: {}, global: {} });
    if (url === '/api/v1/characters') return json([]);
    if (url.startsWith('/api/v1/chats')) return json([]);
    return json({ error: { code: 'not_found', message: `unhandled ${url}` } }, 404);
  });
}

beforeEach(() => {
  window.history.replaceState(null, '', '/');
  useUiStore.setState({ route: readRouteFromLocation(), mobileDrawerOpen: false });
  useChatStore.setState({
    activeCharacter: null,
    activeChatFile: null,
    activeChat: null,
    streaming: null,
  });
  resetHostContext();
  resetEventBusForTests();
  localStorage.clear();
  usePrefsStore.setState({ allowStatusBarScripts: true });
  fetchMock.mockReset();
  mockApi();
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => {
  window.history.replaceState(null, '', '/');
  vi.unstubAllGlobals();
});

describe('App routing', () => {
  it('lands on the chat stage', async () => {
    render(<App />);
    expect(screen.getByRole('textbox', { name: '输入消息' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '发送' })).toBeDisabled();
    expect(await screen.findByRole('button', { name: /模型与预设/ })).toBeInTheDocument();
  });

  it('switches pages from the bottom tab bar and reflects it in the hash', async () => {
    render(<App />);
    // The same link exists in the desktop rail (hidden) and the phone tab bar.
    fireEvent.click(screen.getAllByRole('link', { name: '角色' })[0]!);

    expect(await screen.findByRole('heading', { level: 1, name: '角色' })).toBeInTheDocument();
    expect(window.location.hash).toBe('#/characters');
    expect(useUiStore.getState().route).toBe('/characters');
    expect(await screen.findByText('还没有角色卡')).toBeInTheDocument();
  });

  it('mounts the command palette globally and opens it from the rail button', async () => {
    render(<App />);
    expect(screen.queryByRole('dialog', { name: '命令面板' })).not.toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const dialog = await screen.findByRole('dialog', { name: '命令面板' });
    expect(dialog).toBeInTheDocument();
    fireEvent.keyDown(dialog, { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: '命令面板' })).not.toBeInTheDocument();

    fireEvent.click(screen.getAllByRole('button', { name: '打开命令面板' })[0]!);
    expect(await screen.findByRole('dialog', { name: '命令面板' })).toBeInTheDocument();
  });

  it('falls back to the default route for an unknown hash', async () => {
    window.history.replaceState(null, '', '#/nope');
    useUiStore.setState({ route: '/nope' });
    render(<App />);

    expect(await screen.findByRole('textbox', { name: '输入消息' })).toBeInTheDocument();
    expect(window.location.hash).toBe('#/chat');
  });

  it('keeps studio sub-sections in the URL and renders the real regex panel', async () => {
    window.history.replaceState(null, '', '#/studio/regex');
    useUiStore.setState({ route: '/studio/regex' });
    render(<App />);

    expect(await screen.findByText('还没有全局正则规则')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: '正则' })).toHaveAttribute('aria-current', 'page');
  });

  it('wires connections and settings pages to their feature panels', async () => {
    window.history.replaceState(null, '', '#/connections');
    useUiStore.setState({ route: '/connections' });
    const view = render(<App />);
    expect(await screen.findByRole('heading', { name: '连接档案' })).toBeInTheDocument();
    expect(await screen.findByText(/还没有连接档案/)).toBeInTheDocument();
    view.unmount();

    window.history.replaceState(null, '', '#/settings');
    useUiStore.setState({ route: '/settings' });
    render(<App />);
    expect(await screen.findByText('状态栏运行时')).toBeInTheDocument();
  });
});

describe('settings', () => {
  it('persists the statusbar-script switch (default on)', async () => {
    window.history.replaceState(null, '', '#/settings');
    useUiStore.setState({ route: '/settings' });
    render(<App />);

    const toggle = await screen.findByRole('switch', { name: /允许状态栏脚本/ });
    expect(toggle).toHaveAttribute('aria-checked', 'true');

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-checked', 'false');
    await waitFor(() => {
      expect(JSON.parse(localStorage.getItem(PREFS_STORAGE_KEY) ?? '{}')).toMatchObject({
        state: { allowStatusBarScripts: false },
      });
    });

    fireEvent.click(toggle);
    expect(usePrefsStore.getState().allowStatusBarScripts).toBe(true);
  });
});
