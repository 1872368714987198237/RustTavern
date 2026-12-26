/** Per-iframe state (buttons, script info, identity) and `iframe/*.d.ts` functions. */

import { getAllVariablesForIframe } from './variablesApi';
import { scriptButtonEventName } from './resources/scriptApi';
import type { ScriptButton } from './types';

export interface IframeMeta {
  messageId?: number | null;
  scriptId?: string | null;
}

interface IframeState {
  iframeName: string;
  messageId: number | null;
  scriptId: string | null;
  buttons: ScriptButton[];
  info: string;
  name: string;
  worldbookName: string | null;
}

const states = new Map<string, IframeState>();

function createState(owner: string, meta: IframeMeta = {}): IframeState {
  return {
    iframeName: owner,
    messageId: meta.messageId ?? null,
    scriptId: meta.scriptId ?? null,
    buttons: [],
    info: '',
    name: meta.scriptId ? `script-${meta.scriptId}` : owner,
    worldbookName: null,
  };
}

export function registerIframeState(owner: string, meta: IframeMeta = {}): IframeState {
  const existing = states.get(owner);
  if (existing) return existing;
  const state = createState(owner, meta);
  states.set(owner, state);
  return state;
}

export function disposeIframeState(owner: string): void {
  states.delete(owner);
}

export function iframeState(owner: string): IframeState {
  return states.get(owner) ?? registerIframeState(owner);
}

export function resetIframeStatesForTests(): void {
  states.clear();
}

/* ── iframe-bound helpers ──────────────────────────────────────────────── */

export function getScriptButtonsFor(owner: string): ScriptButton[] {
  return iframeState(owner).buttons.map((button) => ({ ...button }));
}

export function replaceScriptButtonsFor(owner: string, buttons: ScriptButton[]): void {
  if (!Array.isArray(buttons)) throw new TypeError('replaceScriptButtons: buttons 必须是数组');
  iframeState(owner).buttons = buttons.map((button) => ({ name: String(button.name), visible: Boolean(button.visible) }));
}

export function updateScriptButtonsWithFor(
  owner: string,
  updater: (buttons: ScriptButton[]) => ScriptButton[] | Promise<ScriptButton[]>,
): ScriptButton[] | Promise<ScriptButton[]> {
  const current = getScriptButtonsFor(owner);
  const result = updater(current);
  if (result instanceof Promise) {
    return result.then((next) => {
      replaceScriptButtonsFor(owner, next);
      return getScriptButtonsFor(owner);
    });
  }
  replaceScriptButtonsFor(owner, result);
  return getScriptButtonsFor(owner);
}

export function appendInexistentScriptButtonsFor(owner: string, buttons: ScriptButton[]): void {
  const state = iframeState(owner);
  for (const button of buttons) {
    if (!state.buttons.some((existing) => existing.name === button.name)) {
      state.buttons.push({ name: String(button.name), visible: Boolean(button.visible) });
    }
  }
}

export function getScriptInfoFor(owner: string): string {
  return iframeState(owner).info;
}

export function replaceScriptInfoFor(owner: string, info: string): void {
  iframeState(owner).info = String(info);
}

export function getScriptNameFor(owner: string): string {
  return iframeState(owner).name;
}

export function getScriptWorldbookNameFor(owner: string): string | null {
  return iframeState(owner).worldbookName;
}

export function getButtonEventFor(owner: string, buttonName: string): string {
  const scriptId = iframeState(owner).scriptId ?? owner;
  return scriptButtonEventName(scriptId, buttonName);
}

/* ── Host-window versions (iframe helpers are re-bound by the prelude) ─── */

const HOST_OWNER = '__host__';

function iframeOnly(name: string): never {
  throw new Error(`${name} 只能在状态栏 iframe 内使用`);
}

export function getIframeName(): string {
  return iframeOnly('getIframeName');
}

export function getCurrentMessageId(): number {
  return iframeOnly('getCurrentMessageId');
}

export function getScriptId(): string {
  return iframeOnly('getScriptId');
}

export function reloadIframe(): void {
  iframeOnly('reloadIframe');
}

export function getAllVariables(): Record<string, unknown> {
  return getAllVariablesForIframe(null);
}

export function getButtonEvent(button_name: string): string {
  return getButtonEventFor(HOST_OWNER, button_name);
}

export function getScriptButtons(): ScriptButton[] {
  return getScriptButtonsFor(HOST_OWNER);
}

export function replaceScriptButtons(buttons: ScriptButton[]): void {
  replaceScriptButtonsFor(HOST_OWNER, buttons);
}

export function updateScriptButtonsWith(
  updater: (buttons: ScriptButton[]) => ScriptButton[],
): ScriptButton[];
export function updateScriptButtonsWith(
  updater: (buttons: ScriptButton[]) => Promise<ScriptButton[]>,
): Promise<ScriptButton[]>;
export function updateScriptButtonsWith(
  updater: (buttons: ScriptButton[]) => ScriptButton[] | Promise<ScriptButton[]>,
): ScriptButton[] | Promise<ScriptButton[]> {
  return updateScriptButtonsWithFor(HOST_OWNER, updater);
}

export function appendInexistentScriptButtons(buttons: ScriptButton[]): void {
  appendInexistentScriptButtonsFor(HOST_OWNER, buttons);
}

export function getScriptName(): string {
  return getScriptNameFor(HOST_OWNER);
}

export function getScriptInfo(): string {
  return getScriptInfoFor(HOST_OWNER);
}

export function replaceScriptInfo(info: string): void {
  replaceScriptInfoFor(HOST_OWNER, info);
}

export function getScriptWorldbookName(): string | null {
  return getScriptWorldbookNameFor(HOST_OWNER);
}
