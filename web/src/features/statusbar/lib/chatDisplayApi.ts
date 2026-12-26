/**
 * Macro, regex, display-message and error-wrapping bridge functions.
 * Rendering and regex stay in the Rust backend (`/api/v1/render`,
 * `/api/v1/regex/apply`, `/api/v1/macros/expand`), so these helpers return
 * promises even where Tavern-Helper's client-side originals were synchronous.
 */

import { applyRegex, expandMacros, renderMessage } from '../api';
import { getHostState, useHostContextStore } from '../model/hostContext';
import { findMessageElement, retrieveDisplayedMessageElement, type JQueryLike } from './domBridge';
import { emitRefresh, resolveMessageId, scopeQuery } from './scope';
import { notifyError } from './notify';
import { applyRegisteredMacroLikes } from './resources/miscApi';
import type {
  FormatAsDisplayedMessageOption,
  FormatAsTavernRegexedStringOption,
  RegexSource,
} from './types';

export function errorCatched<T extends unknown[], U>(fn: (...args: T) => U): (...args: T) => U {
  return (...args: T): U => {
    try {
      const result = fn(...args);
      if (result instanceof Promise) {
        return result.catch((error: unknown) => {
          notifyError('脚本出错', error);
          return undefined as U;
        }) as U;
      }
      return result;
    } catch (error) {
      notifyError('脚本出错', error);
      return undefined as U;
    }
  };
}

export async function substitudeMacros(text: string): Promise<string> {
  if (typeof text !== 'string') throw new TypeError('substitudeMacros: text 必须是字符串');
  const response = await expandMacros({ ...scopeQuery(), text });
  return applyRegisteredMacroLikes(response.text);
}

export async function formatAsTavernRegexedString(
  text: string,
  source: RegexSource,
  destination: 'display' | 'prompt',
  options: FormatAsTavernRegexedStringOption = {},
): Promise<string> {
  const scope = scopeQuery();
  const response = await applyRegex({
    ...scope,
    character: options.character_name ?? scope.character,
    text,
    placement: source,
    target: destination,
    ...(options.depth !== undefined ? { depth: options.depth } : {}),
  });
  return response.text;
}

function resolveDisplayedMessageId(messageId: FormatAsDisplayedMessageOption['message_id']): number {
  const messages = getHostState().messages;
  if (messages.length === 0) throw new Error('当前聊天没有消息');
  if (typeof messageId === 'number') return resolveMessageId(messageId);
  if (messageId === 'last_user') {
    for (let id = messages.length - 1; id >= 0; id -= 1) {
      const message = messages[id];
      if (message && message.is_user && !message.is_system) return id;
    }
    return messages.length - 1;
  }
  if (messageId === 'last_char') {
    for (let id = messages.length - 1; id >= 0; id -= 1) {
      const message = messages[id];
      if (message && !message.is_user && !message.is_system) return id;
    }
    return messages.length - 1;
  }
  return messages.length - 1;
}

async function renderMessageHtml(text: string, messageId: number): Promise<string> {
  const host = getHostState();
  const message = host.messages[messageId];
  const isSystem = Boolean(message?.is_system);
  const placement = !isSystem && message?.is_user ? 'user_input' : 'ai_output';
  const response = await renderMessage({
    ...scopeQuery(),
    text,
    placement,
    author_name: message?.name ?? host.currentCharacter ?? undefined,
    is_first: messageId === 0,
    is_system: isSystem,
    ...(isSystem ? {} : { depth: host.messages.length - 1 - messageId }),
  });
  useHostContextStore.getState().setDisplayedHtml(messageId, response.html);
  return response.html;
}

export async function formatAsDisplayedMessage(
  text: string,
  options: FormatAsDisplayedMessageOption = {},
): Promise<string> {
  const id = resolveDisplayedMessageId(options.message_id ?? 'last');
  return renderMessageHtml(text, id);
}

export function retrieveDisplayedMessage(message_id: number): JQueryLike<HTMLElement> {
  return retrieveDisplayedMessageElement(message_id);
}

export async function refreshOneMessage(message_id: number, $mes?: JQueryLike<HTMLElement>): Promise<void> {
  const id = resolveMessageId(message_id);
  const message = getHostState().messages[id];
  if (!message) throw new RangeError(`找不到消息楼层 ${id}`);
  const html = await renderMessageHtml(message.mes, id);
  const target = $mes?.get(0) ?? findMessageElement(id);
  if (target) target.innerHTML = html;
  emitRefresh('affected', [id]);
}
