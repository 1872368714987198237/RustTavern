import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { ChatConflictBanner } from './ChatConflictBanner';

const conflict = {
  currentHash: 'hash-2',
  latestMessages: [],
  latestMetadata: null,
  pending: { messages: [] },
};

describe('ChatConflictBanner', () => {
  it('offers load latest, overwrite local and save-as-branch actions', () => {
    const onResolve = vi.fn();
    const onDismiss = vi.fn();
    render(
      <ChatConflictBanner conflict={conflict} onResolve={onResolve} onDismiss={onDismiss} />,
    );

    expect(screen.getByRole('alert', { name: '聊天冲突' })).toHaveTextContent(
      '这段对话已在其他设备更新',
    );
    fireEvent.click(screen.getByRole('button', { name: '加载最新' }));
    fireEvent.click(screen.getByRole('button', { name: '保留本地并覆盖' }));
    fireEvent.click(screen.getByRole('button', { name: '另存为新分支' }));
    expect(onResolve.mock.calls).toEqual([['reload'], ['overwrite'], ['branch']]);

    fireEvent.click(screen.getByRole('button', { name: '关闭冲突提示' }));
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it('disables all actions while resolving', () => {
    render(<ChatConflictBanner conflict={conflict} busy onResolve={vi.fn()} />);
    expect(screen.getByRole('button', { name: '加载最新' })).toBeDisabled();
    expect(screen.getByRole('button', { name: '保留本地并覆盖' })).toBeDisabled();
    expect(screen.getByRole('button', { name: '另存为新分支' })).toBeDisabled();
  });
});
