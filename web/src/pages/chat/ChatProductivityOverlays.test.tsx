import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Chat } from '@/entities/chat';
import { useChatStore } from '@/features/chat';
import type { ChatSearchRequest, QuickRepliesListResponse } from '@/generated';
import { resetEventBusForTests, resetHostContext } from '@/features/statusbar';
import { usePrefsStore, useToastStore } from '@/shared/model/uiStore';
import { ChatPage } from './ChatPage';

const CHARACTER = 'Alice';
const FILE = 'Story.jsonl';

const fetchMock = vi.fn<typeof fetch>();
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

function neverEndingSse(): Response {
  return new Response(new ReadableStream({ start() {} }), {
    status: 200,
    headers: { 'Content-Type': 'text/event-stream' },
  });
}

function sseFrames(frames: readonly unknown[]): Response {
  const encoder = new TextEncoder();
  return new Response(
    new ReadableStream({
      start(controller) {
        for (const frame of frames) {
          controller.enqueue(encoder.encode(`data: ${JSON.stringify(frame)}\n\n`));
        }
        controller.close();
      },
    }),
    { status: 200, headers: { 'Content-Type': 'text/event-stream' } },
  );
}

function makeChat(overrides: Partial<Chat> = {}): Chat {
  return {
    user_name: 'Bob',
    character_name: CHARACTER,
    file_name: FILE,
    create_date: '2026-01-01T00:00:00Z',
    chat_metadata: {
      variables: { hp: 3 },
      extensions: {
        other: true,
        rusttavern: {
          author_note: { prompt: '旧作者注', depth: 3, interval: 2 },
          keep: 'yes',
        },
      },
    },
    messages: [
      { name: CHARACTER, is_user: false, is_system: false, send_date: 't1', mes: '你好，旅人' },
    ],
    ...overrides,
  };
}

const ASSEMBLE_RESPONSE = {
  counting: 'estimate',
  preset: 'Default',
  generation_type: 'normal',
  calibration: { ratio: 1, samples: 0 },
  breakdown: {
    system: 100,
    character: 50,
    world_info: 20,
    history: 30,
    other: 10,
    total: 210,
    max_context: 4096,
  },
  messages: [],
  token_counts: {
    start_chat: 0,
    prompt: 0,
    bias: 0,
    nudge: 0,
    jailbreak: 0,
    impersonate: 0,
    examples: 0,
    conversation: 0,
  },
  total_tokens: 210,
  budget_left: 3886,
  parts: [],
  history_sent: 1,
  history_dropped: 0,
  examples_sent: 0,
};

const CONNECTION_PROFILES = [
  {
    id: 'p1',
    name: 'GPT-4',
    format: 'openai_compat',
    url: 'https://example.test/v1',
    model: 'gpt-4o',
    reverse_proxy: null,
    secret_id: null,
    reasoning_effort: null,
    show_thoughts: null,
    models_cache: [],
  },
  {
    id: 'p2',
    name: 'Claude',
    format: 'claude_messages',
    url: 'https://example.test',
    model: 'claude-3-7-sonnet',
    reverse_proxy: null,
    secret_id: null,
    reasoning_effort: null,
    show_thoughts: null,
    models_cache: [],
  },
];

const COMPARE_ITEMS = [
  { profile_id: 'p1', profile_name: 'GPT-4', model: 'gpt-4o', generation_id: 'g1', stream_id: 's1' },
  { profile_id: 'p2', profile_name: 'Claude', model: 'claude-3-7-sonnet', generation_id: 'g2', stream_id: 's2' },
];

const DEFAULT_QUICK_REPLIES: QuickRepliesListResponse = {
  sets: [
    {
      name: '日常',
      qr_list: [{ id: 1, label: '打招呼', title: '', message: '你好' }],
    },
  ],
};

interface ApiOptions {
  chat?: Chat;
  searchHits?: readonly Record<string, unknown>[];
  quickReplies?: QuickRepliesListResponse;
}

function installApi(options: ApiOptions = {}) {
  let activeChat = options.chat ?? makeChat();
  const searchRequests: ChatSearchRequest[] = [];
  const putBodies: { url: string; body: Record<string, unknown> }[] = [];
  const compareRequests: Record<string, unknown>[] = [];

  fetchMock.mockImplementation(async (input, init) => {
    const raw = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
    const url = decodeURIComponent(raw);
    const method = init?.method ?? 'GET';
    const body = typeof init?.body === 'string' && init.body
      ? (JSON.parse(init.body) as Record<string, unknown>)
      : null;

    if (url === '/api/v1/events') return neverEndingSse();
    if (url === '/api/v1/settings') {
      return json({
        rusttavern: {},
        sillytavern: {
          name1: '玩家',
          oai_settings: {
            custom_model: 'model-a',
            preset_settings_openai: 'Default',
            show_thoughts: true,
            openai_max_context: 4096,
          },
        },
        revision: { hash_algorithm: 'sha256', settings_hash: 'hash' },
      });
    }
    if (url === '/api/v1/connections') {
      return json({
        active_profile_id: 'p1',
        active: {
          source: 'custom',
          format: 'openai_compat',
          url: 'https://example.test/v1',
          reverse_proxy: '',
          model: 'model-a',
          secret_id: null,
          preset: 'Default',
          reasoning_effort: null,
          show_thoughts: null,
        },
        profiles: CONNECTION_PROFILES,
        secrets: [],
      });
    }
    if (url === '/api/v1/variables') return json({ local: {}, global: {} });
    if (method === 'GET' && url === '/api/v1/quick-replies') {
      return json(options.quickReplies ?? DEFAULT_QUICK_REPLIES);
    }
    if (method === 'POST' && url === '/api/v1/prompt/assemble') {
      return json(ASSEMBLE_RESPONSE);
    }
    if (method === 'POST' && url === '/api/v1/render') {
      const text = typeof body?.text === 'string' ? body.text : '';
      return json({
        html: `<p>${text}</p>`,
        text,
        changed: false,
        runs: [],
        sources: { global: 0, preset: 0, character: 0 },
        malformed: 0,
        rules_applied: true,
      });
    }
    if (method === 'GET' && url.startsWith('/api/v1/chats/')) {
      if (url.includes('Other.jsonl')) {
        return json(
          makeChat({
            character_name: 'Bob',
            file_name: 'Other.jsonl',
            chat_metadata: {},
            messages: [
              { name: 'Bob', is_user: false, is_system: false, send_date: 't2', mes: 'a dragon appears' },
            ],
          }),
        );
      }
      return json(activeChat);
    }
    if (method === 'PUT' && url.startsWith('/api/v1/chats/')) {
      putBodies.push({ url, body: body ?? {} });
      const fileName = url.split('/').slice(4).join('/');
      activeChat = {
        ...activeChat,
        ...(typeof body?.user_name === 'string' ? { user_name: body.user_name } : {}),
        ...(Array.isArray(body?.messages) ? { messages: body.messages as Chat['messages'] } : {}),
        ...(body?.chat_metadata !== undefined
          ? { chat_metadata: body.chat_metadata as Chat['chat_metadata'] }
          : {}),
      };
      return json({ saved: true, file_name: fileName });
    }
    if (method === 'POST' && url === '/api/v1/search/chats') {
      const request = (body ?? {}) as ChatSearchRequest;
      searchRequests.push(request);
      return json({ hits: options.searchHits ?? [], scanned_chats: 1 });
    }
    if (method === 'POST' && url === '/api/v1/generation/compare') {
      compareRequests.push(body ?? {});
      return json({ items: COMPARE_ITEMS });
    }
    if (method === 'GET' && url.startsWith('/api/v1/backups')) {
      return json({
        backups: [
          {
            id: 'chat_Alice_20260102-120000.jsonl',
            scope: 'chat',
            target: `${CHARACTER}/${FILE}`,
            character: CHARACTER,
            chat_file: FILE,
            created_at: '2026-01-02T12:00:00Z',
            size_bytes: 2048,
            reason: 'manual',
          },
        ],
      });
    }
    if (method === 'GET' && url.startsWith('/api/v1/stream/')) {
      const streamId = url.slice('/api/v1/stream/'.length);
      if (streamId === 's1') {
        return sseFrames([
          { type: 'delta', text: '波浪拍岸', reasoning: '先想意象' },
          {
            type: 'done',
            status: 'finished',
            text: '波浪拍岸',
            reasoning: '先想意象',
            usage: { prompt_tokens: 8, completion_tokens: 12 },
          },
        ]);
      }
      return sseFrames([
        { type: 'delta', text: '月光洒落' },
        { type: 'done', status: 'finished', text: '月光洒落', reasoning: '' },
      ]);
    }
    return json({ error: { code: 'not_found', message: `unhandled ${method} ${url}` } }, 404);
  });
  vi.stubGlobal('fetch', fetchMock);
  return { searchRequests, putBodies, compareRequests };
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
  resetHostContext();
  resetEventBusForTests();
  useToastStore.setState({ toasts: [] });
  usePrefsStore.setState({ allowStatusBarScripts: true });
  useChatStore.setState({
    activeCharacter: CHARACTER,
    activeChatFile: FILE,
    activeChat: null,
    streaming: null,
    lastStreamMetrics: null,
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  resetEventBusForTests();
});

describe('ChatPage Wave C productivity wiring', () => {
  it('renders quick replies and context tokens, searches across chats and switches on a hit', async () => {
    const { searchRequests } = installApi({
      searchHits: [
        {
          character: 'Bob',
          chat: 'Other.jsonl',
          message_index: 2,
          author: 'Bob',
          is_user: false,
          send_date: '2026-01-01',
          excerpt: 'a dragon appears',
          score: 3.2,
        },
      ],
    });
    renderPage();

    await waitFor(() => expect(screen.getByText('你好，旅人')).toBeInTheDocument());
    expect(await screen.findByRole('button', { name: /打招呼/ })).toBeInTheDocument();
    expect(await screen.findByText('210 / 4.1k')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '更多工具' }));
    fireEvent.click(screen.getByRole('button', { name: '搜索' }));
    const dialog = await screen.findByRole('dialog', { name: '搜索聊天' });
    fireEvent.change(within(dialog).getByRole('searchbox', { name: '搜索关键词' }), {
      target: { value: 'dragon' },
    });

    await waitFor(() => expect(searchRequests).toHaveLength(1));
    expect(searchRequests[0]).toEqual({ query: 'dragon', character: CHARACTER, chat: FILE });
    const hitButton = await within(dialog).findByRole('button', { name: /Bob/ });
    expect(within(hitButton).getByText('#2')).toBeInTheDocument();
    expect(within(hitButton).getByText('Other')).toBeInTheDocument();

    fireEvent.click(hitButton);
    await waitFor(() => {
      expect(useChatStore.getState().activeCharacter).toBe('Bob');
      expect(useChatStore.getState().activeChatFile).toBe('Other.jsonl');
    });
  });

  it('loads the nested author note and saves it while preserving sibling chat metadata', async () => {
    const { putBodies } = installApi();
    renderPage();

    await waitFor(() => expect(screen.getByText('你好，旅人')).toBeInTheDocument());
    const trigger = screen.getByRole('button', { name: '作者注' });
    await waitFor(() => expect(trigger).toBeEnabled());
    fireEvent.click(trigger);

    const dialog = await screen.findByRole('dialog', { name: '作者注' });
    expect(within(dialog).getByRole('textbox', { name: '作者注内容' })).toHaveValue('旧作者注');
    expect(within(dialog).getByRole('spinbutton', { name: '作者注深度' })).toHaveValue(3);
    expect(within(dialog).getByRole('spinbutton', { name: '作者注间隔' })).toHaveValue(2);

    fireEvent.change(within(dialog).getByRole('textbox', { name: '作者注内容' }), {
      target: { value: ' 新的作者注 ' },
    });
    fireEvent.change(within(dialog).getByRole('spinbutton', { name: '作者注深度' }), {
      target: { value: '5' },
    });
    fireEvent.change(within(dialog).getByRole('spinbutton', { name: '作者注间隔' }), {
      target: { value: '4' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));

    await waitFor(() => expect(putBodies).toHaveLength(1));
    expect(putBodies[0]?.url).toBe(`/api/v1/chats/${CHARACTER}/${FILE}`);
    expect(putBodies[0]?.body.chat_metadata).toEqual({
      variables: { hp: 3 },
      extensions: {
        other: true,
        rusttavern: {
          author_note: { prompt: '新的作者注', depth: 5, interval: 4 },
          keep: 'yes',
        },
      },
    });
    expect(putBodies[0]?.body.messages).toEqual([
      { name: CHARACTER, is_user: false, is_system: false, send_date: 't1', mes: '你好，旅人' },
    ]);
    await waitFor(() => expect(screen.queryByRole('dialog', { name: '作者注' })).toBeNull());
  });

  it('runs multi-model compare and appends the adopted reply to the active chat', async () => {
    const { compareRequests, putBodies } = installApi();
    renderPage();
    await waitFor(() => expect(screen.getByText('你好，旅人')).toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: '更多工具' }));
    fireEvent.click(screen.getByRole('button', { name: '并排对比' }));
    const dialog = await screen.findByRole('dialog', { name: '多模型并排对比' });
    const gptOption = await within(dialog).findByRole('button', { name: /GPT-4/ });
    fireEvent.click(gptOption);
    fireEvent.click(within(dialog).getByRole('button', { name: /Claude/ }));
    fireEvent.click(within(dialog).getByRole('button', { name: /开始并排对比/ }));

    await waitFor(() => expect(compareRequests).toHaveLength(1));
    expect(compareRequests[0]).toEqual({
      character: CHARACTER,
      chat: FILE,
      profile_ids: ['p1', 'p2'],
    });

    const gptColumn = await screen.findByRole('article', { name: '对比回复 GPT-4' });
    expect(await within(gptColumn).findByText('波浪拍岸')).toBeInTheDocument();
    fireEvent.click(within(gptColumn).getByRole('button', { name: '采纳此回复' }));

    await waitFor(() => expect(putBodies).toHaveLength(1));
    expect(putBodies[0]?.url).toBe(`/api/v1/chats/${CHARACTER}/${FILE}`);
    const messages = putBodies[0]?.body.messages as Chat['messages'];
    expect(messages).toHaveLength(2);
    expect(messages[0]).toMatchObject({ mes: '你好，旅人' });
    expect(messages[1]).toMatchObject({
      name: CHARACTER,
      is_user: false,
      is_system: false,
      mes: '波浪拍岸',
      extra: { model: 'gpt-4o', reasoning: '先想意象' },
    });
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: '多模型并排对比' })).toBeNull(),
    );
    await waitFor(() => {
      expect(useChatStore.getState().activeChat?.messages.at(-1)?.mes).toBe('波浪拍岸');
    });
  });

  it('opens the cold backups drawer from the compact 冷备份 chip', async () => {
    installApi();
    renderPage();
    await waitFor(() => expect(screen.getByText('你好，旅人')).toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: '更多工具' }));
    fireEvent.click(screen.getByRole('button', { name: '冷备份' }));
    const dialog = await screen.findByRole('dialog', { name: '冷备份' });
    expect(await within(dialog).findByText('manual')).toBeInTheDocument();
  });
});
