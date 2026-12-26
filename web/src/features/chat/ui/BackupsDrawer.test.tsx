import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useToastStore } from '@/shared/model/uiStore';
import { BackupsDrawer } from './BackupsDrawer';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });

const NEWEST_ID = 'chat_Alice_20260102-120000.jsonl';
const OLDER_ID = 'chat_Alice_20260101-120000.jsonl';

const BACKUPS = [
  {
    id: NEWEST_ID,
    scope: 'chat',
    target: 'Alice/Story.jsonl',
    character: 'Alice',
    chat_file: 'Story.jsonl',
    created_at: '2026-01-02T12:00:00Z',
    size_bytes: 2048,
    reason: 'manual',
    message_count: 4,
    snippet: '最新一条…',
  },
  {
    id: OLDER_ID,
    scope: 'chat',
    target: 'Alice/Story.jsonl',
    character: 'Alice',
    chat_file: 'Story.jsonl',
    created_at: '2026-01-01T12:00:00Z',
    size_bytes: 1024,
    reason: 'auto',
  },
  {
    id: 'chat_Alice_20260103-120000.jsonl',
    scope: 'chat',
    target: 'Alice/Other.jsonl',
    character: 'Alice',
    chat_file: 'Other.jsonl',
    created_at: '2026-01-03T12:00:00Z',
    size_bytes: 512,
  },
  {
    id: 'settings_20260103-120000.json',
    scope: 'settings',
    target: 'settings.json',
    created_at: '2026-01-03T12:00:00Z',
    size_bytes: 100,
  },
];

interface RecordedRequest {
  url: string;
  method: string;
  body: Record<string, unknown> | null;
}

let requests: RecordedRequest[] = [];

function setupFetch(options: { previewStatus?: number } = {}) {
  requests = [];
  fetchMock.mockImplementation(async (input, init) => {
    const raw = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
    const method = init?.method ?? 'GET';
    const body =
      typeof init?.body === 'string' && init.body
        ? (JSON.parse(init.body) as Record<string, unknown>)
        : null;
    requests.push({ url: raw, method, body });
    if (method === 'GET' && raw.startsWith('/api/v1/backups/preview')) {
      if (options.previewStatus && options.previewStatus >= 400) {
        return jsonResponse(
          { error: { code: 'not_found', message: 'not found' } },
          options.previewStatus,
        );
      }
      return jsonResponse({
        backup_id: NEWEST_ID,
        message_count: 2,
        messages: [
          { name: 'Alice', is_user: false, mes: '备份里的旧回复' },
          { name: 'Bob', is_user: true, mes: '你好' },
        ],
      });
    }
    if (method === 'GET' && raw.startsWith('/api/v1/backups')) {
      return jsonResponse({ backups: BACKUPS });
    }
    if (method === 'POST' && raw === '/api/v1/backups/create') {
      return jsonResponse({
        id: 'chat_Alice_20260104-120000.jsonl',
        scope: 'chat',
        target: 'Alice/Story.jsonl',
        character: 'Alice',
        chat_file: 'Story.jsonl',
        created_at: '2026-01-04T12:00:00Z',
        size_bytes: 4096,
        reason: 'manual',
      });
    }
    if (method === 'POST' && raw === '/api/v1/backups/restore') {
      return jsonResponse({
        restored: true,
        backup_id: NEWEST_ID,
        safety_backup_id: 'chat_Alice_safety.jsonl',
        target: 'Alice/Story.jsonl',
      });
    }
    return jsonResponse({ error: { code: 'not_found', message: `unhandled ${method} ${raw}` } }, 404);
  });
  vi.stubGlobal('fetch', fetchMock);
}

function renderDrawer() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const onClose = vi.fn();
  render(
    <QueryClientProvider client={queryClient}>
      <BackupsDrawer open onClose={onClose} character="Alice" fileName="Story.jsonl" />
    </QueryClientProvider>,
  );
  return { queryClient, onClose };
}

beforeEach(() => {
  fetchMock.mockReset();
  useToastStore.setState({ toasts: [] });
});

afterEach(() => vi.unstubAllGlobals());

describe('BackupsDrawer', () => {
  it('lists matching chat backups newest first, previews, creates and rolls back with a safety backup', async () => {
    setupFetch();
    const { queryClient } = renderDrawer();
    const invalidate = vi.spyOn(queryClient, 'invalidateQueries');

    expect(
      await screen.findByText('回滚前会自动把当前聊天保存为安全备份，不会丢失现有内容。'),
    ).toBeInTheDocument();
    const rows = await screen.findAllByRole('listitem');
    expect(rows).toHaveLength(2);
    expect(within(rows[0]!).getByText('manual')).toBeInTheDocument();
    expect(within(rows[0]!).getByText('2.0 KB')).toBeInTheDocument();
    expect(within(rows[0]!).getByText('· 4 条消息')).toBeInTheDocument();
    expect(within(rows[0]!).getByText('最新一条…')).toBeInTheDocument();
    expect(within(rows[1]!).getByText('auto')).toBeInTheDocument();
    expect(screen.queryByText(/chat_Alice_20260103-120000\.jsonl/)).not.toBeInTheDocument();
    expect(screen.queryByText(/settings_20260103-120000/)).not.toBeInTheDocument();
    expect(requests[0]?.url).toBe('/api/v1/backups?scope=chat');

    fireEvent.click(within(rows[0]!).getByRole('button', { name: '预览' }));
    expect(await screen.findByText('备份里的旧回复')).toBeInTheDocument();
    expect(screen.getByText('你好')).toBeInTheDocument();
    expect(screen.getByText('共 2 条消息 · 最近 2 条')).toBeInTheDocument();
    expect(
      requests.some(
        (request) =>
          request.method === 'GET' &&
          request.url === `/api/v1/backups/preview?backup_id=${NEWEST_ID}`,
      ),
    ).toBe(true);

    fireEvent.click(screen.getByRole('button', { name: '立即备份' }));
    await waitFor(() =>
      expect(requests.some((request) => request.method === 'POST' && request.url === '/api/v1/backups/create')).toBe(true),
    );
    expect(
      requests.find((request) => request.url === '/api/v1/backups/create')?.body,
    ).toEqual({
      scope: 'chat',
      character: 'Alice',
      chat_file: 'Story.jsonl',
      target: 'Alice/Story.jsonl',
      reason: 'manual',
    });
    expect(useToastStore.getState().toasts).toEqual(
      expect.arrayContaining([expect.objectContaining({ kind: 'success', title: '已创建冷备份' })]),
    );
    await waitFor(() =>
      expect(requests.filter((request) => request.url === '/api/v1/backups?scope=chat').length).toBeGreaterThanOrEqual(2),
    );

    fireEvent.click(within(rows[0]!).getByRole('button', { name: '回滚到此版本' }));
    await waitFor(() =>
      expect(requests.some((request) => request.url === '/api/v1/backups/restore')).toBe(true),
    );
    expect(requests.find((request) => request.url === '/api/v1/backups/restore')?.body).toEqual({
      backup_id: NEWEST_ID,
      safety_backup: true,
    });
    await waitFor(() =>
      expect(useToastStore.getState().toasts).toEqual(
        expect.arrayContaining([
          expect.objectContaining({
            kind: 'success',
            title: '已回滚到所选版本',
            description: expect.stringContaining('chat_Alice_safety.jsonl'),
          }),
        ]),
      ),
    );
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['chat'] });
  });

  it('degrades gracefully when the preview endpoint is unavailable', async () => {
    setupFetch({ previewStatus: 404 });
    renderDrawer();

    const rows = await screen.findAllByRole('listitem');
    fireEvent.click(within(rows[0]!).getByRole('button', { name: '预览' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('当前后端尚未提供备份预览接口');
  });
});
