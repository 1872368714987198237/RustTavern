/**
 * Installs the Tavern-Helper host globals on `window`:
 * `TavernHelper`, `triggerSlash`, `SillyTavern`, `toastr`, `_`, `YAML`,
 * `z`, `showdown`, `EjsTemplate`, and the internal iframe bridge.
 * Explicitly never installs `window.Mvu`.
 */

import * as lodash from 'lodash-es';
import showdown from 'showdown';
import * as YAML from 'yaml';
import { z } from 'zod';
import type { EventOnReturn, JsonObject, ScriptButton } from './types';
import { EjsTemplate } from './ejsTemplate';
import {
  disposeIframeListeners,
  eventClearEventForOwner,
  eventClearListenerForOwner,
  eventOnForOwner,
  eventRemoveListenerForOwner,
} from './eventBus';
import {
  appendInexistentScriptButtonsFor,
  disposeIframeState,
  getButtonEventFor,
  getScriptButtonsFor,
  getScriptInfoFor,
  getScriptNameFor,
  getScriptWorldbookNameFor,
  registerIframeState,
  replaceScriptButtonsFor,
  replaceScriptInfoFor,
  updateScriptButtonsWithFor,
  type IframeMeta,
} from './iframeApi';
import { SillyTavern } from './sillyTavern';
import { createTavernHelperObject } from './tavernHelperObject';
import { toastr } from './toastr';
import { getAllVariablesForIframe } from './variablesApi';
import { createRustTavernGlobal } from './rustTavernGlobal';

export type StatusBarEventListener = (...args: never[]) => unknown;

/** Internal same-origin bridge consumed by the iframe prelude. */
export interface StatusBarBridge {
  readonly version: string;
  eventOn(owner: string, eventType: string, listener: StatusBarEventListener, placement?: 'on' | 'once' | 'first' | 'last'): EventOnReturn;
  eventRemoveListener(owner: string, eventType: string, listener: StatusBarEventListener): void;
  eventClearEvent(owner: string, eventType: string): void;
  eventClearListener(owner: string, listener: StatusBarEventListener): void;
  eventClearAll(owner: string): void;
  disposeIframe(owner: string): void;
  registerIframe(owner: string, meta: IframeMeta): void;
  getAllVariables(messageId?: number | null): JsonObject;
  getScriptButtons(owner: string): ScriptButton[];
  replaceScriptButtons(owner: string, buttons: ScriptButton[]): void;
  updateScriptButtonsWith(
    owner: string,
    updater: (buttons: ScriptButton[]) => ScriptButton[] | Promise<ScriptButton[]>,
  ): ScriptButton[] | Promise<ScriptButton[]>;
  appendInexistentScriptButtons(owner: string, buttons: ScriptButton[]): void;
  getButtonEvent(owner: string, buttonName: string): string;
  getScriptName(owner: string): string;
  getScriptInfo(owner: string): string;
  replaceScriptInfo(owner: string, info: string): void;
  getScriptWorldbookName(owner: string): string | null;
}

export const STATUS_BAR_BRIDGE_KEY = '__RUSTTAVERN_STATUS_BAR__';

export function createStatusBarBridge(): StatusBarBridge {
  return {
    version: '1.0.0',
    eventOn: (owner, eventType, listener, placement = 'on') =>
      eventOnForOwner(owner, eventType, listener, placement),
    eventRemoveListener: (owner, eventType, listener) => eventRemoveListenerForOwner(owner, eventType, listener),
    eventClearEvent: (owner, eventType) => eventClearEventForOwner(owner, eventType),
    eventClearListener: (owner, listener) => eventClearListenerForOwner(owner, listener),
    eventClearAll: (owner) => disposeIframeListeners(owner),
    disposeIframe: (owner) => {
      disposeIframeListeners(owner);
      disposeIframeState(owner);
    },
    registerIframe: (owner, meta) => {
      registerIframeState(owner, meta);
    },
    getAllVariables: (messageId) => getAllVariablesForIframe(messageId ?? null),
    getScriptButtons: (owner) => getScriptButtonsFor(owner),
    replaceScriptButtons: (owner, buttons) => replaceScriptButtonsFor(owner, buttons),
    updateScriptButtonsWith: (owner, updater) => updateScriptButtonsWithFor(owner, updater),
    appendInexistentScriptButtons: (owner, buttons) => appendInexistentScriptButtonsFor(owner, buttons),
    getButtonEvent: (owner, buttonName) => getButtonEventFor(owner, buttonName),
    getScriptName: (owner) => getScriptNameFor(owner),
    getScriptInfo: (owner) => getScriptInfoFor(owner),
    replaceScriptInfo: (owner, info) => replaceScriptInfoFor(owner, info),
    getScriptWorldbookName: (owner) => getScriptWorldbookNameFor(owner),
  };
}

function defineGlobal(target: Window, name: string, value: unknown): void {
  Object.defineProperty(target, name, {
    value,
    writable: true,
    configurable: true,
    enumerable: true,
  });
}

/** Names copied verbatim from the host window into every statusbar iframe. */
export const COPIED_HOST_GLOBALS = ['EjsTemplate', 'TavernHelper', 'YAML', 'showdown', 'toastr', 'z', '_'] as const;

export function installHostGlobals(target: Window = window): void {
  const helper = createTavernHelperObject();
  const bridge = createStatusBarBridge();
  defineGlobal(target, 'TavernHelper', helper);
  defineGlobal(target, 'triggerSlash', helper.triggerSlash);
  defineGlobal(target, 'SillyTavern', SillyTavern);
  defineGlobal(target, 'toastr', toastr);
  defineGlobal(target, '_', lodash);
  defineGlobal(target, 'YAML', YAML);
  defineGlobal(target, 'z', z);
  defineGlobal(target, 'showdown', showdown);
  defineGlobal(target, 'EjsTemplate', EjsTemplate);
  defineGlobal(target, 'RustTavern', createRustTavernGlobal(target));
  defineGlobal(target, STATUS_BAR_BRIDGE_KEY, bridge);
  // MVU is intentionally unsupported: never define window.Mvu.
}

