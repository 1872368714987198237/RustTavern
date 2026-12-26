import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { parseConnectionSnapshot } from '../types';
import { ConnectionEditDrawer } from './ConnectionEditDrawer';

const snapshot = parseConnectionSnapshot({
  oai_settings: {
    chat_completion_source: 'custom',
    custom_api_format: 'claude_messages',
    custom_url: 'https://api.example.com/v1',
    custom_model: 'claude-example',
    show_thoughts: true,
    custom_claude_prompt_caching: false,
  },
});

describe('ConnectionEditDrawer', () => {
  it('edits fields, shows the secure-secrets note and submits a trimmed draft', () => {
    const onSave = vi.fn();
    render(
      <ConnectionEditDrawer
        open
        initialFormat="claude_messages"
        snapshot={snapshot}
        saving={false}
        onClose={vi.fn()}
        onSave={onSave}
      />,
    );
    const dialog = screen.getByRole('dialog', { name: '编辑 Custom 连接' });
    expect(within(dialog).getByText(/API 密钥只保存在后端 secrets/)).toBeInTheDocument();
    expect(within(dialog).queryByLabelText(/API 密钥/i)).not.toBeInTheDocument();

    const urlInput = within(dialog).getByLabelText('端点 URL（custom_url）');
    const modelInput = within(dialog).getByLabelText('模型名（custom_model）');
    expect(urlInput).toHaveValue('https://api.example.com/v1');
    expect(modelInput).toHaveValue('claude-example');

    fireEvent.change(urlInput, { target: { value: ' https://new.example.com/v1 ' } });
    fireEvent.change(modelInput, { target: { value: ' claude-new ' } });
    const showThoughts = within(dialog).getByRole('switch', { name: '显示思考过程' });
    expect(showThoughts).toHaveAttribute('aria-checked', 'true');
    fireEvent.click(showThoughts);
    const caching = within(dialog).getByRole('switch', { name: 'Claude Prompt 缓存' });
    expect(caching).toHaveAttribute('aria-checked', 'false');
    fireEvent.click(caching);

    fireEvent.click(within(dialog).getByRole('button', { name: '保存' }));

    expect(onSave).toHaveBeenCalledWith({
      custom_url: 'https://new.example.com/v1',
      custom_model: 'claude-new',
      custom_api_format: 'claude_messages',
      show_thoughts: false,
      custom_claude_prompt_caching: true,
    });
  });

  it('updates the endpoint preview and hint when switching format', () => {
    render(
      <ConnectionEditDrawer
        open
        initialFormat="openai_compat"
        snapshot={parseConnectionSnapshot({
          oai_settings: { custom_url: 'https://generative.example', custom_model: 'm' },
        })}
        saving={false}
        onClose={vi.fn()}
        onSave={vi.fn()}
      />,
    );
    const dialog = screen.getByRole('dialog', { name: '编辑 Custom 连接' });
    expect(within(dialog).getByText('https://generative.example/chat/completions')).toBeInTheDocument();

    fireEvent.change(within(dialog).getByLabelText('API 格式（custom_api_format）'), {
      target: { value: 'gemini_interactions' },
    });
    expect(within(dialog).getByText('https://generative.example/v1beta/interactions')).toBeInTheDocument();
    expect(within(dialog).getByText(/自动补 \/v1beta/)).toBeInTheDocument();

    fireEvent.change(within(dialog).getByLabelText('API 格式（custom_api_format）'), {
      target: { value: 'openai_responses' },
    });
    expect(within(dialog).getByText('https://generative.example/responses')).toBeInTheDocument();
  });

  it('hides the save button and shows progress while saving', () => {
    render(
      <ConnectionEditDrawer
        open
        initialFormat="openai_compat"
        snapshot={snapshot}
        saving
        onClose={vi.fn()}
        onSave={vi.fn()}
      />,
    );
    const dialog = screen.getByRole('dialog', { name: '编辑 Custom 连接' });
    expect(within(dialog).queryByRole('button', { name: '保存' })).not.toBeInTheDocument();
    expect(within(dialog).getByRole('status')).toHaveTextContent('正在保存连接…');
  });
});
