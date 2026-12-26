/**
 * Chat domain types and `/api/v1` contract DTOs derived from the Rust
 * `ts-rs` exports in `web/src/generated/`.
 * Rendering, Markdown and regex run on the Rust backend; these types only
 * describe what comes back over the wire and tiny pure helpers over it.
 */

import type {
  AssembleBody,
  AssembleResponse,
  ChatDto,
  ChatMessageDto,
  ChatSearchResultDto,
  CommandSpec,
  Effect,
  ExecuteResponse,
  ExecutionResult,
  GenerationAbortResponse,
  GenerationBranchRequest as GeneratedGenerationBranchRequest,
  GenerationBranchResponse,
  GenerationStartRequest as GeneratedGenerationStartRequest,
  GenerationStartResponse,
  JsonValue,
  MessageExtraDto,
  Operation,
  OutgoingMessage,
  SlashExecuteRequest as GeneratedSlashExecuteRequest,
} from '@/generated';

export type MessageExtra = MessageExtraDto;

export type ChatMessage = Pick<
  ChatMessageDto,
  'name' | 'is_user' | 'is_system' | 'send_date' | 'mes'
> & {
  extra?: MessageExtra;
  swipe_id?: number;
  swipes?: string[];
  swipe_info?: unknown[];
  [key: string]: unknown;
};

export type ChatMetadata = JsonValue;

export type Chat = Omit<ChatDto, 'messages' | 'file_name' | 'chat_id' | 'message_count'> & {
  file_name?: string;
  chat_id?: number;
  message_count?: number;
  messages: ChatMessage[];
};

/** `ChatSearchResultDto`; alternates (`last_message*`) cover CharacterChatDto. */
export type ChatSummary = Pick<
  ChatSearchResultDto,
  'character_name' | 'file_name' | 'message_count'
> &
  Partial<Omit<ChatSearchResultDto, 'character_name' | 'file_name' | 'message_count'>> & {
    last_message?: string;
    last_message_date?: number;
  };

export function chatSummaryPreview(summary: ChatSummary): string {
  return summary.preview ?? summary.last_message ?? '';
}

export function chatSummaryDate(summary: ChatSummary): number | undefined {
  return summary.date ?? summary.last_message_date;
}

export function chatDisplayName(fileName: string): string {
  const withoutExtension = fileName.toLowerCase().endsWith('.jsonl') ? fileName.slice(0, -6) : fileName;
  const slash = withoutExtension.lastIndexOf('/');
  return slash >= 0 ? withoutExtension.slice(slash + 1) : withoutExtension;
}

/** Top-level `swipes` (ST format) or `extra.swipes`, falling back to `mes`. */
export function messageSwipes(message: ChatMessage): string[] {
  const top = Array.isArray(message.swipes) ? message.swipes : null;
  const nested = Array.isArray(message.extra?.swipes) ? message.extra.swipes : null;
  const swipes = top ?? nested;
  return swipes && swipes.length > 0 ? swipes : [message.mes];
}

export function messageSwipeId(message: ChatMessage): number {
  const raw = typeof message.swipe_id === 'number' ? message.swipe_id : message.extra?.swipe_id;
  const lastIndex = messageSwipes(message).length - 1;
  const id = typeof raw === 'number' && Number.isFinite(raw) ? Math.trunc(raw) : 0;
  return Math.min(Math.max(id, 0), Math.max(lastIndex, 0));
}

/** Returns a copy with the current swipe (or plain `mes`) changed to `mes`. */
export function withMessageText(
  message: ChatMessage,
  mes: string,
  swipeId: number = messageSwipeId(message),
): ChatMessage {
  const topSwipes = Array.isArray(message.swipes) ? message.swipes : null;
  const nestedSwipes = Array.isArray(message.extra?.swipes) ? message.extra.swipes : null;
  if (!topSwipes && !nestedSwipes) return { ...message, mes };
  const next = messageSwipes(message).slice();
  const index = Math.min(Math.max(Math.trunc(swipeId), 0), next.length - 1);
  next[index] = mes;
  return {
    ...message,
    mes,
    swipe_id: index,
    ...(topSwipes ? { swipes: next } : {}),
    ...(message.extra
      ? { extra: { ...message.extra, ...(nestedSwipes ? { swipes: next } : {}), swipe_id: index } }
      : {}),
  };
}

/** Switches an existing swipe (updating `mes`) without generating a new one. */
export function withMessageSwipe(message: ChatMessage, swipeId: number): ChatMessage {
  const swipes = messageSwipes(message);
  const lastIndex = swipes.length - 1;
  const nextId = Math.min(Math.max(Math.trunc(swipeId), 0), Math.max(lastIndex, 0));
  return withMessageText(message, swipes[nextId] ?? message.mes, nextId);
}

export function isMessageHidden(message: ChatMessage): boolean {
  return message.is_system;
}

/* ── Slash commands ─────────────────────────────────────────────────────── */

export type SlashCommandInfo = CommandSpec;
export type SlashCommandsResponse = { commands: SlashCommandInfo[] };
export type SlashEffect = Effect;
export type SlashExecutionResult = ExecutionResult;
export type SlashExecuteResponse = ExecuteResponse;
export type SlashExecuteRequest = GeneratedSlashExecuteRequest;

/* ── Prompt assembly ────────────────────────────────────────────────────── */

export type PromptGenerationType =
  | 'normal'
  | 'continue'
  | 'impersonate'
  | 'swipe'
  | 'regenerate'
  | 'quiet';

export type PromptAssembleRequest = AssembleBody;

export type AssembledPromptMessage = Omit<OutgoingMessage, 'name'> & {
  name?: string | null;
  source?: string;
};

export type PromptAssembleResult = Omit<AssembleResponse, 'messages'> & {
  messages: AssembledPromptMessage[];
};

/* ── Generation ─────────────────────────────────────────────────────────── */

export type GenerationOperation = Operation;

export type GenerationStartRequest = GeneratedGenerationStartRequest & {
  character: string;
  operation?: GenerationOperation;
};

export type GenerationStartResult = GenerationStartResponse;

export type GenerationAbortResult = GenerationAbortResponse;

export type GenerationBranchRequest = GeneratedGenerationBranchRequest;

export type GenerationBranchResult = GenerationBranchResponse;
