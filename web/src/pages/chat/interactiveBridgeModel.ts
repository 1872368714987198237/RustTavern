/** Pure helpers for the page-level interactive bridge (no React, no heavy deps). */

import type { ChatInteractiveState, JsonValue, ReactionMode, ToolResultSubmitRequest } from '@/generated';

export const REACTION_QUIET_PROMPT = '请结合刚刚发生的互动事件自然回应。';
export const AUTO_REACTION_DELAY_MS = 1500;
export const INTERACTIVE_STATE_EVENT = 'rusttavern:state-updated';
export const REACTION_MODE_EVENT = 'rusttavern:reaction-mode';

export const EMPTY_INTERACTIVE_STATE: ChatInteractiveState = {
  state: {},
  version: 0,
  reaction_mode: 'queue',
  history: [],
  widget_events: [],
};

const REACTION_MODES: readonly ReactionMode[] = ['queue', 'auto', 'silent'];

export function isReactionMode(value: unknown): value is ReactionMode {
  return typeof value === 'string' && (REACTION_MODES as readonly string[]).includes(value);
}

export function toJsonValue(value: unknown): JsonValue | null {
  if (value === null || value === undefined) return null;
  if (typeof value === 'number' || typeof value === 'string' || typeof value === 'boolean') {
    return value;
  }
  try {
    const text = JSON.stringify(value);
    return text === undefined ? null : (JSON.parse(text) as JsonValue);
  } catch {
    return null;
  }
}

/** Publishes the interactive state map for statusbar iframes and DOM listeners. */
export function publishInteractiveState(state: Record<string, unknown>): void {
  window.__RUSTTAVERN_STATE__ = state;
  window.dispatchEvent(new CustomEvent(INTERACTIVE_STATE_EVENT, { detail: state }));
  window.dispatchEvent(new CustomEvent('rusttavern:state-change', { detail: state }));
}

export interface ParsedWidgetEvent {
  source: string;
  event: string;
  summary: string;
  statePatch: JsonValue | null;
  reaction: ReactionMode | null;
  acknowledge: ((result: { recorded: boolean }) => void) | null;
}

export function parseWidgetEventDetail(detail: unknown): ParsedWidgetEvent | null {
  if (!detail || typeof detail !== 'object' || Array.isArray(detail)) return null;
  const record = detail as Record<string, unknown>;
  const source = typeof record.source === 'string' ? record.source.trim() : '';
  const eventName = typeof record.event === 'string' ? record.event.trim() : '';
  if (!source || !eventName) return null;
  const rawPatch = record.statePatch !== undefined ? record.statePatch : record.state_patch;
  const reaction = isReactionMode(record.reaction) ? record.reaction : null;
  const ackFn =
    typeof record.acknowledge === 'function'
      ? record.acknowledge
      : typeof record.ack === 'function'
        ? record.ack
        : null;
  const acknowledge = ackFn
    ? (result: { recorded: boolean }) => {
        (ackFn as (ack?: { recorded: boolean }) => void)(result);
      }
    : null;
  return {
    source,
    event: eventName,
    summary: typeof record.summary === 'string' ? record.summary : '',
    statePatch: toJsonValue(rawPatch),
    reaction,
    acknowledge,
  };
}

export function parseReactionModeDetail(detail: unknown): ReactionMode | null {
  if (isReactionMode(detail)) return detail;
  if (!detail || typeof detail !== 'object' || Array.isArray(detail)) return null;
  const mode = (detail as Record<string, unknown>).mode;
  return isReactionMode(mode) ? mode : null;
}

export function parseCustomCommand(raw: string): { name: string; args: string } | null {
  const trimmed = raw.trim();
  if (!trimmed.startsWith('/')) return null;
  const body = trimmed.slice(1).trim();
  const match = /^(\S+)(?:\s+([\s\S]*))?$/.exec(body);
  if (!match?.[1]) return null;
  return { name: match[1], args: (match[2] ?? '').trim() };
}

export function commandFeedback(
  result: unknown,
): { kind: 'info' | 'success' | 'error'; message: string } | null {
  if (typeof result === 'string') {
    const message = result.trim();
    return message ? { kind: 'info', message } : null;
  }
  if (!result || typeof result !== 'object' || Array.isArray(result)) return null;
  const record = result as Record<string, unknown>;
  const message =
    typeof record.message === 'string'
      ? record.message.trim()
      : typeof record.error === 'string'
        ? record.error.trim()
        : '';
  if (!message) return null;
  return { kind: record.ok === false || record.error ? 'error' : 'success', message };
}

export function delegatedToolOutcome(
  result: unknown,
): Pick<ToolResultSubmitRequest, 'ok' | 'content' | 'data'> {
  const data = toJsonValue(result);
  const content =
    typeof result === 'string' ? result : data === null ? '' : JSON.stringify(data);
  return { ok: true, content, data };
}
