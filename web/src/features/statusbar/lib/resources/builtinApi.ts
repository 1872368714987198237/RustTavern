/** `builtin` compatibility object of Tavern-Helper. */

import showdown from 'showdown';
import { getChatApi } from '../../api';
import { getHostState, useHostContextStore } from '../../model/hostContext';
import type { HostChatMessage } from '../../model/hostTypes';
import { createChatMessages } from '../chatMessagesApi';
import { eventEmitAndWait } from '../eventBus';
import { isGenerating, triggerSlash } from '../generationApi';
import { notifyError } from '../notify';

function copyTextFallback(text: string): void {
  if (typeof document === 'undefined') return;
  const area = document.createElement('textarea');
  area.value = text;
  area.style.position = 'fixed';
  area.style.opacity = '0';
  document.body.appendChild(area);
  area.select();
  try {
    document.execCommand('copy');
  } finally {
    area.remove();
  }
}

function parseRegexFromString(regex: string): RegExp | null {
  if (typeof regex !== 'string' || regex.trim() === '') return null;
  const literal = /^\/([\s\S]*)\/([dgimsuvy]*)$/.exec(regex);
  try {
    return literal ? new RegExp(literal[1] ?? '', literal[2] ?? '') : new RegExp(regex);
  } catch {
    return null;
  }
}

function uuidv4(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') return crypto.randomUUID();
  const bytes = new Uint8Array(16);
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i += 1) bytes[i] = Math.floor(Math.random() * 256);
  }
  bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x40;
  bytes[8] = ((bytes[8] ?? 0) & 0x3f) | 0x80;
  const hex = [...bytes].map((byte) => byte.toString(16).padStart(2, '0'));
  return `${hex.slice(0, 4).join('')}-${hex.slice(4, 6).join('')}-${hex.slice(6, 8).join('')}-${hex.slice(8, 10).join('')}-${hex.slice(10).join('')}`;
}

function addOneMessage(
  mes: Record<string, unknown>,
  options: { type?: string; insertAfter?: number; scroll?: boolean; insertBefore?: number; forceId?: number; showSwipes?: boolean } = {},
): void {
  const isSystem = Boolean(mes.is_system);
  const isUser = Boolean(mes.is_user);
  const role = isSystem ? 'system' : isUser ? 'user' : 'assistant';
  const message = typeof mes.mes === 'string' ? mes.mes : typeof mes.content === 'string' ? mes.content : '';
  const name = typeof mes.name === 'string' ? mes.name : undefined;
  const insertBefore = options.insertBefore ?? (options.insertAfter !== undefined ? options.insertAfter + 1 : undefined);
  void createChatMessages(
    [{ role, name, message, is_hidden: Boolean(mes.is_hidden), extra: mes.extra as Record<string, unknown> | undefined }],
    { ...(insertBefore !== undefined ? { insert_before: insertBefore } : {}), refresh: 'affected' },
  ).catch((error: unknown) => notifyError('添加消息失败', error));
}

function getPromptCollection(): Record<string, unknown> {
  const host = getHostState();
  const preset = host.presets[host.loadedPreset];
  const prompts = preset?.prompts ?? [];
  return {
    collection: prompts.map((prompt) => ({
      identifier: prompt.id,
      name: prompt.name,
      enabled: prompt.enabled,
      injection_position: prompt.position?.type === 'in_chat' ? 1 : 0,
      injection_depth: prompt.position?.type === 'in_chat' ? prompt.position.depth : 0,
      injection_order: prompt.position?.type === 'in_chat' ? prompt.position.order : 0,
      role: prompt.role,
      content: prompt.content ?? '',
      system_prompt: prompt.id === 'main',
      extra: prompt.extra,
    })),
  };
}

function dtoToHostMessage(message: Record<string, unknown>): HostChatMessage {
  const extra = message.extra && typeof message.extra === 'object' ? (message.extra as Record<string, unknown>) : {};
  const swipes = Array.isArray(extra.swipes) ? extra.swipes.filter((item): item is string => typeof item === 'string') : undefined;
  const swipeId = typeof extra.swipe_id === 'number' ? extra.swipe_id : undefined;
  const variables = message.variables;
  return {
    name: typeof message.name === 'string' ? message.name : '',
    is_user: Boolean(message.is_user),
    is_system: Boolean(message.is_system),
    mes: typeof message.mes === 'string' ? message.mes : '',
    extra,
    ...(swipes ? { swipes } : {}),
    ...(swipeId !== undefined ? { swipe_id: swipeId } : {}),
    ...(Array.isArray(variables) || (variables && typeof variables === 'object') ? { variables: variables as HostChatMessage['variables'] } : {}),
    is_hidden: Boolean(message.is_hidden),
  };
}

async function reloadChatWithoutEvents(): Promise<void> {
  const host = getHostState();
  if (!host.currentCharacter || !host.chatFileName) throw new Error('当前没有打开的聊天');
  const chat = await getChatApi(host.currentCharacter, host.chatFileName);
  const messages = chat.messages.map((item) => dtoToHostMessage(item as unknown as Record<string, unknown>));
  useHostContextStore.getState().setMessages(messages);
  useHostContextStore.getState().setChatFile(host.chatFileName, chat.chat_metadata ?? {});
}

function reloadEditor(file: string, loadIfNotSelected = false): void {
  eventEmitAndWait('tavern_helper_reload_editor', file, loadIfNotSelected);
}

function reloadEditorDebounced(file: string, loadIfNotSelected = false): void {
  setTimeout(() => reloadEditor(file, loadIfNotSelected), 100);
}

function renderPromptManager(afterTryGenerate = false): void {
  eventEmitAndWait('tavern_helper_render_prompt_manager', afterTryGenerate);
}

function renderPromptManagerDebounced(afterTryGenerate = false): void {
  setTimeout(() => renderPromptManager(afterTryGenerate), 100);
}

const markdownConverter = new showdown.Converter();

export const builtin = {
  addOneMessage,
  copyText: (text: string): void => {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(text).catch(() => copyTextFallback(text));
    } else {
      copyTextFallback(text);
    }
  },
  duringGenerating: (): boolean => isGenerating(),
  getImageTokenCost: (_data_url: string, _quality: 'low' | 'auto' | 'high'): Promise<number> =>
    Promise.reject(new Error('builtin.getImageTokenCost 尚未支持：图片 token 计数由后端提供')),
  getVideoTokenCost: (_data_url: string): Promise<number> =>
    Promise.reject(new Error('builtin.getVideoTokenCost 尚未支持：视频 token 计数由后端提供')),
  parseRegexFromString,
  promptManager: {
    messages: [] as unknown[],
    getPromptCollection,
  },
  reloadAndRenderChatWithoutEvents: reloadChatWithoutEvents,
  reloadChatWithoutEvents,
  reloadEditor,
  reloadEditorDebounced,
  renderMarkdown: (text: string): string => markdownConverter.makeHtml(text),
  renderPromptManager,
  renderPromptManagerDebounced,
  saveSettings: async (): Promise<void> => {
    await triggerSlash('/save-settings');
  },
  uuidv4,
};
