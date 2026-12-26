import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  DEFAULT_ENABLED_BUILTIN_TOOLS,
  useChatStore,
} from '@/features/chat';
import {
  piRuntime,
  useExtensionsStore,
} from '@/features/extensions';
import {
  resetEventBusForTests,
  resetHostContext,
} from '@/features/statusbar';
import { useToastStore } from '@/shared/model/uiStore';
import { ChatPage } from './ChatPage';
import { REACTION_QUIET_PROMPT } from './interactiveBridgeModel';

const CHARACTER = '黑杰克';
const CHAT = 'New.jsonl';

type JsonRecord = Record<string, unknown>;

interface RecordedCall {
  url: string;
  method: string;
  body: JsonRecord | null;
}

interface StatePayload {
  state: Record<string, unknown>;
  version: number;
  reaction_mode: 'queue' | 'auto' | 'silent';
  history: unknown[];
  widget_events: JsonRecord[];
}

interface MockOptions {
  state?: () => StatePayload;
  handle?: (
    url: string,
    method: string,
    body: JsonRecord | null,
    init?: RequestInit,
  ) => Response | null;
}

const fetchMock = vi.fn<typeof fetch>();
let calls: RecordedCall[] = [];

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });

function sseResponse(frames: readonly unknown[]): Response {
  const encoder = new TextEncoder();
  const encode = (frame: unknown) => encoder.encode(`data: ${JSON.stringify(frame)}\n\n`);
  return new Response(
    new ReadableStream({
      start(controller) {
        for (const frame of frames) controller.enqueue(encode(frame));
        controller.close();
      },
    }),
    { status: 200, headers: { 'Content-Type': 'text/event-stream' } },
  );
}

function emptyState(): StatePayload {
  return { state: {}, version: 0, reaction_mode: 'queue', history: [], widget_events: [] };
}

function makeChat(): JsonRecord {
  return {
    user_name: '玩家',
    character_name: CHARACTER,
    file_name: CHAT,
    create_date: '2026-01-01T00:00:00Z',
    chat_metadata: {},
    messages: [
      {
        name: CHARACTER,
        is_user: false,
        is_system: false,
        send_date: 't1',
        mes: '欢迎来到牌桌',
      },
    ],
  };
}

function setupFetch(options: MockOptions = {}): void {
  calls = [];
  fetchMock.mockImplementation(async (input, init) => {
    const raw = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
    const url = decodeURIComponent(raw);
    const method = init?.method ?? 'GET';
    const body =
      typeof init?.body === 'string' && init.body
        ? (JSON.parse(init.body) as JsonRecord)
        : null;
    calls.push({ url, method, body });
    const custom = options.handle?.(url, method, body, init);
    if (custom) return custom;
    if (url === '/api/v1/events') {
      return new Response(new ReadableStream({ start() {} }), {
        status: 200,
        headers: { 'Content-Type': 'text/event-stream' },
      });
    }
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
    if (url.startsWith('/api/v1/variables')) return json({ local: {}, global: {} });
    if (method === 'GET' && url === `/api/v1/chats/${CHARACTER}/${CHAT}`) return json(makeChat());
    if (method === 'POST' && url === '/api/v1/render') {
      const text = typeof body?.text === 'string' ? body.text : '';
      return json({
        html: `<p>rendered ${text}</p>`,
        text,
        changed: false,
        runs: [],
        sources: { global: 0, preset: 0, character: 0 },
        malformed: 0,
        rules_applied: true,
      });
    }
    if (method === 'GET' && url === '/api/v1/extensions') return json({ extensions: [] });
    if (method === 'GET' && url.startsWith('/api/v1/interactive/state')) {
      return json(options.state ? options.state() : emptyState());
    }
    if (method === 'POST' && url === '/api/v1/generation/start') {
      return json({
        generation_id: 'gen-1',
        stream_id: 'gen-1',
        operation: typeof body?.operation === 'string' ? body.operation : 'normal',
        status: 'starting',
        estimated_prompt_tokens: 0,
        calibration: { applied: 1, updated: 1, samples: 0 },
      });
    }
    if (method === 'GET' && url.startsWith('/api/v1/stream/')) {
      return sseResponse([{ type: 'done' }]);
    }
    return json({ error: { code: 'not_found', message: `unhandled ${method} ${url}` } }, 404);
  });
  vi.stubGlobal('fetch', fetchMock);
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
  calls = [];
  piRuntime.reset();
  useExtensionsStore.getState().reset();
  resetHostContext();
  resetEventBusForTests();
  useToastStore.setState({ toasts: [] });
  delete window.__RUSTTAVERN_STATE__;
  useChatStore.setState({
    activeCharacter: CHARACTER,
    activeChatFile: CHAT,
    activeChat: null,
    streaming: null,
    streamingToolRuns: [],
    toolsEnabled: true,
    enabledBuiltinTools: [...DEFAULT_ENABLED_BUILTIN_TOOLS],
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
  piRuntime.reset();
  useExtensionsStore.getState().reset();
  resetEventBusForTests();
});

describe('useInteractiveBridge wiring', () => {
  it('records widget events, shows the queue bar and triggers a reaction generation', async () => {
    const state = emptyState();
    setupFetch({
      state: () => state,
      handle: (url, method, body) => {
        if (method === 'POST' && url === '/api/v1/interactive/events') {
          const event = {
            id: 'evt-1',
            source: body?.source,
            event: body?.event,
            summary: body?.summary,
            state_patch: body?.state_patch ?? null,
            reaction: body?.reaction ?? null,
            created_at: '2026-12-26T00:00:00.000Z',
            consumed: false,
          };
          state.state = (body?.state_patch as Record<string, unknown>) ?? {};
          state.version = 1;
          state.widget_events = [event];
          return json({ event, effective_reaction: 'queue', state });
        }
        if (method === 'GET' && url === '/api/v1/stream/gen-1') {
          return sseResponse([
            { type: 'started', generation_id: 'gen-1', operation: 'normal' },
            { type: 'done', status: 'finished', text: '回应', message_index: 1, swipe_id: 0, persisted: false },
          ]);
        }
        return null;
      },
    });

    renderPage();
    expect(await screen.findByText('rendered 欢迎来到牌桌')).toBeInTheDocument();
    await waitFor(() => expect(window.__RUSTTAVERN_STATE__).toEqual({}));

    const acknowledge = vi.fn();
    window.dispatchEvent(
      new CustomEvent('rusttavern:widget-event', {
        detail: {
          source: 'blackjack',
          event: 'round_settled',
          summary: '21点第1局：荷官赢，输 100 筹码',
          statePatch: { blackjack: { chips: 900 } },
          reaction: 'queue',
          acknowledge,
        },
      }),
    );

    await waitFor(() =>
      expect(calls.some((call) => call.method === 'POST' && call.url === '/api/v1/interactive/events')).toBe(true),
    );
    const eventCall = calls.find((call) => call.url === '/api/v1/interactive/events');
    expect(eventCall?.body).toEqual({
      character: CHARACTER,
      chat: CHAT,
      source: 'blackjack',
      event: 'round_settled',
      summary: '21点第1局：荷官赢，输 100 筹码',
      state_patch: { blackjack: { chips: 900 } },
      reaction: 'queue',
    });
    await waitFor(() => expect(acknowledge).toHaveBeenCalledWith({ recorded: true }));

    const queue = await screen.findByRole('region', { name: '待回应互动事件' });
    expect(within(queue).getByText(/21点第1局/)).toBeInTheDocument();
    expect(window.__RUSTTAVERN_STATE__).toEqual({ blackjack: { chips: 900 } });

    fireEvent.click(within(queue).getByRole('button', { name: '让 TA 回应' }));
    await waitFor(() =>
      expect(calls.some((call) => call.method === 'POST' && call.url === '/api/v1/generation/start')).toBe(true),
    );
    const startCall = calls.find((call) => call.url === '/api/v1/generation/start');
    expect(startCall?.body).toMatchObject({
      character: CHARACTER,
      chat: CHAT,
      operation: 'normal',
      quiet_prompt: REACTION_QUIET_PROMPT,
      enable_tools: true,
      enabled_tools: [...DEFAULT_ENABLED_BUILTIN_TOOLS],
      delegated_tools: [],
    });
    expect(startCall?.body?.text).toBeUndefined();
  });

  it('auto-triggers a debounced reaction when the effective mode is auto', async () => {
    const state = emptyState();
    setupFetch({
      state: () => state,
      handle: (url, method) => {
        if (method === 'POST' && url === '/api/v1/interactive/events') {
          const event = {
            id: 'evt-auto',
            source: 'blackjack',
            event: 'round_settled',
            summary: '自动接话事件',
            state_patch: null,
            reaction: 'auto',
            created_at: '2026-12-26T00:00:00.000Z',
            consumed: false,
          };
          state.reaction_mode = 'auto';
          state.widget_events = [event];
          return json({ event, effective_reaction: 'auto', state });
        }
        if (method === 'GET' && url === '/api/v1/stream/gen-1') {
          return sseResponse([{ type: 'done' }]);
        }
        return null;
      },
    });

    renderPage();
    expect(await screen.findByText('rendered 欢迎来到牌桌')).toBeInTheDocument();
    window.dispatchEvent(
      new CustomEvent('rusttavern:widget-event', {
        detail: { source: 'blackjack', event: 'round_settled', summary: '自动接话事件', reaction: 'auto' },
      }),
    );

    await waitFor(
      () =>
        expect(
          calls.some((call) => call.method === 'POST' && call.url === '/api/v1/generation/start'),
        ).toBe(true),
      { timeout: 3000 },
    );
    const startCall = calls.find((call) => call.url === '/api/v1/generation/start');
    expect(startCall?.body).toMatchObject({
      operation: 'normal',
      quiet_prompt: REACTION_QUIET_PROMPT,
    });
  });

  it('loads extensions and settles delegated tool calls through piRuntime', async () => {
    const source = `export default function (pi) {
      pi.registerTool({
        name: 'poker_bet',
        description: '下注',
        parameters: { type: 'object', properties: { amount: { type: 'number' } } },
        execute(args) { return { ok: true, amount: args.amount }; },
      });
    }`;
    const encoder = new TextEncoder();
    const encode = (frame: unknown) => encoder.encode(`data: ${JSON.stringify(frame)}\n\n`);
    let controller: ReadableStreamDefaultController<Uint8Array> | null = null;
    let toolResultBody: JsonRecord | null = null;
    let finishStream: (() => void) | null = null;

    setupFetch({
      handle: (url, method, body) => {
        if (method === 'GET' && url === '/api/v1/extensions') {
          return json({
            extensions: [
              {
                id: 'poker-ext',
                name: '牌桌扩展',
                description: '',
                version: '1.0.0',
                enabled: true,
                builtin: false,
                scope: 'global',
                updated_at: '',
              },
            ],
          });
        }
        if (method === 'GET' && url === '/api/v1/extensions/poker-ext') {
          return json({
            id: 'poker-ext',
            name: '牌桌扩展',
            description: '',
            version: '1.0.0',
            enabled: true,
            builtin: false,
            scope: 'global',
            updated_at: '',
            code: source,
          });
        }
        if (method === 'POST' && url === '/api/v1/generation/start') {
          return json({
            generation_id: 'gen-tool',
            stream_id: 'gen-tool',
            operation: 'normal',
            status: 'starting',
            estimated_prompt_tokens: 0,
            calibration: { applied: 1, updated: 1, samples: 0 },
          });
        }
        if (method === 'GET' && url === '/api/v1/stream/gen-tool') {
          return new Response(
            new ReadableStream({
              start(streamController) {
                controller = streamController;
                streamController.enqueue(encode({ type: 'started', generation_id: 'gen-tool', operation: 'normal' }));
                streamController.enqueue(
                  encode({
                    type: 'tool_call_request',
                    call_id: 'call-1',
                    name: 'poker_bet',
                    arguments: '{"amount":50}',
                    delegated: true,
                  }),
                );
              },
            }),
            { status: 200, headers: { 'Content-Type': 'text/event-stream' } },
          );
        }
        if (method === 'POST' && url === '/api/v1/generation/gen-tool/tool-result') {
          toolResultBody = body;
          finishStream = () => {
            controller?.enqueue(
              encode({
                type: 'tool_result',
                call_id: 'call-1',
                name: 'poker_bet',
                ok: true,
                content: '{"ok":true,"amount":50}',
                data: { ok: true, amount: 50 },
              }),
            );
            controller?.enqueue(
              encode({ type: 'done', status: 'finished', text: 'All in', message_index: 1, swipe_id: 0, persisted: false }),
            );
            controller?.close();
          };
          return json({ accepted: true });
        }
        return null;
      },
    });

    renderPage();
    await waitFor(() =>
      expect(piRuntime.getTools().map((tool) => tool.name)).toContain('poker_bet'),
    );
    expect(await screen.findByText('rendered 欢迎来到牌桌')).toBeInTheDocument();

    fireEvent.change(screen.getByRole('textbox', { name: '输入消息' }), {
      target: { value: '下注 50' },
    });
    fireEvent.click(screen.getByRole('button', { name: '发送' }));

    await waitFor(() => expect(calls.some((call) => call.url === '/api/v1/generation/start')).toBe(true));
    const startCall = calls.find((call) => call.url === '/api/v1/generation/start');
    expect(startCall?.body).toMatchObject({
      character: CHARACTER,
      chat: CHAT,
      enable_tools: true,
      delegated_tools: [
        expect.objectContaining({
          type: 'function',
          function: expect.objectContaining({ name: 'poker_bet' }),
        }),
      ],
    });

    const card = await screen.findByTestId('tool-run-card');
    expect(card).toHaveAttribute('data-pending', 'true');
    expect(within(card).getByText('扩展工具')).toBeInTheDocument();

    await waitFor(() => expect(toolResultBody).not.toBeNull());
    expect(toolResultBody).toMatchObject({
      call_id: 'call-1',
      ok: true,
      content: '{"ok":true,"amount":50}',
      data: { ok: true, amount: 50 },
    });

    await act(async () => {
      finishStream?.();
      await Promise.resolve();
    });
    await waitFor(() => expect(useChatStore.getState().streaming).toBeNull());
  });

  it('prefers host Pi extension slash commands over the backend slash endpoint', async () => {
    const source = `export default function (pi) {
      pi.registerCommand({
        name: 'bjmode',
        description: 'switch mode',
        execute(args) { return { ok: true, message: '模式已切换：' + args.trim() }; },
      });
    }`;
    setupFetch({
      handle: (url, method) => {
        if (method === 'GET' && url === '/api/v1/extensions') {
          return json({
            extensions: [
              {
                id: 'mode-ext',
                name: '模式扩展',
                description: '',
                version: '1.0.0',
                enabled: true,
                builtin: false,
                scope: 'global',
                updated_at: '',
              },
            ],
          });
        }
        if (method === 'GET' && url === '/api/v1/extensions/mode-ext') {
          return json({
            id: 'mode-ext',
            name: '模式扩展',
            description: '',
            version: '1.0.0',
            enabled: true,
            builtin: false,
            scope: 'global',
            updated_at: '',
            code: source,
          });
        }
        return null;
      },
    });

    renderPage();
    await waitFor(() =>
      expect(piRuntime.getCommands().map((command) => command.name)).toContain('bjmode'),
    );
    expect(await screen.findByText('rendered 欢迎来到牌桌')).toBeInTheDocument();

    fireEvent.change(screen.getByRole('textbox', { name: '输入消息' }), {
      target: { value: '/bjmode auto' },
    });
    fireEvent.click(screen.getByRole('button', { name: '发送' }));

    await waitFor(() =>
      expect(useToastStore.getState().toasts).toEqual(
        expect.arrayContaining([
          expect.objectContaining({ kind: 'success', title: '模式已切换：auto' }),
        ]),
      ),
    );
    expect(calls.some((call) => call.url === '/api/v1/slash/execute')).toBe(false);
  });

  it('opens the interactive panel and records dice rolls with character and chat', async () => {
    setupFetch({
      handle: (url, method) => {
        if (method === 'POST' && url === '/api/v1/dice/roll') {
          return json({
            result: {
              formula: '1d20',
              normalized: '1d20',
              label: null,
              secret: false,
              total: 13,
              terms: [
                {
                  kind: 'dice',
                  expression: '1d20',
                  negative: false,
                  rolls: [13],
                  kept_indices: [0],
                  subtotal: 13,
                },
              ],
              is_critical_success: false,
              is_critical_failure: false,
              dc: null,
              target_under: null,
              success: null,
              tier: null,
              summary: '1d20 → [13] = 13',
            },
          });
        }
        return null;
      },
    });

    renderPage();
    expect(await screen.findByText('rendered 欢迎来到牌桌')).toBeInTheDocument();
    fireEvent.click(await screen.findByRole('button', { name: '互动面板' }));
    const dialog = await screen.findByRole('dialog', { name: '互动面板' });

    fireEvent.click(within(dialog).getByLabelText('记入互动事件'));
    fireEvent.click(within(dialog).getByRole('button', { name: '掷骰' }));

    await waitFor(() =>
      expect(calls.some((call) => call.method === 'POST' && call.url === '/api/v1/dice/roll')).toBe(true),
    );
    const rollCall = calls.find((call) => call.url === '/api/v1/dice/roll');
    expect(rollCall?.body).toEqual({
      formula: '1d20',
      record_event: true,
      character: CHARACTER,
      chat: CHAT,
    });
    expect(await within(dialog).findByTestId('dice-roll-card')).toHaveTextContent('13');
  });
});
