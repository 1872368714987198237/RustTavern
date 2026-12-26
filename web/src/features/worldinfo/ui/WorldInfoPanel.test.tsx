import { beforeEach, describe, expect, it, vi } from 'vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactElement } from 'react';
import * as api from '../api';
import type { WorldInfoActivation, WorldInfoBook } from '../types';
import { WorldInfoActivateModal } from './WorldInfoActivateModal';
import { WorldInfoEditorDrawer } from './WorldInfoEditorDrawer';
import { WorldInfoPanel } from './WorldInfoPanel';

vi.mock('../api', () => ({
  listWorldInfo: vi.fn(),
  getWorldInfo: vi.fn(),
  saveWorldInfo: vi.fn(),
  deleteWorldInfo: vi.fn(),
  activateWorldInfo: vi.fn(),
}));

const mocked = vi.mocked(api);

function renderWithQuery(ui: ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}

const BOOK: WorldInfoBook = {
  name: '旧巷传说',
  entries: [
    {
      uid: 0,
      comment: '茶馆',
      key: ['茶馆'],
      content: '旧内容',
      constant: false,
      disable: false,
      order: 100,
      position: 0,
      depth: 4,
      raw: { uid: 0, selective: true },
    },
    {
      uid: 1,
      comment: '雨',
      key: ['雨'],
      content: '雨声',
      constant: true,
      disable: false,
      order: 90,
      position: 4,
      depth: 2,
      raw: { uid: 1 },
    },
  ],
};

const ACTIVATION: WorldInfoActivation = {
  before: ['before'],
  after: [],
  examples: [],
  depth_entries: [],
  author_note_before: [],
  author_note_after: [],
  outlets: {},
  activated: [
    {
      world: '旧巷传说',
      uid: 0,
      comment: '茶馆轶事',
      content: '茶馆里藏着一段旧事。',
      order: 100,
      position: 'before',
    },
  ],
  loops: 1,
  budget_overflowed: false,
  entries_in_scope: 5,
  settings: { depth: 2, budget_percent: 25, recursive: false },
};

beforeEach(() => {
  vi.clearAllMocks();
  mocked.listWorldInfo.mockResolvedValue([]);
  mocked.getWorldInfo.mockResolvedValue(BOOK);
  mocked.saveWorldInfo.mockResolvedValue({ saved: true, name: '旧巷传说' });
  mocked.deleteWorldInfo.mockResolvedValue({ deleted: true });
  mocked.activateWorldInfo.mockResolvedValue(ACTIVATION);
});

describe('WorldInfoPanel', () => {
  it('lists books, creates a new book and deletes one after confirmation', async () => {
    mocked.listWorldInfo.mockResolvedValue([
      { name: '旧巷传说', entryCount: 3 },
      { name: '茶馆' },
    ]);

    renderWithQuery(<WorldInfoPanel />);

    expect(await screen.findByText('旧巷传说')).toBeInTheDocument();
    expect(screen.getByText('3 个条目')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '新建世界书' }));
    fireEvent.change(screen.getByLabelText('世界书名称'), { target: { value: ' 新设定 ' } });
    fireEvent.click(screen.getByRole('button', { name: '创建' }));

    expect(await screen.findByRole('dialog', { name: '新建世界书 · 新设定' })).toBeInTheDocument();
    fireEvent.click(await screen.findByRole('button', { name: '添加条目' }));
    expect(screen.getByRole('heading', { name: '条目 #0' })).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('备注 (comment)'), { target: { value: '雨巷' } });
    fireEvent.change(screen.getByLabelText('关键词 (key)'), { target: { value: '雨, 巷子' } });
    fireEvent.change(screen.getByLabelText('内容 (content)'), { target: { value: '青石板路' } });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    await waitFor(() => {
      expect(mocked.saveWorldInfo).toHaveBeenCalledWith('新设定', [
        expect.objectContaining({
          uid: 0,
          comment: '雨巷',
          key: ['雨', '巷子'],
          content: '青石板路',
          order: 100,
          position: 0,
          depth: 4,
        }),
      ]);
    });

    fireEvent.click(screen.getByRole('button', { name: '删除 旧巷传说' }));
    fireEvent.click(screen.getByRole('button', { name: '删除' }));
    await waitFor(() => expect(mocked.deleteWorldInfo).toHaveBeenCalledWith('旧巷传说'));
  });

  it('edits entries, toggles flags, adds and removes entries, then saves', async () => {
    renderWithQuery(<WorldInfoEditorDrawer open name="旧巷传说" onClose={() => undefined} />);

    const commentInput = await screen.findByLabelText('备注 (comment)');
    expect(commentInput).toHaveValue('茶馆');
    fireEvent.change(commentInput, { target: { value: '老茶馆' } });
    fireEvent.change(screen.getByLabelText('关键词 (key)'), { target: { value: '茶馆, 雨' } });
    fireEvent.change(screen.getByLabelText('内容 (content)'), { target: { value: '新内容' } });
    fireEvent.change(screen.getByLabelText('顺序 (order)'), { target: { value: '120' } });
    fireEvent.change(screen.getByLabelText('深度 (depth)'), { target: { value: '3' } });
    fireEvent.change(screen.getByLabelText('位置 (position)'), { target: { value: '4' } });

    const constantSwitch = screen.getByRole('switch', { name: /常驻/ });
    fireEvent.click(constantSwitch);
    expect(constantSwitch).toHaveAttribute('aria-checked', 'true');

    fireEvent.click(screen.getByRole('button', { name: '添加条目' }));
    expect(screen.getByRole('heading', { name: '条目 #2' })).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('备注 (comment)'), { target: { value: '临时' } });
    fireEvent.click(screen.getByRole('button', { name: '删除条目' }));
    expect(screen.queryByRole('heading', { name: '条目 #2' })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    await waitFor(() => {
      expect(mocked.saveWorldInfo).toHaveBeenCalledWith('旧巷传说', [
        expect.objectContaining({
          uid: 0,
          comment: '老茶馆',
          key: ['茶馆', '雨'],
          content: '新内容',
          constant: true,
          order: 120,
          position: 4,
          depth: 3,
          raw: { uid: 0, selective: true },
        }),
        expect.objectContaining({ uid: 1, comment: '雨' }),
      ]);
    });
  });

  it('runs the dry-run activation preview with sample chat lines', async () => {
    renderWithQuery(<WorldInfoActivateModal open onClose={() => undefined} />);

    const textarea = screen.getByLabelText('示例聊天（每行一条，从旧到新）');
    fireEvent.change(textarea, { target: { value: '茶馆里传来琴声\n雨还在下' } });
    fireEvent.click(screen.getByRole('button', { name: '运行激活测试' }));

    await waitFor(() => {
      expect(mocked.activateWorldInfo).toHaveBeenCalledWith({
        messages: ['茶馆里传来琴声', '雨还在下'],
        dry_run: true,
        max_context: 4096,
      });
    });

    expect(await screen.findByText('茶馆轶事')).toBeInTheDocument();
    expect(screen.getByText('茶馆里藏着一段旧事。')).toBeInTheDocument();
    expect(screen.getByText('范围内 5 条')).toBeInTheDocument();
    expect(screen.getByText('预算正常')).toBeInTheDocument();
  });

  it('does not call activation when every sample line is empty', async () => {
    renderWithQuery(<WorldInfoActivateModal open onClose={() => undefined} />);

    fireEvent.change(screen.getByLabelText('示例聊天（每行一条，从旧到新）'), { target: { value: '   \n  ' } });
    fireEvent.click(screen.getByRole('button', { name: '运行激活测试' }));

    expect(mocked.activateWorldInfo).not.toHaveBeenCalled();
  });
});
