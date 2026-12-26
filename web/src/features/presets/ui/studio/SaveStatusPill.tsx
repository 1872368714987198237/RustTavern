import { Button, Spinner } from '@/shared/ui/Button';
import { Pill, type PillTone } from '@/shared/ui/Pill';
import type { SaveStatus } from '../../model/useAutoSave';

export interface SaveStatusPillProps {
  status: SaveStatus;
  /** Edits exist that are not on the server yet (debounce pending or a write in flight). */
  pending: boolean;
  savedAt: Date | null;
  error: string;
  onRetry: () => void;
  onSave: () => void;
}

const TONE: Record<SaveStatus, PillTone> = {
  idle: 'neutral',
  saving: 'warning',
  saved: 'success',
  error: 'danger',
  invalid: 'danger',
};

function pillLabel(status: SaveStatus, savedAt: Date | null): string {
  if (status === 'invalid') return '未保存';
  if (status === 'error') return '保存失败';
  if (status === 'saved' && savedAt) return `已自动保存 ${savedAt.toTimeString().slice(0, 8)}`;
  return '自动保存已开启';
}

/** Live state of the auto-save: saved (emerald) / saving (amber) / failed (crimson). */
export function SaveStatusPill({ status, pending, savedAt, error, onRetry, onSave }: SaveStatusPillProps) {
  const busy = status === 'saving' || pending;
  const failed = !busy && (status === 'error' || status === 'invalid');
  return (
    <div className="flex flex-wrap items-center gap-2" role="status" aria-live="polite">
      {status === 'invalid' && !busy ? (
        <span className="text-xs text-danger">采样参数不是有效数字，修正后才会保存</span>
      ) : null}
      {status === 'error' && !busy ? <span className="text-xs text-danger">{error}</span> : null}
      <Pill tone={busy ? 'warning' : TONE[status]} dot={status === 'saved' && !busy}>
        {busy ? <Spinner className="size-3" /> : null}
        {pillLabel(busy ? 'saving' : status, savedAt)}
      </Pill>
      {failed ? (
        <button type="button" className="text-sm text-danger underline underline-offset-2" onClick={onRetry}>
          重试
        </button>
      ) : null}
      <Button size="sm" variant="secondary" onClick={onSave} disabled={busy}>
        手动保存
      </Button>
    </div>
  );
}
