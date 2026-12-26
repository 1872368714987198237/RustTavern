/**
 * Wave B interactive kernel endpoints: dice, built-in tools, versioned chat
 * state, widget events and delegated tool results.
 * Every HTTP call goes through `@/shared/api`; wire types come from `@/generated`.
 */

import { get, patch, pathSegment, post } from '@/shared/api';
import type {
  ChatInteractiveState,
  DiceRollRequest,
  DiceRollResponse,
  InteractiveStatePatchRequest,
  InteractiveStateRollbackRequest,
  ToolResultSubmitRequest,
  ToolResultSubmitResponse,
  ToolsListResponse,
  WidgetEventRecordRequest,
  WidgetEventRecordResponse,
  WidgetEventsConsumeRequest,
  WidgetEventsConsumeResponse,
  WidgetEventsQuery,
  WidgetEventsResponse,
} from '@/generated';

export const interactiveKeys = {
  all: ['interactive'] as const,
  state: (character: string | null | undefined, chat: string | null | undefined) =>
    [...interactiveKeys.all, 'state', character ?? null, chat ?? null] as const,
  tools: () => [...interactiveKeys.all, 'tools'] as const,
};

export function rollDice(body: DiceRollRequest): Promise<DiceRollResponse> {
  return post<DiceRollResponse>('/dice/roll', body);
}

export function listBuiltinTools(): Promise<ToolsListResponse> {
  return get<ToolsListResponse>('/tools');
}

export function getInteractiveState(
  character: string,
  chat: string,
  signal?: AbortSignal,
): Promise<ChatInteractiveState> {
  return get<ChatInteractiveState>('/interactive/state', {
    query: { character, chat },
    signal,
  });
}

export function patchInteractiveState(
  body: InteractiveStatePatchRequest,
): Promise<ChatInteractiveState> {
  return patch<ChatInteractiveState>('/interactive/state', body);
}

export function rollbackInteractiveState(
  body: InteractiveStateRollbackRequest,
): Promise<ChatInteractiveState> {
  return post<ChatInteractiveState>('/interactive/state/rollback', body);
}

export function listWidgetEvents(
  query: WidgetEventsQuery,
  signal?: AbortSignal,
): Promise<WidgetEventsResponse> {
  return get<WidgetEventsResponse>('/interactive/events', { query: { ...query }, signal });
}

export function recordWidgetEvent(
  body: WidgetEventRecordRequest,
): Promise<WidgetEventRecordResponse> {
  return post<WidgetEventRecordResponse>('/interactive/events', body);
}

export function consumeWidgetEvents(
  body: WidgetEventsConsumeRequest,
): Promise<WidgetEventsConsumeResponse> {
  return post<WidgetEventsConsumeResponse>('/interactive/events/consume', body);
}

export function submitToolResult(
  generationId: string,
  body: ToolResultSubmitRequest,
): Promise<ToolResultSubmitResponse> {
  return post<ToolResultSubmitResponse>(
    `/generation/${pathSegment(generationId)}/tool-result`,
    body,
  );
}
