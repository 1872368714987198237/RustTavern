import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useToastStore } from '@/shared/model/uiStore';
import type { Character } from '@/entities/character';
import { CharacterCreateModal } from './CharacterCreateModal';

const CREATED: Character = {
  name: '新角色',
  avatar: '',
  tags: ['标签一', '标签二'],
  description: '角色设定内容',
  personality: '性格内容',
  scenario: '场景内容',
  first_mes: '开场白内容',
  mes_example: '',
  creator_notes: '',
  system_prompt: '系统提示词内容',
  post_history_instructions: '',
  alternate_greetings: ['备选一', '备选二'],
  creator: '',
  character_version: '1.0',
  extensions: null,
};

const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });

const fetchMock = vi.fn<typeof fetch>();

function renderModal() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const onClose = vi.fn();
  const onStartChat = vi.fn((_character: unknown) => undefined);
  render(
    <QueryClientProvider client={queryClient}>
      <CharacterCreateModal open onClose={onClose} onStartChat={onStartChat} />
    </QueryClientProvider>,
  );
  return { queryClient, onClose, onStartChat };
}

function clearToasts(): void {
  for (const toast of [...useToastStore.getState().toasts]) {
    useToastStore.getState().dismiss(toast.id);
  }
}

afterEach(() => {
  fetchMock.mockReset();
  vi.unstubAllGlobals();
  clearToasts();
});

describe('CharacterCreateModal', () => {
  it('creates a card with parsed tags and alternate greetings, then offers immediate chat', async () => {
    let received: unknown = null;
    fetchMock.mockImplementation(async (_input, init) => {
      received = JSON.parse(String(init?.body));
      return jsonResponse(CREATED);
    });
    vi.stubGlobal('fetch', fetchMock);
    const { queryClient, onClose, onStartChat } = renderModal();
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries');

    fireEvent.change(screen.getByLabelText('名称'), { target: { value: '  新角色  ' } });
    fireEvent.change(screen.getByLabelText('标签'), {
      target: { value: '标签一，标签二, 标签一' },
    });
    fireEvent.change(screen.getByLabelText('角色设定'), { target: { value: '角色设定内容' } });
    fireEvent.change(screen.getByLabelText('性格'), { target: { value: '性格内容' } });
    fireEvent.change(screen.getByLabelText('场景'), { target: { value: '场景内容' } });
    fireEvent.change(screen.getByLabelText('开场白'), { target: { value: '开场白内容' } });

    fireEvent.click(screen.getByRole('button', { name: '添加备用开场白' }));
    fireEvent.click(screen.getByRole('button', { name: '添加备用开场白' }));
    fireEvent.click(screen.getByRole('button', { name: '添加备用开场白' }));
    fireEvent.change(screen.getByLabelText('备用开场白 1'), { target: { value: '备选一' } });
    fireEvent.change(screen.getByLabelText('备用开场白 2'), { target: { value: '   ' } });
    fireEvent.change(screen.getByLabelText('备用开场白 3'), { target: { value: '备选二' } });
    fireEvent.click(screen.getByRole('button', { name: '移除备用开场白 2' }));
    fireEvent.click(screen.getByRole('button', { name: '预览' }));
    const preview = screen.getByRole('region', { name: '备用开场白预览' });
    expect(within(preview).getByText('备选一')).toBeInTheDocument();
    expect(within(preview).getByText('备选二')).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('系统提示词'), { target: { value: '系统提示词内容' } });
    fireEvent.click(screen.getByRole('button', { name: '创建角色' }));

    await waitFor(() => expect(received).not.toBeNull());
    const [url, init] = fetchMock.mock.calls[0]!;
    expect(url).toBe('/api/v1/characters');
    expect(init?.method).toBe('POST');
    expect(new Headers(init?.headers).get('x-tt-invoke')).toBe('1');
    expect(received).toEqual({
      name: '新角色',
      description: '角色设定内容',
      personality: '性格内容',
      scenario: '场景内容',
      first_mes: '开场白内容',
      mes_example: '',
      tags: ['标签一', '标签二'],
      alternate_greetings: ['备选一', '备选二'],
      system_prompt: '系统提示词内容',
    });

    expect(await screen.findByText('已创建「新角色」')).toBeInTheDocument();
    await waitFor(() =>
      expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['characters', 'list'] }),
    );
    await waitFor(() => {
      expect(useToastStore.getState().toasts).toEqual(
        expect.arrayContaining([
          expect.objectContaining({ kind: 'success', title: '已创建角色', description: '新角色' }),
        ]),
      );
    });

    fireEvent.click(within(screen.getByRole('dialog', { name: '新建角色' })).getByRole('button', { name: '开始聊天' }));
    expect(onStartChat).toHaveBeenCalledWith(CREATED);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('requires a non-empty name before calling the API', () => {
    fetchMock.mockResolvedValue(jsonResponse(CREATED));
    vi.stubGlobal('fetch', fetchMock);
    renderModal();

    fireEvent.change(screen.getByLabelText('名称'), { target: { value: '   ' } });
    fireEvent.click(screen.getByRole('button', { name: '创建角色' }));

    expect(screen.getByRole('alert')).toHaveTextContent('角色名不能为空');
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it('surfaces the server error envelope and keeps the form editable', async () => {
    fetchMock.mockResolvedValue(
      jsonResponse({ error: { code: 'conflict', message: '角色名已存在' } }, 409),
    );
    vi.stubGlobal('fetch', fetchMock);
    renderModal();

    fireEvent.change(screen.getByLabelText('名称'), { target: { value: '新角色' } });
    fireEvent.click(screen.getByRole('button', { name: '创建角色' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('角色名已存在');
    await waitFor(() => expect(screen.getByRole('button', { name: '创建角色' })).not.toBeDisabled());
    expect(screen.queryByText('已创建「新角色」')).not.toBeInTheDocument();
  });
});
