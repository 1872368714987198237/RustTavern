import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { getSettings, patchSettings } from '../api';
import type { SettingsResponse } from '../types';
import { ConnectionsPanel } from './ConnectionsPanel';

vi.mock('../api', () => ({
  getSettings: vi.fn(),
  patchSettings: vi.fn(),
}));

const getSettingsMock = vi.mocked(getSettings);
const patchSettingsMock = vi.mocked(patchSettings);

function makeSettings(oai: Record<string, unknown>, calibration?: Record<string, unknown>): SettingsResponse {
  return {
    rusttavern: {},
    revision: { hash_algorithm: 'sha256', settings_hash: 'hash' },
    sillytavern: {
      oai_settings: {
        chat_completion_source: 'custom',
        custom_api_format: 'claude_messages',
        custom_url: 'https://api.example.com/v1',
        custom_model: 'claude-example',
        show_thoughts: true,
        custom_claude_prompt_caching: false,
        ...oai,
      },
      ...(calibration
        ? { xTauritavern: { tokenCalibration: calibration } }
        : {}),
    },
  };
}

const activeKey = 'custom|claude-example|https://api.example.com/v1';

beforeEach(() => {
  vi.clearAllMocks();
  getSettingsMock.mockResolvedValue(
    makeSettings(
      {},
      {
        [activeKey]: { ratio: 1.25, samples: 3 },
        'custom|other|https://other.example/v1': { ratio: 0.9, samples: 2 },
      },
    ),
  );
});

describe('ConnectionsPanel', () => {
  it('renders all four locked format cards, the active indicator and calibration ratios', async () => {
    render(<ConnectionsPanel />);
    const claudeCard = await screen.findByRole('button', { name: '编辑 Claude Messages 连接' });
    expect(within(claudeCard).getByText('当前使用')).toBeInTheDocument();
    expect(within(claudeCard).getByText('已连接')).toBeInTheDocument();
    expect(within(claudeCard).getByText('https://api.example.com/v1/messages')).toBeInTheDocument();
    expect(within(claudeCard).getByText('模型：claude-example')).toBeInTheDocument();

    const compatCard = screen.getByRole('button', { name: '编辑 OpenAI 兼容 连接' });
    expect(within(compatCard).getByText('未启用')).toBeInTheDocument();
    expect(within(compatCard).getByText('https://api.example.com/v1/chat/completions')).toBeInTheDocument();

    const responsesCard = screen.getByRole('button', { name: '编辑 OpenAI Responses 连接' });
    expect(within(responsesCard).getByText('未启用')).toBeInTheDocument();

    const geminiCard = screen.getByRole('button', { name: '编辑 Gemini Interactions 连接' });
    expect(within(geminiCard).getByText('未启用')).toBeInTheDocument();
    expect(within(geminiCard).getByText('https://api.example.com/v1/interactions')).toBeInTheDocument();

    expect(screen.getByText('1.25× · 3 次采样')).toBeInTheDocument();
    expect(screen.getByText('0.90× · 2 次')).toBeInTheDocument();
  });

  it('edits the connection in the drawer and saves via PATCH settings', async () => {
    const updated = makeSettings({
      custom_url: 'https://new.example.com/v1',
      custom_model: 'new-model',
      show_thoughts: false,
      custom_claude_prompt_caching: true,
    });
    patchSettingsMock.mockResolvedValue(updated);

    render(<ConnectionsPanel />);
    const claudeCard = await screen.findByRole('button', { name: '编辑 Claude Messages 连接' });
    fireEvent.click(claudeCard);

    const dialog = await screen.findByRole('dialog', { name: '编辑 Custom 连接' });
    fireEvent.change(within(dialog).getByLabelText('端点 URL（custom_url）'), {
      target: { value: 'https://new.example.com/v1' },
    });
    fireEvent.change(within(dialog).getByLabelText('模型名（custom_model）'), {
      target: { value: 'new-model' },
    });
    fireEvent.click(within(dialog).getByRole('switch', { name: '显示思考过程' }));
    fireEvent.click(within(dialog).getByRole('switch', { name: 'Claude Prompt 缓存' }));
    fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));

    await waitFor(() => expect(patchSettingsMock).toHaveBeenCalledTimes(1));
    expect(patchSettingsMock).toHaveBeenCalledWith({
      oai_settings: {
        chat_completion_source: 'custom',
        custom_url: 'https://new.example.com/v1',
        custom_model: 'new-model',
        custom_api_format: 'claude_messages',
        show_thoughts: false,
        custom_claude_prompt_caching: true,
      },
    });
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());

    const updatedCard = screen.getByRole('button', { name: '编辑 Claude Messages 连接' });
    expect(within(updatedCard).getByText('https://new.example.com/v1/messages')).toBeInTheDocument();
    expect(within(updatedCard).getByText('模型：new-model')).toBeInTheDocument();
  });

  it('warns and shows no active card when the legacy source is not custom', async () => {
    getSettingsMock.mockResolvedValue(makeSettings({ chat_completion_source: 'openai' }));
    render(<ConnectionsPanel />);
    expect(await screen.findByText(/当前 API 源为/)).toHaveTextContent('openai');
    expect(screen.queryByText('当前使用')).not.toBeInTheDocument();
  });

  it('shows a retryable error when settings fail to load', async () => {
    getSettingsMock.mockRejectedValueOnce(new Error('backend offline'));
    getSettingsMock.mockResolvedValueOnce(makeSettings({}));
    render(<ConnectionsPanel />);
    expect(await screen.findByRole('alert')).toHaveTextContent('backend offline');
    fireEvent.click(screen.getByRole('button', { name: '重试' }));
    expect(await screen.findByRole('button', { name: '编辑 Claude Messages 连接' })).toBeInTheDocument();
    expect(getSettingsMock).toHaveBeenCalledTimes(2);
  });
});
