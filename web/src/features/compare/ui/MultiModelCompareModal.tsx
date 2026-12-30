import { useCallback, useEffect, useId, useState } from 'react';
import { Play, Square } from 'lucide-react';
import { cn } from '@/shared/lib/cn';
import { toast } from '@/shared/model/uiStore';
import { Button, Modal, Pill } from '@/shared/ui';
import { useCompareSession } from '../model/useCompareSession';
import { CompareColumn } from './CompareColumn';

export interface CompareProfileOption {
  id: string;
  name: string;
  model: string;
  format: string;
}

export interface MultiModelCompareModalProps {
  open: boolean;
  onClose: () => void;
  character: string | null;
  chat: string | null;
  profiles: readonly CompareProfileOption[];
  /** Pre-filled from the chat composer when the user already typed something. */
  initialText?: string;
  onAdopt?: (text: string, model: string, reasoning: string) => void;
}

const MIN_PROFILES = 2;
const MAX_PROFILES = 4;

/** Cherry Studio style side-by-side multi-model comparison modal. */
export function MultiModelCompareModal({
  open,
  onClose,
  character,
  chat,
  profiles,
  initialText = '',
  onAdopt,
}: MultiModelCompareModalProps) {
  const promptId = useId();
  const [prompt, setPrompt] = useState(() => initialText);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const session = useCompareSession();
  const { reset, stopAll } = session;
  const sessionReady = character !== null && chat !== null;

  useEffect(() => {
    if (!open) {
      stopAll();
      return;
    }
    setPrompt(initialText);
    reset();
  }, [open, initialText, reset, stopAll]);

  const selectedCount = selectedIds.length;
  const selectionValid = selectedCount >= MIN_PROFILES && selectedCount <= MAX_PROFILES;
  const canStart = sessionReady && selectionValid && !session.starting;
  const canPickMore = selectedCount < MAX_PROFILES;

  function toggleProfile(id: string) {
    setSelectedIds((prev) => {
      if (prev.includes(id)) return prev.filter((item) => item !== id);
      if (prev.length >= MAX_PROFILES) return prev;
      return [...prev, id];
    });
  }

  const handleAdopt = useCallback(
    (text: string, model: string, reasoning: string) => {
      onAdopt?.(text, model, reasoning);
      toast.success('已采纳回复', { description: model });
      onClose();
    },
    [onAdopt, onClose],
  );

  function handleClose() {
    stopAll();
    onClose();
  }

  async function handleStart() {
    if (!canStart || character === null || chat === null) return;
    await session.start({ character, chat, text: prompt, profileIds: selectedIds });
  }

  const hint = !sessionReady
    ? '请先打开一个角色聊天再进行对比'
    : profiles.length < MIN_PROFILES
      ? '至少需要 2 个已保存的连接配置'
      : selectedCount < MIN_PROFILES
        ? '请选择 2–4 个连接配置'
        : null;

  return (
    <Modal
      open={open}
      onClose={handleClose}
      title="多模型并排对比"
      description="同时向 2–4 个连接配置发送同一提示词，比较回复质量与速度。"
      className="max-w-6xl"
      footer={
        <>
          <Button variant="secondary" size="sm" disabled={!session.hasStreaming} onClick={stopAll}>
            <Square size={14} aria-hidden="true" />
            全部停止
          </Button>
          <Button
            size="sm"
            pending={session.starting}
            disabled={!canStart}
            onClick={() => void handleStart()}
          >
            <Play size={14} aria-hidden="true" />
            开始并排对比
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <section aria-label="选择连接配置" className="space-y-2">
          <div className="flex items-center justify-between gap-2">
            <span className="text-xs font-medium text-fg-muted">连接配置</span>
            <Pill size="xs" tone={selectionValid ? 'success' : 'neutral'}>
              已选 {selectedCount}/{MAX_PROFILES}
            </Pill>
          </div>
          {profiles.length === 0 ? (
            <p className="text-xs text-fg-faint">还没有保存的连接配置。</p>
          ) : (
            <div className="flex flex-wrap gap-1.5" role="group" aria-label="连接配置多选">
              {profiles.map((profile) => {
                const selected = selectedIds.includes(profile.id);
                const blocked = !selected && !canPickMore;
                return (
                  <button
                    key={profile.id}
                    type="button"
                    aria-pressed={selected}
                    disabled={blocked}
                    onClick={() => toggleProfile(profile.id)}
                    className={cn(
                      'inline-flex items-center gap-1.5 rounded-full border px-3 py-1.5 text-xs transition-colors',
                      selected
                        ? 'border-accent/60 bg-accent-soft text-fg'
                        : 'border-line bg-surface text-fg-muted hover:bg-surface-hover hover:text-fg',
                      blocked && 'cursor-not-allowed opacity-40',
                    )}
                  >
                    <span className="font-medium">{profile.name}</span>
                    <span className="text-[0.6875rem] text-fg-faint">{profile.model}</span>
                  </button>
                );
              })}
            </div>
          )}
        </section>

        <label className="block space-y-1">
          <span className="text-xs font-medium text-fg-muted">提示词</span>
          <textarea
            id={promptId}
            aria-label="提示词"
            rows={3}
            value={prompt}
            onChange={(event) => setPrompt(event.target.value)}
            placeholder="输入要并排对比的提示词（留空则沿用当前聊天上下文）"
            className="w-full resize-y rounded-xl border border-line bg-surface px-3 py-2 text-sm text-fg placeholder:text-fg-faint outline-none focus:border-accent/60 focus:bg-surface-hover"
          />
        </label>

        {hint ? <p className="text-xs text-fg-faint">{hint}</p> : null}
        {session.startError ? (
          <p
            role="alert"
            className="rounded-xl border border-danger/30 bg-danger-soft px-3 py-2 text-xs text-danger"
          >
            对比失败：{session.startError}
          </p>
        ) : null}

        {session.columns.length > 0 ? (
          <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3">
            {session.columns.map((column) => (
              <CompareColumn key={column.profileId} column={column} onAdopt={handleAdopt} />
            ))}
          </div>
        ) : (
          <p className="rounded-2xl border border-dashed border-line px-4 py-8 text-center text-xs text-fg-faint">
            选择 2–4 个连接配置，点击「开始并排对比」查看各模型的实时输出、首字延迟与速度。
          </p>
        )}
      </div>
    </Modal>
  );
}
