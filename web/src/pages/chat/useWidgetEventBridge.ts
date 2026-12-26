import { useCallback, useEffect, useRef, useState, type RefObject } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import type { ChatInteractiveState } from '@/generated';
import {
  consumeWidgetEvents,
  errorMessage,
  interactiveKeys,
  patchInteractiveState,
  recordWidgetEvent,
  useChatStore,
  type ChatStreamControls,
  type ReactionMode,
} from '@/features/chat';
import {
  PI_WIDGET_EVENT,
  isInternalWidgetEvent,
  piRuntime,
} from '@/features/extensions';
import { toast } from '@/shared/model/uiStore';
import {
  AUTO_REACTION_DELAY_MS,
  REACTION_MODE_EVENT,
  REACTION_QUIET_PROMPT,
  parseReactionModeDetail,
  parseWidgetEventDetail,
  publishInteractiveState,
} from './interactiveBridgeModel';

export interface UseWidgetEventBridgeOptions {
  character: string | null;
  chat: string | null;
  streamControlsRef: RefObject<ChatStreamControls | null>;
  applyState: (next: ChatInteractiveState) => void;
}

export interface WidgetEventBridge {
  reactionBusy: boolean;
  triggerReaction: () => Promise<void>;
  clearEvents: () => Promise<void>;
  changeReactionMode: (mode: ReactionMode) => Promise<void>;
}

/** Widget events, reaction mode and auto/queue reaction generation scheduling. */
export function useWidgetEventBridge({
  character,
  chat,
  streamControlsRef,
  applyState,
}: UseWidgetEventBridgeOptions): WidgetEventBridge {
  const queryClient = useQueryClient();
  const [reactionBusy, setReactionBusy] = useState(false);
  const activeLocatorRef = useRef({ character, chat });
  activeLocatorRef.current = { character, chat };
  const autoTimerRef = useRef<number | null>(null);

  const startReaction = useCallback(async (): Promise<boolean> => {
    if (!character || !chat || useChatStore.getState().streaming) return false;
    const controls = streamControlsRef.current;
    if (!controls) return false;
    const result = await controls.start({
      operation: 'normal',
      quietPrompt: REACTION_QUIET_PROMPT,
    });
    if (!result) return false;
    void queryClient.invalidateQueries({ queryKey: interactiveKeys.state(character, chat) });
    return true;
  }, [character, chat, queryClient, streamControlsRef]);
  const startReactionRef = useRef(startReaction);
  startReactionRef.current = startReaction;

  const scheduleAutoReaction = useCallback(() => {
    if (!character || !chat || useChatStore.getState().streaming) return;
    window.clearTimeout(autoTimerRef.current ?? undefined);
    const locator = { character, chat };
    autoTimerRef.current = window.setTimeout(() => {
      autoTimerRef.current = null;
      const current = activeLocatorRef.current;
      if (current.character !== locator.character || current.chat !== locator.chat) return;
      if (useChatStore.getState().streaming) return;
      void startReactionRef.current();
    }, AUTO_REACTION_DELAY_MS);
  }, [character, chat]);

  useEffect(
    () => () => {
      window.clearTimeout(autoTimerRef.current ?? undefined);
      autoTimerRef.current = null;
    },
    [character, chat],
  );

  const triggerReaction = useCallback(async () => {
    if (reactionBusy) return;
    setReactionBusy(true);
    try {
      await startReaction();
    } finally {
      setReactionBusy(false);
    }
  }, [reactionBusy, startReaction]);

  const clearEvents = useCallback(async () => {
    if (!character || !chat) return;
    try {
      const response = await consumeWidgetEvents({ character, chat });
      const consumed = new Set(response.consumed.map((item) => item.id));
      queryClient.setQueryData<ChatInteractiveState>(
        interactiveKeys.state(character, chat),
        (previous) =>
          previous
            ? {
                ...previous,
                widget_events: previous.widget_events.map((item) =>
                  consumed.has(item.id) ? { ...item, consumed: true } : item,
                ),
              }
            : previous,
      );
    } catch (error) {
      toast.error('清空互动事件失败', { description: errorMessage(error) });
    }
  }, [character, chat, queryClient]);

  const changeReactionMode = useCallback(
    async (mode: ReactionMode) => {
      if (!character || !chat) return;
      try {
        const next = await patchInteractiveState({ character, chat, reaction_mode: mode });
        applyState(next);
      } catch (error) {
        toast.error('切换回应模式失败', { description: errorMessage(error) });
      }
    },
    [applyState, character, chat],
  );

  useEffect(() => {
    if (!character || !chat) return;
    const handleWidgetEvent = (event: Event) => {
      const parsed = parseWidgetEventDetail((event as CustomEvent<unknown>).detail);
      if (!parsed) return;
      const { acknowledge, source, event: eventName, summary, statePatch, reaction } = parsed;
      if (!isInternalWidgetEvent(event)) {
        void piRuntime.dispatchHook('widget_event', {
          source,
          event: eventName,
          summary,
          ...(statePatch !== null ? { statePatch } : {}),
          ...(reaction ? { reaction } : {}),
        });
      }
      void recordWidgetEvent({
        character,
        chat,
        source,
        event: eventName,
        summary,
        ...(statePatch !== null ? { state_patch: statePatch } : {}),
        ...(reaction ? { reaction } : {}),
      })
        .then((response) => {
          acknowledge?.({ recorded: true });
          queryClient.setQueryData(interactiveKeys.state(character, chat), response.state);
          publishInteractiveState(response.state.state);
          if (response.effective_reaction === 'auto') scheduleAutoReaction();
        })
        .catch((error: unknown) => {
          acknowledge?.({ recorded: false });
          toast.error('记录互动事件失败', { description: errorMessage(error) });
        });
    };
    const handleReactionMode = (event: Event) => {
      const mode = parseReactionModeDetail((event as CustomEvent<unknown>).detail);
      if (mode) void changeReactionMode(mode);
    };
    piRuntime.detachDomBridge();
    window.addEventListener(PI_WIDGET_EVENT, handleWidgetEvent);
    window.addEventListener(REACTION_MODE_EVENT, handleReactionMode);
    return () => {
      window.removeEventListener(PI_WIDGET_EVENT, handleWidgetEvent);
      window.removeEventListener(REACTION_MODE_EVENT, handleReactionMode);
      piRuntime.attachDomBridge(window);
    };
  }, [changeReactionMode, character, chat, queryClient, scheduleAutoReaction]);

  return { reactionBusy, triggerReaction, clearEvents, changeReactionMode };
}
