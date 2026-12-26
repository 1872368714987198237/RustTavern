import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConnectionsOverviewResponse, QuickSwitchRequest } from '@/generated';
import { useToastStore } from '@/shared/model/uiStore';
import { ModelPresetPill } from './ModelPresetPill';

const fetchMock = vi.fn<typeof fetch>();

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });
}

function makeOverview(): ConnectionsOverviewResponse {
  return {
    active_profile_id: 'p1',
    active: {
      source: 'custom',
      format: 'claude_messages',
      url: 'https://api.example.com/v1',
      reverse_proxy: '',
      model: 'claude-example',
      secret_id: 's1',
      preset: 'Default',
      reasoning_effort: 'high',
      show_thoughts: true,
    },
    profiles: [
      {
        id: 'p1',
        name: 'Claude 主力',
        format: 'claude_messages',
        url: 'https://api.example.com/v1',
        model: 'claude-example',
        reverse_proxy: null,
        secret_id: 's1',
        reasoning_effort: 'high',
        show_thoughts: true,
        models_cache: ['claude-example', 'claude-opus'],
      },
      {
        id: 'p2',
        name: 'GPT 兼容',
        format: 'openai_compat',
        url: 'https://gpt.example.com/v1',
        model: 'gpt-example',
        reverse_proxy: null,
        secret_id: null,
        reasoning_effort: null,
        show_thoughts: false,
        models_cache: ['gpt-4o'],
      },
    ],
    secrets: [{ id: 's1', label: '主力密钥', masked_value: '*******abc', active: true }],
  };
}

function applyQuickSwitch(
  current: ConnectionsOverviewResponse,
  body: QuickSwitchRequest,
): ConnectionsOverviewResponse {
  const profileId = body.profile_id ?? current.active_profile_id;
  const profile = current.profiles.find((item) => item.id === profileId) ?? null;
  const active = {
    ...current.active,
    ...(profile
      ? {
          format: profile.format,
          url: profile.url,
          reverse_proxy: profile.reverse_proxy ?? '',
          model: profile.model,
          secret_id: profile.secret_id,
          reasoning_effort: profile.reasoning_effort,
          show_thoughts: profile.show_thoughts,
        }
      : {}),
  };
  if (typeof body.model === 'string') active.model = body.model;
  if (typeof body.preset === 'string') active.preset = body.preset;
  if (typeof body.reasoning_effort === 'string') active.reasoning_effort = body.reasoning_effort;
  if (typeof body.show_thoughts === 'boolean') active.show_thoughts = body.show_thoughts;
  return {
    ...current,
    active_profile_id: profileId,
    active,
    profiles: current.profiles.map((item) =>
      item.id === profileId
        ? {
            ...item,
            model: active.model,
            reasoning_effort: active.reasoning_effort,
            show_thoughts: active.show_thoughts,
          }
        : item,
    ),
  };
}

let overviewState: ConnectionsOverviewResponse;
let quickSwitchBodies: QuickSwitchRequest[];

function callUrl(input: RequestInfo | URL): string {
  return typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
}

function countCalls(path: string): number {
  return fetchMock.mock.calls.filter(([input]) => callUrl(input) === path).length;
}

beforeEach(() => {
  overviewState = makeOverview();
  quickSwitchBodies = [];
  useToastStore.setState({ toasts: [] });
  fetchMock.mockReset();
  fetchMock.mockImplementation(async (input, init) => {
    const url = callUrl(input);
    const method = init?.method ?? 'GET';
    if (url === '/api/v1/settings' && method === 'GET') {
      return json({
        rusttavern: {},
        revision: { hash_algorithm: 'sha256', settings_hash: 'hash' },
        sillytavern: {
          name1: '玩家',
          oai_settings: {
            custom_model: 'claude-example',
            preset_settings_openai: 'Default',
            show_thoughts: true,
            openai_max_context: 8192,
          },
        },
      });
    }
    if (url === '/api/v1/connections' && method === 'GET') {
      return json(overviewState);
    }
    if (url === '/api/v1/presets/chat_completion' && method === 'GET') {
      return json(['Default', 'Creative']);
    }
    if (url === '/api/v1/connections/quick-switch' && method === 'POST') {
      const body = JSON.parse(String(init?.body ?? '{}')) as QuickSwitchRequest;
      quickSwitchBodies.push(body);
      overviewState = applyQuickSwitch(overviewState, body);
      return json(overviewState);
    }
    return json({ error: { code: 'not_found', message: `unhandled ${method} ${url}` } }, 404);
  });
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

function renderPill() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <ModelPresetPill />
    </QueryClientProvider>,
  );
}

describe('ModelPresetPill quick switch', () => {
  it('opens the popover with profiles, cached models, presets, efforts and the connections link', async () => {
    renderPill();
    const pill = await screen.findByRole('button', { name: '模型与预设：claude-example · Default' });
    expect(pill).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(pill);

    const dialog = await screen.findByRole('dialog', { name: '快速切换连接' });
    expect(pill).toHaveAttribute('aria-expanded', 'true');

    const gptProfile = await screen.findByRole('button', { name: '切换到连接档案 GPT 兼容' });
    expect(gptProfile).toBeEnabled();
    expect(screen.getByRole('button', { name: '切换到连接档案 Claude 主力' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(screen.getByRole('button', { name: 'claude-opus' })).toBeInTheDocument();
    expect(screen.getByLabelText('对话预设')).toHaveValue('Default');
    expect(screen.getByRole('option', { name: 'Creative' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '思考强度 high' })).toHaveAttribute(
      'aria-pressed',
      'true',
    );
    expect(screen.getByRole('switch', { name: '显示推理过程' })).toHaveAttribute(
      'aria-checked',
      'true',
    );
    const link = screen.getByRole('link', { name: '打开连接与密钥管理 →' });
    expect(link).toHaveAttribute('href', '#/connections');

    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(pill).toHaveAttribute('aria-expanded', 'false');
    expect(dialog).not.toBeInTheDocument();
  });

  it('quick-switches profile, cached model, custom model, preset, effort and thoughts, then invalidates caches', async () => {
    renderPill();
    await screen.findByRole('button', { name: '模型与预设：claude-example · Default' });
    const connectionsBefore = countCalls('/api/v1/connections');
    const settingsBefore = countCalls('/api/v1/settings');

    // 1-click profile switch
    fireEvent.click(screen.getByRole('button', { name: '模型与预设：claude-example · Default' }));
    await screen.findByRole('dialog', { name: '快速切换连接' });
    fireEvent.click(await screen.findByRole('button', { name: '切换到连接档案 GPT 兼容' }));
    await waitFor(() => expect(quickSwitchBodies).toEqual([{ profile_id: 'p2' }]));
    await waitFor(() =>
      expect(screen.getByRole('button', { name: '模型与预设：gpt-example · Default' })).toBeInTheDocument(),
    );
    await waitFor(() => expect(countCalls('/api/v1/connections')).toBeGreaterThan(connectionsBefore));
    await waitFor(() => expect(countCalls('/api/v1/settings')).toBeGreaterThan(settingsBefore));
    await waitFor(() =>
      expect(useToastStore.getState().toasts.some((item) => item.title === '连接已切换')).toBe(true),
    );

    // cached model pill
    fireEvent.click(screen.getByRole('button', { name: '模型与预设：gpt-example · Default' }));
    await screen.findByRole('dialog', { name: '快速切换连接' });
    fireEvent.click(await screen.findByRole('button', { name: 'gpt-4o' }));
    await waitFor(() => expect(quickSwitchBodies.at(-1)).toEqual({ model: 'gpt-4o' }));
    await waitFor(() =>
      expect(screen.getByRole('button', { name: '模型与预设：gpt-4o · Default' })).toBeInTheDocument(),
    );

    // custom model id
    fireEvent.click(screen.getByRole('button', { name: '模型与预设：gpt-4o · Default' }));
    await screen.findByRole('dialog', { name: '快速切换连接' });
    fireEvent.change(screen.getByLabelText('自定义模型 ID'), { target: { value: ' custom-model ' } });
    fireEvent.click(screen.getByRole('button', { name: '应用' }));
    await waitFor(() => expect(quickSwitchBodies.at(-1)).toEqual({ model: 'custom-model' }));
    await waitFor(() =>
      expect(screen.getByRole('button', { name: '模型与预设：custom-model · Default' })).toBeInTheDocument(),
    );

    // preset select
    fireEvent.click(screen.getByRole('button', { name: '模型与预设：custom-model · Default' }));
    await screen.findByRole('dialog', { name: '快速切换连接' });
    await screen.findByRole('option', { name: 'Creative' });
    fireEvent.change(screen.getByLabelText('对话预设'), { target: { value: 'Creative' } });
    await waitFor(() => expect(quickSwitchBodies.at(-1)).toEqual({ preset: 'Creative' }));
    await waitFor(() =>
      expect(
        screen.getByRole('button', { name: '模型与预设：custom-model · Creative' }),
      ).toBeInTheDocument(),
    );

    // reasoning effort keeps the popover open
    fireEvent.click(screen.getByRole('button', { name: '模型与预设：custom-model · Creative' }));
    await screen.findByRole('dialog', { name: '快速切换连接' });
    fireEvent.click(screen.getByRole('button', { name: '思考强度 low' }));
    await waitFor(() => expect(quickSwitchBodies.at(-1)).toEqual({ reasoning_effort: 'low' }));
    await waitFor(() =>
      expect(screen.getByRole('button', { name: '思考强度 low' })).toHaveAttribute(
        'aria-pressed',
        'true',
      ),
    );
    expect(screen.getByRole('dialog', { name: '快速切换连接' })).toBeInTheDocument();

    // show thoughts toggle (GPT profile had show_thoughts=false)
    const thoughts = screen.getByRole('switch', { name: '显示推理过程' });
    expect(thoughts).toHaveAttribute('aria-checked', 'false');
    fireEvent.click(thoughts);
    await waitFor(() => expect(quickSwitchBodies.at(-1)).toEqual({ show_thoughts: true }));
    await waitFor(() =>
      expect(screen.getByRole('switch', { name: '显示推理过程' })).toHaveAttribute(
        'aria-checked',
        'true',
      ),
    );
  });
});
