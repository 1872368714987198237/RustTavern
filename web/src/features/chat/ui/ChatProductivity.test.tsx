import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Chat, ChatMessage, ChatSummary } from '@/entities/chat';
import { downloadTextFile, formatChatAsJson, formatChatAsMarkdown } from '../lib/exportChat';
import { AuthorNotePopover, readAuthorNote, type AuthorNote } from './AuthorNotePopover';
import { BranchTreeDrawer } from './BranchTreeDrawer';
import { ChatSearchModal, type ChatSearchHit, type ChatSearchScope } from './ChatSearchModal';
import { ContextTokenBar } from './ContextTokenBar';
import { QuickRepliesBar, type QuickReplySetData } from './QuickRepliesBar';

function makeMessage(overrides: Partial<ChatMessage> & Pick<ChatMessage, 'mes'>): ChatMessage {
  return {
    name: 'Bob',
    is_user: true,
    is_system: false,
    send_date: '2026-12-26',
    ...overrides,
  };
}

function makeChat(overrides: Partial<Chat> = {}): Chat {
  return {
    user_name: 'Bob',
    character_name: 'Alice',
    create_date: 'today',
    chat_metadata: {},
    file_name: 'Story.jsonl',
    messages: [
      makeMessage({ mes: 'Hello Alice' }),
      makeMessage({
        name: 'Alice',
        is_user: false,
        mes: 'Hi Bob',
        extra: { reasoning: 'Alice thinks before answering' },
      }),
    ],
    ...overrides,
  };
}

function makeSummary(
  overrides: Partial<ChatSummary> & Pick<ChatSummary, 'file_name' | 'message_count'>,
): ChatSummary {
  return { character_name: 'Alice', preview: '', date: 100, ...overrides };
}

/* ── Export ─────────────────────────────────────────────────────────────── */

describe('exportChat', () => {
  const exportedAt = new Date('2026-12-26T10:00:00.000Z');
  const createDescriptor = Object.getOwnPropertyDescriptor(URL, 'createObjectURL');
  const revokeDescriptor = Object.getOwnPropertyDescriptor(URL, 'revokeObjectURL');

  afterEach(() => {
    vi.restoreAllMocks();
    if (createDescriptor) Object.defineProperty(URL, 'createObjectURL', createDescriptor);
    else Reflect.deleteProperty(URL, 'createObjectURL');
    if (revokeDescriptor) Object.defineProperty(URL, 'revokeObjectURL', revokeDescriptor);
    else Reflect.deleteProperty(URL, 'revokeObjectURL');
  });

  it('formats a Markdown transcript with metadata, role headings and collapsible reasoning', () => {
    const markdown = formatChatAsMarkdown(makeChat(), { exportedAt });

    expect(markdown).toContain('# Story');
    expect(markdown).toContain('**角色**: Alice');
    expect(markdown).toContain('**导出时间**: 2026-12-26T10:00:00.000Z');
    expect(markdown).toContain('**消息数**: 2');
    expect(markdown).toContain('### User\n\nHello Alice');
    expect(markdown).toContain(
      '### Character\n\n<details>\n<summary>思考过程</summary>\n\nAlice thinks before answering\n\n</details>\n\nHi Bob',
    );

    const withSystem = makeChat({
      messages: [makeMessage({ name: 'System', is_user: false, is_system: true, mes: 'Keep it short' })],
    });
    expect(formatChatAsMarkdown(withSystem, { exportedAt })).toContain('### System\n\nKeep it short');
  });

  it('can omit reasoning, override the title and handle empty chats', () => {
    const without = formatChatAsMarkdown(makeChat(), {
      exportedAt,
      includeReasoning: false,
      title: 'Custom export',
    });
    expect(without).toContain('# Custom export');
    expect(without).not.toContain('<details>');
    expect(without).not.toContain('Alice thinks');

    const empty = formatChatAsMarkdown(makeChat({ messages: [], character_name: '' }), { exportedAt });
    expect(empty).toContain('# Story');
    expect(empty).toContain('**角色**: 未知');
    expect(empty).toContain('（无消息）');
  });

  it('pretty-prints the full chat as JSON', () => {
    const chat = makeChat();
    const json = formatChatAsJson(chat);
    expect(json).toContain('\n  "character_name": "Alice"');
    expect(JSON.parse(json)).toEqual(chat);
  });

  it('downloads text via a temporary anchor and revokes the object URL', () => {
    const createObjectURL = vi.fn((_blob: Blob) => 'blob:mock-url');
    const revokeObjectURL = vi.fn();
    Object.defineProperty(URL, 'createObjectURL', {
      value: createObjectURL,
      configurable: true,
      writable: true,
    });
    Object.defineProperty(URL, 'revokeObjectURL', {
      value: revokeObjectURL,
      configurable: true,
      writable: true,
    });
    let clicked: { download: string; href: string; connected: boolean } | null = null;
    const clickSpy = vi
      .spyOn(HTMLAnchorElement.prototype, 'click')
      .mockImplementation(function (this: HTMLAnchorElement) {
        clicked = { download: this.download, href: this.href, connected: this.isConnected };
      });

    downloadTextFile('story.md', '# Story', 'text/markdown;charset=utf-8');

    expect(createObjectURL).toHaveBeenCalledTimes(1);
    const blob = createObjectURL.mock.calls[0]?.[0];
    expect(blob).toBeInstanceOf(Blob);
    expect(blob?.type).toBe('text/markdown;charset=utf-8');
    expect(blob?.size).toBeGreaterThan(0);
    expect(clickSpy).toHaveBeenCalledTimes(1);
    expect(clicked).toEqual({ download: 'story.md', href: 'blob:mock-url', connected: true });
    expect(revokeObjectURL).toHaveBeenCalledWith('blob:mock-url');
    expect(document.querySelector('a[download]')).toBeNull();
  });
});

/* ── Context token bar ──────────────────────────────────────────────────── */

describe('ContextTokenBar', () => {
  it.each([
    [500, 1000, '50%', 'success'],
    [690, 1000, '69%', 'success'],
    [700, 1000, '70%', 'warning'],
    [900, 1000, '90%', 'warning'],
    [910, 1000, '91%', 'danger'],
  ] as const)('colors %i/%i at %s as %s', (total, maxContext, percent, tone) => {
    render(<ContextTokenBar total={total} maxContext={maxContext} />);

    const bar = screen.getByRole('progressbar', { name: '上下文占用' });
    expect(bar).toHaveAttribute('data-tone', tone);
    expect(bar).toHaveAttribute('aria-valuenow', percent.replace('%', ''));
    expect(screen.getByText(percent)).toBeInTheDocument();
  });

  it('formats large counts compactly and clamps the bar above 100%', () => {
    const { rerender } = render(<ContextTokenBar total={1200} maxContext={8000} />);
    expect(screen.getByText('1.2k / 8k')).toBeInTheDocument();
    expect(screen.getByText('15%')).toBeInTheDocument();

    rerender(<ContextTokenBar total={1200} maxContext={1000} />);
    const bar = screen.getByRole('progressbar', { name: '上下文占用' });
    expect(bar).toHaveAttribute('data-tone', 'danger');
    expect(bar).toHaveAttribute('aria-valuenow', '100');
    expect(screen.getByText('120%')).toBeInTheDocument();

    rerender(<ContextTokenBar total={100} maxContext={0} />);
    expect(screen.getByText('0%')).toBeInTheDocument();
    expect(screen.getByRole('progressbar', { name: '上下文占用' })).toHaveAttribute('data-tone', 'success');
  });

  it('reveals the token breakdown on hover/click and computes 其他', () => {
    render(
      <ContextTokenBar
        total={900}
        maxContext={1000}
        breakdown={{ system: 200, character: 150, worldInfo: 100, conversation: 400 }}
      />,
    );
    const trigger = screen.getByRole('button', { name: '上下文用量' });
    expect(screen.queryByRole('dialog', { name: '上下文用量明细' })).toBeNull();

    fireEvent.mouseEnter(trigger);
    const dialog = screen.getByRole('dialog', { name: '上下文用量明细' });
    const rowText = (label: string) => {
      const labelEl = within(dialog).getByText(label);
      return labelEl.parentElement?.textContent ?? '';
    };
    expect(rowText('系统提示')).toContain('200');
    expect(rowText('角色设定')).toContain('150');
    expect(rowText('世界书')).toContain('100');
    expect(rowText('对话历史')).toContain('400');
    expect(rowText('其他')).toContain('50');

    fireEvent.mouseLeave(trigger);
    expect(screen.queryByRole('dialog', { name: '上下文用量明细' })).toBeNull();

    fireEvent.click(trigger);
    expect(screen.getByRole('dialog', { name: '上下文用量明细' })).toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: '上下文用量明细' })).toBeNull();

    fireEvent.click(trigger);
    expect(screen.getByRole('dialog', { name: '上下文用量明细' })).toBeInTheDocument();
    fireEvent.click(trigger);
    expect(screen.queryByRole('dialog', { name: '上下文用量明细' })).toBeNull();
  });

  it('shows live speed metrics when provided', () => {
    const { rerender } = render(
      <ContextTokenBar total={100} maxContext={1000} ttftMs={420} tokensPerSec={48} />,
    );
    expect(screen.getByText('首字 420ms · 48 tok/s')).toBeInTheDocument();

    rerender(<ContextTokenBar total={100} maxContext={1000} ttftMs={null} tokensPerSec={48.26} />);
    expect(screen.getByText('48.3 tok/s')).toBeInTheDocument();

    rerender(<ContextTokenBar total={100} maxContext={1000} ttftMs={null} tokensPerSec={null} />);
    expect(screen.queryByText(/tok\/s/)).toBeNull();
    expect(screen.queryByText(/首字/)).toBeNull();
  });
});

/* ── Cross-chat search modal ────────────────────────────────────────────── */

describe('ChatSearchModal', () => {
  const hit: ChatSearchHit = {
    characterName: 'Alice',
    fileName: 'Story.jsonl',
    chatTitle: 'Story',
    index: 4,
    snippet: 'A DRAGON appears, dragon!',
  };

  it('debounces search, renders hit details with highlighted matches and selects a hit', async () => {
    const onSearch = vi.fn(
      async (_query: string, _scope: ChatSearchScope): Promise<ChatSearchHit[]> => [hit],
    );
    const onSelectHit = vi.fn();
    const onClose = vi.fn();
    render(
      <ChatSearchModal
        open
        onClose={onClose}
        onSearch={onSearch}
        onSelectHit={onSelectHit}
        debounceMs={10}
      />,
    );

    expect(screen.getByRole('button', { name: '当前对话' })).toHaveAttribute('aria-pressed', 'true');
    const input = screen.getByRole('searchbox', { name: '搜索关键词' });
    fireEvent.change(input, { target: { value: 'dra' } });
    fireEvent.change(input, { target: { value: 'dragon' } });
    expect(onSearch).not.toHaveBeenCalled();

    await waitFor(() => expect(onSearch).toHaveBeenCalledWith('dragon', 'chat'));
    expect(onSearch).toHaveBeenCalledTimes(1);

    const list = await screen.findByRole('list', { name: '搜索结果' });
    const buttons = within(list).getAllByRole('button');
    expect(buttons).toHaveLength(1);
    const button = buttons[0];
    if (!button) throw new Error('missing result button');
    expect(within(button).getByText('Alice')).toBeInTheDocument();
    expect(within(button).getByText('Story')).toBeInTheDocument();
    expect(within(button).getByText('#4')).toBeInTheDocument();
    expect(Array.from(button.querySelectorAll('mark')).map((mark) => mark.textContent)).toEqual([
      'DRAGON',
      'dragon',
    ]);

    fireEvent.click(button);
    expect(onSelectHit).toHaveBeenCalledWith(hit);
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('searches with the selected scope and re-runs when the scope changes', async () => {
    const onSearch = vi.fn(
      async (_query: string, _scope: ChatSearchScope): Promise<ChatSearchHit[]> => [],
    );
    render(
      <ChatSearchModal open onClose={vi.fn()} onSearch={onSearch} onSelectHit={vi.fn()} debounceMs={10} />,
    );

    fireEvent.change(screen.getByRole('searchbox', { name: '搜索关键词' }), {
      target: { value: 'dragon' },
    });
    await waitFor(() => expect(onSearch).toHaveBeenLastCalledWith('dragon', 'chat'));

    fireEvent.click(screen.getByRole('button', { name: '全部对话' }));
    expect(screen.getByRole('button', { name: '全部对话' })).toHaveAttribute('aria-pressed', 'true');
    await waitFor(() => expect(onSearch).toHaveBeenLastCalledWith('dragon', 'all'));

    fireEvent.click(screen.getByRole('button', { name: '当前角色' }));
    await waitFor(() => expect(onSearch).toHaveBeenLastCalledWith('dragon', 'character'));
  });

  it('shows empty and error states', async () => {
    const onSearch = vi.fn<
      (query: string, scope: ChatSearchScope) => Promise<readonly ChatSearchHit[]>
    >();
    onSearch.mockResolvedValueOnce([]).mockRejectedValueOnce(new Error('索引不可用'));
    render(
      <ChatSearchModal open onClose={vi.fn()} onSearch={onSearch} onSelectHit={vi.fn()} debounceMs={10} />,
    );
    const input = screen.getByRole('searchbox', { name: '搜索关键词' });

    fireEvent.change(input, { target: { value: 'missing' } });
    expect(await screen.findByText('没有找到匹配的消息')).toBeInTheDocument();

    fireEvent.change(input, { target: { value: 'broken' } });
    expect(await screen.findByRole('alert')).toHaveTextContent('索引不可用');
  });

  it('does not search while closed', () => {
    const onSearch = vi.fn(async () => [hit]);
    render(
      <ChatSearchModal open={false} onClose={vi.fn()} onSearch={onSearch} onSelectHit={vi.fn()} />,
    );
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(onSearch).not.toHaveBeenCalled();
  });
});

/* ── Branch tree drawer ─────────────────────────────────────────────────── */

describe('BranchTreeDrawer', () => {
  const branchFixtures: ChatSummary[] = [
    makeSummary({ file_name: 'Story.jsonl', message_count: 3, preview: 'Root preview', date: 100 }),
    makeSummary({
      file_name: 'Story - Branch #1.jsonl',
      message_count: 5,
      preview: 'Branch one preview',
      date: 200,
      chat_metadata: { main_chat: 'Story' },
    }),
    makeSummary({
      file_name: 'Story - Branch #2.jsonl',
      message_count: 2,
      preview: 'Nested branch preview',
      date: 300,
      chat_metadata: { main_chat: 'Story - Branch #1' },
    }),
    makeSummary({ file_name: 'Other.jsonl', message_count: 1, preview: 'Other preview', date: 50 }),
    makeSummary({
      file_name: 'Branch #1 - Legacy.jsonl',
      message_count: 2,
      preview: 'Legacy preview',
      date: 25,
    }),
  ];

  it('groups nested branches under their root, highlights the active chat and switches on click', () => {
    const onSelectChat = vi.fn();
    render(
      <BranchTreeDrawer
        open
        onClose={vi.fn()}
        character="Alice"
        chats={branchFixtures}
        activeFileName="Story.jsonl"
        onSelectChat={onSelectChat}
        onCreateBranch={vi.fn()}
      />,
    );

    expect(screen.getAllByRole('region').map((region) => region.getAttribute('aria-label'))).toEqual([
      '分支组 Story',
      '分支组 Other',
      '分支组 Legacy',
    ]);

    const story = screen.getByRole('region', { name: '分支组 Story' });
    expect(within(story).getByText('2 个分支')).toBeInTheDocument();
    expect(within(story).getByText('Story - Branch #1')).toBeInTheDocument();
    expect(within(story).getByText('Story - Branch #2')).toBeInTheDocument();
    expect(within(story).getByText('5 条')).toBeInTheDocument();
    expect(within(story).getByText('Nested branch preview')).toBeInTheDocument();

    const active = story.querySelector<HTMLButtonElement>('button[aria-current="true"]');
    expect(active).not.toBeNull();
    expect(active).toHaveTextContent('Story');
    expect(active).toHaveTextContent('当前');
    expect(active).toHaveTextContent('3 条');

    const branchButton = within(story).getByText('Story - Branch #1').closest('button');
    if (!branchButton) throw new Error('missing branch switch button');
    fireEvent.click(branchButton);
    expect(onSelectChat).toHaveBeenCalledWith('Story - Branch #1.jsonl');

    const legacy = screen.getByRole('region', { name: '分支组 Legacy' });
    expect(within(legacy).getByText('Branch #1 - Legacy')).toBeInTheDocument();
    expect(within(legacy).getByText('Legacy preview')).toBeInTheDocument();
  });

  it('creates a branch from an arbitrary floor on any chat', () => {
    const onCreateBranch = vi.fn();
    render(
      <BranchTreeDrawer
        open
        onClose={vi.fn()}
        chats={branchFixtures}
        activeFileName="Story.jsonl"
        onSelectChat={vi.fn()}
        onCreateBranch={onCreateBranch}
      />,
    );
    const story = screen.getByRole('region', { name: '分支组 Story' });
    const floorInput = within(story).getByRole('spinbutton', {
      name: 'Story - Branch #1 分支楼层',
    });
    expect(floorInput).toHaveValue(4);
    expect(
      within(story).getByRole('button', { name: '从 Story - Branch #1 第 4 层创建分支' }),
    ).toBeInTheDocument();

    fireEvent.change(floorInput, { target: { value: '2' } });
    fireEvent.click(
      within(story).getByRole('button', { name: '从 Story - Branch #1 第 2 层创建分支' }),
    );
    expect(onCreateBranch).toHaveBeenCalledWith('Story - Branch #1.jsonl', 2);
  });

  it('shows an empty state when there are no chats', () => {
    render(
      <BranchTreeDrawer
        open
        onClose={vi.fn()}
        chats={[]}
        onSelectChat={vi.fn()}
        onCreateBranch={vi.fn()}
      />,
    );
    expect(screen.getByText('暂无聊天分支')).toBeInTheDocument();
  });

  it('renders nothing while closed', () => {
    render(
      <BranchTreeDrawer
        open={false}
        onClose={vi.fn()}
        chats={branchFixtures}
        onSelectChat={vi.fn()}
        onCreateBranch={vi.fn()}
      />,
    );
    expect(screen.queryByRole('dialog')).toBeNull();
  });
});

/* ── Author's note popover ──────────────────────────────────────────────── */

describe('AuthorNotePopover', () => {
  it('reads existing chat metadata and fills UI defaults', () => {
    expect(readAuthorNote(null)).toEqual({ prompt: '', depth: 4, interval: 1 });
    expect(readAuthorNote({ note_prompt: 'Stay icy', note_depth: 6, note_interval: 3 })).toEqual({
      prompt: 'Stay icy',
      depth: 6,
      interval: 3,
    });
    expect(readAuthorNote({ note_depth: '2', note_interval: 0 })).toEqual({
      prompt: '',
      depth: 2,
      interval: 1,
    });
  });

  it('loads values on open and saves prompt, depth and interval', async () => {
    const onSave = vi.fn<(note: AuthorNote) => void>();
    render(
      <AuthorNotePopover
        metadata={{ note_prompt: 'Old note', note_depth: 6, note_interval: 3 }}
        onSave={onSave}
      />,
    );

    fireEvent.click(screen.getByRole('button', { name: '作者注' }));
    const textarea = screen.getByRole('textbox', { name: '作者注内容' });
    expect(textarea).toHaveValue('Old note');
    expect(screen.getByRole('spinbutton', { name: '作者注深度' })).toHaveValue(6);
    expect(screen.getByRole('spinbutton', { name: '作者注间隔' })).toHaveValue(3);

    fireEvent.change(textarea, { target: { value: '  New note  ' } });
    fireEvent.change(screen.getByRole('spinbutton', { name: '作者注深度' }), {
      target: { value: '2' },
    });
    fireEvent.change(screen.getByRole('spinbutton', { name: '作者注间隔' }), {
      target: { value: '4' },
    });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    await waitFor(() => expect(onSave).toHaveBeenCalledWith({ prompt: 'New note', depth: 2, interval: 4 }));
    await waitFor(() => expect(screen.queryByRole('dialog', { name: '作者注' })).toBeNull());
  });

  it('defaults to empty prompt, depth 4 and interval 1', () => {
    render(<AuthorNotePopover metadata={null} onSave={vi.fn()} />);
    fireEvent.click(screen.getByRole('button', { name: '作者注' }));

    expect(screen.getByRole('textbox', { name: '作者注内容' })).toHaveValue('');
    expect(screen.getByRole('spinbutton', { name: '作者注深度' })).toHaveValue(4);
    expect(screen.getByRole('spinbutton', { name: '作者注间隔' })).toHaveValue(1);
  });

  it('clears by saving empty defaults or calling onClear', async () => {
    const onSave = vi.fn<(note: AuthorNote) => void>();
    const { unmount } = render(
      <AuthorNotePopover metadata={{ note_prompt: 'Old note' }} onSave={onSave} />,
    );
    fireEvent.click(screen.getByRole('button', { name: '作者注' }));
    fireEvent.click(screen.getByRole('button', { name: '清空' }));
    await waitFor(() => expect(onSave).toHaveBeenCalledWith({ prompt: '', depth: 4, interval: 1 }));
    unmount();

    const onSaveDedicated = vi.fn();
    const onClear = vi.fn();
    render(<AuthorNotePopover onSave={onSaveDedicated} onClear={onClear} />);
    fireEvent.click(screen.getByRole('button', { name: '作者注' }));
    fireEvent.click(screen.getByRole('button', { name: '清空' }));
    await waitFor(() => expect(onClear).toHaveBeenCalledTimes(1));
    expect(onSaveDedicated).not.toHaveBeenCalled();
  });

  it('validates depth and interval before saving', async () => {
    const onSave = vi.fn();
    render(<AuthorNotePopover onSave={onSave} />);
    fireEvent.click(screen.getByRole('button', { name: '作者注' }));

    fireEvent.change(screen.getByRole('spinbutton', { name: '作者注深度' }), {
      target: { value: '-1' },
    });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('深度必须是非负整数');

    fireEvent.change(screen.getByRole('spinbutton', { name: '作者注深度' }), {
      target: { value: '2' },
    });
    fireEvent.change(screen.getByRole('spinbutton', { name: '作者注间隔' }), {
      target: { value: '0' },
    });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('间隔必须是至少为 1 的整数');
    expect(onSave).not.toHaveBeenCalled();
  });

  it('shows async save errors, stays open and closes on Escape', async () => {
    const onSave = vi.fn(async () => {
      throw new Error('网络中断');
    });
    render(<AuthorNotePopover onSave={onSave} />);
    fireEvent.click(screen.getByRole('button', { name: '作者注' }));
    fireEvent.click(screen.getByRole('button', { name: '保存' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('网络中断');
    expect(screen.getByRole('dialog', { name: '作者注' })).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('dialog', { name: '作者注' })).toBeNull();
  });
});

/* ── Quick replies bar ──────────────────────────────────────────────────── */

describe('QuickRepliesBar', () => {
  const quickSets: QuickReplySetData[] = [
    {
      name: '日常',
      qrList: [
        { id: 1, label: '打招呼', message: '/wave', icon: '👋' },
        { id: 2, label: '隐藏项', message: '/hidden', isHidden: true },
        { id: 3, label: '', message: '/nod', icon: 'fa-solid fa-face-smile' },
      ],
    },
    { name: '战斗', qrList: [{ id: 4, label: '掷骰', message: '/roll 1d20' }] },
  ];

  it('renders visible replies, runs them, switches sets and exposes add/edit controls', () => {
    const onRunQuickReply = vi.fn();
    const onSelectSet = vi.fn();
    const onAdd = vi.fn();
    const onEdit = vi.fn();
    render(
      <QuickRepliesBar
        sets={quickSets}
        onSelectSet={onSelectSet}
        onRunQuickReply={onRunQuickReply}
        onAdd={onAdd}
        onEdit={onEdit}
      />,
    );

    expect(screen.getByRole('button', { name: /打招呼/ })).toBeInTheDocument();
    expect(screen.queryByText('隐藏项')).toBeNull();
    expect(screen.getByRole('button', { name: '/nod' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: /打招呼/ }));
    expect(onRunQuickReply).toHaveBeenCalledWith('/wave');

    const setSelect = screen.getByRole('combobox', { name: '快捷回复集' });
    fireEvent.change(setSelect, { target: { value: '战斗' } });
    expect(onSelectSet).toHaveBeenCalledWith('战斗');
    expect(screen.queryByRole('button', { name: /打招呼/ })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: '掷骰' }));
    expect(onRunQuickReply).toHaveBeenCalledWith('/roll 1d20');

    fireEvent.click(screen.getByRole('button', { name: '新建快捷回复' }));
    expect(onAdd).toHaveBeenCalledTimes(1);
    fireEvent.click(screen.getByRole('button', { name: '编辑快捷回复' }));
    expect(onEdit).toHaveBeenCalledWith('战斗');
  });

  it('renders nothing with no sets and no actions, and still offers add when empty', () => {
    const { unmount } = render(<QuickRepliesBar sets={[]} onRunQuickReply={vi.fn()} />);
    expect(screen.queryByRole('region', { name: '快捷回复' })).toBeNull();
    unmount();

    const onAdd = vi.fn();
    render(<QuickRepliesBar sets={[]} onRunQuickReply={vi.fn()} onAdd={onAdd} />);
    fireEvent.click(screen.getByRole('button', { name: '新建快捷回复' }));
    expect(onAdd).toHaveBeenCalledTimes(1);
  });
});
