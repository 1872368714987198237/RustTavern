import type { ReactNode } from 'react';
import { ChatQuickActions } from './ChatQuickActions';

export interface ChatWorkspaceChipsProps {
  busy: boolean;
  character: string | null;
  activeFileName: string | null;
  hasAssistant: boolean;
  quickActionExtras?: ReactNode;
  onRegenerate: () => void;
  onContinue: () => void;
  onImpersonate: () => void;
  onBranch: () => void;
  onInspect: () => void;
  onNewChat: () => void;
}

/** Quick action chip row for the chat workspace stage. */
export function ChatWorkspaceChips({
  busy,
  character,
  activeFileName,
  hasAssistant,
  quickActionExtras,
  onRegenerate,
  onContinue,
  onImpersonate,
  onBranch,
  onInspect,
  onNewChat,
}: ChatWorkspaceChipsProps) {
  return (
    <ChatQuickActions
      busy={busy}
      hasCharacter={Boolean(character)}
      hasChat={Boolean(activeFileName)}
      hasAssistant={hasAssistant}
      onRegenerate={onRegenerate}
      onContinue={onContinue}
      onImpersonate={onImpersonate}
      onBranch={onBranch}
      onInspect={onInspect}
      onNewChat={onNewChat}
      extra={quickActionExtras}
    />
  );
}
