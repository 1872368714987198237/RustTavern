/**
 * Chat feature endpoint wrappers (`docs/api/v1.md`).
 * Every HTTP call goes through `@/shared/api`; no component touches fetch.
 * Wire types come from the Rust `ts-rs` exports (`@/generated`).
 */

import { buildUrl, del, get, patch, pathSegment, post, put } from '@/shared/api';
import type {
  Chat,
  ChatMessage,
  ChatSummary,
  GenerationAbortResult,
  GenerationBranchRequest,
  GenerationBranchResult,
  GenerationOperation,
  GenerationStartRequest,
  GenerationStartResult,
  PromptAssembleRequest,
  PromptAssembleResult,
  SlashCommandsResponse,
  SlashExecuteRequest,
  SlashExecuteResponse,
} from '@/entities/chat';
import type {
  AssistantEnsureRequest,
  AssistantEnsureResponse,
  AssistantTopicPatchRequest,
  AssistantTopicPatchResponse,
  Calibration,
  CreateChatRequest as GeneratedCreateChatRequest,
  CreateChatResponse,
  DeletedChatResponse,
  RegexPlacementName,
  RenderRequestDto,
  RenderResponse,
  SaveChatRequest as GeneratedSaveChatRequest,
  SavedChatResponse,
  ScriptRun,
} from '@/generated';

/* ── Chats ──────────────────────────────────────────────────────────────── */

export type CreateChatRequest = Omit<GeneratedCreateChatRequest, 'messages'> & {
  messages?: ChatMessage[] | null;
};

export type CreateChatResult = Omit<CreateChatResponse, 'chat'> & { chat: Chat };

export type SaveChatRequest = Omit<GeneratedSaveChatRequest, 'messages' | 'chat_metadata'> & {
  chat_metadata?: Chat['chat_metadata'];
  messages?: ChatMessage[] | null;
};

export type SaveChatResult = SavedChatResponse;
export type DeleteChatResult = DeletedChatResponse;

export function listChats(character?: string, signal?: AbortSignal): Promise<ChatSummary[]> {
  return get<ChatSummary[]>('/chats', { query: { character }, signal });
}

export function getChat(character: string, fileName: string, signal?: AbortSignal): Promise<Chat> {
  return get<Chat>(`/chats/${pathSegment(character)}/${pathSegment(fileName)}`, { signal });
}

export function createChat(character: string, body: CreateChatRequest = {}): Promise<CreateChatResult> {
  return post<CreateChatResult>(`/chats/${pathSegment(character)}`, body);
}

export function saveChat(character: string, fileName: string, body: SaveChatRequest): Promise<SaveChatResult> {
  return put<SaveChatResult>(`/chats/${pathSegment(character)}/${pathSegment(fileName)}`, body);
}

export function deleteChat(character: string, fileName: string): Promise<DeleteChatResult> {
  return del<DeleteChatResult>(`/chats/${pathSegment(character)}/${pathSegment(fileName)}`);
}

/* ── Render ─────────────────────────────────────────────────────────────── */

export type RenderPlacement = RegexPlacementName;
export type RenderRequest = RenderRequestDto;
export type RenderScriptRun = ScriptRun;
export type RenderResult = RenderResponse;

export function renderMessage(request: RenderRequest, signal?: AbortSignal): Promise<RenderResult> {
  return post<RenderResult>('/render', request, { signal });
}

/* ── Generation ─────────────────────────────────────────────────────────── */

export type {
  Calibration,
  GenerationAbortResult,
  GenerationBranchRequest,
  GenerationBranchResult,
  GenerationOperation,
  GenerationStartRequest,
  GenerationStartResult,
};

export function startGeneration(
  request: GenerationStartRequest,
  signal?: AbortSignal,
): Promise<GenerationStartResult> {
  return post<GenerationStartResult>('/generation/start', request, { signal });
}

export function abortGeneration(generationId?: string | null): Promise<GenerationAbortResult> {
  return post<GenerationAbortResult>('/generation/abort', generationId ? { generation_id: generationId } : {});
}

export function branchChat(request: GenerationBranchRequest): Promise<GenerationBranchResult> {
  return post<GenerationBranchResult>('/generation/branch', request);
}

/** Full `/api/v1/stream/{id}` path for `sseMessages`. */
export function streamUrl(streamId: string): string {
  return buildUrl(`/stream/${pathSegment(streamId)}`);
}

/* ── Slash & prompt inspection ──────────────────────────────────────────── */

export function executeSlash(request: SlashExecuteRequest): Promise<SlashExecuteResponse> {
  return post<SlashExecuteResponse>('/slash/execute', request);
}

export function listSlashCommands(signal?: AbortSignal): Promise<SlashCommandsResponse> {
  return get<SlashCommandsResponse>('/slash/commands', { signal });
}

export function assemblePrompt(
  request: PromptAssembleRequest,
  signal?: AbortSignal,
): Promise<PromptAssembleResult> {
  return post<PromptAssembleResult>('/prompt/assemble', request, { signal });
}

/* ── Quick Assistant topics ─────────────────────────────────────────────── */

export type EnsureAssistantRequest = AssistantEnsureRequest;
export type EnsureAssistantResult = AssistantEnsureResponse;
export type PatchAssistantTopicRequest = AssistantTopicPatchRequest;
export type PatchAssistantTopicResult = AssistantTopicPatchResponse;

export function ensureAssistant(
  body: AssistantEnsureRequest = {},
): Promise<AssistantEnsureResponse> {
  return post<AssistantEnsureResponse>('/assistant/ensure', body);
}

export function patchAssistantTopic(
  body: AssistantTopicPatchRequest,
): Promise<AssistantTopicPatchResponse> {
  return patch<AssistantTopicPatchResponse>('/assistant/topic', body);
}

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : '未知错误';
}
