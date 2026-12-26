import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { z } from 'zod';
import { applyRegex, getSettings, patchSettings } from '../api';
import type { RegexApplyResponse, SettingsResponse } from '../types';
import { RegexPanel } from './RegexPanel';

vi.mock('../api', () => ({
  getSettings: vi.fn(),
  patchSettings: vi.fn(),
  applyRegex: vi.fn(),
}));

const getSettingsMock = vi.mocked(getSettings);
const patchSettingsMock = vi.mocked(patchSettings);
const applyRegexMock = vi.mocked(applyRegex);

const regexPatchSchema = z.object({
  extension_settings: z.object({ regex: z.array(z.record(z.string(), z.unknown())) }),
});

function makeSettings(rules: unknown[]): SettingsResponse {
  return {
    rusttavern: {},
    revision: { hash_algorithm: 'sha256', settings_hash: 'hash' },
    sillytavern: { extension_settings: { regex: rules } },
  };
}

const baseRules = [
  {
    id: 'r1',
    scriptName: 'Greeting',
    findRegex: '/hello/gi',
    replaceString: 'hi',
    placement: [2],
    disabled: false,
    markdownOnly: true,
  },
  {
    scriptName: 'Second',
    placement: [1],
    disabled: true,
    promptOnly: true,
  },
];

beforeEach(() => {
  vi.clearAllMocks();
  getSettingsMock.mockResolvedValue(makeSettings(baseRules));
});

describe('RegexPanel', () => {
  it('renders rule metadata and saves toggled disabled state through PATCH settings', async () => {
    const patched = makeSettings([
      { ...baseRules[0], disabled: true },
      baseRules[1],
    ]);
    patchSettingsMock.mockResolvedValue(patched);

    render(<RegexPanel />);
    expect(await screen.findByText('Greeting')).toBeInTheDocument();
    expect(screen.getByText('2 条')).toBeInTheDocument();
    // Rule content stays on the server: the pattern string is not rendered.
    expect(screen.queryByText('/hello/gi')).not.toBeInTheDocument();

    const toggle = screen.getByRole('switch', { name: '启用规则 Greeting' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(toggle);

    await waitFor(() => expect(patchSettingsMock).toHaveBeenCalledTimes(1));
    const patch = regexPatchSchema.parse(patchSettingsMock.mock.calls[0]![0]);
    const nextRules = patch.extension_settings.regex;
    expect(nextRules[0]).toMatchObject({
      id: 'r1',
      scriptName: 'Greeting',
      findRegex: '/hello/gi',
      replaceString: 'hi',
      disabled: true,
    });
    expect(nextRules[1]).toMatchObject({ scriptName: 'Second', disabled: true });
    await waitFor(() => expect(toggle).toHaveAttribute('aria-checked', 'false'));
  });

  it('keeps the old state when saving a toggle fails', async () => {
    patchSettingsMock.mockRejectedValue(new Error('network down'));
    render(<RegexPanel />);
    const toggle = await screen.findByRole('switch', { name: '启用规则 Greeting' });

    fireEvent.click(toggle);
    await waitFor(() => expect(patchSettingsMock).toHaveBeenCalledTimes(1));
    expect(toggle).toHaveAttribute('aria-checked', 'true');
  });

  it('runs the live test bench through the backend and renders all run states', async () => {
    const result: RegexApplyResponse = {
      text: 'Hi Bob',
      changed: true,
      runs: [
        { id: 'r1', name: 'Greeting', state: 'applied', detail: { replacements: 2 } },
        { name: 'Second', state: 'unmatched' },
        { name: 'Third', state: 'not_active', detail: { reason: 'other_placement' } },
        { name: 'Fourth', state: 'failed', detail: { message: 'does not compile' } },
      ],
      sources: { global: 2, preset: 1, character: 0 },
      malformed: 1,
    };
    applyRegexMock.mockResolvedValue(result);

    render(<RegexPanel />);
    await screen.findByText('Greeting');

    fireEvent.change(screen.getByLabelText('测试文本'), { target: { value: 'Hello Bob' } });
    fireEvent.change(screen.getByLabelText('来源位置（placement）'), { target: { value: 'user_input' } });
    fireEvent.change(screen.getByLabelText('目标（target）'), { target: { value: 'prompt' } });
    fireEvent.change(screen.getByLabelText('深度（depth，可选）'), { target: { value: '3' } });
    fireEvent.click(screen.getByLabelText('流式输出中（streaming）'));

    // Nothing runs in the browser before the explicit backend call.
    expect(applyRegexMock).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole('button', { name: '运行测试' }));

    await waitFor(() => expect(applyRegexMock).toHaveBeenCalledTimes(1));
    expect(applyRegexMock).toHaveBeenCalledWith({
      text: 'Hello Bob',
      placement: 'user_input',
      target: 'prompt',
      depth: 3,
      streaming: true,
    });

    expect(await screen.findByLabelText('转换结果')).toHaveTextContent('Hi Bob');
    expect(screen.getByText('文本已改变')).toBeInTheDocument();
    expect(screen.getByText('跳过 1 条损坏规则')).toBeInTheDocument();
    expect(screen.getByText('命中 2 处')).toBeInTheDocument();
    expect(screen.getByText('未匹配')).toBeInTheDocument();
    expect(screen.getByText('未生效')).toBeInTheDocument();
    expect(screen.getByText('来源位置不匹配')).toBeInTheDocument();
    expect(screen.getByText('失败')).toBeInTheDocument();
    expect(screen.getByText('does not compile')).toBeInTheDocument();
    expect(screen.getByText(/规则来源：全局 2 · 预设 1 · 角色 0/)).toBeInTheDocument();
  });

  it('rejects an invalid depth before calling the backend', async () => {
    render(<RegexPanel />);
    await screen.findByText('Greeting');

    fireEvent.change(screen.getByLabelText('深度（depth，可选）'), { target: { value: '1.5' } });
    const form = screen.getByLabelText('测试文本').closest('form');
    expect(form).not.toBeNull();
    fireEvent.submit(form!);

    expect(await screen.findByRole('alert')).toHaveTextContent('深度必须是非负整数');
    expect(applyRegexMock).not.toHaveBeenCalled();
  });

  it('shows backend errors from the test bench', async () => {
    applyRegexMock.mockRejectedValue(new Error('regex engine unavailable'));
    render(<RegexPanel />);
    await screen.findByText('Greeting');

    fireEvent.click(screen.getByRole('button', { name: '运行测试' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('regex engine unavailable');
  });
});
