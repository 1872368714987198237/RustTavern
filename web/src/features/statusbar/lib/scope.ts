/** Shared chat-scope helpers for the statusbar bridge modules. */

import type { ChatScopeQuery } from '../apiTypes';
import { getHostState } from '../model/hostContext';
import { eventEmitAndWait } from './eventBus';
import { tavern_events } from './eventTables';
import type { SetChatMessagesOption } from './types';

export function scopeQuery(): ChatScopeQuery {
  const host = getHostState();
  return {
    character: host.currentCharacter ?? undefined,
    user_name: host.userName,
    preset: host.loadedPreset || undefined,
    chat: host.chatFileName ?? undefined,
  };
}

export function requireChatTarget(): { character: string; file: string } {
  const host = getHostState();
  if (!host.currentCharacter || !host.chatFileName) {
    throw new Error('当前没有打开的聊天，无法修改聊天消息');
  }
  return { character: host.currentCharacter, file: host.chatFileName };
}

export function resolveMessageId(messageId: number): number {
  const length = getHostState().messages.length;
  const resolved = messageId < 0 ? length + messageId : messageId;
  if (!Number.isInteger(resolved) || resolved < 0 || resolved >= length) {
    throw new RangeError(`消息楼层 ${messageId} 超出范围 [-${length}, ${length - 1}]`);
  }
  return resolved;
}

export function emitRefresh(refresh: NonNullable<SetChatMessagesOption['refresh']>, ids: number[]): void {
  if (refresh === 'all') {
    eventEmitAndWait(tavern_events.CHAT_CHANGED, getHostState().chatFileName ?? '');
    return;
  }
  if (refresh !== 'affected') return;
  const messages = getHostState().messages;
  for (const id of ids) {
    const message = messages[id];
    if (!message) continue;
    const isUserMessage = message.is_user && !message.is_system;
    eventEmitAndWait(
      isUserMessage ? tavern_events.USER_MESSAGE_RENDERED : tavern_events.CHARACTER_MESSAGE_RENDERED,
      id,
      'normal',
    );
  }
}
