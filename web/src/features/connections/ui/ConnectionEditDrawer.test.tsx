import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import type { ConnectionProfile, SecretSummary } from '@/generated';
import { fetchConnectionModels } from '../api';
import { ConnectionEditDrawer, type ConnectionEditDrawerProps } from './ConnectionEditDrawer';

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

const fetchModelsMock = vi.mocked(fetchConnectionModels);

const secrets: SecretSummary[] = [
  { id: 's1', label: '主力密钥', masked_value: '*******abc', active: true },
  { id: 's2', label: '备用密钥', masked_value: '*******xyz', active: false },
];

const profile: ConnectionProfile = {
  id: 'p1',
  name: 'Claude 主力',
  format: 'claude_messages',
  url: 'https://api.example.com/v1',
  model: 'claude-example',
  reverse_proxy: null,
  secret_id: 's1',
  reasoning_effort: 'medium',
  show_thoughts: false,
  models_cache: ['claude-example'],
};

function renderDrawer(props: Partial<ConnectionEditDrawerProps> = {}) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
  });
  const merged: ConnectionEditDrawerProps = {
    open: true,
    profile,
    secrets,
    saving: false,
    onClose: vi.fn(),
    onSave: vi.fn(),
    ...props,
  };
  render(
    <QueryClientProvider client={client}>
      <ConnectionEditDrawer {...merged} />
    </QueryClientProvider>,
  );
  return merged;
}

beforeEach(() => {
  vi.clearAllMocks();
});

describe('ConnectionEditDrawer', () => {
  it('prefills profile fields, renders a password key input and submits trimmed edits', () => {
    const { onSave } = renderDrawer();
    const dialog = screen.getByRole('dialog', { name: '编辑连接档案' });
    expect(within(dialog).getByText(/API 密钥只保存在后端 secrets/)).toBeInTheDocument();

    expect(within(dialog).getByLabelText('档案名')).toHaveValue('Claude 主力');
    expect(within(dialog).getByLabelText('接口格式')).toHaveValue('claude_messages');
    expect(within(dialog).getByLabelText('API URL')).toHaveValue('https://api.example.com/v1');
    expect(within(dialog).getByLabelText('Reverse Proxy（可选）')).toHaveValue('');
    expect(within(dialog).getByLabelText('模型名')).toHaveValue('claude-example');
    const apiKey = within(dialog).getByLabelText('API 密钥');
    expect(apiKey).toHaveAttribute('type', 'password');
    expect(apiKey).toHaveValue('');
    expect(within(dialog).getByLabelText('已有密钥')).toHaveValue('s1');
    expect(within(dialog).getByLabelText('思考强度')).toHaveValue('medium');
    expect(within(dialog).getByText('https://api.example.com/v1/messages')).toBeInTheDocument();

    fireEvent.change(within(dialog).getByLabelText('档案名'), { target: { value: '  Claude 新  ' } });
    fireEvent.change(within(dialog).getByLabelText('API URL'), {
      target: { value: ' https://new.example.com/v1 ' },
    });
    fireEvent.change(within(dialog).getByLabelText('Reverse Proxy（可选）'), {
      target: { value: ' https://proxy.example.com/v1 ' },
    });
    fireEvent.change(within(dialog).getByLabelText('模型名'), { target: { value: ' claude-new ' } });
    fireEvent.change(apiKey, { target: { value: ' sk-new ' } });
    fireEvent.change(within(dialog).getByLabelText('已有密钥'), { target: { value: 's2' } });
    fireEvent.change(within(dialog).getByLabelText('思考强度'), { target: { value: 'high' } });
    fireEvent.click(within(dialog).getByRole('switch', { name: '显示思考过程' }));

    fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));

    expect(onSave).toHaveBeenCalledWith(
      {
        id: 'p1',
        name: 'Claude 新',
        format: 'claude_messages',
        url: 'https://new.example.com/v1',
        model: 'claude-new',
        reverse_proxy: 'https://proxy.example.com/v1',
        secret_id: 's2',
        api_key: 'sk-new',
        reasoning_effort: 'high',
        show_thoughts: true,
        models_cache: ['claude-example'],
        activate: false,
      },
      false,
    );
  });

  it('omits api_key when left blank and supports save-and-activate', () => {
    const { onSave } = renderDrawer();
    const dialog = screen.getByRole('dialog', { name: '编辑连接档案' });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存并启用' }));

    expect(onSave).toHaveBeenCalledTimes(1);
    const [request, activate] = vi.mocked(onSave).mock.calls[0]!;
    expect(activate).toBe(true);
    expect(request.activate).toBe(true);
    expect('api_key' in request).toBe(false);
  });

  it('validates required fields before saving a new profile', () => {
    const { onSave } = renderDrawer({ profile: null });
    const dialog = screen.getByRole('dialog', { name: '新建连接档案' });
    fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));
    expect(onSave).not.toHaveBeenCalled();
    expect(within(dialog).getByRole('alert')).toHaveTextContent('请填写档案名、API URL 和模型名。');
  });

  it('tests the connection, shows latency, applies model pills and surfaces errors', async () => {
    fetchModelsMock.mockResolvedValueOnce({
      ok: true,
      latency_ms: 120,
      models: ['model-a', 'model-b'],
      error: null,
    });
    renderDrawer();
    const dialog = screen.getByRole('dialog', { name: '编辑连接档案' });

    fireEvent.click(within(dialog).getByRole('button', { name: '测试连接并拉取模型' }));

    expect(await within(dialog).findByText('120 ms')).toBeInTheDocument();
    expect(fetchModelsMock).toHaveBeenCalledWith({
      profile_id: 'p1',
      format: 'claude_messages',
      url: 'https://api.example.com/v1',
      reverse_proxy: '',
      secret_id: 's1',
      api_key: null,
    });
    fireEvent.click(within(dialog).getByRole('button', { name: 'model-b' }));
    expect(within(dialog).getByLabelText('模型名')).toHaveValue('model-b');

    fetchModelsMock.mockResolvedValueOnce({
      ok: false,
      latency_ms: 50,
      models: [],
      error: 'unauthorized key',
    });
    fireEvent.click(within(dialog).getByRole('button', { name: '测试连接并拉取模型' }));
    await waitFor(() =>
      expect(within(dialog).getByRole('alert')).toHaveTextContent('unauthorized key'),
    );
  });

  it('hides save actions and shows progress while saving', () => {
    renderDrawer({ saving: true });
    const dialog = screen.getByRole('dialog', { name: '编辑连接档案' });
    expect(within(dialog).queryByRole('button', { name: '保存' })).not.toBeInTheDocument();
    expect(within(dialog).queryByRole('button', { name: '保存并启用' })).not.toBeInTheDocument();
    expect(within(dialog).getByRole('status')).toHaveTextContent('正在保存连接…');
  });
});
