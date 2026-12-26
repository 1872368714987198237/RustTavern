import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { usePrefsStore, useToastStore } from '@/shared/model/uiStore';
import vm from 'node:vm';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  buildPreludeScript,
  buildSrcdoc,
  createChatMessages,
  createScriptIframeName,
  createStatusBarIframeName,
  deleteChatMessages,
  deleteVariable,
  disposeAudioPlayersForTests,
  disposeIframeListeners,
  errorCatched,
  eventClearAll,
  eventClearEvent,
  eventClearListener,
  eventEmit,
  eventEmitAndWait,
  eventMakeFirst,
  eventMakeLast,
  eventOn,
  eventOnButton,
  eventOnForOwner,
  eventOnce,
  eventRemoveListener,
  getAudioList,
  getAllVariables,
  getChatMessages,
  getCurrentAudio,
  getLastMessageId,
  getMessageId,
  getVariables,
  iframe_events,
  insertOrAssignVariables,
  insertVariables,
  installHostGlobals,
  listenerCount,
  playAudio,
  registerVariableSchema,
  replaceAudioList,
  replaceVariables,
  resetEventBusForTests,
  resetHostContext,
  resetIframeStatesForTests,
  resetVariableSchemasForTests,
  rotateChatMessages,
  setAudioSettings,
  setChatMessages,
  syncHostSnapshot,
  tavern_events,
  updateVariablesWith,
  type ChatMessage,
  type ChatMessageSwiped,
  type JsonObject,
} from './index';
import { resetGenerationForTests } from './lib/generationApi';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const BLACKJACK_HTML = path.resolve(HERE, '../../../../tests/fixtures/characters/blackjack-table.html');

function fakeResponse(body: unknown = {}): Response {
  return {
    ok: true,
    status: 200,
    json: async () => body,
    text: async () => JSON.stringify(body),
  } as unknown as Response;
}

function lastFetchCall(): { url: string; method: string; body: JsonObject | null } {
  const calls = fetchMock.mock.calls;
  const last = calls[calls.length - 1];
  const url = typeof last?.[0] === 'string' ? last[0] : '';
  const init = last?.[1];
  const method = init && typeof init === 'object' && 'method' in init && typeof init.method === 'string' ? init.method : 'GET';
  const rawBody = init && typeof init === 'object' && 'body' in init ? init.body : undefined;
  const body = typeof rawBody === 'string' ? (JSON.parse(rawBody) as JsonObject) : null;
  return { url, method, body };
}

const fetchMock = vi.fn(async (_input: unknown, _init?: unknown) => fakeResponse());

class FakeAudio {
  src: string;
  volume = 1;
  muted = false;
  preload = '';
  duration = 0;
  currentTime = 0;
  constructor(src = '') { this.src = src; }
  addEventListener(): void {}
  pause(): void {}
  play(): Promise<void> { return Promise.resolve(); }
}

function setHostChat(): void {
  syncHostSnapshot({
    currentCharacter: '黑杰克',
    currentCharacterId: '黑杰克.png',
    userName: '玩家',
    chatFileName: '2026-01-01@0000-玩家.jsonl',
    messages: [
      { name: '玩家', is_user: true, is_system: false, mes: '开始吧', swipes: ['开始吧'], swipe_id: 0 },
      {
        name: '黑杰克',
        is_user: false,
        is_system: false,
        mes: '发牌',
        swipes: ['发牌', '换一张'],
        swipe_id: 1,
        variables: [{ n: 0 }, { n: 1 }],
        extra: { mood: 'calm' },
      },
    ],
    variables: {
      global: { gold: 3 },
      character: { affection: 1 },
      chat: { hp: 10 },
      preset: { p: 1 },
      messages: { '0': { floor0: true }, '1': { floor1: true } },
      scripts: { 'script-a': { flag: true } },
      extensions: { 'ext-a': { note: 'ok' } },
    },
    characterNames: ['黑杰克', '旁白'],
    characterIds: ['黑杰克.png', '旁白.png'],
    worldbookNames: ['世界'],
    globalWorldbookNames: ['世界'],
    presetNames: ['Default'],
    loadedPreset: 'Default',
    personaNames: ['玩家'],
    personaIds: ['玩家.png'],
    currentPersona: '玩家',
  });
}

beforeEach(() => {
  vi.stubGlobal('fetch', fetchMock);
  vi.stubGlobal('Audio', FakeAudio);
  fetchMock.mockReset();
  fetchMock.mockImplementation(async () => fakeResponse());
  resetEventBusForTests();
  resetHostContext();
  resetGenerationForTests();
  resetIframeStatesForTests();
  resetVariableSchemasForTests();
  disposeAudioPlayersForTests();
  usePrefsStore.setState({ allowStatusBarScripts: true });
  useToastStore.setState({ toasts: [] });
  localStorage.clear();
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('event bus', () => {
  it('exposes the Tavern-Helper event tables', () => {
    expect(iframe_events.GENERATION_REQUESTED).toBe('js_generation_requested');
    expect(iframe_events.MESSAGE_IFRAME_RENDER_STARTED).toBe('message_iframe_render_started');
    expect(tavern_events.MESSAGE_RECEIVED).toBe('message_received');
    expect(tavern_events.CHAT_CHANGED).toBe('chat_id_changed');
    expect(tavern_events.STREAM_TOKEN_RECEIVED).toBe('stream_token_received');
  });

  it('orders listeners and honours once / duplicate / stop semantics', async () => {
    const calls: string[] = [];
    const first = (): void => { calls.push('first'); };
    const normal = (): void => { calls.push('normal'); };
    const last = (): void => { calls.push('last'); };
    const once = (): void => { calls.push('once'); };
    const firstHandle = eventMakeFirst('evt', first);
    const handle = eventOn('evt', normal);
    eventMakeLast('evt', last);
    eventOnce('evt', once);
    eventOn('evt', normal);
    eventMakeFirst('evt', first);
    expect(listenerCount('evt')).toBe(4);

    await eventEmit('evt');
    expect(calls).toEqual(['first', 'normal', 'last', 'once']);
    calls.length = 0;
    await eventEmit('evt');
    expect(calls).toEqual(['first', 'normal', 'last']);

    handle.stop();
    await eventEmit('evt');
    expect(calls).toEqual(['first', 'normal', 'last', 'first', 'last']);
    firstHandle.stop();
    eventRemoveListener('evt', last);
    expect(listenerCount('evt')).toBe(0);
  });

  it('awaits async listeners and runs sync listeners immediately on eventEmitAndWait', async () => {
    const order: string[] = [];
    eventOn('async', async () => {
      await Promise.resolve();
      order.push('async');
    });
    await eventEmit('async');
    expect(order).toEqual(['async']);

    eventOn('sync', () => { order.push('sync'); });
    eventEmitAndWait('sync');
    expect(order).toEqual(['async', 'sync']);
  });

  it('clears per event, per listener and per owner, with eventOnButton alias', async () => {
    const listener = (): void => {};
    eventOnButton('button', listener);
    const byOwner = eventOnForOwner('iframe-1', 'button', () => {});
    eventOn('button', () => {});
    expect(listenerCount('button')).toBe(3);
    eventRemoveListener('button', listener);
    expect(listenerCount('button')).toBe(2);
    eventClearListener(listener);
    expect(listenerCount('button')).toBe(2);
    byOwner.stop();
    expect(listenerCount('button')).toBe(1);
    eventClearEvent('button');
    expect(listenerCount('button')).toBe(0);

    eventOnForOwner('iframe-2', 'x', () => {});
    eventOn('x', () => {});
    disposeIframeListeners('iframe-2');
    expect(listenerCount('x')).toBe(1);
    eventClearAll();
    expect(listenerCount()).toBe(0);
  });
});

describe('live host snapshot and synchronous bridge APIs', () => {
  it('answers chat / message queries synchronously from the snapshot', () => {
    setHostChat();
    expect(getLastMessageId()).toBe(1);
    expect(getMessageId('TH-message--7--0')).toBe(7);
    expect(() => getMessageId('TH-script--x--y')).toThrow();

    const last = getChatMessages(-1);
    expect(last).toHaveLength(1);
    expect(last[0]).toMatchObject({
      message_id: 1,
      name: '黑杰克',
      role: 'assistant',
      message: '发牌',
      data: { n: 1 },
      extra: { mood: 'calm' },
    });

    const swiped = getChatMessages('0-1', { include_swipes: true }) as ChatMessageSwiped[];
    expect(swiped.map((item) => item.message_id)).toEqual([0, 1]);
    expect(swiped[1]?.swipes).toEqual(['发牌', '换一张']);
    expect(swiped[1]?.swipe_id).toBe(1);

    const filtered = getChatMessages('0-{{lastMessageId}}', { role: 'user' });
    expect(filtered.map((item) => item.message_id)).toEqual([0]);
    expect(getChatMessages('5-9')).toEqual([]);
    expect(() => getChatMessages('not-a-range')).toThrow(SyntaxError);
  });

  it('keeps variable scopes, deep insert semantics and merged getAllVariables', async () => {
    setHostChat();
    expect(getVariables()).toEqual({ hp: 10 });
    replaceVariables({ hp: 20, nested: { a: 1 } }, { type: 'chat' });
    expect(getVariables({ type: 'chat' })).toEqual({ hp: 20, nested: { a: 1 } });

    const updated = updateVariablesWith((variables) => ({ ...variables, mp: 4 }), { type: 'chat' });
    expect(updated).toEqual({ hp: 20, nested: { a: 1 }, mp: 4 });
    const asyncUpdated = await updateVariablesWith(async (variables) => ({ ...variables, async: true }), { type: 'chat' });
    expect(asyncUpdated).toEqual({ hp: 20, nested: { a: 1 }, mp: 4, async: true });

    insertOrAssignVariables({ nested: { a: 9, b: 2 } }, { type: 'chat' });
    expect(getVariables()).toEqual({ hp: 20, nested: { a: 9, b: 2 }, mp: 4, async: true });
    insertVariables({ inserted: 1, hp: 999 }, { type: 'chat' });
    const afterInsert = getVariables();
    expect(afterInsert.hp).toBe(20);
    expect(afterInsert.inserted).toBe(1);

    const deleted = deleteVariable('nested.a', { type: 'chat' });
    expect(deleted.delete_occurred).toBe(true);
    expect(deleted.variables.nested).toEqual({ b: 2 });
    expect(deleteVariable('missing.path', { type: 'chat' }).delete_occurred).toBe(false);

    expect(getVariables({ type: 'message', message_id: -1 })).toEqual({ floor1: true });
    expect(getVariables({ type: 'message', message_id: 0 })).toEqual({ floor0: true });
    expect(getVariables({ type: 'character' })).toEqual({ affection: 1 });
    expect(getVariables({ type: 'global' })).toEqual({ gold: 3 });
    expect(getVariables({ type: 'script', script_id: 'script-a' })).toEqual({ flag: true });
    expect(getVariables({ type: 'extension', extension_id: 'ext-a' })).toEqual({ note: 'ok' });
    expect(() => getVariables({ type: 'message', message_id: 9 })).toThrow(RangeError);

    const merged = getAllVariables();
    expect(merged).toMatchObject({ gold: 3, affection: 1, hp: 20, floor0: true, floor1: true });

    registerVariableSchema({ marker: true }, { type: 'chat' });
    expect(lastFetchCall()).toMatchObject({
      url: '/api/v1/variables',
      method: 'PUT',
    });
    expect(lastFetchCall().body).toMatchObject({ scope: 'chat', character: '黑杰克', chat: '2026-01-01@0000-玩家.jsonl' });
  });

  it('writes chat messages through the API and emits refresh events', async () => {
    setHostChat();
    const rendered: number[] = [];
    eventOn(tavern_events.USER_MESSAGE_RENDERED, (id: number) => rendered.push(id));
    eventOn(tavern_events.CHARACTER_MESSAGE_RENDERED, (id: number) => rendered.push(id));

    await setChatMessages([{ message_id: 1, message: '新牌', data: { n: 9 } }]);
    expect(lastFetchCall()).toMatchObject({ url: expect.stringContaining('/chats/%E9%BB%91%E6%9D%B0%E5%85%8B/'), method: 'PATCH' });
    const afterSet = getChatMessages(1)[0] as ChatMessage;
    expect(afterSet.message).toBe('新牌');
    expect(afterSet.data).toEqual({ n: 9 });
    expect(rendered).toEqual([1]);

    await createChatMessages([{ role: 'user', message: '再来一局' }], { insert_before: 1 });
    expect(lastFetchCall().method).toBe('POST');
    expect(getChatMessages('0-2').map((item) => item.message)).toEqual(['开始吧', '再来一局', '新牌']);
    expect(rendered).toEqual([1, 1]);

    await rotateChatMessages(0, 1, 3);
    expect(getChatMessages('0-2').map((item) => item.message)).toEqual(['再来一局', '新牌', '开始吧']);

    await deleteChatMessages([0]);
    expect(getChatMessages('0-1').map((item) => item.message)).toEqual(['新牌', '开始吧']);
    expect(getLastMessageId()).toBe(1);
  });

  it('wraps errors via errorCatched and clears state through helpers', async () => {
    const wrapped = errorCatched((value: number) => {
      if (value < 0) throw new Error('负数');
      return value * 2;
    });
    expect(wrapped(2)).toBe(4);
    expect(wrapped(-1)).toBeUndefined();
    expect(useToastStore.getState().toasts.some((toast) => toast.kind === 'error')).toBe(true);
    expect(createScriptIframeName('脚本', 'id-1')).toBe('TH-script--脚本--id-1');
    expect(createStatusBarIframeName(3, 1)).toBe('TH-message--3--1');
  });
});

describe('audio player', () => {
  it('keeps lists, settings and current audio per channel', () => {
    playAudio('bgm', { url: 'https://example.test/a.mp3', title: 'A' });
    playAudio('bgm', { url: 'https://example.test/a.mp3', title: 'A' });
    expect(getAudioList('bgm')).toEqual([{ title: 'A', url: 'https://example.test/a.mp3' }]);
    replaceAudioList('ambient', [{ url: 'https://example.test/rain.mp3' }]);
    expect(getAudioList('ambient')).toEqual([{ title: 'https://example.test/rain.mp3', url: 'https://example.test/rain.mp3' }]);
    setAudioSettings('bgm', { volume: 0.2, muted: true, mode: 'play_one_and_stop' });
    expect(getCurrentAudio('bgm')).toMatchObject({ src: 'https://example.test/a.mp3', title: 'A', playing: true });
    expect(getAudioList('bgm')).toHaveLength(1);
  });
});

describe('API surface completeness', () => {
  const EXPECTED = [
    'playAudio', 'pauseAudio', 'getAudioList', 'replaceAudioList', 'appendAudioList', 'getAudioSettings',
    'setAudioSettings', 'getCurrentAudio', 'builtin', 'placeholder_prompt_default_order', 'builtin_prompt_default_order',
    'default_preset', 'iframe_events', 'tavern_events',
    'getCharacterNames', 'getCharacterIds', 'getCurrentCharacterName', 'getCurrentCharacterId', 'createCharacter',
    'createOrReplaceCharacter', 'deleteCharacter', 'getCharacter', 'replaceCharacter', 'updateCharacterWith',
    'RawCharacter', 'getCharData', 'getCharAvatarPath', 'getChatHistoryBrief', 'getChatHistoryDetail',
    'getChatMessages', 'setChatMessages', 'createChatMessages', 'deleteChatMessages', 'rotateChatMessages',
    'retrieveDisplayedMessage', 'formatAsDisplayedMessage', 'refreshOneMessage',
    'isAdmin', 'getTavernHelperExtensionId', 'getExtensionType', 'getExtensionInstallationInfo', 'isInstalledExtension',
    'installExtension', 'uninstallExtension', 'reinstallExtension', 'updateExtension',
    'getProxyPresetNames', 'generate', 'generateRaw', 'getModelList', 'stopGenerationById', 'stopAllGeneration',
    'initializeGlobal', 'waitGlobalInitialized',
    'importRawCharacter', 'importRawChat', 'importRawPreset', 'importRawWorldbook', 'importRawTavernRegex',
    'injectPrompts', 'uninjectPrompts',
    'getLorebookSettings', 'setLorebookSettings', 'getLorebooks', 'deleteLorebook', 'createLorebook', 'getCharLorebooks',
    'getCurrentCharPrimaryLorebook', 'setCurrentCharLorebooks', 'getChatLorebook', 'setChatLorebook',
    'getOrCreateChatLorebook', 'getLorebookEntries', 'replaceLorebookEntries', 'updateLorebookEntriesWith',
    'setLorebookEntries', 'createLorebookEntries', 'deleteLorebookEntries',
    'registerMacroLike', 'unregisterMacroLike',
    'getPersonaNames', 'getPersonaIds', 'getCurrentPersonaName', 'getCurrentPersonaId', 'getPersonaAvatarPath',
    'getPersona', 'createPersona', 'createOrReplacePersona', 'deletePersona', 'replacePersona', 'updatePersonaWith',
    'isPresetNormalPrompt', 'isPresetSystemPrompt', 'isPresetPlaceholderPrompt', 'getPresetNames', 'getLoadedPresetName',
    'loadPreset', 'getPreset', 'createPreset', 'createOrReplacePreset', 'deletePreset', 'renamePreset', 'replacePreset',
    'updatePresetWith', 'setPreset',
    'getAllEnabledScriptButtons', 'getScriptTrees', 'replaceScriptTrees', 'updateScriptTreesWith', 'triggerSlash',
    'formatAsTavernRegexedString', 'isCharacterTavernRegexesEnabled', 'getTavernRegexes', 'replaceTavernRegexes',
    'updateTavernRegexesWith', 'substitudeMacros', 'getLastMessageId', 'errorCatched', 'getMessageId',
    'getVariables', 'replaceVariables', 'updateVariablesWith', 'insertOrAssignVariables', 'insertVariables',
    'deleteVariable', 'registerVariableSchema', 'getTavernHelperVersion', 'getTavernVersion',
    'getWorldbookNames', 'getGlobalWorldbookNames', 'rebindGlobalWorldbooks', 'getCharWorldbookNames',
    'rebindCharWorldbooks', 'getChatWorldbookName', 'rebindChatWorldbook', 'getOrCreateChatWorldbook', 'getWorldbook',
    'createWorldbook', 'createOrReplaceWorldbook', 'deleteWorldbook', 'replaceWorldbook', 'updateWorldbookWith',
    'createWorldbookEntries', 'deleteWorldbookEntries',
    'getButtonEvent', 'getScriptButtons', 'replaceScriptButtons', 'updateScriptButtonsWith',
    'appendInexistentScriptButtons', 'getScriptName', 'getScriptInfo', 'replaceScriptInfo', 'getScriptWorldbookName',
    'reloadIframe', 'getIframeName', 'getCurrentMessageId', 'getScriptId', 'getAllVariables',
    'eventOn', 'eventOnButton', 'eventMakeLast', 'eventMakeFirst', 'eventOnce', 'eventEmit', 'eventEmitAndWait',
    'eventRemoveListener', 'eventClearEvent', 'eventClearListener', 'eventClearAll',
  ];

  it('installs every non-MVU Tavern-Helper member and never installs window.Mvu', async () => {
    installHostGlobals(window);
    const helper = window.TavernHelper;
    expect(helper).toBeDefined();
    if (!helper) throw new Error('TavernHelper missing');
    for (const name of EXPECTED) expect(helper[name], `missing ${name}`).toBeDefined();
    expect('Mvu' in helper).toBe(false);
    expect(helper.initializeGlobal).toBeDefined();
    expect('Mvu' in window).toBe(false);
    expect(Reflect.get(window, 'Mvu')).toBeUndefined();
    expect(typeof window._).toBe('object');
    expect(typeof window.YAML).toBe('object');
    expect(typeof window.z).toBe('object');
    expect(typeof window.showdown).toBe('object');
    expect(typeof window.toastr).toBe('object');
    expect(typeof window.EjsTemplate).toBe('object');
    expect(await window.EjsTemplate?.evaltemplate('<%= char %>-<%= n %>', { char: 'A', n: 2 })).toBe('A-2');
    expect(Object.keys(window.SillyTavern?.getContext() ?? {}).length).toBeGreaterThan(2);
    const installExtension = helper.installExtension;
    if (typeof installExtension !== 'function') throw new Error('installExtension missing');
    const install = installExtension as (...args: unknown[]) => Promise<unknown>;
    await expect(install('https://example.test/x', 'local')).rejects.toThrow(/不可用/);
    const initializeGlobal = helper.initializeGlobal;
    if (typeof initializeGlobal !== 'function') throw new Error('initializeGlobal missing');
    const initGlobal = initializeGlobal as (name: string, value: unknown) => void;
    expect(() => initGlobal('Mvu', {})).toThrow(/MVU/);
    window.toastr?.info('提示');
    expect(useToastStore.getState().toasts).toHaveLength(1);
    window.toastr?.clear();
  });

  it('runs injected helpers through the generated prelude script', async () => {
    installHostGlobals(window);
    setHostChat();
    const iframeWindow: Record<string, unknown> = {
      parent: window.parent,
      location: { reload: vi.fn() },
      postMessage: vi.fn(),
      addEventListener: vi.fn(),
      setTimeout: () => 0,
      console,
      document: {},
    };
    expect(typeof iframeWindow.parent).toBe('object');
    const script = buildPreludeScript({ iframeName: 'TH-message--1--0', messageId: 1 });
    expect(script).toContain('__RUSTTAVERN_STATUS_BAR__');
    expect(script).toContain('rusttavern_statusbar_resize');
    expect(script).not.toContain("addEventListener('unload'");
    expect(script).toContain("addEventListener('beforeunload', cleanup)");
    expect(script).toContain("addEventListener('pagehide', cleanup)");
    const srcdoc = buildSrcdoc('<html><head><title>x</title></head><body>hi</body></html>', {
      iframeName: 'TH-message--1--0',
      messageId: 1,
    });
    expect(srcdoc.indexOf('<script>')).toBeLessThan(srcdoc.indexOf('</head>'));
    expect(srcdoc).toContain('hi');
  });
});

describe('黑杰克 acceptance fixture', () => {
  class FakeElement {
    children: FakeElement[] = [];
    ownText = '';
    className = '';
    disabled = false;
    onclick: (() => void) | null = null;
    constructor(readonly tagName: string) {}
    set textContent(value: string) {
      this.ownText = String(value);
      this.children = [];
    }
    get textContent(): string {
      return this.ownText + this.children.map((child) => child.textContent).join('');
    }
    appendChild(child: FakeElement): FakeElement {
      this.children.push(child);
      return child;
    }
  }

  function createFakeDocument(title: string) {
    const elements = new Map<string, FakeElement>();
    for (const id of [
      'chips', 'shoe', 'dealerHand', 'playerHand', 'dealerTotal', 'playerTotal',
      'hit', 'stand', 'next', 'status', 'checkList', 'checkTitle',
    ]) {
      elements.set(id, new FakeElement('div'));
    }
    return {
      title,
      elements,
      documentElement: { scrollHeight: 320, offsetHeight: 320 },
      body: { scrollHeight: 320, offsetHeight: 320, clientHeight: 320 },
      getElementById: (id: string) => elements.get(id) ?? null,
      createElement: (tagName: string) => new FakeElement(tagName),
    };
  }

  it('passes 15 / 15 host self-checks and leaves window.Mvu undefined', async () => {
    installHostGlobals(window);
    setHostChat();
    const host = window as unknown as Record<string, unknown>;
    const gameDocument = createFakeDocument('21 点 · 黑杰克');
    const storage = new Map<string, string>();
    const handlers = new Map<string, Array<() => void>>();
    const posted: unknown[] = [];
    const fakeParent: Record<string, unknown> = {
      document: { title: 'RustTavern' },
      TavernHelper: host.TavernHelper,
      triggerSlash: host.triggerSlash,
      SillyTavern: host.SillyTavern,
      toastr: host.toastr,
      EjsTemplate: host.EjsTemplate,
      YAML: host.YAML,
      z: host.z,
      showdown: host.showdown,
      _: host._,
      __RUSTTAVERN_STATUS_BAR__: host.__RUSTTAVERN_STATUS_BAR__,
      postMessage: (message: unknown) => posted.push(message),
    };
    const iframeWindow: Record<string, unknown> = {
      parent: fakeParent,
      document: gameDocument,
      localStorage: {
        setItem: (key: string, value: string) => storage.set(key, String(value)),
        getItem: (key: string) => storage.get(key) ?? null,
        removeItem: (key: string) => storage.delete(key),
      },
      location: { reload: vi.fn() },
      postMessage: (message: unknown) => posted.push(message),
      addEventListener: (type: string, handler: () => void) => {
        const list = handlers.get(type) ?? [];
        list.push(handler);
        handlers.set(type, list);
      },
      removeEventListener: vi.fn(),
      requestAnimationFrame: (fn: () => void) => {
        fn();
        return 1;
      },
      setTimeout: () => 0,
      clearTimeout: () => {},
      console,
    };
    iframeWindow.window = iframeWindow;
    const context = vm.createContext(iframeWindow);
    const iframeName = 'TH-message--1--0';
    vm.runInContext(buildPreludeScript({ iframeName, messageId: 1 }), context);

    expect(vm.runInContext('typeof eventOn', context)).toBe('function');
    expect(vm.runInContext('getIframeName()', context)).toBe(iframeName);
    expect(vm.runInContext('getCurrentMessageId()', context)).toBe(1);
    expect(vm.runInContext('typeof SillyTavern.getContext', context)).toBe('function');
    expect(vm.runInContext('typeof Mvu', context)).toBe('undefined');
    expect('Mvu' in iframeWindow).toBe(false);

    vm.runInContext(
      "eventOn('__probe_event', function (value) { window.__probeSeen = value; });",
      context,
    );
    await eventEmit('__probe_event', 'ok');
    expect(iframeWindow.__probeSeen).toBe('ok');

    const html = fs.readFileSync(BLACKJACK_HTML, 'utf8');
    const open = html.indexOf('<script>');
    const close = html.indexOf('</script>');
    expect(open).toBeGreaterThan(0);
    expect(close).toBeGreaterThan(open);
    const gameScript = html.slice(open + '<script>'.length, close);
    vm.runInContext(gameScript, context);

    const checkTitle = gameDocument.elements.get('checkTitle');
    const checkList = gameDocument.elements.get('checkList');
    expect(checkTitle?.textContent).toBe('宿主自检 15 / 15');
    const rows = checkList?.children ?? [];
    expect(rows).toHaveLength(15);
    expect(rows.every((row) => row.className === 'ok')).toBe(true);
    const byName = new Map(rows.map((row) => [row.children[0]?.textContent ?? '', row.children[1]?.textContent ?? '']));
    expect(byName.get('同源访问 window.parent.document')).toBe('RustTavern');
    expect(byName.get('localStorage 可写')).toBe('可写');
    expect(byName.get('window.parent.TavernHelper')).toMatch(/^\d+ 项$/);
    expect(byName.get('全局 triggerSlash()')).toBe('可用');
    expect(byName.get('window.parent.triggerSlash')).toBe('可用');
    expect(byName.get('全局 getVariables()')).toBe('可用');
    expect(byName.get('全局 eventOn()')).toBe('可用');
    expect(byName.get('getLastMessageId()')).toBe('楼层 1');
    expect(byName.get('SillyTavern.getContext()')).toMatch(/^\d+ 项$/);
    expect(byName.get('toastr')).toBe('可用');
    expect(byName.get('_ (lodash)')).toBe('可用');
    expect(byName.get('YAML')).toBe('可用');
    expect(byName.get('z (zod)')).toBe('可用');
    expect(byName.get('showdown')).toBe('可用');
    expect(byName.get('EjsTemplate')).toBe('可用');
    expect(iframeWindow.__bj).toBeDefined();
    gameDocument.elements.get('stand')?.onclick?.();
    expect(gameDocument.elements.get('status')?.textContent).toContain('下一局');

    for (const handler of handlers.get('beforeunload') ?? []) handler();
    expect(listenerCount('__probe_event')).toBe(0);
    expect(posted.length).toBeGreaterThan(0);
  });
});
