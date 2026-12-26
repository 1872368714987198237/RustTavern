/** Chat-message range parsing and Tavern-Helper message projection. */

import type { HostChatMessage } from '../model/hostTypes';
import type {
  ChatMessage,
  ChatMessageSwiped,
  ChatRole,
  GetChatMessagesOption,
  JsonObject,
} from './types';

export function messageRole(message: HostChatMessage): ChatRole {
  if (message.is_system) return 'system';
  return message.is_user ? 'user' : 'assistant';
}

export function messageSwipeId(message: HostChatMessage): number {
  const swipes = message.swipes ?? [message.mes];
  const raw = message.swipe_id ?? 0;
  if (!Number.isInteger(raw) || raw < 0 || raw >= swipes.length) return 0;
  return raw;
}

export function messageData(message: HostChatMessage): JsonObject {
  const swipeId = messageSwipeId(message);
  if (Array.isArray(message.variables)) return message.variables[swipeId] ?? {};
  if (message.variables && typeof message.variables === 'object') {
    return message.variables[String(swipeId)] ?? {};
  }
  return message.data ?? {};
}

export function messageExtra(message: HostChatMessage): JsonObject {
  return message.extra ?? {};
}

export function toChatMessage(messageId: number, message: HostChatMessage): ChatMessage {
  const swipes = message.swipes ?? [];
  const swipeText = swipes[messageSwipeId(message)];
  return {
    message_id: messageId,
    name: message.name,
    role: messageRole(message),
    is_hidden: Boolean(message.is_hidden),
    message: message.mes ?? swipeText ?? '',
    data: messageData(message),
    extra: messageExtra(message),
  };
}

export function toChatMessageSwiped(messageId: number, message: HostChatMessage): ChatMessageSwiped {
  const swipes = message.swipes && message.swipes.length > 0 ? message.swipes : [message.mes ?? ''];
  const swipesData = swipes.map((_, index) => {
    if (Array.isArray(message.variables)) return message.variables[index] ?? {};
    if (message.variables && typeof message.variables === 'object') {
      return message.variables[String(index)] ?? {};
    }
    return index === messageSwipeId(message) ? message.data ?? {} : {};
  });
  return {
    message_id: messageId,
    name: message.name,
    role: messageRole(message),
    is_hidden: Boolean(message.is_hidden),
    swipe_id: messageSwipeId(message),
    swipes: swipes.slice(),
    swipes_data: swipesData,
    swipes_info: (message.swipes_info ?? swipes.map(() => ({}))).slice(),
  };
}

function resolveDepth(index: number, lastId: number): number {
  return index < 0 ? lastId + 1 + index : index;
}

/** Parse `10`, `0-5`, `0-`, `-1`, `-3--1`, comma lists and `{{lastMessageId}}` ranges. */
export function parseChatRange(range: string | number, lastId: number): number[] {
  if (lastId < 0) return [];
  const ids = new Set<number>();
  const add = (value: number): void => {
    const resolved = resolveDepth(value, lastId);
    if (resolved >= 0 && resolved <= lastId) ids.add(resolved);
  };
  const parsePart = (raw: string): void => {
    const part = raw
      .trim()
      .replace(/\{\{\s*lastMessageId\s*\}\}/gi, String(lastId))
      .replace(/\{\{\s*lastMessageId\s*\+\s*1\s*\}\}/gi, String(lastId + 1));
    if (part === '' || part === 'all' || part === '*') {
      for (let id = 0; id <= lastId; id += 1) ids.add(id);
      return;
    }
    if (/^-?\d+$/.test(part)) {
      add(Number(part));
      return;
    }
    const match = /^(-?\d*)\s*(?:\.\.|-|~)\s*(-?\d*)$/.exec(part);
    if (!match) throw new SyntaxError(`无法解析消息楼层范围: ${String(range)}`);
    const startRaw = match[1] ?? '';
    const endRaw = match[2] ?? '';
    const start = resolveDepth(startRaw === '' ? 0 : Number(startRaw), lastId);
    const end = resolveDepth(endRaw === '' ? lastId : Number(endRaw), lastId);
    const from = Math.max(0, Math.min(start, end));
    const to = Math.min(lastId, Math.max(start, end));
    for (let id = from; id <= to; id += 1) ids.add(id);
  };
  if (typeof range === 'number') add(range);
  else for (const part of range.split(',')) parsePart(part);
  return [...ids].sort((a, b) => a - b);
}

export function selectChatMessages(
  messages: HostChatMessage[],
  range: string | number,
  options: GetChatMessagesOption = {},
): Array<ChatMessage | ChatMessageSwiped> {
  const { role = 'all', hide_state: hideState = 'all', include_swipes = false } = options;
  const ids = parseChatRange(range, messages.length - 1);
  const result: Array<ChatMessage | ChatMessageSwiped> = [];
  for (const id of ids) {
    const message = messages[id];
    if (!message) continue;
    if (role !== 'all' && messageRole(message) !== role) continue;
    const hidden = Boolean(message.is_hidden);
    if (hideState === 'hidden' && !hidden) continue;
    if (hideState === 'unhidden' && hidden) continue;
    result.push(include_swipes ? toChatMessageSwiped(id, message) : toChatMessage(id, message));
  }
  return result;
}
