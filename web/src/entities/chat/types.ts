/**
 * Chat domain types and `/api/v1` contract DTOs (snake_case, matching Rust).
 * Rendering, Markdown and regex run on the Rust backend; these types only
 * describe what comes back over the wire and tiny pure helpers over it.
 */

export interface MessageExtra {
  api?: string;
  model?: string;
  reasoning?: string;
  reasoning_duration?: number;
  token_count?: number;
  isSmallSys?: boolean;
  gen_started?: string;
  gen_finished?: string;
  swipe_id?: number;
  swipes?: string[];
  swipe_info?: unknown[];
  title?: string;
  force_avatar?: string;
  [key: string]: unknown;
}

export interface ChatMessage {
  name: string;
  is_user: boolean;
  is_system: boolean;
  send_date: string;
  mes: string;
  swipe_id?: number;
  swipes?: string[];
  swipe_info?: unknown[];
  extra?: MessageExtra;
  [key: string]: unknown;
}

export interface ChatMetadata {
  variables?: Record<string, unknown>;
  [key: string]: unknown;
}

export interface Chat {
  user_name: string;
  character_name: string;
  create_date: string;
  chat_metadata: ChatMetadata;
  messages: ChatMessage[];
  file_name?: string;
  chat_id?: number;
  message_count?: number;
  [key: string]: unknown;
}

/** `ChatSearchResultDto`; alternates (`last_message*`) cover CharacterChatDto. */
export interface ChatSummary {
  character_name: string;
  file_name: string;
  message_count: number;
  file_size?: number;
  preview?: string;
  date?: number;
  last_message?: string;
  last_message_date?: number;
  chat_id?: string | null;
  chat_metadata?: unknown;
}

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

export interface SlashEffect {
  kind: string;
  severity?: string;
  title?: string | null;
  text?: string;
  [key: string]: unknown;
}

export interface SlashExecutionResult {
  pipe: string;
  is_error: boolean;
  error_message?: string | null;
  is_aborted?: boolean;
  abort_reason?: string | null;
  commands?: string[];
  skipped?: string[];
  warnings?: string[];
  effects?: SlashEffect[];
}

export interface SlashExecuteResponse {
  result: SlashExecutionResult;
  preview?: unknown;
  chat?: Chat;
}

export interface SlashExecuteRequest {
  character?: string;
  chat?: string;
  user_name?: string;
  preset?: string;
  command?: string;
  name?: string;
  args?: string;
  source?: 'chat_input' | 'message';
  message_index?: number;
  dry_run?: boolean;
}

/* ── Prompt assembly ────────────────────────────────────────────────────── */

export type PromptGenerationType =
  | 'normal'
  | 'continue'
  | 'impersonate'
  | 'swipe'
  | 'regenerate'
  | 'quiet';

export interface PromptAssembleRequest {
  character?: string;
  chat?: string;
  user_name?: string;
  preset?: string;
  generation_type?: PromptGenerationType;
  messages?: { role: string; content: string; name?: string }[];
  max_context?: number;
  max_reply?: number;
}

export interface AssembledPromptMessage {
  role: string;
  content: string;
  name?: string | null;
  source?: string;
}

export interface PromptAssembleResult {
  messages: AssembledPromptMessage[];
  total_tokens: number;
  budget_left: number;
  history_sent?: number;
  history_dropped?: number;
  token_counts?: Record<string, number>;
  parts?: string[];
  counting?: string;
  preset?: string;
  generation_type?: string;
  calibration?: { ratio: number; samples: number };
}
