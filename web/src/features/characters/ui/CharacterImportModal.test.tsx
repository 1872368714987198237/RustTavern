import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useToastStore } from '@/shared/model/uiStore';
import type { Character } from '@/entities/character';
import { CharacterImportModal } from './CharacterImportModal';

const IMPORTED: Character = {
  name: '黑杰克',
  avatar: '',
  tags: ['验收夹具'],
  description: '',
  personality: '',
  scenario: '',
  first_mes: '',
  mes_example: '',
  creator_notes: '',
  system_prompt: '',
  post_history_instructions: '',
  alternate_greetings: [],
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
      <CharacterImportModal open onClose={onClose} onStartChat={onStartChat} />
    </QueryClientProvider>,
  );
  return { onClose, onStartChat };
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

describe('CharacterImportModal', () => {
  it('reads PNG files as base64 and posts them with format png', async () => {
    let received: Record<string, unknown> | null = null;
    fetchMock.mockImplementation(async (_input, init) => {
      received = JSON.parse(String(init?.body)) as Record<string, unknown>;
      return jsonResponse(IMPORTED);
    });
    vi.stubGlobal('fetch', fetchMock);
    const { onStartChat, onClose } = renderModal();

    const bytes = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3]);
    const expected = window.btoa(String.fromCharCode(...bytes));
    const input = screen.getByTestId('character-import-input');
    fireEvent.change(input, {
      target: { files: [new File([bytes], '黑杰克.png', { type: 'image/png' })] },
    });

    await waitFor(() => expect(received).not.toBeNull());
    expect(received).toEqual({
      format: 'png',
      file_name: '黑杰克.png',
      data_base64: expected,
    });
    expect(received).not.toHaveProperty('card');

    const startButton = await screen.findByRole('button', { name: '立即聊天' });
    fireEvent.click(startButton);
    expect(onStartChat).toHaveBeenCalledWith(IMPORTED);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('rejects unsupported file types and invalid JSON without calling the API', async () => {
    fetchMock.mockResolvedValue(jsonResponse(IMPORTED));
    vi.stubGlobal('fetch', fetchMock);
    renderModal();
    const input = screen.getByTestId('character-import-input');

    fireEvent.change(input, {
      target: { files: [new File(['hello'], 'notes.txt', { type: 'text/plain' })] },
    });
    expect(screen.getByRole('alert')).toHaveTextContent('只支持 .json 或 .png 角色卡文件');
    expect(fetchMock).not.toHaveBeenCalled();

    fireEvent.change(input, {
      target: { files: [new File(['{oops'], 'broken.json', { type: 'application/json' })] },
    });
    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent('JSON 格式无效'),
    );

    const textarea = screen.getByLabelText('角色卡 JSON');
    fireEvent.change(textarea, { target: { value: '[1, 2, 3]' } });
    fireEvent.click(screen.getByRole('button', { name: '导入粘贴的 JSON' }));
    expect(screen.getByRole('alert')).toHaveTextContent('角色卡必须是一个 JSON 对象');
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it('imports pasted V2 JSON and derives the upload file name', async () => {
    let received: Record<string, unknown> | null = null;
    fetchMock.mockImplementation(async (_input, init) => {
      received = JSON.parse(String(init?.body)) as Record<string, unknown>;
      return jsonResponse(IMPORTED);
    });
    vi.stubGlobal('fetch', fetchMock);
    renderModal();

    const card = { spec: 'chara_card_v2', data: { name: '黑杰克', first_mes: '欢迎' } };
    fireEvent.change(screen.getByLabelText('角色卡 JSON'), {
      target: { value: JSON.stringify(card) },
    });
    fireEvent.click(screen.getByRole('button', { name: '导入粘贴的 JSON' }));

    await waitFor(() => expect(received).not.toBeNull());
    expect(received).toEqual({ format: 'json', file_name: '黑杰克.json', card });
    expect(await screen.findByText('已导入「黑杰克」')).toBeInTheDocument();
  });

  it('surfaces the server error envelope and re-enables the form', async () => {
    fetchMock.mockResolvedValue(
      jsonResponse({ error: { code: 'bad_request', message: 'Character card must be a JSON object' } }, 400),
    );
    vi.stubGlobal('fetch', fetchMock);
    renderModal();

    const input = screen.getByTestId('character-import-input');
    fireEvent.change(input, {
      target: { files: [new File(['{"name":"x"}'], 'card.json', { type: 'application/json' })] },
    });

    expect(await screen.findByRole('alert')).toHaveTextContent('Character card must be a JSON object');
    await waitFor(() => expect(input).not.toBeDisabled());
    expect(screen.queryByText('已导入「黑杰克」')).not.toBeInTheDocument();
  });
});
