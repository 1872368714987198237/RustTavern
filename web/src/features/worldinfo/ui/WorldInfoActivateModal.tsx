import { useId, useState } from 'react';
import { FlaskConical, Play } from 'lucide-react';
import { toast } from '@/shared/model/uiStore';
import { Button } from '@/shared/ui/Button';
import { EmptyState } from '@/shared/ui/EmptyState';
import { GlassCard } from '@/shared/ui/GlassCard';
import { Modal } from '@/shared/ui/Modal';
import { Pill } from '@/shared/ui/Pill';
import { useActivateWorldInfo } from '../model/useWorldInfoQueries';
import { WORLD_INFO_POSITION_LABELS, type WorldInfoActivationEntry } from '../types';

const DEFAULT_MESSAGES = '雨后的巷口，路灯把水洼照成一片碎金。\n我撑着伞问她：这里离茶馆还有多远？';
const FIELD =
  'w-full rounded-xl border border-line bg-surface px-3 py-2 text-sm text-fg placeholder:text-fg-faint outline-none transition-colors focus:border-accent/60 focus:bg-surface-hover';

function positionLabel(position: string): string {
  return WORLD_INFO_POSITION_LABELS[position] ?? position;
}

function ActivatedEntryCard({ entry }: { entry: WorldInfoActivationEntry }) {
  return (
    <GlassCard className="p-3">
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="truncate text-sm font-medium text-fg">{entry.comment.trim() || `条目 #${entry.uid}`}</p>
          <p className="mt-0.5 truncate text-xs text-fg-faint">
            {entry.world} · #{entry.uid}
          </p>
        </div>
        <Pill tone="accent" size="xs">
          {positionLabel(entry.position)}
        </Pill>
      </div>
      <p className="mt-2 whitespace-pre-wrap break-words text-xs leading-relaxed text-fg-muted">{entry.content}</p>
    </GlassCard>
  );
}

export interface WorldInfoActivateModalProps {
  open: boolean;
  onClose: () => void;
}

export function WorldInfoActivateModal({ open, onClose }: WorldInfoActivateModalProps) {
  const inputId = useId();
  const [messagesText, setMessagesText] = useState(DEFAULT_MESSAGES);
  const { mutateAsync, isPending, data, error, reset } = useActivateWorldInfo();

  const handleClose = () => {
    reset();
    setMessagesText(DEFAULT_MESSAGES);
    onClose();
  };

  const handleRun = async () => {
    const messages = messagesText
      .split(/\r?\n/)
      .map((line) => line.trim())
      .filter(Boolean);
    if (messages.length === 0) {
      toast.error('无法运行激活测试', { description: '请输入至少一行示例聊天。' });
      return;
    }
    try {
      await mutateAsync({ messages, dry_run: true, max_context: 4096 });
    } catch (runError) {
      toast.error('激活测试失败', { description: runError instanceof Error ? runError.message : '请求失败' });
    }
  };

  return (
    <Modal
      open={open}
      onClose={handleClose}
      title="世界书激活测试"
      description="用示例聊天跑一次 dry-run 扫描，不会保存任何定时状态。"
      footer={
        <>
          <Button variant="secondary" size="sm" onClick={handleClose}>
            关闭
          </Button>
          <Button size="sm" pending={isPending} onClick={() => void handleRun()}>
            <Play size={15} aria-hidden="true" />
            运行激活测试
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <div className="space-y-1.5">
          <label htmlFor={inputId} className="block text-xs font-medium text-fg-muted">
            示例聊天（每行一条，从旧到新）
          </label>
          <textarea
            id={inputId}
            rows={4}
            value={messagesText}
            onChange={(event) => setMessagesText(event.target.value)}
            className={`${FIELD} resize-y leading-relaxed`}
            placeholder="输入包含世界书关键词的示例聊天"
          />
        </div>

        {error && !isPending ? (
          <p role="alert" className="rounded-xl bg-danger-soft px-3 py-2 text-xs text-danger">
            激活测试失败：{error.message}
          </p>
        ) : null}

        {data ? (
          <div className="space-y-3">
            <div className="flex flex-wrap gap-2">
              <Pill tone="accent">范围内 {data.entries_in_scope} 条</Pill>
              <Pill tone="neutral">循环 {data.loops}</Pill>
              <Pill tone={data.budget_overflowed ? 'warning' : 'success'}>
                {data.budget_overflowed ? '预算溢出' : '预算正常'}
              </Pill>
              <Pill tone="neutral">深度 {data.settings.depth}</Pill>
              <Pill tone="neutral">预算 {data.settings.budget_percent}%</Pill>
            </div>

            {data.activated.length === 0 ? (
              <EmptyState
                icon={<FlaskConical size={20} aria-hidden="true" />}
                title="没有条目被激活"
                description="试试输入世界书条目里的关键词。"
              />
            ) : (
              <ul className="space-y-2" aria-label="已激活条目">
                {data.activated.map((entry, index) => (
                  <li key={`${entry.world}-${entry.uid}-${index}`}>
                    <ActivatedEntryCard entry={entry} />
                  </li>
                ))}
              </ul>
            )}
          </div>
        ) : null}
      </div>
    </Modal>
  );
}
