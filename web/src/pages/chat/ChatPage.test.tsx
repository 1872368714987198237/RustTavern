import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useChatStore } from '@/features/chat';
import {
  eventOn,
  resetEventBusForTests,
  resetHostContext,
  useHostContextStore,
  tavern_events,
} from '@/features/statusbar';
import { usePrefsStore } from '@/shared/model/uiStore';
import { ChatPage } from './ChatPage';

const CHARACTER = '黑杰克';

const fetchMock = vi.fn<typeof fetch>();
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

function makeChat(fileName: string): Record<string, unknown> {
  return {
    user_name: '玩家',
    character_name: CHARACTER,
    file_name: fileName,
    create_date: '2026-01-01T00:00:00Z',
    chat_metadata: { variables: { hp: 3 } },
    messages: [
      {
        name: CHARACTER,
        is_user: false,
        is_system: false,
        send_date: 't1',
        mes: '欢迎来到牌桌',
        extra: { reasoning: '先发一张底牌', token_count: 12 },
      },
    ],
    message_count: 1,
    chat_id: 1,
  };
}

function sseResponse(): Response {
  const encoder = new TextEncoder();
  const frames = [
    'event: generation_started\ndata: {"generation_id":"g1","operation":"normal","character":"黑杰克","chat":"New.jsonl"}\n\n',
    'event: message_updated\ndata: {"generation_id":"g1","character":"黑杰克","chat":"New.jsonl","text":"发牌","is_final":false}\n\n',
    'event: generation_done\ndata: {"generation_id":"g1","operation":"normal","character":"黑杰克","chat":"New.jsonl","status":"finished","persisted":true,"message_index":1}\n\n',
  ];
  return new Response(
    new ReadableStream({
      start(controller) {
        for (const frame of frames) controller.enqueue(encoder.encode(frame));
      },
    }),
    { status: 200, headers: { 'Content-Type': 'text/event-stream' } },
  );
}

interface MockOptions {
  chats: readonly { file_name: string; message_count?: number; date?: number }[];
  chat: Record<string, unknown>;
  onCreate?: () => void;
}

function setupFetch(options: MockOptions): void {
  fetchMock.mockImplementation(async (input, init) => {
    const raw = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
    const url = decodeURIComponent(raw);
    const method = init?.method ?? 'GET';
    if (url === '/api/v1/events') return sseResponse();
    if (url === '/api/v1/settings') {
      return json({
        rusttavern: {},
        sillytavern: {
          name1: '玩家',
          oai_settings: {
            custom_model: 'claude-example',
            preset_settings_openai: 'Default',
            openai_max_context: 8192,
            show_thoughts: true,
          },
        },
        revision: { hash_algorithm: 'sha256', settings_hash: 'hash' },
      });
    }
    if (url.startsWith('/api/v1/variables')) return json({ local: { hp: 3 }, global: { gold: 5 } });
    if (method === 'GET' && url.startsWith(`/api/v1/chats?character=${CHARACTER}`)) {
      return json(
        options.chats.map((chat) => ({
          character_name: CHARACTER,
          file_name: chat.file_name,
          message_count: chat.message_count ?? 1,
          file_size: 10,
          preview: 'hi',
          date: chat.date ?? 1700000000000,
          chat_id: null,
        })),
      );
    }
    if (method === 'POST' && url === `/api/v1/chats/${CHARACTER}`) {
      options.onCreate?.();
      return json({ file_name: options.chat.file_name, chat: options.chat });
    }
    if (method === 'GET' && url.startsWith(`/api/v1/chats/${CHARACTER}/`)) {
      return json(options.chat);
    }
    if (method === 'POST' && url === '/api/v1/render') {
      const body = init?.body ? (JSON.parse(String(init.body)) as { text?: string }) : {};
      const text = body.text ?? '';
      return json({
        html: `<p>${text}</p><pre data-render="html"><code>&lt;div&gt;牌桌&lt;/div&gt;</code></pre>`,
        text,
        changed: false,
        runs: [],
        sources: { global: 0, preset: 0, character: 0 },
        malformed: 0,
        rules_applied: true,
      });
    }
    return json({ error: { code: 'not_found', message: `unhandled ${method} ${url}` } }, 404);
  });
}

function renderPage() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  return render(
    <QueryClientProvider client={client}>
      <ChatPage />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal('fetch', fetchMock);
  resetHostContext();
  resetEventBusForTests();
  usePrefsStore.setState({ allowStatusBarScripts: true });
  useChatStore.setState({
    activeCharacter: null,
    activeChatFile: null,
    activeChat: null,
    streaming: null,
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  resetEventBusForTests();
});

describe('ChatPage wiring', () => {
  it('creates a chat when the character has none, opens it, mounts statusbar frames and syncs hostContext', async () => {
    const onCreate = vi.fn();
    setupFetch({ chats: [], chat: makeChat('New.jsonl'), onCreate });
    const events: string[] = [];
    eventOn(tavern_events.GENERATION_STARTED, () => events.push('started'));
    eventOn(tavern_events.MESSAGE_UPDATED, () => events.push('updated'));
    eventOn('generation_done', () => events.push('done'));

    useChatStore.setState({ activeCharacter: CHARACTER, activeChatFile: null });
    renderPage();

    await waitFor(() => expect(document.querySelector('[data-statusbar-frame]')).not.toBeNull());
    expect(screen.getByText('欢迎来到牌桌')).toBeInTheDocument();
    await waitFor(() => expect(onCreate).toHaveBeenCalledTimes(1));
    expect(await screen.findByText('思考过程')).toBeInTheDocument();
    expect(await screen.findByText('12 tokens')).toBeInTheDocument();
    expect(
      await screen.findByRole('button', { name: /模型与预设：claude-example.*Default/ }),
    ).toBeInTheDocument();

    await waitFor(() => {
      const host = useHostContextStore.getState();
      expect(host.currentCharacter).toBe(CHARACTER);
      expect(host.chatFileName).toBe('New.jsonl');
      expect(host.messages).toHaveLength(1);
      expect(host.variables.chat).toEqual({ hp: 3 });
      expect(host.variables.global).toEqual({ gold: 5 });
      expect(host.settings.maxContext).toBe(8192);
      expect(host.userName).toBe('玩家');
    });
    await waitFor(() => expect(events).toEqual(['started', 'updated', 'done']));
  });

  it('opens the most recent existing chat without creating another one', async () => {
    const onCreate = vi.fn();
    setupFetch({
      chats: [
        { file_name: 'Newest.jsonl', date: 20 },
        { file_name: 'Older.jsonl', date: 10 },
      ],
      chat: makeChat('Newest.jsonl'),
      onCreate,
    });
    useChatStore.setState({ activeCharacter: CHARACTER, activeChatFile: null });
    renderPage();

    await waitFor(() => expect(document.querySelector('[data-statusbar-frame]')).not.toBeNull());
    expect(screen.getByText('欢迎来到牌桌')).toBeInTheDocument();
    expect(useChatStore.getState().activeChatFile).toBe('Newest.jsonl');
    expect(onCreate).not.toHaveBeenCalled();
    const detailCall = fetchMock.mock.calls.find(([input]) => {
      const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      return decodeURIComponent(url).endsWith('/api/v1/chats/黑杰克/Newest.jsonl');
    });
    expect(detailCall).toBeTruthy();
  });

  it('copies non-statusbar code blocks from rendered message HTML', async () => {
    setupFetch({ chats: [{ file_name: 'New.jsonl' }], chat: makeChat('New.jsonl') });
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    // Re-route render responses to include a regular code block.
    const original = fetchMock.getMockImplementation();
    fetchMock.mockImplementation(async (input, init) => {
      const response = await original!(input, init);
      const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      if (url === '/api/v1/render') {
        return json({
          html: '<p>欢迎来到牌桌</p><pre><code>const x = 1;</code></pre>',
          text: '欢迎来到牌桌',
          changed: false,
          runs: [],
          sources: { global: 0, preset: 0, character: 0 },
          malformed: 0,
          rules_applied: true,
        });
      }
      return response;
    });

    useChatStore.setState({ activeCharacter: CHARACTER, activeChatFile: 'New.jsonl' });
    renderPage();
    const button = await screen.findByRole('button', { name: '复制代码' });
    fireEvent.click(button);
    expect(writeText).toHaveBeenCalledWith('const x = 1;');
    expect(button).toHaveTextContent('已复制');
  });
});
