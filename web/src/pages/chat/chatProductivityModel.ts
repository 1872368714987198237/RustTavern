/**
 * Pure mappers for page-level chat productivity wiring.
 */
import { chatDisplayName, type Chat, type ChatMessage, type PromptAssembleResult } from '@/entities/chat';
import type { CompareProfileOption } from '@/features/compare';
import type {
  AuthorNote,
  ChatSearchHit,
  ChatSearchScope,
  ContextTokenBreakdown,
  QuickReplySetData,
  StreamMetrics,
} from '@/features/chat';
import type { ChatSummary } from '@/entities/chat';
import type {
  ChatSearchHit as WireChatSearchHit,
  ChatSearchRequest,
  ConnectionProfile,
  QuickReplySetDto,
} from '@/generated';

export type ChatExportFormat = 'markdown' | 'json';

export interface ChatProductivityContext {
  total: number;
  maxContext: number;
  breakdown: ContextTokenBreakdown;
  ttftMs: number | null;
  tokensPerSec: number | null;
}

export interface ChatProductivity {
  context: ChatProductivityContext | null;
  quickReplySets: readonly QuickReplySetData[];
  metadata: Chat['chat_metadata'] | null | undefined;
  authorNoteDisabled: boolean;
  profiles: readonly CompareProfileOption[];
  chats: readonly ChatSummary[];
  searchOpen: boolean;
  branchesOpen: boolean;
  compareOpen: boolean;
  backupsOpen: boolean;
  branchBusy: boolean;
  openSearch: () => void;
  closeSearch: () => void;
  openBranches: () => void;
  closeBranches: () => void;
  openCompare: () => void;
  closeCompare: () => void;
  openBackups: () => void;
  closeBackups: () => void;
  onSearch: (query: string, scope: ChatSearchScope) => Promise<ChatSearchHit[]>;
  onSelectHit: (hit: ChatSearchHit) => void;
  onSelectBranch: (fileName: string) => void;
  onCreateBranch: (fileName: string, floor: number) => Promise<void>;
  onSaveAuthorNote: (note: AuthorNote) => Promise<void>;
  onAdopt: (text: string, model: string, reasoning: string) => Promise<void>;
  onExport: (format: ChatExportFormat) => void;
}

export function buildSearchRequest(
  query: string,
  scope: 'chat' | 'character' | 'all',
  character: string | null,
  fileName: string | null,
): ChatSearchRequest {
  const body: ChatSearchRequest = { query };
  if (scope === 'chat' && character && fileName) {
    body.character = character;
    body.chat = fileName;
  } else if (scope !== 'all' && character) {
    body.character = character;
  }
  return body;
}

export function toSearchHits(hits: readonly WireChatSearchHit[]): ChatSearchHit[] {
  return hits.map((hit) => ({
    characterName: hit.character,
    fileName: hit.chat,
    chatTitle: chatDisplayName(hit.chat),
    index: hit.message_index,
    snippet: hit.excerpt,
    isUser: hit.is_user,
  }));
}

export function toQuickReplySets(sets: readonly QuickReplySetDto[]): QuickReplySetData[] {
  return sets.map((set) => ({
    name: set.name,
    qrList: set.qr_list.map((item) => ({
      id: item.id,
      label: item.label,
      title: item.title,
      message: item.message,
      ...(item.icon !== undefined ? { icon: item.icon } : {}),
    })),
  }));
}

export function toProductivityContext(
  result: PromptAssembleResult | undefined,
  maxContext: number | null | undefined,
  metrics: StreamMetrics | null,
): ChatProductivityContext | null {
  if (!result) return null;
  const breakdown = result.breakdown;
  return {
    total: result.total_tokens,
    maxContext: breakdown.max_context > 0 ? breakdown.max_context : (maxContext ?? 0),
    breakdown: {
      system: breakdown.system,
      character: breakdown.character,
      worldInfo: breakdown.world_info,
      conversation: breakdown.history,
      other: breakdown.other,
    },
    ttftMs: metrics?.ttftMs ?? null,
    tokensPerSec: metrics?.tokensPerSec ?? null,
  };
}

export function toCompareProfiles(profiles: readonly ConnectionProfile[]): CompareProfileOption[] {
  return profiles.map((profile) => ({
    id: profile.id,
    name: profile.name,
    model: profile.model,
    format: profile.format,
  }));
}

export function buildAdoptedMessage(
  character: string,
  text: string,
  model: string,
  reasoning: string,
): ChatMessage {
  return {
    name: character,
    is_user: false,
    is_system: false,
    send_date: new Date().toISOString(),
    mes: text,
    extra: { model, ...(reasoning.trim() ? { reasoning } : {}) },
  };
}

export function exportBaseName(chat: Chat, fileName: string | null): string {
  return chatDisplayName(chat.file_name ?? fileName ?? 'chat');
}
