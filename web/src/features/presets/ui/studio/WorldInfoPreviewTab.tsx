import { useMutation } from '@tanstack/react-query';
import { BookOpen, Zap } from 'lucide-react';
import { useState } from 'react';
import { Button, Spinner } from '@/shared/ui/Button';
import { EmptyState } from '@/shared/ui/EmptyState';
import { GlassCard } from '@/shared/ui/GlassCard';
import { Pill } from '@/shared/ui/Pill';
import { previewWorldInfoActivation } from '../../api';
import { WorldInfoReportList } from './WorldInfoReportList';

export interface WorldInfoPreviewTabProps {
  /** Live `openai_max_context`; `null` lets the server budget against the model's context. */
  maxContext: number | null;
}

const SAMPLES = ['战斗', '角色设定', '21点'] as const;

const CHIP =
  'min-h-8 rounded-full border border-line bg-surface px-3 text-xs text-fg-muted transition-colors hover:border-accent/50 hover:text-fg';

/** 「世界书激活预览」tab: which entries of the books in scope fire for a sample of chat text. */
export function WorldInfoPreviewTab({ maxContext }: WorldInfoPreviewTabProps) {
  const [text, setText] = useState('');
  const scan = useMutation({
    mutationFn: (input: { text: string; maxContext: number | null }) =>
      previewWorldInfoActivation(input.text, input.maxContext ?? undefined),
  });
  const result = scan.data;

  return (
    <div className="grid gap-3 lg:grid-cols-[minmax(0,1fr)_minmax(0,2fr)]">
      <GlassCard className="h-fit space-y-3 p-4">
        <label className="block space-y-1.5">
          <span className="text-sm font-semibold text-fg">示例对话文本</span>
          <textarea
            aria-label="示例对话文本"
            rows={6}
            value={text}
            onChange={(event) => setText(event.target.value)}
            placeholder="粘贴一段聊天内容，或点下面的关键词，检测哪些世界书条目会被激活…"
            className="min-h-32 w-full resize-y rounded-2xl border border-line bg-surface p-3 text-sm leading-relaxed text-fg outline-none placeholder:text-fg-faint focus:border-accent/60"
          />
        </label>
        <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="快捷关键词">
          {SAMPLES.map((sample) => (
            <button
              key={sample}
              type="button"
              className={CHIP}
              onClick={() => setText((current) => (current.trim() === '' ? sample : `${current.trimEnd()}，${sample}`))}
            >
              {sample}
            </button>
          ))}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" onClick={() => scan.mutate({ text, maxContext })} disabled={scan.isPending || text.trim() === ''}>
            {scan.isPending ? <Spinner className="size-3.5" /> : <Zap size={15} aria-hidden="true" />}
            检测命中
          </Button>
          <span className="text-xs text-fg-faint">预算上限 {maxContext ?? '模型上下文'} tok</span>
        </div>
        {scan.isError ? (
          <p role="alert" className="text-sm text-danger">
            {scan.error instanceof Error ? scan.error.message : '请求失败'}
          </p>
        ) : null}
      </GlassCard>

      <section aria-label="激活结果" aria-busy={scan.isPending} className="min-w-0">
        {result === undefined ? (
          <EmptyState
            icon={<BookOpen size={22} aria-hidden="true" />}
            title="还没有检测结果"
            description="输入示例文本后点「检测命中」，这里会列出被激活和被跳过的条目。"
          />
        ) : result.entriesInScope === 0 ? (
          <EmptyState
            icon={<BookOpen size={22} aria-hidden="true" />}
            title="尚未配置世界书"
            description="在「世界书」分区选择全局世界书，或为当前角色绑定一本，再回来检测。"
          />
        ) : (
          <div className="space-y-4">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-2 text-sm text-fg-muted">
              <Pill tone="accent">命中 {result.reports.filter((report) => report.activated).length} 条</Pill>
              <span>激活约 {result.activatedTokens} tok</span>
              <span className="text-fg-faint">范围内 {result.entriesInScope} 条</span>
              {result.budgetOverflowed ? <Pill tone="warning">超出预算，部分条目被跳过</Pill> : null}
            </div>
            <WorldInfoReportList reports={result.reports} />
          </div>
        )}
      </section>
    </div>
  );
}
