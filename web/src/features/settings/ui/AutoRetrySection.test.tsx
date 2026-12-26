import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { useToastStore } from '@/shared/model/uiStore';
import { getSettings, patchSettings } from '../api';
import type { SettingsResponse } from '../types';
import { AutoRetrySection } from './AutoRetrySection';

vi.mock('../api', () => ({
  getSettings: vi.fn(),
  patchSettings: vi.fn(),
}));

const getSettingsMock = vi.mocked(getSettings);
const patchSettingsMock = vi.mocked(patchSettings);

function makeSettings(autoRetry: Record<string, unknown> | null): SettingsResponse {
  return {
    rusttavern: {},
    revision: { hash_algorithm: 'sha256', settings_hash: 'hash' },
    sillytavern: {
      rusttavern_auto_retry: autoRetry,
    },
  };
}

beforeEach(() => {
  vi.clearAllMocks();
  useToastStore.setState({ toasts: [] });
});

describe('AutoRetrySection', () => {
  it('loads rusttavern_auto_retry, edits controls and persists via PATCH settings', async () => {
    getSettingsMock.mockResolvedValue(
      makeSettings({
        enabled: true,
        max_retries: 2,
        min_tokens: 50,
        retry_on_error: true,
        retry_on_empty: false,
        retry_delay_ms: 2000,
        backoff_multiplier: 1.8,
      }),
    );
    patchSettingsMock.mockResolvedValue(
      makeSettings({
        enabled: true,
        max_retries: 5,
        min_tokens: 150,
        retry_on_error: false,
        retry_on_empty: false,
        retry_delay_ms: 2500,
        backoff_multiplier: 1.5,
      }),
    );

    render(<AutoRetrySection />);

    const maxRetries = await screen.findByLabelText('最大重试次数（0–10）');
    expect(maxRetries).toHaveValue(2);
    expect(screen.getByLabelText('最低输出 Token 阈值（0 = 不限制）')).toHaveValue(50);
    expect(screen.getByLabelText('重试间隔（毫秒，500–30000）')).toHaveValue(2000);
    expect(screen.getByLabelText('退避倍率（1.0–3.0）')).toHaveValue(1.8);

    // Toggle API-error retry off + quick token chip 150 + numeric edits.
    fireEvent.click(screen.getByRole('switch', { name: /API 报错自动重试/ }));
    fireEvent.click(screen.getByRole('button', { name: '150' }));
    fireEvent.change(maxRetries, { target: { value: '5' } });
    fireEvent.change(screen.getByLabelText('重试间隔（毫秒，500–30000）'), { target: { value: '2500' } });
    fireEvent.change(screen.getByLabelText('退避倍率（1.0–3.0）'), { target: { value: '1.5' } });

    fireEvent.click(screen.getByRole('button', { name: '保存自动重试设置' }));

    await waitFor(() =>
      expect(patchSettingsMock).toHaveBeenCalledWith({
        rusttavern_auto_retry: {
          enabled: true,
          max_retries: 5,
          min_tokens: 150,
          retry_on_error: false,
          retry_on_empty: false,
          retry_delay_ms: 2500,
          backoff_multiplier: 1.5,
        },
      }),
    );
    expect(useToastStore.getState().toasts).toEqual(
      expect.arrayContaining([expect.objectContaining({ kind: 'success', title: '自动重试设置已保存' })]),
    );
  });

  it('clamps out-of-range numeric input and supports 不限制 preset', async () => {
    getSettingsMock.mockResolvedValue(makeSettings(null));
    patchSettingsMock.mockResolvedValue(
      makeSettings({ enabled: true, max_retries: 10, min_tokens: 0, retry_on_error: true, retry_on_empty: true, retry_delay_ms: 500, backoff_multiplier: 1 }),
    );

    render(<AutoRetrySection />);
    const maxRetries = await screen.findByLabelText('最大重试次数（0–10）');
    // Missing config falls back to defaults.
    expect(maxRetries).toHaveValue(3);

    fireEvent.change(maxRetries, { target: { value: '99' } });
    expect(maxRetries).toHaveValue(10);
    fireEvent.change(screen.getByLabelText('重试间隔（毫秒，500–30000）'), { target: { value: '10' } });
    expect(screen.getByLabelText('重试间隔（毫秒，500–30000）')).toHaveValue(500);
    fireEvent.click(screen.getByRole('switch', { name: /启用自动重试/ }));
    fireEvent.click(screen.getByRole('button', { name: '不限制' }));

    fireEvent.click(screen.getByRole('button', { name: '保存自动重试设置' }));
    await waitFor(() =>
      expect(patchSettingsMock).toHaveBeenCalledWith({
        rusttavern_auto_retry: {
          enabled: true,
          max_retries: 10,
          min_tokens: 0,
          retry_on_error: true,
          retry_on_empty: true,
          retry_delay_ms: 500,
          backoff_multiplier: 1.5,
        },
      }),
    );
  });
});
