import type { ReactNode } from 'react';
import { GitBranch, Play, Plus, RotateCcw, ScrollText, UserRound } from 'lucide-react';

export interface ChatQuickActionsProps {
  busy: boolean;
  hasCharacter: boolean;
  hasChat: boolean;
  hasAssistant: boolean;
  onRegenerate: () => void;
  onContinue: () => void;
  onImpersonate: () => void;
  onBranch: () => void;
  onInspect: () => void;
  onNewChat: () => void;
  /** Extra page-level productivity chips appended to the action row. */
  extra?: ReactNode;
}

function QuickChip({
  label,
  icon,
  disabled,
  onClick,
}: {
  label: string;
  icon: ReactNode;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      className="stage-chip disabled:pointer-events-none disabled:opacity-40"
      disabled={disabled}
      onClick={onClick}
    >
      {icon}
      <span>{label}</span>
    </button>
  );
}

/** Quick action chips above the composer (猫箱's `.stage-chips` row). */
export function ChatQuickActions({
  busy,
  hasCharacter,
  hasChat,
  hasAssistant,
  onRegenerate,
  onContinue,
  onImpersonate,
  onBranch,
  onInspect,
  onNewChat,
  extra,
}: ChatQuickActionsProps) {
  return (
    <div role="group" aria-label="快捷操作" className="stage-chips">
      <QuickChip
        label="重新生成"
        icon={<RotateCcw size={16} aria-hidden="true" />}
        disabled={busy || !hasChat || !hasAssistant}
        onClick={onRegenerate}
      />
      <QuickChip
        label="继续"
        icon={<Play size={16} aria-hidden="true" />}
        disabled={busy || !hasChat || !hasAssistant}
        onClick={onContinue}
      />
      <QuickChip
        label="扮演用户"
        icon={<UserRound size={16} aria-hidden="true" />}
        disabled={busy || !hasChat}
        onClick={onImpersonate}
      />
      <QuickChip
        label="创建分支"
        icon={<GitBranch size={16} aria-hidden="true" />}
        disabled={busy || !hasChat}
        onClick={onBranch}
      />
      <QuickChip
        label="查看提示词"
        icon={<ScrollText size={16} aria-hidden="true" />}
        disabled={!hasCharacter}
        onClick={onInspect}
      />
      <QuickChip
        label="新建对话"
        icon={<Plus size={16} aria-hidden="true" />}
        disabled={!hasCharacter || busy}
        onClick={onNewChat}
      />
      {extra}
    </div>
  );
}
