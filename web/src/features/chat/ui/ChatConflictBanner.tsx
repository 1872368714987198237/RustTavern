import { AlertTriangle, X } from 'lucide-react';
import { Button } from '@/shared/ui';
import type { ChatConflictState, ConflictResolution } from '../model/useChatSave';

export interface ChatConflictBannerProps {
  conflict: ChatConflictState;
  busy?: boolean;
  onResolve: (action: ConflictResolution) => void | Promise<void>;
  onDismiss?: () => void;
}

/** Calm 409 banner: load latest, overwrite with local changes, or save as a branch. */
export function ChatConflictBanner({
  conflict,
  busy = false,
  onResolve,
  onDismiss,
}: ChatConflictBannerProps) {
  const latestCount = conflict.latestMessages?.length ?? null;
  return (
    <section
      role="alert"
      aria-label="聊天冲突"
      className="glass mx-3 mt-3 flex flex-col gap-2.5 rounded-2xl border border-warning/40 p-3 text-xs text-fg"
    >
      <div className="flex items-start gap-2">
        <AlertTriangle size={15} aria-hidden="true" className="mt-0.5 shrink-0 text-warning" />
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium">这段对话已在其他设备更新</p>
          <p className="mt-0.5 text-fg-muted">
            本地改动尚未保存
            {latestCount !== null ? `；服务器最新版本有 ${latestCount} 条消息` : ''}。可以加载最新内容，或保留本地版本。
          </p>
        </div>
        {onDismiss ? (
          <button
            type="button"
            aria-label="关闭冲突提示"
            onClick={onDismiss}
            className="grid size-7 shrink-0 place-items-center rounded-full text-fg-muted hover:bg-surface-hover hover:text-fg"
          >
            <X size={14} aria-hidden="true" />
          </button>
        ) : null}
      </div>
      <div className="flex flex-wrap gap-1.5">
        <Button
          size="sm"
          variant="secondary"
          disabled={busy}
          onClick={() => void onResolve('reload')}
        >
          加载最新
        </Button>
        <Button
          size="sm"
          variant="secondary"
          disabled={busy}
          onClick={() => void onResolve('overwrite')}
        >
          保留本地并覆盖
        </Button>
        <Button size="sm" disabled={busy} onClick={() => void onResolve('branch')}>
          另存为新分支
        </Button>
      </div>
    </section>
  );
}
