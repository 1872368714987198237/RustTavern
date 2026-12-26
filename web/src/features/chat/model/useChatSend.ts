/**
 * Composer send path: slash commands (`POST /api/v1/slash/execute`) and normal
 * generation starts. Extracted from `useChatActions` to keep files small.
 */
import { useCallback } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import type { ChatAttachment } from '@/generated';
import { toast } from '@/shared/model/uiStore';
import { errorMessage, executeSlash } from '../api';
import { applySlashEffects } from '../lib/slashEffects';
import type { StartGenerationInput } from './generationStreamTypes';
import { chatKeys } from './useChatQueries';

export interface UseChatSendOptions {
  character: string | null;
  fileName: string | null;
  userName?: string | null;
  preset?: string | null;
  onCustomSlashCommand?: (raw: string) => Promise<boolean>;
  startGeneration: (input: StartGenerationInput) => Promise<unknown>;
}

export function useChatSend(options: UseChatSendOptions) {
  const { character, fileName, userName, preset, onCustomSlashCommand, startGeneration } = options;
  const queryClient = useQueryClient();

  return useCallback(
    async (text: string, attachments: readonly ChatAttachment[] = []) => {
      const trimmed = text.trim();
      if ((!trimmed && attachments.length === 0) || !character) return;
      if (trimmed.startsWith('/')) {
        if (attachments.length > 0) {
          toast.warning('斜杠命令不支持附件', { description: '请先移除附件再执行命令。' });
          return;
        }
        if (onCustomSlashCommand) {
          try {
            if (await onCustomSlashCommand(trimmed)) return;
          } catch (error) {
            toast.error('命令执行失败', { description: errorMessage(error) });
            return;
          }
        }
        try {
          const response = await executeSlash({
            character,
            ...(fileName ? { chat: fileName } : {}),
            ...(userName ? { user_name: userName } : {}),
            ...(preset ? { preset } : {}),
            command: trimmed,
            source: 'chat_input',
          });
          const { result, chat: updatedChat } = response;
          if (updatedChat && fileName) {
            queryClient.setQueryData(chatKeys.detail(character, fileName), updatedChat);
          }
          applySlashEffects(result.effects ?? []);
          if (result.is_error) {
            toast.error('命令执行失败', {
              description: result.error_message ?? '未知错误',
            });
          } else if (result.is_aborted) {
            toast.info('命令已中止', { description: result.abort_reason ?? undefined });
          }
          const detailKey = fileName
            ? chatKeys.detail(character, fileName)
            : ([...chatKeys.details(), character] as const);
          await Promise.all([
            queryClient.invalidateQueries({ queryKey: detailKey }),
            queryClient.invalidateQueries({ queryKey: chatKeys.lists() }),
            queryClient.invalidateQueries({ queryKey: ['chat', 'prompt'] }),
          ]);
        } catch (error) {
          toast.error('命令执行失败', { description: errorMessage(error) });
        }
        return;
      }
      if (!fileName) {
        toast.warning('尚未选择对话', { description: '请先新建或选择一个对话。' });
        return;
      }
      await startGeneration({
        operation: 'normal',
        ...(trimmed ? { text: trimmed } : {}),
        ...(attachments.length > 0 ? { attachments: [...attachments] } : {}),
      });
    },
    [character, fileName, userName, preset, onCustomSlashCommand, queryClient, startGeneration],
  );
}
