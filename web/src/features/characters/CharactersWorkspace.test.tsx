import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useToastStore } from '@/shared/model/uiStore';
import type { Character, CharacterSummary } from '@/entities/character';
import { CharactersWorkspace } from './index';

const FIXTURE_TEXT = readFileSync(
  resolve(process.cwd(), '../tests/fixtures/characters/黑杰克.json'),
  'utf8',
);
const FIXTURE_CARD = JSON.parse(FIXTURE_TEXT) as {
  spec: string;
  data: Record<string, unknown>;
};

const BLACKJACK_SUMMARY: CharacterSummary = {
  name: '黑杰克',
  avatar: '黑杰克.png',
  tags: ['验收夹具', '状态栏', '小游戏'],
  creator: 'RustTavern 重构',
  creator_notes: '状态栏运行时的验收夹具',
  shallow: true,
};

const ALICE_SUMMARY: CharacterSummary = {
  name: 'Alice',
  avatar: '',
  tags: ['古风', '剧情'],
  creator: 'Tester',
  creator_notes: '旧巷里撑伞等你的人',
  shallow: true,
};

const BLACKJACK_FULL: Character = {
  ...BLACKJACK_SUMMARY,
  shallow: false,
  description: '黑杰克是“午夜牌局”地下赌场的荷官。',
  personality: '沉稳、礼貌、爱开玩笑但不越界。',
  scenario: '深夜的地下赌场，绿呢牌桌上只有你和荷官黑杰克。',
  first_mes: '欢迎光临。规矩很简单。',
  mes_example: '',
  creator_notes: '状态栏运行时的验收夹具',
  system_prompt: '你在扮演荷官黑杰克。',
  post_history_instructions: '保持荷官口吻。',
  alternate_greetings: [],
  creator: 'RustTavern 重构',
  character_version: '1.0',
  extensions: { talkativeness: 0.5, fav: false },
};

const ALICE_FULL: Character = {
  ...ALICE_SUMMARY,
  shallow: false,
  description: '旧巷里撑伞的人。',
  personality: '温柔',
  scenario: '雨后的巷口',
  first_mes: '来晚了吗？',
  mes_example: '',
  creator_notes: '旧巷里撑伞等你的人',
  system_prompt: '',
  post_history_instructions: '',
  alternate_greetings: [],
  creator: 'Tester',
  character_version: '1.0',
  extensions: null,
};

const IMPORTED_BLACKJACK: Character = {
  name: '黑杰克',
  avatar: '黑杰克.png',
  tags: ['验收夹具', '状态栏', '小游戏'],
  creator: 'RustTavern 重构',
  creator_notes: '状态栏运行时的验收夹具',
  description: String(FIXTURE_CARD.data.description ?? ''),
  personality: String(FIXTURE_CARD.data.personality ?? ''),
  scenario: String(FIXTURE_CARD.data.scenario ?? ''),
  first_mes: String(FIXTURE_CARD.data.first_mes ?? ''),
  mes_example: '',
  system_prompt: String(FIXTURE_CARD.data.system_prompt ?? ''),
  post_history_instructions: String(FIXTURE_CARD.data.post_history_instructions ?? ''),
  alternate_greetings: [],
  character_version: '1.0',
  extensions: { talkativeness: 0.5, fav: false },
};

const jsonResponse = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { 'Content-Type': 'application/json' },
  });

const fetchMock = vi.fn<typeof fetch>();
const decodePathName = (url: string): string => {
  const path = url.split('?')[0] ?? url;
  return decodeURIComponent(path.slice('/api/v1/characters/'.length));
};

function renderWorkspace(onStartChat = vi.fn((_character: CharacterSummary) => undefined)) {
  const queryClient = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: 0 },
      mutations: { retry: false },
    },
  });
  const view = render(
    <QueryClientProvider client={queryClient}>
      <CharactersWorkspace onStartChat={onStartChat} />
    </QueryClientProvider>,
  );
  return { queryClient, onStartChat, ...view };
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

describe('CharactersWorkspace', () => {
  it('renders portrait cards with avatar URL or monogram fallback and starts chat', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url === '/api/v1/characters') {
        return jsonResponse([BLACKJACK_SUMMARY, ALICE_SUMMARY]);
      }
      return jsonResponse({ error: { code: 'not_found', message: url } }, 404);
    });
    vi.stubGlobal('fetch', fetchMock);
    const { onStartChat } = renderWorkspace();

    const blackjackButton = await screen.findByRole('button', { name: '查看 黑杰克' });
    const aliceButton = screen.getByRole('button', { name: '查看 Alice' });

    const image = blackjackButton.querySelector('img');
    expect(image).not.toBeNull();
    expect(image).toHaveAttribute(
      'src',
      `/characters/${encodeURIComponent('黑杰克.png')}`,
    );
    expect(within(blackjackButton).getByText('状态栏运行时的验收夹具')).toBeInTheDocument();
    expect(within(blackjackButton).getByText('验收夹具')).toBeInTheDocument();

    expect(aliceButton.querySelector('img')).toBeNull();
    expect(
      within(aliceButton).getByText('A', { selector: 'span[aria-hidden="true"]' }),
    ).toBeInTheDocument();

    fireEvent.error(image!);
    expect(blackjackButton.querySelector('img')).toBeNull();
    expect(
      within(blackjackButton).getByText('黑', { selector: 'span[aria-hidden="true"]' }),
    ).toBeInTheDocument();

    const blackjackCard = blackjackButton.closest('li')!;
    fireEvent.click(within(blackjackCard).getByRole('button', { name: '开始聊天' }));
    expect(onStartChat).toHaveBeenCalledWith(BLACKJACK_SUMMARY);
  });

  it('filters by search text and tags, with clearable empty results', async () => {
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url === '/api/v1/characters') {
        return jsonResponse([BLACKJACK_SUMMARY, ALICE_SUMMARY]);
      }
      return jsonResponse({ error: { code: 'not_found', message: url } }, 404);
    });
    vi.stubGlobal('fetch', fetchMock);
    renderWorkspace();

    await screen.findByRole('button', { name: '查看 黑杰克' });
    const search = screen.getByRole('searchbox', { name: '搜索角色' });

    fireEvent.change(search, { target: { value: 'alice' } });
    expect(screen.queryByRole('button', { name: '查看 黑杰克' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: '查看 Alice' })).toBeInTheDocument();
    expect(screen.getByText('显示 1 / 2 位角色')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '清除搜索' }));
    expect(screen.getByRole('button', { name: '查看 黑杰克' })).toBeInTheDocument();

    const guFeng = screen.getByRole('button', { name: '古风' });
    fireEvent.click(guFeng);
    expect(guFeng).toHaveAttribute('aria-pressed', 'true');
    expect(screen.queryByRole('button', { name: '查看 黑杰克' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: '查看 Alice' })).toBeInTheDocument();

    fireEvent.change(search, { target: { value: '不存在的角色' } });
    expect(screen.getByText('没有匹配的角色')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '清除筛选' }));
    expect(screen.getByRole('button', { name: '查看 黑杰克' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '查看 Alice' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '全部' })).toHaveAttribute('aria-pressed', 'true');
  });

  it('shows load failures with retry, and an empty state that opens the import modal', async () => {
    let listCalls = 0;
    fetchMock.mockImplementation(async (input) => {
      const url = String(input);
      if (url !== '/api/v1/characters') {
        return jsonResponse({ error: { code: 'not_found', message: url } }, 404);
      }
      listCalls += 1;
      if (listCalls === 1) {
        return jsonResponse({ error: { code: 'internal', message: '后端繁忙' } }, 500);
      }
      if (listCalls === 2) return jsonResponse([]);
      return jsonResponse([ALICE_SUMMARY]);
    });
    vi.stubGlobal('fetch', fetchMock);
    renderWorkspace();

    expect(await screen.findByText('无法加载角色')).toBeInTheDocument();
    expect(screen.getByText('后端繁忙')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '重试' }));

    expect(await screen.findByText('还没有角色卡')).toBeInTheDocument();
    fireEvent.click(screen.getAllByRole('button', { name: '导入角色卡' })[0]!);
    const input = await screen.findByTestId('character-import-input');
    expect(input).toHaveAttribute('accept', '.json,.png');
    expect(input).toHaveAttribute('type', 'file');
    expect(screen.getByRole('dialog', { name: '导入角色卡' })).toBeInTheDocument();
  });

  it('opens the detail drawer, saves edits and rename, and starts chat from the drawer', async () => {
    let characters: CharacterSummary[] = [BLACKJACK_SUMMARY, ALICE_SUMMARY];
    const details = new Map<string, Character>([
      ['黑杰克', BLACKJACK_FULL],
      ['Alice', ALICE_FULL],
    ]);
    const requests: { method: string; url: string; body?: unknown }[] = [];

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? 'GET';
      const body = init?.body ? (JSON.parse(String(init.body)) as unknown) : undefined;
      requests.push({ method, url, body });
      if (method === 'GET' && url === '/api/v1/characters') return jsonResponse(characters);
      if (method === 'GET' && url.startsWith('/api/v1/characters/')) {
        const found = details.get(decodePathName(url));
        return found
          ? jsonResponse(found)
          : jsonResponse({ error: { code: 'not_found', message: '角色不存在' } }, 404);
      }
      if (method === 'PUT' && url.startsWith('/api/v1/characters/')) {
        const oldName = decodePathName(url);
        const current = details.get(oldName)!;
        const updated: Character = { ...current, ...(body as Partial<Character>) };
        details.delete(oldName);
        details.set(updated.name, updated);
        characters = characters.map((item) => (item.name === oldName ? updated : item));
        return jsonResponse(updated);
      }
      return jsonResponse({ error: { code: 'not_found', message: `${method} ${url}` } }, 404);
    });
    vi.stubGlobal('fetch', fetchMock);
    const { onStartChat } = renderWorkspace();

    fireEvent.click(await screen.findByRole('button', { name: '查看 黑杰克' }));
    const dialog = await screen.findByRole('dialog', { name: '黑杰克' });
    const nameInput = await within(dialog).findByLabelText('名字');
    expect(nameInput).toHaveValue('黑杰克');
    expect(within(dialog).getByLabelText('描述')).toHaveValue(BLACKJACK_FULL.description);
    expect(within(dialog).getByLabelText('标签')).toHaveValue('验收夹具，状态栏，小游戏');

    fireEvent.change(nameInput, { target: { value: '黑杰克·改' } });
    fireEvent.change(within(dialog).getByLabelText('作者备注'), { target: { value: '更新后的备注' } });
    fireEvent.change(within(dialog).getByLabelText('标签'), {
      target: { value: '验收夹具, 新标签，新标签' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));

    await waitFor(() => expect(requests.some((item) => item.method === 'PUT')).toBe(true));
    const put = requests.find((item) => item.method === 'PUT');
    expect(put?.url).toBe(`/api/v1/characters/${encodeURIComponent('黑杰克')}`);
    expect(put?.body).toMatchObject({
      name: '黑杰克·改',
      creator_notes: '更新后的备注',
      tags: ['验收夹具', '新标签'],
    });

    const renamedDialog = await screen.findByRole('dialog', { name: '黑杰克·改' });
    const renamedCard = await screen.findByRole('button', { name: '查看 黑杰克·改' });
    expect(within(renamedCard).getByText('更新后的备注')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '查看 黑杰克' })).not.toBeInTheDocument();
    await waitFor(() => {
      expect(useToastStore.getState().toasts.some((toast) => toast.title === '角色已保存')).toBe(true);
    });

    fireEvent.click(within(renamedDialog).getByRole('button', { name: '开始聊天' }));
    expect(onStartChat).toHaveBeenCalledWith(
      expect.objectContaining({ name: '黑杰克·改', description: BLACKJACK_FULL.description }),
    );
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });

  it('edits alternate greetings and exposes JSON/PNG export links in the drawer', async () => {
    const putBodies: unknown[] = [];
    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? 'GET';
      if (method === 'GET' && url === '/api/v1/characters') {
        return jsonResponse([BLACKJACK_SUMMARY]);
      }
      if (method === 'GET' && url.startsWith('/api/v1/characters/')) {
        return jsonResponse(BLACKJACK_FULL);
      }
      if (method === 'PUT' && url.startsWith('/api/v1/characters/')) {
        const body = JSON.parse(String(init?.body)) as Partial<Character>;
        putBodies.push(body);
        return jsonResponse({ ...BLACKJACK_FULL, ...body });
      }
      return jsonResponse({ error: { code: 'not_found', message: `${method} ${url}` } }, 404);
    });
    vi.stubGlobal('fetch', fetchMock);
    renderWorkspace();

    fireEvent.click(await screen.findByRole('button', { name: '查看 黑杰克' }));
    const dialog = await screen.findByRole('dialog', { name: '黑杰克' });
    await within(dialog).findByLabelText('名字');

    const jsonLink = within(dialog).getByRole('link', { name: '导出 JSON' });
    expect(jsonLink).toHaveAttribute(
      'href',
      `/api/v1/characters/${encodeURIComponent('黑杰克')}/export?format=json`,
    );
    const pngLink = within(dialog).getByRole('link', { name: '导出 PNG' });
    expect(pngLink).toHaveAttribute(
      'href',
      `/api/v1/characters/${encodeURIComponent('黑杰克')}/export?format=png`,
    );

    fireEvent.click(within(dialog).getByRole('button', { name: '添加备用开场白' }));
    fireEvent.change(within(dialog).getByLabelText('备用开场白 1'), {
      target: { value: '另一句开场白' },
    });
    fireEvent.click(within(dialog).getByRole('button', { name: '预览' }));
    const preview = within(dialog).getByRole('region', { name: '备用开场白预览' });
    expect(within(preview).getByText('另一句开场白')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));

    await waitFor(() => expect(putBodies).toHaveLength(1));
    expect(putBodies[0]).toMatchObject({ alternate_greetings: ['另一句开场白'] });
  });

  it('confirms deletion, passes delete_chats, and removes the card', async () => {
    let characters: CharacterSummary[] = [BLACKJACK_SUMMARY, ALICE_SUMMARY];
    const deletes: string[] = [];

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? 'GET';
      if (method === 'GET' && url === '/api/v1/characters') return jsonResponse(characters);
      if (method === 'GET' && url.startsWith('/api/v1/characters/')) {
        const found = decodePathName(url) === '黑杰克' ? BLACKJACK_FULL : ALICE_FULL;
        return jsonResponse(found);
      }
      if (method === 'DELETE') {
        deletes.push(url);
        const target = decodePathName(url);
        characters = characters.filter((item) => item.name !== target);
        return jsonResponse({ deleted: true });
      }
      return jsonResponse({ error: { code: 'not_found', message: `${method} ${url}` } }, 404);
    });
    vi.stubGlobal('fetch', fetchMock);
    renderWorkspace();

    fireEvent.click(await screen.findByRole('button', { name: '查看 黑杰克' }));
    const dialog = await screen.findByRole('dialog', { name: '黑杰克' });
    await within(dialog).findByLabelText('名字');

    fireEvent.click(within(dialog).getByRole('button', { name: '删除' }));
    expect(within(dialog).getByText('确认删除「黑杰克」？此操作不可恢复。')).toBeInTheDocument();
    fireEvent.click(within(dialog).getByRole('button', { name: '取消' }));
    expect(deletes).toHaveLength(0);
    expect(within(dialog).queryByText('确认删除「黑杰克」？此操作不可恢复。')).not.toBeInTheDocument();

    fireEvent.click(within(dialog).getByRole('button', { name: '删除' }));
    fireEvent.click(within(dialog).getByRole('checkbox', { name: '同时删除该角色的聊天记录' }));
    fireEvent.click(within(dialog).getByRole('button', { name: '确认删除' }));

    await waitFor(() => expect(deletes).toHaveLength(1));
    expect(deletes[0]).toBe(
      `/api/v1/characters/${encodeURIComponent('黑杰克')}?delete_chats=true`,
    );
    await waitFor(() =>
      expect(screen.queryByRole('button', { name: '查看 黑杰克' })).not.toBeInTheDocument(),
    );
    expect(screen.getByRole('button', { name: '查看 Alice' })).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });

  it('opens the new-character modal from the toolbar and starts chatting with the created card', async () => {
    let characters: CharacterSummary[] = [ALICE_SUMMARY];
    const created = { ...ALICE_FULL, name: '新角色', avatar: '', tags: ['原创'] };
    let listCalls = 0;

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? 'GET';
      if (method === 'GET' && url === '/api/v1/characters') {
        listCalls += 1;
        return jsonResponse(characters);
      }
      if (method === 'POST' && url === '/api/v1/characters') {
        characters = [ALICE_SUMMARY, created];
        return jsonResponse(created);
      }
      return jsonResponse({ error: { code: 'not_found', message: `${method} ${url}` } }, 404);
    });
    vi.stubGlobal('fetch', fetchMock);
    const { onStartChat } = renderWorkspace();

    await screen.findByRole('button', { name: '查看 Alice' });
    fireEvent.click(screen.getByRole('button', { name: '新建角色' }));
    const dialog = await screen.findByRole('dialog', { name: '新建角色' });
    fireEvent.change(within(dialog).getByLabelText('名称'), { target: { value: '新角色' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '创建角色' }));

    expect(await within(dialog).findByText('已创建「新角色」')).toBeInTheDocument();
    await waitFor(() => expect(listCalls).toBeGreaterThanOrEqual(2));
    expect(await screen.findByRole('button', { name: '查看 新角色' })).toBeInTheDocument();

    fireEvent.click(within(dialog).getByRole('button', { name: '开始聊天' }));
    expect(onStartChat).toHaveBeenCalledWith(created);
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });

  it('imports the 黑杰克.json fixture card, invalidates the list and offers immediate chat', async () => {
    let characters: CharacterSummary[] = [ALICE_SUMMARY];
    let listCalls = 0;
    const importBodies: unknown[] = [];

    fetchMock.mockImplementation(async (input, init) => {
      const url = String(input);
      const method = init?.method ?? 'GET';
      if (method === 'GET' && url === '/api/v1/characters') {
        listCalls += 1;
        return jsonResponse(characters);
      }
      if (method === 'POST' && url === '/api/v1/characters/import') {
        importBodies.push(JSON.parse(String(init?.body)));
        characters = [ALICE_SUMMARY, BLACKJACK_SUMMARY];
        return jsonResponse(IMPORTED_BLACKJACK);
      }
      return jsonResponse({ error: { code: 'not_found', message: `${method} ${url}` } }, 404);
    });
    vi.stubGlobal('fetch', fetchMock);
    const { onStartChat } = renderWorkspace();

    await screen.findByRole('button', { name: '查看 Alice' });
    fireEvent.click(screen.getByRole('button', { name: '导入角色卡' }));
    const dialog = await screen.findByRole('dialog', { name: '导入角色卡' });
    const input = within(dialog).getByTestId('character-import-input');

    const file = new File([FIXTURE_TEXT], '黑杰克.json', { type: 'application/json' });
    fireEvent.change(input, { target: { files: [file] } });

    await waitFor(() => expect(importBodies).toHaveLength(1));
    expect(importBodies[0]).toEqual({
      format: 'json',
      file_name: '黑杰克.json',
      card: FIXTURE_CARD,
    });
    expect(await within(dialog).findByText('已导入「黑杰克」')).toBeInTheDocument();
    await waitFor(() => {
      expect(useToastStore.getState().toasts).toEqual(
        expect.arrayContaining([
          expect.objectContaining({ kind: 'success', title: '已导入角色卡', description: '黑杰克' }),
        ]),
      );
    });
    await waitFor(() => expect(listCalls).toBeGreaterThanOrEqual(2));
    expect(await screen.findByRole('button', { name: '查看 黑杰克' })).toBeInTheDocument();

    fireEvent.click(within(dialog).getByRole('button', { name: '立即聊天' }));
    expect(onStartChat).toHaveBeenCalledWith(IMPORTED_BLACKJACK);
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });
});
