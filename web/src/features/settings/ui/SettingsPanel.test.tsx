import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { PREFS_STORAGE_KEY, usePrefsStore, useToastStore } from '@/shared/model/uiStore';
import { getHealth, getSettings, getVariables, patchSettings, putGlobalVariables } from '../api';
import type { SettingsResponse, VariablesResponse } from '../types';
import { SettingsPanel } from './SettingsPanel';

vi.mock('../api', () => ({
  getSettings: vi.fn(),
  patchSettings: vi.fn(),
  getVariables: vi.fn(),
  putGlobalVariables: vi.fn(),
  getHealth: vi.fn(),
  importCherryStudio: vi.fn(),
}));

const getSettingsMock = vi.mocked(getSettings);
const patchSettingsMock = vi.mocked(patchSettings);
const getVariablesMock = vi.mocked(getVariables);
const putGlobalVariablesMock = vi.mocked(putGlobalVariables);
const getHealthMock = vi.mocked(getHealth);

interface SettingsOptions {
  showThoughts?: boolean;
  tokenCount?: boolean;
  nudge?: string;
  userName?: string;
}

function makeSettings(options: SettingsOptions = {}): SettingsResponse {
  return {
    rusttavern: {},
    revision: { hash_algorithm: 'sha256', settings_hash: 'hash' },
    sillytavern: {
      name1: options.userName ?? 'Alice',
      oai_settings: {
        show_thoughts: options.showThoughts ?? true,
        continue_nudge_prompt: options.nudge ?? 'Continue please.',
      },
      power_user: { message_token_count_enabled: options.tokenCount ?? false },
      extension_settings: { variables: { global: { gold: 3 } } },
    },
  };
}

const variablesResponse: VariablesResponse = { local: {}, global: { gold: 3 } };

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  usePrefsStore.setState({ allowStatusBarScripts: true });
  useToastStore.setState({ toasts: [] });
  getSettingsMock.mockResolvedValue(makeSettings());
  getVariablesMock.mockResolvedValue(variablesResponse);
  getHealthMock.mockResolvedValue(true);
});

describe('SettingsPanel', () => {
  it('keeps the statusbar-script switch in browser prefs (default on) without a backend write', async () => {
    render(<SettingsPanel />);
    await screen.findByRole('switch', { name: '显示思考过程' });

    const toggle = screen.getByRole('switch', { name: '允许状态栏脚本' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-checked', 'false');
    await waitFor(() => {
      expect(JSON.parse(localStorage.getItem(PREFS_STORAGE_KEY) ?? '{}')).toMatchObject({
        state: { allowStatusBarScripts: false },
      });
    });
    expect(patchSettingsMock).not.toHaveBeenCalled();
  });

  it('persists show_thoughts through PATCH settings', async () => {
    patchSettingsMock.mockResolvedValue(makeSettings({ showThoughts: false }));
    render(<SettingsPanel />);
    const toggle = await screen.findByRole('switch', { name: '显示思考过程' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');

    fireEvent.click(toggle);
    await waitFor(() =>
      expect(patchSettingsMock).toHaveBeenCalledWith({ oai_settings: { show_thoughts: false } }),
    );
    await waitFor(() => expect(toggle).toHaveAttribute('aria-checked', 'false'));
  });

  it('persists message_token_count_enabled through PATCH settings', async () => {
    patchSettingsMock.mockResolvedValue(makeSettings({ tokenCount: true }));
    render(<SettingsPanel />);
    const toggle = await screen.findByRole('switch', { name: '消息 Token 计数' });
    expect(toggle).toHaveAttribute('aria-checked', 'false');

    fireEvent.click(toggle);
    await waitFor(() =>
      expect(patchSettingsMock).toHaveBeenCalledWith({
        power_user: { message_token_count_enabled: true },
      }),
    );
    await waitFor(() => expect(toggle).toHaveAttribute('aria-checked', 'true'));
  });

  it('saves the continue nudge prompt and the user name', async () => {
    patchSettingsMock
      .mockResolvedValueOnce(makeSettings({ nudge: 'Next nudge' }))
      .mockResolvedValueOnce(makeSettings({ userName: 'Bob', nudge: 'Next nudge' }));
    render(<SettingsPanel />);

    const nudge = await screen.findByLabelText('续写提示词（continue_nudge_prompt）');
    const nudgeForm = nudge.closest('form')!;
    fireEvent.change(nudge, { target: { value: 'Next nudge' } });
    fireEvent.click(within(nudgeForm).getByRole('button', { name: '保存' }));
    await waitFor(() =>
      expect(patchSettingsMock).toHaveBeenCalledWith({
        oai_settings: { continue_nudge_prompt: 'Next nudge' },
      }),
    );
    await waitFor(() => expect(within(nudgeForm).getByRole('button', { name: '保存' })).toBeDisabled());

    const userName = screen.getByLabelText('用户名（name1）');
    const nameForm = userName.closest('form')!;
    fireEvent.change(userName, { target: { value: '  Bob  ' } });
    fireEvent.click(within(nameForm).getByRole('button', { name: '保存' }));
    await waitFor(() =>
      expect(patchSettingsMock).toHaveBeenCalledWith({ name1: 'Bob', username: 'Bob' }),
    );
    await waitFor(() => expect(userName).toHaveValue('Bob'));
  });

  it('edits global variables JSON and saves through PUT /api/v1/variables', async () => {
    putGlobalVariablesMock.mockResolvedValue({
      local: {},
      global: { gold: 4, nested: { ok: true } },
    });
    render(<SettingsPanel />);

    const editor = await screen.findByLabelText('全局变量 JSON');
    expect(editor).toHaveValue(JSON.stringify({ gold: 3 }, null, 2));
    fireEvent.change(editor, { target: { value: '{"gold": 4, "nested": {"ok": true}}' } });
    fireEvent.click(screen.getByRole('button', { name: '保存全局变量' }));

    await waitFor(() =>
      expect(putGlobalVariablesMock).toHaveBeenCalledWith({ gold: 4, nested: { ok: true } }),
    );
    await waitFor(() =>
      expect(editor).toHaveValue(JSON.stringify({ gold: 4, nested: { ok: true } }, null, 2)),
    );
  });

  it('rejects non-object variables JSON before calling the backend', async () => {
    render(<SettingsPanel />);
    const editor = await screen.findByLabelText('全局变量 JSON');
    fireEvent.change(editor, { target: { value: '[1, 2]' } });

    expect(await screen.findByRole('alert')).toHaveTextContent('全局变量必须是一个 JSON 对象');
    expect(screen.getByRole('button', { name: '保存全局变量' })).toBeDisabled();
    expect(putGlobalVariablesMock).not.toHaveBeenCalled();
  });

  it('shows the server health badge, refreshes it, and links to /legacy', async () => {
    getHealthMock.mockResolvedValueOnce(true).mockResolvedValueOnce(false);
    render(<SettingsPanel />);

    expect(await screen.findByText('服务在线')).toBeInTheDocument();
    const legacy = screen.getByRole('link', { name: /旧版界面/ });
    expect(legacy).toHaveAttribute('href', '/legacy');

    fireEvent.click(screen.getByRole('button', { name: '刷新' }));
    expect(await screen.findByText('无法连接后端')).toBeInTheDocument();
  });
});
