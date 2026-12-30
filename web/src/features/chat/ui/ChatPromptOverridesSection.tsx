import { RotateCcw } from 'lucide-react';
import { useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import type { ChatMetadata } from '@/entities/chat';
import { cn } from '@/shared/lib/cn';
import { toast } from '@/shared/model/uiStore';
import { errorMessage, saveChat, type ChatDetail } from '../api';
import { parseChatConflict } from '../lib/chatConflict';
import {
  readPromptOverrides,
  removePromptOverride,
  setPromptOverride,
} from '../lib/promptOverrides';
import { chatKeys, usePromptAssemble } from '../model/useChatQueries';

export interface ChatPromptOverridesSectionProps {
  character: string;
  chat: string;
  metadata: ChatMetadata | null | undefined;
  preset?: string | null;
  enabled?: boolean;
  onSaveMetadata?: (metadata: ChatMetadata) => Promise<boolean>;
}

/** Per-chat preset entry toggles stored in `chat_metadata.extensions.rusttavern`. */
export function ChatPromptOverridesSection({
  character,
  chat,
  metadata,
  preset,
  enabled = true,
  onSaveMetadata,
}: ChatPromptOverridesSectionProps) {
  const queryClient = useQueryClient();
  const assemble = usePromptAssemble({ character, chat, preset, enabled });
  const [busyId, setBusyId] = useState<string | null>(null);
  const entries = assemble.data?.preset_entries ?? [];
  const overrides = readPromptOverrides(metadata ?? undefined);

  async function persist(nextMetadata: ChatMetadata): Promise<boolean> {
    if (onSaveMetadata) return onSaveMetadata(nextMetadata);
    try {
      const cached = queryClient.getQueryData<ChatDetail>(chatKeys.detail(character, chat));
      await saveChat(character, chat, {
        chat_metadata: nextMetadata,
        ...(cached?.chat_hash ? { base_hash: cached.chat_hash } : {}),
      });
      void queryClient.invalidateQueries({ queryKey: chatKeys.detail(character, chat) });
      void queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] });
      return true;
    } catch (error) {
      if (parseChatConflict(error)) {
        toast.error('保存条目覆写冲突', { description: '对话已在其他设备更新，请刷新后重试。' });
      } else {
        toast.error('保存条目覆写失败', { description: errorMessage(error) });
      }
      return false;
    }
  }

  async function apply(identifier: string, nextMetadata: ChatMetadata, message: string) {
    setBusyId(identifier);
    try {
      const saved = await persist(nextMetadata);
      if (saved) toast.success(message);
    } finally {
      setBusyId(null);
    }
  }

  return (
    <section aria-label="本对话条目覆写" className="flex flex-col gap-1.5 border-t border-line pt-2.5">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-xs font-medium text-fg">本对话条目覆写</h3>
        <span className="text-[11px] text-fg-faint">仅影响此对话</span>
      </div>
      {assemble.isPending ? (
        <p className="text-xs text-fg-muted">正在读取预设条目…</p>
      ) : assemble.isError ? (
        <p className="text-xs text-warning">无法读取预设条目：{errorMessage(assemble.error)}</p>
      ) : entries.length === 0 ? (
        <p className="text-xs text-fg-faint">当前预设没有可覆写的条目</p>
      ) : (
        <ul className="max-h-40 space-y-1 overflow-y-auto pr-1">
          {entries.map((entry) => {
            const override = overrides.find((item) => item.identifier === entry.identifier);
            const effective = override ? override.enabled : entry.enabled;
            return (
              <li key={entry.identifier} className="flex items-center gap-2 text-xs">
                <button
                  type="button"
                  role="switch"
                  aria-checked={effective}
                  aria-label={`${entry.name} 本对话启用`}
                  disabled={busyId !== null}
                  onClick={() =>
                    void apply(
                      entry.identifier,
                      setPromptOverride(metadata ?? undefined, entry.identifier, !effective),
                      '已更新本对话条目覆写',
                    )
                  }
                  className={cn(
                    'relative h-5 w-9 shrink-0 rounded-full border transition-colors disabled:opacity-50',
                    effective ? 'border-accent bg-accent/70' : 'border-line bg-input',
                  )}
                >
                  <span
                    className={cn(
                      'absolute top-0.5 size-3.5 rounded-full bg-white transition-all',
                      effective ? 'left-[18px]' : 'left-0.5',
                    )}
                  />
                </button>
                <span className="min-w-0 flex-1 truncate text-fg">{entry.name}</span>
                {override ? (
                  <>
                    <span className="shrink-0 rounded-full bg-accent/15 px-1.5 py-0.5 text-[10px] text-accent-hover">
                      本对话
                    </span>
                    <button
                      type="button"
                      aria-label={`恢复 ${entry.name} 全局值`}
                      disabled={busyId !== null}
                      onClick={() =>
                        void apply(
                          entry.identifier,
                          removePromptOverride(metadata ?? undefined, entry.identifier),
                          '已恢复全局预设',
                        )
                      }
                      className="grid size-5 shrink-0 place-items-center rounded-full text-fg-muted hover:bg-surface-hover hover:text-fg"
                    >
                      <RotateCcw size={12} aria-hidden="true" />
                    </button>
                  </>
                ) : null}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}
