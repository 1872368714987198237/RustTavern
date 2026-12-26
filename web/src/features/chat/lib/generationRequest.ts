import type { ChatAttachment, JsonValue } from '@/generated';
import type { GenerationOperation, GenerationStartRequest } from '../api';

export interface GenerationStartInputs {
  character: string;
  chat: string | null;
  userName?: string | null;
  preset?: string | null;
  operation: GenerationOperation;
  text?: string;
  attachments?: readonly ChatAttachment[];
  quietPrompt?: string;
  toolsEnabled: boolean;
  enabledTools: readonly string[];
  delegatedTools: readonly unknown[];
}

/** Builds the `POST /api/v1/generation/start` body including tool-loop fields. */
export function buildGenerationStartRequest(input: GenerationStartInputs): GenerationStartRequest {
  const delegated = input.toolsEnabled ? ([...input.delegatedTools] as JsonValue[]) : [];
  return {
    character: input.character,
    ...(input.chat ? { chat: input.chat } : {}),
    ...(input.userName ? { user_name: input.userName } : {}),
    ...(input.preset ? { preset: input.preset } : {}),
    operation: input.operation,
    ...(input.text ? { text: input.text } : {}),
    ...(input.attachments && input.attachments.length > 0
      ? { attachments: [...input.attachments] }
      : {}),
    ...(input.quietPrompt ? { quiet_prompt: input.quietPrompt } : {}),
    enable_tools: input.toolsEnabled,
    enabled_tools: input.toolsEnabled ? [...input.enabledTools] : [],
    delegated_tools: delegated,
  };
}
