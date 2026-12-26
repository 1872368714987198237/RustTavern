/**
 * Pure transforms from generation-stream tool frames and persisted
 * `extra.tool_runs` payloads into the `ToolRunView` shape rendered by cards.
 */

import { isRecord, BUILTIN_TOOL_NAMES, type ToolRunView } from './interactiveTypes';
import type { GenerationFrame } from './streamFrames';

export type ToolCallRequestFrame = Extract<GenerationFrame, { type: 'tool_call_request' }>;
export type ToolResultFrame = Extract<GenerationFrame, { type: 'tool_result' }>;

export function pendingToolRun(frame: ToolCallRequestFrame): ToolRunView {
  return {
    call_id: frame.call_id,
    name: frame.name,
    arguments: frame.arguments,
    ok: true,
    content: '',
    data: null,
    card_kind: null,
    pending: true,
    delegated: frame.delegated,
  };
}

export function applyToolResultFrame(
  runs: readonly ToolRunView[],
  frame: ToolResultFrame,
): ToolRunView[] {
  let found = false;
  const next = runs.map((run) => {
    if (run.call_id !== frame.call_id) return run;
    found = true;
    return {
      ...run,
      name: frame.name || run.name,
      ok: frame.ok,
      content: frame.content,
      data: frame.data ?? null,
      card_kind: frame.card_kind ?? null,
      pending: false,
    };
  });
  if (found) return next;
  return [
    ...next,
    {
      call_id: frame.call_id,
      name: frame.name,
      arguments: '',
      ok: frame.ok,
      content: frame.content,
      data: frame.data ?? null,
      card_kind: frame.card_kind ?? null,
      pending: false,
      delegated: !(BUILTIN_TOOL_NAMES as readonly string[]).includes(frame.name),
    },
  ];
}

/** Parses `ChatMessage.extra.tool_runs` defensively; malformed entries are skipped. */
export function parsePersistedToolRuns(raw: unknown): ToolRunView[] {
  if (!Array.isArray(raw)) return [];
  const runs: ToolRunView[] = [];
  for (const item of raw) {
    if (!isRecord(item)) continue;
    const name = typeof item.name === 'string' ? item.name : '';
    if (!name) continue;
    runs.push({
      call_id: typeof item.call_id === 'string' ? item.call_id : '',
      name,
      arguments: typeof item.arguments === 'string' ? item.arguments : '',
      ok: typeof item.ok === 'boolean' ? item.ok : true,
      content: typeof item.content === 'string' ? item.content : '',
      data: item.data ?? null,
      card_kind: typeof item.card_kind === 'string' ? item.card_kind : null,
      pending: false,
      delegated: !(BUILTIN_TOOL_NAMES as readonly string[]).includes(name),
    });
  }
  return runs;
}
