import { memo, useState } from 'react';
import { ChevronDown, ChevronRight, Copy } from 'lucide-react';
import { toast } from '@/shared/model/uiStore';
import { Button, Pill, type PillTone } from '@/shared/ui';
import { copyReplyText } from '../lib/clipboard';
import type { CompareColumnState, CompareStatus } from '../lib/compareStream';

const STATUS_META: Record<CompareStatus, { label: string; tone: PillTone }> = {
  idle: { label: '等待中', tone: 'neutral' },
  streaming: { label: '生成中…', tone: 'accent' },
  done: { label: '完成', tone: 'success' },
  error: { label: '失败', tone: 'danger' },
  stopped: { label: '已停止', tone: 'warning' },
};

export interface CompareColumnProps {
  column: CompareColumnState;
  onAdopt: (text: string, model: string, reasoning: string) => void;
}

/** One model's streaming comparison card with live metrics, reasoning and adopt/copy actions. */
export const CompareColumn = memo(function CompareColumn({ column, onAdopt }: CompareColumnProps) {
  const [reasoningOpen, setReasoningOpen] = useState(false);
  const hasText = column.text.trim().length > 0;
  const status = STATUS_META[column.status];
  const canAdopt = hasText && column.status !== 'error';
  const ttft = column.ttftMs === null ? 'TTFT — ms' : `TTFT ${column.ttftMs} ms`;
  const speed =
    column.speed === null ? '速度 — tok/s' : `速度 ${column.speed.toFixed(1)} tok/s`;

  async function handleCopy() {
    if (!column.text) return;
    const ok = await copyReplyText(column.text);
    if (ok) toast.success('已复制回复', { description: column.profileName });
    else toast.error('复制失败', { description: '浏览器不支持或未授权剪贴板' });
  }

  return (
    <article
      aria-label={`对比回复 ${column.profileName}`}
      className="flex min-w-0 flex-col gap-2.5 rounded-2xl border border-line bg-white/4 p-3"
    >
      <header className="space-y-2">
        <div className="flex items-start justify-between gap-2">
          <div className="min-w-0">
            <h3 className="truncate text-sm font-semibold text-fg">{column.profileName}</h3>
            <Pill tone="accent" size="xs" className="mt-1 max-w-full truncate">
              {column.model || '未知模型'}
            </Pill>
          </div>
          <Pill tone={status.tone} size="xs" dot={column.status === 'streaming'}>
            {status.label}
          </Pill>
        </div>
        <div className="flex flex-wrap items-center gap-1.5 text-[0.6875rem] text-fg-muted">
          <span className="rounded-full bg-white/5 px-2 py-0.5 tabular-nums">{ttft}</span>
          <span className="rounded-full bg-white/5 px-2 py-0.5 tabular-nums">{speed}</span>
          <Pill size="xs">{column.tokens} tokens</Pill>
        </div>
      </header>

      {column.reasoning ? (
        <div>
          <button
            type="button"
            aria-expanded={reasoningOpen}
            onClick={() => setReasoningOpen((open) => !open)}
            className="inline-flex items-center gap-1 rounded-lg py-1 text-xs font-medium text-fg-muted transition-colors hover:text-fg"
          >
            {reasoningOpen ? (
              <ChevronDown size={14} aria-hidden="true" />
            ) : (
              <ChevronRight size={14} aria-hidden="true" />
            )}
            {reasoningOpen ? '收起思考过程' : '展开思考过程'}
          </button>
          {reasoningOpen ? (
            <pre className="mt-1 max-h-32 overflow-y-auto rounded-xl bg-black/20 p-2 text-xs whitespace-pre-wrap text-fg-muted break-words">
              {column.reasoning}
            </pre>
          ) : null}
        </div>
      ) : null}

      <div
        role="region"
        aria-label={`${column.profileName} 回复内容`}
        className="min-h-28 flex-1 overflow-y-auto rounded-xl bg-black/15 p-2.5 text-sm leading-relaxed whitespace-pre-wrap break-words text-fg"
      >
        {column.text || (
          <span className="text-xs text-fg-faint">
            {column.status === 'streaming'
              ? '正在等待首个 token…'
              : column.status === 'error'
                ? '没有生成内容'
                : '（空回复）'}
          </span>
        )}
      </div>

      {column.error ? (
        <p
          role="alert"
          className="rounded-xl border border-danger/30 bg-danger-soft px-2.5 py-1.5 text-xs text-danger"
        >
          {column.error}
        </p>
      ) : null}

      <footer className="flex items-center gap-2 border-t border-line pt-2">
        <Button
          size="sm"
          className="flex-1"
          disabled={!canAdopt}
          onClick={() => onAdopt(column.text, column.model, column.reasoning)}
        >
          采纳此回复
        </Button>
        <Button
          size="sm"
          variant="secondary"
          disabled={!hasText}
          onClick={() => void handleCopy()}
        >
          <Copy size={14} aria-hidden="true" />
          复制
        </Button>
      </footer>
    </article>
  );
});
