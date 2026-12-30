import { useEffect, useRef, useState, type ReactNode } from 'react';
import { GitBranch, MoreHorizontal, Play, Plus, RotateCcw, ScrollText, UserRound } from 'lucide-react';

interface ChatQuickActionsProps {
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
  extra?: ReactNode;
}

const TOOL_BTN =
  'flex min-h-10 items-center gap-2 rounded-xl border border-line bg-surface px-3 py-2 text-left text-xs font-medium text-fg transition-colors hover:bg-surface-hover active:bg-surface-active disabled:pointer-events-none disabled:opacity-40';

/** Decluttered tiered quick actions: primary 3 chips + expandable "更多工具" panel. */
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
  const [toolsOpen, setToolsOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!toolsOpen) return;
    const onPointerDown = (e: PointerEvent) => {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setToolsOpen(false);
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setToolsOpen(false);
    };
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [toolsOpen]);

  const run = (action: () => void) => () => {
    setToolsOpen(false);
    action();
  };

  return (
    <div ref={rootRef} className="relative flex max-w-full flex-col items-center">
      {toolsOpen ? (
        <div
          role="region"
          aria-label="更多工具"
          onClick={() => setToolsOpen(false)}
          className="glass-strong mb-2 w-[min(26rem,calc(100vw-1.5rem))] rounded-2xl p-3 shadow-float"
        >
          <p className="mb-1.5 px-1 text-[0.6875rem] font-medium text-fg-faint">对话控制</p>
          <div className="grid grid-cols-3 gap-1.5" onClick={(e) => e.stopPropagation()}>
            <button type="button" className={TOOL_BTN} disabled={busy || !hasChat} onClick={run(onImpersonate)}>
              <UserRound size={15} className="shrink-0 text-fg-muted" aria-hidden="true" />
              <span className="truncate">扮演用户</span>
            </button>
            <button type="button" className={TOOL_BTN} disabled={busy || !hasChat} onClick={run(onBranch)}>
              <GitBranch size={15} className="shrink-0 text-fg-muted" aria-hidden="true" />
              <span className="truncate">创建分支</span>
            </button>
            <button type="button" className={TOOL_BTN} disabled={!hasCharacter} onClick={run(onInspect)}>
              <ScrollText size={15} className="shrink-0 text-fg-muted" aria-hidden="true" />
              <span className="truncate">查看提示词</span>
            </button>
          </div>
          {extra ? (
            <>
              <p className="mt-2.5 mb-1.5 px-1 text-[0.6875rem] font-medium text-fg-faint">效率与管理</p>
              <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-3">{extra}</div>
            </>
          ) : null}
        </div>
      ) : null}
      <div role="group" aria-label="快捷操作" className="stage-chips">
        <button type="button" className="stage-chip disabled:pointer-events-none disabled:opacity-40" disabled={busy || !hasChat || !hasAssistant} onClick={onRegenerate}>
          <RotateCcw size={15} aria-hidden="true" />
          <span>重新生成</span>
        </button>
        <button type="button" className="stage-chip disabled:pointer-events-none disabled:opacity-40" disabled={busy || !hasChat || !hasAssistant} onClick={onContinue}>
          <Play size={15} aria-hidden="true" />
          <span>继续</span>
        </button>
        <button type="button" className="stage-chip disabled:pointer-events-none disabled:opacity-40" disabled={!hasCharacter || busy} onClick={onNewChat}>
          <Plus size={15} aria-hidden="true" />
          <span>新建对话</span>
        </button>
        <button type="button" className="stage-chip" aria-expanded={toolsOpen} aria-haspopup="true" onClick={() => setToolsOpen((v) => !v)}>
          <MoreHorizontal size={15} aria-hidden="true" />
          <span>更多工具</span>
        </button>
      </div>
    </div>
  );
}
