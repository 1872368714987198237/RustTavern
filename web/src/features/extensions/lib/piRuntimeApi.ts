/** Builds the `pi` API surface bound to one loaded extension generation. */

import { toast } from '@/shared/model/uiStore';
import { rollDiceFormula } from './piDice';
import { PiRuntimeError } from './piErrors';
import type { PiRegistry } from './piRuntimeRegistry';
import type { ExtensionEntry } from './piRuntimeSupport';
import type {
  PiApi,
  PiDiceOptions,
  PiDiceResult,
  PiHookEvent,
  PiHookOutcome,
  PiToastLevel,
} from './piTypes';

const HOOK_EVENTS = new Set<PiHookEvent>([
  'widget_event',
  'after_message',
  'before_prompt',
  'state_changed',
  'tool_result',
]);

export interface PiApiHost {
  dispatchHook(event: PiHookEvent, payload: unknown, callerCtx?: Record<string, unknown>): Promise<PiHookOutcome[]>;
  reportEvent(payload: Record<string, unknown>): Promise<PiHookOutcome[]>;
}

export function createPiApi(
  registry: PiRegistry,
  host: PiApiHost,
  entry: ExtensionEntry,
  generation: number,
): PiApi {
  const assertCurrent = (): void => registry.assertCurrent(entry, generation);
  return {
    registerTool: (definition) => registry.registerTool(entry, generation, definition),
    registerCommand: (definition) => registry.registerCommand(entry, generation, definition),
    on: (event, handler) => {
      assertCurrent();
      if (!HOOK_EVENTS.has(event)) throw new PiRuntimeError(`未知的钩子事件：${String(event)}`);
      if (typeof handler !== 'function') throw new PiRuntimeError('钩子处理器必须是函数');
      const list = entry.hooks.get(event) ?? [];
      list.push(handler);
      entry.hooks.set(event, list);
      return () => {
        const current = entry.hooks.get(event);
        if (!current) return;
        entry.hooks.set(event, current.filter((item) => item !== handler));
      };
    },
    getState: () => ({ ...entry.state }),
    patchState: (patch, reason) => {
      assertCurrent();
      const delta = patch && typeof patch === 'object' && !Array.isArray(patch) ? { ...patch } : {};
      entry.state = { ...entry.state, ...delta };
      const state = { ...entry.state };
      void host.dispatchHook(
        'state_changed',
        { extensionId: entry.id, extensionName: entry.name, patch: delta, reason: reason ?? null, state },
        { extensionId: entry.id },
      );
      registry.emit();
      return state;
    },
    reportEvent: (payload) => {
      assertCurrent();
      const detail = payload && typeof payload === 'object' && !Array.isArray(payload) ? { ...payload } : {};
      return host.reportEvent(detail);
    },
    toast: (message, level: PiToastLevel = 'info') => {
      assertCurrent();
      const notify = toast[level] ?? toast.info;
      notify(String(message ?? ''));
    },
    rollDice: (formula: string, opts?: PiDiceOptions): PiDiceResult => {
      assertCurrent();
      return rollDiceFormula(formula, opts);
    },
  };
}
