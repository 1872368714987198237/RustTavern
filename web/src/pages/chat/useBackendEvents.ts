import { useEffect } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { buildUrl, subscribeEvents } from '@/shared/api';
import { interactiveKeys, isRecord, useChatStore } from '@/features/chat';
import { eventEmitAndWait } from '@/features/statusbar/lib/eventBus';
import { tavern_events } from '@/features/statusbar/lib/eventTables';
import { publishInteractiveState } from './interactiveBridgeModel';

function parsePayload(data: string): Record<string, unknown> | null {
  try {
    const parsed: unknown = JSON.parse(data);
    return parsed !== null && typeof parsed === 'object' && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

/**
 * Subscribes to `GET /api/v1/events` (SSE) and forwards backend generation
 * events to the statusbar Tavern-Helper event bus, plus interactive state
 * invalidation so state stays live across tabs and clients.
 */
export function useBackendEvents(): void {
  const queryClient = useQueryClient();
  useEffect(() => {
    const dispose = subscribeEvents(buildUrl('/events'), (message) => {
      const payload = parsePayload(message.data);
      if (!payload) return;
      if (message.event === 'chat_state_updated' || message.event === 'widget_event_recorded') {
        const character = typeof payload.character === 'string' ? payload.character : '';
        const chat = typeof payload.chat === 'string' ? payload.chat : '';
        if (!character || !chat) return;
        const active = useChatStore.getState();
        if (
          message.event === 'chat_state_updated' &&
          isRecord(payload.state) &&
          active.activeCharacter === character &&
          active.activeChatFile === chat
        ) {
          publishInteractiveState(payload.state);
        }
        void queryClient.invalidateQueries({ queryKey: interactiveKeys.state(character, chat) });
        return;
      }
      if (message.event === tavern_events.GENERATION_STARTED) {
        const operation = typeof payload.operation === 'string' ? payload.operation : 'normal';
        eventEmitAndWait(tavern_events.GENERATION_STARTED, operation, payload, false);
      } else if (message.event === tavern_events.MESSAGE_UPDATED) {
        eventEmitAndWait(tavern_events.MESSAGE_UPDATED, payload.message_index ?? payload, payload);
      } else if (message.event === 'generation_done') {
        const operation = typeof payload.operation === 'string' ? payload.operation : 'normal';
        eventEmitAndWait(tavern_events.GENERATION_ENDED, operation, payload, false);
        eventEmitAndWait('generation_done', payload);
      }
    });
    return dispose;
  }, [queryClient]);
}
