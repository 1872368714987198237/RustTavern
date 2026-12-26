import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import type { ConnectionProfile, ConnectionsOverviewResponse } from '@/generated';
import {
  activateConnectionProfile,
  createSecret,
  deleteConnectionProfile,
  deleteSecret,
  getConnectionsOverview,
  getSettings,
  updateConnectionProfile,
  upsertConnectionProfile,
} from '../api';
import type { SettingsResponse } from '../types';
import { ConnectionsPanel } from './ConnectionsPanel';

vi.mock('../api', () => ({
  CUSTOM_SECRET_KEY: 'api_key_custom',
  getSettings: vi.fn(),
  getConnectionsOverview: vi.fn(),
  upsertConnectionProfile: vi.fn(),
  updateConnectionProfile: vi.fn(),
  deleteConnectionProfile: vi.fn(),
  activateConnectionProfile: vi.fn(),
  quickSwitchConnection: vi.fn(),
  fetchConnectionModels: vi.fn(),
  listSecrets: vi.fn(),
  createSecret: vi.fn(),
  deleteSecret: vi.fn(),
}));

const getOverviewMock = vi.mocked(getConnectionsOverview);
const getSettingsMock = vi.mocked(getSettings);
const upsertProfileMock = vi.mocked(upsertConnectionProfile);
const updateProfileMock = vi.mocked(updateConnectionProfile);
const deleteProfileMock = vi.mocked(deleteConnectionProfile);
const activateProfileMock = vi.mocked(activateConnectionProfile);
const createSecretMock = vi.mocked(createSecret);
const deleteSecretMock = vi.mocked(deleteSecret);

const activeProfile: ConnectionProfile = {
  id: 'p1',
  name: 'Claude 主力',
  format: 'claude_messages',
  url: 'https://api.example.com/v1',
  model: 'claude-example',
  reverse_proxy: null,
  secret_id: 's1',
  reasoning_effort: 'high',
  show_thoughts: true,
  models_cache: ['claude-example'],
};

const otherProfile: ConnectionProfile = {
  id: 'p2',
  name: 'GPT 兼容',
  format: 'openai_compat',
  url: 'https://openai.example.com/v1',
  model: 'gpt-example',
  reverse_proxy: null,
  secret_id: null,
  reasoning_effort: null,
  show_thoughts: false,
  models_cache: [],
};

const overview: ConnectionsOverviewResponse = {
  active_profile_id: 'p1',
  active: {
    source: 'custom',
    format: 'claude_messages',
    url: 'https://api.example.com/v1',
    reverse_proxy: '',
    model: 'claude-example',
    secret_id: 's1',
    preset: 'Default',
    reasoning_effort: 'high',
    show_thoughts: true,
  },
  profiles: [activeProfile, otherProfile],
  secrets: [
    { id: 's1', label: '主力密钥', masked_value: '*******abc', active: true },
    { id: 's2', label: '备用密钥', masked_value: '*******xyz', active: false },
  ],
};

const settings: SettingsResponse = {
  rusttavern: {},
  revision: { hash_algorithm: 'sha256', settings_hash: 'hash' },
  sillytavern: {
    xTauritavern: {
      tokenCalibration: {
        'custom|claude-example|https://api.example.com/v1': { ratio: 1.25, samples: 3 },
      },
    },
  },
};

function renderPanel() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>
      <ConnectionsPanel />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  getOverviewMock.mockResolvedValue(overview);
  getSettingsMock.mockResolvedValue(settings);
  upsertProfileMock.mockResolvedValue({ profile: otherProfile, overview });
  updateProfileMock.mockResolvedValue({ profile: activeProfile, overview });
  deleteProfileMock.mockResolvedValue(overview);
  activateProfileMock.mockResolvedValue(overview);
  createSecretMock.mockResolvedValue({
    id: 's3',
    key: 'api_key_custom',
    label: '新密钥',
    masked_value: '*******123',
  });
  deleteSecretMock.mockResolvedValue({ deleted: true });
});

describe('ConnectionsPanel', () => {
  it('renders the profile list, masked keys and calibration ratios', async () => {
    renderPanel();
    const claudeCard = await screen.findByLabelText('连接档案 Claude 主力');
    expect(within(claudeCard).getByText('当前使用')).toBeInTheDocument();
    expect(within(claudeCard).getByText('Claude Messages')).toBeInTheDocument();
    expect(within(claudeCard).getByText('https://api.example.com/v1/messages')).toBeInTheDocument();
    expect(within(claudeCard).getByText('模型：claude-example')).toBeInTheDocument();
    expect(within(claudeCard).getByText('主力密钥 · *******abc')).toBeInTheDocument();

    const gptCard = screen.getByLabelText('连接档案 GPT 兼容');
    expect(within(gptCard).getByText('OpenAI 兼容')).toBeInTheDocument();
    expect(within(gptCard).getByText('https://openai.example.com/v1/chat/completions')).toBeInTheDocument();
    expect(within(gptCard).getByText('模型：gpt-example')).toBeInTheDocument();
    expect(within(gptCard).getByText('未绑定密钥')).toBeInTheDocument();
    expect(within(gptCard).getByRole('button', { name: '启用连接档案 GPT 兼容' })).toBeEnabled();
    expect(within(claudeCard).getByRole('button', { name: '启用连接档案 Claude 主力' })).toBeDisabled();

    const vault = screen.getByLabelText('API 密钥库');
    expect(within(vault).getByText('主力密钥')).toBeInTheDocument();
    expect(within(vault).getByText('*******abc')).toBeInTheDocument();
    expect(within(vault).getByText('备用密钥')).toBeInTheDocument();
    expect(within(vault).getByText('当前使用')).toBeInTheDocument();

    expect(screen.getByText('1.25× · 3 次采样')).toBeInTheDocument();
  });

  it('creates a new profile through the drawer', async () => {
    renderPanel();
    await screen.findByLabelText('连接档案 Claude 主力');
    fireEvent.click(screen.getByRole('button', { name: /新建连接档案/ }));

    const dialog = await screen.findByRole('dialog', { name: '新建连接档案' });
    fireEvent.change(within(dialog).getByLabelText('档案名'), { target: { value: '新的连接' } });
    fireEvent.change(within(dialog).getByLabelText('接口格式'), { target: { value: 'openai_compat' } });
    fireEvent.change(within(dialog).getByLabelText('API URL'), {
      target: { value: 'https://new.example.com/v1' },
    });
    fireEvent.change(within(dialog).getByLabelText('模型名'), { target: { value: 'new-model' } });
    fireEvent.change(within(dialog).getByLabelText('API 密钥'), { target: { value: 'sk-new' } });
    fireEvent.change(within(dialog).getByLabelText('思考强度'), { target: { value: 'low' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));

    await waitFor(() => expect(upsertProfileMock).toHaveBeenCalledTimes(1));
    expect(upsertProfileMock).toHaveBeenCalledWith({
      name: '新的连接',
      format: 'openai_compat',
      url: 'https://new.example.com/v1',
      model: 'new-model',
      reverse_proxy: '',
      secret_id: '',
      api_key: 'sk-new',
      reasoning_effort: 'low',
      show_thoughts: true,
      models_cache: [],
      activate: false,
    });
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());
  });

  it('edits, activates and deletes profiles', async () => {
    renderPanel();
    await screen.findByLabelText('连接档案 Claude 主力');

    fireEvent.click(screen.getByRole('button', { name: '编辑连接档案 Claude 主力' }));
    const dialog = await screen.findByRole('dialog', { name: '编辑连接档案' });
    fireEvent.change(within(dialog).getByLabelText('模型名'), { target: { value: 'claude-next' } });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存并启用' }));

    await waitFor(() => expect(updateProfileMock).toHaveBeenCalledTimes(1));
    expect(updateProfileMock).toHaveBeenCalledWith('p1', {
      id: 'p1',
      name: 'Claude 主力',
      format: 'claude_messages',
      url: 'https://api.example.com/v1',
      model: 'claude-next',
      reverse_proxy: '',
      secret_id: 's1',
      reasoning_effort: 'high',
      show_thoughts: true,
      models_cache: ['claude-example'],
      activate: true,
    });
    await waitFor(() => expect(screen.queryByRole('dialog')).not.toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: '启用连接档案 GPT 兼容' }));
    await waitFor(() => expect(activateProfileMock).toHaveBeenCalledWith('p2'));

    fireEvent.click(screen.getByRole('button', { name: '删除连接档案 GPT 兼容' }));
    await waitFor(() => expect(deleteProfileMock).toHaveBeenCalledWith('p2'));
  });

  it('creates and deletes secrets through the API key vault', async () => {
    renderPanel();
    const vault = await screen.findByLabelText('API 密钥库');

    fireEvent.change(within(vault).getByLabelText('密钥标签'), { target: { value: '新密钥' } });
    fireEvent.change(within(vault).getByLabelText('新 API 密钥'), { target: { value: 'sk-secret' } });
    fireEvent.click(within(vault).getByRole('button', { name: '保存密钥' }));

    await waitFor(() => expect(createSecretMock).toHaveBeenCalledTimes(1));
    expect(createSecretMock).toHaveBeenCalledWith({
      value: 'sk-secret',
      label: '新密钥',
      key: 'api_key_custom',
    });
    await waitFor(() => expect(within(vault).getByLabelText('新 API 密钥')).toHaveValue(''));

    fireEvent.click(within(vault).getByRole('button', { name: '删除密钥 备用密钥' }));
    await waitFor(() => expect(deleteSecretMock).toHaveBeenCalledWith('api_key_custom', 's2'));
  });

  it('shows a retryable error when the overview fails to load', async () => {
    getOverviewMock.mockRejectedValueOnce(new Error('backend offline'));
    getOverviewMock.mockResolvedValueOnce(overview);
    renderPanel();
    expect(await screen.findByRole('alert')).toHaveTextContent('backend offline');
    fireEvent.click(screen.getByRole('button', { name: '重试' }));
    expect(await screen.findByLabelText('连接档案 Claude 主力')).toBeInTheDocument();
    expect(getOverviewMock).toHaveBeenCalledTimes(2);
  });
});
