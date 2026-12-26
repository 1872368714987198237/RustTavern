/**
 * Chat message CRUD bridge functions of Tavern-Helper. Reads are synchronous
 * from the live host snapshot; writes go through
 * `/api/v1/chats/{character}/{file}/messages*`.
 */

import {
  createChatMessagesApi,
  deleteChatMessagesApi,
  patchChatMessagesApi,
  rotateChatMessagesApi,
} from '../api';
import { getHostState, useHostContextStore } from '../model/hostContext';
import type { HostChatMessage } from '../model/hostTypes';
import { messageSwipeId, selectChatMessages } from './chatRange';
import { eventEmitAndWait } from './eventBus';
import { tavern_events } from './eventTables';
import { emitRefresh, requireChatTarget, resolveMessageId } from './scope';
import type {
  ChatMessage,
  ChatMessageCreating,
  ChatMessageSwiped,
  CreateChatMessagesOption,
  GetChatMessagesOption,
  JsonObject,
  SetChatMessagesOption,
} from './types';

export function getChatMessages(
  range: string | number,
  options?: GetChatMessagesOption & { include_swipes?: false },
): ChatMessage[];
export function getChatMessages(
  range: string | number,
  options: GetChatMessagesOption & { include_swipes: true },
): ChatMessageSwiped[];
export function getChatMessages(
  range: string | number,
  options?: GetChatMessagesOption,
): (ChatMessage | ChatMessageSwiped)[];
export function getChatMessages(
  range: string | number,
  options: GetChatMessagesOption = {},
): (ChatMessage | ChatMessageSwiped)[] {
  return selectChatMessages(getHostState().messages, range, options);
}

export async function setChatMessages(
  chat_messages: Array<{ message_id: number } & (Partial<ChatMessage> | Partial<ChatMessageSwiped>)>,
  { refresh = 'affected' }: SetChatMessagesOption = {},
): Promise<void> {
  const { character, file } = requireChatTarget();
  const messages = getHostState().messages.slice();
  const ids: number[] = [];
  const updates: JsonObject[] = [];
  for (const raw of chat_messages) {
    const id = resolveMessageId(raw.message_id);
    const current = messages[id];
    if (!current) throw new RangeError(`找不到消息楼层 ${id}`);
    const patch = raw as Partial<ChatMessage> & Partial<ChatMessageSwiped>;
    const next: HostChatMessage = { ...current };
    if (patch.name !== undefined) next.name = patch.name;
    if (patch.is_hidden !== undefined) next.is_hidden = patch.is_hidden;
    if (patch.extra !== undefined) next.extra = { ...(current.extra ?? {}), ...patch.extra };
    if (patch.role !== undefined) {
      next.is_system = patch.role === 'system';
      next.is_user = patch.role === 'user';
    }
    if (patch.swipes !== undefined) next.swipes = patch.swipes.slice();
    if (patch.swipes_info !== undefined) next.swipes_info = patch.swipes_info.slice();
    if (patch.swipe_id !== undefined) next.swipe_id = patch.swipe_id;
    if (patch.swipes_data !== undefined) {
      const swipes = next.swipes ?? current.swipes ?? [next.mes];
      const existing = Array.isArray(next.variables) ? next.variables.slice() : [];
      patch.swipes_data.forEach((data, index) => {
        existing[index] = data;
      });
      next.variables = swipes.map((_, index) => existing[index] ?? {});
    }
    if (patch.message !== undefined) {
      next.mes = patch.message;
      if (next.swipes && next.swipes.length > 0) {
        const clone = next.swipes.slice();
        clone[messageSwipeId(next)] = patch.message;
        next.swipes = clone;
      }
    }
    if (patch.data !== undefined) {
      const swipeId = messageSwipeId(next);
      const variables = Array.isArray(next.variables) ? next.variables.slice() : [];
      variables[swipeId] = patch.data;
      next.variables = variables;
    }
    if (next.swipes && next.swipes.length > 0) {
      const swipeId = messageSwipeId(next);
      next.swipe_id = swipeId;
      if (patch.message === undefined && (patch.swipes !== undefined || patch.swipe_id !== undefined)) {
        next.mes = next.swipes[swipeId] ?? next.mes;
      }
    }
    messages[id] = next;
    ids.push(id);
    updates.push({ message_id: id, ...patch });
  }
  await patchChatMessagesApi(character, file, updates);
  useHostContextStore.getState().setMessages(messages);
  emitRefresh(refresh, ids);
}

function resolveInsertIndex(index: number, length: number): number {
  const resolved = index < 0 ? length + index + 1 : index;
  if (!Number.isInteger(resolved) || resolved < 0 || resolved > length) {
    throw new RangeError(`插入位置 ${index} 超出范围`);
  }
  return resolved;
}

function toHostMessage(item: ChatMessageCreating, userName: string, characterName: string | null): HostChatMessage {
  const defaultName = item.role === 'user' ? userName : item.role === 'system' ? 'System' : characterName ?? 'Assistant';
  return {
    name: item.name ?? defaultName,
    is_user: item.role === 'user',
    is_system: item.role === 'system',
    is_hidden: item.is_hidden ?? false,
    mes: item.message,
    swipes: [item.message],
    swipe_id: 0,
    variables: item.data ? [item.data] : undefined,
    extra: item.extra ?? {},
  };
}

export async function createChatMessages(
  chat_messages: ChatMessageCreating[],
  { insert_before: insertBefore, insert_at: insertAt, refresh = 'affected' }: CreateChatMessagesOption = {},
): Promise<void> {
  const { character, file } = requireChatTarget();
  const host = getHostState();
  const messages = host.messages.slice();
  const targetRaw = insertBefore ?? insertAt ?? 'end';
  const insertIndex = targetRaw === 'end' ? messages.length : resolveInsertIndex(targetRaw, messages.length);
  const created = chat_messages.map((item) => toHostMessage(item, host.userName, host.currentCharacter));
  messages.splice(insertIndex, 0, ...created);
  const payload = chat_messages.map((item) => ({ ...item }));
  await createChatMessagesApi(character, file, payload, targetRaw);
  useHostContextStore.getState().setMessages(messages);
  emitRefresh(refresh, created.map((_, offset) => insertIndex + offset));
}

export async function deleteChatMessages(
  message_ids: number[],
  { refresh = 'affected' }: SetChatMessagesOption = {},
): Promise<void> {
  const { character, file } = requireChatTarget();
  const ids = [...new Set(message_ids.map(resolveMessageId))].sort((a, b) => a - b);
  const remaining = getHostState().messages.filter((_, index) => !ids.includes(index));
  await deleteChatMessagesApi(character, file, ids);
  useHostContextStore.getState().setMessages(remaining);
  for (const id of ids) eventEmitAndWait(tavern_events.MESSAGE_DELETED, id);
  emitRefresh(refresh, ids);
}

export async function rotateChatMessages(
  begin: number,
  middle: number,
  end: number,
  { refresh = 'affected' }: SetChatMessagesOption = {},
): Promise<void> {
  const { character, file } = requireChatTarget();
  const messages = getHostState().messages;
  if (![begin, middle, end].every(Number.isInteger) || begin < 0 || middle < begin || end < middle || end > messages.length) {
    throw new RangeError(`rotateChatMessages 范围非法: [${begin}, ${middle}) [${middle}, ${end})`);
  }
  const next = [
    ...messages.slice(middle, end),
    ...messages.slice(begin, middle),
    ...messages.slice(0, begin),
    ...messages.slice(end),
  ];
  await rotateChatMessagesApi(character, file, begin, middle, end);
  useHostContextStore.getState().setMessages(next);
  const ids = Array.from({ length: end - begin }, (_, offset) => begin + offset);
  emitRefresh(refresh, ids);
}

export function getLastMessageId(): number {
  return getHostState().messages.length - 1;
}

export function getMessageId(iframe_name: string): number {
  const match = /^TH-message--(\d+)--\d+$/.exec(iframe_name);
  if (!match) throw new Error(`iframe 标识名称不是楼层消息 iframe: ${iframe_name}`);
  return Number(match[1]);
}
