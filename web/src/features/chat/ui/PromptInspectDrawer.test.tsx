import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PromptInspectDrawer } from './PromptInspectDrawer';

const fetchMock = vi.fn<typeof fetch>();
const writeText = vi.fn<(text: string) => Promise<void>>();

function jsonResponse(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

const FULL_RESPONSE = {
  messages: [
    { role: 'system', content: 'You are Alice.', source: 'main' },
    { role: 'user', content: 'Hello there', name: 'Bob', source: 'chat' },
  ],
  total_tokens: 4200,
  budget_left: 995,
  history_sent: 1,
  history_dropped: 2,
  counting: 'tokenizer',
  preset: 'Default',
  generation_type: 'normal',
  calibration: { ratio: 1.12, samples: 7 },
  breakdown: { system: 100, character: 0, world_info: 0, history: 0, other: 0, total: 4200, max_context: 8192 },
  preset_entries: [
    { identifier: 'main', name: 'Main Prompt', active: true, tokens: 31, before: 'You are {{char}}.', after: 'You are Alice.' },
    { identifier: 'jailbreak', name: 'NSFW', active: false, reason: 'disabled' },
    { identifier: 'notes', name: 'Author Note', active: false, reason: 'empty' },
    { identifier: 'old', name: 'Truncated', active: false, reason: 'budget' },
    { identifier: 'chatHistory', name: 'Chat History', active: false, reason: 'marker' },
  ],
  world_info_entries: [
    {
      book: '王都设定',
      identifier: '0',
      name: '银月王',
      comment: '银月王',
      active: true,
      keys: ['银月王', '国王'],
      constant: false,
      position: 'before_char',
      tokens: 210,
    },
    { book: '王都设定', identifier: '1', name: '北塔', comment: '北塔', active: false, reason: 'no_match', keys: ['北塔', '法师塔'] },
    { book: '杂项', identifier: '2', name: '时间', comment: '时间', active: true, keys: [], constant: true, position: 'at_depth' },
  ],
  macro_effects: [{ name: '{{char}}', before: 'Speak as {{char}}.', after: 'Speak as Alice.' }],
  regex_effects: [
    { id: 'r1', name: '去星号', hits: 14 },
    { id: 'r2', name: '折叠思维链', hits: 0 },
  ],
  wire_payload_preview: { model: 'gpt-x', temperature: 0.8, messages: [{ role: 'system', content: 'You are Alice.' }] },
};

function renderDrawer(open = true) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <PromptInspectDrawer
        open={open}
        onClose={vi.fn()}
        character="Alice"
        chat="Story.jsonl"
        userName="Bob"
        preset="Default"
      />
    </QueryClientProvider>,
  );
}

async function openTab(name: string) {
  fireEvent.click(await screen.findByRole('tab', { name }));
}

beforeEach(() => {
  fetchMock.mockReset();
  writeText.mockReset().mockResolvedValue(undefined);
  vi.stubGlobal('fetch', fetchMock);
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
});

afterEach(() => vi.unstubAllGlobals());

describe('PromptInspectDrawer', () => {
  it('shows assembled prompt messages, the token summary and the context progress on the timeline tab', async () => {
    fetchMock.mockImplementation(async () => jsonResponse(FULL_RESPONSE));

    renderDrawer();

    expect(await screen.findByRole('heading', { name: '提示词检查' })).toBeInTheDocument();
    const timeline = await screen.findByRole('tabpanel');
    expect(within(timeline).getAllByRole('listitem')).toHaveLength(2);
    expect(within(timeline).getByText('#1')).toBeInTheDocument();
    expect(within(timeline).getByText('main')).toBeInTheDocument();
    expect(within(timeline).getByText('You are Alice.')).toBeInTheDocument();
    expect(within(timeline).getByText('Hello there')).toBeInTheDocument();
    expect(within(timeline).getByText('system')).toBeInTheDocument();
    expect(within(timeline).getByText('user')).toBeInTheDocument();

    expect(screen.getByText('4200 tokens')).toBeInTheDocument();
    expect(screen.getByText('预算剩余 995')).toBeInTheDocument();
    expect(screen.getByText('精确计数：tokenizer')).toBeInTheDocument();
    expect(screen.getByText('校准 ×1.12（7 次）')).toBeInTheDocument();
    expect(screen.getByText(/发送 1 条/)).toBeInTheDocument();
    expect(screen.getByText(/丢弃 2 条/)).toBeInTheDocument();
    const bar = screen.getByRole('progressbar', { name: '上下文用量' });
    expect(bar).toHaveAttribute('aria-valuenow', '4200');
    expect(bar).toHaveAttribute('aria-valuemax', '8192');

    const body = JSON.parse(String(fetchMock.mock.calls[0]?.[1]?.body));
    expect(body).toEqual({
      character: 'Alice',
      chat: 'Story.jsonl',
      user_name: 'Bob',
      preset: 'Default',
      generation_type: 'normal',
    });
  });

  it('folds and re-expands every timeline message', async () => {
    fetchMock.mockImplementation(async () => jsonResponse(FULL_RESPONSE));
    renderDrawer();
    await screen.findByText('You are Alice.');

    fireEvent.click(screen.getByRole('button', { name: '折叠全部' }));
    expect(screen.queryByText('You are Alice.')).not.toBeInTheDocument();
    expect(screen.queryByText('Hello there')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '显示全部' }));
    expect(screen.getByText('You are Alice.')).toBeInTheDocument();
  });

  it('filters the current tab through the shared search box', async () => {
    fetchMock.mockImplementation(async () => jsonResponse(FULL_RESPONSE));
    renderDrawer();
    await screen.findByText('You are Alice.');

    fireEvent.change(screen.getByRole('searchbox', { name: '搜索检查器' }), { target: { value: 'hello' } });
    expect(screen.queryByText('You are Alice.')).not.toBeInTheDocument();
    expect(screen.getByText('Hello there')).toBeInTheDocument();
  });

  it('lists every preset entry with its activation state and exact reason', async () => {
    fetchMock.mockImplementation(async () => jsonResponse(FULL_RESPONSE));
    renderDrawer();
    await screen.findByText('4200 tokens');
    await openTab('预设条目激活');

    const list = screen.getByRole('list', { name: '预设条目' });
    const rows = within(list).getAllByRole('listitem');
    expect(rows).toHaveLength(5);
    const labels = ['已激活', '已禁用', '内容为空', '预算裁剪', 'Marker 占位'];
    expect(rows.map((row) => labels.find((label) => (row.textContent ?? '').includes(label)))).toEqual([
      '已激活',
      '已禁用',
      '内容为空',
      '预算裁剪',
      'Marker 占位',
    ]);
    expect(within(list).getByText('31 tok')).toBeInTheDocument();
    expect(within(list).getByText('You are {{char}}.')).toBeInTheDocument();
    expect(within(list).getByText('You are Alice.')).toBeInTheDocument();
  });

  it('groups worldbook entries into hits and misses with matched keyword chips', async () => {
    fetchMock.mockImplementation(async () => jsonResponse(FULL_RESPONSE));
    renderDrawer();
    await screen.findByText('4200 tokens');
    await openTab('世界书命中');

    const hits = screen.getByRole('list', { name: '世界书条目' });
    expect(within(hits).getAllByRole('listitem')).toHaveLength(2);
    // The entry title and its matched keyword share the text: title once, chip once.
    expect(within(hits).getAllByText('银月王')).toHaveLength(2);
    expect(within(hits).getAllByText('银月王')[0]).toBeInTheDocument();
    expect(within(hits).getByText('国王')).toBeInTheDocument();
    expect(within(hits).getByText('before_char')).toBeInTheDocument();
    expect(within(hits).getByText('constant')).toBeInTheDocument();
    expect(within(hits).queryByText('北塔')).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '未激活 1' }));
    const misses = screen.getByRole('list', { name: '世界书条目' });
    expect(within(misses).getAllByRole('listitem')).toHaveLength(1);
    expect(within(misses).getAllByText('北塔')).toHaveLength(2);
    expect(within(misses).getByText('法师塔')).toBeInTheDocument();
    expect(within(misses).getByText('未命中关键词')).toBeInTheDocument();
  });

  it('shows macro before/after diffs and regex hit counts', async () => {
    fetchMock.mockImplementation(async () => jsonResponse(FULL_RESPONSE));
    renderDrawer();
    await screen.findByText('4200 tokens');
    await openTab('宏与正则效果');

    const macros = screen.getByRole('list', { name: '宏效果' });
    expect(within(macros).getByText('{{char}}')).toBeInTheDocument();
    expect(within(macros).getByText('Speak as {{char}}.')).toBeInTheDocument();
    expect(within(macros).getByText('Speak as Alice.')).toBeInTheDocument();

    const regexes = screen.getByRole('list', { name: '正则命中' });
    expect(within(regexes).getByText('去星号')).toBeInTheDocument();
    expect(within(regexes).getByText('14 次命中')).toBeInTheDocument();
    expect(within(regexes).getByText('0 次命中')).toBeInTheDocument();
  });

  it('renders the raw wire payload and copies the complete JSON', async () => {
    fetchMock.mockImplementation(async () => jsonResponse(FULL_RESPONSE));
    renderDrawer();
    await screen.findByText('4200 tokens');
    await openTab('原始 API Payload');

    const panel = screen.getByRole('tabpanel', { name: '原始 API Payload' });
    expect(within(panel).getByText(/"model": "gpt-x"/)).toBeInTheDocument();

    fireEvent.click(within(panel).getByRole('button', { name: '复制完整 JSON' }));
    expect(writeText).toHaveBeenCalledWith(JSON.stringify(FULL_RESPONSE.wire_payload_preview, null, 2));
    expect(await within(panel).findByRole('button', { name: '已复制' })).toBeInTheDocument();
  });

  it('stays usable when the backend omits every optional inspector field', async () => {
    const { preset_entries, world_info_entries, macro_effects, regex_effects, wire_payload_preview, ...legacy } = FULL_RESPONSE;
    void preset_entries;
    void world_info_entries;
    void macro_effects;
    void regex_effects;
    void wire_payload_preview;
    fetchMock.mockImplementation(async () => jsonResponse({ ...legacy, calibration: undefined }));

    renderDrawer();
    await screen.findByText('4200 tokens');
    expect(screen.getByText('校准 ×1.00（0 次）')).toBeInTheDocument();

    await openTab('原始 API Payload');
    expect(screen.getByText('后端尚未提供 Payload 预览')).toBeInTheDocument();
    await openTab('预设条目激活');
    expect(screen.getByText('后端尚未返回条目明细。')).toBeInTheDocument();
  });

  it('shows an error state and retries', async () => {
    fetchMock
      .mockImplementationOnce(async () => jsonResponse({ error: { code: 'upstream_failure', message: 'assemble failed' } }, 502))
      .mockImplementationOnce(async () => jsonResponse({ messages: [], total_tokens: 5, budget_left: 100 }));

    renderDrawer();

    expect(await screen.findByText('提示词组装失败')).toBeInTheDocument();
    expect(screen.getByText('assemble failed')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '重试' }));
    await waitFor(() => expect(screen.getByText('5 tokens')).toBeInTheDocument());
  });

  it('does not fetch while closed', () => {
    fetchMock.mockImplementation(async () => jsonResponse({ messages: [], total_tokens: 0, budget_left: 0 }));
    renderDrawer(false);
    expect(fetchMock).not.toHaveBeenCalled();
  });
});
