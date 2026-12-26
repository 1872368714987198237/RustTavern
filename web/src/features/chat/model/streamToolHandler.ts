import { submitToolResult } from '../interactiveApi';
import { applyToolResultFrame, pendingToolRun, type ToolCallRequestFrame } from '../lib/toolRunFrames';
import { useChatStore } from './chatStore';
import type { DelegatedToolHandler } from './generationStreamTypes';

/** Records one `tool_call_request` frame and delegates extension tools. */
export function handleToolCallFrame(
  generationId: string,
  frame: ToolCallRequestFrame,
  delegatedHandler?: DelegatedToolHandler,
): void {
  const store = useChatStore.getState();
  store.pushStreamingToolRun(pendingToolRun(frame));
  if (!frame.delegated) return;
  if (delegatedHandler) {
    void delegatedHandler(generationId, frame.call_id, frame.name, frame.arguments).catch(
      () => undefined,
    );
    return;
  }
  const content = '缺少委派工具处理器';
  store.setStreamingToolRuns(
    applyToolResultFrame(useChatStore.getState().streamingToolRuns, {
      type: 'tool_result',
      call_id: frame.call_id,
      name: frame.name,
      ok: false,
      content,
      data: null,
    }),
  );
  if (!generationId) return;
  void submitToolResult(generationId, {
    call_id: frame.call_id,
    ok: false,
    content,
    data: null,
  }).catch(() => undefined);
}
