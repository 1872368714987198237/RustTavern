import { beforeEach, describe, expect, it, vi } from 'vitest';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactElement } from 'react';
import * as api from '../api';
import type { PresetDocument, PresetType } from '../types';
import { PresetEditorDrawer } from './PresetEditorDrawer';
import { PresetsPanel } from './PresetsPanel';

vi.mock('../api', () => ({
  listPresets: vi.fn(),
  getPreset: vi.fn(),
  savePreset: vi.fn(),
  deletePreset: vi.fn(),
}));

const mocked = vi.mocked(api);

function renderWithQuery(ui: ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}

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
    prompts: [
      { identifier: 'main', name: 'Main Prompt', system_prompt: true, role: 'system', content: 'Hello' },
      { identifier: 'chatHistory', name: 'Chat History', system_prompt: true, marker: true },
    ],
    prompt_order: [
      { character_id: 100000, order: [{ identifier: 'main', enabled: true }] },
      {
        character_id: 100001,
        order: [
          { identifier: 'main', enabled: true },
          { identifier: 'chatHistory', enabled: true },
        ],
      },
    ],
  },
};

beforeEach(() => {
  vi.clearAllMocks();
  mocked.listPresets.mockImplementation((presetType: PresetType) =>
    Promise.resolve(presetType === 'reasoning' ? ['DeepSeek'] : ['Default', '角色扮演']),
  );
  mocked.getPreset.mockResolvedValue(CHAT_DOCUMENT);
  mocked.savePreset.mockImplementation((_presetType, name) => Promise.resolve({ saved: true, name }));
  mocked.deletePreset.mockResolvedValue({ deleted: true });
});

describe('PresetsPanel', () => {
  it('switches preset kinds and deletes a preset after confirmation', async () => {
    renderWithQuery(<PresetsPanel />);

    expect(await screen.findByText('Default')).toBeInTheDocument();
    expect(mocked.listPresets).toHaveBeenCalledWith('chat_completion', expect.any(AbortSignal));

    fireEvent.click(screen.getByRole('link', { name: 'reasoning' }));
    expect(await screen.findByText('DeepSeek')).toBeInTheDocument();
    expect(mocked.listPresets).toHaveBeenCalledWith('reasoning', expect.any(AbortSignal));

    fireEvent.click(screen.getByRole('button', { name: '删除 DeepSeek' }));
    fireEvent.click(screen.getByRole('button', { name: '删除' }));

    await waitFor(() => expect(mocked.deletePreset).toHaveBeenCalledWith('reasoning', 'DeepSeek'));
  });

  it('creates a new chat-completion preset through the drawer and saves it', async () => {
    renderWithQuery(<PresetsPanel />);
    await screen.findByText('Default');

    fireEvent.click(screen.getByRole('button', { name: '新建预设' }));
    fireEvent.change(screen.getByLabelText('预设名称'), { target: { value: '新预设' } });
    fireEvent.click(screen.getByRole('button', { name: '创建' }));

    expect(await screen.findByRole('dialog', { name: '新建预设 · 新预设' })).toBeInTheDocument();
    expect(await screen.findByRole('switch', { name: '启用 Chat History' })).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('temperature'), { target: { value: '0.65' } });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    await waitFor(() => {
      expect(mocked.savePreset).toHaveBeenCalledWith(
        'chat_completion',
        '新预设',
        expect.objectContaining({
          temperature: 0.65,
          prompts: expect.arrayContaining([
            expect.objectContaining({ identifier: 'main' }),
            expect.objectContaining({ identifier: 'chatHistory' }),
          ]),
        }),
      );
    });
  });

  it('edits prompt order, enabled state, content and sampling while preserving unknown fields', async () => {
    renderWithQuery(
      <PresetEditorDrawer open presetType="chat_completion" name="Default" onClose={() => undefined} />,
    );

    const content = await screen.findByDisplayValue('Hello');
    fireEvent.change(content, { target: { value: 'Updated main' } });

    const historySwitch = screen.getByRole('switch', { name: '启用 Chat History' });
    fireEvent.click(historySwitch);
    expect(historySwitch).toHaveAttribute('aria-checked', 'false');

    const downButtons = screen.getAllByRole('button', { name: '下移' });
    const firstDown = downButtons[0];
    expect(firstDown).toBeDefined();
    if (firstDown) fireEvent.click(firstDown);

    fireEvent.change(screen.getByLabelText('temperature'), { target: { value: '0.65' } });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    await waitFor(() => {
      expect(mocked.savePreset).toHaveBeenCalledWith(
        'chat_completion',
        'Default',
        expect.objectContaining({
          custom_field: 'keep',
          temperature: 0.65,
          openai_max_context: 8192,
          prompts: [
            { identifier: 'main', name: 'Main Prompt', system_prompt: true, role: 'system', content: 'Updated main' },
            { identifier: 'chatHistory', name: 'Chat History', system_prompt: true, marker: true },
          ],
          prompt_order: [
            { character_id: 100000, order: [{ identifier: 'main', enabled: true }] },
            {
              character_id: 100001,
              order: [
                { identifier: 'chatHistory', enabled: false },
                { identifier: 'main', enabled: true },
              ],
            },
          ],
        }),
      );
    });
  });

  it('edits non-chat presets as a JSON object', async () => {
    mocked.getPreset.mockResolvedValue({
      name: 'Simple',
      presetType: 'sysprompt',
      data: { name: 'Simple', content: 'Hi' },
    });

    renderWithQuery(<PresetEditorDrawer open presetType="sysprompt" name="Simple" onClose={() => undefined} />);

    const editor = await screen.findByLabelText('预设数据 (JSON)');
    fireEvent.change(editor, { target: { value: '{"name":"Simple","content":"New"}' } });
    fireEvent.click(screen.getByRole('button', { name: '保存' }));

    await waitFor(() => {
      expect(mocked.savePreset).toHaveBeenCalledWith('sysprompt', 'Simple', {
        name: 'Simple',
        content: 'New',
      });
    });
  });
});
