import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { setTimeout as sleep } from 'node:timers/promises';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ReactElement } from 'react';
import * as api from '../api';
import type { PresetDocument, PresetType } from '../types';
import { PresetsPanel } from './PresetsPanel';

vi.mock('../api', () => ({
  listPresets: vi.fn(),
  getPreset: vi.fn(),
  savePreset: vi.fn(),
  savePresetKeepalive: vi.fn(),
  deletePreset: vi.fn(),
  previewWorldInfoActivation: vi.fn(),
}));

const mocked = vi.mocked(api);

function renderWithQuery(ui: ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}

const PROMPTS = [
  { identifier: 'main', name: 'Main Prompt', system_prompt: true, role: 'system', content: 'Hello', custom: 'keep' },
  { identifier: 'chatHistory', name: 'Chat History', system_prompt: true, marker: true },
  { identifier: 'deep', name: 'Deep Note', role: 'user', content: 'Remember the rain', injection_position: 1, injection_depth: 4 },
];

const CHAT_DOCUMENT: PresetDocument = {
  name: 'Default',
  presetType: 'chat_completion',
  data: {
    custom_field: 'keep',
    temperature: 0.8,
    openai_max_context: 8192,
    openai_max_tokens: 512,
    top_p: 0.9,
    frequency_penalty: 0,
    presence_penalty: 0.1,
    top_k: 40,
    prompts: PROMPTS,
    prompt_order: [
      { character_id: 100000, order: [{ identifier: 'main', enabled: true }] },
      {
        character_id: 100001,
        order: [
          { identifier: 'main', enabled: true },
          { identifier: 'chatHistory', enabled: true },
          { identifier: 'deep', enabled: false },
        ],
      },
    ],
  },
};

const OTHER_DOCUMENT: PresetDocument = {
  name: '角色扮演',
  presetType: 'chat_completion',
  data: { prompts: [{ identifier: 'main', name: 'Main', content: 'Other' }], temperature: 1 },
};

const DEFAULT_ROW = { name: /Default\s*chat_completion/ };

async function openStudio() {
  const view = renderWithQuery(<PresetsPanel />);
  fireEvent.click(await screen.findByRole('button', DEFAULT_ROW));
  await screen.findByRole('region', { name: '预设工作台' });
  return view;
}

function lastSavedData(): Record<string, unknown> {
  const calls = mocked.savePreset.mock.calls;
  const last = calls.at(-1);
  if (!last) throw new Error('savePreset was not called');
  return last[2];
}

beforeEach(() => {
  vi.clearAllMocks();
  mocked.listPresets.mockImplementation((presetType: PresetType) =>
    Promise.resolve(presetType === 'reasoning' ? ['DeepSeek'] : ['Default', '角色扮演']),
  );
  mocked.getPreset.mockImplementation(async (_type, name) =>
    name === '角色扮演' ? OTHER_DOCUMENT : CHAT_DOCUMENT,
  );
  mocked.savePreset.mockImplementation((_presetType, name) => Promise.resolve({ saved: true, name }));
  mocked.deletePreset.mockResolvedValue({ deleted: true });
  mocked.savePresetKeepalive.mockResolvedValue({ saved: true, name: 'Default' });
});

afterEach(() => vi.useRealTimers());

describe('PresetsPanel', () => {
  it('switches preset kinds and deletes a preset after confirmation', async () => {
    renderWithQuery(<PresetsPanel />);

    expect(await screen.findByText('Default')).toBeInTheDocument();
    expect(mocked.listPresets).toHaveBeenCalledWith('chat_completion', expect.any(AbortSignal));

    fireEvent.click(screen.getByRole('link', { name: 'reasoning' }));
    expect(await screen.findByText('DeepSeek')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '删除 DeepSeek' }));
    fireEvent.click(screen.getByRole('button', { name: '删除' }));

    await waitFor(() => expect(mocked.deletePreset).toHaveBeenCalledWith('reasoning', 'DeepSeek'));
  });

  it('edits non-chat presets as a JSON object', async () => {
    mocked.getPreset.mockResolvedValue({
      name: 'Simple',
      presetType: 'sysprompt',
      data: { name: 'Simple', content: 'Hi' },
    });

    mocked.listPresets.mockImplementation(async (presetType) => (presetType === 'sysprompt' ? ['Simple'] : []));

    renderWithQuery(<PresetsPanel />);
    fireEvent.click(await screen.findByRole('link', { name: 'sysprompt' }));
    fireEvent.click(await screen.findByRole('button', { name: /Simple\s*sysprompt/ }));

    const editor = await screen.findByLabelText('预设数据 (JSON)');
    fireEvent.change(editor, { target: { value: '{"name":"Simple","content":"New"}' } });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    await waitFor(() =>
      expect(mocked.savePreset).toHaveBeenCalledWith('sysprompt', 'Simple', { name: 'Simple', content: 'New' }),
    );
  });
});

describe('Preset Studio auto-save', () => {
  it('debounces entry edits into one whole-preset save, keeping unknown fields and groups', async () => {
    await openStudio();
    const content = await screen.findByLabelText('提示词内容');
    expect(content).toHaveValue('Hello');

    fireEvent.change(content, { target: { value: 'Updated main' } });
    fireEvent.change(content, { target: { value: 'Updated main again' } });
    // Well inside the 600 ms debounce window: nothing on the wire yet.
    await sleep(300);
    expect(mocked.savePreset).not.toHaveBeenCalled();

    await waitFor(() => expect(mocked.savePreset).toHaveBeenCalledTimes(1));
    expect(mocked.savePreset).toHaveBeenCalledWith('chat_completion', 'Default', {
      custom_field: 'keep',
      temperature: 0.8,
      openai_max_context: 8192,
      openai_max_tokens: 512,
      top_p: 0.9,
      frequency_penalty: 0,
      presence_penalty: 0.1,
      top_k: 40,
      prompts: [
        { identifier: 'main', name: 'Main Prompt', system_prompt: true, role: 'system', content: 'Updated main again', custom: 'keep' },
        { identifier: 'chatHistory', name: 'Chat History', system_prompt: true, marker: true },
        { identifier: 'deep', name: 'Deep Note', role: 'user', content: 'Remember the rain', injection_position: 1, injection_depth: 4 },
      ],
      prompt_order: [
        { character_id: 100000, order: [{ identifier: 'main', enabled: true }] },
        {
          character_id: 100001,
          order: [
            { identifier: 'main', enabled: true },
            { identifier: 'chatHistory', enabled: true },
            { identifier: 'deep', enabled: false },
          ],
        },
      ],
    });
    expect(await screen.findByText(/已自动保存 \d{2}:\d{2}:\d{2}/)).toBeInTheDocument();
  });

  it('flushes a pending save immediately when switching to another preset or leaving', async () => {
    await openStudio();
    const content = await screen.findByLabelText('提示词内容');
    fireEvent.change(content, { target: { value: 'Flush me' } });
    expect(mocked.savePreset).not.toHaveBeenCalled();

    fireEvent.change(screen.getByRole('combobox', { name: '当前预设' }), { target: { value: '角色扮演' } });

    expect(mocked.savePreset).toHaveBeenCalledTimes(1);
    expect(mocked.savePreset).toHaveBeenCalledWith('chat_completion', 'Default', expect.objectContaining({
      prompts: expect.arrayContaining([expect.objectContaining({ identifier: 'main', content: 'Flush me' })]),
    }));

    // The studio now edits the other preset; its own edit is saved under its own name.
    const other = await screen.findByLabelText('提示词内容');
    await waitFor(() => expect(other).toHaveValue('Other'));
    mocked.savePreset.mockClear();
    fireEvent.change(other, { target: { value: 'Other edited' } });
    fireEvent.click(screen.getByRole('button', { name: '返回预设列表' }));

    expect(mocked.savePreset).toHaveBeenCalledWith('chat_completion', '角色扮演', expect.objectContaining({
      prompts: [expect.objectContaining({ identifier: 'main', content: 'Other edited' })],
    }));
    await screen.findByRole('button', DEFAULT_ROW);
  });

  it('flushes on unmount so edits made right before leaving are never lost', async () => {
    const view = await openStudio();
    const content = await screen.findByLabelText('提示词内容');
    fireEvent.change(content, { target: { value: 'Last second edit' } });
    expect(mocked.savePreset).not.toHaveBeenCalled();

    view.unmount();

    expect(mocked.savePreset).toHaveBeenCalledTimes(1);
    expect(mocked.savePreset).toHaveBeenCalledWith('chat_completion', 'Default', expect.objectContaining({
      prompts: expect.arrayContaining([expect.objectContaining({ content: 'Last second edit' })]),
    }));
  });

  it('reorders entries with the up/down buttons and drag-and-drop, then auto-saves the new order', async () => {
    await openStudio();
    const studio = screen.getByRole('region', { name: '预设工作台' });
    const list = within(studio).getByRole('list');
    expect(within(list).getAllByRole('switch').map((toggle) => toggle.getAttribute('aria-label'))).toEqual([
      '启用 Main Prompt',
      '启用 Chat History',
      '启用 Deep Note',
    ]);

    fireEvent.click(within(list).getAllByRole('button', { name: '下移' })[0]!);
    await waitFor(() => expect(lastSavedData().prompt_order).toEqual([
      { character_id: 100000, order: [{ identifier: 'main', enabled: true }] },
      {
        character_id: 100001,
        order: [
          { identifier: 'chatHistory', enabled: true },
          { identifier: 'main', enabled: true },
          { identifier: 'deep', enabled: false },
        ],
      },
    ]));

    const dataTransfer = { setData: vi.fn(), getData: () => 'deep', effectAllowed: '' };
    const rows = within(list).getAllByRole('listitem');
    fireEvent.dragStart(rows[2]!, { dataTransfer });
    fireEvent.drop(rows[0]!, { dataTransfer });

    await waitFor(() =>
      expect(
        (lastSavedData().prompt_order as { order: { identifier: string }[] }[])[1]?.order.map((item) => item.identifier),
      ).toEqual(['deep', 'chatHistory', 'main']),
    );
  });

  it('toggles, duplicates, adds and deletes entries through the same auto-save', async () => {
    await openStudio();
    const list = () => screen.getByRole('list');

    fireEvent.click(within(list()).getByRole('switch', { name: '启用 Deep Note' }));
    await waitFor(() =>
      expect((lastSavedData().prompt_order as Array<{ order: Array<{ enabled: boolean }> }>)[1]?.order[2]?.enabled).toBe(true),
    );

    fireEvent.click(within(list()).getAllByRole('button', { name: '复制条目' })[0]!);
    await waitFor(() => expect(lastSavedData().prompts).toHaveLength(4));
    expect(lastSavedData().prompts).toEqual(
      expect.arrayContaining([expect.objectContaining({ name: 'Main Prompt 副本', content: 'Hello' })]),
    );

    fireEvent.click(within(list()).getAllByRole('button', { name: '删除条目' })[0]!);
    // Deleting "Main Prompt" leaves its copy: the copy is appended after the original definitions.
    await waitFor(() => {
      const identifiers = (lastSavedData().prompts as Array<{ identifier: string }>).map((prompt) => prompt.identifier);
      expect(identifiers).toEqual(['chatHistory', 'deep', expect.stringMatching(/^prompt-/)]);
    });

    fireEvent.click(screen.getByRole('button', { name: '新建条目' }));
    await screen.findByLabelText('提示词内容');
    await waitFor(() => expect(lastSavedData().prompts).toHaveLength(3));
    const added = (lastSavedData().prompts as Array<{ identifier: string; role: string }>)[2];
    expect(added).toMatchObject({ role: 'system' });
  });

  it('inserts a macro at the caret and shows the live token estimate', async () => {
    await openStudio();
    const content = (await screen.findByLabelText('提示词内容')) as HTMLTextAreaElement;
    fireEvent.change(content, { target: { value: '', selectionStart: 0, selectionEnd: 0 } });
    content.setSelectionRange(0, 0);

    fireEvent.click(screen.getByRole('button', { name: '{{char}}' }));
    expect(content).toHaveValue('{{char}}');
    expect(screen.getByText(/^8 字符 · ~\d+ tok$/)).toBeInTheDocument();
  });

  it('saves sampling parameters and refuses to write invalid ones', async () => {
    await openStudio();
    fireEvent.click(screen.getByRole('tab', { name: '采样与上下文参数' }));

    fireEvent.change(screen.getByLabelText('temperature'), { target: { value: '0.65' } });
    await waitFor(() => expect(lastSavedData()).toMatchObject({ temperature: 0.65, top_k: 40 }));

    fireEvent.change(screen.getByLabelText('min_p'), { target: { value: '0.05' } });
    fireEvent.click(screen.getByRole('switch', { name: 'show_thoughts' }));
    await waitFor(() =>
      expect(lastSavedData()).toMatchObject({ min_p: 0.05, show_thoughts: true, temperature: 0.65, custom_field: 'keep' }),
    );

    mocked.savePreset.mockClear();
    fireEvent.change(screen.getByLabelText('top_p'), { target: { value: 'abc' } });
    await screen.findByText(/采样参数不是有效数字/);
    expect(mocked.savePreset).not.toHaveBeenCalled();
  });

  it('surfaces a failed save with a retry action', async () => {
    mocked.savePreset.mockRejectedValueOnce(new Error('磁盘已满'));
    await openStudio();
    fireEvent.change(await screen.findByLabelText('提示词内容'), { target: { value: 'Retry me' } });

    expect(await screen.findByText('磁盘已满')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '重试' }));
    await waitFor(() => expect(mocked.savePreset).toHaveBeenCalledTimes(2));
    expect(await screen.findByText(/已自动保存/)).toBeInTheDocument();
  });

  it('offers to load the latest copy when another device changed the preset', async () => {
    await openStudio();
    await screen.findByLabelText('提示词内容');

    act(() => {
      window.dispatchEvent(new CustomEvent('rusttavern:remote-resource-changed', { detail: { resource: 'worldinfo' } }));
    });
    expect(screen.queryByText(/另一台设备更新了此预设/)).not.toBeInTheDocument();

    act(() => {
      window.dispatchEvent(new CustomEvent('rusttavern:remote-resource-changed', { detail: { resource: 'preset', name: 'Default' } }));
    });
    expect(await screen.findByText(/另一台设备更新了此预设/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '加载最新' }));
    await waitFor(() => expect(mocked.getPreset).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(screen.queryByText(/另一台设备更新了此预设/)).not.toBeInTheDocument());
  });

  it('filters the prompt order by search and state', async () => {
    await openStudio();
    const names = () => screen.getAllByRole('listitem').map((row) => row.textContent ?? '');

    expect(names()).toHaveLength(3);
    fireEvent.change(screen.getByRole('searchbox', { name: '搜索条目' }), { target: { value: 'rain' } });
    expect(names()).toHaveLength(1);
    expect(names()[0]).toContain('Deep Note');

    fireEvent.change(screen.getByRole('searchbox', { name: '搜索条目' }), { target: { value: '' } });
    fireEvent.click(screen.getByRole('button', { name: '已禁用' }));
    expect(names()).toHaveLength(1);
    expect(names()[0]).toContain('Deep Note');

    fireEvent.click(screen.getByRole('button', { name: '深度注入' }));
    expect(names()).toHaveLength(1);
    expect(names()[0]).toContain('@D4');
  });

  it('creates a preset from the studio and opens it', async () => {
    await openStudio();
    fireEvent.click(screen.getByRole('button', { name: '新建预设' }));
    fireEvent.change(await screen.findByLabelText('预设名称'), { target: { value: '新预设' } });
    fireEvent.click(screen.getByRole('button', { name: '创建' }));

    await waitFor(() =>
      expect(mocked.savePreset).toHaveBeenCalledWith('chat_completion', '新预设', expect.objectContaining({ temperature: 1 })),
    );
    await waitFor(() => expect(screen.getByRole('combobox', { name: '当前预设' })).toHaveValue('新预设'));
  });
});

describe('Preset Studio context budget', () => {
  const footer = () => screen.getByRole('group', { name: '上下文预算' });
  /** Edits the context limit on the sampling tab, then returns to the prompt order. */
  async function contextLimit(value: string) {
    fireEvent.click(screen.getByRole('tab', { name: '采样与上下文参数' }));
    fireEvent.change(screen.getByLabelText('最大上下文 (tokens)'), { target: { value } });
    fireEvent.click(screen.getByRole('tab', { name: '提示词编排（Prompt Order）' }));
  }

  it('shows what the enabled entries and the reply leave to the history, and warns as the context fills', async () => {
    await openStudio();
    // "Hello" is ~2 tok; the disabled entry and the marker cost nothing.
    expect(footer()).toHaveTextContent('预设条目 ~2 tok · 回复预留 512 tok · 对话历史可用 7,678 / 8,192 tok');
    expect(within(footer()).getByText('6%')).toHaveClass('text-success');

    await contextLimit('600');
    expect(footer()).toHaveTextContent('对话历史可用 86 / 600 tok');
    expect(within(footer()).getByText('86%')).toHaveClass('text-warning');

    await contextLimit('500');
    expect(footer()).toHaveTextContent('对话历史可用 0 / 500 tok');
    expect(within(footer()).getByText('超出 14 tok')).toHaveClass('text-danger');

    // A blank limit is not a number: the budget falls back to the default context.
    await contextLimit('');
    expect(footer()).toHaveTextContent('对话历史可用 7,678 / 8,192 tok');
  });
});

describe('Preset Studio world info preview', () => {
  it('scans the sample text and lists the activated and the skipped entries', async () => {
    mocked.previewWorldInfoActivation.mockResolvedValue({
      entriesInScope: 3,
      budgetOverflowed: true,
      activatedTokens: 21,
      reports: [
        { world: '设定', uid: 0, comment: '战斗规则', keys: ['战斗'], constant: false, activated: true, skipReason: null, matchedKeys: ['战斗'], position: 'at_depth', depth: 4, content: '战斗时先判定先攻。', tokens: 12 },
        { world: '设定', uid: 1, comment: '酒馆菜单', keys: ['21点'], constant: false, activated: true, skipReason: null, matchedKeys: ['21点'], position: 'before', depth: 0, content: '酒馆供应蜜酒。', tokens: 9 },
        { world: '角色', uid: 0, comment: '', keys: ['王都'], constant: false, activated: false, skipReason: 'no keys matched', matchedKeys: [], position: 'after', depth: 0, content: '王都的城墙高耸。', tokens: 7 },
      ],
    });
    await openStudio();
    fireEvent.click(screen.getByRole('tab', { name: '世界书激活预览' }));

    const sample = screen.getByRole('textbox', { name: '示例对话文本' });
    fireEvent.click(screen.getByRole('button', { name: '战斗' }));
    fireEvent.click(screen.getByRole('button', { name: '21点' }));
    expect(sample).toHaveValue('战斗，21点');
    fireEvent.click(screen.getByRole('button', { name: '检测命中' }));

    await waitFor(() => expect(mocked.previewWorldInfoActivation).toHaveBeenCalledTimes(1));
    expect(mocked.previewWorldInfoActivation).toHaveBeenCalledWith('战斗，21点', 8192);
    const result = await screen.findByRole('region', { name: '激活结果' });
    expect(await within(result).findByText('命中 2 条')).toBeInTheDocument();
    expect(result).toHaveTextContent('激活约 21 tok');
    expect(result).toHaveTextContent('范围内 3 条');
    expect(result).toHaveTextContent('超出预算，部分条目被跳过');
    expect(result).toHaveTextContent('战斗规则');
    expect(result).toHaveTextContent('深度注入 @D4');
    expect(result).toHaveTextContent('酒馆菜单');
    expect(result).toHaveTextContent('角色定义之后');
    // An untitled entry is listed under its book, with why it was passed over.
    expect(within(result).getAllByText('角色')).toHaveLength(2);
    expect(result).toHaveTextContent('跳过：no keys matched');
  });

  it('says so when no worldbook is in scope', async () => {
    mocked.previewWorldInfoActivation.mockResolvedValue({ entriesInScope: 0, budgetOverflowed: false, activatedTokens: 0, reports: [] });
    await openStudio();
    fireEvent.click(screen.getByRole('tab', { name: '世界书激活预览' }));
    expect(screen.getByText('还没有检测结果')).toBeInTheDocument();

    fireEvent.change(screen.getByRole('textbox', { name: '示例对话文本' }), { target: { value: '武器' } });
    fireEvent.click(screen.getByRole('button', { name: '检测命中' }));

    expect(await screen.findByText('尚未配置世界书')).toBeInTheDocument();
    expect(mocked.previewWorldInfoActivation).toHaveBeenCalledWith('武器', 8192);
  });
});
