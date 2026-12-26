import { useQuery } from '@tanstack/react-query';
import { Eye, EyeOff, RotateCcw } from 'lucide-react';
import { isApiError } from '@/shared/api';
import { Button, Pill, Spinner } from '@/shared/ui';
import { errorMessage } from '../api';
import { backupKeys, previewBackup, type BackupItem } from '../backupsApi';

function formatSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return '—';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function formatTime(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleString('zh-CN', { hour12: false });
}

function BackupPreviewPanel({ backupId }: { backupId: string }) {
  const query = useQuery({
    queryKey: backupKeys.preview(backupId),
    queryFn: ({ signal }) => previewBackup(backupId, signal),
    staleTime: 30_000,
    retry: false,
  });

  if (query.isPending) {
    return (
      <div className="flex items-center gap-2 bg-white/3 px-3 py-2 text-xs text-fg-muted">
        <Spinner className="size-3.5" />
        正在读取预览…
      </div>
    );
  }
  if (query.isError) {
    const missing =
      isApiError(query.error) && (query.error.status === 404 || query.error.code === 'not_found');
    return (
      <p role="alert" className="bg-white/3 px-3 py-2 text-xs text-fg-muted">
        {missing ? '当前后端尚未提供备份预览接口。' : `预览失败：${errorMessage(query.error)}`}
      </p>
    );
  }
  const preview = query.data;
  if (preview.messages.length === 0) {
    return <p className="bg-white/3 px-3 py-2 text-xs text-fg-muted">此备份没有可显示的消息</p>;
  }
  return (
    <div className="space-y-1.5 bg-white/3 px-3 py-2">
      <p className="text-[0.6875rem] text-fg-faint">
        共 {preview.messageCount} 条消息 · 最近 {preview.messages.length} 条
      </p>
      <ul className="space-y-1">
        {preview.messages.map((message, index) => (
          <li key={index} className="flex items-start gap-2 text-xs">
            <span className="shrink-0 text-[0.6875rem] text-fg-faint">
              {message.isUser ? '用户' : message.name || '角色'}
            </span>
            <span className="line-clamp-2 min-w-0 flex-1 text-fg-muted">{message.text}</span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export interface BackupRowProps {
  item: BackupItem;
  expanded: boolean;
  restoring: boolean;
  disabled: boolean;
  onTogglePreview: () => void;
  onRestore: () => void;
}

/** One cold backup entry with metadata, preview toggle and rollback action. */
export function BackupRow({
  item,
  expanded,
  restoring,
  disabled,
  onTogglePreview,
  onRestore,
}: BackupRowProps) {
  return (
    <li className="overflow-hidden rounded-2xl border border-line bg-white/3">
      <div className="flex flex-col gap-2 p-3">
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <p className="truncate text-sm font-medium text-fg">
              {item.reason?.trim() || item.id}
            </p>
            <p className="mt-0.5 truncate font-mono text-[0.6875rem] text-fg-faint">{item.id}</p>
          </div>
          <Pill size="xs" tone="neutral">
            {formatSize(item.size_bytes)}
          </Pill>
        </div>
        <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-fg-muted">
          <time dateTime={item.created_at}>{formatTime(item.created_at)}</time>
          {typeof item.message_count === 'number' ? (
            <span>· {item.message_count} 条消息</span>
          ) : null}
        </div>
        {item.snippet ? <p className="line-clamp-2 text-xs text-fg-muted">{item.snippet}</p> : null}
        <div className="flex flex-wrap items-center gap-1.5">
          <Button size="sm" variant="ghost" onClick={onTogglePreview}>
            {expanded ? (
              <EyeOff size={14} aria-hidden="true" />
            ) : (
              <Eye size={14} aria-hidden="true" />
            )}
            {expanded ? '收起预览' : '预览'}
          </Button>
          <Button size="sm" variant="secondary" pending={restoring} disabled={disabled} onClick={onRestore}>
            <RotateCcw size={14} aria-hidden="true" />
            回滚到此版本
          </Button>
        </div>
      </div>
      {expanded ? <BackupPreviewPanel backupId={item.id} /> : null}
    </li>
  );
}
