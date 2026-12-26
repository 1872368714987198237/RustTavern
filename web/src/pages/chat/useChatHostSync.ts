import { useCallback, useEffect } from 'react';
import type { Chat, ChatMessage } from '@/entities/chat';
import { useChatStore, type ChatHostContext } from '@/features/chat';
import { getVariablesFromApi } from '@/features/statusbar/api';
import { useHostContextStore } from '@/features/statusbar/model/hostContext';
import type { HostChatMessage } from '@/features/statusbar/model/hostTypes';
import { usePrefsStore } from '@/shared/model/uiStore';
import { useChatShellSettings } from './useChatShellSettings';

type JsonRecord = Record<string, unknown>;

function asRecord(value: unknown): JsonRecord {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
    ? (value as JsonRecord)
    : {};
}

function isRecord(value: unknown): value is JsonRecord {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function toHostMessage(message: ChatMessage): HostChatMessage {
  const host: HostChatMessage = {
    name: message.name,
    is_user: message.is_user,
    is_system: message.is_system,
    mes: message.mes,
    ...(message.send_date ? { send_date: message.send_date } : {}),
    extra: asRecord(message.extra),
  };
  if (typeof message.swipe_id === 'number') host.swipe_id = message.swipe_id;
  if (Array.isArray(message.swipes)) {
    host.swipes = message.swipes.filter((item): item is string => typeof item === 'string');
  }
  if (Array.isArray(message.swipe_info)) {
    host.swipes_info = message.swipe_info.filter(isRecord);
  }
  const variables = message['variables'];
  if (Array.isArray(variables) || isRecord(variables)) {
    host.variables = variables as HostChatMessage['variables'];
  }
  return host;
}

function applyChatToHost(
  character: string | null,
  chatFileName: string | null,
  chat: Chat | null,
  messages: readonly ChatMessage[],
): void {
  const host = useHostContextStore.getState();
  host.setCharacter(character, null);
  if (!character || !chatFileName) {
    host.setChatFile(null, {});
    host.setMessages([]);
    return;
  }
  if (chat) host.setUserName(chat.user_name || host.userName);
  host.setChatFile(chatFileName, asRecord(chat?.chat_metadata));
  host.setMessages(messages.map(toHostMessage));
}

/**
 * Keeps the statusbar hostContext snapshot in sync with the active chat:
 * character, chat file, messages, variables and settings.
 */
export function useChatHostSync(): { onContextChange: (context: ChatHostContext) => void } {
  const shell = useChatShellSettings();
  const allowScripts = usePrefsStore((state) => state.allowStatusBarScripts);
  const character = useChatStore((state) => state.activeCharacter);
  const chatFileName = useChatStore((state) => state.activeChatFile);
  const activeChat = useChatStore((state) => state.activeChat);

  useEffect(() => {
    const host = useHostContextStore.getState();
    if (shell.userName) host.setUserName(shell.userName);
    host.setSettings({
      allowStatusBarScripts: allowScripts,
      ...(shell.maxContext !== null ? { maxContext: shell.maxContext } : {}),
    });
  }, [shell.userName, shell.maxContext, allowScripts]);

  useEffect(() => {
    applyChatToHost(character, chatFileName, activeChat, activeChat?.messages ?? []);
  }, [character, chatFileName, activeChat]);

  useEffect(() => {
    if (!character || !chatFileName) return;
    let cancelled = false;
    getVariablesFromApi({ character, chat: chatFileName })
      .then((response) => {
        if (cancelled) return;
        const host = useHostContextStore.getState();
        host.setVariableScope('chat', asRecord(response.local));
        host.setVariableScope('global', asRecord(response.global));
      })
      .catch(() => {
        // A brand-new chat may have no variables document yet; the host snapshot keeps `{}`.
      });
    return () => {
      cancelled = true;
    };
  }, [character, chatFileName, activeChat]);

  const onContextChange = useCallback((context: ChatHostContext) => {
    applyChatToHost(
      context.character,
      context.chatFileName,
      useChatStore.getState().activeChat,
      context.messages,
    );
  }, []);

  return { onContextChange };
}
