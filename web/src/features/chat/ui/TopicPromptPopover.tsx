import { useCallback, useEffect, useState, type FormEvent } from 'react';
import { SlidersHorizontal, X } from 'lucide-react';
import type { ChatMetadata } from '@/entities/chat';
import { toast } from '@/shared/model/uiStore';
import { errorMessage } from '../api';
import { readAssistantTopic, topicDisplayTitle } from '../lib/assistant';
import { usePatchAssistantTopic } from '../model/useAssistantTopic';
import { ChatPromptOverridesSection } from './ChatPromptOverridesSection';

export interface TopicPromptPopoverProps {
  character: string;
  chat: string;
  metadata: ChatMetadata | null | undefined;
  preset?: string | null;
  onSaveMetadata?: (metadata: ChatMetadata) => Promise<boolean>;
}

/**
 * Cherry Studio / RikkaHub–style topic chip for the built-in assistant:
 * edits `chat_metadata.extensions.rusttavern` title and system prompt.
 */
export function TopicPromptPopover({
  character,
  chat,
  metadata,
  preset,
  onSaveMetadata,
}: TopicPromptPopoverProps) {
  const topic = readAssistantTopic(metadata);
  const [open, setOpen] = useState(false);
  const [title, setTitle] = useState(topic.title);
  const [systemPrompt, setSystemPrompt] = useState(topic.systemPrompt);
  const patch = usePatchAssistantTopic();

  const openPopover = useCallback(() => {
    const latest = readAssistantTopic(metadata);
    setTitle(latest.title);
    setSystemPrompt(latest.systemPrompt);
    setOpen(true);
  }, [metadata]);

  useEffect(() => {
    if (!open) return;
    function onKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') setOpen(false);
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open]);

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    try {
      await patch.mutateAsync({
        character,
        chat,
        title: title.trim(),
        system_prompt: systemPrompt,
      });
      toast.success('话题设置已保存');
      setOpen(false);
    } catch (error) {
      toast.error('保存话题设置失败', { description: errorMessage(error) });
    }
  }

  return (
    <div className="relative">
      <button
        type="button"
        aria-label="话题设置"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => (open ? setOpen(false) : openPopover())}
        className="glass flex h-10 max-w-44 items-center gap-1.5 rounded-full border border-line px-3 text-xs font-medium text-fg transition-colors hover:bg-surface-hover"
      >
        <SlidersHorizontal size={14} aria-hidden="true" />
        <span className="truncate">{topicDisplayTitle(topic.title, chat)}</span>
      </button>
      {open ? (
        <form
          role="dialog"
          aria-label="话题设置"
          onSubmit={(event) => void save(event)}
          className="absolute top-full right-0 z-50 mt-2 flex w-[min(20rem,calc(100vw-1.5rem))] flex-col gap-3 rounded-2xl glass-strong p-3.5 shadow-float"
        >
          <div className="flex items-center justify-between gap-2">
            <h2 className="text-sm font-semibold text-fg">话题设置</h2>
            <button
              type="button"
              aria-label="关闭话题设置"
              onClick={() => setOpen(false)}
              className="grid size-8 place-items-center rounded-full text-fg-muted hover:bg-surface-hover hover:text-fg"
            >
              <X size={15} aria-hidden="true" />
            </button>
          </div>
          <label className="flex flex-col gap-1 text-xs text-fg-muted">
            话题标题
            <input
              aria-label="话题标题"
              type="text"
              value={title}
              placeholder="未命名话题"
              onChange={(event) => setTitle(event.target.value)}
              className="h-10 rounded-xl border border-line bg-input px-3 text-sm text-fg outline-none placeholder:text-fg-faint focus:border-accent"
            />
          </label>
          <label className="flex flex-col gap-1 text-xs text-fg-muted">
            专属系统提示词
            <textarea
              aria-label="专属系统提示词"
              rows={4}
              value={systemPrompt}
              placeholder="留空则使用默认助手提示词"
              onChange={(event) => setSystemPrompt(event.target.value)}
              className="resize-y rounded-xl border border-line bg-input px-3 py-2 text-sm text-fg outline-none placeholder:text-fg-faint focus:border-accent"
            />
          </label>
          <ChatPromptOverridesSection
            character={character}
            chat={chat}
            metadata={metadata}
            preset={preset}
            enabled={open}
            onSaveMetadata={onSaveMetadata}
          />
          <div className="flex justify-end gap-2">
            <button
              type="button"
              onClick={() => setOpen(false)}
              className="h-9 rounded-full px-3.5 text-sm text-fg-muted hover:bg-surface-hover hover:text-fg"
            >
              取消
            </button>
            <button
              type="submit"
              disabled={patch.isPending}
              className="h-9 rounded-full bg-accent px-4 text-sm font-medium text-white shadow-glow hover:bg-accent-hover disabled:opacity-50"
            >
              {patch.isPending ? '保存中…' : '保存'}
            </button>
          </div>
        </form>
      ) : null}
    </div>
  );
}
