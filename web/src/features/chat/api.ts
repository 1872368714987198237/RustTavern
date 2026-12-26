/**
 * Chat feature endpoint wrappers (`docs/api/v1.md`).
 * Every HTTP call goes through `@/shared/api`; no component touches fetch.
 */

import { buildUrl, del, get, pathSegment, post, put } from '@/shared/api';
import type {
  Chat,
  ChatSummary,
  PromptAssembleRequest,
  PromptAssembleResult,
  SlashExecuteRequest,
  SlashExecuteResponse,
} from '@/entities/chat';

/* ── Chats ──────────────────────────────────────────────────────────────── */

export interface CreateChatRequest {
  file_name?: string;
  user_name?: string;
  greeting?: string;
  messages?: Chat['messages'];
}

export interface CreateChatResult {
  file_name: string;
  chat: Chat;
}

export interface SaveChatRequest {
  user_name?: string;
  create_date?: string;
  chat_metadata?: Chat['chat_metadata'];
  messages?: Chat['messages'];
}

export interface SaveChatResult {
  saved: boolean;
  file_name: string;
}

export interface DeleteChatResult {
  deleted: boolean;
}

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

export type RenderPlacement = 'user_input' | 'ai_output' | 'slash_command' | 'world_info' | 'reasoning';

export interface RenderRequest {
  text: string;
  placement: RenderPlacement;
  depth?: number;
  streaming?: boolean;
  character?: string;
  chat?: string;
  user_name?: string;
  preset?: string;
  author_name?: string;
  is_first?: boolean;
  is_system?: boolean;
}

export interface RenderScriptRun {
  id?: string;
  name?: string;
  state: string;
  detail?: Record<string, unknown>;
  message?: string;
}

export interface RenderResult {
  html: string;
  text: string;
  changed: boolean;
  runs: RenderScriptRun[];
  sources?: { global?: number; preset?: number; character?: number };
  malformed: number;
  rules_applied: boolean;
}

export function renderMessage(request: RenderRequest, signal?: AbortSignal): Promise<RenderResult> {
  return post<RenderResult>('/render', request, { signal });
}

/* ── Generation ─────────────────────────────────────────────────────────── */

export type GenerationOperation = 'normal' | 'swipe' | 'continue' | 'impersonate' | 'regenerate';

export interface GenerationStartRequest {
  character: string;
  chat?: string;
  user_name?: string;
  preset?: string;
  operation?: GenerationOperation;
  text?: string;
  quiet_prompt?: string;
  max_context?: number;
  max_reply?: number;
  stream_id?: string;
}

export interface Calibration {
  ratio: number;
  samples: number;
}

export interface GenerationStartResult {
  generation_id: string;
  stream_id: string;
  operation: GenerationOperation;
  status: string;
  estimated_prompt_tokens: number;
  calibration: Calibration;
}

export interface GenerationAbortResult {
  aborted: boolean;
  generation_id: string | null;
}

export interface GenerationBranchRequest {
  character: string;
  chat: string;
  upto?: number;
  swipe_id?: number;
}

export interface GenerationBranchResult {
  /** File name of the newly created branch chat. */
  chat: string;
}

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

export function assemblePrompt(
  request: PromptAssembleRequest,
  signal?: AbortSignal,
): Promise<PromptAssembleResult> {
  return post<PromptAssembleResult>('/prompt/assemble', request, { signal });
}

export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : '未知错误';
}

