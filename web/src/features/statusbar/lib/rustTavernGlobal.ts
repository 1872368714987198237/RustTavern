/**
 * `window.RustTavern`: reactive widget bridge between host and status-bar iframes.
 * Events are dispatched as typed CustomEvents on the host window (`window.parent`
 * as seen from an iframe), with optional acknowledgement via `detail.acknowledge`.
 */

export type RustTavernReactionMode = 'queue' | 'auto' | 'silent';

export const RUSTTAVERN_WIDGET_EVENT = 'rusttavern:widget-event';
export const RUSTTAVERN_REACTION_MODE_EVENT = 'rusttavern:reaction-mode';
export const RUSTTAVERN_STATE_EVENT = 'rusttavern:state-change';

export interface RustTavernWidgetEventPayload {
  source: string;
  event: string;
  summary: string;
  statePatch?: Record<string, unknown>;
  reaction?: RustTavernReactionMode;
  [key: string]: unknown;
}

export interface RustTavernWidgetEventAck {
  recorded: boolean;
  [key: string]: unknown;
}

export interface RustTavernWidgetEventDetail extends RustTavernWidgetEventPayload {
  id: string;
  timestamp: number;
  acknowledge(result?: RustTavernWidgetEventAck): void;
}

export interface RustTavernReactionModeDetail {
  mode: RustTavernReactionMode;
}

export type RustTavernStateListener = (state: Record<string, unknown>) => void;

export interface RustTavernGlobal {
  reportEvent(payload: RustTavernWidgetEventPayload): Promise<RustTavernWidgetEventAck | null>;
  getState(): Record<string, unknown>;
  setReactionMode(mode: RustTavernReactionMode): void;
  onStateChange(listener: RustTavernStateListener): () => void;
}

type WindowWithState = Window & { __RUSTTAVERN_STATE__?: unknown };

export function isRustTavernReactionMode(value: unknown): value is RustTavernReactionMode {
  return value === 'queue' || value === 'auto' || value === 'silent';
}

function assertWidgetPayload(payload: unknown): asserts payload is RustTavernWidgetEventPayload {
  if (payload === null || typeof payload !== 'object' || Array.isArray(payload)) {
    throw new TypeError('reportEvent 需要事件对象');
  }
  const record = payload as Record<string, unknown>;
  if (typeof record.source !== 'string' || record.source.trim() === '') {
    throw new TypeError('reportEvent.source 必须是非空字符串');
  }
  if (typeof record.event !== 'string' || record.event.trim() === '') {
    throw new TypeError('reportEvent.event 必须是非空字符串');
  }
  if (typeof record.summary !== 'string') throw new TypeError('reportEvent.summary 必须是字符串');
  if (record.reaction !== undefined && !isRustTavernReactionMode(record.reaction)) {
    throw new TypeError(`无效的回应模式：${String(record.reaction)}`);
  }
  const patch = record.statePatch;
  if (patch !== undefined && (patch === null || typeof patch !== 'object' || Array.isArray(patch))) {
    throw new TypeError('reportEvent.statePatch 必须是对象');
  }
}

function dispatchTypedEvent<T>(target: Window, type: string, detail: T): void {
  const ctor = (target as Window & { CustomEvent?: typeof CustomEvent }).CustomEvent ??
    (typeof CustomEvent === 'function' ? CustomEvent : null);
  if (!ctor || typeof target.dispatchEvent !== 'function') return;
  try {
    target.dispatchEvent(new ctor(type, { detail, cancelable: true }));
  } catch {
    /* Event dispatch is best-effort on exotic window shims. */
  }
}

function readInteractiveState(target: Window): Record<string, unknown> {
  try {
    const parent = target.parent as WindowWithState | null;
    const source =
      parent && parent !== target && parent.__RUSTTAVERN_STATE__ !== undefined ? parent : target;
    const state = (source as WindowWithState).__RUSTTAVERN_STATE__;
    return state !== null && typeof state === 'object' && !Array.isArray(state)
      ? (state as Record<string, unknown>)
      : {};
  } catch {
    return {};
  }
}

export function createRustTavernGlobal(target: Window = window): RustTavernGlobal {
  let sequence = 0;
  return {
    reportEvent(payload) {
      assertWidgetPayload(payload);
      const { promise, resolve } = Promise.withResolvers<RustTavernWidgetEventAck | null>();
      let settled = false;
      const finish = (ack: RustTavernWidgetEventAck | null): void => {
        if (settled) return;
        settled = true;
        resolve(ack);
      };
      const detail: RustTavernWidgetEventDetail = {
        ...payload,
        id: `rt-widget-${Date.now().toString(36)}-${++sequence}`,
        timestamp: Date.now(),
        acknowledge(result) {
          finish(result ?? { recorded: true });
        },
      };
      dispatchTypedEvent(target, RUSTTAVERN_WIDGET_EVENT, detail);
      // No host listener acknowledged synchronously: resolve gracefully.
      Promise.resolve().then(() => finish(null));
      return promise;
    },
    getState: () => readInteractiveState(target),
    setReactionMode(mode) {
      if (!isRustTavernReactionMode(mode)) {
        throw new TypeError(`无效的互动回应模式：${String(mode)}`);
      }
      dispatchTypedEvent<RustTavernReactionModeDetail>(target, RUSTTAVERN_REACTION_MODE_EVENT, {
        mode,
      });
    },
    onStateChange(listener) {
      if (typeof listener !== 'function') throw new TypeError('onStateChange 需要函数回调');
      if (typeof target.addEventListener !== 'function') return () => {};
      const handler = (event: Event): void => {
        const detail = (event as CustomEvent<unknown>).detail;
        const state =
          detail !== null && typeof detail === 'object' && !Array.isArray(detail)
            ? (detail as Record<string, unknown>)
            : readInteractiveState(target);
        listener(state);
      };
      target.addEventListener(RUSTTAVERN_STATE_EVENT, handler);
      return () => {
        target.removeEventListener(RUSTTAVERN_STATE_EVENT, handler);
      };
    },
  };
}

/** Updates the cached interactive state snapshot and notifies subscribers. */
export function publishRustTavernState(
  state: Record<string, unknown>,
  target: Window = window,
): void {
  if (state === null || typeof state !== 'object' || Array.isArray(state)) {
    throw new TypeError('publishRustTavernState 需要状态对象');
  }
  try {
    (target as WindowWithState).__RUSTTAVERN_STATE__ = state;
  } catch {
    /* Ignore read-only window shims. */
  }
  dispatchTypedEvent(target, RUSTTAVERN_STATE_EVENT, state);
}

/** Test helper: clears cached state and host listeners for one window. */
export function resetRustTavernForTests(target: Window = window): void {
  try {
    delete (target as WindowWithState).__RUSTTAVERN_STATE__;
  } catch {
    /* Ignore non-configurable shims. */
  }
}
