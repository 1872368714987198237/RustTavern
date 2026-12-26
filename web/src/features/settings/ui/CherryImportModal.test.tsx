import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from 'vitest';
import { useToastStore } from '@/shared/model/uiStore';
import { CherryImportModal } from './CherryImportModal';

const fetchMock = vi.fn<typeof fetch>();
const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });

const PREVIEW = {
  dry_run: true,
  assistants_imported: 2,
  chats_imported: 2,
  messages_imported: 3,
  warnings: [],
  items: [
    { assistant_name: '写作助手', character_name: '写作助手', chat_file: 'topic-a.jsonl', message_count: 2 },
    { assistant_name: '翻译助手', character_name: '翻译助手', chat_file: 'topic-b.jsonl', message_count: 1 },
  ],
};

const IMPORTED = {
  dry_run: false,
  assistants_imported: 1,
  chats_imported: 2,
  messages_imported: 3,
  warnings: [],
  items: PREVIEW.items,
};

interface RenderResult {
  queryClient: QueryClient;
  onClose: Mock;
}

function renderModal(): RenderResult {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const onClose = vi.fn();
  render(
    <QueryClientProvider client={queryClient}>
      <CherryImportModal open onClose={onClose} />
    </QueryClientProvider>,
  );
  return { queryClient, onClose };
}

function requestBodies(): { url: string; body: Record<string, unknown> }[] {
  return fetchMock.mock.calls.map(([input, init]) => ({
    url: typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url,
    body: init?.body ? (JSON.parse(String(init.body)) as Record<string, unknown>) : {},
  }));
}

beforeEach(() => {
  fetchMock.mockReset();
  useToastStore.setState({ toasts: [] });
  vi.stubGlobal('fetch', fetchMock);
});

afterEach(() => vi.unstubAllGlobals());

describe('CherryImportModal', () => {
  it('dry-runs pasted JSON, switches target mode and imports with summary toast + query invalidation', async () => {
    fetchMock
      .mockResolvedValueOnce(jsonResponse(PREVIEW))
      .mockResolvedValueOnce(jsonResponse(IMPORTED));
    const { queryClient, onClose } = renderModal();
    const invalidate = vi.spyOn(queryClient, 'invalidateQueries');

    const payload = { topics: [{ id: 'topic-a', title: 'A' }] };
    fireEvent.change(screen.getByLabelText('Cherry Studio JSON'), {
      target: { value: JSON.stringify(payload) },
    });
    fireEvent.click(screen.getByRole('button', { name: /预览导入内容/ }));

    expect(
      await screen.findByText('检测到 2 个助手、2 个话题、3 条消息'),
    ).toBeInTheDocument();
    expect(screen.getByText(/topic-a\.jsonl/)).toBeInTheDocument();
    expect(screen.getByText('写作助手')).toBeInTheDocument();

    const firstRequest = requestBodies()[0];
    expect(firstRequest?.url).toBe('/api/v1/import/cherry-studio');
    expect(firstRequest?.body).toMatchObject({ data: payload, dry_run: true });
    expect(firstRequest?.body).not.toHaveProperty('target_character');

    fireEvent.click(screen.getByRole('radio', { name: /全部导入「助手」话题/ }));
    expect(screen.getByRole('radio', { name: /全部导入「助手」话题/ })).toHaveAttribute(
      'aria-checked',
      'true',
    );
    expect(screen.getByText('检测到 1 个助手、2 个话题、3 条消息')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '确认导入' }));

    await waitFor(() => expect(requestBodies()).toHaveLength(2));
    expect(requestBodies()[1]?.body).toMatchObject({
      data: payload,
      dry_run: false,
      target_character: '助手',
    });
    await waitFor(() => expect(onClose).toHaveBeenCalledTimes(1));
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['characters'] });
    expect(invalidate).toHaveBeenCalledWith({ queryKey: ['chat'] });
    expect(useToastStore.getState().toasts).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          kind: 'success',
          title: '已导入 2 个话题、3 条消息',
        }),
      ]),
    );
  });

  it('previews a picked .json file automatically and reports invalid pasted JSON', async () => {
    fetchMock.mockResolvedValueOnce(jsonResponse(PREVIEW));
    renderModal();

    const input = screen.getByTestId('cherry-import-input');
    const file = new File([JSON.stringify({ topics: [] })], 'cherry-backup.json', {
      type: 'application/json',
    });
    fireEvent.change(input, { target: { files: [file] } });

    expect(await screen.findByText('检测到 2 个助手、2 个话题、3 条消息')).toBeInTheDocument();
    expect(requestBodies()).toEqual([
      expect.objectContaining({
        url: '/api/v1/import/cherry-studio',
        body: expect.objectContaining({ dry_run: true }),
      }),
    ]);

    fireEvent.click(screen.getByRole('button', { name: '取消' }));
    fireEvent.change(screen.getByLabelText('Cherry Studio JSON'), { target: { value: '{bad' } });
    fireEvent.click(screen.getByRole('button', { name: /预览导入内容/ }));
    expect(await screen.findByRole('alert')).toHaveTextContent('JSON 格式无效');
    expect(fetchMock).toHaveBeenCalledTimes(1);
  });

  it('selects duplicate_policy, re-previews skipped/updated counts and reports them on import', async () => {
    const previewSkip = {
      ...PREVIEW,
      skipped_chats: 1,
      updated_chats: 0,
      items: [
        { ...PREVIEW.items[0], action: 'skipped' },
        { ...PREVIEW.items[1], action: 'imported' },
      ],
    };
    const previewOverwrite = {
      ...PREVIEW,
      skipped_chats: 0,
      updated_chats: 1,
      items: [
        { ...PREVIEW.items[0], action: 'updated' },
        { ...PREVIEW.items[1], action: 'imported' },
      ],
    };
    const imported = {
      ...IMPORTED,
      skipped_chats: 0,
      updated_chats: 1,
      items: previewOverwrite.items,
    };
    fetchMock
      .mockResolvedValueOnce(jsonResponse(previewSkip))
      .mockResolvedValueOnce(jsonResponse(previewOverwrite))
      .mockResolvedValueOnce(jsonResponse(imported));
    renderModal();

    const payload = { topics: [{ id: 'topic-a', title: 'A' }] };
    fireEvent.change(screen.getByLabelText('Cherry Studio JSON'), {
      target: { value: JSON.stringify(payload) },
    });
    fireEvent.click(screen.getByRole('button', { name: /预览导入内容/ }));

    expect(await screen.findByText('跳过 1 个已有话题 · 更新 0 个话题')).toBeInTheDocument();
    expect(requestBodies()[0]?.body).toMatchObject({ dry_run: true, duplicate_policy: 'skip' });

    fireEvent.click(screen.getByRole('radio', { name: '覆盖更新' }));
    await waitFor(() => expect(requestBodies()).toHaveLength(2));
    expect(requestBodies()[1]?.body).toMatchObject({
      data: payload,
      dry_run: true,
      duplicate_policy: 'overwrite',
    });
    expect(await screen.findByText('跳过 0 个已有话题 · 更新 1 个话题')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '确认导入' }));
    await waitFor(() => expect(requestBodies()).toHaveLength(3));
    expect(requestBodies()[2]?.body).toMatchObject({
      data: payload,
      dry_run: false,
      duplicate_policy: 'overwrite',
    });
    await waitFor(() =>
      expect(useToastStore.getState().toasts).toEqual(
        expect.arrayContaining([
          expect.objectContaining({
            kind: 'success',
            title: '已导入 2 个话题、3 条消息',
            description: expect.stringContaining('更新 1 个话题'),
          }),
        ]),
      ),
    );
  });
});
