import { useEffect, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { RefreshCw } from 'lucide-react';
import { Button } from '@/shared/ui';
import {
  subscribeRemoteResourceChanged,
  type RemoteResourceChangedDetail,
} from '@/shared/lib/remoteSync';
import { invalidateRemoteResource } from './useGlobalSyncEvents';

/**
 * Calm, non-blocking amber banner shown when another device updates shared
 * state. Never an error toast: data was already invalidated in the background,
 * and 「加载最新」 refetches on demand.
 */
export function RemoteChangeBanner() {
  const queryClient = useQueryClient();
  const [detail, setDetail] = useState<RemoteResourceChangedDetail | null>(null);

  useEffect(() => subscribeRemoteResourceChanged(setDetail), []);

  if (!detail) return null;

  const reload = () => {
    void invalidateRemoteResource(queryClient, detail.resource);
    setDetail(null);
  };

  return (
    <div
      role="status"
      aria-live="polite"
      className="fixed left-1/2 top-[calc(0.75rem+var(--safe-top))] z-(--z-toast) flex max-w-[calc(100vw-1.5rem)] -translate-x-1/2 items-center gap-3 rounded-full border border-warning/30 bg-warning-soft px-4 py-2 text-sm text-fg shadow-float backdrop-blur-md"
    >
      <span className="truncate">另一台设备更新了此内容</span>
      <Button size="sm" variant="secondary" className="h-8 px-3" onClick={reload}>
        <RefreshCw size={14} aria-hidden="true" />
        加载最新
      </Button>
      <button
        type="button"
        className="text-xs text-fg-muted hover:text-fg"
        aria-label="忽略远端更新提示"
        onClick={() => setDetail(null)}
      >
        忽略
      </button>
    </div>
  );
}
