import { createElement, useCallback, useMemo, useState, type ReactNode } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import type { ChatInteractiveState } from '@/generated';
import {
  BUILTIN_TOOL_NAMES,
  InteractiveSidePanel,
  interactiveKeys,
  patchInteractiveState,
  rollDice,
  rollbackInteractiveState,
  useChatStore,
  type DiceRollRequest,
  type DiceRollView,
  type ExtensionToolSummary,
  type InteractiveStateView,
  type ToolToggleSettings,
} from '@/features/chat';
import { usePiRuntimeSnapshot } from '@/features/extensions';
import { toast } from '@/shared/model/uiStore';
import { toJsonValue } from './interactiveBridgeModel';

export interface UseInteractivePanelOptions {
  character: string | null;
  chat: string | null;
  state: InteractiveStateView;
  applyState: (next: ChatInteractiveState) => void;
}

export interface InteractivePanelControls {
  interactiveTrigger: ReactNode;
  interactivePanel: ReactNode;
}

/** Interactive drawer state: dice tray, live state patch/rollback and tool switches. */
export function useInteractivePanel({
  character,
  chat,
  state,
  applyState,
}: UseInteractivePanelOptions): InteractivePanelControls {
  const queryClient = useQueryClient();
  const [open, setOpen] = useState(false);
  const runtime = usePiRuntimeSnapshot();
  const toolsEnabled = useChatStore((slice) => slice.toolsEnabled);
  const enabledBuiltinTools = useChatStore((slice) => slice.enabledBuiltinTools);
  const setToolsEnabled = useChatStore((slice) => slice.setToolsEnabled);
  const setEnabledBuiltinTools = useChatStore((slice) => slice.setEnabledBuiltinTools);

  const tools = useMemo<ToolToggleSettings>(
    () => ({
      enabled: toolsEnabled,
      builtin: Object.fromEntries(
        BUILTIN_TOOL_NAMES.map((name) => [name, enabledBuiltinTools.includes(name)]),
      ),
    }),
    [enabledBuiltinTools, toolsEnabled],
  );

  const extensions = useMemo<ExtensionToolSummary[]>(() => {
    const byExtension = new Map<string, { id: string; name: string; enabled: boolean; tools: string[] }>();
    for (const tool of runtime.tools) {
      const current = byExtension.get(tool.extensionId) ?? {
        id: tool.extensionId,
        name: tool.extensionName,
        enabled: true,
        tools: [],
      };
      current.tools.push(tool.name);
      byExtension.set(tool.extensionId, current);
    }
    return [...byExtension.values()];
  }, [runtime.tools]);

  const handleRollDice = useCallback(
    async (request: DiceRollRequest): Promise<DiceRollView> => {
      if (!character || !chat) throw new Error('尚未选择聊天');
      const response = await rollDice({
        formula: request.formula,
        ...(request.label ? { label: request.label } : {}),
        ...(request.dc != null ? { dc: request.dc } : {}),
        ...(request.target_under != null ? { target_under: request.target_under } : {}),
        ...(request.record_event ? { record_event: true, character, chat } : {}),
      });
      if (response.widget_event) {
        const event = response.widget_event;
        queryClient.setQueryData<ChatInteractiveState>(
          interactiveKeys.state(character, chat),
          (previous) =>
            previous
              ? { ...previous, widget_events: [...previous.widget_events, event] }
              : previous,
        );
        await queryClient.invalidateQueries({
          queryKey: interactiveKeys.state(character, chat),
        });
      }
      return response.result;
    },
    [character, chat, queryClient],
  );

  const handleApplyPatch = useCallback(
    async (patch: Record<string, unknown>) => {
      if (!character || !chat) throw new Error('尚未选择聊天');
      const value = toJsonValue(patch);
      if (value === null) throw new Error('状态补丁必须是 JSON 对象');
      const next = await patchInteractiveState({
        character,
        chat,
        patch: value,
        reason: 'panel_patch',
        source: 'interactive_panel',
      });
      applyState(next);
    },
    [applyState, character, chat],
  );

  const handleRollback = useCallback(
    async (version: number) => {
      if (!character || !chat) throw new Error('尚未选择聊天');
      const next = await rollbackInteractiveState({
        character,
        chat,
        target_version: version,
      });
      applyState(next);
    },
    [applyState, character, chat],
  );

  const handleToggleTools = useCallback(
    (next: ToolToggleSettings) => {
      setToolsEnabled(next.enabled);
      setEnabledBuiltinTools(
        BUILTIN_TOOL_NAMES.filter((name) => next.builtin[name] === true),
      );
      if (!next.enabled) toast.info('已关闭对话工具环');
    },
    [setEnabledBuiltinTools, setToolsEnabled],
  );

  const interactiveTrigger = createElement(
    'button',
    {
      type: 'button',
      'aria-label': '互动面板',
      title: '互动面板：骰子 / 实时状态 / Pi 工具',
      'aria-haspopup': 'dialog',
      'aria-expanded': open,
      onClick: () => setOpen(true),
      className:
        'glass inline-flex min-h-8 items-center gap-1 rounded-full border border-line px-2.5 py-1 text-[0.6875rem] font-medium text-fg-muted transition-colors hover:text-fg',
    },
    createElement('span', { 'aria-hidden': true }, '🎲'),
    createElement('span', null, '互动'),
  );

  const interactivePanel = createElement(InteractiveSidePanel, {
    open,
    onClose: () => setOpen(false),
    state,
    tools,
    extensions,
    onRollDice: handleRollDice,
    onApplyStatePatch: handleApplyPatch,
    onRollback: handleRollback,
    onToggleTools: handleToggleTools,
  });

  return { interactiveTrigger, interactivePanel };
}
