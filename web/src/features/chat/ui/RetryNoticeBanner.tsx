import { TimerReset, X } from 'lucide-react';
import type { RetryNotice } from '../model/chatStore';

const REASON_LABELS: Record<string, string> = {
  empty_output: '输出为空',
  min_tokens: '输出不足',
  error: 'API 报错',
  upstream_error: 'API 报错',
  api_error: 'API 报错',
};

export function retryNoticeMessage(notice: RetryNotice): string {
  const raw = notice.reason.trim();
  const reason = REASON_LABELS[raw] ?? (raw || '输出不足');
  const seconds = (Math.max(0, notice.delay_ms) / 1000).toFixed(1);
  const attempt =
    notice.max_retries > 0 ? `${notice.attempt}/${notice.max_retries}` : `${notice.attempt}`;
  return `${reason}，${seconds}s 后自动第 ${attempt} 次重试…`;
}

export interface RetryNoticeBannerProps {
  notice: RetryNotice;
  onCancel: () => void;
}

/** Amber glass banner announcing a pending automatic retry, with cancel. */
export function RetryNoticeBanner({ notice, onCancel }: RetryNoticeBannerProps) {
  return (
    <div
      role="status"
      aria-live="polite"
      className="flex w-full max-w-[44rem] items-center gap-2 rounded-2xl border border-warning/30 bg-warning-soft px-3 py-2 text-xs text-fg shadow-float backdrop-blur-md"
    >
      <TimerReset size={15} aria-hidden="true" className="shrink-0 text-warning" />
      <span className="min-w-0 flex-1 truncate text-warning">{retryNoticeMessage(notice)}</span>
      <button
        type="button"
        className="inline-flex h-8 shrink-0 items-center gap-1 rounded-full border border-warning/30 px-2.5 text-xs font-medium text-fg transition-colors hover:bg-surface-hover"
        onClick={onCancel}
      >
        <X size={13} aria-hidden="true" />
        取消
      </button>
    </div>
  );
}
