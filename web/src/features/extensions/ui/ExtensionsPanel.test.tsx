import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { useToastStore } from '@/shared/model/uiStore';
import * as api from '../api';
import { piRuntime } from '../lib/piRuntime';
import { useExtensionsStore } from '../model/extensionsStore';
import type { PiExtensionDetail, PiExtensionSummary } from '../model/types';
import { ExtensionsPanel } from './ExtensionsPanel';

vi.mock('../api', () => ({
  listExtensions: vi.fn(),
  getExtension: vi.fn(),
  createExtension: vi.fn(),
  updateExtension: vi.fn(),
  patchExtension: vi.fn(),
  deleteExtension: vi.fn(),
}));

const mocked = vi.mocked(api);

const SOURCE = `export default function (pi) {
  pi.registerTool({
    name: 'table_ping',
    description: 'ping',
    parameters: { type: 'object', properties: {} },
    execute() { return 'pong'; },
  });
  pi.registerCommand({
    name: 'ping',
    description: 'ping command',
    execute() { return 'pong'; },
  });
}`;

const helperSummary: PiExtensionSummary = {
  id: 'bj-helper',
  name: '黑杰克助手',
  description: '监听牌局结算事件',
  version: '1.0.0',
  builtin: false,
  enabled: true,
  tool_count: 2,
  command_count: 1,
  last_error: null,
};

const helperDetail: PiExtensionDetail = { ...helperSummary, source: SOURCE };

const builtinSummary: PiExtensionSummary = {
  id: 'core-rules',
  name: '核心规则',
  description: '随前端内置',
  version: '0.1.0',
  builtin: true,
  enabled: false,
  tool_count: 0,
  command_count: 0,
  last_error: null,
};

const brokenSummary: PiExtensionSummary = {
  id: 'broken',
  name: '损坏扩展',
  description: '旧版本扩展',
  version: '0.0.1',
  builtin: false,
  enabled: false,
  last_error: '旧错误',
};

beforeEach(() => {
  vi.clearAllMocks();
  piRuntime.reset();
  useExtensionsStore.getState().reset();
  useToastStore.setState({ toasts: [] });
  mocked.listExtensions.mockResolvedValue([helperSummary, builtinSummary, brokenSummary]);
  mocked.getExtension.mockResolvedValue(helperDetail);
  mocked.patchExtension.mockResolvedValue({ ...helperDetail, enabled: false });
  mocked.deleteExtension.mockResolvedValue({ deleted: true });
});

describe('ExtensionsPanel', () => {
  it('lists extensions with badges, runtime counts and toggles enabled state', async () => {
    render(<ExtensionsPanel />);
    await waitFor(() => expect(screen.getByText('黑杰克助手')).toBeInTheDocument());
    expect(screen.getByText('内置')).toBeInTheDocument();
    expect(screen.getByText('出错')).toBeInTheDocument();
    expect(screen.getByText('旧错误')).toBeInTheDocument();
    await waitFor(() => expect(screen.getAllByText('1 工具').length).toBeGreaterThan(0));

    const toggle = screen.getByRole('switch', { name: '启用 黑杰克助手' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(toggle);
    await waitFor(() => expect(mocked.patchExtension).toHaveBeenCalledWith('bj-helper', { enabled: false }));
    await waitFor(() =>
      expect(screen.getByRole('switch', { name: '启用 黑杰克助手' })).toHaveAttribute('aria-checked', 'false'),
    );
    expect(useToastStore.getState().toasts.some((item) => item.title === '扩展已停用')).toBe(true);
  });

  it('creates a new extension from the starter template and hot-reloads it', async () => {
    mocked.listExtensions.mockResolvedValue([]);
    const createdDetail: PiExtensionDetail = {
      id: 'table-assistant',
      name: '牌桌助手',
      description: '新扩展',
      version: '1.0.0',
      builtin: false,
      enabled: true,
      last_error: null,
      source: SOURCE,
    };
    mocked.createExtension.mockResolvedValue(createdDetail);

    render(<ExtensionsPanel />);
    await waitFor(() => expect(screen.getByText('还没有扩展')).toBeInTheDocument());
    fireEvent.click(screen.getAllByRole('button', { name: /新建单文件扩展/ })[0]!);

    const dialog = screen.getByRole('dialog', { name: '新建单文件扩展' });
    const textarea = within(dialog).getByLabelText('扩展源码') as HTMLTextAreaElement;
    expect(textarea.value).toContain('export default function(pi)');
    expect(within(dialog).getByText('语法检查通过')).toBeInTheDocument();

    fireEvent.change(within(dialog).getByLabelText('扩展名称'), { target: { value: '牌桌助手' } });
    fireEvent.change(within(dialog).getByLabelText('扩展说明'), { target: { value: '新扩展' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存并热重载' }));

    await waitFor(() =>
      expect(mocked.createExtension).toHaveBeenCalledWith(
        expect.objectContaining({ name: '牌桌助手', description: '新扩展' }),
      ),
    );
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByText('牌桌助手')).toBeInTheDocument());
    expect(piRuntime.getTools().map((tool) => tool.name)).toEqual(['table_ping']);
    expect(useToastStore.getState().toasts.some((item) => item.title === '扩展已创建')).toBe(true);
  });

  it('edits an existing extension, blocks invalid syntax live, and saves via PUT', async () => {
    const updatedDetail: PiExtensionDetail = { ...helperDetail, source: SOURCE.replace('table_ping', 'table_ping_v2') };
    mocked.updateExtension.mockResolvedValue(updatedDetail);

    render(<ExtensionsPanel />);
    await waitFor(() => expect(screen.getByText('黑杰克助手')).toBeInTheDocument());
    fireEvent.click(screen.getByRole('button', { name: '编辑 黑杰克助手' }));

    const dialog = await screen.findByRole('dialog', { name: '编辑单文件扩展' });
    const textarea = within(dialog).getByLabelText('扩展源码') as HTMLTextAreaElement;
    await waitFor(() => expect(textarea.value).toBe(SOURCE));

    fireEvent.change(textarea, { target: { value: 'export default function(pi) {' } });
    expect(within(dialog).getByRole('status').textContent).toMatch(/扩展语法错误/);
    expect(within(dialog).getByRole('button', { name: '保存并热重载' })).toBeDisabled();

    fireEvent.change(textarea, { target: { value: SOURCE.replace('table_ping', 'table_ping_v2') } });
    expect(within(dialog).getByRole('status').textContent).toBe('语法检查通过');
    fireEvent.click(within(dialog).getByRole('button', { name: '保存并热重载' }));

    await waitFor(() =>
      expect(mocked.updateExtension).toHaveBeenCalledWith(
        'bj-helper',
        expect.objectContaining({ source: expect.stringContaining('table_ping_v2') }),
      ),
    );
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
    expect(piRuntime.getTools().map((tool) => tool.name)).toEqual(['table_ping_v2']);
  });

  it('deletes custom extensions but never offers delete for builtins', async () => {
    render(<ExtensionsPanel />);
    await waitFor(() => expect(screen.getByText('黑杰克助手')).toBeInTheDocument());
    expect(screen.queryByRole('button', { name: '删除 核心规则' })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '删除 黑杰克助手' }));
    await waitFor(() => expect(mocked.deleteExtension).toHaveBeenCalledWith('bj-helper'));
    await waitFor(() => expect(screen.queryByText('黑杰克助手')).not.toBeInTheDocument());
    expect(piRuntime.getTools()).toEqual([]);
  });
});
