import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Chat } from '@/entities/chat';
import { useToastStore } from '@/shared/model/uiStore';
import { useChatStore } from '../model/chatStore';
import { ChatWorkspace, type ChatWorkspaceProps } from './ChatWorkspace';

const fetchMock = vi.fn<typeof fetch>();

interface RecordedCall {
  url: string;
  method: string;
  body: Record<string, unknown> | null;
}

const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

function isTerminalFrame(frame: unknown): boolean {
  return (
    typeof frame === 'object' &&
    frame !== null &&
    ('type' in frame) &&
    (frame.type === 'done' || frame.type === 'error')
  );
}

function sseResponse(frames: readonly unknown[], gate?: Promise<void>): Response {
  const encoder = new TextEncoder();
  const encode = (frame: unknown) => encoder.encode(`data: ${JSON.stringify(frame)}\n\n`);
  return new Response(
    new ReadableStream({
      start(controller) {
        for (const frame of frames.filter((item) => !isTerminalFrame(item))) {
          controller.enqueue(encode(frame));
        }
        const finish = () => {
          for (const frame of frames.filter(isTerminalFrame)) controller.enqueue(encode(frame));
          controller.close();
        };
        if (gate) void gate.then(finish);
        else finish();
      },
    }),
    { status: 200, headers: { 'Content-Type': 'text/event-stream' } },
  );
}

const greeting = (text = 'Greeting'): Chat['messages'][number] => ({
  name: 'Alice',
  is_user: false,
  is_system: false,
  send_date: 't1',
  mes: text,
});

function baseChat(): Chat {
  return {
    user_name: 'Bob',
    character_name: 'Alice',
    create_date: 'today',
    chat_metadata: {},
    file_name: 'Story.jsonl',
    messages: [greeting()],
  };
}

interface SetupOptions {
  chat: Chat;
  frames?: readonly unknown[];
  onStream?: () => void;
  streamGate?: Promise<void>;
}

let chat: Chat;
let streamFrames: readonly unknown[] = [];
let streamGate: Promise<void> | undefined;
let onStream: (() => void) | null = null;
let calls: RecordedCall[] = [];

function setupFetch(options: SetupOptions): void {
  chat = options.chat;
  streamFrames = options.frames ?? [];
  streamGate = options.streamGate;
  onStream = options.onStream ?? null;
  calls = [];
  fetchMock.mockImplementation(async (input, init) => {
    const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
    const method = init?.method ?? 'GET';
    const rawBody = typeof init?.body === 'string' ? init.body : null;
    const body = rawBody ? (JSON.parse(rawBody) as Record<string, unknown>) : null;
    calls.push({ url, method, body });

    if (method === 'GET' && url.startsWith('/api/v1/chats?character=')) {
      return jsonResponse([
        {
          character_name: chat.character_name,
          file_name: chat.file_name ?? 'Story.jsonl',
          message_count: chat.messages.length,
          preview: 'Greeting',
          date: 1700000000000,
        },
      ]);
    }
    if (method === 'GET' && url.startsWith('/api/v1/chats/')) {
      return jsonResponse(chat);
    }
    if (method === 'PUT' && url.startsWith('/api/v1/chats/')) {
      const messages = body?.messages;
      if (Array.isArray(messages)) chat = { ...chat, messages: messages as Chat['messages'] };
      return jsonResponse({ saved: true, file_name: chat.file_name ?? 'Story.jsonl' });
    }
    if (method === 'POST' && /^\/api\/v1\/chats\/[^/]+$/.test(url)) {
      const created: Chat = {
        ...baseChat(),
        file_name: 'New.jsonl',
        messages: [greeting('New greeting')],
      };
      return jsonResponse({ file_name: 'New.jsonl', chat: created });
    }
    if (method === 'POST' && url === '/api/v1/assistant/ensure') {
      return jsonResponse({
        character: {
          name: '助手',
          avatar: '__assistant__.png',
          description: '通用 AI 对话助手',
          system_prompt: '默认系统提示词',
          tags: ['assistant', 'topic'],
        },
        chat: 'Topic.jsonl',
        system_prompt: '默认系统提示词',
      });
    }
    if (method === 'PATCH' && url === '/api/v1/assistant/topic') {
      return jsonResponse({
        character: typeof body?.character === 'string' ? body.character : '助手',
        chat: typeof body?.chat === 'string' ? body.chat : 'Topic.jsonl',
        title: typeof body?.title === 'string' ? body.title : '',
        system_prompt: typeof body?.system_prompt === 'string' ? body.system_prompt : '',
      });
    }
    if (method === 'GET' && url === '/api/v1/slash/commands') {
      return jsonResponse({
        commands: [
          {
            name: 'echo',
            aliases: [],
            purpose: 'flow',
            help: 'Echo text back to the chat.',
            named: [],
            unnamed: { name: 'text', help: 'text to print', type: 'string', required: true },
            embedded: false,
            own: true,
          },
        ],
      });
    }
    if (method === 'POST' && url === '/api/v1/render') {
      const text = typeof body?.text === 'string' ? body.text : '';
      const statusbar =
        text === 'Greeting'
          ? '<pre data-render="html"><code>&lt;span&gt;status&lt;/span&gt;</code></pre>'
          : '';
      return jsonResponse({
        html: `<p>rendered ${text}</p>${statusbar}`,
        text,
        changed: false,
        runs: [],
        malformed: 0,
        rules_applied: true,
      });
    }
    if (method === 'POST' && url === '/api/v1/slash/execute') {
      const command = typeof body?.command === 'string' ? body.command : '';
      const echo = command.replace(/^\/echo\s*/, '');
      chat = {
        ...chat,
        messages: [...chat.messages, { name: 'Bob', is_user: true, is_system: false, send_date: 't2', mes: echo }],
      };
      return jsonResponse({
        result: {
          pipe: echo,
          is_error: false,
          error_message: null,
          is_aborted: false,
          effects: [{ kind: 'toast', severity: 'success', title: 'Echo', text: echo }],
        },
        chat,
      });
    }
    if (method === 'POST' && url === '/api/v1/generation/start') {
      const operation = typeof body?.operation === 'string' ? body.operation : 'normal';
      const text = typeof body?.text === 'string' ? body.text : null;
      if (operation === 'normal' && text) {
        chat = {
          ...chat,
          messages: [
            ...chat.messages,
            { name: 'Bob', is_user: true, is_system: false, send_date: 't2', mes: text },
          ],
        };
      }
      return jsonResponse({
        generation_id: 'gen-1',
        stream_id: 'gen-1',
        operation,
        status: 'starting',
        estimated_prompt_tokens: 100,
        calibration: { ratio: 1, samples: 0 },
      });
    }
    if (method === 'POST' && url === '/api/v1/generation/abort') {
      return jsonResponse({ aborted: true, generation_id: 'gen-1' });
    }
    if (method === 'POST' && url === '/api/v1/generation/branch') {
      return jsonResponse({ chat: 'Story - Branch #1.jsonl' });
    }
    if (method === 'GET' && url.startsWith('/api/v1/stream/')) {
      onStream?.();
      return sseResponse(streamFrames, streamGate);
    }
    if (method === 'POST' && url === '/api/v1/prompt/assemble') {
      return jsonResponse({
        messages: [{ role: 'system', content: 'assembled prompt' }],
        total_tokens: 99,
        budget_left: 5,
        counting: 'tokenizer',
        preset: 'Default',
        generation_type: 'normal',
      });
    }
    return jsonResponse({ error: { code: 'internal', message: `unhandled ${method} ${url}` } }, 500);
  });
  vi.stubGlobal('fetch', fetchMock);
}

function renderWorkspace(props: Partial<ChatWorkspaceProps> = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, gcTime: 0 } } });
  const merged: ChatWorkspaceProps = { character: 'Alice', fileName: 'Story.jsonl', ...props };
  return render(
    <QueryClientProvider client={client}>
      <ChatWorkspace {...merged} />
    </QueryClientProvider>,
  );
}

const finishFrame = { type: 'done', status: 'finished', text: '', persisted: false };

beforeEach(() => {
  fetchMock.mockReset();
  calls = [];
  useChatStore.setState({
    activeCharacter: null,
    activeChatFile: null,
    activeChat: null,
    streaming: null,
  });
  useToastStore.setState({ toasts: [] });
});

afterEach(() => vi.unstubAllGlobals());

describe('ChatWorkspace', () => {
  it('loads a chat, renders HTML, delegates statusbar blocks and reports host context', async () => {
    setupFetch({ chat: baseChat() });
    const renderHtmlBlock = vi.fn(({ html }: { html: string }) => (
      <div data-testid="status-slot">{html}</div>
    ));
    const onContextChange = vi.fn();

    renderWorkspace({ renderHtmlBlock, onContextChange });

    expect(await screen.findByText('rendered Greeting')).toBeInTheDocument();
    expect(screen.getByTestId('status-slot')).toHaveTextContent('<span>status</span>');
    expect(renderHtmlBlock).toHaveBeenCalledWith({ html: '<span>status</span>', messageId: 0, blockIndex: 0 });
    await waitFor(() =>
      expect(onContextChange).toHaveBeenCalledWith(
        expect.objectContaining({ character: 'Alice', chatFileName: 'Story.jsonl', userName: 'Bob' }),
      ),
    );
    const renderCall = calls.find((call) => call.url === '/api/v1/render');
    expect(renderCall?.body).toMatchObject({
      text: 'Greeting',
      placement: 'ai_output',
      character: 'Alice',
      chat: 'Story.jsonl',
      author_name: 'Alice',
      is_first: true,
    });
  });

  it('auto-selects the latest chat when uncontrolled', async () => {
    setupFetch({ chat: baseChat() });
    renderWorkspace({ fileName: undefined });

    expect(await screen.findByText('rendered Greeting')).toBeInTheDocument();
    expect(calls.some((call) => call.url === '/api/v1/chats?character=Alice')).toBe(true);
    expect(useChatStore.getState().activeChatFile).toBe('Story.jsonl');
  });

  it('executes slash commands from the composer and invalidates the chat', async () => {
    setupFetch({ chat: baseChat() });
    renderWorkspace();
    await screen.findByText('rendered Greeting');

    fireEvent.change(screen.getByRole('textbox', { name: '输入消息' }), {
      target: { value: '/echo hello' },
    });
    fireEvent.click(screen.getByRole('button', { name: '发送' }));

    await waitFor(() =>
      expect(calls.some((call) => call.url === '/api/v1/slash/execute')).toBe(true),
    );
    const slashCall = calls.find((call) => call.url === '/api/v1/slash/execute');
    expect(slashCall?.body).toMatchObject({
      character: 'Alice',
      chat: 'Story.jsonl',
      command: '/echo hello',
      source: 'chat_input',
    });
    expect(useToastStore.getState().toasts).toEqual(
      expect.arrayContaining([expect.objectContaining({ kind: 'success', title: 'Echo', description: 'hello' })]),
    );
    expect(await screen.findByText('rendered hello')).toBeInTheDocument();
    expect(screen.getByRole('textbox', { name: '输入消息' })).toHaveValue('');
  });

  it('renders quick replies above the composer and submits them through the composer', async () => {
    setupFetch({ chat: baseChat() });
    renderWorkspace({
      quickReplySets: [
        { name: '日常', qrList: [{ id: 1, label: '打招呼', message: '/echo hello' }] },
      ],
    });
    await screen.findByText('rendered Greeting');

    fireEvent.click(screen.getByRole('button', { name: /打招呼/ }));

    await waitFor(() =>
      expect(calls.some((call) => call.url === '/api/v1/slash/execute')).toBe(true),
    );
    expect(calls.find((call) => call.url === '/api/v1/slash/execute')?.body).toMatchObject({
      character: 'Alice',
      chat: 'Story.jsonl',
      command: '/echo hello',
      source: 'chat_input',
    });
    expect(await screen.findByText('rendered hello')).toBeInTheDocument();
  });

  it('streams a normal generation over SSE and refreshes the persisted reply', async () => {
    const gate = Promise.withResolvers<void>();
    setupFetch({
      chat: baseChat(),
      streamGate: gate.promise,
      frames: [
        { type: 'started', generation_id: 'gen-1', operation: 'normal' },
        { type: 'delta', text: 'Hel' },
        {
          type: 'html',
          html: '<p>partial reply</p>',
          text: 'partial reply',
          is_final: false,
        },
        {
          type: 'done',
          generation_id: 'gen-1',
          status: 'finished',
          operation: 'normal',
          text: 'Final reply',
          usage: { prompt_tokens: 10, completion_tokens: 4 },
          message_index: 2,
          swipe_id: 0,
          persisted: true,
        },
      ],
      onStream: () => {
        chat = {
          ...chat,
          messages: [...chat.messages, greeting('Final reply')],
        };
      },
    });
    renderWorkspace();
    await screen.findByText('rendered Greeting');

    fireEvent.change(screen.getByRole('textbox', { name: '输入消息' }), {
      target: { value: 'Hi there' },
    });
    fireEvent.click(screen.getByRole('button', { name: '发送' }));

    await waitFor(() => expect(calls.some((call) => call.url === '/api/v1/generation/start')).toBe(true));
    expect(calls.find((call) => call.url === '/api/v1/generation/start')?.body).toMatchObject({
      character: 'Alice',
      chat: 'Story.jsonl',
      operation: 'normal',
      text: 'Hi there',
    });
    expect(await screen.findByText('partial reply')).toBeInTheDocument();
    expect(await screen.findByText('rendered Hi there')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '停止生成' })).toBeInTheDocument();
    expect(screen.queryByText('rendered Final reply')).not.toBeInTheDocument();

    gate.resolve();

    expect(await screen.findByText('rendered Final reply')).toBeInTheDocument();
    await waitFor(() => expect(useChatStore.getState().streaming).toBeNull());
    expect(screen.queryByText('partial reply')).not.toBeInTheDocument();
    expect(calls.some((call) => call.url === '/api/v1/stream/gen-1')).toBe(true);
    expect(calls.filter((call) => call.method === 'GET' && call.url === '/api/v1/chats/Alice/Story.jsonl').length).toBeGreaterThanOrEqual(3);
  });

  it('shows the amber retry countdown banner from retry_scheduled and cancels via abort', async () => {
    const gate = Promise.withResolvers<void>();
    setupFetch({
      chat: baseChat(),
      streamGate: gate.promise,
      frames: [
        {
          type: 'retry_scheduled',
          attempt: 1,
          max_retries: 3,
          reason: '输出不足 100 tokens',
          delay_ms: 1500,
        },
        { type: 'done', status: 'aborted', text: '', persisted: false },
      ],
    });
    renderWorkspace();
    await screen.findByText('rendered Greeting');

    fireEvent.click(screen.getByRole('button', { name: '重新生成' }));
    const banner = await screen.findByRole('status');
    expect(banner).toHaveTextContent('输出不足 100 tokens，1.5s 后自动第 1/3 次重试…');

    fireEvent.click(within(banner).getByRole('button', { name: '取消' }));
    await waitFor(() =>
      expect(calls.some((call) => call.url === '/api/v1/generation/abort')).toBe(true),
    );
    await waitFor(() =>
      expect(screen.queryByText(/后自动第 1\/3 次重试/)).not.toBeInTheDocument(),
    );

    gate.resolve();
    await waitFor(() => expect(useChatStore.getState().streaming).toBeNull());
  });

  it('switches existing swipes and persists the selection', async () => {
    const swiped: Chat = {
      ...baseChat(),
      messages: [
        greeting(),
        {
          name: 'Alice',
          is_user: false,
          is_system: false,
          send_date: 't2',
          mes: 'alt one',
          swipe_id: 0,
          swipes: ['alt one', 'alt two'],
        },
      ],
    };
    setupFetch({ chat: swiped });
    renderWorkspace();

    expect(await screen.findByText('rendered alt one')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '下一滑条' }));

    await waitFor(() =>
      expect(calls.some((call) => call.method === 'PUT' && call.url.includes('Story.jsonl'))).toBe(true),
    );
    const putCall = calls.find((call) => call.method === 'PUT');
    const messages = putCall?.body?.messages as Chat['messages'];
    expect(messages[1]).toMatchObject({ mes: 'alt two', swipe_id: 1, swipes: ['alt one', 'alt two'] });
    expect(await screen.findByText('rendered alt two')).toBeInTheDocument();
  });

  it('runs regenerate, continue and impersonate operations from the quick chips', async () => {
    setupFetch({ chat: baseChat(), frames: [finishFrame] });
    renderWorkspace();
    await screen.findByText('rendered Greeting');

    const startCalls = () => calls.filter((call) => call.url === '/api/v1/generation/start');
    fireEvent.click(screen.getByRole('button', { name: '重新生成' }));
    await waitFor(() => expect(startCalls().length).toBe(1));
    expect(startCalls()[0]?.body).toMatchObject({ operation: 'regenerate' });
    await waitFor(() => expect(useChatStore.getState().streaming).toBeNull());

    fireEvent.click(screen.getByRole('button', { name: '继续' }));
    await waitFor(() => expect(startCalls().length).toBe(2));
    expect(startCalls()[1]?.body).toMatchObject({ operation: 'continue' });
    await waitFor(() => expect(useChatStore.getState().streaming).toBeNull());

    fireEvent.click(screen.getByRole('button', { name: '更多工具' }));
    fireEvent.click(screen.getByRole('button', { name: '扮演用户' }));
    await waitFor(() => expect(startCalls().length).toBe(3));
    expect(startCalls()[2]?.body).toMatchObject({ operation: 'impersonate' });
    await waitFor(() => expect(useChatStore.getState().streaming).toBeNull());
  });

  it('creates branches, creates new chats and opens the prompt inspector', async () => {
    setupFetch({ chat: baseChat() });
    const onChatSelected = vi.fn();
    renderWorkspace({ onChatSelected });
    await screen.findByText('rendered Greeting');

    fireEvent.click(screen.getByRole('button', { name: '更多工具' }));
    fireEvent.click(screen.getByRole('button', { name: '创建分支' }));
    await waitFor(() =>
      expect(calls.find((call) => call.url === '/api/v1/generation/branch')?.body).toEqual({
        character: 'Alice',
        chat: 'Story.jsonl',
      }),
    );
    expect(onChatSelected).toHaveBeenCalledWith('Story - Branch #1.jsonl');

    fireEvent.click(screen.getByRole('button', { name: '新建对话' }));
    await waitFor(() => expect(calls.some((call) => call.url === '/api/v1/chats/Alice')).toBe(true));
    expect(onChatSelected).toHaveBeenCalledWith('New.jsonl');

    fireEvent.click(screen.getByRole('button', { name: '更多工具' }));
    fireEvent.click(screen.getByRole('button', { name: '查看提示词' }));
    expect(await screen.findByRole('heading', { name: '提示词检查' })).toBeInTheDocument();
    expect(await screen.findByText('99 tokens')).toBeInTheDocument();
    expect(screen.getByText('assembled prompt')).toBeInTheDocument();
    expect(calls.find((call) => call.url === '/api/v1/prompt/assemble')?.body).toMatchObject({
      character: 'Alice',
      chat: 'Story.jsonl',
      generation_type: 'normal',
    });
  });

  it('pastes an image attachment and sends it with an empty draft', async () => {
    setupFetch({ chat: baseChat(), frames: [finishFrame] });
    renderWorkspace();
    await screen.findByText('rendered Greeting');

    const input = screen.getByRole('textbox', { name: '输入消息' });
    const file = new File([new Uint8Array([1, 2, 3])], 'shot.png', { type: 'image/png' });
    fireEvent.paste(input, { clipboardData: { files: [file] } });

    expect(await screen.findByText('shot.png')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '移除附件 shot.png' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '发送' })).toBeEnabled();

    fireEvent.click(screen.getByRole('button', { name: '发送' }));
    await waitFor(() => expect(calls.some((call) => call.url === '/api/v1/generation/start')).toBe(true));
    const startCall = calls.find((call) => call.url === '/api/v1/generation/start');
    expect(startCall?.body).toMatchObject({
      character: 'Alice',
      chat: 'Story.jsonl',
      operation: 'normal',
      attachments: [
        expect.objectContaining({
          kind: 'image',
          name: 'shot.png',
          mime_type: 'image/png',
          data_url: expect.stringMatching(/^data:image\/png;base64,/),
        }),
      ],
    });
    expect(startCall?.body?.text).toBeUndefined();
    expect(screen.queryByText('shot.png')).not.toBeInTheDocument();
    await waitFor(() => expect(useChatStore.getState().streaming).toBeNull());
  });

  it('accepts dropped text files and removes them from the tray', async () => {
    setupFetch({ chat: baseChat() });
    renderWorkspace();
    await screen.findByText('rendered Greeting');

    const dropzone = screen.getByRole('group', { name: '消息输入区' });
    const file = new File(['hello attachment'], 'note.txt', { type: 'text/plain' });
    fireEvent.drop(dropzone, { dataTransfer: { files: [file] } });

    expect(await screen.findByText('note.txt')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '移除附件 note.txt' }));
    expect(screen.queryByText('note.txt')).not.toBeInTheDocument();
  });

  it('shows slash suggestions and inserts the chosen command without sending', async () => {
    setupFetch({ chat: baseChat(), frames: [finishFrame] });
    renderWorkspace();
    await screen.findByText('rendered Greeting');

    const input = screen.getByRole('textbox', { name: '输入消息' });
    fireEvent.change(input, { target: { value: '/' } });
    expect(await screen.findByRole('option', { name: /\/echo/ })).toBeInTheDocument();
    fireEvent.keyDown(input, { key: 'Enter' });

    expect(input).toHaveValue('/echo ');
    expect(screen.queryByRole('listbox', { name: '斜杠命令' })).not.toBeInTheDocument();
    expect(calls.some((call) => call.url === '/api/v1/slash/execute')).toBe(false);

    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() => expect(calls.some((call) => call.url === '/api/v1/slash/execute')).toBe(true));
  });

  it('creates a pure assistant topic from the empty state', async () => {
    setupFetch({ chat: baseChat() });
    renderWorkspace({ character: null, fileName: null });

    fireEvent.click(screen.getByRole('button', { name: '纯助手新话题' }));
    await waitFor(() => expect(calls.some((call) => call.url === '/api/v1/assistant/ensure')).toBe(true));
    expect(calls.find((call) => call.url === '/api/v1/assistant/ensure')?.body).toEqual({
      create_chat: true,
    });
    await waitFor(() => expect(useChatStore.getState().activeCharacter).toBe('助手'));
    expect(useChatStore.getState().activeChatFile).toBe('Topic.jsonl');
  });

  it('edits the assistant topic title and system prompt', async () => {
    const topicChat: Chat = {
      ...baseChat(),
      character_name: '助手',
      file_name: 'Topic.jsonl',
      chat_metadata: {
        extensions: {
          rusttavern: {
            topic_title: 'Rust 学习',
            assistant_system_prompt: '你是导师',
          },
        },
      },
      messages: [],
    };
    setupFetch({ chat: topicChat });
    renderWorkspace({ character: '助手', fileName: 'Topic.jsonl' });

    const chip = await screen.findByRole('button', { name: '话题设置' });
    await waitFor(() => expect(chip).toHaveTextContent('Rust 学习'));
    fireEvent.click(chip);

    expect(screen.getByRole('textbox', { name: '话题标题' })).toHaveValue('Rust 学习');
    const promptInput = screen.getByRole('textbox', { name: '专属系统提示词' });
    expect(promptInput).toHaveValue('你是导师');
    fireEvent.change(screen.getByRole('textbox', { name: '话题标题' }), {
      target: { value: '新话题' },
    });
    fireEvent.change(promptInput, { target: { value: '你是简洁的助手' } });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    await waitFor(() =>
      expect(calls.some((call) => call.url === '/api/v1/assistant/topic')).toBe(true),
    );
    const patchCall = calls.find((call) => call.url === '/api/v1/assistant/topic');
    expect(patchCall?.method).toBe('PATCH');
    expect(patchCall?.body).toEqual({
      character: '助手',
      chat: 'Topic.jsonl',
      title: '新话题',
      system_prompt: '你是简洁的助手',
    });
  });

  it('deletes and hides messages through message actions', async () => {
    const two: Chat = {
      ...baseChat(),
      messages: [
        greeting(),
        { name: 'Bob', is_user: true, is_system: false, send_date: 't2', mes: 'user line' },
      ],
    };
    setupFetch({ chat: two });
    renderWorkspace();
    await screen.findByText('rendered user line');

    const actionButtons = screen.getAllByRole('button', { name: '消息操作' });
    fireEvent.click(actionButtons[1]!);
    fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name: '隐藏' }));

    await waitFor(() => expect(calls.some((call) => call.method === 'PUT')).toBe(true));
    const hidePut = calls.filter((call) => call.method === 'PUT')[0];
    expect((hidePut?.body?.messages as Chat['messages'])[1]).toMatchObject({ is_system: true });
    await waitFor(() => expect(screen.getByText('已隐藏')).toBeInTheDocument());

    const afterHideButtons = screen.getAllByRole('button', { name: '消息操作' });
    fireEvent.click(afterHideButtons[1]!);
    fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name: '删除' }));
    await waitFor(() => expect(calls.filter((call) => call.method === 'PUT').length).toBe(2));
    const deletePut = calls.filter((call) => call.method === 'PUT')[1];
    expect(deletePut?.body?.messages).toHaveLength(1);
    await waitFor(() => expect(screen.queryByText('rendered user line')).not.toBeInTheDocument());
  });

  it('shows the 409 conflict banner and overwrites with current_hash', async () => {
    setupFetch({ chat: baseChat() });
    const original = fetchMock.getMockImplementation()!;
    let putCount = 0;
    fetchMock.mockImplementation(async (input, init) => {
      const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      const method = init?.method ?? 'GET';
      if (method === 'PUT' && url.startsWith('/api/v1/chats/')) {
        putCount += 1;
        const body = init?.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : null;
        calls.push({ url, method, body });
        if (putCount === 1) {
          return jsonResponse(
            {
              error: {
                code: 'conflict',
                message: 'changed',
                details: {
                  current_hash: 'hash-2',
                  latest_metadata: {},
                  latest_messages: [greeting('remote')],
                },
              },
            },
            409,
          );
        }
        return jsonResponse({ saved: true, file_name: 'Story.jsonl', chat_hash: 'hash-3' });
      }
      return original(input, init);
    });

    renderWorkspace();
    await screen.findByText('rendered Greeting');

    fireEvent.click(screen.getByRole('button', { name: '消息操作' }));
    fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name: '编辑' }));
    fireEvent.change(screen.getByRole('textbox', { name: '编辑消息' }), {
      target: { value: 'local edit' },
    });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    const banner = await screen.findByRole('alert', { name: '聊天冲突' });
    expect(banner).toHaveTextContent('这段对话已在其他设备更新');
    fireEvent.click(screen.getByRole('button', { name: '保留本地并覆盖' }));

    await waitFor(() => expect(putCount).toBe(2));
    const overwrite = calls.filter((call) => call.method === 'PUT')[1];
    expect(overwrite?.body).toMatchObject({ base_hash: 'hash-2' });
    expect((overwrite?.body?.messages as Chat['messages'])[0]).toMatchObject({ mes: 'local edit' });
    await waitFor(() =>
      expect(screen.queryByRole('alert', { name: '聊天冲突' })).not.toBeInTheDocument(),
    );
  });

  it('saves local edits as a new branch chat from the conflict banner', async () => {
    setupFetch({ chat: baseChat() });
    const original = fetchMock.getMockImplementation()!;
    fetchMock.mockImplementation(async (input, init) => {
      const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      const method = init?.method ?? 'GET';
      if (method === 'PUT' && url.startsWith('/api/v1/chats/')) {
        const body = init?.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : null;
        calls.push({ url, method, body });
        return jsonResponse(
          {
            error: {
              code: 'conflict',
              message: 'changed',
              details: { current_hash: 'hash-2', latest_metadata: {}, latest_messages: [] },
            },
          },
          409,
        );
      }
      return original(input, init);
    });

    renderWorkspace();
    await screen.findByText('rendered Greeting');

    fireEvent.click(screen.getByRole('button', { name: '消息操作' }));
    fireEvent.click(within(screen.getByRole('menu')).getByRole('menuitem', { name: '编辑' }));
    fireEvent.change(screen.getByRole('textbox', { name: '编辑消息' }), {
      target: { value: 'branch edit' },
    });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    await screen.findByRole('alert', { name: '聊天冲突' });
    fireEvent.click(screen.getByRole('button', { name: '另存为新分支' }));

    await waitFor(() => expect(calls.some((call) => call.method === 'POST' && call.url === '/api/v1/chats/Alice')).toBe(true));
    const createCall = calls.find((call) => call.method === 'POST' && call.url === '/api/v1/chats/Alice');
    expect((createCall?.body?.messages as Chat['messages'])[0]).toMatchObject({ mes: 'branch edit' });
    expect(useChatStore.getState().activeChatFile).toBe('New.jsonl');
    await waitFor(() =>
      expect(useToastStore.getState().toasts).toEqual(
        expect.arrayContaining([
          expect.objectContaining({ kind: 'success', title: '已另存为新分支' }),
        ]),
      ),
    );
  });

  it('rolls back to a message checkpoint and saves the tail as a branch', async () => {
    setupFetch({ chat: baseChat() });
    const original = fetchMock.getMockImplementation()!;
    fetchMock.mockImplementation(async (input, init) => {
      const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
      const method = init?.method ?? 'GET';
      if (method === 'POST' && url === '/api/v1/chats/checkpoint') {
        const body = init?.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : null;
        calls.push({ url, method, body });
        return jsonResponse({
          restored: true,
          character: 'Alice',
          chat_file: 'Story.jsonl',
          remaining_messages: 1,
          chat_hash: 'hash-next',
          branch_file: 'Story - Branch.jsonl',
        });
      }
      return original(input, init);
    });

    renderWorkspace();
    await screen.findByText('rendered Greeting');

    fireEvent.click(screen.getByRole('button', { name: '消息操作' }));
    fireEvent.click(
      within(screen.getByRole('menu')).getByRole('menuitem', { name: '回档到此并存分支' }),
    );

    await waitFor(() =>
      expect(calls.some((call) => call.url === '/api/v1/chats/checkpoint')).toBe(true),
    );
    const checkpointCall = calls.find((call) => call.url === '/api/v1/chats/checkpoint');
    expect(checkpointCall?.body).toEqual({
      character: 'Alice',
      chat_file: 'Story.jsonl',
      keep_until_index: 0,
      save_branch: true,
    });
    await waitFor(() =>
      expect(useToastStore.getState().toasts).toEqual(
        expect.arrayContaining([
          expect.objectContaining({
            kind: 'success',
            title: '已回档到此并存分支',
            description: expect.stringContaining('Story - Branch.jsonl'),
          }),
        ]),
      ),
    );
    await waitFor(() =>
      expect(
        calls.filter(
          (call) => call.method === 'GET' && call.url === '/api/v1/chats/Alice/Story.jsonl',
        ).length,
      ).toBeGreaterThanOrEqual(2),
    );
  });
});
