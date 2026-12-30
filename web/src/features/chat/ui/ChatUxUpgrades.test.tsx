import { fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ThemeToggleButton } from '@/shared/ui';
import { usePrefsStore } from '@/shared/model/uiStore';
import { ChatQuickActions } from './ChatQuickActions';

beforeEach(() => {
  localStorage.clear();
  usePrefsStore.setState({ theme: 'dark', allowStatusBarScripts: true });
});

describe('v2.4 UX upgrades', () => {
  it('toggles dark and light appearance via ThemeToggleButton', () => {
    render(<ThemeToggleButton />);
    const btn = screen.getByRole('button', { name: '切换浅色外观' });
    fireEvent.click(btn);
    expect(usePrefsStore.getState().theme).toBe('light');
    expect(screen.getByRole('button', { name: '切换深色外观' })).toBeInTheDocument();
  });

  it('keeps primary chat actions direct and reveals secondary tools via 更多工具 + Esc dismiss', () => {
    const onBranch = vi.fn();
    render(
      <ChatQuickActions
        busy={false}
        hasCharacter
        hasChat
        hasAssistant
        onRegenerate={vi.fn()}
        onContinue={vi.fn()}
        onImpersonate={vi.fn()}
        onBranch={onBranch}
        onInspect={vi.fn()}
        onNewChat={vi.fn()}
      />,
    );

    expect(screen.getByRole('button', { name: '重新生成' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '继续' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: '新建对话' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '创建分支' })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '更多工具' }));
    expect(screen.getByRole('region', { name: '更多工具' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: '创建分支' }));
    expect(onBranch).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole('region', { name: '更多工具' })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: '更多工具' }));
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(screen.queryByRole('region', { name: '更多工具' })).not.toBeInTheDocument();
  });
});
