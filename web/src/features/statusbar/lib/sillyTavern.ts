/** `SillyTavern` facade backed by the live host snapshot. */

import { getHostState } from '../model/hostContext';
import {
  eventEmit,
  eventEmitAndWait,
  eventMakeFirst,
  eventMakeLast,
  eventOn,
  eventOnce,
  eventRemoveListener,
} from './eventBus';
import { tavern_events } from './eventTables';
import type { JsonObject } from './types';

function buildCharacters(): JsonObject[] {
  const host = getHostState();
  return host.characterIds.map((avatar, index) => {
    const name = host.characterNames[index] ?? avatar;
    const cached = host.characters[name] ?? host.characters[avatar];
    return {
      ...(cached ?? {}),
      name,
      avatar,
      description: typeof cached?.description === 'string' ? cached.description : '',
      first_mes: typeof cached?.first_mes === 'string' ? cached.first_mes : '',
    };
  });
}

function buildRequestHeaders(): Record<string, string> {
  return {
    'Content-Type': 'application/json',
    'X-CSRF-TOKEN': getHostState().settings.csrfToken,
    'x-tt-invoke': '1',
  };
}

function buildContext(): JsonObject {
  const host = getHostState();
  const eventSource = {
    on: eventOn,
    makeLast: eventMakeLast,
    makeFirst: eventMakeFirst,
    removeListener: eventRemoveListener,
    emit: eventEmit,
    emitAndWait: eventEmitAndWait,
    once: eventOnce,
  };
  return {
    chat: host.messages.map((message) => ({ ...message })),
    characters: buildCharacters(),
    groups: [],
    name1: host.userName,
    name2: host.currentCharacter ?? '',
    characterId: host.currentCharacterId ? String(host.characterIds.indexOf(host.currentCharacterId)) : '',
    groupId: '',
    chatId: host.chatFileName ?? '',
    chatMetadata: { ...host.chatMetadata },
    eventSource,
    eventTypes: tavern_events,
    maxContext: host.settings.maxContext,
    extensionSettings: {},
    onlineStatus: 'no_connection',
    getCurrentChatId: () => getHostState().chatFileName ?? '',
    getRequestHeaders: buildRequestHeaders,
    isMobile: () => false,
    substituteParams: async (content: string) => content,
  };
}

export const SillyTavern = {
  getContext(): JsonObject {
    return buildContext();
  },
  getCurrentChatId(): string {
    return getHostState().chatFileName ?? '';
  },
  getRequestHeaders(): Record<string, string> {
    return buildRequestHeaders();
  },
  get chat(): JsonObject[] {
    return getHostState().messages.map((message) => ({ ...message }));
  },
  get characters(): JsonObject[] {
    return buildCharacters();
  },
  get name1(): string {
    return getHostState().userName;
  },
  get name2(): string {
    return getHostState().currentCharacter ?? '';
  },
  get characterId(): string {
    const host = getHostState();
    return host.currentCharacterId ? String(host.characterIds.indexOf(host.currentCharacterId)) : '';
  },
  get groupId(): string {
    return '';
  },
  get chatId(): string {
    return getHostState().chatFileName ?? '';
  },
  get chatMetadata(): JsonObject {
    return { ...getHostState().chatMetadata };
  },
  get maxContext(): number {
    return getHostState().settings.maxContext;
  },
  get extensionSettings(): JsonObject {
    return {};
  },
  eventSource: {
    on: eventOn,
    makeLast: eventMakeLast,
    makeFirst: eventMakeFirst,
    removeListener: eventRemoveListener,
    emit: eventEmit,
    emitAndWait: eventEmitAndWait,
    once: eventOnce,
  },
  eventTypes: tavern_events,
};
