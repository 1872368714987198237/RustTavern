import { createElement, useCallback, useEffect, useMemo, type ReactNode, type RefObject } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import type { ChatInteractiveState, ToolResultSubmitRequest } from '@/generated';
import {
  errorMessage,
  getInteractiveState,
  interactiveKeys,
  submitToolResult,
  useChatStore,
  WidgetEventQueueBar,
  type ChatStreamControls,
  type InteractiveStateView,
  type ReactionMode,
} from '@/features/chat';
import {
  piRuntime,
  useExtensionsStore,
  usePiRuntimeSnapshot,
} from '@/features/extensions';
import { toast } from '@/shared/model/uiStore';
import {
  EMPTY_INTERACTIVE_STATE,
  commandFeedback,
  delegatedToolOutcome,
  parseCustomCommand,
  publishInteractiveState,
} from './interactiveBridgeModel';
import { useInteractivePanel } from './useInteractivePanel';
import { useWidgetEventBridge } from './useWidgetEventBridge';

export interface UseInteractiveBridgeOptions {
  character: string | null;
  chat: string | null;
  streamControlsRef: RefObject<ChatStreamControls | null>;
}

export interface InteractiveBridge {
  eventQueueBar: ReactNode;
  interactiveTrigger: ReactNode;
  interactivePanel: ReactNode;
  delegatedTools: unknown[];
  onDelegatedToolCall: (
    generationId: string,
    callId: string,
    name: string,
    args: string,
  ) => Promise<void>;
  onCustomSlashCommand: (raw: string) => Promise<boolean>;
}

/**
 * Connects the chat page to the Wave B reactive loop: extension runtime sync,
 * versioned interactive state, widget events, dice/state panel and delegated tools.
 */
export function useInteractiveBridge({
  character,
  chat,
  streamControlsRef,
}: UseInteractiveBridgeOptions): InteractiveBridge {
  const queryClient = useQueryClient();
  const runtime = usePiRuntimeSnapshot();
  const streaming = useChatStore((slice) => slice.streaming !== null);

  useEffect(() => {
    void useExtensionsStore.getState().refresh();
  }, []);

  const stateQuery = useQuery({
    queryKey: interactiveKeys.state(character, chat),
    queryFn: ({ signal }) => {
      if (!character || !chat) throw new Error('尚未选择聊天');
      return getInteractiveState(character, chat, signal);
    },
    enabled: Boolean(character && chat),
  });
  const state: InteractiveStateView = stateQuery.data ?? EMPTY_INTERACTIVE_STATE;

  useEffect(() => {
    if (stateQuery.data) publishInteractiveState(stateQuery.data.state);
  }, [stateQuery.data]);

  const applyState = useCallback(
    (next: ChatInteractiveState) => {
      if (!character || !chat) return;
      queryClient.setQueryData(interactiveKeys.state(character, chat), next);
      publishInteractiveState(next.state);
    },
    [character, chat, queryClient],
  );

  const events = useWidgetEventBridge({ character, chat, streamControlsRef, applyState });

  const onDelegatedToolCall = useCallback(
    async (generationId: string, callId: string, name: string, args: string) => {
      if (!generationId) return;
      let body: ToolResultSubmitRequest;
      try {
        const result = await piRuntime.handleToolCallRequest({
          delegated: true,
          name,
          arguments: args,
          id: callId,
        });
        body = { call_id: callId, ...delegatedToolOutcome(result) };
      } catch (error) {
        body = { call_id: callId, ok: false, content: errorMessage(error), data: null };
      }
      try {
        await submitToolResult(generationId, body);
      } catch (error) {
        toast.error('提交工具结果失败', { description: errorMessage(error) });
      }
    },
    [],
  );

  const onCustomSlashCommand = useCallback(
    async (raw: string): Promise<boolean> => {
      const parsed = parseCustomCommand(raw);
      if (!parsed) return false;
      const commands = piRuntime.getCommands();
      const match =
        commands.find((item) => item.name === parsed.name) ??
        commands.find((item) => item.name.toLowerCase() === parsed.name.toLowerCase());
      if (!match) return false;
      try {
        const result = await piRuntime.executeCommand(match.name, parsed.args, {
          ...(character ? { character } : {}),
          ...(chat ? { chat } : {}),
        });
        const feedback = commandFeedback(result);
        if (feedback) toast[feedback.kind](feedback.message);
      } catch (error) {
        toast.error(`命令 /${match.name} 执行失败`, { description: errorMessage(error) });
      }
      return true;
    },
    [character, chat],
  );

  const delegatedTools = useMemo<unknown[]>(() => piRuntime.getDelegatedTools(), [runtime]);
  const panel = useInteractivePanel({ character, chat, state, applyState });
  const eventQueueBar = createElement(WidgetEventQueueBar, {
    events: state.widget_events,
    mode: state.reaction_mode,
    onTriggerReaction: () => void events.triggerReaction(),
    onClearEvents: () => void events.clearEvents(),
    onChangeMode: (mode: ReactionMode) => void events.changeReactionMode(mode),
    busy: streaming || events.reactionBusy,
  });

  return {
    eventQueueBar,
    interactiveTrigger: panel.interactiveTrigger,
    interactivePanel: panel.interactivePanel,
    delegatedTools,
    onDelegatedToolCall,
    onCustomSlashCommand,
  };
}
